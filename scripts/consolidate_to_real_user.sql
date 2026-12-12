-- ============================================================
-- scripts/consolidate_to_real_user.sql
-- One-time restructuring: moves the bulk of the mock data generated
-- by seed_dev.sql (currently spread across 10 "filler" test users)
-- onto ONE real user, then deletes those now-empty filler users.
--
-- The 6 "hero" users (alice, ben, carla, dan, ella, finn) are kept
-- alive as a small social circle for friends/leaderboard testing.
--
-- Handles the unique-per-user constraints (library_items, daily_activity,
-- user_achievements, plan_subscriptions, weekly/monthly summaries, ...)
-- by picking one winner per conflicting key and recomputing every
-- aggregate/derived table from scratch afterward, rather than trying
-- to merge rows that would violate a constraint.
--
-- Usage:
--   psql "$DATABASE_URL" -v ON_ERROR_STOP=1 -v target_user_id='<uuid>' -f scripts/consolidate_to_real_user.sql
-- ============================================================

BEGIN;

SELECT set_config('bookvally.target_user_id', :'target_user_id', false);

CREATE TEMP TABLE tmp_filler_ids AS
SELECT id, handle FROM users
WHERE handle IN ('grace','hugo','isla','jamal','kira','leo','maya','noah','opal','quinn');

CREATE TEMP TABLE tmp_reassigned_li (id uuid PRIMARY KEY);

-- ================================================================
-- 1. LIBRARY ITEMS — for each book the target doesn't already have,
--    take the best filler-owned copy (finished > reading > abandoned
--    > queued) and reassign it. Caps out at 36 (the full catalog).
-- ================================================================
DO $$
DECLARE
  target uuid := current_setting('bookvally.target_user_id')::uuid;
  rec RECORD;
BEGIN
  FOR rec IN
    SELECT DISTINCT ON (li.book_id) li.id
    FROM library_items li
    WHERE li.user_id IN (SELECT id FROM tmp_filler_ids)
      AND li.book_id NOT IN (SELECT book_id FROM library_items WHERE user_id = target)
    ORDER BY li.book_id,
             CASE li.status WHEN 'finished' THEN 0 WHEN 'reading' THEN 1 WHEN 'abandoned' THEN 2 ELSE 3 END,
             li.id
  LOOP
    UPDATE library_items SET user_id = target WHERE id = rec.id;
    INSERT INTO tmp_reassigned_li VALUES (rec.id);
  END LOOP;
END $$;

UPDATE reading_sessions SET user_id = current_setting('bookvally.target_user_id')::uuid
WHERE library_item_id IN (SELECT id FROM tmp_reassigned_li);

UPDATE highlights SET user_id = current_setting('bookvally.target_user_id')::uuid
WHERE library_item_id IN (SELECT id FROM tmp_reassigned_li);

-- ================================================================
-- 2. XP EVENTS, NOTIFICATIONS, BOOK FILES — no per-user unique
--    constraints, safe to bulk-reassign from all filler users.
-- ================================================================
UPDATE xp_events SET user_id = current_setting('bookvally.target_user_id')::uuid
WHERE user_id IN (SELECT id FROM tmp_filler_ids);

UPDATE notifications SET user_id = current_setting('bookvally.target_user_id')::uuid
WHERE user_id IN (SELECT id FROM tmp_filler_ids);

UPDATE book_files SET user_id = current_setting('bookvally.target_user_id')::uuid
WHERE user_id IN (SELECT id FROM tmp_filler_ids);

UPDATE library_items li SET book_file_id = bf.id
FROM book_files bf
WHERE bf.user_id = current_setting('bookvally.target_user_id')::uuid
  AND li.user_id = current_setting('bookvally.target_user_id')::uuid
  AND bf.book_id = li.book_id AND li.book_file_id IS NULL;

