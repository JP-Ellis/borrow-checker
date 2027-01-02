-- Saved runs of a report plugin: a unique name, the plugin and its config.
CREATE TABLE report_definitions (
    id         TEXT PRIMARY KEY NOT NULL,
    name       TEXT NOT NULL UNIQUE,
    reporter   TEXT NOT NULL,
    config     TEXT NOT NULL DEFAULT '{}',
    created_at TEXT NOT NULL
);
