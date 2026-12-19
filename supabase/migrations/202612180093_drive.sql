begin;
create table yeet.publications(
 id text primary key check(id ~ '^[0-9a-f]{64}$'),
 author text not null references yeet.devices on delete cascade,
 title text not null check(length(trim(title)) between 1 and 150),
 description text not null check(length(description)<=1500),
 folder boolean not null, bytes bigint not null check(bytes between 0 and 17592186044416),
 visibility text not null check(visibility in ('friends','selected','private')),
 audience uuid[] not null default '{}', deleted boolean not null default false,
 created timestamptz not null default now(), modified timestamptz not null default now());
create index publications_author on yeet.publications(author);
create table yeet.sources(
 endpoint text references yeet.devices on delete cascade,
 publication text references yeet.publications on delete cascade,
 primary key(endpoint,publication));
create index sources_publication on yeet.sources(publication);
create table yeet.preferences(
 owner uuid primary key references yeet.people on delete cascade,
 participate boolean not null default false, avatar text check(avatar ~ '^[a-f0-9]{64}$'));
create table yeet.exclusions(
 owner uuid references yeet.people on delete cascade,
 other uuid references yeet.people on delete cascade,primary key(owner,other));
create index exclusions_other on yeet.exclusions(other);
create table yeet.daily(
 endpoint text references yeet.devices on delete cascade, day date,
 sent bigint not null check(sent between 0 and 1125899906842624),
 received bigint not null check(received between 0 and 1125899906842624),primary key(endpoint,day));
alter table yeet.publications enable row level security;
alter table yeet.sources enable row level security;
alter table yeet.preferences enable row level security;
alter table yeet.exclusions enable row level security;
alter table yeet.daily enable row level security;
revoke all on yeet.publications,yeet.sources,yeet.preferences,yeet.exclusions,yeet.daily from public,anon,authenticated;
create function yeet.friends(a uuid,b uuid) returns boolean language sql stable set search_path='' as $$
 select exists(select from yeet.links where accepted and ((sender=a and recipient=b) or (sender=b and recipient=a)))
 and not exists(select from yeet.blocks where (owner=a and other=b) or (owner=b and other=a))
$$;
create function yeet.allowed(p yeet.publications, who uuid) returns boolean language sql stable set search_path='' as $$
 select not p.deleted and exists(select from yeet.devices d where d.endpoint=p.author and
 (d.owner=who or (yeet.friends(d.owner,who) and (p.visibility='friends' or (p.visibility='selected' and who=any(p.audience)))
 and not exists(select from yeet.exclusions e where e.owner=d.owner and e.other=who))))
$$;
revoke all on function yeet.friends(uuid,uuid),yeet.allowed(yeet.publications,uuid) from public,anon,authenticated;

