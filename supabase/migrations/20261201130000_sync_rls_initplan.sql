-- Sync tables: auth.uid() evaluated once per query, not once per row (Supabase advisor
-- auth_rls_initplan). Same rules as 20261201120000_sync_pairing.sql.
alter policy "owner manages own vault" on public.sync_vaults
  using (user_id = (select auth.uid()))
  with check (user_id = (select auth.uid()));

alter policy "owner manages own devices" on public.sync_devices
  using (user_id = (select auth.uid()))
  with check (user_id = (select auth.uid()));

alter policy "owner manages own pairings" on public.sync_pairings
  using (user_id = (select auth.uid()))
  with check (user_id = (select auth.uid()));
