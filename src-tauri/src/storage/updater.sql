ALTER TABLE app_settings ADD COLUMN auto_check_updates INTEGER NOT NULL DEFAULT 1;
ALTER TABLE app_settings ADD COLUMN include_prereleases INTEGER NOT NULL DEFAULT 1;
PRAGMA user_version = 18;
