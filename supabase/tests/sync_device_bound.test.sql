-- Review 2026-12-03, C1, C3, C4: a device acts only through its own row
-- (migrations/20261203120000_sync_device_bound.sql). run.ps1 loads stub.sql and every
-- migration first. Each check prints "ok: ..."; the first failure stops the run.
\set ON_ERROR_STOP 1
set client_min_messages = notice;

-- One account. Desk syncs first; Laptop joins with a code; Attacker is someone with the
-- password but no code.
create table test.sess (name text primary key, id uuid);
grant select on test.sess to authenticated;
create function test.sid(n text) returns uuid language sql stable as $$ select id from test.sess where name = n $$;
grant execute on function test.sid(text) to authenticated;

create function test.u() returns uuid language sql immutable as $$ select '11111111-1111-1111-1111-111111111111'::uuid $$;
grant execute on function test.u() to authenticated;

-- Device ids.
\set desk   '''d1000000000000000000000000000000'''
\set laptop '''d2000000000000000000000000000000'''
\set other  '''d3000000000000000000000000000000'''
\set spare  '''d4000000000000000000000000000000'''

insert into test.sess values ('desk', test.sign_in(test.u())), ('laptop', test.sign_in(test.u())), ('attacker', test.sign_in(test.u()));
insert into storage.buckets (id, name) values ('sync-snapshots', 'sync-snapshots') on conflict do nothing;

-- 1. The first device creates the vault and adds itself without a code.
select test.as(test.u(), test.sid('desk'));
insert into public.sync_vaults (recovery_wrapped, recovery_public) values ('aa', 'aa');
insert into public.sync_devices (id, name, session_id) values (:desk, 'Desk', test.sid('desk'));
select test.ok(public.sync_caller_device() = :desk, 'the first device adds itself and is the caller''s device');
select test.ok((select session_id from public.sync_devices where id = :desk) = test.sid('desk'), 'its row is bound to its sign-in');

-- 2. Another sign-in can't add a device without a code while Desk is signed in.
select test.as(test.u(), test.sid('laptop'));
select test.fails(format('insert into public.sync_devices (id, name) values (%L, %L)', :laptop, 'Laptop'),
                  'Join with a code', 'a second device needs a code');
select test.ok(public.sync_caller_device() is null, 'a sign-in without a device row is no device');

-- An unbound sign-in can't offer a code, move the epoch, or write the vault.
select test.fails('insert into public.sync_pairings (id, spake_a) values (''' || repeat('a', 32) || ''', ''aa'')',
                  'isn''t syncing', 'only a device that syncs offers a code');
select test.ok(test.touched('update public.sync_vaults set recovery_snapshot = ''{"id":"ab","chunks":1}'' returning 1') = 0,
               'an unbound sign-in can''t write the vault');

-- 3. Desk offers a code; Laptop answers; Desk delivers; Laptop joins.
select test.as(test.u(), test.sid('desk'));
insert into public.sync_pairings (id, spake_a) values (repeat('b', 32), 'aa');
select test.as(test.u(), test.sid('laptop'));
update public.sync_pairings set spake_b = 'bb', joining_name = 'Laptop' where id = repeat('b', 32);
select test.ok((select answered_session from public.sync_pairings where id = repeat('b', 32)) = test.sid('laptop'),
               'the pairing records the session that answered');
select test.fails('update public.sync_pairings set wrapped = ''cc'' where id = ''' || repeat('b', 32) || '''',
                  'isn''t syncing', 'the joining side can''t deliver to itself');
select test.ok(test.touched('update public.sync_pairings set claimed_by = ''' || repeat('e', 32) || ''' where id = ''' || repeat('b', 32) || ''' returning 1') = 1
               and (select claimed_by from public.sync_pairings where id = repeat('b', 32)) is null,
               'a client can''t mark a pairing claimed');
select test.as(test.u(), test.sid('desk'));
update public.sync_pairings set wrapped = 'cc' where id = repeat('b', 32);
select test.as(test.u(), test.sid('laptop'));
update public.sync_pairings set used_at = now() where id = repeat('b', 32);

-- Someone else with the password can't use Laptop's code.
select test.as(test.u(), test.sid('attacker'));
select test.fails(format('insert into public.sync_devices (id, name) values (%L, %L)', :other, 'Other'),
                  'Join with a code', 'a code works only for the sign-in that answered it');

select test.as(test.u(), test.sid('laptop'));
insert into public.sync_devices (id, name, session_id) values (:laptop, 'Laptop', test.sid('laptop'));
select test.ok(public.sync_caller_device() = :laptop, 'the device that answered joins with the code');
select test.ok((select claimed_by from public.sync_pairings where id = repeat('b', 32)) = :laptop, 'the code is spent on it');
select test.fails(format('insert into public.sync_devices (id, name) values (%L, %L)', :other, 'Other'),
                  'Join with a code', 'one code adds one device');

-- The same device registering again (a rename, PostgREST's upsert) is an update, not a join.
insert into public.sync_devices (id, name, session_id, revoked_at) values (:laptop, 'Laptop 2', test.sid('laptop'), null)
  on conflict (user_id, id) do update set name = excluded.name, session_id = excluded.session_id, revoked_at = excluded.revoked_at;
select test.ok((select name from public.sync_devices where id = :laptop) = 'Laptop 2', 'a device renames itself');

-- 4. Laptop can't touch Desk's row (C1).
select test.fails(format('update public.sync_devices set public_key = %L, key_epoch = 1 where id = %L', 'ee', :desk),
                  'Only that device', 'a device can''t replace another device''s public key');
select test.fails(format('update public.sync_devices set session_id = %L where id = %L', test.sid('laptop'), :desk),
                  'still signed in', 'a device can''t take over another device that is signed in');
select test.fails(format('update public.sync_devices set session_id = %L where id = %L', test.sid('attacker'), :desk),
                  'own sign-in', 'a device can''t write another sign-in into a row');
select test.fails(format('update public.sync_devices set last_op_id = 999 where id = %L', :desk),
                  'Only that device', 'a device can''t move another device''s read cursor');
select test.fails(format('update public.sync_devices set revoked_at = now() where id = %L', :desk),
                  'Remove a device from Setup', 'a device can''t mark another removed');
-- Its own row: fine.
update public.sync_devices set public_key = 'ab', key_epoch = 1, last_op_id = 5 where id = :laptop;
select test.ok((select public_key from public.sync_devices where id = :laptop) = 'ab', 'a device publishes its own key');

-- 5. Moving the epoch by hand is refused (C4).
select test.fails('update public.sync_vaults set epoch = 2, recovery_wrapped = ''bb''',
                  'only when a device is removed', 'the epoch moves only through sync_remove');

