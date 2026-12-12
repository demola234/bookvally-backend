-- Exactly-once effects for at-least-once Kafka delivery.
--
-- processed_events: a consumer inserts (consumer, event_id) in the same
-- transaction as its writes; a redelivered event conflicts and is skipped.
-- Rows are only needed while redelivery is possible and can be pruned after
-- a retention window.
CREATE TABLE processed_events (
    consumer     varchar(64) NOT NULL,
    event_id     uuid        NOT NULL,
    processed_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (consumer, event_id)
);

CREATE INDEX idx_processed_events_processed_at ON processed_events (processed_at);

-- Events a consumer gave up on after retries (or could not decode). Kept for
-- inspection and replay instead of being silently skipped.
CREATE TABLE dead_letter_events (
    id          uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    consumer    varchar(64) NOT NULL,
    topic       varchar(255) NOT NULL,
    partition   integer     NOT NULL,
    "offset"    bigint      NOT NULL,
    event_id    uuid,
    payload     bytea,
    error       text        NOT NULL,
    attempts    integer     NOT NULL,
    created_at  timestamptz NOT NULL DEFAULT now(),
    replayed_at timestamptz
);

CREATE INDEX idx_dead_letter_events_pending ON dead_letter_events (created_at) WHERE replayed_at IS NULL;
