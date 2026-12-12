DROP INDEX IF EXISTS idx_reminders_enabled;
ALTER TABLE reminders DROP COLUMN IF EXISTS last_sent_on;
