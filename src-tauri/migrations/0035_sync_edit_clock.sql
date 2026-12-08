-- Cross-device sync: each change gets its clock when it's made, not when it's sent.
-- An edit made offline on Monday and sent on Wednesday keeps Monday's
-- clock, so a newer edit from another device still wins; a retry after a lost reply sends the same
-- clocks again. Rows logged before this have none and are clocked when sent, as before.
ALTER TABLE sync_changes ADD COLUMN hlc TEXT;
