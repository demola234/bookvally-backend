use chrono::{DateTime, Utc};
use uuid::Uuid;

use kernel::AppError;
use messaging::{Outbox, READING_EVENT};

use crate::application::ports::LibraryRepository;
use crate::domain::{ReadingSession, SessionMode};
use crate::events::{ReadingSessionLogged, READING_SESSION_LOGGED};

pub struct LogSessionInput {
    /// Client-generated id, the same on every retry of one session.
    pub client_session_id: Option<Uuid>,
    pub mode: SessionMode,
    pub voice_id: Option<Uuid>,
    pub started_at: DateTime<Utc>,
    pub ended_at: DateTime<Utc>,
    pub pages_read: i32,
    pub minutes: f64,
}

pub struct LogSession<R> {
    pub repository: R,
    /// Must share the repository's transaction so the event is stored iff
    /// the session is.
    pub outbox: Outbox,
}

impl<R: LibraryRepository> LogSession<R> {
    pub async fn execute(
        &self,
        item_id: Uuid,
        user_id: Uuid,
        input: LogSessionInput,
    ) -> Result<(Uuid, bool), AppError> {
        let mut item = self
            .repository
            .find_item(item_id, user_id)
            .await
            .map_err(AppError::internal)?
            .ok_or_else(|| AppError::not_found("library item"))?;

        // A retry of a session already recorded returns the original, without
        // re-validating (it may now be older than the upload window) and
        // without counting it again.
        if let Some(client_id) = input.client_session_id {
            if let Some(existing) = self
                .repository
                .find_session_by_client_id(user_id, client_id)
                .await
                .map_err(AppError::internal)?
            {
                return Ok((existing, false));
            }
        }

        kernel::reading::validate_session_end(input.ended_at, Utc::now())
            .and_then(|_| {
                kernel::reading::validate_session_time(
                    input.started_at,
                    input.ended_at,
                    input.minutes,
                )
            })
            .map_err(AppError::UnprocessableEntity)?;
        let input_ended_at = input.ended_at;
        let input_client_id = input.client_session_id;

        let session = ReadingSession::new(
            user_id,
            item_id,
            input.mode,
            input.voice_id,
            input.started_at,
            Some(input.ended_at),
            input.pages_read,
            input.minutes,
        );

        session
            .validate()
            .map_err(|e| AppError::UnprocessableEntity(e.to_string()))?;

        let (session_id, created) = self
            .repository
            .create_session(&session, input_client_id)
            .await
            .map_err(AppError::internal)?;
        if !created {
            return Ok((session_id, false)); // a concurrent retry won
        }

        item.touch_last_read();
        self.repository
            .update_item(&item)
            .await
            .map_err(AppError::internal)?;

        let event = kernel::EventEnvelope::new(
            READING_SESSION_LOGGED,
            ReadingSessionLogged {
                user_id,
                library_item_id: item_id,
                minutes: session.minutes,
                pages_read: session.pages_read,
                session_mode: session.mode.as_str().to_string(),
                ended_at: input_ended_at,
                logged_at: Utc::now(),
            },
        );

        self.outbox
            .enqueue(READING_EVENT, &user_id.to_string(), &event)
            .await
            .map_err(AppError::internal)?;

        Ok((session_id, true))
    }
}