-- ================================================================
-- 3. FRIENDSHIPS — clean slate, then accepted friendships with all
--    6 surviving hero users.
-- ================================================================
DELETE FROM friendships
WHERE requester_id = current_setting('bookvally.target_user_id')::uuid
   OR addressee_id = current_setting('bookvally.target_user_id')::uuid;

INSERT INTO friendships (requester_id, addressee_id, status, created_at, responded_at)
SELECT current_setting('bookvally.target_user_id')::uuid, id, 'accepted'::friendship_status,
       now() - interval '20 days', now() - interval '19 days'
FROM users WHERE handle IN ('alice','ben','carla','dan','ella','finn');

-- ================================================================
-- 4. PLAN SUBSCRIPTIONS + PROGRESS — clean slate, subscribe to every
--    existing plan.
-- ================================================================
DELETE FROM plan_subscriptions WHERE user_id = current_setting('bookvally.target_user_id')::uuid;

INSERT INTO plan_subscriptions (user_id, plan_id, started_on, current_day, status)
SELECT current_setting('bookvally.target_user_id')::uuid, id,
       (now() - ((5 + random()*15)::int || ' days')::interval)::date,
       LEAST(duration_days, (3 + random()*duration_days)::int),
       'active'::subscription_status
FROM reading_plans;

INSERT INTO plan_progress (subscription_id, plan_day_id, completed_at)
SELECT ps.id, pd.id, ps.started_on::timestamptz + (pd.day_number || ' days')::interval
FROM plan_subscriptions ps
JOIN plan_days pd ON pd.plan_id = ps.plan_id AND pd.day_number <= ps.current_day
WHERE ps.user_id = current_setting('bookvally.target_user_id')::uuid;

-- ================================================================
-- 5. DAILY ACTIVITY — recompute from scratch from the (now much
--    larger) set of reading_sessions the target owns.
-- ================================================================
DELETE FROM daily_activity WHERE user_id = current_setting('bookvally.target_user_id')::uuid;

INSERT INTO daily_activity (user_id, activity_date, minutes, pages, xp_earned, met_daily_goal, streak_status)
SELECT
  rs.user_id, rs.started_at::date, SUM(rs.minutes), SUM(rs.pages_read),
  round(SUM(rs.minutes) * 2)::int,
  SUM(rs.minutes) >= COALESCE((SELECT daily_goal_minutes FROM user_settings WHERE user_id = rs.user_id), 15),
  CASE WHEN SUM(rs.minutes) >= COALESCE((SELECT daily_goal_minutes FROM user_settings WHERE user_id = rs.user_id), 15)
       THEN 'earned' ELSE 'none' END::streak_day_status
FROM reading_sessions rs
WHERE rs.user_id = current_setting('bookvally.target_user_id')::uuid
GROUP BY rs.user_id, rs.started_at::date;

-- ================================================================
-- 6. STREAKS — recompute (gaps-and-islands) from the new daily_activity.
-- ================================================================
DELETE FROM streaks WHERE user_id = current_setting('bookvally.target_user_id')::uuid;

WITH earned_islands AS (
  SELECT user_id, activity_date,
         activity_date - (row_number() OVER (PARTITION BY user_id ORDER BY activity_date))::int AS grp
  FROM daily_activity
  WHERE user_id = current_setting('bookvally.target_user_id')::uuid AND streak_status = 'earned'
),
island_lengths AS (
  SELECT user_id, grp, count(*) AS len, min(activity_date) AS start_date, max(activity_date) AS end_date
  FROM earned_islands GROUP BY user_id, grp
),
per_user AS (
  SELECT user_id, max(end_date) AS last_earned FROM island_lengths GROUP BY user_id
),
current_island AS (
  SELECT il.user_id, il.len, il.start_date FROM island_lengths il
  JOIN per_user pu ON pu.user_id = il.user_id AND pu.last_earned = il.end_date
),
longest_island AS (
  SELECT user_id, max(len) AS len FROM island_lengths GROUP BY user_id
)
INSERT INTO streaks (user_id, current_length, longest_length, started_on, last_extended_on, freezes_equipped)
SELECT
  pu.user_id,
  CASE WHEN pu.last_earned >= (current_date - 1) THEN COALESCE(ci.len, 0) ELSE 0 END,
  COALESCE(li2.len, 0),
  CASE WHEN pu.last_earned >= (current_date - 1) THEN ci.start_date ELSE NULL END,
  pu.last_earned,
  2
