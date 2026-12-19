begin;
-- Only the directory RPC can write handles. Keep auth.users IDs private.
alter table yeet.people add column public_id uuid not null default gen_random_uuid() unique,
    add column renamed_at timestamptz;
create table yeet.reserved_handles(
    owner uuid primary key references yeet.people(owner) on delete cascade,
    handle text not null,
    expires_at timestamptz not null
);
create index reserved_handle_lookup on yeet.reserved_handles(handle);
alter table yeet.reserved_handles enable row level security;
revoke all on yeet.reserved_handles from public, anon, authenticated;

create or replace function public.yeet_social(op text, target text default '', display text default '')
returns jsonb language plpgsql security definer set search_path='' as $$
declare
  me uuid := auth.uid();
  peer uuid;
  nick text := lower(ltrim(trim(target),'@'));
  result jsonb;
  n integer;
  slot bigint;
  previous text;
  changed timestamptz;
  stamp timestamptz;
begin
  if me is null then raise exception 'unauthorized'; end if;
  if length(target)>64 or length(display)>100 then raise exception 'invalid'; end if;
  if op='profile' then
    -- Serialize only profile writes, including registration and reuse of a released name.
    perform pg_advisory_xact_lock(hashtextextended('yeet.profile',0));
    stamp:=clock_timestamp();
    select handle, renamed_at into previous, changed from yeet.people where owner=me for update;
    if previous is distinct from nick then
      if changed + interval '168 hours' > stamp then raise exception 'rename_cooldown'; end if;
      if exists(select from yeet.reserved_handles where handle=nick and owner<>me and expires_at>stamp)
        then raise exception 'name_reserved'; end if;
      if previous is not null then
        insert into yeet.reserved_handles values(me,previous,stamp+interval '168 hours')
        on conflict(owner) do update set handle=excluded.handle,expires_at=excluded.expires_at;
        changed:=stamp;
      end if;
    end if;
    insert into yeet.people(owner,handle,label,renamed_at) values(me,nick,trim(display),changed)
      on conflict(owner) do update set label=excluded.label, handle=excluded.handle,renamed_at=excluded.renamed_at;
  elsif not exists(select from yeet.people where owner=me) then
    raise exception 'missing_profile';
  end if;
  if op in ('find','request','block') then
    slot:=floor(extract(epoch from now()) / case when op='find' then 60 else 3600 end);
    insert into yeet.limits as lim values(me,op,slot,1)
      on conflict(owner,kind) do update set bucket=excluded.bucket,
      hits=case when lim.bucket=excluded.bucket then lim.hits+1 else 1 end returning hits into n;
    if n > (case when op='find' then 25 when op='block' then 100 else 12 end) then
      return jsonb_build_object('error','rate_limit');
    end if;
  end if;
  if op not in ('profile','sync') then
    select owner into peer from yeet.people where handle=nick and owner<>me;
    if peer is null then return jsonb_build_object('error','not_found'); end if;
    perform pg_advisory_xact_lock(hashtextextended(least(peer,me)::text||greatest(peer,me)::text,0));
    if op not in ('unblock','block') and exists(select from yeet.blocks where
       (owner=me and other=peer) or (owner=peer and other=me)) then
      return jsonb_build_object('error','not_found');
    end if;
    case op
      when 'find' then
        return (select jsonb_build_object('username',handle,'name',label) from yeet.people where owner=peer);
      when 'request' then
        if exists(select from yeet.limits where owner=me and kind='to:'||peer and bucket>extract(epoch from now())-86400) then
          return jsonb_build_object('error','cooldown');
        end if;
        if (select count(*) from yeet.links where sender=me and not accepted)>=30 then
          return jsonb_build_object('error','rate_limit');
        end if;
        insert into yeet.links values(me,peer,false) on conflict do nothing;
        insert into yeet.limits values(me,'to:'||peer,extract(epoch from now())::bigint,1)
          on conflict(owner,kind) do update set bucket=excluded.bucket;
      when 'accept' then
        update yeet.links set accepted=true where sender=peer and recipient=me and not accepted;
        if not found then raise exception 'no_request'; end if;
      when 'decline' then
        delete from yeet.links where sender=peer and recipient=me and not accepted;
      when 'unblock' then
        delete from yeet.blocks where owner=me and other=peer;
      when 'block','remove' then
        delete from yeet.links where (sender=me and recipient=peer) or (sender=peer and recipient=me);
        if op='block' then insert into yeet.blocks values(me,peer) on conflict do nothing; end if;
      else raise exception 'invalid';
    end case;
  end if;
  select jsonb_build_object('username',handle,'name',label,'public_id',public_id,
    'rename_after', renamed_at + interval '168 hours',
    'people',coalesce((
      select jsonb_agg(jsonb_build_object('public_id',p.public_id,'username',p.handle,'name',p.label,'relation',
        case when l.accepted then 'friend' when l.sender=me then 'outgoing' else 'incoming' end,
        'devices',case when l.accepted then coalesce((select jsonb_agg(d.endpoint order by d.endpoint)
          from yeet.devices d where d.owner=p.owner),'[]'::jsonb) else '[]'::jsonb end) order by p.handle)
      from yeet.links l join yeet.people p on p.owner=case when l.sender=me then l.recipient else l.sender end
      where me in (l.sender,l.recipient)), '[]'::jsonb),
    'blocked',coalesce((select jsonb_agg(p.handle order by p.handle) from yeet.blocks b
      join yeet.people p on p.owner=b.other where b.owner=me),'[]'::jsonb))
  into result from yeet.people where owner=me;
  return result;
end $$;
revoke all on function public.yeet_social(text,text,text) from public,anon;
grant execute on function public.yeet_social(text,text,text) to authenticated;
commit;
