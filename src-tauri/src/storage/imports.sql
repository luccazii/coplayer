CREATE TABLE imported_captures (
    capture_id TEXT PRIMARY KEY NOT NULL REFERENCES attachments(id) ON DELETE CASCADE,
    source TEXT NOT NULL CHECK(source IN ('attachment','picker')),
    original_at_ms INTEGER
);
PRAGMA user_version = 15;
