-- Cross-device sync: the id of the last change batch this device sent. A recovery copy
-- made here covers this device's own batches up to it, so the server can compact them.
ALTER TABLE sync_control ADD COLUMN sent INTEGER NOT NULL DEFAULT 0;
