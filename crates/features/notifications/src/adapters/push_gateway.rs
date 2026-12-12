use async_trait::async_trait;
use fcm_service::{
    AndroidConfig, AndroidNotification, ApnsConfig, FcmMessage, FcmNotification, FcmService, Target,
};
use persistence::PgPool;
use uuid::Uuid;

use crate::application::ports::PushGateway;
use crate::domain::PushMessage;

/// No-op push gateway. Used when no FCM credentials are configured (e.g. local dev).
#[derive(Clone)]
pub struct NoopPushGateway;

#[async_trait]
impl PushGateway for NoopPushGateway {
    async fn send(&self, _user_id: Uuid, _message: &PushMessage) -> anyhow::Result<()> {
        Ok(())
    }
}

/// Sends pushes via FCM to every device token a user has registered. Tokens
/// are read from `devices` (owned by auth) via SQL, since features don't
/// import each other.
#[derive(Clone)]
pub struct FcmPushGateway {
    client: std::sync::Arc<FcmService>,
    pool: PgPool,
}

impl FcmPushGateway {
    pub fn new(service_account_path: &str, pool: PgPool) -> Self {
        Self {
            client: std::sync::Arc::new(FcmService::new(service_account_path)),
            pool,
        }
    }
}

#[async_trait]
impl PushGateway for FcmPushGateway {
    async fn send(&self, user_id: Uuid, message: &PushMessage) -> anyhow::Result<()> {
        let tokens: Vec<String> = sqlx::query_scalar(
            "SELECT push_token FROM devices WHERE user_id = $1 AND push_token IS NOT NULL",
        )
        .bind(user_id)
        .fetch_all(&self.pool)
        .await?;

        for token in tokens {
            let sent_to = token.clone();
            let fcm = fcm_message(token, message);

            // The crate's error isn't Send, so keep only its text across awaits.
            let failed = self
                .client
                .send_notification(fcm)
                .await
                .err()
                .map(|e| e.to_string());
            if let Some(error) = failed {
                // The app was uninstalled or the token rotated: stop sending to it.
                if is_dead_token(&error) {
                    sqlx::query("DELETE FROM devices WHERE push_token = $1")
                        .bind(&sent_to)
                        .execute(&self.pool)
                        .await?;
                    tracing::info!(user_id = %user_id, "removed unregistered push token");
                } else {
                    tracing::warn!(user_id = %user_id, error, "fcm push failed for device");
                }
            }
        }

        Ok(())
    }
}

/// The FCM request for one device. A collapse key becomes Android's
/// `collapse_key` and notification `tag` (replaces a shown notification) and
/// APNs' `apns-collapse-id` header.
fn fcm_message(token: String, message: &PushMessage) -> FcmMessage {
    let mut notification = FcmNotification::new();
    notification.set_title(message.title.clone());
    notification.set_body(message.body.clone());

    let mut fcm = FcmMessage::new();
    fcm.set_target(Target::Token(token));
    fcm.set_notification(Some(notification));
    if !message.data.is_empty() {
        fcm.set_data(Some(message.data.clone().into_iter().collect()));
    }

    if let Some(key) = &message.collapse_key {
        let mut android_notification = AndroidNotification::new();
        android_notification.set_title(Some(message.title.clone()));
        android_notification.set_body(Some(message.body.clone()));
        android_notification.set_tag(Some(key.clone()));
        let mut android = AndroidConfig::new();
        android.set_collapse_key(Some(key.clone()));
        android.set_notification(Some(android_notification));
        fcm.set_android(Some(android));

        let mut apns = ApnsConfig::new();
        apns.set_headers(Some([("apns-collapse-id".to_string(), key.clone())].into()));
        fcm.set_apns(Some(apns));
    }
    fcm
}

/// FCM v1 answers `UNREGISTERED` for tokens that will never work again.
fn is_dead_token(error: &str) -> bool {
    error.contains("UNREGISTERED")
}

#[cfg(test)]
mod tests {
    use super::{fcm_message, is_dead_token};
    use crate::domain::PushMessage;

    fn message(collapse_key: Option<&str>) -> PushMessage {
        PushMessage {
            title: "Ada and 1 other finished a book".into(),
            body: "Ada and 1 other just finished Dune".into(),
            data: [("kind".to_string(), "friend_finished_book".to_string())].into(),
            collapse_key: collapse_key.map(str::to_string),
        }
    }

    #[test]
    fn collapse_key_reaches_android_and_apns() {
        let json = serde_json::to_value(fcm_message("tok".into(), &message(Some("k1")))).unwrap();
        assert_eq!(json["android"]["collapse_key"], "k1");
        assert_eq!(json["android"]["notification"]["tag"], "k1");
        assert_eq!(
            json["android"]["notification"]["title"],
            "Ada and 1 other finished a book"
        );
        assert_eq!(json["apns"]["headers"]["apns-collapse-id"], "k1");
        assert_eq!(
            json["notification"]["body"],
            "Ada and 1 other just finished Dune"
        );
        assert_eq!(json["data"]["kind"], "friend_finished_book");
    }

    #[test]
    fn no_collapse_key_no_platform_config() {
        let json = serde_json::to_value(fcm_message("tok".into(), &message(None))).unwrap();
        assert!(json["android"].is_null());
        assert!(json["apns"].is_null());
    }

    #[test]
    fn only_unregistered_tokens_are_dead() {
        assert!(is_dead_token(
            r#"Failed to send notification: "{\"error\": {\"code\": 404, \"details\": [{\"errorCode\": \"UNREGISTERED\"}]}}""#
        ));
        assert!(!is_dead_token(
            "Failed to send notification: INVALID_ARGUMENT"
        ));
        assert!(!is_dead_token("error sending request: timed out"));
    }
}
