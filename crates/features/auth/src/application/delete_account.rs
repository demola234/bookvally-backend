use kernel::{AppError, EventEnvelope, UserId};
use messaging::{Outbox, AUTH_EVENTS};

use crate::application::ports::AuthRepository;
use crate::events::{UserDeleted, USER_DELETED};

/// Permanently deletes an account. Run in a transaction: the rows and the
/// `auth.user_deleted` event (which drives storage cleanup) commit together.
pub struct DeleteAccount<R> {
    pub repository: R,
    pub outbox: Outbox,
}

impl<R: AuthRepository> DeleteAccount<R> {
    pub async fn execute(&self, user_id: UserId) -> Result<UserDeleted, AppError> {
        let deleted = self
            .repository
            .delete_account(user_id)
            .await
            .map_err(AppError::internal)?
            .ok_or_else(|| AppError::NotFound("user".into()))?;

        let mut storage_keys = deleted.file_keys;
        storage_keys.extend(deleted.avatar_url.as_deref().and_then(avatar_key));

        let event = UserDeleted {
            user_id: *user_id.as_uuid(),
            storage_keys,
        };
        let user = event.user_id.to_string();
        self.outbox
            .enqueue(
                AUTH_EVENTS,
                &user,
                &EventEnvelope::new(USER_DELETED, event.clone()),
            )
            .await
            .map_err(AppError::internal)?;
        Ok(event)
    }
}

/// The storage key of an avatar uploaded through `/v1/uploads`
/// (`…/uploads/<uuid>.<ext>`); `None` for any other URL.
pub fn avatar_key(url: &str) -> Option<String> {
    let (_, name) = url.rsplit_once("/uploads/")?;
    let (stem, ext) = name.split_once('.')?;
    uuid::Uuid::parse_str(stem).ok()?;
    ext.chars()
        .all(|c| c.is_ascii_alphanumeric())
        .then(|| format!("uploads/{name}"))
}

#[cfg(test)]
mod tests {
    use super::avatar_key;

    #[test]
    fn only_our_uploads_map_to_a_key() {
        let id = "0b6f2c1e-5d0a-4c9e-9a51-0e1f6a1c2b3d";
        assert_eq!(
            avatar_key(&format!("https://cdn.example.com/books/uploads/{id}.jpg")),
            Some(format!("uploads/{id}.jpg"))
        );
        assert_eq!(avatar_key("https://example.com/me.jpg"), None);
        assert_eq!(
            avatar_key("https://cdn.example.com/uploads/../secret.jpg"),
            None
        );
        assert_eq!(
            avatar_key(&format!("https://cdn/uploads/{id}.jpg/../x")),
            None
        );
    }
}
