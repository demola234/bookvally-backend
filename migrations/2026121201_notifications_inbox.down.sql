DROP TABLE IF EXISTS notification_settings;
DROP TABLE IF EXISTS notification_preferences;

DROP INDEX IF EXISTS idx_notifications_user_unread;
CREATE INDEX IF NOT EXISTS idx_notifications_user_read ON notifications (user_id, read_at);
DROP INDEX IF EXISTS idx_notifications_user_feed;
CREATE INDEX IF NOT EXISTS idx_notifications_user_created ON notifications (user_id, created_at);

ALTER TABLE notifications
    DROP CONSTRAINT IF EXISTS uq_notifications_user_dedupe,
    DROP COLUMN IF EXISTS dedupe_key,
    DROP COLUMN IF EXISTS seen_at;

-- Postgres can't drop an enum value; 'reading_reminder' stays in
-- notification_type (harmless). Rows using it are removed so older code that
-- reads type::text sees only values it knows.
DELETE FROM notifications WHERE type::text = 'reading_reminder';
