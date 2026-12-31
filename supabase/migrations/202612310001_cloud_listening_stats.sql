-- Flowly 2.0 — Phase 5.2: Cloud Listening Stats
-- Versioned, idempotent migration. DO NOT apply to production without explicit review/confirmation.

-- 1. Ensure profiles has total_seconds alongside total_minutes for backwards compatibility
alter table public.profiles
  add column if not exists total_minutes integer not null default 0,
  add column if not exists total_seconds bigint not null default 0;

-- 2. Private append-only listening events table (multi-device, idempotent)
create table if not exists public.listening_events (
  id uuid primary key default gen_random_uuid(),
  user_id uuid not null references auth.users(id) on delete cascade,
  device_id text not null,
  client_event_id text not null,
  event_type text not null default 'listen'
    check (event_type in ('listen', 'legacy_migration')),
  track_id text,
  track_title text,
  artist_name text,
  source text,
  listened_seconds bigint not null check (listened_seconds > 0),
  played_at timestamptz not null,
  created_at timestamptz not null default now(),
  constraint listening_events_user_client_event_unique unique (user_id, client_event_id),
  constraint listening_events_reasonable_duration check (
    (event_type = 'listen' and listened_seconds <= 7200)
    or (event_type = 'legacy_migration' and listened_seconds <= 315360000)
  )
);

create index if not exists idx_listening_events_user_played_at
  on public.listening_events (user_id, played_at desc);

create index if not exists idx_listening_events_user_type
  on public.listening_events (user_id, event_type);

-- 3. Atomic per-user aggregated totals (separating actual measured vs historical baseline)
create table if not exists public.user_listening_totals (
  user_id uuid primary key references auth.users(id) on delete cascade,
  actual_seconds bigint not null default 0 check (actual_seconds >= 0),
  legacy_migrated_seconds bigint not null default 0 check (legacy_migrated_seconds >= 0),
  total_seconds bigint not null default 0 check (total_seconds >= 0),
  legacy_migration_id text,
  total_plays bigint not null default 0 check (total_plays >= 0),
  updated_at timestamptz not null default now()
);

-- 4. Row Level Security (strict account isolation; all writes go through SECURITY DEFINER RPCs)
alter table public.listening_events enable row level security;
alter table public.user_listening_totals enable row level security;

drop policy if exists "Users can read own listening events" on public.listening_events;
create policy "Users can read own listening events"
  on public.listening_events
  for select
  to authenticated
  using (auth.uid() = user_id);

drop policy if exists "Users can insert own listening events" on public.listening_events;

drop policy if exists "Users can read own listening totals" on public.user_listening_totals;
create policy "Users can read own listening totals"
  on public.user_listening_totals
  for select
  to authenticated
  using (auth.uid() = user_id);

-- 5. Idempotent batch ingestion RPC (max 100 events per batch)
create or replace function public.ingest_listening_events(
  p_device_id text,
  p_events jsonb
)
returns jsonb
language plpgsql
security definer
set search_path = public, pg_temp
as $$
declare
  v_uid uuid := auth.uid();
  v_inserted_count integer := 0;
  v_added_seconds bigint := 0;
  v_actual_seconds bigint := 0;
  v_legacy_seconds bigint := 0;
  v_total_seconds bigint := 0;
  v_total_minutes integer := 0;
  v_total_plays bigint := 0;
