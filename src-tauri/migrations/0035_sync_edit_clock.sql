-- Cross-device sync: each change gets its clock when it's made, not when it's sent (decided
-- 2026-12-03, review A2/B3). An edit made offline on Monday and sent on Wednesday keeps Monday's
-- clock, so a newer edit from another PC still wins; a retry after a lost reply sends the same
-- clocks again. Rows logged before this have none and are clocked when sent, as before.
ALTER TABLE sync_changes ADD COLUMN hlc TEXT;
