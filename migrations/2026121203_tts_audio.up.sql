-- Server-side narration. Audio is generated per (voice, text) once and shared:
-- any user whose book contains the same chunk text gets the same file, so a
-- popular book is paid for once. 'standard' voices are spoken on the device
-- and never reach the server.

ALTER TABLE voices
    ADD COLUMN provider          varchar(32),
    ADD COLUMN provider_voice_id text,
    ADD COLUMN provider_model    text,
    ADD CONSTRAINT ck_voices_provider CHECK (
        tier = 'standard' OR (provider IS NOT NULL AND provider_voice_id IS NOT NULL)
    );

-- One row per synthesized chunk; doubles as the synthesis job queue
-- ('pending' rows are claimed with SKIP LOCKED, like book imports).
CREATE TABLE tts_audio (
    id              uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    voice_id        uuid        NOT NULL REFERENCES voices (id) ON DELETE CASCADE,
    text_hash       bytea       NOT NULL,   -- sha256 of the normalized text
    text            text        NOT NULL,   -- what is (or was) sent to the provider
    char_count      integer     NOT NULL,
    status          text        NOT NULL DEFAULT 'pending'
                    CHECK (status IN ('pending', 'synthesizing', 'ready', 'failed')),
    storage_key     text,
    content_type    text,
    size_bytes      integer,
    attempts        integer     NOT NULL DEFAULT 0,
    last_error      text,
    next_attempt_at timestamptz NOT NULL DEFAULT now(),
    started_at      timestamptz,
    ready_at        timestamptz,
    created_at      timestamptz NOT NULL DEFAULT now(),
    CONSTRAINT uq_tts_audio_voice_text UNIQUE (voice_id, text_hash),
    CONSTRAINT ck_tts_audio_ready_has_file CHECK (status <> 'ready' OR storage_key IS NOT NULL)
);

CREATE INDEX idx_tts_audio_queue
    ON tts_audio (next_attempt_at)
    WHERE status IN ('pending', 'synthesizing');

-- Characters a user caused to be synthesized (cache misses only), per UTC
-- month and tier; the monthly quota is checked against this.
CREATE TABLE tts_usage (
    user_id uuid       NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    month   date       NOT NULL,
    tier    voice_tier NOT NULL,
    chars   bigint     NOT NULL DEFAULT 0,
    PRIMARY KEY (user_id, month, tier)
);
