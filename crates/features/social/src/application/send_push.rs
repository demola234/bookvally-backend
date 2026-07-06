use kernel::AppError;
use uuid::Uuid;

use crate::application::ports::PushGateway;

pub struct SendPush<P> {
    pub gateway: P,
}

impl<P: PushGateway> SendPush<P> {
    pub async fn execute(
        &self,
        user_id: Uuid,
        title: String,
        body: String,
    ) -> Result<(), AppError> {
        self.gateway
            .send(user_id, &title, &body)
            .await
            .map_err(AppError::internal)
    }
}
