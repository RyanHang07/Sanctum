-- Live sync, phase 3 (docs/decisions/2026-12-01-cross-device-sync.md, 3.2). Still nothing
-- changes behavior until sync is turned on: these tables only fill while it runs.

-- This PC's hybrid logical clock (wall ms, counter, device), as sortable text, and how far it has
-- read the account's changes on the server.
ALTER TABLE sync_control ADD COLUMN hlc TEXT NOT NULL DEFAULT '';
ALTER TABLE sync_control ADD COLUMN cursor INTEGER NOT NULL DEFAULT 0;

-- Each synced field's clock: the newest write wins, field by field.
CREATE TABLE sync_meta (
  tbl     TEXT NOT NULL,
  row_key TEXT NOT NULL,
  field   TEXT NOT NULL,
  hlc     TEXT NOT NULL,
  PRIMARY KEY (tbl, row_key, field)
);

-- Deleted rows, so a late edit can't bring one back.
CREATE TABLE sync_tombstones (
  tbl     TEXT NOT NULL,
  row_key TEXT NOT NULL,
  hlc     TEXT NOT NULL,
  PRIMARY KEY (tbl, row_key)
);

-- Another PC's row merged into one here (two profiles with one name): its changes land here.
CREATE TABLE sync_alias (
  tbl      TEXT NOT NULL,
  from_key TEXT NOT NULL,
  to_key   TEXT NOT NULL,
  PRIMARY KEY (tbl, from_key)
);

-- Changes from another PC whose parent row hasn't arrived yet (a todo before its profile).
CREATE TABLE sync_waiting (
  seq     INTEGER PRIMARY KEY,
  tbl     TEXT    NOT NULL,
  row_key TEXT,
  op      TEXT    NOT NULL CHECK (op IN ('insert', 'update', 'delete')),
  fields  TEXT,
  hlc     TEXT    NOT NULL,
  at      INTEGER NOT NULL
);

-- A held change keeps the clock it arrived with, so it lands as the edit it was.
ALTER TABLE sync_held ADD COLUMN hlc TEXT NOT NULL DEFAULT '';