begin
  if v_uid is null then
    raise exception 'Not authenticated';
  end if;

  if p_device_id is null or length(trim(p_device_id)) = 0 or length(p_device_id) > 128 then
    raise exception 'Invalid device_id';
  end if;

  if p_events is null or jsonb_typeof(p_events) <> 'array' then
    raise exception 'p_events must be a JSON array';
  end if;

  if jsonb_array_length(p_events) > 100 then
    raise exception 'Batch size exceeds 100 events';
  end if;

  with parsed as (
    select
      left(nullif(trim(e->>'client_event_id'), ''), 200) as client_event_id,
      left(nullif(trim(e->>'track_id'), ''), 200) as track_id,
      left(nullif(trim(e->>'track_title'), ''), 300) as track_title,
      left(nullif(trim(e->>'artist_name'), ''), 300) as artist_name,
      left(nullif(trim(e->>'source'), ''), 40) as source,
      greatest(1, least(7200, (e->>'listened_seconds')::bigint)) as listened_seconds,
      coalesce((e->>'played_at')::timestamptz, now()) as played_at
    from jsonb_array_elements(p_events) as e
    where nullif(trim(e->>'client_event_id'), '') is not null
      and (e->>'listened_seconds') ~ '^\d+$'
      and (e->>'listened_seconds')::bigint > 0
      and coalesce((e->>'played_at')::timestamptz, now()) <= now() + interval '5 minutes'
      and coalesce((e->>'played_at')::timestamptz, now()) >= now() - interval '90 days'
  ),
  inserted as (
    insert into public.listening_events (
      user_id,
      device_id,
      client_event_id,
      event_type,
      track_id,
      track_title,
      artist_name,
      source,
      listened_seconds,
      played_at
    )
    select
      v_uid,
      trim(p_device_id),
      p.client_event_id,
      'listen',
      p.track_id,
      p.track_title,
      p.artist_name,
      p.source,
      p.listened_seconds,
      p.played_at
    from parsed p
    on conflict (user_id, client_event_id) do nothing
    returning listened_seconds
  )
  select
    count(*)::integer,
    coalesce(sum(listened_seconds), 0)::bigint
  into v_inserted_count, v_added_seconds
  from inserted;

  insert into public.user_listening_totals (
    user_id,
    actual_seconds,
    legacy_migrated_seconds,
    total_seconds,
    total_plays,
    updated_at
  )
  values (v_uid, v_added_seconds, 0, v_added_seconds, v_inserted_count, now())
  on conflict (user_id) do update
  set
    actual_seconds = public.user_listening_totals.actual_seconds + excluded.actual_seconds,
    total_seconds = public.user_listening_totals.actual_seconds + excluded.actual_seconds + public.user_listening_totals.legacy_migrated_seconds,
    total_plays = public.user_listening_totals.total_plays + excluded.total_plays,
    updated_at = now()
  returning actual_seconds, legacy_migrated_seconds, total_seconds, total_plays
  into v_actual_seconds, v_legacy_seconds, v_total_seconds, v_total_plays;

  v_total_minutes := floor(v_total_seconds / 60.0)::integer;

  update public.profiles
  set
    total_seconds = v_total_seconds,
    total_minutes = greatest(total_minutes, v_total_minutes)
  where id = v_uid;

  return jsonb_build_object(
    'inserted_count', v_inserted_count,
    'added_seconds', v_added_seconds,
    'actual_seconds', v_actual_seconds,
    'legacy_migrated_seconds', v_legacy_seconds,
    'total_seconds', v_total_seconds,
    'total_minutes', v_total_minutes,
    'total_plays', v_total_plays
  );
end;
$$;

-- 6. Safe one-time legacy stats migration RPC (never swallows concurrent actual_seconds)
create or replace function public.migrate_legacy_listening_stats(
  p_migration_id text,
  p_device_id text,
  p_legacy_seconds bigint,
  p_legacy_plays bigint default 0
)
returns jsonb
language plpgsql
security definer
set search_path = public, pg_temp
as $$
declare
  v_uid uuid := auth.uid();
  v_existing public.user_listening_totals%rowtype;
  v_profile_minutes integer := 0;
  v_legacy_baseline bigint := 0;
  v_actual_seconds bigint := 0;
  v_total_seconds bigint := 0;
  v_total_minutes integer := 0;
  v_event_key text;
