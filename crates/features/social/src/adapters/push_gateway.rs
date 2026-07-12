use async_trait::async_trait;
use fcm_service::{FcmMessage, FcmNotification, FcmService, Target};
use persistence::PgPool;
use uuid::Uuid;

use crate::application::ports::PushGateway;

/// No-op push gateway. Used when no FCM credentials are configured (e.g. local dev).
#[derive(Clone)]
pub struct NoopPushGateway;

#[async_trait]
impl PushGateway for NoopPushGateway {
    async fn send(&self, _user_id: Uuid, _title: &str, _body: &str) -> anyhow::Result<()> {
        Ok(())
    }
}

/// Sends pushes via Firebase Cloud Messaging to every registered device token
/// for a user. Device tokens live in the `devices` table, owned by the `auth`
/// feature — read directly via SQL here rather than a cross-feature crate
/// import (per the "features never import features" rule), since this is a
/// single shared Postgres database.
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
    async fn send(&self, user_id: Uuid, title: &str, body: &str) -> anyhow::Result<()> {
        let tokens: Vec<String> = sqlx::query_scalar(
            "SELECT push_token FROM devices WHERE user_id = $1 AND push_token IS NOT NULL",
        )
        .bind(user_id)
        .fetch_all(&self.pool)
        .await?;

        for token in tokens {
            let mut notification = FcmNotification::new();
            notification.set_title(title.to_string());
            notification.set_body(body.to_string());

            let mut message = FcmMessage::new();
            message.set_target(Target::Token(token));
            message.set_notification(Some(notification));

            if let Err(e) = self.client.send_notification(message).await {
                tracing::warn!(user_id = %user_id, error = %e, "fcm push failed for device");
            }
        }

        Ok(())
    }
}
