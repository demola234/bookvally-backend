-- Achievement definitions are reference data the app depends on (the
-- gamification consumer progresses them by code), so every environment needs
-- them, not just seeded dev databases. Previously they existed only in
-- scripts/seed_dev.sql, leaving production with an empty catalogue.
--
-- Upsert by code: safe to re-run and lets definitions be corrected later.
INSERT INTO achievements (code, name, description, icon, category, tier, threshold)
SELECT code, name, description, icon, category::achievement_category, tier, threshold
FROM (VALUES
    ('streak_7','Week Warrior','Read 7 days in a row.','flame','streak',1,7),
    ('streak_30','Monthly Marathoner','Read 30 days in a row.','flame','streak',2,30),
    ('streak_100','Century Streak','Read 100 days in a row.','flame','streak',3,100),
    ('books_5','Getting Started','Finish 5 books.','book','volume',1,5),
    ('books_25','Bookworm','Finish 25 books.','book','volume',2,25),
    ('books_100','Library Legend','Finish 100 books.','book','volume',3,100),
    ('pages_10000','Page Turner','Read 10,000 pages.','pages','volume',2,10000),
    ('friends_5','Making Friends','Add 5 friends.','users','social',1,5),
    ('friends_20','Social Reader','Add 20 friends.','users','social',2,20),
    ('genres_5','Genre Explorer','Read books from 5 different genres.','compass','exploration',1,5),
    ('genres_10','Genre Connoisseur','Read books from 10 different genres.','compass','exploration',2,10),
    ('plan_first','Plan Starter','Complete your first reading plan.','calendar','plans',1,1),
    ('plan_group','Group Reader','Complete a group reading plan.','calendar','plans',2,1),
    ('listen_10h','Audiobook Rookie','Listen for 10 hours total.','headphones','listening',1,600),
    ('listen_100h','Narration Nation','Listen for 100 hours total.','headphones','listening',2,6000),
    ('highlights_50','Note Taker','Save 50 highlights.','highlighter','volume',1,50)
) AS v(code, name, description, icon, category, tier, threshold)
ON CONFLICT (code) DO UPDATE SET
    name        = EXCLUDED.name,
    description = EXCLUDED.description,
    icon        = EXCLUDED.icon,
    category    = EXCLUDED.category,
    tier        = EXCLUDED.tier,
    threshold   = EXCLUDED.threshold;
