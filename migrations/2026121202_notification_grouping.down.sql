DROP INDEX IF EXISTS idx_notifications_created_at;
DROP INDEX IF EXISTS uq_notifications_open_group;
ALTER TABLE notifications
    DROP COLUMN IF EXISTS actor_ids,
    DROP COLUMN IF EXISTS group_key;
