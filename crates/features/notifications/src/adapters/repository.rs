use async_trait::async_trait;
use chrono::{DateTime, NaiveTime, Utc};
use persistence::{Db, PgPool};
use serde_json::Value;
use uuid::Uuid;

use crate::application::notify::NewNotification;
use crate::application::ports::{ListQuery, NotificationRepository, PreferenceChange};
use crate::domain::{Category, CategoryPreference, Notification, NotificationSettings, QuietHours};

const COLUMNS: &str = "id, user_id, type::text AS kind, actor_id, actor_ids, book_id, payload, \
                       group_key, read_at, seen_at, created_at";

#[derive(Clone)]
pub struct PgNotificationRepository {
    db: Db,
}

impl PgNotificationRepository {
    pub fn new(pool: PgPool) -> Self {
        Self { db: pool.into() }
    }

    /// Runs on `db`, e.g. a transaction shared with other writes.
    pub fn with_db(db: Db) -> Self {
        Self { db }
    }

    /// Stores `n`. With a group key it merges into the user's unread
    /// notification of that group, if any. `None` when the user already has
    /// a notification with the same dedupe key.
    pub async fn insert(&self, n: &NewNotification) -> anyhow::Result<Option<Notification>> {
        if let Some(group) = &n.group {
            return self.upsert_group(n, &group.key).await.map(Some);
        }
        let row: Option<NotificationRow> = sqlx::query_as(&format!(
            "INSERT INTO notifications (user_id, type, actor_id, book_id, payload, dedupe_key)
             VALUES ($1, $2::text::notification_type, $3, $4, $5, $6)
             ON CONFLICT (user_id, dedupe_key) DO NOTHING
             RETURNING {COLUMNS}"
        ))
        .bind(n.user_id)
        .bind(n.kind.as_str())
        .bind(n.actor_id)
        .bind(n.book_id)
        .bind(&n.payload)
        .bind(&n.dedupe_key)
        .fetch_optional(&mut *self.db.conn().await?)
        .await?;
        Ok(row.map(Notification::from))
    }

    /// One statement, so concurrent events of a group can't create two open
    /// notifications (`uq_notifications_open_group`). A merge records the new
    /// actor, moves the notification to the top and makes it unseen again.
    async fn upsert_group(&self, n: &NewNotification, key: &str) -> anyhow::Result<Notification> {
        let row: NotificationRow = sqlx::query_as(&format!(
            "INSERT INTO notifications (user_id, type, actor_id, actor_ids, book_id, payload, group_key)
             VALUES ($1, $2::text::notification_type, $3,
                     CASE WHEN $3::uuid IS NULL THEN '{{}}'::uuid[] ELSE ARRAY[$3::uuid] END,
                     $4, $5, $6)
             ON CONFLICT (user_id, group_key) WHERE group_key IS NOT NULL AND read_at IS NULL
             DO UPDATE SET
                 actor_id   = COALESCE(EXCLUDED.actor_id, notifications.actor_id),
                 actor_ids  = CASE
                     WHEN EXCLUDED.actor_id IS NULL THEN notifications.actor_ids
                     ELSE array_prepend(EXCLUDED.actor_id,
                                        array_remove(notifications.actor_ids, EXCLUDED.actor_id))
                 END,
                 book_id    = COALESCE(EXCLUDED.book_id, notifications.book_id),
                 payload    = EXCLUDED.payload,
                 created_at = now(),
                 seen_at    = NULL
             RETURNING {COLUMNS}"
        ))
        .bind(n.user_id)
        .bind(n.kind.as_str())
        .bind(n.actor_id)
        .bind(n.book_id)
        .bind(&n.payload)
        .bind(key)
        .fetch_one(&mut *self.db.conn().await?)
        .await?;
        Ok(row.into())
    }
}

#[derive(sqlx::FromRow)]
struct NotificationRow {
    id: Uuid,
    user_id: Uuid,
    kind: String,
    actor_id: Option<Uuid>,
    actor_ids: Vec<Uuid>,
    book_id: Option<Uuid>,
    payload: Option<Value>,
    group_key: Option<String>,
    read_at: Option<DateTime<Utc>>,
    seen_at: Option<DateTime<Utc>>,
    created_at: DateTime<Utc>,
}

impl From<NotificationRow> for Notification {
    fn from(r: NotificationRow) -> Self {
        Self {
            id: r.id,
            user_id: r.user_id,
            kind: r.kind,
            actor_id: r.actor_id,
            actor_ids: r.actor_ids,
            book_id: r.book_id,
            payload: r.payload,
            group_key: r.group_key,
            read_at: r.read_at,
            seen_at: r.seen_at,
            created_at: r.created_at,
        }
    }
}

#[async_trait]
impl NotificationRepository for PgNotificationRepository {
    async fn list(&self, user_id: Uuid, q: &ListQuery) -> anyhow::Result<Vec<Notification>> {
        let kinds: Option<Vec<&str>> = q.category.map(Category::kinds);
        let (before_at, before_id) = q.before.unzip();
        let rows: Vec<NotificationRow> = sqlx::query_as(&format!(
            "SELECT {COLUMNS}
             FROM notifications
             WHERE user_id = $1
               AND ($2 = false OR read_at IS NULL)
               AND ($3::text[] IS NULL OR type::text = ANY($3))
               AND ($4::timestamptz IS NULL OR (created_at, id) < ($4, $5))
             ORDER BY created_at DESC, id DESC
             LIMIT $6"
        ))
        .bind(user_id)
        .bind(q.unread_only)
        .bind(kinds)
        .bind(before_at)
        .bind(before_id)
        .bind(q.limit)
        .fetch_all(&mut *self.db.conn().await?)
        .await?;
        Ok(rows.into_iter().map(Notification::from).collect())
    }

