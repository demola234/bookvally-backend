-- Transactional outbox: events are inserted in the same transaction as the
-- writes they describe, then published to Kafka by a background relay.
CREATE TABLE outbox_events (
    id              uuid         PRIMARY KEY,           -- the event envelope id
    topic           varchar(255) NOT NULL,
    message_key     varchar(255) NOT NULL,
    event_type      varchar(255) NOT NULL,
    payload         jsonb        NOT NULL,              -- the full event envelope
    created_at      timestamptz  NOT NULL DEFAULT now(),
    published_at    timestamptz,
    attempts        integer      NOT NULL DEFAULT 0,
    next_attempt_at timestamptz  NOT NULL DEFAULT now(),
    last_error      text
);

-- The relay's work queue: unpublished rows, oldest first.
CREATE INDEX idx_outbox_events_pending ON outbox_events (created_at) WHERE published_at IS NULL;
-- Pruning of published rows.
CREATE INDEX idx_outbox_events_published_at ON outbox_events (published_at) WHERE published_at IS NOT NULL;
