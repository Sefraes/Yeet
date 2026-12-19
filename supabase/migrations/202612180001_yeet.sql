begin;
create schema if not exists yeet;
revoke all on schema yeet from public, anon, authenticated;

create table yeet.people (
  owner uuid primary key references auth.users(id) on delete cascade,
  handle text unique not null check(handle ~ '^[a-z][a-z0-9_]{2,23}$'),
  label text not null check(length(label) between 1 and 36 and label !~ '[[:cntrl:]@]')
);
create table yeet.devices (
  endpoint text primary key check(endpoint ~ '^[a-f0-9]{64}$'),
  owner uuid not null references yeet.people on delete cascade
);
create index devices_owner on yeet.devices(owner);
create table yeet.links (
  sender uuid not null references yeet.people on delete cascade,
  recipient uuid not null references yeet.people on delete cascade,
  accepted boolean not null default false,
  check(sender <> recipient), primary key(sender,recipient)
);
create unique index link_pair on yeet.links(least(sender,recipient),greatest(sender,recipient));
create index inbox on yeet.links(recipient);
create table yeet.blocks (
  owner uuid references yeet.people on delete cascade,
  other uuid references yeet.people on delete cascade,
  primary key(owner,other),check(owner<>other)
);
create table yeet.limits (
  owner uuid references yeet.people on delete cascade,
  kind text not null, bucket bigint not null, hits integer not null,
  primary key(owner,kind)
);
alter table yeet.people enable row level security;
alter table yeet.devices enable row level security;
alter table yeet.links enable row level security;
alter table yeet.blocks enable row level security;
alter table yeet.limits enable row level security;
revoke all on all tables in schema yeet from public, anon, authenticated;

-- Only the signature-verifying function may attach a public device key.
create or replace function public.yeet_bind(uid uuid, device text)
returns boolean language plpgsql security definer set search_path='' as $$
begin
  perform 1 from yeet.people where owner=uid for update;
  if not found then raise exception 'missing_profile'; end if;
  if exists(select from yeet.devices where endpoint=device and owner=uid) then return true; end if;
  if (select count(*) from yeet.devices where owner=uid)>=12 then raise exception 'device_limit'; end if;
  insert into yeet.devices values(device,uid);
  return true;
end $$;
revoke all on function public.yeet_bind(uuid,text) from public,anon,authenticated;
grant execute on function public.yeet_bind(uuid,text) to service_role;

-- The caller never supplies their own account ID. Direct table access is denied.
create or replace function public.yeet_social(op text, target text default '', display text default '')
returns jsonb language plpgsql security definer set search_path='' as $$
declare
  me uuid := auth.uid();
  peer uuid;
  nick text := lower(ltrim(trim(target),'@'));
  result jsonb;
  n integer;
  slot bigint;
begin
  if me is null then raise exception 'unauthorized'; end if;
  if length(target)>64 or length(display)>100 then raise exception 'invalid'; end if;
  if op='profile' then
    insert into yeet.people values(me,nick,trim(display))
      on conflict(owner) do update set label=excluded.label
      where yeet.people.handle=excluded.handle;
    if not found then raise exception 'immutable_username'; end if;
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
  select jsonb_build_object('username',handle,'name',label,
    'people',coalesce((
      select jsonb_agg(jsonb_build_object('username',p.handle,'name',p.label,'relation',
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
