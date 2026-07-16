-- Drop older duplicate rows for the same (user_id, push_token) so the unique
-- constraint below can be created; keeps the most recently seen device
-- (ties broken by id so exactly one survivor remains per pair).
DELETE FROM devices
    WHERE id IN (
        SELECT id FROM (
            SELECT id, row_number() OVER (
                PARTITION BY user_id, push_token
                ORDER BY last_seen_at DESC, id DESC
            ) AS rn
            FROM devices
        ) ranked
        WHERE rn > 1
    );

ALTER TABLE devices
    ADD CONSTRAINT uq_devices_user_push_token UNIQUE (user_id, push_token);
