//! Turns domain events into notifications. Each event is applied once
//! (`process_once`); the rows and their push commands commit together.

use persistence::{process_once, Db, PgPool};
use serde_json::json;
use tracing::info;
use uuid::Uuid;

use crate::application::notify::{notify, NewNotification};
use crate::domain::NotificationKind as Kind;

/// Name recorded in `processed_events`; must stay stable across releases.
pub const CONSUMER_NAME: &str = "notifications";

/// Events older than this don't notify, so a fresh consumer group or a
/// backlog doesn't flood users with stale notifications.
pub const MAX_EVENT_AGE: chrono::Duration = chrono::Duration::hours(24);

pub fn is_stale(occurred_at: chrono::DateTime<chrono::Utc>) -> bool {
    chrono::Utc::now() - occurred_at > MAX_EVENT_AGE
}

pub struct NotificationsConsumer {
    pub pool: PgPool,
}

impl NotificationsConsumer {
    /// `friend.requested`: tell the recipient.
    pub async fn friend_requested(
        &self,
        event_id: Uuid,
        requester: Uuid,
        addressee: Uuid,
    ) -> anyhow::Result<bool> {
        self.once(event_id, |db| async move {
            let name = display_name(&db, requester).await?;
            let n = NewNotification::new(
                addressee,
                Kind::FriendRequest,
                "New friend request",
                format!("{name} wants to be friends"),
            )
            .actor(requester);
            notify(&db, n).await?;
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
        self.once(event_id, |db| async move {
            let name = display_name(&db, addressee).await?;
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
            let n = NewNotification::new(requester, Kind::FriendAccepted, title, body)
                .actor(addressee)
                .payload(via_invite.then(|| json!({ "viaInvite": true })));
            notify(&db, n).await?;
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
        self.once(event_id, |db| async move {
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
                let n = NewNotification::new(
                    friend,
                    Kind::FriendFinishedBook,
                    format!("{name} finished a book"),
                    format!("{name} just finished {title}"),
                )
                .actor(user_id)
                .book(book_id)
                .group(
                    format!("{}:{book_id}", Kind::FriendFinishedBook.as_str()),
                    format!("{name} and {{others}} finished a book"),
                    format!("{name} and {{others}} just finished {title}"),
                );
                notify(&db, n).await?;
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
        self.once(event_id, |db| async move {
            let body = format!("You earned {name}");
            let n = NewNotification::new(
                user_id,
                Kind::AchievementUnlocked,
                "Achievement unlocked",
                body,
            )
            .payload(Some(
                json!({ "achievementCode": code, "achievementName": name }),
            ));
            notify(&db, n).await?;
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
        self.once(event_id, |db| async move {
            let n = NewNotification::new(
                user_id,
                Kind::ImportComplete,
                "Your book is ready",
                format!("{title} has been imported and is ready to read"),
            )
            .book(book_id)
            .payload(library_item_id.map(|id| json!({ "libraryItemId": id })));
            notify(&db, n).await?;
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
        self.once(event_id, |db| async move {
            let (kind, title, body) = if promoted {
                (
                    Kind::LeaguePromoted,
                    "Promoted!",
                    format!("You finished #{rank} and moved up to the {next_league_name} League"),
                )
            } else {
                (
                    Kind::LeagueDemoted,
                    "League update",
                    format!("You finished #{rank} and moved to the {next_league_name} League"),
                )
            };
            let n = NewNotification::new(user_id, kind, title, body)
                .payload(Some(json!({ "rank": rank, "league": next_league_name })));
            notify(&db, n).await?;
            Ok(())
        })
        .await
    }

    /// Applies `work` at most once per event.
    async fn once<F, Fut>(&self, event_id: Uuid, work: F) -> anyhow::Result<bool>
    where
        F: FnOnce(Db) -> Fut,
        Fut: std::future::Future<Output = anyhow::Result<()>>,
    {
        let applied = process_once(&self.pool, CONSUMER_NAME, event_id, work).await?;
        if applied {
            info!(%event_id, "notifications created");
        }
        Ok(applied)
    }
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
