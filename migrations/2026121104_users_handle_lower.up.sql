-- Handle lookups are case-insensitive (GET /v1/social/users/{handle}).
CREATE INDEX IF NOT EXISTS idx_users_handle_lower ON users (lower(handle));
