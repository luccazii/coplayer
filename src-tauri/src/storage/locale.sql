ALTER TABLE app_settings ADD COLUMN locale TEXT CHECK (locale IS NULL OR locale IN ('en', 'pt-BR'));
PRAGMA user_version = 17;
