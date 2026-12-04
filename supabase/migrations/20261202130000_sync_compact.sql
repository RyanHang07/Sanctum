-- Cross-device sync, phase 3: compaction (docs/decisions/2026-12-01-cross-device-sync.md, 3.1).
-- After a PC refreshes the recovery copy, it asks the server to delete the change batches that
-- the copy covers and that every PC seen in the last 30 days has read (or sent itself). A PC
-- away longer that hadn't read them is marked: it catches up from the recovery copy instead.
-- The server decides what goes from its own rows; nothing here reads a batch's contents.

-- Set by sync_compact; cleared by the PC once it has taken the recovery copy.
alter table public.sync_devices add column missed boolean not null default false;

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
  if uid is null then
    raise exception 'Sign in first.';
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

  -- Each PC has read through its last ack, and has its own batches.
  select min(coalesce(
           (select min(o.id) - 1 from public.sync_ops o
             where o.user_id = uid and o.id > d.last_op_id and o.device_id <> d.id),
           max_id))
    into reads
    from public.sync_devices d
   where d.user_id = uid and d.revoked_at is null and d.last_seen_at > now() - interval '30 days';
  -- No PC seen lately: nothing goes.
  if reads is null then
    return 0;
  end if;

  f := least(covered, reads);
  if f <= 0 then
    return 0;
  end if;

  -- PCs away that hadn't read what goes now.
  update public.sync_devices d
     set missed = true
   where d.user_id = uid
     and d.revoked_at is null
     and coalesce(
           (select min(o.id) - 1 from public.sync_ops o
             where o.user_id = uid and o.id > d.last_op_id and o.device_id <> d.id),
           max_id) < f;

  delete from public.sync_ops o where o.user_id = uid and o.id <= f;
  return f;
end;
$$;
revoke all on function public.sync_compact() from public, anon;
grant execute on function public.sync_compact() to authenticated;
