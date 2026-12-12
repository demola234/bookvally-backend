-- Reading days, streak rollover and stats convert times with
-- `AT TIME ZONE users.timezone`, which errors on an unknown zone name (and
-- one bad row would fail the whole rollover sweep). The API now validates
-- zones on write; this resets any existing value Postgres can't use.
UPDATE users
SET timezone = 'UTC'
WHERE timezone NOT IN (SELECT name FROM pg_timezone_names);