-- 6. Desk removes Laptop.
select test.as(test.u(), test.sid('desk'));
select test.fails(format('select public.sync_remove(%L, 2, %L, %L, %L::jsonb)', :desk, 'bb', 'bb', '[{"holder":"back","wrapped":"cc"}]'),
                  'can''t remove itself', 'a device can''t remove itself');
select public.sync_remove(:laptop, 2, 'bb', 'bb', format('[{"holder":"back","wrapped":"cc"},{"holder":%s,"wrapped":"dd"}]', to_json(:desk::text))::jsonb);
select test.ok((select revoked_at is not null from public.sync_devices where id = :laptop), 'the removed device is marked');
select test.ok((select epoch from public.sync_vaults) = 2, 'the epoch moved');
select test.server();
select test.ok(not exists (select 1 from auth.sessions where id = test.sid('laptop')), 'the removed device''s sign-in ended');

-- 7. The removed device signs in again with the password (C4).
insert into test.sess values ('laptop2', test.sign_in(test.u()));
select test.as(test.u(), test.sid('laptop2'));
select test.ok(public.sync_caller_device() is null, 'signed in again, it is no device');
select test.fails(format('insert into public.sync_devices (id, name, session_id, revoked_at) values (%L, %L, %L, null) on conflict (user_id, id) do update set revoked_at = excluded.revoked_at, session_id = excluded.session_id',
                         :laptop, 'Laptop', test.sid('laptop2')),
                  'Join with a code', 'it can''t add itself back without a code');
select test.fails(format('update public.sync_devices set name = %L where id = %L', 'x', :laptop),
                  'was removed', 'its removed row stays as it is');
select test.fails(format('select public.sync_remove(%L, 3, %L, %L, %L::jsonb)', :desk, 'bb', 'bb', '[{"holder":"back","wrapped":"cc"}]'),
                  'isn''t syncing', 'it can''t remove the others');
select test.fails(format('update public.sync_devices set public_key = %L, key_epoch = 2 where id = %L', 'ee', :desk),
                  'Only that device', 'it can''t replace a device''s public key');
select test.fails(format('insert into storage.objects (bucket_id, name) values (%L, %L)', 'sync-snapshots', test.u() || '/recovery/x/0'),
                  'row-level security', 'it can''t write snapshot files');
select test.server();
insert into storage.objects (bucket_id, name) values ('sync-snapshots', test.u() || '/recovery/old/0');
select test.as(test.u(), test.sid('laptop2'));
select test.ok(test.touched('delete from storage.objects where bucket_id = ''sync-snapshots'' returning 1') = 0, 'it can''t delete snapshot files');
select test.ok((select count(*) from storage.objects where bucket_id = 'sync-snapshots') = 1, 'it can still read them (ciphertext)');
select test.ok(test.touched('update public.sync_vaults set recovery_snapshot = ''{"id":"ab","chunks":1,"epoch":2}'' returning 1') = 0,
               'it can''t write the vault');

