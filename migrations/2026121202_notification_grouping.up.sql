-- Grouped notifications ("Ada and 2 others finished Dune") and retention.

ALTER TABLE notifications
    -- Notifications with the same key merge into the user's unread one.
    ADD COLUMN group_key text,
    -- Everyone who triggered it, newest first; actor_id is the newest.
    ADD COLUMN actor_ids uuid[] NOT NULL DEFAULT '{}';

UPDATE notifications SET actor_ids = ARRAY[actor_id] WHERE actor_id IS NOT NULL;

-- At most one open (unread) notification per group, so merging is a single
-- atomic upsert. Once read or deleted, the next event starts a new one.
CREATE UNIQUE INDEX uq_notifications_open_group
    ON notifications (user_id, group_key)
    WHERE group_key IS NOT NULL AND read_at IS NULL;

-- Retention sweep: oldest first across all users.
CREATE INDEX idx_notifications_created_at ON notifications (created_at);
