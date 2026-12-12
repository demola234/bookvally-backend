-- Direct uploads from the device: a file waits in 'awaiting_upload' (ignored
-- by the import workers) until the client confirms the upload.
ALTER TYPE import_status ADD VALUE IF NOT EXISTS 'awaiting_upload' BEFORE 'pending';

-- The shelf entry an import created, so clients can open the book.
ALTER TABLE book_files
    ADD COLUMN library_item_id uuid REFERENCES library_items (id) ON DELETE SET NULL;
