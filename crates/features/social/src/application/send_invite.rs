use kernel::AppError;
use uuid::Uuid;

use crate::application::ports::SocialRepository;
use crate::domain::{Invite, InviteChannel};

pub struct SendInvite<R> {
    pub repository: R,
}

impl<R: SocialRepository> SendInvite<R> {
    pub async fn execute(
        &self,
        inviter_id: Uuid,
        channel: InviteChannel,
        invited_email: Option<String>,
    ) -> Result<Invite, AppError> {
        if matches!(channel, InviteChannel::Email) && invited_email.is_none() {
            return Err(AppError::UnprocessableEntity(
                "email channel requires invited_email".into(),
            ));
        }

        self.repository
            .create_invite(inviter_id, channel, invited_email)
            .await
            .map_err(AppError::internal)
    }
}
