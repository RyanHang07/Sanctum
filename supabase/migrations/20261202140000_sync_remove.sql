-- Cross-device sync, phase 3, Slice D: removing a PC (docs/decisions/2026-12-01-cross-device-sync.md
-- 3.3 and 3.5b). Removing a PC marks it revoked, ends its sign-in session, and moves the account
-- to a new vault key, wrapped to each remaining PC's public key and to the recovery key. All of it
-- happens in one call (sync_remove), so a half-done removal can't leave PCs on different keys.
-- END-TO-END ENCRYPTED: keys arrive here only wrapped; the server can't unwrap or forge them.

-- Each PC's X25519 public key, sealed under the vault key of `key_epoch` so the server can't
-- swap in its own, and the sign-in session it syncs under (so removing it can end that session).
alter table public.sync_devices
  add column public_key text check (public_key ~ '^[0-9a-f]+$' and length(public_key) <= 512),
  add column key_epoch integer check (key_epoch >= 1),
  add column session_id uuid;

-- The recovery key's X25519 public key, sealed under the current vault key, so any PC can wrap a
-- new key to the recovery key without knowing it. Changes only with a new epoch.
alter table public.sync_vaults
  add column recovery_public text check (recovery_public ~ '^[0-9a-f]+$' and length(recovery_public) <= 512);

-- Each epoch's key, wrapped for each PC that stays (holder = its device id), and the previous
-- epoch's key sealed under this one (holder = 'back'), so a PC with the newest key can still read
-- batches and copies made under older ones. Written only by sync_remove.
create table public.sync_keys (
  user_id    uuid not null default auth.uid() references auth.users (id) on delete cascade,
  epoch      integer not null check (epoch >= 2),
  holder     text not null check (holder = 'back' or holder ~ '^[0-9a-f]{32}$'),
  wrapped    text not null check (wrapped ~ '^[0-9a-f]+$' and length(wrapped) <= 1024),
  created_at timestamptz not null default now(),
  primary key (user_id, epoch, holder)
);

alter table public.sync_keys enable row level security;
revoke all on table public.sync_keys from anon;
create policy "owner reads own keys" on public.sync_keys
  for select to authenticated
  using (user_id = (select auth.uid()));

-- True while the caller's sign-in session still exists. Removing a PC deletes its session, and
-- every sync write checks this, so the removed PC's access token, though not yet expired, can't
-- write anything.
create or replace function public.sync_session_live()
returns boolean
language sql
stable
security definer
set search_path = ''
as $$
  select exists (
    select 1 from auth.sessions s
    where s.id = nullif(auth.jwt() ->> 'session_id', '')::uuid
      and s.user_id = auth.uid()
  );
$$;
revoke all on function public.sync_session_live() from public, anon;
grant execute on function public.sync_session_live() to authenticated;

-- Sync writes need a live session.
alter policy "owner updates own vault" on public.sync_vaults
  using (user_id = (select auth.uid()) and (select public.sync_session_live()))
  with check (user_id = (select auth.uid()) and (select public.sync_session_live()));
alter policy "owner creates own vault" on public.sync_vaults
  with check (user_id = (select auth.uid()) and (select public.sync_session_live()));
alter policy "owner manages own pairings" on public.sync_pairings
  using (user_id = (select auth.uid()) and (select public.sync_session_live()))
  with check (user_id = (select auth.uid()) and (select public.sync_session_live()));

-- Devices: read your own; add or update with a live session; never delete (a removed PC's row
-- stays revoked until it joins again with a code).
drop policy "owner manages own devices" on public.sync_devices;
create policy "owner reads own devices" on public.sync_devices
  for select to authenticated
  using (user_id = (select auth.uid()));
create policy "owner adds own devices" on public.sync_devices
  for insert to authenticated
  with check (user_id = (select auth.uid()) and (select public.sync_session_live()));
create policy "owner updates own devices" on public.sync_devices
  for update to authenticated
  using (user_id = (select auth.uid()) and (select public.sync_session_live()))
  with check (user_id = (select auth.uid()) and (select public.sync_session_live()));

-- A PC records only its own session, and only sync_remove marks a PC revoked. Joining again
-- clears the mark.
create or replace function public.sync_devices_lock()
returns trigger
language plpgsql
set search_path = ''
as $$
declare
  caller uuid := nullif(auth.jwt() ->> 'session_id', '')::uuid;
