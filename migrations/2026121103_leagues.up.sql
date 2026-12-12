-- League definitions are reference data the weekly league cycle depends on,
-- so every environment needs them (previously only scripts/seed_dev.sql had
-- them). Upsert by level: safe to re-run.
INSERT INTO leagues (name, level, promote_count, demote_count) VALUES
    ('Bronze',  1, 10, 0),
    ('Silver',  2, 10, 5),
    ('Gold',    3, 10, 5),
    ('Diamond', 4, 10, 5),
    ('Legend',  5,  0, 5)
ON CONFLICT (level) DO UPDATE SET
    name          = EXCLUDED.name,
    promote_count = EXCLUDED.promote_count,
    demote_count  = EXCLUDED.demote_count;

-- Set when the weekly close has ranked a cohort and decided promotions, so
-- each week is closed exactly once.
ALTER TABLE league_cohorts ADD COLUMN closed_at timestamptz;

CREATE INDEX idx_league_cohorts_open ON league_cohorts (week_start) WHERE closed_at IS NULL;
