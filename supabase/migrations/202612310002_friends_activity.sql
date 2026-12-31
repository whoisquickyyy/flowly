-- Flowly 2.0 — Phase 5.4: Friends Activity & Privacy
-- Versioned, idempotent migration. DO NOT apply to production without explicit review/confirmation.

-- 0. Ensure profiles has legacy now_playing columns so privacy clear is always safe
alter table public.profiles
  add column if not exists now_playing jsonb,
  add column if not exists now_playing_at timestamptz;

-- 1. Per-user privacy settings (opt-in by default)
create table if not exists public.user_privacy_settings (
  user_id uuid primary key references auth.users(id) on delete cascade,
  share_now_playing boolean not null default false,
  share_last_track boolean not null default false,
  updated_at timestamptz not null default now()
);

alter table public.user_privacy_settings enable row level security;

drop policy if exists "Users can read own privacy settings" on public.user_privacy_settings;
create policy "Users can read own privacy settings"
  on public.user_privacy_settings
  for select
  to authenticated
  using (auth.uid() = user_id);

-- 2. Minimal Friends Activity table (no tokens, no stream URLs, no local paths)
create table if not exists public.friends_activity (
  user_id uuid primary key references auth.users(id) on delete cascade,
  track_id text,
  source text check (source is null or source in ('yandex', 'soundcloud', 'vk', 'local')),
  title text,
  artist text,
  artwork text,
  is_playing boolean not null default false,
  session_id text not null,
  updated_at timestamptz not null default now(),
  last_played_at timestamptz
);

create index if not exists idx_friends_activity_updated_at
  on public.friends_activity (updated_at desc);

alter table public.friends_activity replica identity full;
alter table public.friends_activity enable row level security;

-- 3. Friendship check helper (used by RLS & RPCs)
create or replace function public.are_accepted_friends(p_a uuid, p_b uuid)
returns boolean
language sql
stable
security definer
set search_path = public, pg_temp
as $$
  select
    p_a is not null
    and p_b is not null
    and p_a <> p_b
    and exists (
      select 1
      from public.friendships f
      where f.status = 'accepted'
        and (
          (f.user_id = p_a and f.friend_id = p_b)
          or (f.user_id = p_b and f.friend_id = p_a)
        )
    );
$$;

revoke all on function public.are_accepted_friends(uuid, uuid) from public, anon;
grant execute on function public.are_accepted_friends(uuid, uuid) to authenticated;

-- 4. RLS on friends_activity: owner OR accepted friend respecting live TTL (180s) & privacy
drop policy if exists "Users and accepted friends can read permitted activity" on public.friends_activity;
create policy "Users and accepted friends can read permitted activity"
  on public.friends_activity
  for select
  to authenticated
  using (
    auth.uid() = user_id
    or (
      public.are_accepted_friends(auth.uid(), user_id)
      and exists (
        select 1
        from public.user_privacy_settings ups
        where ups.user_id = friends_activity.user_id
          and (
            (
              ups.share_now_playing = true
              and friends_activity.is_playing = true
              and friends_activity.updated_at >= now() - interval '180 seconds'
              and friends_activity.track_id is not null
            )
            or (
              ups.share_last_track = true
              and friends_activity.track_id is not null
            )
          )
      )
    )
  );

-- 5. Add friends_activity to supabase_realtime publication when available
do $$
begin
  if exists (select 1 from pg_publication where pubname = 'supabase_realtime') then
    if not exists (
      select 1
      from pg_publication_tables
      where pubname = 'supabase_realtime'
        and schemaname = 'public'
        and tablename = 'friends_activity'
    ) then
      alter publication supabase_realtime add table public.friends_activity;
    end if;
  end if;
end $$;

-- 6. Read own privacy settings
create or replace function public.get_my_friends_privacy()
returns jsonb
language plpgsql
security definer
set search_path = public, pg_temp
as $$
declare
  v_uid uuid := auth.uid();
  v_row public.user_privacy_settings%rowtype;
begin
  if v_uid is null then
    raise exception 'Not authenticated';
  end if;

  select * into v_row
  from public.user_privacy_settings
  where user_id = v_uid;

  return jsonb_build_object(
    'share_now_playing', coalesce(v_row.share_now_playing, false),
    'share_last_track', coalesce(v_row.share_last_track, false),
    'updated_at', v_row.updated_at
  );
end;
$$;

revoke all on function public.get_my_friends_privacy() from public, anon;
grant execute on function public.get_my_friends_privacy() to authenticated;

