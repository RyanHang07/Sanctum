-- A signed-in session can read, create and update its vault, but not delete it (security
-- review 2026-12-01). A stolen session could otherwise wipe the recovery path. The vault still
-- goes with the account, through the cascade from auth.users when account-delete runs.
drop policy "owner manages own vault" on public.sync_vaults;

create policy "owner reads own vault" on public.sync_vaults
  for select to authenticated
  using (user_id = (select auth.uid()));

create policy "owner creates own vault" on public.sync_vaults
  for insert to authenticated
  with check (user_id = (select auth.uid()));

create policy "owner updates own vault" on public.sync_vaults
  for update to authenticated
  using (user_id = (select auth.uid()))
  with check (user_id = (select auth.uid()));
