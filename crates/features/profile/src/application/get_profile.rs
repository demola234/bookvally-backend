use crate::application::ports::ProfileRepository;
use crate::domain::profile::Profile;
use kernel::AppError;
use uuid::Uuid;

pub struct GetProfile<R> {
    pub repository: R,
}

impl<R: ProfileRepository> GetProfile<R> {
    pub async fn execute(&self, user_id: Uuid) -> Result<Profile, AppError> {
        self.repository
            .find_profile(user_id)
            .await
            .map_err(AppError::internal)?
            .ok_or_else(|| AppError::not_found("profile"))
    }
}

pub struct GetPublicProfile<R> {
    pub repository: R,
}

impl<R: ProfileRepository> GetPublicProfile<R> {
    /// Another user's profile if `viewer` may see it (signed out: public only).
    /// Hidden and missing both return not-found.
    pub async fn execute(&self, viewer: Option<Uuid>, handle: String) -> Result<Profile, AppError> {
        let not_found = || AppError::not_found("profile");

        let Some(viewer) = viewer else {
            return self
                .repository
                .find_public_profile(&handle)
                .await
                .map_err(AppError::internal)?
                .ok_or_else(not_found);
        };

        let profile = self
            .repository
            .find_profile_by_handle(&handle)
            .await
            .map_err(AppError::internal)?
            .ok_or_else(not_found)?;
        let visible = self
            .repository
            .can_view(viewer, profile.user_id)
            .await
            .map_err(AppError::internal)?;
        if visible {
            Ok(profile)
        } else {
            Err(not_found())
        }
    }
}