FROM per_user pu
LEFT JOIN current_island ci ON ci.user_id = pu.user_id
LEFT JOIN longest_island li2 ON li2.user_id = pu.user_id;

-- ================================================================
-- 7. USER STATS — recompute in place.
-- ================================================================
UPDATE user_stats us SET
  books_finished_total = sub.finished_count,
  minutes_total = sub.minutes_total,
  pages_total = sub.pages_total,
  highlights_total = sub.highlights_count
FROM (
  SELECT li.user_id,
         count(DISTINCT li.id) FILTER (WHERE li.status = 'finished') AS finished_count,
         COALESCE(SUM(rs.minutes), 0) AS minutes_total,
         COALESCE(SUM(rs.pages_read), 0) AS pages_total,
         (SELECT count(*) FROM highlights h WHERE h.user_id = li.user_id) AS highlights_count
  FROM library_items li
  LEFT JOIN reading_sessions rs ON rs.library_item_id = li.id
  WHERE li.user_id = current_setting('bookvally.target_user_id')::uuid
  GROUP BY li.user_id
) sub
WHERE us.user_id = sub.user_id;

-- ================================================================
-- 8. USER ACHIEVEMENTS — recompute from scratch.
-- ================================================================
DELETE FROM user_achievements WHERE user_id = current_setting('bookvally.target_user_id')::uuid;

INSERT INTO user_achievements (user_id, achievement_id, progress, unlocked_at, is_pinned)
SELECT s.user_id, a.id, s.longest_length,
       CASE WHEN s.longest_length >= a.threshold THEN now() - interval '5 days' ELSE NULL END, false
FROM streaks s JOIN achievements a ON a.code IN ('streak_7','streak_30','streak_100')
WHERE s.user_id = current_setting('bookvally.target_user_id')::uuid AND s.longest_length >= a.threshold * 0.3;

INSERT INTO user_achievements (user_id, achievement_id, progress, unlocked_at, is_pinned)
SELECT us.user_id, a.id, us.books_finished_total,
       CASE WHEN us.books_finished_total >= a.threshold THEN now() - interval '10 days' ELSE NULL END, false
FROM user_stats us JOIN achievements a ON a.code IN ('books_5','books_25','books_100')
WHERE us.user_id = current_setting('bookvally.target_user_id')::uuid AND us.books_finished_total > 0;

INSERT INTO user_achievements (user_id, achievement_id, progress, unlocked_at, is_pinned)
SELECT us.user_id, a.id, us.highlights_total,
       CASE WHEN us.highlights_total >= a.threshold THEN now() - interval '8 days' ELSE NULL END, true
FROM user_stats us JOIN achievements a ON a.code = 'highlights_50'
WHERE us.user_id = current_setting('bookvally.target_user_id')::uuid AND us.highlights_total > 0;

INSERT INTO user_achievements (user_id, achievement_id, progress, unlocked_at, is_pinned)
SELECT current_setting('bookvally.target_user_id')::uuid, a.id, 6,
       CASE WHEN a.threshold <= 6 THEN now() - interval '3 days' ELSE NULL END, false
FROM achievements a WHERE a.code IN ('friends_5','friends_20');

INSERT INTO user_achievements (user_id, achievement_id, progress, unlocked_at, is_pinned)
SELECT current_setting('bookvally.target_user_id')::uuid, a.id, g.cnt,
       CASE WHEN g.cnt >= a.threshold THEN now() - interval '3 days' ELSE NULL END, false