-- 7. Update privacy settings & immediately hide/clear server state when disabled
create or replace function public.set_friends_privacy_settings(
  p_share_now_playing boolean,
  p_share_last_track boolean
)
returns jsonb
language plpgsql
security definer
set search_path = public, pg_temp
as $$
declare
  v_uid uuid := auth.uid();
  v_now boolean := coalesce(p_share_now_playing, false);
  v_last boolean := coalesce(p_share_last_track, false);
begin
  if v_uid is null then
    raise exception 'Not authenticated';
  end if;

  insert into public.user_privacy_settings (user_id, share_now_playing, share_last_track, updated_at)
  values (v_uid, v_now, v_last, now())
  on conflict (user_id) do update
    set share_now_playing = excluded.share_now_playing,
        share_last_track = excluded.share_last_track,
        updated_at = now();

  if not v_now then
    update public.profiles
      set now_playing = null,
          now_playing_at = null
    where id = v_uid;
  end if;

  if not v_now and not v_last then
    update public.friends_activity
      set track_id = null,
          source = null,
          title = null,
          artist = null,
          artwork = null,
          is_playing = false,
          updated_at = now()
    where user_id = v_uid;
  elsif not v_now then
    update public.friends_activity
      set is_playing = false,
          updated_at = now()
    where user_id = v_uid
      and is_playing = true;
  elsif not v_last then
    update public.friends_activity
      set track_id = null,
          source = null,
          title = null,
          artist = null,
          artwork = null,
          updated_at = now()
    where user_id = v_uid
      and is_playing = false;
  end if;

  return jsonb_build_object(
    'share_now_playing', v_now,
    'share_last_track', v_last
  );
end;
$$;

revoke all on function public.set_friends_privacy_settings(boolean, boolean) from public, anon;
grant execute on function public.set_friends_privacy_settings(boolean, boolean) to authenticated;

-- 8. Upsert friend activity with privacy, sanitization & stale-session protection
create or replace function public.upsert_friend_activity(
  p_session_id text,
  p_track_id text,
  p_source text,
  p_title text,
  p_artist text,
  p_artwork text,
  p_is_playing boolean,
  p_client_ts timestamptz default now()
)
returns jsonb
language plpgsql
security definer
set search_path = public, pg_temp
as $$
declare
  v_uid uuid := auth.uid();
  v_share_now boolean := false;
  v_share_last boolean := false;
  v_existing public.friends_activity%rowtype;
  v_now timestamptz := now();
  v_effective_ts timestamptz := least(coalesce(p_client_ts, v_now), v_now + interval '5 seconds');
  v_safe_artwork text := null;
  v_safe_source text := null;
  v_safe_track_id text := nullif(left(trim(coalesce(p_track_id, '')), 180), '');
  v_safe_title text := nullif(left(trim(coalesce(p_title, '')), 200), '');
  v_safe_artist text := nullif(left(trim(coalesce(p_artist, '')), 200), '');
  v_playing boolean := coalesce(p_is_playing, false);
begin
  if v_uid is null then
    raise exception 'Not authenticated';
  end if;

  if coalesce(trim(p_session_id), '') = '' then
    raise exception 'session_id is required';
  end if;

  select ups.share_now_playing, ups.share_last_track
    into v_share_now, v_share_last
  from public.user_privacy_settings ups
  where ups.user_id = v_uid;

  v_share_now := coalesce(v_share_now, false);
  v_share_last := coalesce(v_share_last, false);

  if not v_share_now and not v_share_last then
    return jsonb_build_object('ok', true, 'skipped', 'privacy_disabled');
  end if;

  if p_source in ('yandex', 'soundcloud', 'vk', 'local') then
    v_safe_source := p_source;
  end if;

  -- Never persist local paths or file:// URIs as artwork or track_id
  if p_artwork is not null and p_artwork ~* '^https?://' then
    v_safe_artwork := left(trim(p_artwork), 500);
  end if;
  if v_safe_source = 'local' and v_safe_track_id is not null then
    v_safe_track_id := 'local:' || md5(v_safe_track_id);
  end if;

  -- Respect granular privacy flags
  if not v_share_now then
    v_playing := false;
  end if;

  if not v_share_last and not v_playing then
    v_safe_track_id := null;
    v_safe_source := null;
    v_safe_title := null;
    v_safe_artist := null;
    v_safe_artwork := null;
  end if;

  select * into v_existing
  from public.friends_activity
  where user_id = v_uid
  for update;

  if found then
    -- Stale session guard: another active session updated more recently cannot be overwritten by an older session
    if v_existing.session_id <> p_session_id
       and v_existing.is_playing = true
       and v_existing.updated_at >= v_now - interval '180 seconds'
       and (not v_playing or v_effective_ts < v_existing.updated_at) then
      return jsonb_build_object('ok', true, 'skipped', 'stale_session');
    end if;

    -- Same session cannot go backwards in time
    if v_existing.session_id = p_session_id and v_effective_ts < v_existing.updated_at then
      return jsonb_build_object('ok', true, 'skipped', 'stale_timestamp');
    end if;
  end if;

  insert into public.friends_activity (
    user_id, track_id, source, title, artist, artwork, is_playing, session_id, updated_at, last_played_at
  )
  values (
    v_uid,
    v_safe_track_id,
    v_safe_source,
    v_safe_title,
    v_safe_artist,
    v_safe_artwork,
    v_playing,
    left(trim(p_session_id), 120),
    v_effective_ts,
    case when v_safe_track_id is not null then v_effective_ts else null end
  )
  on conflict (user_id) do update
    set track_id = excluded.track_id,
        source = excluded.source,
        title = excluded.title,
        artist = excluded.artist,
        artwork = excluded.artwork,
        is_playing = excluded.is_playing,
        session_id = excluded.session_id,
        updated_at = excluded.updated_at,
        last_played_at = coalesce(excluded.last_played_at, public.friends_activity.last_played_at);

  return jsonb_build_object('ok', true, 'is_playing', v_playing);
