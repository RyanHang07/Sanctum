-- Add a device is rate-limited (migrations/20261203130000_sync_pairing_rate.sql): one new code
-- per account every 30 seconds, 10 an hour. run.ps1 loads stub.sql and every migration first.
-- Each check prints "ok: ..."; the first failure stops the run.
\set ON_ERROR_STOP 1
set client_min_messages = notice;

-- An account of its own, apart from sync_device_bound's, with one device that syncs.
create function test.r() returns uuid language sql immutable as $$ select '22222222-2222-2222-2222-222222222222'::uuid $$;
grant execute on function test.r() to authenticated;
create table test.rsess (name text primary key, id uuid);
grant select on test.rsess to authenticated;
insert into test.rsess values ('desk', test.sign_in(test.r())), ('other', test.sign_in('33333333-3333-3333-3333-333333333333'));

select test.as(test.r(), (select id from test.rsess where name = 'desk'));
insert into public.sync_vaults (recovery_wrapped, recovery_public) values ('aa', 'aa');
insert into public.sync_devices (id, name, session_id) values ('e1000000000000000000000000000000', 'Desk', (select id from test.rsess where name = 'desk'));

-- 1. The first code goes through; a second straight after is refused, in a plain sentence.
insert into public.sync_pairings (id, spake_a) values (repeat('1', 32), 'aa');
select test.ok(exists (select 1 from public.sync_pairings where id = repeat('1', 32)), 'the first code is made');
select test.fails('insert into public.sync_pairings (id, spake_a) values (''' || repeat('2', 32) || ''', ''aa'')',
                  'Wait a moment before making another code.', 'a second code within 30 seconds is refused');

-- 2. Deleting the pairing doesn't reset the count.
delete from public.sync_pairings where id = repeat('1', 32);
select test.fails('insert into public.sync_pairings (id, spake_a) values (''' || repeat('2', 32) || ''', ''aa'')',
                  'Wait a moment', 'deleting the code doesn''t make room for another');

-- 3. No client can read or clear the count.
select test.fails('select count(*) from public.sync_pairing_starts', 'permission denied', 'a client can''t read the count');
select test.fails('delete from public.sync_pairing_starts', 'permission denied', 'a client can''t clear the count');

-- 4. Thirty seconds on, the next code goes through.
select test.server();
update public.sync_pairing_starts set at = at - interval '31 seconds' where user_id = test.r();
select test.as(test.r(), (select id from test.rsess where name = 'desk'));
insert into public.sync_pairings (id, spake_a) values (repeat('2', 32), 'aa');
select test.ok(exists (select 1 from public.sync_pairings where id = repeat('2', 32)), 'after 30 seconds a new code is made');

-- 5. Ten in the hour is the most, however far apart.
select test.server();
delete from public.sync_pairing_starts where user_id = test.r();
insert into public.sync_pairing_starts (user_id, at)
  select test.r(), now() - make_interval(mins => 5 * i) from generate_series(1, 10) i;
select test.as(test.r(), (select id from test.rsess where name = 'desk'));
select test.fails('insert into public.sync_pairings (id, spake_a) values (''' || repeat('3', 32) || ''', ''aa'')',
                  'a lot of codes in an hour', 'an eleventh code in the hour is refused');

-- Older than an hour no longer counts.
select test.server();
update public.sync_pairing_starts set at = at - interval '1 hour' where user_id = test.r() and at < now() - interval '45 minutes';
select test.as(test.r(), (select id from test.rsess where name = 'desk'));
insert into public.sync_pairings (id, spake_a) values (repeat('3', 32), 'aa');
select test.ok(exists (select 1 from public.sync_pairings where id = repeat('3', 32)), 'codes from over an hour ago fall out of the count');

-- 6. A device that doesn't sync is told that, and its try isn't counted.
select test.server();
select count(*) as before from public.sync_pairing_starts where user_id = '33333333-3333-3333-3333-333333333333' \gset
select test.as('33333333-3333-3333-3333-333333333333', (select id from test.rsess where name = 'other'));
select test.fails('insert into public.sync_pairings (id, spake_a) values (''' || repeat('4', 32) || ''', ''aa'')',
                  'isn''t syncing', 'a device that doesn''t sync hears why first');
select test.server();
select test.ok((select count(*) from public.sync_pairing_starts where user_id = '33333333-3333-3333-3333-333333333333') = :before,
               'a refused try isn''t counted');

-- 7. The server itself isn't limited.
insert into public.sync_pairings (id, user_id, spake_a) values (repeat('5', 32), test.r(), 'aa');
insert into public.sync_pairings (id, user_id, spake_a) values (repeat('6', 32), test.r(), 'aa');
select test.ok((select count(*) from public.sync_pairings where id in (repeat('5', 32), repeat('6', 32))) = 2, 'the server makes codes without the limit');

\echo 'sync_pairing_rate: all passed'
