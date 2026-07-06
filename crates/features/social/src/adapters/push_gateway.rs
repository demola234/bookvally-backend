use async_trait::async_trait;
use uuid::Uuid;

use crate::application::ports::PushGateway;

/// No-op push gateway. Replace with a real FCM/APNs implementation later.
#[derive(Clone)]
pub struct NoopPushGateway;

#[async_trait]
impl PushGateway for NoopPushGateway {
    async fn send(&self, _user_id: Uuid, _title: &str, _body: &str) -> anyhow::Result<()> {
        Ok(())
    }
}
