-- Cross-device sync: Add a device is rate-limited (2026-12-03). An account makes at most one new
-- pairing code every 30 seconds and 10 an hour, so a script with a stolen sign-in can't churn
-- codes, and a run of guesses on the other side has few codes to guess at. The app waits the
-- same 30 seconds before it offers New code; this is the rule it can't skip.
--
-- Counted in a table of its own, not sync_pairings: the app deletes old pairings as it cleans
-- up, and a client can delete its own, so counting those would forget codes it had made. The
-- count holds only a user and a time, and no client can read or write it.
-- The refusal is a raise exception (P0001), so the app shows its sentence as it is.

create table public.sync_pairing_starts (
  user_id uuid not null references auth.users (id) on delete cascade,
  at      timestamptz not null default now()
);
create index sync_pairing_starts_user on public.sync_pairing_starts (user_id, at desc);

alter table public.sync_pairing_starts enable row level security;
-- No policies: only the trigger below (security definer) touches it.
revoke all on table public.sync_pairing_starts from public, anon, authenticated;

create or replace function public.sync_pairings_rate()
returns trigger
language plpgsql
security definer
set search_path = ''
as $$
declare
  uid uuid := auth.uid();
  latest timestamptz;
  hour integer;
begin
  -- The server itself (service role, maintenance) isn't limited.
  if uid is null then
    return new;
  end if;
  -- One check at a time per account, so two codes asked for at once can't both slip under.
  perform pg_advisory_xact_lock(hashtextextended('sanctum.sync_pairings_rate:' || uid::text, 0));
  delete from public.sync_pairing_starts s where s.user_id = uid and s.at < now() - interval '1 hour';
  select max(s.at), count(*) into latest, hour from public.sync_pairing_starts s where s.user_id = uid;
  if latest is not null and latest > now() - interval '30 seconds' then
    raise exception 'Wait a moment before making another code.';
  end if;
  if hour >= 10 then
    raise exception 'That''s a lot of codes in an hour. Wait a while before making another.';
  end if;
  insert into public.sync_pairing_starts (user_id, at) values (uid, now());
  return new;
end;
$$;
revoke all on function public.sync_pairings_rate() from public, anon, authenticated;

-- Runs after sync_pairings_lock (triggers on one event fire in name order), so a device that
-- doesn't sync is told that first and its refused try isn't counted.
create trigger sync_pairings_rate
  before insert on public.sync_pairings
  for each row execute function public.sync_pairings_rate();
