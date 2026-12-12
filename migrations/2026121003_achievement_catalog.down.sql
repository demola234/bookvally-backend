-- Only removes definitions nobody has progress on.
DELETE FROM achievements a
WHERE a.code IN ('streak_7', 'streak_30', 'streak_100', 'books_5', 'books_25', 'books_100', 'pages_10000', 'friends_5', 'friends_20', 'genres_5', 'genres_10', 'plan_first', 'plan_group', 'listen_10h', 'listen_100h', 'highlights_50')
  AND NOT EXISTS (SELECT 1 FROM user_achievements ua WHERE ua.achievement_id = a.id);
