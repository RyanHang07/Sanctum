-- Cross-device sync: live seals on your other devices (decided 2026-12-03, 3.5f).
-- Each device row carries a live note: while that device is sealed, a small ciphertext sealed
-- under the vault key like an op (the session's sync id, profile, start, planned end, focus so
-- far, idle, the writer's clock). The other devices read it with the device list they already
-- fetch each pass. Nothing goes in sync_ops, so heartbeats don't grow the log or the copy.
-- END-TO-END ENCRYPTED, as before: the server sees only when a note is written or cleared,
-- so when seals start and end.
--
-- Rules:
--   * sync_live_set(device, live) writes the caller's own note: a live session and the caller's
--     own bound, unremoved row (sync_caller_device()). null clears it.
--   * live_at is the server's time of the last write, set here and by the trigger below, never
--     by a client.
--   * sync_remove clears the removed device's note.

alter table public.sync_devices
  -- At most 1 KB of ciphertext, in hex.
  add column live text check (live ~ '^[0-9a-f]+$' and length(live) <= 2048),
  add column live_at timestamptz;

-- live_at follows live: the server's time when it changes, null when it's cleared, and never
-- a client's own value.
create or replace function public.sync_devices_live()
returns trigger
language plpgsql
set search_path = ''
as $$
begin
  if tg_op = 'INSERT' then
    new.live_at := case when new.live is null then null else now() end;
    return new;
  end if;
  if new.live is distinct from old.live then
    new.live_at := case when new.live is null then null else now() end;
  else
    new.live_at := old.live_at;
  end if;
  return new;
end;
$$;
revoke all on function public.sync_devices_live() from public, anon, authenticated;

-- Fires before sync_devices_lock (name order), which still decides who may change the row.
create trigger sync_devices_live
  before insert or update on public.sync_devices
  for each row execute function public.sync_devices_live();

-- Writes (or with null, clears) the caller's own live note.
create or replace function public.sync_live_set(device text, live text)
returns void
language plpgsql
security definer
set search_path = ''
as $$
declare
  uid uuid := auth.uid();
  me text;
begin
  if uid is null or not public.sync_session_live() then
    raise exception 'Sign in again first.';
  end if;
  me := public.sync_caller_device();
  if me is null then
    raise exception 'This device isn''t syncing with this account.';
  end if;
  if device is distinct from me then
    raise exception 'A device can write only its own seal.';
  end if;
  update public.sync_devices d
     set live = sync_live_set.live,
         live_at = case when sync_live_set.live is null then null else now() end
   where d.user_id = uid and d.id = me and d.revoked_at is null;
end;
$$;
revoke all on function public.sync_live_set(text, text) from public, anon;
grant execute on function public.sync_live_set(text, text) to authenticated;

-- Removing: as in 20261203120000_sync_device_bound.sql, and the removed device's live note is
-- cleared with the revoke.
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
  update public.sync_devices set revoked_at = now(), live = null, live_at = null where user_id = uid and id = target;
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