end;
$$;

revoke all on function public.upsert_friend_activity(text, text, text, text, text, text, boolean, timestamptz) from public, anon;
grant execute on function public.upsert_friend_activity(text, text, text, text, text, text, boolean, timestamptz) to authenticated;

-- 9. Fetch accepted friends' permitted activity (active first, then recent)
create or replace function public.get_friends_activity()
returns table (
  user_id uuid,
  username text,
  tag text,
  avatar_url text,
  track_id text,
  source text,
  title text,
  artist text,
  artwork text,
  is_playing boolean,
  updated_at timestamptz,
  last_played_at timestamptz
)
language sql
stable
security definer
set search_path = public, pg_temp
as $$
  with my_friends as (
    select
      case when f.user_id = auth.uid() then f.friend_id else f.user_id end as friend_uid
    from public.friendships f
    where f.status = 'accepted'
      and (f.user_id = auth.uid() or f.friend_id = auth.uid())
  )
  select
    p.id as user_id,
    p.username,
    p.tag,
    p.avatar_url,
    case
      when (
        (ups.share_now_playing = true and fa.is_playing = true and fa.updated_at >= now() - interval '180 seconds')
        or ups.share_last_track = true
      ) then fa.track_id
      else null
    end as track_id,
    case
      when (
        (ups.share_now_playing = true and fa.is_playing = true and fa.updated_at >= now() - interval '180 seconds')
        or ups.share_last_track = true
      ) then fa.source
      else null
    end as source,
    case
      when (
        (ups.share_now_playing = true and fa.is_playing = true and fa.updated_at >= now() - interval '180 seconds')
        or ups.share_last_track = true
      ) then fa.title
      else null
    end as title,
    case
      when (
        (ups.share_now_playing = true and fa.is_playing = true and fa.updated_at >= now() - interval '180 seconds')
        or ups.share_last_track = true
      ) then fa.artist
      else null
    end as artist,
    case
      when (
        (ups.share_now_playing = true and fa.is_playing = true and fa.updated_at >= now() - interval '180 seconds')
        or ups.share_last_track = true
      ) then fa.artwork
      else null
    end as artwork,
    (
      coalesce(ups.share_now_playing, false) = true
      and coalesce(fa.is_playing, false) = true
      and fa.updated_at >= now() - interval '180 seconds'
      and fa.track_id is not null
    ) as is_playing,
    fa.updated_at,
    fa.last_played_at
  from my_friends mf
  join public.profiles p on p.id = mf.friend_uid
  left join public.friends_activity fa on fa.user_id = mf.friend_uid
  left join public.user_privacy_settings ups on ups.user_id = mf.friend_uid
  where auth.uid() is not null
  order by
    (
      coalesce(ups.share_now_playing, false) = true
      and coalesce(fa.is_playing, false) = true
      and fa.updated_at >= now() - interval '180 seconds'
      and fa.track_id is not null
    ) desc,
    coalesce(fa.last_played_at, fa.updated_at) desc nulls last,
    p.username asc;
$$;

revoke all on function public.get_friends_activity() from public, anon;
grant execute on function public.get_friends_activity() to authenticated;
