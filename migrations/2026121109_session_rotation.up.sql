-- A rotated refresh token points at the session that replaced it, so a retry
-- within the grace window can be told apart from a logged-out token.
ALTER TABLE sessions ADD COLUMN replaced_by uuid;

-- Every refresh and logout looks a session up by this hash.
CREATE INDEX IF NOT EXISTS idx_sessions_refresh_token_hash ON sessions (refresh_token_hash);
