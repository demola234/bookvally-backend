DROP INDEX IF EXISTS idx_book_files_import_queue;
ALTER TABLE book_files
    DROP COLUMN IF EXISTS import_next_attempt_at,
    DROP COLUMN IF EXISTS import_started_at,
    DROP COLUMN IF EXISTS import_attempts,
    DROP COLUMN IF EXISTS import_error,
    DROP COLUMN IF EXISTS source_url;
