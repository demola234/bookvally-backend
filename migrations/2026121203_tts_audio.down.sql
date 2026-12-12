DROP TABLE IF EXISTS tts_usage;
DROP TABLE IF EXISTS tts_audio;
ALTER TABLE voices
    DROP CONSTRAINT IF EXISTS ck_voices_provider,
    DROP COLUMN IF EXISTS provider_model,
    DROP COLUMN IF EXISTS provider_voice_id,
    DROP COLUMN IF EXISTS provider;
