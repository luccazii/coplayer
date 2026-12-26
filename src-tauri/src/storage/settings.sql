CREATE TABLE app_settings (
    singleton INTEGER PRIMARY KEY CHECK (singleton = 1),
    capture_shortcut TEXT
);
PRAGMA user_version = 8;
