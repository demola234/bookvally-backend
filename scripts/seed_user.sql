-- ============================================================
-- scripts/seed_user.sql
-- Additive seed for ONE existing user (e.g. a real account created
-- via actual OAuth login through the app) — gives it a full mock
-- reading history so the app isn't empty when you browse as yourself.
-- Does NOT truncate or touch any other user's data.
--
-- Requires scripts/seed_dev.sql to have been run at least once
-- (reuses its books/voices/achievements/leagues/reading_plans catalog).
--
-- Usage:
--   just seed-user id=2b8a9a36-62af-464c-a09b-ebf2654a659b
--   # or directly:
--   psql "$DATABASE_URL" -v target_user_id='<uuid>' -v ON_ERROR_STOP=1 -f scripts/seed_user.sql
-- ============================================================

BEGIN;

SELECT setseed(0.77);

-- psql variable interpolation does not reach inside DO $$ ... $$ bodies
-- (they're an opaque quoted region, same as any other string literal),
-- so hand the target user id through a session GUC instead.
SELECT set_config('bookvally.seed_user_id', :'target_user_id', false);

DO $$
DECLARE
  u_id uuid := current_setting('bookvally.seed_user_id')::uuid;
  daily_goal int;
  voice_ids uuid[];
  rb RECORD;
  li_id uuid; status_pick text; started timestamptz; finished timestamptz;
  day_offset int; max_day int; sess_start timestamptz; mins numeric; pagesd int;
  n_books int;
  friend_alice uuid; friend_ben uuid;
  plan_sci_fi uuid;
BEGIN
  IF NOT EXISTS (SELECT 1 FROM users WHERE id = u_id) THEN
    RAISE EXCEPTION 'user % does not exist', u_id;
  END IF;

  SELECT array_agg(id) INTO voice_ids FROM voices;

  -- ── profile / settings / stats / goal (idempotent — safe to rerun) ──
  INSERT INTO user_profiles (user_id, bio, pronouns, location, visibility, favorite_genres, reading_since, followers_count, friends_count)
  VALUES (u_id, 'Building BookVally and dogfooding it daily.', 'he/him', 'Lagos, NG', 'friends'::profile_visibility, 'Sci-Fi,Business,Self-Help', (now() - interval '120 days')::date, 0, 0)
  ON CONFLICT (user_id) DO NOTHING;

  INSERT INTO user_settings (user_id, app_theme, reader_theme, daily_goal_minutes, activity_sharing, contact_matching_opt_in)
  VALUES (u_id, 'dark'::app_theme, 'sepia'::reader_theme, 20, true, false)
  ON CONFLICT (user_id) DO NOTHING;

  INSERT INTO user_stats (user_id, books_finished_total, highlights_total, minutes_total, pages_total)
  VALUES (u_id, 0, 0, 0, 0)
  ON CONFLICT (user_id) DO NOTHING;

  INSERT INTO reading_goals (user_id, type, target, period_start)
  VALUES (u_id, 'annual_books'::goal_type, 24, date_trunc('year', now())::date)
  ON CONFLICT (user_id, type, period_start) DO NOTHING;

  SELECT COALESCE(daily_goal_minutes, 15) INTO daily_goal FROM user_settings WHERE user_id = u_id;

  -- ── library: 7 books at varied statuses, with sessions/highlights/bookmarks ──
  n_books := 7;
  FOR rb IN SELECT id, title, genre, total_pages FROM books ORDER BY random() LIMIT n_books LOOP
    status_pick := (ARRAY['reading','reading','finished','finished','queued','abandoned'])[1 + (random()*5)::int];

    IF status_pick = 'finished' THEN
      started := now() - ((20 + random()*300)::int || ' days')::interval;
      finished := started + ((3 + random()*30)::int || ' days')::interval;
    ELSIF status_pick = 'reading' THEN
      started := now() - ((1 + random()*60)::int || ' days')::interval;
      finished := NULL;
    ELSIF status_pick = 'abandoned' THEN
      started := now() - ((10 + random()*200)::int || ' days')::interval;
      finished := NULL;
    ELSE
      started := NULL; finished := NULL;
    END IF;

    li_id := NULL;
    INSERT INTO library_items (id, user_id, book_id, status, current_page, progress_pct, rating, added_via, started_at, finished_at, last_read_at)
    VALUES (
      gen_random_uuid(), u_id, rb.id, status_pick::library_status,
      CASE WHEN status_pick IN ('reading','finished','abandoned') THEN (random()*400)::int ELSE 0 END,
      CASE status_pick WHEN 'finished' THEN 100.00 WHEN 'queued' THEN 0.00 ELSE round((random()*95)::numeric,2) END,
      CASE WHEN status_pick = 'finished' AND random() > 0.3 THEN (3 + (random()*2)::int) ELSE NULL END,
      (ARRAY['import','device_upload','discover','seed'])[1 + (random()*3)::int]::added_via,
      started, finished, COALESCE(finished, started)
    )
    ON CONFLICT (user_id, book_id) DO NOTHING
    RETURNING id INTO li_id;

    CONTINUE WHEN li_id IS NULL; -- already had this book (conflict) — skip session generation

    IF status_pick IN ('reading','finished','abandoned') AND started IS NOT NULL THEN
      max_day := LEAST(40, GREATEST(1, EXTRACT(DAY FROM (COALESCE(finished, now()) - started))::int));
      FOR day_offset IN 0..max_day LOOP
        IF random() > 0.5 THEN
          sess_start := started + (day_offset || ' days')::interval + (random()*10 || ' hours')::interval;
          CONTINUE WHEN sess_start > now();
          mins := round((5 + random()*55)::numeric, 2);
          pagesd := (mins / 1.8)::int;
          INSERT INTO reading_sessions (id, user_id, library_item_id, mode, voice_id, started_at, ended_at, pages_read, minutes)
          VALUES (
            gen_random_uuid(), u_id, li_id,
            (ARRAY['read','listen'])[1 + (random()*1)::int]::session_mode,
            CASE WHEN random() > 0.6 THEN voice_ids[1 + (random()*(array_length(voice_ids,1)-1))::int] ELSE NULL END,
            sess_start, sess_start + (mins || ' minutes')::interval, pagesd, mins
          );
        END IF;
      END LOOP;

      IF random() > 0.3 THEN
        INSERT INTO highlights (library_item_id, user_id, color, locator_start, locator_end, selected_text, note)
        VALUES (li_id, u_id, (ARRAY['yellow','pink','green','blue'])[1 + (random()*3)::int],
                'epubcfi(/6/' || (2 + (random()*20)::int) || ')', 'epubcfi(/6/' || (2 + (random()*20)::int) || ')',
                'A passage worth remembering.', 'This really stuck with me.');
      END IF;

      IF random() > 0.5 THEN
        INSERT INTO bookmarks (library_item_id, locator, page, label)
        VALUES (li_id, 'epubcfi(/6/' || (2 + (random()*20)::int) || ')', (random()*300)::int, 'Chapter break');
      END IF;
    END IF;
  END LOOP;

  -- ── daily_activity, aggregated from the sessions just created ──
  INSERT INTO daily_activity (user_id, activity_date, minutes, pages, xp_earned, met_daily_goal, streak_status)
  SELECT
    rs.user_id, rs.started_at::date, SUM(rs.minutes), SUM(rs.pages_read),
    round(SUM(rs.minutes) * 2)::int,
    SUM(rs.minutes) >= daily_goal,
    CASE WHEN SUM(rs.minutes) >= daily_goal THEN 'earned' ELSE 'none' END::streak_day_status
  FROM reading_sessions rs
  WHERE rs.user_id = u_id
  GROUP BY rs.user_id, rs.started_at::date
  ON CONFLICT (user_id, activity_date) DO NOTHING;

  -- ── streaks (gaps-and-islands over this user's daily_activity) ──
  INSERT INTO streaks (user_id, current_length, longest_length, started_on, last_extended_on, freezes_equipped)
  SELECT
    pu.user_id,
    CASE WHEN pu.last_earned >= (current_date - 1) THEN COALESCE(ci.len, 0) ELSE 0 END,
    COALESCE(li2.len, 0),
    CASE WHEN pu.last_earned >= (current_date - 1) THEN ci.start_date ELSE NULL END,
    pu.last_earned,
    1
  FROM (
    SELECT user_id, max(end_date) AS last_earned FROM (
      SELECT user_id, grp, max(activity_date) AS end_date FROM (
        SELECT user_id, activity_date, activity_date - (row_number() OVER (ORDER BY activity_date))::int AS grp
        FROM daily_activity WHERE user_id = u_id AND streak_status = 'earned'
      ) t GROUP BY user_id, grp
    ) islands GROUP BY user_id
  ) pu
  LEFT JOIN (
    SELECT user_id, grp, count(*) AS len, min(activity_date) AS start_date, max(activity_date) AS end_date FROM (
      SELECT user_id, activity_date, activity_date - (row_number() OVER (ORDER BY activity_date))::int AS grp
      FROM daily_activity WHERE user_id = u_id AND streak_status = 'earned'
    ) t GROUP BY user_id, grp
  ) ci ON ci.user_id = pu.user_id AND ci.end_date = pu.last_earned
  LEFT JOIN (
    SELECT user_id, max(len) AS len FROM (
      SELECT user_id, grp, count(*) AS len FROM (
        SELECT user_id, activity_date, activity_date - (row_number() OVER (ORDER BY activity_date))::int AS grp
        FROM daily_activity WHERE user_id = u_id AND streak_status = 'earned'
      ) t GROUP BY user_id, grp
    ) g GROUP BY user_id
  ) li2 ON li2.user_id = pu.user_id
  ON CONFLICT (user_id) DO UPDATE SET
    current_length = EXCLUDED.current_length,
    longest_length = EXCLUDED.longest_length,
    started_on = EXCLUDED.started_on,
    last_extended_on = EXCLUDED.last_extended_on;

  -- ── backfill user_stats from the library/sessions above ──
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
           (SELECT count(*) FROM highlights h WHERE h.user_id = u_id) AS highlights_count
    FROM library_items li
    LEFT JOIN reading_sessions rs ON rs.library_item_id = li.id
    WHERE li.user_id = u_id
    GROUP BY li.user_id
  ) sub
  WHERE us.user_id = sub.user_id;

  -- ── xp_events ──
  INSERT INTO xp_events (user_id, amount, source, ref_type, created_at)
  SELECT user_id, xp_earned, 'reading_minutes'::xp_source, 'daily_activity', activity_date::timestamptz + interval '20 hours'
  FROM daily_activity WHERE user_id = u_id AND xp_earned > 0;

  INSERT INTO xp_events (user_id, amount, source, ref_type, ref_id, created_at)
  SELECT user_id, 150, 'finished_book'::xp_source, 'library_item', id, COALESCE(finished_at, now())
  FROM library_items WHERE user_id = u_id AND status = 'finished';

  -- ── achievement progress ──
  INSERT INTO user_achievements (user_id, achievement_id, progress, unlocked_at, is_pinned)
  SELECT u_id, a.id, s.longest_length,
         CASE WHEN s.longest_length >= a.threshold THEN now() - interval '5 days' ELSE NULL END, false
  FROM streaks s, achievements a
  WHERE s.user_id = u_id AND a.code IN ('streak_7','streak_30','streak_100')
    AND s.longest_length >= a.threshold * 0.3
  ON CONFLICT (user_id, achievement_id) DO NOTHING;

  INSERT INTO user_achievements (user_id, achievement_id, progress, unlocked_at, is_pinned)
  SELECT u_id, a.id, us.books_finished_total,
         CASE WHEN us.books_finished_total >= a.threshold THEN now() - interval '10 days' ELSE NULL END, false
  FROM user_stats us, achievements a
  WHERE us.user_id = u_id AND a.code IN ('books_5','books_25','books_100') AND us.books_finished_total > 0
  ON CONFLICT (user_id, achievement_id) DO NOTHING;

  -- ── friendships with a couple of the seeded hero users, if present ──
  SELECT id INTO friend_alice FROM users WHERE handle = 'alice';
  SELECT id INTO friend_ben FROM users WHERE handle = 'ben';

  IF friend_alice IS NOT NULL THEN
    INSERT INTO friendships (requester_id, addressee_id, status, created_at, responded_at)
    VALUES (u_id, friend_alice, 'accepted'::friendship_status, now() - interval '15 days', now() - interval '14 days')
    ON CONFLICT DO NOTHING;
  END IF;
  IF friend_ben IS NOT NULL THEN
    INSERT INTO friendships (requester_id, addressee_id, status, created_at, responded_at)
    VALUES (friend_ben, u_id, 'pending'::friendship_status, now() - interval '2 days', NULL)
    ON CONFLICT DO NOTHING;
  END IF;

  -- ── notifications ──
  INSERT INTO notifications (user_id, type, actor_id, payload, read_at, created_at)
  SELECT u_id, 'streak_milestone'::notification_type, NULL, jsonb_build_object('length', s.longest_length), NULL, now() - interval '1 day'
  FROM streaks s WHERE s.user_id = u_id AND s.longest_length >= 3;

  IF friend_alice IS NOT NULL THEN
    INSERT INTO notifications (user_id, type, actor_id, payload, read_at, created_at)
    VALUES (u_id, 'friend_accepted'::notification_type, friend_alice, jsonb_build_object('requesterHandle','alice'), NULL, now() - interval '14 days');
  END IF;

  -- ── subscribe to a reading plan, with progress on days completed so far ──
  SELECT id INTO plan_sci_fi FROM reading_plans WHERE title = '30-Day Sci-Fi & Fantasy Binge';
  IF plan_sci_fi IS NOT NULL THEN
    INSERT INTO plan_subscriptions (user_id, plan_id, started_on, current_day, status)
    VALUES (u_id, plan_sci_fi, (now() - interval '6 days')::date, 6, 'active'::subscription_status)
    ON CONFLICT (user_id, plan_id) DO NOTHING;

    INSERT INTO plan_progress (subscription_id, plan_day_id, completed_at)
    SELECT ps.id, pd.id, ps.started_on::timestamptz + (pd.day_number || ' days')::interval
    FROM plan_subscriptions ps
    JOIN plan_days pd ON pd.plan_id = ps.plan_id AND pd.day_number <= ps.current_day
    WHERE ps.user_id = u_id AND ps.plan_id = plan_sci_fi
    ON CONFLICT (subscription_id, plan_day_id) DO NOTHING;
  END IF;

  RAISE NOTICE 'Seeded user %', u_id;
END $$;

-- ── analytics read models, computed from what was just inserted ──
WITH weekly_sessions AS (
  SELECT user_id, date_trunc('week', started_at)::date AS week_start,
         SUM(minutes) AS minutes, SUM(pages_read) AS pages, COUNT(*) AS sessions
  FROM reading_sessions WHERE user_id = :'target_user_id'::uuid
  GROUP BY user_id, date_trunc('week', started_at)
),
weekly_finished AS (
  SELECT user_id, date_trunc('week', finished_at)::date AS week_start, COUNT(*) AS books_finished
  FROM library_items WHERE user_id = :'target_user_id'::uuid AND status = 'finished' AND finished_at IS NOT NULL
  GROUP BY user_id, date_trunc('week', finished_at)
),
weekly_xp AS (
  SELECT user_id, date_trunc('week', activity_date)::date AS week_start, SUM(xp_earned) AS xp_earned
  FROM daily_activity WHERE user_id = :'target_user_id'::uuid
  GROUP BY user_id, date_trunc('week', activity_date)
)
INSERT INTO weekly_reading_summaries (user_id, week_start, minutes, pages, sessions, books_finished, xp_earned)
SELECT ws.user_id, ws.week_start, ws.minutes, ws.pages, ws.sessions, COALESCE(wf.books_finished,0), COALESCE(wx.xp_earned,0)
FROM weekly_sessions ws
LEFT JOIN weekly_finished wf ON wf.user_id = ws.user_id AND wf.week_start = ws.week_start
LEFT JOIN weekly_xp wx ON wx.user_id = ws.user_id AND wx.week_start = ws.week_start
ON CONFLICT (user_id, week_start) DO NOTHING;

INSERT INTO user_genre_stats (user_id, genre, books_read, minutes, updated_at)
SELECT li.user_id, b.genre,
       COUNT(DISTINCT li.id) FILTER (WHERE li.status = 'finished'),
       COALESCE(SUM(rs.minutes), 0), now()
FROM library_items li
JOIN books b ON b.id = li.book_id
LEFT JOIN reading_sessions rs ON rs.library_item_id = li.id
WHERE li.user_id = :'target_user_id'::uuid
GROUP BY li.user_id, b.genre
ON CONFLICT (user_id, genre) DO NOTHING;

COMMIT;

SELECT status, count(*) FROM library_items WHERE user_id = :'target_user_id'::uuid GROUP BY status;
