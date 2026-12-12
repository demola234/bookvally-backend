use tracing::info;
use uuid::Uuid;

use crate::adapters::PgProfileRepository;
use crate::application::ports::ProfileRepository;

pub struct ProfileEventConsumer {
    pub repository: PgProfileRepository,
}

impl ProfileEventConsumer {
    pub async fn handle_user_registered(
        &self,
        user_id: Uuid,
        handle: String,
    ) -> anyhow::Result<()> {
        // Both inserts skip existing rows: the app may already have changed
        // settings or profile before this event arrived.
        let profile = self.repository.create_default_profile(user_id).await?;
        let settings = self.repository.create_default_settings(user_id).await?;
        info!(user_id = %user_id, handle, profile, settings, "default profile and settings ensured");
        Ok(())
    }
}
