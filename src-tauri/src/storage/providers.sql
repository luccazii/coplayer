CREATE TABLE provider_settings (
    singleton INTEGER PRIMARY KEY CHECK (singleton = 1),
    active_provider TEXT NOT NULL DEFAULT 'chatgpt'
        CHECK (active_provider IN ('chatgpt', 'opencode_go')),
    opencode_go_model TEXT NOT NULL DEFAULT ''
);
ALTER TABLE chat_analyses ADD COLUMN provider TEXT NOT NULL DEFAULT 'chatgpt'
    CHECK (provider IN ('chatgpt', 'opencode_go'));
PRAGMA user_version = 9;
