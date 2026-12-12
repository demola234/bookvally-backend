-- In-app notification inbox: paging, badges, dedupe, per-category preferences
-- and quiet hours. Owned by the notifications feature.

-- Reminder pushes already send kind "reading_reminder"; store them under it.
ALTER TYPE notification_type ADD VALUE IF NOT EXISTS 'reading_reminder';

ALTER TABLE notifications
    -- Badge cleared (inbox opened); read_at is set when the item is opened.
    ADD COLUMN seen_at    timestamptz,
    -- Lets scheduled producers (no event id) create a notification at most once.
    ADD COLUMN dedupe_key text,
    ADD CONSTRAINT uq_notifications_user_dedupe UNIQUE (user_id, dedupe_key);

UPDATE notifications SET seen_at = read_at WHERE read_at IS NOT NULL;

-- Keyset paging: newest first, id breaks timestamp ties.
DROP INDEX IF EXISTS idx_notifications_user_created;
CREATE INDEX idx_notifications_user_feed ON notifications (user_id, created_at DESC, id DESC);

-- Unread counts and "unread only" lists.
DROP INDEX IF EXISTS idx_notifications_user_read;
CREATE INDEX idx_notifications_user_unread ON notifications (user_id) WHERE read_at IS NULL;

-- Overrides only: a missing row means the category's defaults (both on).
CREATE TABLE notification_preferences (
    user_id    uuid        NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    category   text        NOT NULL
               CHECK (category IN ('social', 'reminders', 'achievements', 'library')),
    in_app     boolean     NOT NULL DEFAULT true,
    push       boolean     NOT NULL DEFAULT true,
    updated_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (user_id, category)
);

-- Quiet hours are in the user's local time (users.timezone); may wrap midnight.
CREATE TABLE notification_settings (
    user_id           uuid        PRIMARY KEY REFERENCES users (id) ON DELETE CASCADE,
    quiet_hours_start time,
    quiet_hours_end   time,
    updated_at        timestamptz NOT NULL DEFAULT now(),
    CONSTRAINT ck_notification_quiet_hours CHECK (
        (quiet_hours_start IS NULL AND quiet_hours_end IS NULL)
        OR (quiet_hours_start IS NOT NULL AND quiet_hours_end IS NOT NULL
            AND quiet_hours_start <> quiet_hours_end)
    )
);