    async fn counts(&self, user_id: Uuid) -> anyhow::Result<(i64, i64)> {
        Ok(sqlx::query_as(
            "SELECT count(*) FILTER (WHERE read_at IS NULL),
                    count(*) FILTER (WHERE seen_at IS NULL)
             FROM notifications
             WHERE user_id = $1 AND (read_at IS NULL OR seen_at IS NULL)",
        )
        .bind(user_id)
        .fetch_one(&mut *self.db.conn().await?)
        .await?)
    }

    async fn mark_read(&self, id: Uuid, user_id: Uuid) -> anyhow::Result<bool> {
        let n = sqlx::query(
            "UPDATE notifications
             SET read_at = COALESCE(read_at, now()), seen_at = COALESCE(seen_at, now())
             WHERE id = $1 AND user_id = $2",
        )
        .bind(id)
        .bind(user_id)
        .execute(&mut *self.db.conn().await?)
        .await?
        .rows_affected();
        Ok(n == 1)
    }

    async fn mark_all_read(&self, user_id: Uuid, before: DateTime<Utc>) -> anyhow::Result<u64> {
        Ok(sqlx::query(
            "UPDATE notifications
             SET read_at = now(), seen_at = COALESCE(seen_at, now())
             WHERE user_id = $1 AND read_at IS NULL AND created_at <= $2",
        )
        .bind(user_id)
        .bind(before)
        .execute(&mut *self.db.conn().await?)
        .await?
        .rows_affected())
    }

    async fn mark_seen(&self, user_id: Uuid, up_to: DateTime<Utc>) -> anyhow::Result<u64> {
        Ok(sqlx::query(
            "UPDATE notifications SET seen_at = now()
             WHERE user_id = $1 AND seen_at IS NULL AND created_at <= $2",
        )
        .bind(user_id)
        .bind(up_to)
        .execute(&mut *self.db.conn().await?)
        .await?
        .rows_affected())
    }

    async fn delete(&self, id: Uuid, user_id: Uuid) -> anyhow::Result<bool> {
        let n = sqlx::query("DELETE FROM notifications WHERE id = $1 AND user_id = $2")
            .bind(id)
            .bind(user_id)
            .execute(&mut *self.db.conn().await?)
            .await?
            .rows_affected();
        Ok(n == 1)
    }

    async fn preference(
        &self,
        user_id: Uuid,
        category: Category,
    ) -> anyhow::Result<CategoryPreference> {
        let row: Option<(bool, bool)> = sqlx::query_as(
            "SELECT in_app, push FROM notification_preferences
             WHERE user_id = $1 AND category = $2",
        )
        .bind(user_id)
        .bind(category.as_str())
        .fetch_optional(&mut *self.db.conn().await?)
        .await?;
        Ok(match row {
            Some((in_app, push)) => CategoryPreference {
                category,
                in_app,
                push,
            },
            None => CategoryPreference::default_for(category),
        })
    }

    async fn settings(&self, user_id: Uuid) -> anyhow::Result<NotificationSettings> {
        let mut conn = self.db.conn().await?;
        let rows: Vec<(String, bool, bool)> = sqlx::query_as(
            "SELECT category, in_app, push FROM notification_preferences WHERE user_id = $1",
        )
        .bind(user_id)
        .fetch_all(&mut *conn)
        .await?;
        let quiet: Option<(Option<NaiveTime>, Option<NaiveTime>)> = sqlx::query_as(
            "SELECT quiet_hours_start, quiet_hours_end FROM notification_settings WHERE user_id = $1",
        )
        .bind(user_id)
        .fetch_optional(&mut *conn)
        .await?;

        let categories = Category::ALL
            .into_iter()
            .map(|c| {
                rows.iter()
                    .find(|(name, ..)| name == c.as_str())
                    .map(|&(_, in_app, push)| CategoryPreference {
                        category: c,
                        in_app,
                        push,
                    })
                    .unwrap_or_else(|| CategoryPreference::default_for(c))
            })
            .collect();
        let quiet_hours = quiet
            .and_then(|(s, e)| s.zip(e))
            .and_then(|(s, e)| QuietHours::new(s, e));
        Ok(NotificationSettings {
            categories,
            quiet_hours,
        })
    }

    async fn update_settings(
        &self,
        user_id: Uuid,
        changes: &[PreferenceChange],
        quiet_hours: Option<Option<QuietHours>>,
    ) -> anyhow::Result<NotificationSettings> {
        {
            let mut conn = self.db.conn().await?;
            for c in changes {
                sqlx::query(
                    "INSERT INTO notification_preferences (user_id, category, in_app, push)
                     VALUES ($1, $2, COALESCE($3, true), COALESCE($4, true))
                     ON CONFLICT (user_id, category) DO UPDATE SET
                         in_app = COALESCE($3, notification_preferences.in_app),
                         push = COALESCE($4, notification_preferences.push),
                         updated_at = now()",
                )
                .bind(user_id)
                .bind(c.category.as_str())
                .bind(c.in_app)
                .bind(c.push)
                .execute(&mut *conn)
                .await?;
            }
            if let Some(q) = quiet_hours {
                sqlx::query(
                    "INSERT INTO notification_settings (user_id, quiet_hours_start, quiet_hours_end)
                     VALUES ($1, $2, $3)
                     ON CONFLICT (user_id) DO UPDATE SET
                         quiet_hours_start = $2, quiet_hours_end = $3, updated_at = now()",
                )
                .bind(user_id)
                .bind(q.map(|q| q.start))
                .bind(q.map(|q| q.end))
                .execute(&mut *conn)
                .await?;
            }
        }
        self.settings(user_id).await
    }
}
