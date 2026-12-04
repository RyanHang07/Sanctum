-- Cross-device sync, phase 3: the id of the last change batch this PC sent. A recovery copy
-- made here covers this PC's own batches up to it, so the server can compact them.
ALTER TABLE sync_control ADD COLUMN sent INTEGER NOT NULL DEFAULT 0;