FROM achievements a,
     (SELECT count(DISTINCT b.genre) AS cnt FROM library_items li JOIN books b ON b.id = li.book_id
      WHERE li.user_id = current_setting('bookvally.target_user_id')::uuid) g
WHERE a.code IN ('genres_5','genres_10');

-- ================================================================
-- 9. ANALYTICS READ MODELS — recompute from scratch.
-- ================================================================
DELETE FROM weekly_reading_summaries WHERE user_id = current_setting('bookvally.target_user_id')::uuid;
DELETE FROM monthly_reading_summaries WHERE user_id = current_setting('bookvally.target_user_id')::uuid;
DELETE FROM book_pace_projections WHERE user_id = current_setting('bookvally.target_user_id')::uuid;
DELETE FROM user_genre_stats WHERE user_id = current_setting('bookvally.target_user_id')::uuid;

WITH weekly_sessions AS (
  SELECT user_id, date_trunc('week', started_at)::date AS week_start,
         SUM(minutes) AS minutes, SUM(pages_read) AS pages, COUNT(*) AS sessions
  FROM reading_sessions WHERE user_id = current_setting('bookvally.target_user_id')::uuid
  GROUP BY user_id, date_trunc('week', started_at)
),
weekly_finished AS (
  SELECT user_id, date_trunc('week', finished_at)::date AS week_start, COUNT(*) AS books_finished
  FROM library_items
  WHERE user_id = current_setting('bookvally.target_user_id')::uuid AND status = 'finished' AND finished_at IS NOT NULL
  GROUP BY user_id, date_trunc('week', finished_at)
),
weekly_xp AS (
  SELECT user_id, date_trunc('week', activity_date)::date AS week_start, SUM(xp_earned) AS xp_earned
  FROM daily_activity WHERE user_id = current_setting('bookvally.target_user_id')::uuid
  GROUP BY user_id, date_trunc('week', activity_date)
)
INSERT INTO weekly_reading_summaries (user_id, week_start, minutes, pages, sessions, books_finished, xp_earned)
SELECT ws.user_id, ws.week_start, ws.minutes, ws.pages, ws.sessions, COALESCE(wf.books_finished,0), COALESCE(wx.xp_earned,0)
FROM weekly_sessions ws
LEFT JOIN weekly_finished wf ON wf.user_id = ws.user_id AND wf.week_start = ws.week_start
LEFT JOIN weekly_xp wx ON wx.user_id = ws.user_id AND wx.week_start = ws.week_start;

WITH monthly_sessions AS (
  SELECT user_id, extract(year FROM started_at)::smallint AS year, extract(month FROM started_at)::smallint AS month,
         SUM(minutes) AS minutes, SUM(pages_read) AS pages, COUNT(*) AS sessions
  FROM reading_sessions WHERE user_id = current_setting('bookvally.target_user_id')::uuid
  GROUP BY user_id, extract(year FROM started_at), extract(month FROM started_at)
),
monthly_finished AS (
  SELECT user_id, extract(year FROM finished_at)::smallint AS year, extract(month FROM finished_at)::smallint AS month, COUNT(*) AS books_finished
  FROM library_items
  WHERE user_id = current_setting('bookvally.target_user_id')::uuid AND status = 'finished' AND finished_at IS NOT NULL
  GROUP BY user_id, extract(year FROM finished_at), extract(month FROM finished_at)
)
INSERT INTO monthly_reading_summaries (user_id, year, month, minutes, pages, sessions, books_finished)
SELECT ms.user_id, ms.year, ms.month, ms.minutes, ms.pages, ms.sessions, COALESCE(mf.books_finished,0)
FROM monthly_sessions ms
LEFT JOIN monthly_finished mf ON mf.user_id = ms.user_id AND mf.year = ms.year AND mf.month = ms.month;

