-- Cross-device sync, phase 3: live changes (docs/decisions/2026-12-01-cross-device-sync.md, 3.1).
-- END-TO-END ENCRYPTED: each row is one batch of changes sealed under the vault key, bound to
-- the account, the PC that sent it, the key's epoch and the batch id. The server sees which PC
-- sent a batch, when, and its size. Nothing here can read a routine, a note or a window title.

create table public.sync_ops (
  id         bigint generated always as identity primary key,
  user_id    uuid not null default auth.uid() references auth.users (id) on delete cascade,
  device_id  text not null check (device_id ~ '^[0-9a-f]{32}$'),
  epoch      integer not null check (epoch >= 1),
  batch      text not null check (batch ~ '^[0-9a-f]{32}$'),
  body       text not null check (body ~ '^[0-9a-f]+$' and length(body) <= 8388608),
  created_at timestamptz not null default now(),
  unique (user_id, batch)
);
create index sync_ops_user_id_idx on public.sync_ops (user_id, id);

alter table public.sync_ops enable row level security;

create policy "owner reads own ops" on public.sync_ops
  for select to authenticated
  using (user_id = (select auth.uid()));

-- Only a PC of this account that hasn't been removed can add changes.
create policy "a current PC adds ops" on public.sync_ops
  for insert to authenticated
  with check (
    user_id = (select auth.uid())
    and exists (
      select 1 from public.sync_devices d
      where d.user_id = (select auth.uid()) and d.id = device_id and d.revoked_at is null
    )
  );

-- The server's clock, never the PC's: readers wait for recent batches to settle by it.
create or replace function public.sync_ops_stamp()
returns trigger
language plpgsql
set search_path = ''
as $$
begin
  new.created_at := now();
  return new;
end;
$$;
revoke all on function public.sync_ops_stamp() from public, anon, authenticated;
create trigger sync_ops_stamp
  before insert on public.sync_ops
  for each row execute function public.sync_ops_stamp();

-- How far each PC has read, so compaction knows what every PC already has.
alter table public.sync_devices add column last_op_id bigint not null default 0 check (last_op_id >= 0);
