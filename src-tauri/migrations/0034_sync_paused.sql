-- Cross-device sync: categories turned off for the account (Setup › Devices).
-- While one is off, this device's changes to it wait here already stamped with their
-- clock ('out'), and other devices' changes to it wait here too ('in'). Turned back on, both land by
-- their clocks, so the newer edit to each field wins on every device.
CREATE TABLE sync_paused (
  seq   INTEGER PRIMARY KEY,
  dir   TEXT    NOT NULL CHECK (dir IN ('out', 'in')),
  tbl   TEXT    NOT NULL,
  entry TEXT    NOT NULL,
  at    INTEGER NOT NULL
);
