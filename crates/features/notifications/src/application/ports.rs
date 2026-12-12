use async_trait::async_trait;
use chrono::{DateTime, Utc};
use uuid::Uuid;

use crate::domain::{
    Category, CategoryPreference, Notification, NotificationSettings, PushMessage, QuietHours,
};

/// A page request for the inbox, newest first.
#[derive(Debug, Clone, Default)]
pub struct ListQuery {
    pub limit: i64,
    /// Return entries strictly older than this `(created_at, id)`.
    pub before: Option<(DateTime<Utc>, Uuid)>,
    pub unread_only: bool,
    pub category: Option<Category>,
}

/// A change to one category; `None` leaves that flag as it is.
#[derive(Debug, Clone, Copy)]
pub struct PreferenceChange {
    pub category: Category,
    pub in_app: Option<bool>,
    pub push: Option<bool>,
}

#[async_trait]
pub trait NotificationRepository: Send + Sync {
    async fn list(&self, user_id: Uuid, q: &ListQuery) -> anyhow::Result<Vec<Notification>>;

    /// `(unread, unseen)`.
    async fn counts(&self, user_id: Uuid) -> anyhow::Result<(i64, i64)>;

    /// Marks read (and seen). False if the user has no such notification.
    async fn mark_read(&self, id: Uuid, user_id: Uuid) -> anyhow::Result<bool>;

    /// Marks everything created at or before `before` read; returns how many changed.
    async fn mark_all_read(&self, user_id: Uuid, before: DateTime<Utc>) -> anyhow::Result<u64>;

    /// Marks everything created at or before `up_to` seen; returns how many changed.
    async fn mark_seen(&self, user_id: Uuid, up_to: DateTime<Utc>) -> anyhow::Result<u64>;

    /// False if the user has no such notification.
    async fn delete(&self, id: Uuid, user_id: Uuid) -> anyhow::Result<bool>;

    async fn preference(
        &self,
        user_id: Uuid,
        category: Category,
    ) -> anyhow::Result<CategoryPreference>;

    async fn settings(&self, user_id: Uuid) -> anyhow::Result<NotificationSettings>;

    /// `quiet_hours`: `None` leaves them, `Some(None)` clears them.
    async fn update_settings(
        &self,
        user_id: Uuid,
        changes: &[PreferenceChange],
        quiet_hours: Option<Option<QuietHours>>,
    ) -> anyhow::Result<NotificationSettings>;
}

#[async_trait]
pub trait PushGateway: Send + Sync + 'static {
    async fn send(&self, user_id: Uuid, message: &PushMessage) -> anyhow::Result<()>;
}
