-- Live seals on your other devices (migrations/20261203140000_sync_live_seals.sql, plan 3.5f): a
-- device writes only its own note, through sync_live_set; removal clears it. run.ps1 loads
-- stub.sql and every migration first. Each check prints "ok: ..."; the first failure stops the run.
\set ON_ERROR_STOP 1
set client_min_messages = notice;

-- An account of its own, with two devices that sync: Desk and Laptop, each bound to its sign-in.
create function test.l() returns uuid language sql immutable as $$ select '44444444-4444-4444-4444-444444444444'::uuid $$;
grant execute on function test.l() to authenticated;
create table test.lsess (name text primary key, id uuid);
grant select on test.lsess to authenticated;
create function test.lsid(n text) returns uuid language sql stable as $$ select id from test.lsess where name = n $$;
grant execute on function test.lsid(text) to authenticated;
insert into test.lsess values ('desk', test.sign_in(test.l())), ('laptop', test.sign_in(test.l())), ('stranger', test.sign_in('55555555-5555-5555-5555-555555555555'));

\set desk   '''f1000000000000000000000000000000'''
\set laptop '''f2000000000000000000000000000000'''

select test.as(test.l(), test.lsid('desk'));
insert into public.sync_vaults (recovery_wrapped, recovery_public) values ('aa', 'aa');
insert into public.sync_devices (id, name, session_id) values (:desk, 'Desk', test.lsid('desk'));
-- Laptop joined with a code; the server adds its row here.
select test.server();
insert into public.sync_devices (user_id, id, name, session_id) values (test.l(), :laptop, 'Laptop', test.lsid('laptop'));

-- 1. A device writes its own note; live_at is the server's time.
select test.as(test.l(), test.lsid('desk'));
select public.sync_live_set(:desk, 'abcd');
select test.ok((select live = 'abcd' and live_at is not null and live_at <= now() from public.sync_devices where id = :desk), 'a device writes its own live note, stamped by the server');

-- The other device reads it with the device list.
select test.as(test.l(), test.lsid('laptop'));
select test.ok((select live from public.sync_devices where id = :desk) = 'abcd', 'the other device reads it with the device list');

-- 2. Not another device's row.
select test.fails(format('select public.sync_live_set(%L, %L)', :desk, 'ef01'), 'only its own seal', 'the RPC refuses another device''s row');
select test.ok((select live from public.sync_devices where id = :desk) = 'abcd', 'the note is unchanged');
select test.fails(format('update public.sync_devices set live = %L where id = %L', 'ef01', :desk), 'Only that device', 'nor straight through the table');

-- Not another account's, nor without a device.
select test.as('55555555-5555-5555-5555-555555555555', test.lsid('stranger'));
select test.fails(format('select public.sync_live_set(%L, %L)', :desk, 'ef01'), 'isn''t syncing', 'a sign-in without a device can''t write a note');

-- 3. Ciphertext only, at most 1 KB of it.
select test.as(test.l(), test.lsid('laptop'));
select test.fails(format('select public.sync_live_set(%L, %L)', :laptop, 'not hex'), 'check', 'a note is hex');
select test.fails(format('select public.sync_live_set(%L, %L)', :laptop, repeat('ab', 1025)), 'check', 'a note is at most 1 KB');
select public.sync_live_set(:laptop, repeat('ab', 1024));
select test.ok((select length(live) from public.sync_devices where id = :laptop) = 2048, 'a 1 KB note is taken');

-- 4. live_at can't be set by a client.
select test.as(test.l(), test.lsid('desk'));
update public.sync_devices set live_at = '2000-01-01' where id = :desk;
select test.ok((select live_at > '2001-01-01' from public.sync_devices where id = :desk), 'a client can''t move live_at');

-- 5. null clears it.
select public.sync_live_set(:desk, null);
select test.ok((select live is null and live_at is null from public.sync_devices where id = :desk), 'null clears the note');
select public.sync_live_set(:desk, 'abcd');

-- 6. Removal clears the removed device's note, and a removed device can't write one.
select public.sync_remove(:laptop, 2, 'bb', 'bb', format('[{"holder":"back","wrapped":"cc"},{"holder":%s,"wrapped":"dd"}]', to_json(:desk::text))::jsonb);
select test.server();
select test.ok((select revoked_at is not null and live is null and live_at is null from public.sync_devices where id = :laptop), 'removal clears the removed device''s note');
select test.ok((select live = 'abcd' from public.sync_devices where id = :desk), 'the device that removed it keeps its own');
-- Laptop signs in again; its row is still removed.
insert into test.lsess values ('laptop2', test.sign_in(test.l()));
select test.as(test.l(), test.lsid('laptop2'));
select test.fails(format('select public.sync_live_set(%L, %L)', :laptop, 'abcd'), 'isn''t syncing', 'the RPC refuses a removed device');

-- 7. Only for signed-in users.
select test.server();
set role anon;
select test.fails(format('select public.sync_live_set(%L, %L)', :desk, 'abcd'), 'permission denied', 'anon can''t call it');
reset role;

\echo 'sync_live_seals: all passed'
