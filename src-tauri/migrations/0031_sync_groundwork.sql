-- Cross-device sync groundwork (2026-12-01, docs/decisions/2026-12-01-cross-device-sync.md).
-- Nothing here changes behavior: the change log only records once sync is turned on.

-- This PC. Carried through Start over and Restore (backup.rs CARRIED), never synced.
INSERT OR IGNORE INTO settings (key, value) VALUES ('device_id', lower(hex(randomblob(16))));

-- One row: whether this PC records changes, and whether a write is one it shouldn't record
-- (a change arriving from another PC, or this PC's own retention pruning). A table in the main
-- schema, so the guard service's separate connection can always write.
CREATE TABLE sync_control (
  id       INTEGER PRIMARY KEY CHECK (id = 1),
  enabled  INTEGER NOT NULL DEFAULT 0,
  applying INTEGER NOT NULL DEFAULT 0
);
INSERT INTO sync_control (id) VALUES (1);

-- What changed since the last push, written by the triggers sync.rs installs at every open.
-- `row_key` is the row's sync id, or its natural key as a JSON array; `fields` holds the
-- changed synced fields, with references to other rows already as their keys.
CREATE TABLE sync_changes (
  seq     INTEGER PRIMARY KEY,
  tbl     TEXT    NOT NULL,
  row_key TEXT,
  op      TEXT    NOT NULL CHECK (op IN ('insert', 'update', 'delete')),
  fields  TEXT,
  at      INTEGER NOT NULL
);

-- Changes from another PC that would loosen blocking here, waiting their turn (sync.rs `gate`).
-- `until`: 'seal' waits for this PC's seal to end, 'quiet' for its quiet window to end, and
-- 'blocking' for both.
CREATE TABLE sync_held (
  seq     INTEGER PRIMARY KEY,
  tbl     TEXT    NOT NULL,
  row_key TEXT,
  op      TEXT    NOT NULL CHECK (op IN ('insert', 'update', 'delete')),
  fields  TEXT,
  until   TEXT    NOT NULL CHECK (until IN ('seal', 'blocking', 'quiet')),
  at      INTEGER NOT NULL
);

-- Rows that can be created on two PCs at once with nothing natural to tell them apart get a
-- random id that's the same everywhere. Local INTEGER ids stay as they are.
ALTER TABLE profiles ADD COLUMN sync_id TEXT;
ALTER TABLE daily_goals ADD COLUMN sync_id TEXT;
ALTER TABLE todos ADD COLUMN sync_id TEXT;
ALTER TABLE trackers ADD COLUMN sync_id TEXT;
ALTER TABLE tracker_entries ADD COLUMN sync_id TEXT;
ALTER TABLE checkins ADD COLUMN sync_id TEXT;
ALTER TABLE notes ADD COLUMN sync_id TEXT;
ALTER TABLE sessions ADD COLUMN sync_id TEXT;
ALTER TABLE activity ADD COLUMN sync_id TEXT;
ALTER TABLE idle_periods ADD COLUMN sync_id TEXT;

UPDATE profiles SET sync_id = lower(hex(randomblob(16)));
UPDATE daily_goals SET sync_id = lower(hex(randomblob(16)));
UPDATE todos SET sync_id = lower(hex(randomblob(16)));
UPDATE trackers SET sync_id = lower(hex(randomblob(16)));
UPDATE tracker_entries SET sync_id = lower(hex(randomblob(16)));
UPDATE checkins SET sync_id = lower(hex(randomblob(16)));
UPDATE notes SET sync_id = lower(hex(randomblob(16)));
UPDATE sessions SET sync_id = lower(hex(randomblob(16)));
UPDATE activity SET sync_id = lower(hex(randomblob(16)));
UPDATE idle_periods SET sync_id = lower(hex(randomblob(16)));

CREATE UNIQUE INDEX idx_profiles_sync ON profiles(sync_id);
CREATE UNIQUE INDEX idx_daily_goals_sync ON daily_goals(sync_id);
CREATE UNIQUE INDEX idx_todos_sync ON todos(sync_id);
CREATE UNIQUE INDEX idx_trackers_sync ON trackers(sync_id);
CREATE UNIQUE INDEX idx_tracker_entries_sync ON tracker_entries(sync_id);
CREATE UNIQUE INDEX idx_checkins_sync ON checkins(sync_id);
CREATE UNIQUE INDEX idx_notes_sync ON notes(sync_id);
CREATE UNIQUE INDEX idx_sessions_sync ON sessions(sync_id);
CREATE UNIQUE INDEX idx_activity_sync ON activity(sync_id);
CREATE UNIQUE INDEX idx_idle_periods_sync ON idle_periods(sync_id);

-- Which PC a session or a stretch of activity happened on. Only this PC's unfinished session is
-- ever resumed or held by the guard (session.rs, guard.rs).
ALTER TABLE sessions ADD COLUMN device_id TEXT;
ALTER TABLE activity ADD COLUMN device_id TEXT;
ALTER TABLE idle_periods ADD COLUMN device_id TEXT;
UPDATE sessions SET device_id = (SELECT value FROM settings WHERE key = 'device_id');
UPDATE activity SET device_id = (SELECT value FROM settings WHERE key = 'device_id');
UPDATE idle_periods SET device_id = (SELECT value FROM settings WHERE key = 'device_id');

-- Activity is sent in batches of closed rows, not change by change. `sync_rev` counts the edits
-- not yet sent (0: sent, or it came from another PC); an edit made while a batch is on its way
-- moves it on, so the row goes again (sync.rs `unsent`, `mark_sent`).
ALTER TABLE activity ADD COLUMN sync_rev INTEGER NOT NULL DEFAULT 1;
ALTER TABLE idle_periods ADD COLUMN sync_rev INTEGER NOT NULL DEFAULT 1;