create function public.yeet_drive(op text, device text, data jsonb)
returns jsonb language plpgsql security definer set search_path='' as $$
declare me uuid:=auth.uid(); pid text:=data->>'id'; peer uuid; targets uuid[]; result jsonb;
begin
 if me is null or not exists(select from yeet.devices where owner=me and endpoint=device)
 or octet_length(data::text)>262144 then raise exception 'denied';end if;
 if op in ('create','edit') then
  select coalesce(array_agg(distinct owner),'{}') into targets from yeet.people
   where handle in(select jsonb_array_elements_text(data->'audience')) and yeet.friends(me,owner);
  if data->>'visibility'='selected' and cardinality(targets)=0 then raise exception 'no_friends';end if;
  if op='create' then
   if (select count(*) from yeet.publications where author=device and not deleted)>=512 then raise exception 'limit';end if;
   insert into yeet.publications(id,author,title,description,folder,bytes,visibility,audience)
   values(pid,device,data->>'title',data->>'description',(data->>'folder')::boolean,(data->>'size')::bigint,data->>'visibility',targets);
   insert into yeet.sources values(device,pid);
  else
   update yeet.publications set title=data->>'title',description=data->>'description',
    visibility=data->>'visibility',audience=targets,modified=now()
    where id=pid and author=device and not deleted;
   if not found then raise exception 'denied';end if;
  end if;
 elsif op='delete' then
  update yeet.publications set deleted=true,modified=now(),title='-',description='',audience='{}',visibility='private'
   where author=device and id=pid and not deleted;
  if not found then raise exception 'denied';end if;
  delete from yeet.sources where publication=pid;
 elsif op='permission' then
  select owner into peer from yeet.people where handle=data->>'username' and yeet.friends(me,owner);
  if peer is null then raise exception 'denied'; end if;
  if (data->>'allow')::boolean then delete from yeet.exclusions where owner=me and other=peer;
  else insert into yeet.exclusions values(me,peer) on conflict do nothing; end if;
 elsif op='participate' then
  insert into yeet.preferences(owner,participate) values(me,(data->>'enabled')::boolean)
   on conflict(owner) do update set participate=excluded.participate;
 elsif op='sync' then
  delete from yeet.sources s where endpoint=device and not exists(select from yeet.publications p
    where p.id=s.publication and yeet.allowed(p,me) and data->'seeds' ? p.id);
  insert into yeet.sources select device,p.id from yeet.publications p where p.id in
    (select jsonb_array_elements_text(data->'seeds')) and yeet.allowed(p,me) on conflict do nothing;
  if exists(select from yeet.preferences where owner=me and participate) then
   insert into yeet.daily as old select device,x.day,x.sent,x.received from jsonb_to_recordset(data->'days')
    as x(day date,sent bigint,received bigint) where x.day <= (now() at time zone 'UTC')::date
    on conflict(endpoint,day) do update set sent=greatest(old.sent,excluded.sent),received=greatest(old.received,excluded.received)
    where old.sent<excluded.sent or old.received<excluded.received;
  end if;
 else raise exception 'invalid';end if;
 select jsonb_build_object(
 'items',coalesce((select jsonb_agg(jsonb_build_object('id',p.id,'author',p.author,'title',p.title,
  'description',p.description,'size',p.bytes,'folder',p.folder,'seen',floor(extract(epoch from p.created))::bigint,
  'visibility',p.visibility,'audience',case when d.owner=me then array(select handle from yeet.people where owner=any(p.audience)) else '{}'::text[] end,
  'readers',case when d.owner=me or exists(select from yeet.sources where publication=p.id and endpoint=device)
  then array(select r.endpoint from yeet.devices r where (r.owner=me or yeet.friends(me,r.owner)) and yeet.allowed(p,r.owner))
  else '{}'::text[] end,
  'sources',array(select s.endpoint from yeet.sources s join yeet.devices r using(endpoint)
  where s.publication=p.id and (r.owner=me or yeet.friends(me,r.owner)) and yeet.allowed(p,r.owner))))
  from yeet.publications p join yeet.devices d on d.endpoint=p.author where yeet.allowed(p,me)),'[]'),
 'denied',array(select handle from yeet.people p join yeet.exclusions e on e.other=p.owner where e.owner=me),
 'participate',exists(select from yeet.preferences where owner=me and participate),
 'avatars',coalesce((select jsonb_object_agg(p.handle,v.avatar) from yeet.preferences v join yeet.people p using(owner)
  where v.avatar is not null and (p.owner=me or yeet.friends(p.owner,me))),'{}'),
 'stats',coalesce((select jsonb_agg(jsonb_build_object('username',handle,'day',day,'sent',sent,'received',received)) from
 (select p.handle,k.day,sum(k.sent) sent,sum(k.received) received from yeet.preferences v join yeet.people p using(owner)
 left join yeet.devices d using(owner) left join yeet.daily k using(endpoint)
 where v.participate and (p.owner=me or yeet.friends(p.owner,me)) group by p.handle,k.day) totals),'[]')
 ) into result;
 return result;
end $$;
revoke all on function public.yeet_drive(text,text,jsonb) from public,anon;
grant execute on function public.yeet_drive(text,text,jsonb) to authenticated;

-- Private bucket. Only the authenticated, validating Edge Function can access bytes.
insert into storage.buckets(id,name,public,file_size_limit,allowed_mime_types)
values('yeet-avatars','yeet-avatars',false,5242880,array['image/png','image/jpeg','image/gif','image/webp']);
create function public.yeet_avatar(uid uuid, nick text, digest text default null)
returns uuid language plpgsql security definer set search_path='' as $$
declare target uuid;
begin
 select owner into target from yeet.people where handle=nick and (owner=uid or yeet.friends(owner,uid));
 if target is null then raise exception 'denied';end if;
 if digest is not null then
  if target<>uid then raise exception 'denied';end if;
  insert into yeet.preferences(owner,avatar) values(uid,nullif(digest,'')) on conflict(owner) do update set avatar=excluded.avatar;
 end if;
 return target;
end $$;
revoke all on function public.yeet_avatar(uuid,text,text) from public,anon,authenticated;
grant execute on function public.yeet_avatar(uuid,text,text) to service_role;
commit;