begin
  if (tg_op = 'INSERT' or new.session_id is distinct from old.session_id)
     and new.session_id is not null and new.session_id is distinct from caller then
    raise exception 'A device can record only its own sign-in.';
  end if;
  if new.revoked_at is not null
     and (tg_op = 'INSERT' or old.revoked_at is null or new.revoked_at <> old.revoked_at)
     and coalesce(current_setting('sanctum.removing', true), '') <> 'on' then
    raise exception 'Remove a device from Setup.';
  end if;
  return new;
end;
$$;
revoke all on function public.sync_devices_lock() from public, anon, authenticated;
create trigger sync_devices_lock
  before insert or update on public.sync_devices
  for each row execute function public.sync_devices_lock();

-- The recovery key's public half changes only with a new epoch, like its wrap.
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
  if new.epoch <> old.epoch and new.epoch <> old.epoch + 1 then
    raise exception 'The vault epoch only moves up by one.';
  end if;
  if new.recovery_wrapped <> old.recovery_wrapped and new.epoch = old.epoch then
    raise exception 'The recovery key changes only with a new epoch.';
  end if;
  if new.recovery_public is distinct from old.recovery_public and new.epoch = old.epoch then
    raise exception 'The recovery key changes only with a new epoch.';
  end if;
  if new.recovery_snapshot is distinct from old.recovery_snapshot then
    new.recovery_at := now();
  else
    new.recovery_at := old.recovery_at;
  end if;
  return new;
end;
$$;

-- Batches go out under the current key only, from a live session of a PC not removed. A PC still
-- on the old key after a removal is refused, picks up the new key, and sends again.
drop policy "a current PC adds ops" on public.sync_ops;
create policy "a current PC adds ops" on public.sync_ops
  for insert to authenticated
  with check (
    user_id = (select auth.uid())
    and (select public.sync_session_live())
    and epoch = (select v.epoch from public.sync_vaults v where v.user_id = (select auth.uid()))
    and exists (
      select 1 from public.sync_devices d
      where d.user_id = (select auth.uid()) and d.id = device_id and d.revoked_at is null
    )
  );

-- Snapshots: reads as before; writes need a live session.
drop policy "owner manages own sync snapshots" on storage.objects;
create policy "owner reads own sync snapshots" on storage.objects
  for select to authenticated
  using (bucket_id = 'sync-snapshots' and (storage.foldername(name))[1] = (select auth.uid())::text);
create policy "owner adds own sync snapshots" on storage.objects
  for insert to authenticated
  with check (bucket_id = 'sync-snapshots' and (storage.foldername(name))[1] = (select auth.uid())::text and (select public.sync_session_live()));
create policy "owner updates own sync snapshots" on storage.objects
  for update to authenticated
  using (bucket_id = 'sync-snapshots' and (storage.foldername(name))[1] = (select auth.uid())::text and (select public.sync_session_live()))
  with check (bucket_id = 'sync-snapshots' and (storage.foldername(name))[1] = (select auth.uid())::text and (select public.sync_session_live()));
create policy "owner deletes own sync snapshots" on storage.objects
  for delete to authenticated
  using (bucket_id = 'sync-snapshots' and (storage.foldername(name))[1] = (select auth.uid())::text and (select public.sync_session_live()));

-- Removes a PC and moves the account to the next key, in one step.
--   target           the PC to remove (not the caller's own)
--   new_epoch        the current epoch + 1; fails if another PC moved it first
--   recovery_wrapped the new key, wrapped to the recovery key's public key
--   recovery_public  the recovery key's public key, sealed under the new key
--   keys             [{"holder": "<device id>" | "back", "wrapped": "<hex>"}]
create or replace function public.sync_remove(target text, new_epoch integer, recovery_wrapped text, recovery_public text, keys jsonb)
returns void
language plpgsql
security definer
set search_path = ''
as $$
declare
  uid uuid := auth.uid();
  caller uuid := nullif(auth.jwt() ->> 'session_id', '')::uuid;
  current_epoch integer;
  target_session uuid;
begin
  if uid is null or not public.sync_session_live() then
    raise exception 'Sign in again first.';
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
  if target_session is not distinct from caller and caller is not null then
    raise exception 'This device can''t remove itself.';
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
  perform set_config('sanctum.removing', 'off', true);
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
end;
$$;
revoke all on function public.sync_remove(text, integer, text, text, jsonb) from public, anon;
grant execute on function public.sync_remove(text, integer, text, text, jsonb) to authenticated;
