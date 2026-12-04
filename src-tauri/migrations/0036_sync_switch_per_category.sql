-- Cross-device sync: each What syncs switch is its own setting (review G1, 2026-12-03). One
-- setting holding the whole list merged as one value, so two PCs flipping different switches
-- at once lost one flip. Now "sync_off_<id>" is '1' while that category is off.
INSERT OR REPLACE INTO settings (key, value)
  SELECT 'sync_off_' || j.value, '1'
    FROM settings s, json_each(s.value) j
   WHERE s.key = 'sync_off' AND json_valid(s.value);
DELETE FROM settings WHERE key = 'sync_off';
