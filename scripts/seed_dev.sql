-- ============================================================
-- scripts/seed_dev.sql
-- Comprehensive mock data for local dev/testing.
--
-- Destructive: truncates every app table (cascading from the roots
-- below) and reseeds from scratch. Never run against anything but a
-- local/dev database.
--
-- Usage:
--   just seed
--   # or directly:
--   psql "$DATABASE_URL" -f scripts/seed_dev.sql
--
-- Log in as any seeded user via the existing OAuth-upsert login flow:
--   POST /v1/auth/oauth
--   {"provider": "google", "provider_account_id": "seed-alice"}
-- (swap "alice" for any handle listed in section 1 below)
-- ============================================================

BEGIN;

SELECT setseed(0.42);

-- ── reset ── (cascades to every table that references these roots)
TRUNCATE TABLE users, books, voices, leagues, achievements, reading_plans
    RESTART IDENTITY CASCADE;

-- ── working tables for this script only (dropped at session end) ──
CREATE TEMP TABLE tmp_users (id uuid PRIMARY KEY, handle text, role text);
CREATE TEMP TABLE tmp_books (id uuid PRIMARY KEY, title text, genre text, is_classic boolean);
CREATE TEMP TABLE tmp_voices (id uuid PRIMARY KEY, tier text, locale text);
CREATE TEMP TABLE tmp_leagues (id uuid PRIMARY KEY, level int, name text);
CREATE TEMP TABLE tmp_achievements (id uuid PRIMARY KEY, code text, category text, threshold int);
CREATE TEMP TABLE tmp_plans (id uuid PRIMARY KEY, title text, duration_days int);

-- ================================================================
-- 1. USERS — 6 hero users (fixed UUIDs/handles, easy to reference
--    manually) + 10 loop-generated filler users for social/leaderboard depth.
-- ================================================================
INSERT INTO users (id, handle, display_name, email, avatar_hue, terms_version, terms_accepted_at, status, timezone, last_active_at)
VALUES
 ('00000000-0000-0000-0000-000000000001','alice','Alice Nakamura','alice@example.test',210,'v1',now() - interval '200 days','active','America/New_York', now() - interval '2 hours'),
 ('00000000-0000-0000-0000-000000000002','ben','Ben Okafor','ben@example.test',30,'v1',now() - interval '180 days','active','Africa/Lagos', now() - interval '1 day'),
 ('00000000-0000-0000-0000-000000000003','carla','Carla Mendes','carla@example.test',150,'v1',now() - interval '90 days','active','Europe/Lisbon', now() - interval '5 hours'),
 ('00000000-0000-0000-0000-000000000004','dan','Dan Whitfield','dan@example.test',270,'v1',now() - interval '400 days','active','Europe/London', now() - interval '20 days'),
 ('00000000-0000-0000-0000-000000000005','ella','Ella Kim','ella@example.test',90,'v1',now() - interval '30 days','active','Asia/Seoul', now() - interval '3 hours'),
 ('00000000-0000-0000-0000-000000000006','finn','Finn Murphy','finn@example.test',330,'v1',now() - interval '10 days','active','Europe/Dublin', now() - interval '12 hours');

INSERT INTO tmp_users (id, handle, role) VALUES
 ('00000000-0000-0000-0000-000000000001','alice','hero'),
 ('00000000-0000-0000-0000-000000000002','ben','hero'),
 ('00000000-0000-0000-0000-000000000003','carla','hero'),
 ('00000000-0000-0000-0000-000000000004','dan','hero'),
 ('00000000-0000-0000-0000-000000000005','ella','hero'),
 ('00000000-0000-0000-0000-000000000006','finn','hero');

DO $$
DECLARE
  names text[] := ARRAY['grace','hugo','isla','jamal','kira','leo','maya','noah','opal','quinn'];
  surnames text[] := ARRAY['Reyes','Novak','Adeyemi','Chen','Petrov','Silva','Nguyen','Haddad','Brown','Costa'];
  tzs text[] := ARRAY['America/Chicago','Asia/Tokyo','Europe/Berlin','Australia/Sydney','America/Sao_Paulo',
                       'Africa/Nairobi','Europe/Madrid','Asia/Kolkata','America/Toronto','Pacific/Auckland'];
  n text;
  i int := 1;
  uid uuid;
BEGIN
  FOREACH n IN ARRAY names LOOP
    uid := gen_random_uuid();
    INSERT INTO users (id, handle, display_name, email, avatar_hue, terms_version, terms_accepted_at, status, timezone, last_active_at)
    VALUES (
      uid, n, initcap(n) || ' ' || surnames[i],
      n || '@example.test', (random()*360)::int, 'v1', now() - (random()*300 || ' days')::interval,
      'active', tzs[i], now() - (random()*30 || ' days')::interval
    );
    INSERT INTO tmp_users (id, handle, role) VALUES (uid, n, 'filler');
    i := i + 1;
  END LOOP;
END $$;

-- ================================================================
-- 2. OAUTH ACCOUNTS — every user logs in via provider_account_id = 'seed-<handle>'
-- ================================================================
INSERT INTO oauth_accounts (user_id, provider, provider_account_id, email)
SELECT id, 'google'::oauth_provider, 'seed-' || handle, handle || '@example.test'
FROM tmp_users;

-- ================================================================
-- 3. PROFILES, SETTINGS, STATS, GOALS
-- ================================================================
DO $$
DECLARE
  genres text[] := ARRAY['Fantasy,Sci-Fi','Romance,Contemporary','Mystery,Thriller','Classic Literature,Poetry',
                          'Self-Help,Business','Horror,Fantasy','Young Adult,Romance','Biography,History',
                          'Sci-Fi,Adventure','Non-Fiction,Business'];
  locations text[] := ARRAY['New York, NY','Lagos, NG','Lisbon, PT','Seoul, KR','Dublin, IE','London, UK'];
  pronouns text[] := ARRAY['she/her','he/him','they/them'];
  visibilities text[] := ARRAY['public','friends','friends','private'];
  goals int[] := ARRAY[12,24,36,52];
  daily_goals int[] := ARRAY[10,15,20,30];
  r RECORD;
  i int := 0;