INSERT INTO book_pace_projections (user_id, library_item_id, avg_pages_per_day, avg_minutes_per_day, projected_finish_on, computed_at)
SELECT
  li.user_id, li.id,
  round((SUM(rs.pages_read) / GREATEST(1, COUNT(DISTINCT rs.started_at::date)))::numeric, 2),
  round((SUM(rs.minutes) / GREATEST(1, COUNT(DISTINCT rs.started_at::date)))::numeric, 2),
  (now() + (
      (GREATEST(1, b.total_pages - li.current_page) /
       GREATEST(1, SUM(rs.pages_read)::float / GREATEST(1, COUNT(DISTINCT rs.started_at::date))))
      || ' days'
  )::interval)::date,
  now()
FROM library_items li
JOIN reading_sessions rs ON rs.library_item_id = li.id
JOIN books b ON b.id = li.book_id
WHERE li.status = 'reading' AND li.user_id = current_setting('bookvally.target_user_id')::uuid
GROUP BY li.user_id, li.id, b.total_pages, li.current_page;

INSERT INTO user_genre_stats (user_id, genre, books_read, minutes, updated_at)
SELECT li.user_id, b.genre,
       COUNT(DISTINCT li.id) FILTER (WHERE li.status = 'finished'),
       COALESCE(SUM(rs.minutes), 0), now()
FROM library_items li
JOIN books b ON b.id = li.book_id
LEFT JOIN reading_sessions rs ON rs.library_item_id = li.id
WHERE li.user_id = current_setting('bookvally.target_user_id')::uuid
GROUP BY li.user_id, b.genre;

-- ================================================================
-- 10. GAME STATE — create fresh from the full (now large) xp history.
-- ================================================================
DELETE FROM user_game_state WHERE user_id = current_setting('bookvally.target_user_id')::uuid;

INSERT INTO user_game_state (user_id, xp_total, level, gems, current_league_membership_id, updated_at)
SELECT
  current_setting('bookvally.target_user_id')::uuid,
  COALESCE((SELECT SUM(amount) FROM xp_events WHERE user_id = current_setting('bookvally.target_user_id')::uuid), 0),
  7, 250, NULL, now();

-- ================================================================
-- 11. DELETE FILLER USERS — cascades away everything else still
--     attached to them (profile, settings, devices, sessions,
--     reminders, goals, stats, remaining library/sessions/xp/etc.)
-- ================================================================
DELETE FROM users WHERE id IN (SELECT id FROM tmp_filler_ids);

COMMIT;

-- ================================================================
-- Sanity check
-- ================================================================
SELECT (SELECT count(*) FROM users) AS total_users;

SELECT 'library_items' AS t, count(*) FROM library_items WHERE user_id = current_setting('bookvally.target_user_id')::uuid
UNION ALL SELECT 'reading_sessions', count(*) FROM reading_sessions WHERE user_id = current_setting('bookvally.target_user_id')::uuid
UNION ALL SELECT 'daily_activity', count(*) FROM daily_activity WHERE user_id = current_setting('bookvally.target_user_id')::uuid
UNION ALL SELECT 'xp_events', count(*) FROM xp_events WHERE user_id = current_setting('bookvally.target_user_id')::uuid
UNION ALL SELECT 'user_achievements', count(*) FROM user_achievements WHERE user_id = current_setting('bookvally.target_user_id')::uuid
UNION ALL SELECT 'friendships', count(*) FROM friendships WHERE requester_id = current_setting('bookvally.target_user_id')::uuid OR addressee_id = current_setting('bookvally.target_user_id')::uuid
UNION ALL SELECT 'plan_subscriptions', count(*) FROM plan_subscriptions WHERE user_id = current_setting('bookvally.target_user_id')::uuid
UNION ALL SELECT 'notifications', count(*) FROM notifications WHERE user_id = current_setting('bookvally.target_user_id')::uuid
UNION ALL SELECT 'book_files', count(*) FROM book_files WHERE user_id = current_setting('bookvally.target_user_id')::uuid;

SELECT current_length, longest_length, started_on, last_extended_on FROM streaks WHERE user_id = current_setting('bookvally.target_user_id')::uuid;
