use serde::{Deserialize, Serialize};
use uuid::Uuid;

pub const USER_REGISTERED: &str = "auth.user_registered";
pub const USER_LOGGED_IN: &str = "auth.user_logged_in";
pub const USER_DELETED: &str = "auth.user_deleted";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UserRegistered {
    pub user_id: Uuid,
    pub handle: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UserLoggedIn {
    pub user_id: Uuid,
}

/// The account and its rows are gone; consumers clean up what lives elsewhere.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UserDeleted {
    pub user_id: Uuid,
    /// Storage objects the user owned: imported book files and their avatar.
    pub storage_keys: Vec<String>,
}
