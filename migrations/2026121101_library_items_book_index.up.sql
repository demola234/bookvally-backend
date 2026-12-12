-- Discover checks how many distinct users hold a book (search visibility,
-- trending), which looks library items up by book.
CREATE INDEX IF NOT EXISTS idx_library_items_book_id ON library_items (book_id);
