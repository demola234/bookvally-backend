DROP INDEX IF EXISTS idx_league_cohorts_open;
ALTER TABLE league_cohorts DROP COLUMN IF EXISTS closed_at;
