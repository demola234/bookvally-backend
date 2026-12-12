-- book_files doubles as the import job queue: rows in 'pending' are picked up
-- by background workers (FOR UPDATE SKIP LOCKED), downloaded, parsed and
-- completed; 'importing' rows whose worker died are reclaimed after a lease.
ALTER TABLE book_files
    ADD COLUMN source_url             text,
    ADD COLUMN import_error           text,
    ADD COLUMN import_attempts        integer     NOT NULL DEFAULT 0,
    ADD COLUMN import_started_at      timestamptz,
    ADD COLUMN import_next_attempt_at timestamptz NOT NULL DEFAULT now();

CREATE INDEX idx_book_files_import_queue
    ON book_files (import_next_attempt_at)
    WHERE import_status IN ('pending', 'importing');