begin
  if v_uid is null then
    raise exception 'Not authenticated';
  end if;

  if p_migration_id is null or length(trim(p_migration_id)) = 0 or length(p_migration_id) > 200 then
    raise exception 'Invalid migration_id';
  end if;

  if p_legacy_seconds is null or p_legacy_seconds < 0 or p_legacy_seconds > 315360000 then
    raise exception 'Invalid legacy_seconds';
  end if;

  insert into public.user_listening_totals (user_id, actual_seconds, legacy_migrated_seconds, total_seconds, total_plays, updated_at)
  values (v_uid, 0, 0, 0, 0, now())
  on conflict (user_id) do nothing;

  select * into v_existing
  from public.user_listening_totals
  where user_id = v_uid
  for update;

  if v_existing.legacy_migration_id is not null then
    v_total_minutes := floor(v_existing.total_seconds / 60.0)::integer;
    return jsonb_build_object(
      'already_migrated', true,
      'migration_id', v_existing.legacy_migration_id,
      'actual_seconds', v_existing.actual_seconds,
      'legacy_migrated_seconds', v_existing.legacy_migrated_seconds,
      'total_seconds', v_existing.total_seconds,
      'total_minutes', v_total_minutes
    );
  end if;

  select coalesce(total_minutes, 0) into v_profile_minutes
  from public.profiles
  where id = v_uid;

  -- Preserve historical baseline cleanly without overwriting concurrent actual_seconds
  v_legacy_baseline := greatest(
    p_legacy_seconds,
    greatest(0, (v_profile_minutes::bigint * 60) - v_existing.actual_seconds)
  );
  v_event_key := 'legacy_migration:' || left(trim(p_migration_id), 180);

  if v_legacy_baseline > 0 then
    insert into public.listening_events (
      user_id,
      device_id,
      client_event_id,
      event_type,
      track_id,
      track_title,
      artist_name,
      source,
      listened_seconds,
      played_at
    )
    values (
      v_uid,
      coalesce(nullif(left(trim(p_device_id), 128), ''), 'desktop-legacy'),
      v_event_key,
      'legacy_migration',
      null,
      'Legacy Listening History',
      'Flowly',
      'legacy',
      v_legacy_baseline,
      now()
    )
    on conflict (user_id, client_event_id) do nothing;
  end if;

  update public.user_listening_totals
  set
    legacy_migrated_seconds = v_legacy_baseline,
    total_seconds = actual_seconds + v_legacy_baseline,
    legacy_migration_id = left(trim(p_migration_id), 200),
    total_plays = greatest(total_plays, coalesce(p_legacy_plays, 0)),
    updated_at = now()
  where user_id = v_uid
  returning actual_seconds, total_seconds into v_actual_seconds, v_total_seconds;

  v_total_minutes := floor(v_total_seconds / 60.0)::integer;

  update public.profiles
  set
    total_seconds = v_total_seconds,
    total_minutes = greatest(total_minutes, v_total_minutes)
  where id = v_uid;

  return jsonb_build_object(
    'already_migrated', false,
    'migration_id', left(trim(p_migration_id), 200),
    'actual_seconds', v_actual_seconds,
    'legacy_migrated_seconds', v_legacy_baseline,
    'total_seconds', v_total_seconds,
    'total_minutes', v_total_minutes
  );
end;
$$;

-- 7. Fetch aggregated cloud listening stats for the authenticated user
create or replace function public.get_my_listening_stats(
  p_tz_offset_min integer default 0
)
returns jsonb
language plpgsql
security definer
set search_path = public, pg_temp
as $$
declare
  v_uid uuid := auth.uid();
  v_totals public.user_listening_totals%rowtype;
  v_day_start timestamptz;
  v_day_sec bigint := 0;
  v_week_sec bigint := 0;
  v_month_sec bigint := 0;
begin
  if v_uid is null then
    raise exception 'Not authenticated';
  end if;

  v_day_start := (
    date_trunc('day', now() + make_interval(mins => greatest(-840, least(840, coalesce(p_tz_offset_min, 0)))))
    - make_interval(mins => greatest(-840, least(840, coalesce(p_tz_offset_min, 0))))
  );

  select * into v_totals
  from public.user_listening_totals
  where user_id = v_uid;

  select
    coalesce(sum(case when event_type = 'listen' and played_at >= v_day_start then listened_seconds else 0 end), 0),
    coalesce(sum(case when event_type = 'listen' and played_at >= now() - interval '7 days' then listened_seconds else 0 end), 0),
    coalesce(sum(case when event_type = 'listen' and played_at >= now() - interval '30 days' then listened_seconds else 0 end), 0)
  into v_day_sec, v_week_sec, v_month_sec
  from public.listening_events
  where user_id = v_uid
    and event_type = 'listen'
    and played_at >= now() - interval '31 days';

  return jsonb_build_object(
    'actual_seconds', coalesce(v_totals.actual_seconds, 0),
    'legacy_migrated_seconds', coalesce(v_totals.legacy_migrated_seconds, 0),
    'total_seconds', coalesce(v_totals.total_seconds, 0),
    'total_minutes', floor(coalesce(v_totals.total_seconds, 0) / 60.0)::integer,
    'day_seconds', v_day_sec,
    'week_seconds', v_week_sec,
    'month_seconds', v_month_sec,
    'total_plays', coalesce(v_totals.total_plays, 0),
    'legacy_migration_id', v_totals.legacy_migration_id,
    'updated_at', v_totals.updated_at
  );
end;
$$;

revoke all on function public.ingest_listening_events(text, jsonb) from public, anon;
revoke all on function public.migrate_legacy_listening_stats(text, text, bigint, bigint) from public, anon;
revoke all on function public.get_my_listening_stats(integer) from public, anon;

grant execute on function public.ingest_listening_events(text, jsonb) to authenticated;
grant execute on function public.migrate_legacy_listening_stats(text, text, bigint, bigint) to authenticated;
grant execute on function public.get_my_listening_stats(integer) to authenticated;
