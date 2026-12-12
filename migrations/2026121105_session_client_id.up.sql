-- Idempotent session logging: the client sends the same client_session_id on
-- every retry, and a repeat returns the original session instead of a copy.
ALTER TABLE reading_sessions ADD COLUMN client_session_id uuid;

CREATE UNIQUE INDEX uq_reading_sessions_client_id
    ON reading_sessions (user_id, client_session_id)
    WHERE client_session_id IS NOT NULL;