-- Its old session, though not yet expired as a token, reads no keys.
select test.as(test.u(), test.sid('laptop'));
select test.ok((select count(*) from public.sync_keys) = 0, 'an ended sign-in reads no wrapped keys');
select test.as(test.u(), test.sid('desk'));
select test.ok((select count(*) from public.sync_keys) = 2, 'a device that syncs reads them');

-- 8. A recovery copy under the old key is refused (C3); under the current key it goes in.
select test.fails('update public.sync_vaults set recovery_snapshot = ''{"id":"ab","chunks":1,"epoch":1}''',
                  'The sync key changed since this device last checked', 'a copy under an older key is refused');
select test.fails('update public.sync_vaults set recovery_snapshot = ''{"id":"ab","chunks":1}''',
                  'The sync key changed since this device last checked', 'a copy with no epoch counts as the first key');
update public.sync_vaults set recovery_snapshot = '{"id":"ab","chunks":1,"epoch":2}';
select test.ok((select recovery_snapshot ->> 'id' from public.sync_vaults) = 'ab', 'a copy under the current key goes in');
insert into storage.objects (bucket_id, name) values ('sync-snapshots', test.u() || '/recovery/ab/0');
select test.ok(test.touched('delete from storage.objects where name = ''' || test.u() || '/recovery/old/0'' returning 1') = 1, 'a device that syncs deletes files');

-- 9. Compaction needs a device that syncs.
select test.ok(public.sync_compact() >= 0, 'a device compacts');
select test.as(test.u(), test.sid('laptop2'));
select test.fails('select public.sync_compact()', 'isn''t syncing', 'a sign-in without a device can''t compact');

-- 10. Desk signs out and back in: it picks its own row back up.
select test.server();
delete from auth.sessions where id = test.sid('desk');
insert into test.sess values ('desk2', test.sign_in(test.u()));
select test.as(test.u(), test.sid('desk2'));
select test.ok(public.sync_caller_device() is null, 'after signing in again, the row isn''t bound yet');
update public.sync_devices set last_op_id = 7, last_seen_at = now(), session_id = test.sid('desk2') where id = :desk;
select test.ok(public.sync_caller_device() = :desk, 'the first ack binds it again');

-- A session whose refresh tokens are all revoked counts as ended.
select test.server();
update auth.refresh_tokens set revoked = true where session_id = test.sid('desk2');
insert into test.sess values ('desk3', test.sign_in(test.u()));
select test.as(test.u(), test.sid('desk3'));
update public.sync_devices set session_id = test.sid('desk3') where id = :desk;
select test.ok(public.sync_caller_device() = :desk, 'a sign-in with revoked tokens doesn''t hold the row');

-- 11. Recovery: once no other device is signed in, a new device joins without a code.
select test.server();
delete from auth.sessions where id in (test.sid('desk3'), test.sid('laptop2'));
insert into test.sess values ('recover', test.sign_in(test.u()));
select test.as(test.u(), test.sid('recover'));
insert into public.sync_devices (id, name, session_id) values (:spare, 'New', test.sid('recover'));
select test.ok(public.sync_caller_device() = :spare, 'with every other device signed out, recovery adds a device');

-- A removed device joining again with a code starts with no public key.
select test.server();
insert into test.sess values ('laptop3', test.sign_in(test.u()));
-- The first code was made moments ago; forget it, so the 30-second limit (sync_pairing_rate) doesn't apply here.
delete from public.sync_pairing_starts where user_id = test.u();
select test.as(test.u(), test.sid('recover'));
insert into public.sync_pairings (id, spake_a) values (repeat('c', 32), 'aa');
select test.as(test.u(), test.sid('laptop3'));
update public.sync_pairings set spake_b = 'bb', joining_name = 'Laptop' where id = repeat('c', 32);
select test.as(test.u(), test.sid('recover'));
update public.sync_pairings set wrapped = 'cc' where id = repeat('c', 32);
select test.as(test.u(), test.sid('laptop3'));
insert into public.sync_devices (id, name, session_id, revoked_at) values (:laptop, 'Laptop', test.sid('laptop3'), null)
  on conflict (user_id, id) do update set name = excluded.name, session_id = excluded.session_id, revoked_at = excluded.revoked_at;
select test.ok(public.sync_caller_device() = :laptop, 'a removed device joins again with a code');
select test.ok((select public_key is null and key_epoch is null from public.sync_devices where id = :laptop),
               'its key from before the removal is cleared');

select test.server();
\echo 'sync_device_bound: all passed'