BEGIN
  FOR r IN SELECT id, handle FROM tmp_users ORDER BY handle LOOP
    i := i + 1;
    INSERT INTO user_profiles (user_id, bio, pronouns, location, visibility, favorite_genres, reading_since, followers_count, friends_count)
    VALUES (
      r.id,
      'Reading is my favorite way to travel without moving.',
      pronouns[1 + (i % 3)],
      locations[1 + (i % 6)],
      visibilities[1 + (i % 4)]::profile_visibility,
      genres[1 + (i % array_length(genres,1))],
      (now() - (random()*1500 || ' days')::interval)::date,
      (random()*500)::int,
      0 -- backfilled from the friendship graph in section 15
    );

    INSERT INTO user_settings (user_id, app_theme, reader_theme, daily_goal_minutes, activity_sharing, contact_matching_opt_in)
    VALUES (
      r.id,
      (ARRAY['light','dark','auto'])[1 + (i % 3)]::app_theme,
      (ARRAY['light','sepia','dark'])[1 + (i % 3)]::reader_theme,
      daily_goals[1 + (i % 4)],
      (i % 5) != 0,
      (i % 3) = 0
    );

    INSERT INTO user_stats (user_id, books_finished_total, highlights_total, minutes_total, pages_total)
    VALUES (r.id, 0, 0, 0, 0); -- backfilled from reading history in section 8

    INSERT INTO reading_goals (user_id, type, target, period_start)
    VALUES (r.id, 'annual_books'::goal_type, goals[1 + (i % 4)], date_trunc('year', now())::date);
  END LOOP;
END $$;

