use async_trait::async_trait;
use uuid::Uuid;

use crate::domain::{profile::Profile, reminder::Reminder, settings::UserSettings};

#[async_trait]
pub trait ProfileRepository: Send + Sync {
    // profile
    async fn find_profile(&self, user_id: Uuid) -> anyhow::Result<Option<Profile>>;
    async fn find_public_profile(&self, handle: &str) -> anyhow::Result<Option<Profile>>;
    async fn upsert_profile(&self, profile: &Profile) -> anyhow::Result<()>;
    async fn find_profile_by_handle(&self, handle: &str) -> anyhow::Result<Option<Profile>>;
    /// Inserts the default profile row; false if the user already has one.
    async fn create_default_profile(&self, user_id: Uuid) -> anyhow::Result<bool>;
    /// Updates the name and avatar kept on `users`. `None` leaves a field as
    /// is; `Some(None)` clears the avatar.
    async fn update_identity(
        &self,
        user_id: Uuid,
        display_name: Option<&str>,
        avatar_url: Option<Option<&str>>,
    ) -> anyhow::Result<()>;
    async fn delete_profile(&self, user_id: Uuid) -> anyhow::Result<()>;
    /// Whether `viewer` may see `owner`'s profile (`persistence::can_view_user`).
    async fn can_view(&self, viewer: Uuid, owner: Uuid) -> anyhow::Result<bool>;

    // settings
    async fn find_settings(&self, user_id: Uuid) -> anyhow::Result<Option<UserSettings>>;
    async fn upsert_settings(&self, settings: &UserSettings) -> anyhow::Result<()>;
    /// Inserts default settings unless the user already has a row, so it never
    /// overwrites changes made before the registration event was handled.
    async fn create_default_settings(&self, user_id: Uuid) -> anyhow::Result<bool>;
    /// Whether `name` is a timezone Postgres recognises (IANA name).
    async fn is_valid_timezone(&self, name: &str) -> anyhow::Result<bool>;

    // reminders
    async fn list_reminders(&self, user_id: Uuid) -> anyhow::Result<Vec<Reminder>>;
    async fn create_reminder(&self, reminder: &Reminder) -> anyhow::Result<Uuid>;
    async fn update_reminder(&self, reminder: &Reminder) -> anyhow::Result<()>;
    async fn delete_reminder(&self, reminder_id: Uuid, user_id: Uuid) -> anyhow::Result<()>;
}
