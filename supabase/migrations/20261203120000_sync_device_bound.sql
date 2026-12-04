-- Cross-device sync: each device row belongs to one sign-in (review 2026-12-03, C1, C3, C4).
-- A device acts only through its own row: the row it is bound to by its sign-in session. Keys,
-- removal, the vault and snapshot files need that binding, so a device that was removed (its
-- session ended by sync_remove) and signs in again can't patch another device's public key,
-- add itself back, remove others, move the vault epoch or delete files.
-- END-TO-END ENCRYPTED, as before: nothing here reads a key or a change.
--
-- Rules, in one place:
--   * A device's row is bound to the session in its session_id. sync_caller_device() is the
--     caller's bound row (live session, not removed), or null.
--   * A row's session moves to the caller only when the old session has ended (signed out,
--     expired, or its tokens revoked). So one device can't take over a device that is still
--     signed in, and a device that signs in again picks its own row back up.
--   * Only the bound session changes a row. sync_remove (revoking) and sync_compact (marking
--     missed) are the exceptions, inside the server.
--   * A new row, or a removed row joining again, needs either the code from another device
--     (the caller's session answered a pairing that was delivered) or no other device still
--     signed in (the first device, or recovery after the others signed out).
--   * Removing, the vault, pairing offers and deliveries, and snapshot writes need a bound row.
--   * The vault epoch and recovery key move only inside sync_remove.
--   * A recovery copy under an older key than the vault's is refused (C3).

-- True while session `s` of the caller's account can still be used: it exists, hasn't passed
-- its end, and still has a refresh token that isn't revoked.
create or replace function public.sync_session_alive(s uuid)
returns boolean
language sql
stable
security definer
set search_path = ''
as $$
  select s is not null and exists (
    select 1 from auth.sessions x
     where x.id = s
       and x.user_id = auth.uid()
       and (x.not_after is null or x.not_after > now())
       and exists (
         select 1 from auth.refresh_tokens r
          where r.session_id = x.id and not coalesce(r.revoked, false)
       )
  );
$$;
revoke all on function public.sync_session_alive(uuid) from public, anon;
grant execute on function public.sync_session_alive(uuid) to authenticated;

-- The caller's own device: the row bound to its live session and not removed.
create or replace function public.sync_caller_device()
returns text
language sql
stable
security definer
set search_path = ''
as $$
  select d.id
    from public.sync_devices d
   where d.user_id = auth.uid()
     and d.revoked_at is null
     and d.session_id = nullif(auth.jwt() ->> 'session_id', '')::uuid
     and public.sync_session_live()
   order by d.last_seen_at desc
   limit 1;
$$;
revoke all on function public.sync_caller_device() from public, anon;
grant execute on function public.sync_caller_device() to authenticated;

-- Pairings remember the session that answered (the joining device) and which device joined
-- with them, so one code adds one device.
alter table public.sync_pairings
  add column answered_session uuid,
  add column claimed_by text check (claimed_by ~ '^[0-9a-f]{32}$');

create or replace function public.sync_pairings_lock()
returns trigger
language plpgsql
set search_path = ''
as $$
declare
  caller uuid := nullif(auth.jwt() ->> 'session_id', '')::uuid;
begin
  if tg_op = 'INSERT' then
    -- Only a device that syncs offers a code.
    if auth.uid() is not null and public.sync_caller_device() is null then
      raise exception 'This device isn''t syncing with this account.';
    end if;
    new.created_at := now();
    new.expires_at := now() + interval '5 minutes';
    new.spake_b := null;
    new.joining_name := null;
    new.wrapped := null;
    new.used_at := null;
    new.answered_session := null;
    new.claimed_by := null;
    return new;
  end if;
  if new.id <> old.id or new.user_id <> old.user_id or new.spake_a <> old.spake_a
     or new.created_at <> old.created_at or new.expires_at <> old.expires_at then
    raise exception 'A pairing''s start can''t change.';
  end if;
  -- The answer: once, before the pairing expires or is used. It records who answered.
  if new.spake_b is distinct from old.spake_b or new.joining_name is distinct from old.joining_name then
    if old.spake_b is not null or old.used_at is not null or old.expires_at <= now() or new.spake_b is null then
      raise exception 'This pairing was already answered or has expired.';
    end if;
    new.answered_session := caller;
  else
    new.answered_session := old.answered_session;
  end if;
  -- The delivery: once, after the answer, from a device that syncs.
  if new.wrapped is distinct from old.wrapped then
    if old.wrapped is not null or new.spake_b is null or old.used_at is not null or new.wrapped is null then
      raise exception 'This pairing can''t take a delivery now.';
    end if;
    if auth.uid() is not null and public.sync_caller_device() is null then
      raise exception 'This device isn''t syncing with this account.';
    end if;
  end if;
  -- Claimed: only by the device trigger, as a device joins.
  if coalesce(current_setting('sanctum.claiming', true), '') <> 'on' then
    new.claimed_by := old.claimed_by;
  end if;
  -- Used: once, and never undone.
  if old.used_at is not null then
    new.used_at := old.used_at;
  elsif new.used_at is not null then
    new.used_at := now();
  end if;
  return new;
end;
$$;

-- Device rows: see the rules above. Security definer, so it can read sessions and mark the
-- pairing a device joined with.
create or replace function public.sync_devices_lock()
returns trigger
language plpgsql
security definer
set search_path = ''
as $$
declare
  uid uuid := auth.uid();
  caller uuid := nullif(auth.jwt() ->> 'session_id', '')::uuid;
  joining boolean;
  bound boolean;
  pairing text;
begin
  -- Inside sync_remove: only the revoke, set there.
  if coalesce(current_setting('sanctum.removing', true), '') = 'on' then
    return new;
  end if;
  -- Inside sync_compact: only `missed`.
  if coalesce(current_setting('sanctum.compacting', true), '') = 'on' then
    if tg_op = 'UPDATE' then
      new := old;
      new.missed := true;
    end if;
    return new;
  end if;
  -- The server itself (service role, maintenance): no caller to check.
  if uid is null then
    return new;
  end if;

  if tg_op = 'INSERT' then
    -- An upsert of a row that exists: the update that follows is checked instead.
    if exists (select 1 from public.sync_devices d where d.user_id = new.user_id and d.id = new.id) then
      return new;
    end if;
  else
    new.user_id := old.user_id;
    new.id := old.id;
    new.created_at := old.created_at;
  end if;

  -- Only sync_remove marks a device removed.
  if new.revoked_at is not null
     and (tg_op = 'INSERT' or old.revoked_at is null or new.revoked_at <> old.revoked_at) then
    raise exception 'Remove a device from Setup.';
  end if;

  joining := tg_op = 'INSERT' or (old.revoked_at is not null and new.revoked_at is null);

  if tg_op = 'UPDATE' and old.revoked_at is not null and not joining then
    raise exception 'This device was removed. Join again with a code from another device.';
  end if;

  if joining then
    if not public.sync_session_live() then
      raise exception 'Sign in again first.';
    end if;
    new.session_id := caller;
    new.revoked_at := null;
    new.missed := false;
    if tg_op = 'UPDATE' then
      -- A key from before the removal is no good now; the device publishes a new one.
      new.public_key := null;
      new.key_epoch := null;
    end if;
    -- Another device still signed in: this one needs its code.
    if exists (
      select 1 from public.sync_devices d
       where d.user_id = uid
         and d.id <> new.id
         and d.revoked_at is null
         and d.session_id is distinct from caller
         and public.sync_session_alive(d.session_id)
    ) then
      select p.id into pairing
        from public.sync_pairings p
       where p.user_id = uid
         and p.answered_session = caller
         and p.wrapped is not null
         and (p.claimed_by is null or p.claimed_by = new.id)
       order by p.created_at desc
       limit 1;
      if pairing is null then
        raise exception 'Another device still syncs with this account. Join with a code from it.';
      end if;
      perform set_config('sanctum.claiming', 'on', true);
      update public.sync_pairings p set claimed_by = new.id where p.id = pairing;
      perform set_config('sanctum.claiming', 'off', true);
    end if;
    return new;
  end if;

  -- An update to a device that syncs.
  bound := caller is not null and old.session_id is not distinct from caller;
  if new.session_id is distinct from old.session_id then
    if new.session_id is distinct from caller then
      raise exception 'A device can record only its own sign-in.';
    end if;
    if old.session_id is not null and public.sync_session_alive(old.session_id) then
      raise exception 'That device is still signed in. Sign out there first.';
    end if;
    bound := true;
  end if;
  if not bound and new is distinct from old then
    raise exception 'Only that device can change its own entry.';
  end if;
  return new;
end;
$$;
revoke all on function public.sync_devices_lock() from public, anon, authenticated;

-- The vault: the epoch and recovery key move only inside sync_remove, and a recovery copy
-- under an older key than the vault's is refused (the words match pairing::STALE_KEY).
create or replace function public.sync_vaults_lock()
returns trigger
language plpgsql
set search_path = ''
as $$
begin
  if tg_op = 'INSERT' then
    new.epoch := 1;
    new.created_at := now();
    new.recovery_at := null;
    new.recovery_snapshot := null;
    return new;
  end if;
  new.user_id := old.user_id;
  new.created_at := old.created_at;
  if new.epoch <> old.epoch then
    if coalesce(current_setting('sanctum.removing', true), '') <> 'on' then
      raise exception 'The sync key changes only when a device is removed.';
    end if;
    if new.epoch <> old.epoch + 1 then
      raise exception 'The vault epoch only moves up by one.';
    end if;
  end if;
  if new.recovery_wrapped <> old.recovery_wrapped and new.epoch = old.epoch then
    raise exception 'The recovery key changes only with a new epoch.';
  end if;
  if new.recovery_public is distinct from old.recovery_public and new.epoch = old.epoch then
    raise exception 'The recovery key changes only with a new epoch.';
  end if;
  if new.recovery_snapshot is distinct from old.recovery_snapshot then
    if new.recovery_snapshot is not null
       and coalesce((new.recovery_snapshot ->> 'epoch')::integer, 1) <> new.epoch then
      raise exception 'The sync key changed since this device last checked. It tries again with the new one.';
    end if;
    new.recovery_at := now();
  else
    new.recovery_at := old.recovery_at;
  end if;
  return new;
end;
$$;

alter policy "owner updates own vault" on public.sync_vaults
  using (user_id = (select auth.uid()) and (select public.sync_caller_device()) is not null)
  with check (user_id = (select auth.uid()) and (select public.sync_caller_device()) is not null);

-- Wrapped keys: read with a live session. Each wrap opens only with its device's own secret,
-- and a removed device's session is gone.
alter policy "owner reads own keys" on public.sync_keys
  using (user_id = (select auth.uid()) and (select public.sync_session_live()));

-- Snapshot files: reads as before; writes and deletes from a device that syncs.
alter policy "owner adds own sync snapshots" on storage.objects
  with check (bucket_id = 'sync-snapshots' and (storage.foldername(name))[1] = (select auth.uid())::text
              and (select public.sync_caller_device()) is not null);
alter policy "owner updates own sync snapshots" on storage.objects
  using (bucket_id = 'sync-snapshots' and (storage.foldername(name))[1] = (select auth.uid())::text
         and (select public.sync_caller_device()) is not null)
  with check (bucket_id = 'sync-snapshots' and (storage.foldername(name))[1] = (select auth.uid())::text
              and (select public.sync_caller_device()) is not null);
alter policy "owner deletes own sync snapshots" on storage.objects
  using (bucket_id = 'sync-snapshots' and (storage.foldername(name))[1] = (select auth.uid())::text
         and (select public.sync_caller_device()) is not null);

-- Removing: as before, but only from a device that syncs, never itself, and the epoch moves
-- under the same flag as the revoke.
create or replace function public.sync_remove(target text, new_epoch integer, recovery_wrapped text, recovery_public text, keys jsonb)
returns void
language plpgsql
security definer
set search_path = ''
as $$
declare
  uid uuid := auth.uid();
  me text;
  current_epoch integer;
  target_session uuid;
begin
  if uid is null or not public.sync_session_live() then
    raise exception 'Sign in again first.';
  end if;
  me := public.sync_caller_device();
  if me is null then
    raise exception 'This device isn''t syncing with this account.';
  end if;
  if target = me then
    raise exception 'This device can''t remove itself.';
  end if;
  select v.epoch into current_epoch from public.sync_vaults v where v.user_id = uid for update;
  if current_epoch is null then
    raise exception 'This account doesn''t sync.';
  end if;
  if new_epoch <> current_epoch + 1 then
    raise exception 'Another device changed the sync key first. Try again.';
  end if;
  select d.session_id into target_session
    from public.sync_devices d
   where d.user_id = uid and d.id = target and d.revoked_at is null;
  if not found then
    raise exception 'That device isn''t syncing with this account.';
  end if;
  if jsonb_typeof(keys) <> 'array' or not exists (
       select 1 from jsonb_array_elements(keys) k where k ->> 'holder' = 'back') then
    raise exception 'The new key is missing its link to the old one.';
  end if;
  if exists (select 1 from jsonb_array_elements(keys) k where k ->> 'holder' = target) then
    raise exception 'The removed device can''t get the new key.';
  end if;

  perform set_config('sanctum.removing', 'on', true);
  update public.sync_devices set revoked_at = now() where user_id = uid and id = target;
  if target_session is not null then
    delete from auth.sessions where id = target_session and user_id = uid;
  end if;
  insert into public.sync_keys (user_id, epoch, holder, wrapped)
    select uid, new_epoch, k ->> 'holder', k ->> 'wrapped' from jsonb_array_elements(keys) k;
  update public.sync_vaults v
     set epoch = new_epoch,
         recovery_wrapped = sync_remove.recovery_wrapped,
         recovery_public = sync_remove.recovery_public
   where v.user_id = uid;
  perform set_config('sanctum.removing', 'off', true);
end;
$$;
revoke all on function public.sync_remove(text, integer, text, text, jsonb) from public, anon;
grant execute on function public.sync_remove(text, integer, text, text, jsonb) to authenticated;

-- Compaction: from a device that syncs (review I: it lacked the live-session check). Marking
-- devices that missed batches goes through the device trigger's `compacting` door.
create or replace function public.sync_compact()
returns bigint
language plpgsql
security definer
set search_path = ''
as $$
declare
  uid uuid := (select auth.uid());
  snap jsonb;
  max_id bigint;
  covered bigint;
  reads bigint;
  f bigint;
begin
  if uid is null or not public.sync_session_live() then
    raise exception 'Sign in again first.';
  end if;
  if public.sync_caller_device() is null then
    raise exception 'This device isn''t syncing with this account.';
  end if;
  select v.recovery_snapshot into snap from public.sync_vaults v where v.user_id = uid;
  if snap is null or snap->>'cursor' is null or snap->>'device' is null then
    return 0;
  end if;
  select coalesce(max(o.id), 0) into max_id from public.sync_ops o where o.user_id = uid;

  -- The copy has what its maker had read, and the maker's own batches up to the last it sent.
  select coalesce(min(o.id) - 1, max_id) into covered
    from public.sync_ops o
   where o.user_id = uid
     and o.id > (snap->>'cursor')::bigint
     and not (o.device_id = snap->>'device' and o.id <= coalesce((snap->>'sent')::bigint, 0));

  -- Each device has read through its last ack, and has its own batches.
  select min(coalesce(
           (select min(o.id) - 1 from public.sync_ops o
             where o.user_id = uid and o.id > d.last_op_id and o.device_id <> d.id),
           max_id))
    into reads
    from public.sync_devices d
   where d.user_id = uid and d.revoked_at is null and d.last_seen_at > now() - interval '30 days';
  if reads is null then
    return 0;
  end if;

  f := least(covered, reads);
  if f <= 0 then
    return 0;
  end if;

  perform set_config('sanctum.compacting', 'on', true);
  update public.sync_devices d
     set missed = true
   where d.user_id = uid
     and d.revoked_at is null
     and coalesce(
           (select min(o.id) - 1 from public.sync_ops o
             where o.user_id = uid and o.id > d.last_op_id and o.device_id <> d.id),
           max_id) < f;
  perform set_config('sanctum.compacting', 'off', true);

  delete from public.sync_ops o where o.user_id = uid and o.id <= f;
  return f;
end;
$$;
revoke all on function public.sync_compact() from public, anon;
grant execute on function public.sync_compact() to authenticated;
