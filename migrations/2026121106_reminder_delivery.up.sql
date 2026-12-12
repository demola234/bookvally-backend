-- Reminder delivery: the local date a reminder last fired, so each one is
-- sent at most once per day in the user's timezone.
ALTER TABLE reminders ADD COLUMN last_sent_on date;

CREATE INDEX idx_reminders_enabled ON reminders (time_local) WHERE enabled;
