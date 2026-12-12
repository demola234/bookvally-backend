//! Turns domain events into notifications. Rows are written once per event;
//! pushes (best-effort) go out after commit, so retries never notify twice.

use std::sync::{Arc, Mutex};

use persistence::{process_once, Db, PgPool};
use serde_json::json;
use tracing::{info, warn};
use uuid::Uuid;

use crate::adapters::repository::PgSocialRepository;
use crate::application::ports::{PushGateway, SocialRepository};
use crate::domain::{Notification, PushMessage};

/// Name recorded in `processed_events`; must stay stable across releases.
pub const CONSUMER_NAME: &str = "notifications";

/// Events older than this don't notify, so a fresh consumer group or a
/// backlog doesn't flood users with stale pushes.
pub const MAX_EVENT_AGE: chrono::Duration = chrono::Duration::hours(24);

pub fn is_stale(occurred_at: chrono::DateTime<chrono::Utc>) -> bool {
    chrono::Utc::now() - occurred_at > MAX_EVENT_AGE
}

pub struct NotificationsConsumer {
    pub pool: PgPool,
    pub push: Arc<dyn PushGateway>,
}

struct Push {
    user_id: Uuid,
    message: PushMessage,
}

type Outbox = Arc<Mutex<Vec<Push>>>;

impl NotificationsConsumer {
    /// `friend.requested`: tell the recipient.
    pub async fn friend_requested(
        &self,
        event_id: Uuid,
        requester: Uuid,
        addressee: Uuid,
    ) -> anyhow::Result<bool> {
        self.notify(event_id, |db, out| async move {
            let name = display_name(&db, requester).await?;
            let n = create(
                &db,
                addressee,
                "friend_requested",
                Some(requester),
                None,
                None,
            )
            .await?;
            queue(
                &out,
                &n,
                "New friend request",
                format!("{name} wants to be friends"),
            );
            Ok(())
        })
        .await
    }

    /// `friend.accepted`: tell the person who sent the request.
    pub async fn friend_accepted(
        &self,
        event_id: Uuid,
        requester: Uuid,
        addressee: Uuid,
        via_invite: bool,
    ) -> anyhow::Result<bool> {
        self.notify(event_id, |db, out| async move {
            let name = display_name(&db, addressee).await?;
            let payload = via_invite.then(|| json!({ "viaInvite": true }));
            let n = create(
                &db,
                requester,
                "friend_accepted",
                Some(addressee),
                None,
                payload,
            )
            .await?;
            let (title, body) = if via_invite {
                (
                    "Invite accepted",
                    format!("{name} joined from your invite; you're now friends"),
                )
            } else {
                (
                    "Friend request accepted",
                    format!("{name} accepted your friend request"),
                )
            };
            queue(&out, &n, title, body);
            Ok(())
        })
        .await
    }

    /// `book.finished`: tell the reader's friends, if the reader shares activity.
    pub async fn book_finished(
        &self,
        event_id: Uuid,
        user_id: Uuid,
        library_item_id: Uuid,
    ) -> anyhow::Result<bool> {
        self.notify(event_id, |db, out| async move {
            let book: Option<(Uuid, String)> = sqlx::query_as(
                "SELECT b.id, b.title FROM library_items li JOIN books b ON b.id = li.book_id
                 WHERE li.id = $1 AND li.user_id = $2",
            )
            .bind(library_item_id)
            .bind(user_id)
            .fetch_optional(&mut *db.conn().await?)
            .await?;
            let Some((book_id, title)) = book else {
                return Ok(()); // removed from the shelf since
            };

            let friends: Vec<Uuid> = sqlx::query_scalar(
                "SELECT CASE WHEN f.requester_id = $1 THEN f.addressee_id ELSE f.requester_id END
                 FROM friendships f
                 WHERE f.status = 'accepted'
                   AND (f.requester_id = $1 OR f.addressee_id = $1)
                   AND COALESCE((SELECT activity_sharing FROM user_settings WHERE user_id = $1), true)",
            )
            .bind(user_id)
            .fetch_all(&mut *db.conn().await?)
            .await?;
            if friends.is_empty() {
                return Ok(());
            }

            let name = display_name(&db, user_id).await?;
            for friend in friends {
                let n = create(&db, friend, "friend_finished_book", Some(user_id), Some(book_id), None).await?;
                queue(&out, &n, &format!("{name} finished a book"), format!("{name} just finished {title}"));
            }
            Ok(())
        })
        .await
    }

