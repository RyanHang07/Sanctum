-- Cross-device sync, phase 3: the Google Calendar lease (docs/decisions/2026-12-01-cross-device-sync.md
-- 3.4 and 3.5d). Only the PC holding the lease writes to Google, so two PCs never push the same
-- item twice or treat each other's events as leftovers. Whichever PC is awake takes it when the
-- last holder's 5 minutes run out; the holder renews it every calendar pass.
-- Which Google account the links belong to is a synced setting, end-to-end encrypted: the server
-- never learns it.

create table public.calendar_lease (
  user_id    uuid primary key default auth.uid() references auth.users (id) on delete cascade,
  device_id  text not null check (device_id ~ '^[0-9a-f]{32}$'),
  taken_at   timestamptz not null default now(),
  expires_at timestamptz not null
);

alter table public.calendar_lease enable row level security;
revoke all on table public.calendar_lease from anon;
create policy "owner reads own lease" on public.calendar_lease
  for select to authenticated
  using (user_id = (select auth.uid()));

-- Takes or renews the lease for `device` (one of the caller's PCs that isn't removed) for
-- `seconds` (60 to 600). Another PC's lease that hasn't run out stays. Returns the lease as it
-- now stands; `taken_at` changes only when the holder does, so a new holder knows to start over.
create or replace function public.calendar_lease_take(device text, seconds integer)
returns table (device_id text, taken_at timestamptz, expires_at timestamptz)
language plpgsql
security definer
set search_path = ''
as $$
#variable_conflict use_column
declare
  uid uuid := auth.uid();
begin
  if uid is null or not public.sync_session_live() then
    raise exception 'Sign in again first.';
  end if;
  if seconds < 60 or seconds > 600 then
    raise exception 'A lease runs 1 to 10 minutes.';
  end if;
  if not exists (
    select 1 from public.sync_devices d where d.user_id = uid and d.id = device and d.revoked_at is null
  ) then
    raise exception 'That device isn''t syncing with this account.';
  end if;
  insert into public.calendar_lease as l (user_id, device_id, taken_at, expires_at)
    values (uid, device, now(), now() + make_interval(secs => seconds))
  on conflict (user_id) do update
    set device_id = excluded.device_id,
        taken_at = case when l.device_id = excluded.device_id and l.expires_at >= now() then l.taken_at else now() end,
        expires_at = excluded.expires_at
    where l.device_id = excluded.device_id or l.expires_at < now();
  return query select l.device_id, l.taken_at, l.expires_at from public.calendar_lease l where l.user_id = uid;
end;
$$;
revoke all on function public.calendar_lease_take(text, integer) from public, anon;
grant execute on function public.calendar_lease_take(text, integer) to authenticated;

-- Lets the lease go at once (Google disconnected, or the calendar removed), so another PC can
-- take it without waiting out the 5 minutes.
create or replace function public.calendar_lease_release(device text)
returns void
language plpgsql
security definer
set search_path = ''
as $$
begin
  if auth.uid() is null or not public.sync_session_live() then
    raise exception 'Sign in again first.';
  end if;
  update public.calendar_lease l set expires_at = now()
   where l.user_id = auth.uid() and l.device_id = device and l.expires_at > now();
end;
$$;
revoke all on function public.calendar_lease_release(text) from public, anon;
grant execute on function public.calendar_lease_release(text) to authenticated;
