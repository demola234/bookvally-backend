//! Commands on `notification.command`. Unlike domain events these are
//! addressed to the push dispatcher: "send this to that user".

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::domain::PushMessage;

pub const PUSH_REQUESTED: &str = "notification.push_requested";

/// Send `message` to every device `user_id` has registered.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PushRequested {
    pub user_id: Uuid,
    pub message: PushMessage,
}
