DROP INDEX IF EXISTS uq_reading_sessions_client_id;
ALTER TABLE reading_sessions DROP COLUMN IF EXISTS client_session_id;
