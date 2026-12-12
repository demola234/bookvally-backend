-- Each achievement measures one metric; progress is that metric's value,
-- recomputed from source data (see the gamification repository).
ALTER TABLE achievements ADD COLUMN metric varchar(40);

UPDATE achievements SET metric = CASE
    WHEN code LIKE 'books\_%'      THEN 'books_finished'
    WHEN code LIKE 'genres\_%'     THEN 'genres_read'
    WHEN code LIKE 'friends\_%'    THEN 'friends'
    WHEN code LIKE 'highlights\_%' THEN 'highlights'
    WHEN code LIKE 'pages\_%'      THEN 'pages_read'
    WHEN code LIKE 'listen\_%'     THEN 'listening_minutes'
    WHEN code LIKE 'streak\_%'     THEN 'longest_streak'
    WHEN code = 'plan_first'       THEN 'plans_completed'
    WHEN code = 'plan_group'       THEN 'group_plans_completed'
END;
