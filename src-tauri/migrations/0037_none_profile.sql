-- None: the profile for focus without one. Every database has it, with the same sync id on
-- every device so two devices hold one None. It opens nothing and can't be renamed or deleted.

-- A profile someone already named None keeps its settings under another name.
UPDATE profiles
SET name = CASE WHEN EXISTS (SELECT 1 FROM profiles WHERE name = 'None 2' COLLATE NOCASE) THEN 'None #' || id ELSE 'None 2' END
WHERE name = 'None' COLLATE NOCASE AND (sync_id IS NULL OR sync_id <> 'none');

INSERT OR IGNORE INTO profiles (name, default_minutes, work_types, created_at, sync_id)
VALUES ('None', 60, '[]', 0, 'none');
