-- Cross-device sync, phase 2: pairing and the first copy (docs/decisions/2026-12-01-cross-device-sync.md).
-- END-TO-END ENCRYPTED: every byte sync stores here is ciphertext under a vault key that only
-- the user's PCs hold. The server sees which PCs an account has, when they paired, and the
-- sizes of encrypted files. Nothing here can read a routine, a note or a window title.
-- Binary values are lowercase hex text (the app's own encoding).

-- The account's vault: the key's epoch (raised when a PC is removed, phase 3), the vault key
-- wrapped by the recovery key, and the standing recovery snapshot, refreshed about daily.
create table public.sync_vaults (
  user_id           uuid primary key default auth.uid() references auth.users (id) on delete cascade,
  epoch             integer not null default 1 check (epoch >= 1),
  recovery_wrapped  text not null check (recovery_wrapped ~ '^[0-9a-f]+$' and length(recovery_wrapped) <= 1024),
  -- {"id": "<hex>", "chunks": n}: files at sync-snapshots/<user>/recovery/<id>/<i>.
  recovery_snapshot jsonb,
  recovery_at       timestamptz,
  created_at        timestamptz not null default now()
);

alter table public.sync_vaults enable row level security;
create policy "owner manages own vault" on public.sync_vaults
  for all to authenticated
  using (user_id = auth.uid())
  with check (user_id = auth.uid());

-- The wrapped key changes only together with a new epoch, one step at a time.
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
  if new.recovery_snapshot is distinct from old.recovery_snapshot then
    new.recovery_at := now();
  else
    new.recovery_at := old.recovery_at;
  end if;
  return new;
end;
$$;
revoke all on function public.sync_vaults_lock() from public, anon, authenticated;
create trigger sync_vaults_lock
  before insert or update on public.sync_vaults
  for each row execute function public.sync_vaults_lock();

-- The account's PCs, as each names itself (the Windows computer name, editable).
create table public.sync_devices (
  user_id      uuid not null default auth.uid() references auth.users (id) on delete cascade,
  id           text not null check (id ~ '^[0-9a-f]{32}$'),
  name         text not null check (length(name) between 1 and 80),
  created_at   timestamptz not null default now(),
  last_seen_at timestamptz not null default now(),
  revoked_at   timestamptz,
  primary key (user_id, id)
);

alter table public.sync_devices enable row level security;
create policy "owner manages own devices" on public.sync_devices
  for all to authenticated
  using (user_id = auth.uid())
  with check (user_id = auth.uid());

-- A pairing: the syncing PC's SPAKE2 message, then the joining PC's, then the delivery (the
-- vault key and where the first copy is, encrypted under the handshake key). Each step is
-- written once. A pairing lasts 5 minutes from the server's clock and takes one answer, so a
-- wrong code burns it.
create table public.sync_pairings (
  id           text primary key check (id ~ '^[0-9a-f]{32}$'),
  user_id      uuid not null default auth.uid() references auth.users (id) on delete cascade,
  spake_a      text not null check (spake_a ~ '^[0-9a-f]+$' and length(spake_a) <= 256),
  spake_b      text check (spake_b ~ '^[0-9a-f]+$' and length(spake_b) <= 256),
  joining_name text check (length(joining_name) between 1 and 80),
  wrapped      text check (wrapped ~ '^[0-9a-f]+$' and length(wrapped) <= 4096),
  created_at   timestamptz not null default now(),
  expires_at   timestamptz not null default now() + interval '5 minutes',
  used_at      timestamptz
);
create index sync_pairings_user on public.sync_pairings (user_id, created_at desc);

alter table public.sync_pairings enable row level security;
create policy "owner manages own pairings" on public.sync_pairings
  for all to authenticated
  using (user_id = auth.uid())
  with check (user_id = auth.uid());

create or replace function public.sync_pairings_lock()
returns trigger
language plpgsql
set search_path = ''
as $$
begin
  if tg_op = 'INSERT' then
    new.created_at := now();
    new.expires_at := now() + interval '5 minutes';
    new.spake_b := null;
    new.joining_name := null;
    new.wrapped := null;
    new.used_at := null;
    return new;
  end if;
  if new.id <> old.id or new.user_id <> old.user_id or new.spake_a <> old.spake_a
     or new.created_at <> old.created_at or new.expires_at <> old.expires_at then
    raise exception 'A pairing''s start can''t change.';
  end if;
  -- The answer: once, before the pairing expires or is used.
  if new.spake_b is distinct from old.spake_b or new.joining_name is distinct from old.joining_name then
    if old.spake_b is not null or old.used_at is not null or old.expires_at <= now() or new.spake_b is null then
      raise exception 'This pairing was already answered or has expired.';
    end if;
  end if;
  -- The delivery: once, after the answer.
  if new.wrapped is distinct from old.wrapped then
    if old.wrapped is not null or new.spake_b is null or old.used_at is not null or new.wrapped is null then
      raise exception 'This pairing can''t take a delivery now.';
    end if;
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
revoke all on function public.sync_pairings_lock() from public, anon, authenticated;
create trigger sync_pairings_lock
  before insert or update on public.sync_pairings
  for each row execute function public.sync_pairings_lock();

-- Snapshots: encrypted chunks of at most 8 MB, under the owner's own folder:
-- <user>/join/<pairing id>/<i> (deleted once joined, or within a day) and
-- <user>/recovery/<id>/<i> (one standing copy).
insert into storage.buckets (id, name, public, file_size_limit, allowed_mime_types)
values ('sync-snapshots', 'sync-snapshots', false, 9437184, array['application/octet-stream'])
on conflict (id) do nothing;

create policy "owner manages own sync snapshots" on storage.objects
  for all to authenticated
  using (bucket_id = 'sync-snapshots' and (storage.foldername(name))[1] = auth.uid()::text)
  with check (bucket_id = 'sync-snapshots' and (storage.foldername(name))[1] = auth.uid()::text);

-- Only signed-in owners, through RLS; nothing is open to anon.
revoke all on table public.sync_vaults, public.sync_devices, public.sync_pairings from anon;
