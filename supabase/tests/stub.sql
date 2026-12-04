-- The parts of Supabase the sync migrations use, on plain Postgres, for the SQL tests.
-- Not a migration: run.ps1 loads it into a throwaway container before the migrations.
-- auth.uid() and auth.jwt() read request.jwt.claims, as on Supabase. test.as(user, session)
-- sets them and switches to the authenticated role; test.server() goes back.

do $$ begin
  create role anon nologin;
  create role authenticated nologin;
  create role service_role nologin bypassrls;
exception when duplicate_object then null; end $$;

grant usage on schema public to anon, authenticated, service_role;
alter default privileges in schema public grant all on tables to anon, authenticated, service_role;
alter default privileges in schema public grant all on sequences to anon, authenticated, service_role;
alter default privileges in schema public grant execute on functions to anon, authenticated, service_role;

create schema auth;
grant usage on schema auth to anon, authenticated, service_role;

create table auth.users (
  id uuid primary key default gen_random_uuid(),
  email text
);

create table auth.sessions (
  id         uuid primary key default gen_random_uuid(),
  user_id    uuid not null references auth.users (id) on delete cascade,
  not_after  timestamptz,
  created_at timestamptz not null default now()
);

create table auth.refresh_tokens (
  id         bigserial primary key,
  token      text not null default md5(random()::text),
  user_id    varchar(255),
  revoked    boolean default false,
  session_id uuid references auth.sessions (id) on delete cascade
);

create function auth.jwt() returns jsonb language sql stable as $$
  select coalesce(nullif(current_setting('request.jwt.claims', true), '')::jsonb, '{}'::jsonb);
$$;

create function auth.uid() returns uuid language sql stable as $$
  select nullif(auth.jwt() ->> 'sub', '')::uuid;
$$;

grant execute on all functions in schema auth to anon, authenticated, service_role;

create schema storage;
grant usage on schema storage to anon, authenticated, service_role;

create table storage.buckets (
  id                 text primary key,
  name               text not null,
  public             boolean default false,
  file_size_limit    bigint,
  allowed_mime_types text[]
);

create table storage.objects (
  id        uuid primary key default gen_random_uuid(),
  bucket_id text references storage.buckets (id),
  name      text not null,
  owner     uuid default auth.uid(),
  unique (bucket_id, name)
);
alter table storage.objects enable row level security;
grant all on storage.objects to authenticated, service_role;

create function storage.foldername(name text) returns text[] language plpgsql immutable as $$
declare
  parts text[] := string_to_array(name, '/');
begin
  return parts[1:array_length(parts, 1) - 1];
end;
$$;
grant execute on function storage.foldername(text) to anon, authenticated, service_role;

-- Test helpers.
create schema test;
grant usage on schema test to anon, authenticated, service_role;

-- A user with one signed-in session. Returns the session id; the user id is `u`.
create function test.sign_in(u uuid) returns uuid language plpgsql as $$
declare
  s uuid;
begin
  insert into auth.users (id) values (u) on conflict do nothing;
  insert into auth.sessions (user_id) values (u) returning id into s;
  insert into auth.refresh_tokens (user_id, session_id) values (u::text, s);
  return s;
end;
$$;

-- Acts as `u` signed in with session `s`, through RLS, for the rest of the transaction or until
-- test.server().
create function test.as(u uuid, s uuid) returns void language plpgsql as $$
begin
  perform set_config('request.jwt.claims', json_build_object('sub', u, 'session_id', s, 'role', 'authenticated')::text, false);
  execute 'set role authenticated';
end;
$$;
grant execute on function test.as(uuid, uuid) to authenticated;

create function test.server() returns void language plpgsql as $$
begin
  execute 'reset role';
  perform set_config('request.jwt.claims', '', false);
end;
$$;
grant execute on function test.server() to authenticated;

-- Fails the run unless `cond` holds.
create function test.ok(cond boolean, label text) returns void language plpgsql as $$
begin
  if cond is distinct from true then
    raise exception 'FAILED: %', label;
  end if;
  raise notice 'ok: %', label;
end;
$$;
grant execute on function test.ok(boolean, text) to authenticated;

-- Fails the run unless `statement` raises an error whose text contains `expected`.
create function test.fails(statement text, expected text, label text) returns void language plpgsql as $$
declare
  got text;
begin
  begin
    execute statement;
  exception when others then
    got := sqlerrm;
  end;
  if got is null then
    raise exception 'FAILED: % (no error)', label;
  end if;
  if position(expected in got) = 0 then
    raise exception 'FAILED: % (got "%")', label, got;
  end if;
  raise notice 'ok: %', label;
end;
$$;
grant execute on function test.fails(text, text, text) to authenticated;

-- How many rows `statement` (an UPDATE or DELETE ... RETURNING 1) touched; RLS hides rows
-- rather than raising, so a refused update touches none.
create function test.touched(statement text) returns integer language plpgsql as $$
declare
  n integer;
begin
  execute 'with t as (' || statement || ') select count(*) from t' into n;
  return n;
end;
$$;
grant execute on function test.touched(text) to authenticated;
