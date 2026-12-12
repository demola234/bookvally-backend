//! The single way a notification is created, whatever triggered it.

use kernel::EventEnvelope;
use messaging::{Outbox, NOTIFICATION_COMMAND};
use persistence::Db;
use serde_json::Value;
use uuid::Uuid;

use crate::adapters::repository::PgNotificationRepository;
use crate::application::ports::NotificationRepository;
use crate::commands::{PushRequested, PUSH_REQUESTED};
use crate::domain::{push_data, Notification, NotificationKind, PushMessage};

/// A notification to create, with the banner text used if it's pushed.
#[derive(Debug, Clone)]
pub struct NewNotification {
    pub user_id: Uuid,
    pub kind: NotificationKind,
    pub actor_id: Option<Uuid>,
    pub book_id: Option<Uuid>,
    pub payload: Option<Value>,
    /// For producers without an event id (scheduled jobs): a second call with
    /// the same key for the same user does nothing. Not combined with `group`.
    pub dedupe_key: Option<String>,
    /// Merge into the user's unread notification of the same group.
    pub group: Option<Group>,
    pub title: String,
    pub body: String,
}

/// How a notification merges with others, and its banner text once it has.
#[derive(Debug, Clone, PartialEq)]
pub struct Group {
    /// Should include the kind and what's shared, e.g. `friend_finished_book:<book id>`.
    pub key: String,
    /// Title and body for several actors; `{others}` becomes "1 other" / "N others".
    pub title: String,
    pub body: String,
}

impl Group {
    fn render(template: &str, others: usize) -> String {
        let others = if others == 1 {
            "1 other".to_string()
        } else {
            format!("{others} others")
        };
        template.replace("{others}", &others)
    }
}

impl NewNotification {
    pub fn new(
        user_id: Uuid,
        kind: NotificationKind,
        title: impl Into<String>,
        body: impl Into<String>,
    ) -> Self {
        Self {
            user_id,
            kind,
            actor_id: None,
            book_id: None,
            payload: None,
            dedupe_key: None,
            group: None,
            title: title.into(),
            body: body.into(),
        }
    }

    pub fn actor(mut self, actor_id: Uuid) -> Self {
        self.actor_id = Some(actor_id);
        self
    }

    pub fn book(mut self, book_id: Uuid) -> Self {
        self.book_id = Some(book_id);
        self
    }

    pub fn payload(mut self, payload: Option<Value>) -> Self {
        self.payload = payload;
        self
    }

    pub fn dedupe_key(mut self, key: impl Into<String>) -> Self {
        self.dedupe_key = Some(key.into());
        self
    }

    /// `title`/`body` are used once others are in the group (see [`Group`]).
    pub fn group(
        mut self,
        key: impl Into<String>,
        title: impl Into<String>,
        body: impl Into<String>,
    ) -> Self {
        self.group = Some(Group {
            key: key.into(),
            title: title.into(),
            body: body.into(),
        });
        self
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Notified {
    /// Stored and/or push queued, per the user's preferences.
    Delivered {
        stored: Option<Box<Notification>>,
        push_queued: bool,
    },
    /// The user turned this category off entirely.
    Muted,
    /// Already created under the same dedupe key.
    Duplicate,
}

/// Stores the notification and queues its push, as the user's preferences
/// for its category allow. Run it on the caller's transaction so both happen
/// iff the triggering work commits; the push goes out via the outbox.
pub async fn notify(db: &Db, n: NewNotification) -> anyhow::Result<Notified> {
    anyhow::ensure!(
        n.group.is_none() || n.dedupe_key.is_none(),
        "a notification can't have both a group and a dedupe key"
    );
    let repo = PgNotificationRepository::with_db(db.clone());
    let pref = repo.preference(n.user_id, n.kind.category()).await?;
    if !pref.in_app && !pref.push {
        return Ok(Notified::Muted);
    }

    let stored = if pref.in_app {
        match repo.insert(&n).await? {
            Some(row) => Some(row),
            None => return Ok(Notified::Duplicate),
        }
    } else {
        None
    };

    if pref.push {
        // Once merged, the banner names how many others are in the group.
        let others = stored
            .as_ref()
            .map_or(0, |s| s.actor_ids.len().saturating_sub(1));
        let (title, body) = match &n.group {
            Some(g) if others > 0 => (
                Group::render(&g.title, others),
                Group::render(&g.body, others),
            ),
            _ => (n.title, n.body),
        };
        let data = push_data(
            n.kind.as_str(),
            stored.as_ref().map(|s| s.id),
            n.actor_id,
            n.book_id,
            n.payload.as_ref(),
        );
        let command = PushRequested {
            user_id: n.user_id,
            message: PushMessage {
                title,
                body,
                data,
                // A merged notification keeps its id, so its newer banner
                // replaces the older one on the device.
                collapse_key: stored.as_ref().map(|s| s.id.to_string()),
            },
        };
        Outbox::new(db.clone())
            .enqueue(
                NOTIFICATION_COMMAND,
                &n.user_id.to_string(),
                &EventEnvelope::new(PUSH_REQUESTED, command),
            )
            .await?;
    }

    Ok(Notified::Delivered {
        stored: stored.map(Box::new),
        push_queued: pref.push,
    })
}

#[cfg(test)]
mod tests {
    use super::Group;

    #[test]
    fn renders_others() {
        assert_eq!(Group::render("Ada and {others}", 1), "Ada and 1 other");
        assert_eq!(Group::render("Ada and {others}", 4), "Ada and 4 others");
        assert_eq!(Group::render("no placeholder", 2), "no placeholder");
    }
}
