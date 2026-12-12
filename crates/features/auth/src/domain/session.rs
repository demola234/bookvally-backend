use chrono::{DateTime, Utc};
use kernel::UserId;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Debug, Clone, sqlx::FromRow, Serialize, Deserialize)]
pub struct Session {
    pub id: Uuid,
    #[sqlx(try_from = "Uuid")]
    pub user_id: UserId,
    pub device_id: Option<Uuid>,
    pub refresh_token_hash: String,
    pub ip_address: Option<String>,
    pub user_agent: Option<String>,
    pub expires_at: DateTime<Utc>,
    pub handle: Option<String>,
    pub revoked_at: Option<DateTime<Utc>>,
    /// Set when the token was rotated (refresh), not when logged out.
    #[sqlx(default)]
    pub replaced_by: Option<Uuid>,
}

impl Session {
    pub fn is_valid(&self) -> bool {
        self.revoked_at.is_none() && self.expires_at > Utc::now()
    }

    pub fn revoke(&mut self) {
        self.revoked_at = Some(Utc::now());
    }

    /// A retry of a token rotated moments ago, e.g. the app lost the
    /// response or two requests refreshed at once. Allowed while the session
    /// that replaced it hasn't been logged out.
    pub fn retry_within_grace(
        &self,
        replacement: Option<&Session>,
        grace_secs: i64,
        now: DateTime<Utc>,
    ) -> bool {
        let rotated_recently = matches!(
            (self.revoked_at, self.replaced_by),
            (Some(at), Some(_)) if now - at <= chrono::Duration::seconds(grace_secs)
        );
        let replacement_alive =
            replacement.is_some_and(|r| r.revoked_at.is_none() || r.replaced_by.is_some());
        rotated_recently && replacement_alive && self.expires_at > now
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn session(revoked_ago: Option<i64>, replaced: bool) -> Session {
        let now = Utc::now();
        Session {
            id: Uuid::new_v4(),
            user_id: UserId::from(Uuid::new_v4()),
            device_id: None,
            refresh_token_hash: String::new(),
            ip_address: None,
            user_agent: None,
            expires_at: now + chrono::Duration::days(1),
            handle: Some("ada".into()),
            revoked_at: revoked_ago.map(|s| now - chrono::Duration::seconds(s)),
            replaced_by: replaced.then(Uuid::new_v4),
        }
    }

    #[test]
    fn grace_covers_only_recent_rotations_with_a_live_successor() {
        let now = Utc::now();
        let live = session(None, false);
        let rotated_on = session(Some(1), true);
        let logged_out = session(Some(1), false);

        assert!(session(Some(5), true).retry_within_grace(Some(&live), 30, now));
        assert!(session(Some(5), true).retry_within_grace(Some(&rotated_on), 30, now));
        assert!(
            !session(Some(31), true).retry_within_grace(Some(&live), 30, now),
            "too late"
        );
        assert!(
            !session(Some(5), false).retry_within_grace(Some(&live), 30, now),
            "logged out"
        );
        assert!(
            !session(Some(5), true).retry_within_grace(Some(&logged_out), 30, now),
            "successor logged out"
        );
        assert!(!session(Some(5), true).retry_within_grace(None, 30, now));
    }
}