    /// `achievement.unlocked`: tell the user.
    pub async fn achievement_unlocked(
        &self,
        event_id: Uuid,
        user_id: Uuid,
        code: String,
        name: String,
    ) -> anyhow::Result<bool> {
        self.notify(event_id, |db, out| async move {
            let payload = json!({ "achievementCode": code, "achievementName": name });
            let n = create(
                &db,
                user_id,
                "achievement_unlocked",
                None,
                None,
                Some(payload),
            )
            .await?;
            queue(
                &out,
                &n,
                "Achievement unlocked",
                format!("You earned {name}"),
            );
            Ok(())
        })
        .await
    }

    /// `book_file.imported`: tell the user their book is ready to read.
    pub async fn import_completed(
        &self,
        event_id: Uuid,
        user_id: Uuid,
        book_id: Uuid,
        title: String,
        library_item_id: Option<Uuid>,
    ) -> anyhow::Result<bool> {
        self.notify(event_id, |db, out| async move {
            let payload = library_item_id.map(|id| json!({ "libraryItemId": id }));
            let n = create(
                &db,
                user_id,
                "import_complete",
                None,
                Some(book_id),
                payload,
            )
            .await?;
            queue(
                &out,
                &n,
                "Your book is ready",
                format!("{title} has been imported and is ready to read"),
            );
            Ok(())
        })
        .await
    }

    /// `league.week_closed` (promoted or demoted): tell the user.
    pub async fn league_result(
        &self,
        event_id: Uuid,
        user_id: Uuid,
        promoted: bool,
        rank: i16,
        next_league_name: String,
    ) -> anyhow::Result<bool> {
        self.notify(event_id, |db, out| async move {
            let (kind, title, body) = if promoted {
                (
                    "league_promoted",
                    "Promoted!",
                    format!("You finished #{rank} and moved up to the {next_league_name} League"),
                )
            } else {
                (
                    "league_demoted",
                    "League update",
                    format!("You finished #{rank} and moved to the {next_league_name} League"),
                )
            };
            let payload = json!({ "rank": rank, "league": next_league_name });
            let n = create(&db, user_id, kind, None, None, Some(payload)).await?;
            queue(&out, &n, title, body);
            Ok(())
        })
        .await
    }

    /// Writes notifications once per event, then pushes after commit.
    async fn notify<F, Fut>(&self, event_id: Uuid, write: F) -> anyhow::Result<bool>
    where
        F: FnOnce(Db, Outbox) -> Fut,
        Fut: std::future::Future<Output = anyhow::Result<()>>,
    {
        let out: Outbox = Arc::default();
        let applied = process_once(&self.pool, CONSUMER_NAME, event_id, {
            let out = out.clone();
            |db| write(db, out)
        })
        .await?;

        let pushes = std::mem::take(&mut *out.lock().expect("push list lock"));
        for p in pushes {
            if let Err(e) = self.push.send(p.user_id, &p.message).await {
                warn!(user_id = %p.user_id, "push failed: {e:#}");
            }
        }
        if applied {
            info!(%event_id, "notifications created");
        }
        Ok(applied)
    }
}

/// `kind` is a `notification_type` value (`friend_requested` maps to `friend_request`).
async fn create(
    db: &Db,
    user_id: Uuid,
    kind: &str,
    actor_id: Option<Uuid>,
    book_id: Option<Uuid>,
    payload: Option<serde_json::Value>,
) -> anyhow::Result<Notification> {
    let kind = if kind == "friend_requested" {
        "friend_request"
    } else {
        kind
    };
    PgSocialRepository::with_db(db.clone())
        .create_notification(user_id, kind, actor_id, book_id, payload)
        .await
}

fn queue(out: &Outbox, n: &Notification, title: &str, body: String) {
    out.lock().expect("push list lock").push(Push {
        user_id: n.user_id,
        message: PushMessage::for_notification(n, title, body),
    });
}

async fn display_name(db: &Db, user_id: Uuid) -> anyhow::Result<String> {
    let name: Option<String> = sqlx::query_scalar(
        "SELECT COALESCE(NULLIF(display_name, ''), handle) FROM users WHERE id = $1",
    )
    .bind(user_id)
    .fetch_optional(&mut *db.conn().await?)
    .await?;
    Ok(name.unwrap_or_else(|| "Someone".into()))
}
