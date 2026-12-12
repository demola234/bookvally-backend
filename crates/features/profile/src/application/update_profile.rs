use crate::application::ports::ProfileRepository;
use crate::domain::profile::{
    validate_avatar_url, validate_display_name, Profile, ProfileVisibility,
};
use chrono::NaiveDate;
use kernel::AppError;
use uuid::Uuid;

pub struct UpdateProfileInput {
    pub display_name: Option<String>,
    /// `Some(None)` removes the avatar.
    pub avatar_url: Option<Option<String>>,
    pub bio: Option<String>,
    pub pronouns: Option<String>,
    pub location: Option<String>,
    pub banner_url: Option<String>,
    pub visibility: Option<String>,
    pub favorite_genres: Option<String>,
    pub reading_since: Option<String>,
}

pub struct UpdateProfile<R> {
    pub repository: R,
    /// Public URL of the uploads folder (`.../uploads/`); `None` when storage
    /// isn't configured, so avatars can't be set.
    pub avatar_base: Option<String>,
}

impl<R: ProfileRepository> UpdateProfile<R> {
    pub async fn execute(
        &self,
        user_id: Uuid,
        input: UpdateProfileInput,
    ) -> Result<Profile, AppError> {
        let invalid = |m: &str| AppError::UnprocessableEntity(m.to_string());

        // Validate everything before writing anything.
        let display_name = input
            .display_name
            .as_deref()
            .map(validate_display_name)
            .transpose()
            .map_err(invalid)?;
        let avatar_url = match input.avatar_url {
            Some(Some(url)) => {
                let base = self.avatar_base.as_deref().ok_or_else(|| {
                    AppError::ServiceUnavailable("image uploads are not configured".into())
                })?;
                validate_avatar_url(&url, base).map_err(invalid)?;
                Some(Some(url))
            }
            other => other,
        };
        let visibility = input
            .visibility
            .as_deref()
            .map(|v| {
                ProfileVisibility::parse(v)
                    .ok_or_else(|| invalid("visibility must be one of: public, friends, private"))
            })
            .transpose()?;
        let reading_since = input
            .reading_since
            .as_deref()
            .map(|s| {
                NaiveDate::parse_from_str(s, "%Y-%m-%d")
                    .map_err(|_| invalid("invalid reading_since format, use YYYY-MM-DD"))
            })
            .transpose()?;

        let mut profile = self
            .repository
            .find_profile(user_id)
            .await
            .map_err(AppError::internal)?
            .ok_or_else(|| AppError::not_found("profile"))?;

        if display_name.is_some() || avatar_url.is_some() {
            self.repository
                .update_identity(
                    user_id,
                    display_name.as_deref(),
                    avatar_url.as_ref().map(|a| a.as_deref()),
                )
                .await
                .map_err(AppError::internal)?;
            if let Some(name) = display_name {
                profile.display_name = Some(name);
            }
            if let Some(avatar) = avatar_url {
                profile.avatar_url = avatar;
            }
        }

        if let Some(bio) = input.bio {
            profile.update_bio(Some(bio));
        }
        if let Some(p) = input.pronouns {
            profile.update_pronouns(Some(p));
        }
        if let Some(l) = input.location {
            profile.update_location(Some(l));
        }
        if let Some(b) = input.banner_url {
            profile.update_banner_url(Some(b));
        }
        if let Some(g) = input.favorite_genres {
            profile.update_favorite_genres(Some(g));
        }

        if let Some(v) = visibility {
            profile.update_visibility(v);
        }
        if let Some(date) = reading_since {
            profile.update_reading_since(Some(date));
        }

        profile.update_updated_at();

        self.repository
            .upsert_profile(&profile)
            .await
            .map_err(AppError::internal)?;

        Ok(profile)
    }
}
