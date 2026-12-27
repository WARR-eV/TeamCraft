-- Language of the web UI chosen on the account (#476, #379): a language of
-- shared/i18n/ ('en', 'de') or 'system' = the browser's Accept-Language
-- (default). Unknown values are treated as 'system'.
ALTER TABLE users ADD COLUMN language TEXT NOT NULL DEFAULT 'system';
