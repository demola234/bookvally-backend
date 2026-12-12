ALTER TABLE book_files DROP COLUMN IF EXISTS library_item_id;
-- Postgres can't drop an enum value; 'awaiting_upload' stays.
UPDATE book_files SET import_status = 'failed' WHERE import_status = 'awaiting_upload';
