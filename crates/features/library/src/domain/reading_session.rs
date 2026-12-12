use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SessionMode {
    Text,
    Tts,
}

impl SessionMode {
    /// `session_mode` enum value ('read' | 'listen'); the API uses "text" | "tts".
    pub fn db_value(&self) -> &'static str {
        match self {
            Self::Text => "read",
            Self::Tts => "listen",
        }
    }

    pub fn from_db_value(s: &str) -> Option<Self> {
        match s {
            "read" => Some(Self::Text),
            "listen" => Some(Self::Tts),
            _ => None,
        }
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Text => "text",
            Self::Tts => "tts",
        }
    }
}

impl TryFrom<String> for SessionMode {
    type Error = anyhow::Error;
    fn try_from(s: String) -> Result<Self, Self::Error> {
        match s.as_str() {
            "text" => Ok(Self::Text),
            "tts" => Ok(Self::Tts),
            _ => Err(anyhow::anyhow!("invalid session_mode: {s}")),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReadingSession {
    pub id: Uuid,
    pub user_id: Uuid,
    pub library_item_id: Uuid,
    pub mode: SessionMode,
    pub voice_id: Option<Uuid>,
    pub started_at: DateTime<Utc>,
    pub ended_at: Option<DateTime<Utc>>,
    pub pages_read: i32,
    pub minutes: f64,
    pub created_at: DateTime<Utc>,
}

impl ReadingSession {
    #[allow(clippy::too_many_arguments)] // plain field-by-field constructor
    pub fn new(
        user_id: Uuid,
        library_item_id: Uuid,
        mode: SessionMode,
        voice_id: Option<Uuid>,
        started_at: DateTime<Utc>,
        ended_at: Option<DateTime<Utc>>,
        pages_read: i32,
        minutes: f64,
    ) -> Self {
        Self {
            id: Uuid::new_v4(),
            user_id,
            library_item_id,
            mode,
            voice_id,
            started_at,
            ended_at,
            pages_read,
            minutes,
            created_at: Utc::now(),
        }
    }

    pub fn validate(&self) -> anyhow::Result<()> {
        if let Some(end) = self.ended_at {
            if end < self.started_at {
                return Err(anyhow::anyhow!("ended_at must be after started_at"));
            }
        }
        if self.pages_read < 0 {
            return Err(anyhow::anyhow!("pages_read cannot be negative"));
        }
        if self.minutes < 0.0 {
            return Err(anyhow::anyhow!("minutes cannot be negative"));
        }
        Ok(())
    }
}

#[cfg(test)]
mod session_mode_tests {
    use super::SessionMode;

    #[test]
    fn api_and_db_values_round_trip() {
        for m in [SessionMode::Text, SessionMode::Tts] {
            assert_eq!(SessionMode::from_db_value(m.db_value()), Some(m.clone()));
            assert_eq!(SessionMode::try_from(m.as_str().to_string()).unwrap(), m);
        }
        assert_eq!(SessionMode::Text.db_value(), "read");
        assert_eq!(SessionMode::Tts.db_value(), "listen");
    }
}