-- ================================================================
-- 4. DEVICES + REMINDERS
-- ================================================================
DO $$
DECLARE r RECORD;
BEGIN
  FOR r IN SELECT id, handle FROM tmp_users LOOP
    INSERT INTO devices (id, user_id, platform, device_name, push_token, app_version, last_seen_at)
    VALUES (gen_random_uuid(), r.id, (ARRAY['ios','android'])[1 + (random()*1)::int]::device_platform,
            r.handle || '''s phone', 'fcm-' || r.handle || '-token', '1.4.0', now() - (random()*5 || ' days')::interval);

    INSERT INTO reminders (user_id, time_local, days_of_week, type, enabled)
    VALUES (r.id, '20:00'::time, 127, 'reading', (random() > 0.3));
  END LOOP;
END $$;

-- ================================================================
-- 5. VOICES (TTS)
-- ================================================================
INSERT INTO voices (id, name, locale, tier, descriptor, avatar_hue, is_active) VALUES
 (gen_random_uuid(),'Amara','en-US','standard'::voice_tier,'Warm and clear',20,true),
 (gen_random_uuid(),'Bram','en-GB','standard'::voice_tier,'Calm narrator',210,true),
 (gen_random_uuid(),'Coral','en-US','neural'::voice_tier,'Expressive, upbeat',330,true),
 (gen_random_uuid(),'Dex','en-AU','neural'::voice_tier,'Casual, friendly',150,true),
 (gen_random_uuid(),'Elowen','en-GB','pro'::voice_tier,'Rich, theatrical',270,true),
 (gen_random_uuid(),'Femi','en-NG','standard'::voice_tier,'Bright, energetic',40,true),
 (gen_random_uuid(),'Greta','de-DE','neural'::voice_tier,'Smooth, precise',190,true),
 (gen_random_uuid(),'Hana','ja-JP','pro'::voice_tier,'Soft, deliberate',300,true);

INSERT INTO tmp_voices (id, tier, locale) SELECT id, tier::text, locale FROM voices;

UPDATE user_settings us SET default_voice_id = v.id
FROM (SELECT id, row_number() OVER () AS rn FROM tmp_voices) v,
     (SELECT user_id, row_number() OVER () AS rn FROM user_settings) u
WHERE us.user_id = u.user_id
  AND v.rn = 1 + (u.rn % (SELECT count(*) FROM tmp_voices));

-- ================================================================
-- 6. BOOKS — 36 titles: public-domain classics (real bibliographic
--    metadata only, no book text) plus invented modern titles across genres.
-- ================================================================
INSERT INTO books (id, title, author, published_year, isbn, genre, synopsis, total_pages, cover_url, is_public_domain, metadata_source)
VALUES
 (gen_random_uuid(),'Pride and Prejudice','Jane Austen',1813,'9780141439518','Classic Literature','Wit, romance, and social maneuvering in Regency England.',432,'https://covers.example.test/pride-and-prejudice.jpg', true,'seed'),
 (gen_random_uuid(),'Moby-Dick','Herman Melville',1851,'9781503280786','Classic Literature','A whaling captain''s obsessive hunt for a legendary white whale.',720,'https://covers.example.test/moby-dick.jpg', true,'seed'),
 (gen_random_uuid(),'Dracula','Bram Stoker',1897,'9780486411095','Horror','An ancient vampire stalks Victorian London.',418,'https://covers.example.test/dracula.jpg', true,'seed'),
 (gen_random_uuid(),'Frankenstein','Mary Shelley',1818,'9780486282114','Horror','A scientist''s creation turns monstrous.',280,'https://covers.example.test/frankenstein.jpg', true,'seed'),
 (gen_random_uuid(),'Alice''s Adventures in Wonderland','Lewis Carroll',1865,'9780486275437','Fantasy','A girl tumbles into a nonsensical, dreamlike world.',200,'https://covers.example.test/alice.jpg', true,'seed'),
 (gen_random_uuid(),'The Adventures of Sherlock Holmes','Arthur Conan Doyle',1892,'9781593082935','Mystery','The consulting detective solves twelve baffling cases.',307,'https://covers.example.test/sherlock.jpg', true,'seed'),
 (gen_random_uuid(),'The Odyssey','Homer',-800,'9780140268867','Classic Literature','Odysseus'' long, myth-laden voyage home from Troy.',560,'https://covers.example.test/odyssey.jpg', true,'seed'),
 (gen_random_uuid(),'War and Peace','Leo Tolstoy',1869,'9781400079988','Classic Literature','Five families navigate love and war in Napoleonic Russia.',1225,'https://covers.example.test/war-and-peace.jpg', true,'seed'),
 (gen_random_uuid(),'The Great Gatsby','F. Scott Fitzgerald',1925,'9780743273565','Classic Literature','Wealth, longing, and illusion in Jazz Age New York.',180,'https://covers.example.test/gatsby.jpg', true,'seed'),
 (gen_random_uuid(),'The Picture of Dorian Gray','Oscar Wilde',1890,'9780141442464','Classic Literature','A man''s portrait ages and corrupts in his place.',254,'https://covers.example.test/dorian-gray.jpg', true,'seed'),
 (gen_random_uuid(),'Jane Eyre','Charlotte Bronte',1847,'9780141441146','Classic Literature','An orphan''s journey to independence and love.',507,'https://covers.example.test/jane-eyre.jpg', true,'seed'),
 (gen_random_uuid(),'Wuthering Heights','Emily Bronte',1847,'9780141439556','Classic Literature','A wild, destructive love haunts the Yorkshire moors.',342,'https://covers.example.test/wuthering-heights.jpg', true,'seed'),
 (gen_random_uuid(),'Emberfall','Nadia Cross',2022,'9791000000001','Fantasy','A dragon-bonded exile must reclaim a throne of ash.',412,'https://covers.example.test/emberfall.jpg', false,'seed'),
 (gen_random_uuid(),'The Last Signal','Priya Anand',2021,'9791000000002','Sci-Fi','A deep-space crew receives a message that shouldn''t exist.',358,'https://covers.example.test/last-signal.jpg', false,'seed'),
 (gen_random_uuid(),'Salt and Starlight','Meredith Cole',2020,'9791000000003','Romance','Two rival chefs, one coastal town, and a slow-burn romance.',298,'https://covers.example.test/salt-starlight.jpg', false,'seed'),
 (gen_random_uuid(),'The Quiet Algorithm','David Osei',2023,'9791000000004','Sci-Fi','An engineer discovers her AI assistant is rewriting itself.',326,'https://covers.example.test/quiet-algorithm.jpg', false,'seed'),
 (gen_random_uuid(),'Atomic Focus','Renee Whitmore',2019,'9791000000005','Self-Help','A field guide to deep work in a distracted world.',224,'https://covers.example.test/atomic-focus.jpg', false,'seed'),
 (gen_random_uuid(),'The Founder''s Dilemma','Tobias Lindqvist',2020,'9791000000006','Business','Case studies on the hardest decisions early-stage founders face.',276,'https://covers.example.test/founders-dilemma.jpg', false,'seed'),
 (gen_random_uuid(),'Bone Orchard','Sable Reyes',2022,'9791000000007','Horror','A town''s buried secrets grow back every autumn.',340,'https://covers.example.test/bone-orchard.jpg', false,'seed'),
 (gen_random_uuid(),'The Cartographer''s Daughter','Elin Vasko',2021,'9791000000008','Fantasy','A mapmaker''s daughter charts lands that keep disappearing.',388,'https://covers.example.test/cartographers-daughter.jpg', false,'seed'),
 (gen_random_uuid(),'Midnight in Osaka','Kenji Watanabe',2019,'9791000000009','Mystery','A detective chases a killer through the city''s night markets.',312,'https://covers.example.test/midnight-osaka.jpg', false,'seed'),
 (gen_random_uuid(),'The Grief Ledger','Amara Odom',2023,'9791000000010','Non-Fiction','A memoir on accounting for loss, one entry at a time.',198,'https://covers.example.test/grief-ledger.jpg', false,'seed'),
 (gen_random_uuid(),'Sunfall Kingdom','Marco Elias',2018,'9791000000011','Fantasy','Twin heirs to a dying empire choose opposite sides of a war.',452,'https://covers.example.test/sunfall-kingdom.jpg', false,'seed'),
 (gen_random_uuid(),'Static and Bone','Yara Haddad',2022,'9791000000012','Horror','A radio host starts receiving broadcasts from the dead.',288,'https://covers.example.test/static-bone.jpg', false,'seed'),
 (gen_random_uuid(),'The Interview','Colin Marsh',2021,'9791000000013','Thriller','A journalist''s biggest scoop becomes her biggest threat.',334,'https://covers.example.test/the-interview.jpg', false,'seed'),
 (gen_random_uuid(),'Paper Moons','Isabel Duarte',2020,'9791000000014','Young Adult','Two pen pals fall for each other without ever meeting.',256,'https://covers.example.test/paper-moons.jpg', false,'seed'),
 (gen_random_uuid(),'The Weight of Water','Grace Lindqvist',2019,'9791000000015','Contemporary','A swimmer''s comeback season becomes a reckoning with grief.',242,'https://covers.example.test/weight-of-water.jpg', false,'seed'),
 (gen_random_uuid(),'Ledger of Kings','Femi Bello',2022,'9791000000016','Fantasy','A palace scribe uncovers a conspiracy in the royal accounts.',406,'https://covers.example.test/ledger-of-kings.jpg', false,'seed'),
 (gen_random_uuid(),'The Neon Choir','Priya Anand',2023,'9791000000017','Sci-Fi','A singer''s implant starts broadcasting other people''s memories.',318,'https://covers.example.test/neon-choir.jpg', false,'seed'),
 (gen_random_uuid(),'Small Mercies','Tobias Lindqvist',2018,'9791000000018','Contemporary','A hospice nurse''s quiet year of endings and beginnings.',210,'https://covers.example.test/small-mercies.jpg', false,'seed'),
 (gen_random_uuid(),'The Longest Winter','Nadia Cross',2017,'9791000000019','Fantasy','A village survives a hundred-year winter through one girl''s stubbornness.',372,'https://covers.example.test/longest-winter.jpg', false,'seed'),
 (gen_random_uuid(),'Deep Work Habits','Renee Whitmore',2021,'9791000000020','Self-Help','Daily systems for sustained creative output.',188,'https://covers.example.test/deep-work-habits.jpg', false,'seed'),
 (gen_random_uuid(),'The Ninth Wave','Marco Elias',2020,'9791000000021','Adventure','A solo sailor''s race against a record and a storm.',302,'https://covers.example.test/ninth-wave.jpg', false,'seed'),
 (gen_random_uuid(),'Borrowed Time','Sable Reyes',2021,'9791000000022','Mystery','A watchmaker''s repairs start undoing his clients'' pasts.',294,'https://covers.example.test/borrowed-time.jpg', false,'seed'),
 (gen_random_uuid(),'The Understudy','Colin Marsh',2019,'9791000000023','Thriller','An actress steps into a role, and a stranger''s identity.',266,'https://covers.example.test/the-understudy.jpg', false,'seed'),
 (gen_random_uuid(),'Root and Branch','Elin Vasko',2022,'9791000000024','Biography','A family''s five generations, told through the trees they planted.',352,'https://covers.example.test/root-and-branch.jpg', false,'seed');

INSERT INTO tmp_books (id, title, genre, is_classic) SELECT id, title, genre, is_public_domain FROM books;

-- ================================================================
-- 7. CLOUD CONNECTIONS + BOOK FILES (catalog/import test data)
-- ================================================================
DO $$
DECLARE r RECORD; b RECORD; cc_id uuid; i int;
BEGIN
  FOR r IN SELECT id, handle FROM tmp_users ORDER BY random() LIMIT 10 LOOP
    INSERT INTO cloud_connections (id, user_id, provider, account_email, status, connected_at, last_synced_at)
    VALUES (gen_random_uuid(), r.id, (ARRAY['device','google_drive','icloud'])[1 + (random()*2)::int]::cloud_provider,
            r.handle || '@example.test', 'connected', now() - interval '60 days', now() - interval '2 days')
    RETURNING id INTO cc_id;

    i := 0;
    FOR b IN SELECT id, title FROM tmp_books ORDER BY random() LIMIT 4 LOOP
      i := i + 1;
      INSERT INTO book_files (id, user_id, book_id, cloud_connection_id, source, file_name, format, size_bytes, storage_key, import_status, import_progress, imported_at)
      VALUES (gen_random_uuid(), r.id, b.id, cc_id, 'device'::cloud_provider, b.title || '.epub', 'epub'::book_format,
              (2000000 + random()*8000000)::bigint, 'seed/' || r.handle || '/' || i || '.epub', 'completed'::import_status, 100, now() - interval '55 days');
    END LOOP;
  END LOOP;
END $$;

-- ================================================================
-- 8. LIBRARY ITEMS + READING SESSIONS + HIGHLIGHTS + BOOKMARKS
-- ================================================================
DO $$
DECLARE
  r RECORD; b RECORD; li_id uuid; status_pick text; started timestamptz; finished timestamptz;
  n_books int; day_offset int; max_day int; sess_start timestamptz; mins numeric; pages int;
  voice_ids uuid[];
BEGIN
  SELECT array_agg(id) INTO voice_ids FROM tmp_voices;

  FOR r IN SELECT id, handle FROM tmp_users LOOP
    n_books := 4 + (random()*5)::int; -- 4-8 books per user
    FOR b IN SELECT id, title FROM tmp_books ORDER BY random() LIMIT n_books LOOP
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

      INSERT INTO library_items (id, user_id, book_id, status, current_page, progress_pct, rating, added_via, started_at, finished_at, last_read_at)
      VALUES (
        gen_random_uuid(), r.id, b.id, status_pick::library_status,
        CASE WHEN status_pick IN ('reading','finished','abandoned') THEN (random()*400)::int ELSE 0 END,
        CASE status_pick WHEN 'finished' THEN 100.00 WHEN 'queued' THEN 0.00 ELSE round((random()*95)::numeric,2) END,
        CASE WHEN status_pick = 'finished' AND random() > 0.3 THEN (3 + (random()*2)::int) ELSE NULL END,
        (ARRAY['import','device_upload','discover','seed'])[1 + (random()*3)::int]::added_via,
        started, finished, COALESCE(finished, started)
      )
      RETURNING id INTO li_id;

      IF status_pick IN ('reading','finished','abandoned') AND started IS NOT NULL THEN
        max_day := LEAST(40, GREATEST(1, EXTRACT(DAY FROM (COALESCE(finished, now()) - started))::int));
        FOR day_offset IN 0..max_day LOOP
          IF random() > 0.55 THEN -- not every day in the window has a session
            sess_start := started + (day_offset || ' days')::interval + (random()*10 || ' hours')::interval;
            CONTINUE WHEN sess_start > now();
            mins := round((5 + random()*55)::numeric, 2);
            pages := (mins / 1.8)::int;
            INSERT INTO reading_sessions (id, user_id, library_item_id, mode, voice_id, started_at, ended_at, pages_read, minutes)
            VALUES (
              gen_random_uuid(), r.id, li_id,
              (ARRAY['read','listen'])[1 + (random()*1)::int]::session_mode,
              CASE WHEN random() > 0.6 THEN voice_ids[1 + (random()*(array_length(voice_ids,1)-1))::int] ELSE NULL END,
              sess_start, sess_start + (mins || ' minutes')::interval, pages, mins
            );
          END IF;
        END LOOP;

        IF random() > 0.4 THEN
          INSERT INTO highlights (library_item_id, user_id, color, locator_start, locator_end, selected_text, note)
          VALUES (li_id, r.id, (ARRAY['yellow','pink','green','blue'])[1 + (random()*3)::int],
                  'epubcfi(/6/' || (2 + (random()*20)::int) || ')', 'epubcfi(/6/' || (2 + (random()*20)::int) || ')',
                  'A passage worth remembering.', CASE WHEN random() > 0.5 THEN 'This really stuck with me.' ELSE NULL END);
        END IF;

        IF random() > 0.5 THEN
          INSERT INTO bookmarks (library_item_id, locator, page, label)
          VALUES (li_id, 'epubcfi(/6/' || (2 + (random()*20)::int) || ')', (random()*300)::int, 'Chapter break');
        END IF;
      END IF;
    END LOOP;
  END LOOP;
END $$;

-- link library_items to a matching book_file where one happens to exist
UPDATE library_items li SET book_file_id = bf.id
FROM book_files bf
WHERE bf.user_id = li.user_id AND bf.book_id = li.book_id AND li.book_file_id IS NULL;

-- backfill user_stats from what we just generated
UPDATE user_stats us SET
  books_finished_total = sub.finished_count,
  minutes_total = sub.minutes_total,
  pages_total = sub.pages_total
FROM (
  SELECT li.user_id,
         count(*) FILTER (WHERE li.status = 'finished') AS finished_count,
         COALESCE(SUM(rs.minutes), 0) AS minutes_total,
         COALESCE(SUM(rs.pages_read), 0) AS pages_total
  FROM library_items li
  LEFT JOIN reading_sessions rs ON rs.library_item_id = li.id
  GROUP BY li.user_id
) sub
WHERE us.user_id = sub.user_id;

UPDATE user_stats us SET highlights_total = h.cnt
FROM (SELECT user_id, count(*) AS cnt FROM highlights GROUP BY user_id) h
WHERE us.user_id = h.user_id;

-- ================================================================
-- 9. DAILY ACTIVITY (aggregated from the reading sessions above)
-- ================================================================
INSERT INTO daily_activity (user_id, activity_date, minutes, pages, xp_earned, met_daily_goal, streak_status)
SELECT
  rs.user_id,
  rs.started_at::date,
  SUM(rs.minutes),
  SUM(rs.pages_read),
  round(SUM(rs.minutes) * 2)::int,
  SUM(rs.minutes) >= COALESCE(us.daily_goal_minutes, 15),
  CASE WHEN SUM(rs.minutes) >= COALESCE(us.daily_goal_minutes, 15) THEN 'earned' ELSE 'none' END::streak_day_status
FROM reading_sessions rs
JOIN user_settings us ON us.user_id = rs.user_id
GROUP BY rs.user_id, rs.started_at::date, us.daily_goal_minutes
ON CONFLICT (user_id, activity_date) DO NOTHING;

-- ================================================================
-- 10. STREAKS — current run only counts if the last "earned" day was
--     today or yesterday; otherwise the streak reads as broken (0),
--     with longest_length preserving the historical record.
-- ================================================================
WITH earned_islands AS (
  SELECT user_id, activity_date,
         activity_date - (row_number() OVER (PARTITION BY user_id ORDER BY activity_date))::int AS grp
  FROM daily_activity
  WHERE streak_status = 'earned'
),
island_lengths AS (
  SELECT user_id, grp, count(*) AS len, min(activity_date) AS start_date, max(activity_date) AS end_date
  FROM earned_islands
  GROUP BY user_id, grp
),
per_user AS (
  SELECT user_id, max(end_date) AS last_earned
  FROM island_lengths
  GROUP BY user_id
),
current_island AS (
  SELECT il.user_id, il.len, il.start_date
  FROM island_lengths il
  JOIN per_user pu ON pu.user_id = il.user_id AND pu.last_earned = il.end_date
),
longest_island AS (
  SELECT user_id, max(len) AS len
  FROM island_lengths
  GROUP BY user_id
)
INSERT INTO streaks (user_id, current_length, longest_length, started_on, last_extended_on, freezes_equipped)
SELECT
  pu.user_id,
  CASE WHEN pu.last_earned >= (current_date - 1) THEN COALESCE(ci.len, 0) ELSE 0 END,
  COALESCE(li.len, 0),
  CASE WHEN pu.last_earned >= (current_date - 1) THEN ci.start_date ELSE NULL END,
  pu.last_earned,
  (random()*2)::int
FROM per_user pu
LEFT JOIN current_island ci ON ci.user_id = pu.user_id
LEFT JOIN longest_island li ON li.user_id = pu.user_id;

-- ================================================================
-- 11. STREAK FREEZES
-- ================================================================
DO $$
DECLARE r RECORD;
BEGIN
  FOR r IN SELECT user_id FROM streaks WHERE random() > 0.4 LOOP
    INSERT INTO streak_freezes (user_id, status, source, acquired_at, used_on)
    VALUES (r.user_id, 'available'::freeze_status, 'earned'::freeze_source, now() - interval '10 days', NULL);
    IF random() > 0.5 THEN
      INSERT INTO streak_freezes (user_id, status, source, acquired_at, used_on)
      VALUES (r.user_id, 'used'::freeze_status, 'purchased'::freeze_source, now() - interval '25 days', (now() - interval '20 days')::date);
    END IF;
  END LOOP;
END $$;

-- ================================================================
-- 12. LEAGUES + COHORTS + MEMBERSHIPS + GAME STATE
-- ================================================================
INSERT INTO leagues (id, name, level, promote_count, demote_count) VALUES
 (gen_random_uuid(),'Bronze',1,10,0),
 (gen_random_uuid(),'Silver',2,10,5),
 (gen_random_uuid(),'Gold',3,10,5),
 (gen_random_uuid(),'Diamond',4,10,5),
 (gen_random_uuid(),'Legend',5,0,5);

INSERT INTO tmp_leagues (id, level, name) SELECT id, level, name FROM leagues;

DO $$
DECLARE
  lg RECORD; cur_cohort uuid; prev_cohort uuid;
  users_arr uuid[]; u uuid; i int := 0; xp int; rnk int;
BEGIN
  SELECT array_agg(id ORDER BY random()) INTO users_arr FROM tmp_users;

  FOR lg IN SELECT id, level FROM tmp_leagues ORDER BY level LOOP
    INSERT INTO league_cohorts (id, league_id, week_start) VALUES (gen_random_uuid(), lg.id, date_trunc('week', now())::date) RETURNING id INTO cur_cohort;
    INSERT INTO league_cohorts (id, league_id, week_start) VALUES (gen_random_uuid(), lg.id, (date_trunc('week', now()) - interval '7 days')::date) RETURNING id INTO prev_cohort;

    FOR rnk IN 1..3 LOOP
      i := i + 1;
      EXIT WHEN i > array_length(users_arr, 1);
      u := users_arr[i];
      xp := (100 + random()*900)::int;
      INSERT INTO league_memberships (cohort_id, user_id, xp, rank, result, joined_at)
      VALUES (cur_cohort, u, xp, rnk, NULL, date_trunc('week', now()));
      INSERT INTO league_memberships (cohort_id, user_id, xp, rank, result, joined_at)
      VALUES (prev_cohort, u, (100 + random()*900)::int, rnk,
              (ARRAY['promoted','demoted','stayed'])[1 + (random()*2)::int]::league_result,
              date_trunc('week', now()) - interval '7 days');
    END LOOP;
  END LOOP;
END $$;

INSERT INTO user_game_state (user_id, xp_total, level, gems, current_league_membership_id, updated_at)
SELECT
  tu.id,
  COALESCE((SELECT SUM(xp_earned) FROM daily_activity WHERE user_id = tu.id), 0) + (random()*500)::int,
  1 + (random()*9)::int,
  (random()*300)::int,
  cur_lm.id,
  now()
FROM tmp_users tu
LEFT JOIN LATERAL (
  SELECT lm.id FROM league_memberships lm
  JOIN league_cohorts lc ON lc.id = lm.cohort_id
  WHERE lm.user_id = tu.id AND lc.week_start = date_trunc('week', now())::date
  LIMIT 1
) cur_lm ON true;

-- ================================================================
-- 13. XP EVENTS (history)
-- ================================================================
INSERT INTO xp_events (user_id, amount, source, ref_type, created_at)
SELECT user_id, xp_earned, 'reading_minutes'::xp_source, 'daily_activity', activity_date::timestamptz + interval '20 hours'
FROM daily_activity WHERE xp_earned > 0;

INSERT INTO xp_events (user_id, amount, source, ref_type, ref_id, created_at)
SELECT user_id, 150, 'finished_book'::xp_source, 'library_item', id, COALESCE(finished_at, now())
FROM library_items WHERE status = 'finished';

INSERT INTO xp_events (user_id, amount, source, ref_type, created_at)
SELECT user_id, 50, 'daily_goal_met'::xp_source, 'daily_activity', activity_date::timestamptz + interval '20 hours'
FROM daily_activity WHERE met_daily_goal = true;

-- ================================================================
-- 14. ACHIEVEMENTS + USER_ACHIEVEMENTS
-- ================================================================
INSERT INTO achievements (id, code, name, description, icon, category, tier, threshold) VALUES
 (gen_random_uuid(),'streak_7','Week Warrior','Read 7 days in a row.','flame','streak'::achievement_category,1,7),
 (gen_random_uuid(),'streak_30','Monthly Marathoner','Read 30 days in a row.','flame','streak'::achievement_category,2,30),
 (gen_random_uuid(),'streak_100','Century Streak','Read 100 days in a row.','flame','streak'::achievement_category,3,100),
 (gen_random_uuid(),'books_5','Getting Started','Finish 5 books.','book','volume'::achievement_category,1,5),
 (gen_random_uuid(),'books_25','Bookworm','Finish 25 books.','book','volume'::achievement_category,2,25),
 (gen_random_uuid(),'books_100','Library Legend','Finish 100 books.','book','volume'::achievement_category,3,100),
 (gen_random_uuid(),'pages_10000','Page Turner','Read 10,000 pages.','pages','volume'::achievement_category,2,10000),
 (gen_random_uuid(),'friends_5','Making Friends','Add 5 friends.','users','social'::achievement_category,1,5),
 (gen_random_uuid(),'friends_20','Social Reader','Add 20 friends.','users','social'::achievement_category,2,20),
 (gen_random_uuid(),'genres_5','Genre Explorer','Read books from 5 different genres.','compass','exploration'::achievement_category,1,5),
 (gen_random_uuid(),'genres_10','Genre Connoisseur','Read books from 10 different genres.','compass','exploration'::achievement_category,2,10),
 (gen_random_uuid(),'plan_first','Plan Starter','Complete your first reading plan.','calendar','plans'::achievement_category,1,1),
 (gen_random_uuid(),'plan_group','Group Reader','Complete a group reading plan.','calendar','plans'::achievement_category,2,1),
 (gen_random_uuid(),'listen_10h','Audiobook Rookie','Listen for 10 hours total.','headphones','listening'::achievement_category,1,600),
 (gen_random_uuid(),'listen_100h','Narration Nation','Listen for 100 hours total.','headphones','listening'::achievement_category,2,6000),
 (gen_random_uuid(),'highlights_50','Note Taker','Save 50 highlights.','highlighter','volume'::achievement_category,1,50);

INSERT INTO tmp_achievements (id, code, category, threshold) SELECT id, code, category::text, threshold FROM achievements;

INSERT INTO user_achievements (user_id, achievement_id, progress, unlocked_at, is_pinned)
SELECT s.user_id, a.id, s.longest_length,
       CASE WHEN s.longest_length >= a.threshold THEN now() - (random()*30 || ' days')::interval ELSE NULL END,
       false
FROM streaks s
JOIN tmp_achievements a ON a.code IN ('streak_7','streak_30','streak_100')
WHERE s.longest_length >= a.threshold * 0.3
ON CONFLICT (user_id, achievement_id) DO NOTHING;

INSERT INTO user_achievements (user_id, achievement_id, progress, unlocked_at, is_pinned)
SELECT us.user_id, a.id, us.books_finished_total,
       CASE WHEN us.books_finished_total >= a.threshold THEN now() - (random()*60 || ' days')::interval ELSE NULL END,
       false
FROM user_stats us
JOIN tmp_achievements a ON a.code IN ('books_5','books_25','books_100')
WHERE us.books_finished_total > 0
ON CONFLICT (user_id, achievement_id) DO NOTHING;

INSERT INTO user_achievements (user_id, achievement_id, progress, unlocked_at, is_pinned)
SELECT us.user_id, a.id, us.highlights_total,
       CASE WHEN us.highlights_total >= a.threshold THEN now() - (random()*20 || ' days')::interval ELSE NULL END,
       (random() > 0.8)
FROM user_stats us
JOIN tmp_achievements a ON a.code = 'highlights_50'
WHERE us.highlights_total > 0
ON CONFLICT (user_id, achievement_id) DO NOTHING;

-- ================================================================
-- 15. FRIENDSHIPS + FRIEND STREAKS + INVITES + NOTIFICATIONS
-- ================================================================
DO $$
DECLARE
  arr uuid[]; a uuid; b uuid; i int; j int; st text;
BEGIN
  SELECT array_agg(id ORDER BY handle) INTO arr FROM tmp_users;
  FOR i IN 1..array_length(arr,1) LOOP
    FOR j IN (i+1)..array_length(arr,1) LOOP
      IF random() > 0.75 THEN -- ~25% chance any two users are connected
        a := arr[i]; b := arr[j];
        st := (ARRAY['accepted','accepted','accepted','pending','declined'])[1 + (random()*4)::int];
        INSERT INTO friendships (requester_id, addressee_id, status, created_at, responded_at)
        VALUES (a, b, st::friendship_status, now() - (random()*200 || ' days')::interval,
                CASE WHEN st != 'pending' THEN now() - (random()*190 || ' days')::interval ELSE NULL END)
        ON CONFLICT DO NOTHING;

        IF st = 'accepted' AND random() > 0.5 THEN
          INSERT INTO friend_streaks (user_low_id, user_high_id, current_length, longest_length, last_extended_on)
          VALUES (LEAST(a,b), GREATEST(a,b), (random()*20)::int, (random()*50)::int, (current_date - (random()*3)::int))
          ON CONFLICT DO NOTHING;
        END IF;
      END IF;
    END LOOP;
  END LOOP;
END $$;

UPDATE user_profiles up SET friends_count = f.cnt
FROM (
  SELECT user_id, count(*) AS cnt FROM (
    SELECT requester_id AS user_id FROM friendships WHERE status = 'accepted'
    UNION ALL
    SELECT addressee_id AS user_id FROM friendships WHERE status = 'accepted'
  ) x GROUP BY user_id
) f
WHERE up.user_id = f.user_id;

INSERT INTO invites (inviter_id, code, channel, invited_email, accepted_by, status, created_at, accepted_at)
SELECT id, 'INV-' || upper(substr(handle,1,3)) || '-' || (random()*9999)::int, 'link'::invite_channel,
       NULL, NULL, 'pending', now() - (random()*30 || ' days')::interval, NULL
FROM tmp_users WHERE random() > 0.5;

INSERT INTO notifications (user_id, type, actor_id, book_id, payload, read_at, created_at)
SELECT
  f.addressee_id, 'friend_request'::notification_type, f.requester_id, NULL,
  jsonb_build_object('requesterHandle', tu.handle),
  CASE WHEN f.status != 'pending' THEN f.responded_at ELSE NULL END,
  f.created_at
FROM friendships f JOIN tmp_users tu ON tu.id = f.requester_id;

INSERT INTO notifications (user_id, type, book_id, payload, read_at, created_at)
SELECT li.user_id, 'friend_finished_book'::notification_type, li.book_id,
       jsonb_build_object('bookTitle', b.title), NULL, li.finished_at
FROM library_items li JOIN books b ON b.id = li.book_id
WHERE li.status = 'finished' AND random() > 0.7
LIMIT 30;

INSERT INTO notifications (user_id, type, payload, read_at, created_at)
SELECT user_id, 'streak_milestone'::notification_type, jsonb_build_object('length', longest_length), now() - interval '1 day', now() - interval '2 days'
FROM streaks WHERE longest_length >= 7;

-- ================================================================
-- 16. READING PLANS + DAYS + ITEMS + GROUPS + SUBSCRIPTIONS + PROGRESS
-- ================================================================
DO $$
DECLARE
  v_plan_id uuid; v_day_id uuid; b RECORD; d int; v_group_id uuid; v_creator uuid;
BEGIN
  SELECT id INTO v_creator FROM tmp_users WHERE handle = 'alice';

  -- Plan A: 7-day official classics sampler
  INSERT INTO reading_plans (id, title, description, category, duration_days, is_official, creator_id)
  VALUES (gen_random_uuid(), '7-Day Classics Sampler', 'A week of iconic opening chapters from classic literature.', 'Classic Literature', 7, true, NULL)
  RETURNING id INTO v_plan_id;
  INSERT INTO tmp_plans (id, title, duration_days) VALUES (v_plan_id, '7-Day Classics Sampler', 7);

  d := 0;
  FOR b IN SELECT id, title FROM tmp_books WHERE is_classic ORDER BY random() LIMIT 7 LOOP
    d := d + 1;
    INSERT INTO plan_days (id, plan_id, day_number, title, description)
    VALUES (gen_random_uuid(), v_plan_id, d, 'Day ' || d, 'Read the opening of ' || b.title)
    RETURNING id INTO v_day_id;
    INSERT INTO plan_day_items (plan_day_id, book_id, label) VALUES (v_day_id, b.id, b.title);
  END LOOP;

  -- Plan B: 30-day sci-fi/fantasy binge
  INSERT INTO reading_plans (id, title, description, category, duration_days, is_official, creator_id)
  VALUES (gen_random_uuid(), '30-Day Sci-Fi & Fantasy Binge', 'A month-long tour through speculative fiction.', 'Sci-Fi', 30, true, NULL)
  RETURNING id INTO v_plan_id;
  INSERT INTO tmp_plans (id, title, duration_days) VALUES (v_plan_id, '30-Day Sci-Fi & Fantasy Binge', 30);

  d := 0;
  FOR b IN SELECT id, title FROM tmp_books WHERE genre IN ('Sci-Fi','Fantasy') ORDER BY random() LOOP
    d := d + 1;
    EXIT WHEN d > 30;
    INSERT INTO plan_days (id, plan_id, day_number, title, description)
    VALUES (gen_random_uuid(), v_plan_id, d, 'Day ' || d, 'Continue ' || b.title)
    RETURNING id INTO v_day_id;
    INSERT INTO plan_day_items (plan_day_id, book_id, label) VALUES (v_day_id, b.id, b.title);
  END LOOP;
  WHILE d < 30 LOOP
    d := d + 1;
    INSERT INTO plan_days (id, plan_id, day_number, title, description)
    VALUES (gen_random_uuid(), v_plan_id, d, 'Day ' || d, 'Free reading day');
  END LOOP;

  -- Plan C: 14-day self-help/business plan
  INSERT INTO reading_plans (id, title, description, category, duration_days, is_official, creator_id)
  VALUES (gen_random_uuid(), '14-Day Focus & Founders', 'Deep work habits meet startup case studies.', 'Self-Help', 14, true, NULL)
  RETURNING id INTO v_plan_id;
  INSERT INTO tmp_plans (id, title, duration_days) VALUES (v_plan_id, '14-Day Focus & Founders', 14);

  d := 0;
  FOR b IN SELECT id, title FROM tmp_books WHERE genre IN ('Self-Help','Business') ORDER BY random() LOOP
    d := d + 1;
    EXIT WHEN d > 14;
    INSERT INTO plan_days (id, plan_id, day_number, title, description)
    VALUES (gen_random_uuid(), v_plan_id, d, 'Day ' || d, 'Continue ' || b.title)
    RETURNING id INTO v_day_id;
    INSERT INTO plan_day_items (plan_day_id, book_id, label) VALUES (v_day_id, b.id, b.title);
  END LOOP;
  WHILE d < 14 LOOP
    d := d + 1;
    INSERT INTO plan_days (id, plan_id, day_number, title, description)
    VALUES (gen_random_uuid(), v_plan_id, d, 'Day ' || d, 'Free reading day');
  END LOOP;

  -- Plan D: Alice's user-created mystery book club (unofficial, group plan)
  INSERT INTO reading_plans (id, title, description, category, duration_days, is_official, creator_id)
  VALUES (gen_random_uuid(), 'Alice''s Mystery Book Club', 'Whodunits, one chapter a day.', 'Mystery', 10, false, v_creator)
  RETURNING id INTO v_plan_id;
  INSERT INTO tmp_plans (id, title, duration_days) VALUES (v_plan_id, 'Alice''s Mystery Book Club', 10);

  d := 0;
  FOR b IN SELECT id, title FROM tmp_books WHERE genre = 'Mystery' ORDER BY random() LOOP
    d := d + 1;
    EXIT WHEN d > 10;
    INSERT INTO plan_days (id, plan_id, day_number, title, description)
    VALUES (gen_random_uuid(), v_plan_id, d, 'Day ' || d, 'Continue ' || b.title)
    RETURNING id INTO v_day_id;
    INSERT INTO plan_day_items (plan_day_id, book_id, label) VALUES (v_day_id, b.id, b.title);
  END LOOP;
  WHILE d < 10 LOOP
    d := d + 1;
    INSERT INTO plan_days (id, plan_id, day_number, title, description)
    VALUES (gen_random_uuid(), v_plan_id, d, 'Day ' || d, 'Free reading day');
  END LOOP;

  INSERT INTO plan_groups (id, plan_id, owner_id, name, invite_code)
  VALUES (gen_random_uuid(), v_plan_id, v_creator, 'Alice''s Book Club', 'CLUB-ALICE-01')
  RETURNING id INTO v_group_id;

  INSERT INTO plan_group_members (group_id, user_id)
  SELECT v_group_id, id FROM tmp_users WHERE handle IN ('alice','ben','carla','ella')
  ON CONFLICT DO NOTHING;

  INSERT INTO plan_subscriptions (user_id, plan_id, group_id, started_on, current_day, status)
  SELECT id, v_plan_id, v_group_id, (now() - interval '5 days')::date, 5, 'active'::subscription_status
  FROM tmp_users WHERE handle IN ('alice','ben','carla','ella')
  ON CONFLICT (user_id, plan_id) DO NOTHING;
END $$;

-- broader plan subscriptions across all 4 official/unofficial plans (sparse)
INSERT INTO plan_subscriptions (user_id, plan_id, started_on, current_day, status)
SELECT tu.id, tp.id,
       (now() - ((5 + random()*20)::int || ' days')::interval)::date,
       LEAST(tp.duration_days, (1 + random()*tp.duration_days)::int),
       (ARRAY['active','active','completed','abandoned'])[1 + (random()*3)::int]::subscription_status
FROM tmp_users tu
CROSS JOIN tmp_plans tp
WHERE random() > 0.75
ON CONFLICT (user_id, plan_id) DO NOTHING;

INSERT INTO plan_progress (subscription_id, plan_day_id, completed_at)
SELECT ps.id, pd.id, ps.started_on::timestamptz + (pd.day_number || ' days')::interval
FROM plan_subscriptions ps
JOIN plan_days pd ON pd.plan_id = ps.plan_id AND pd.day_number <= ps.current_day
ON CONFLICT (subscription_id, plan_day_id) DO NOTHING;

-- ================================================================
-- 17. ANALYTICS READ MODELS — computed from the source tables above
--     so the numbers are internally consistent, not independently faked.
-- ================================================================
WITH weekly_sessions AS (
  SELECT user_id, date_trunc('week', started_at)::date AS week_start,
         SUM(minutes) AS minutes, SUM(pages_read) AS pages, COUNT(*) AS sessions
  FROM reading_sessions GROUP BY user_id, date_trunc('week', started_at)
),
weekly_finished AS (
  SELECT user_id, date_trunc('week', finished_at)::date AS week_start, COUNT(*) AS books_finished
  FROM library_items WHERE status = 'finished' AND finished_at IS NOT NULL
  GROUP BY user_id, date_trunc('week', finished_at)
),
weekly_xp AS (
  SELECT user_id, date_trunc('week', activity_date)::date AS week_start, SUM(xp_earned) AS xp_earned
  FROM daily_activity GROUP BY user_id, date_trunc('week', activity_date)
)
INSERT INTO weekly_reading_summaries (user_id, week_start, minutes, pages, sessions, books_finished, xp_earned)
SELECT ws.user_id, ws.week_start, ws.minutes, ws.pages, ws.sessions,
       COALESCE(wf.books_finished, 0), COALESCE(wx.xp_earned, 0)
FROM weekly_sessions ws
LEFT JOIN weekly_finished wf ON wf.user_id = ws.user_id AND wf.week_start = ws.week_start
LEFT JOIN weekly_xp wx ON wx.user_id = ws.user_id AND wx.week_start = ws.week_start
ON CONFLICT (user_id, week_start) DO NOTHING;

WITH monthly_sessions AS (
  SELECT user_id, extract(year FROM started_at)::smallint AS year, extract(month FROM started_at)::smallint AS month,
         SUM(minutes) AS minutes, SUM(pages_read) AS pages, COUNT(*) AS sessions
  FROM reading_sessions GROUP BY user_id, extract(year FROM started_at), extract(month FROM started_at)
),
monthly_finished AS (
  SELECT user_id, extract(year FROM finished_at)::smallint AS year, extract(month FROM finished_at)::smallint AS month, COUNT(*) AS books_finished
  FROM library_items WHERE status = 'finished' AND finished_at IS NOT NULL
  GROUP BY user_id, extract(year FROM finished_at), extract(month FROM finished_at)
)
INSERT INTO monthly_reading_summaries (user_id, year, month, minutes, pages, sessions, books_finished)
SELECT ms.user_id, ms.year, ms.month, ms.minutes, ms.pages, ms.sessions, COALESCE(mf.books_finished, 0)
FROM monthly_sessions ms
LEFT JOIN monthly_finished mf ON mf.user_id = ms.user_id AND mf.year = ms.year AND mf.month = ms.month
ON CONFLICT (user_id, year, month) DO NOTHING;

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
WHERE li.status = 'reading'
GROUP BY li.user_id, li.id, b.total_pages, li.current_page
ON CONFLICT (user_id, library_item_id) DO NOTHING;

INSERT INTO user_genre_stats (user_id, genre, books_read, minutes, updated_at)
SELECT li.user_id, b.genre,
       COUNT(DISTINCT li.id) FILTER (WHERE li.status = 'finished'),
       COALESCE(SUM(rs.minutes), 0),
       now()
FROM library_items li
JOIN books b ON b.id = li.book_id
LEFT JOIN reading_sessions rs ON rs.library_item_id = li.id
GROUP BY li.user_id, b.genre
ON CONFLICT (user_id, genre) DO NOTHING;

-- ================================================================
-- 18. BOOK TEXT CHUNKS — placeholder TTS-ready text (not real book
--     content, just enough structure to exercise chunking/playback).
-- ================================================================
DO $$
DECLARE bf RECORD; ch int; seq int;
BEGIN
  FOR bf IN SELECT id FROM book_files ORDER BY random() LIMIT 3 LOOP
    FOR ch IN 1..2 LOOP
      FOR seq IN 0..4 LOOP
        INSERT INTO book_text_chunks (book_file_id, chapter, sequence, text, char_count)
        VALUES (
          bf.id, ch, seq,
          'Placeholder seed text for chapter ' || ch || ', paragraph group ' || (seq + 1) ||
          '. Exists only to exercise TTS chunking and playback in local testing, not real book content.',
          150
        );
      END LOOP;
    END LOOP;
  END LOOP;
END $$;

COMMIT;

-- ================================================================
-- Sanity check
-- ================================================================
SELECT 'users' AS table_name, count(*) FROM users
UNION ALL SELECT 'books', count(*) FROM books
UNION ALL SELECT 'library_items', count(*) FROM library_items
UNION ALL SELECT 'reading_sessions', count(*) FROM reading_sessions
UNION ALL SELECT 'daily_activity', count(*) FROM daily_activity
UNION ALL SELECT 'streaks', count(*) FROM streaks
UNION ALL SELECT 'xp_events', count(*) FROM xp_events
UNION ALL SELECT 'achievements', count(*) FROM achievements
UNION ALL SELECT 'user_achievements', count(*) FROM user_achievements
UNION ALL SELECT 'friendships', count(*) FROM friendships
UNION ALL SELECT 'reading_plans', count(*) FROM reading_plans
UNION ALL SELECT 'plan_subscriptions', count(*) FROM plan_subscriptions
UNION ALL SELECT 'notifications', count(*) FROM notifications
ORDER BY 1;
