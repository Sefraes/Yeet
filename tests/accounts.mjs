import { PGlite } from "@electric-sql/pglite";
import { readFile } from "node:fs/promises";
import assert from "node:assert/strict";
import { verifyDevice } from "../supabase/functions/bind-device/proof.mjs";
const db = new PGlite();
const [a, b, c] = [1, 2, 3].map(
  (i) => "00000000-0000-0000-0000-00000000000" + i,
);
await db.exec(`create role anon;create role authenticated;create role service_role;
 create schema auth;create table auth.users(id uuid primary key);
 create function auth.uid() returns uuid language sql as $$select current_setting('request.jwt.claim.sub',true)::uuid$$;
 insert into auth.users values ('${a}'),('${b}'),('${c}');`);
await db.exec(
  await readFile("supabase/migrations/202612180001_yeet.sql", "utf8"),
);
const role = async (r) => db.exec("reset role;set role " + r);
async function user(id, op, target = "", display = "") {
  await role("authenticated");
  await db.query("select set_config('request.jwt.claim.sub',$1,false)", [id]);
  return (
    await db.query("select public.yeet_social($1,$2,$3) as data", [
      op,
      target,
      display,
    ])
  ).rows[0].data;
}
await db.exec(
  "create schema storage;create table storage.buckets(id text primary key,name text, public boolean,file_size_limit bigint,allowed_mime_types text[]);",
);
await db.exec(
  await readFile("supabase/migrations/202612180093_drive.sql", "utf8"),
);
await role("anon");
await assert.rejects(
  db.query("select public.yeet_drive('sync','','{}')"),
  /permission denied/,
);
await assert.rejects(
  db.query("select public.yeet_social('sync')"),
  /permission denied/,
);
await user(a, "profile", "Alice", "Алиса");
await assert.rejects(user(b, "profile", "ALICE", "Bob"), /duplicate/);
await user(b, "profile", "bob", "Bob");
await user(c, "profile", "carol", "Carol");
await assert.rejects(
  db.query("select * from yeet.people"),
  /permission denied/,
);
await assert.rejects(
  db.query("select public.yeet_bind($1,$2)", [a, "f".repeat(64)]),
  /permission denied/,
);
await role("service_role");
const bind = (who, key) =>
  db.query("select public.yeet_bind($1,$2)", [who, key.repeat(64)]);
await bind(b, "a");
await bind(b, "b");
await assert.rejects(bind(c, "b"), /duplicate/);
assert.deepEqual(await user(a, "find", "@bob"), {
  name: "Bob",
  username: "bob",
});
await user(a, "request", "bob");
assert.equal((await user(b, "sync")).people[0].relation, "incoming");
assert.deepEqual((await user(a, "sync")).people[0].devices, []);
await assert.rejects(user(a, "accept", "bob"), /no_request/);
await user(b, "accept", "alice");
assert.equal((await user(a, "sync")).people[0].devices.length, 2);
assert.equal((await user(c, "sync")).people.length, 0);
await role("service_role");
await bind(a, "c");
await bind(c, "d");
const id = "e".repeat(64),
  pub = {
    id,
    title: "Test",
    description: "",
    size: 5,
    folder: false,
    visibility: "friends",
    audience: [],
  };
async function drive(
  uid,
  op = "sync",
  data = { seeds: [], days: [] },
  dev = uid === a ? "c" : uid === b ? "a" : "d",
) {
  await user(uid, "sync");
  return (
    await db.query("select public.yeet_drive($1,$2,$3) as data", [
      op,
      dev.repeat(64),
      data,
    ])
  ).rows[0].data;
}
await drive(a, "create", pub);
assert.equal((await drive(b)).items.length, 1);
assert.equal((await drive(c)).items.length, 0);
await assert.rejects(drive(b, "edit", pub), /denied/);
await assert.rejects(drive(b, "delete", pub, "c"), /denied/);
await assert.rejects(
  db.query("select public.yeet_avatar($1,'alice','')", [a]),
  /permission denied/,
);
await drive(b, "sync", { seeds: [id], days: [] });
assert.equal(
  (await drive(a, "sync", { seeds: [id], days: [] })).items[0].sources.length,
  2,
);
await drive(a, "permission", { username: "bob", allow: false });
assert.equal((await drive(b)).items.length, 0);
await drive(a, "permission", { username: "bob", allow: true });
await drive(a, "edit", { ...pub, visibility: "private" });
assert.equal((await drive(b)).items.length, 0);
await drive(a, "edit", { ...pub, visibility: "selected", audience: ["bob"] });
assert.equal((await drive(b)).items.length, 1);
await drive(a, "participate", { enabled: true });
for (let i = 0; i < 2; i++)
  await drive(a, "sync", {
    seeds: [id],
    days: [{ day: "2026-01-01", sent: 12, received: 0 }],
  });
assert.equal(
  (await drive(b)).stats.reduce((s, x) => s + x.sent, 0),
  12,
);
await drive(a, "participate", { enabled: false });
assert.equal((await drive(b)).stats.length, 0);
await drive(a, "delete", { id });
assert.equal((await drive(b)).items.length, 0);
console.log("PASS catalog, ACL, seeds, permissions, statistics");
await db.exec("reset role");
await db.exec(await readFile("supabase/migrations/202612190100_usernames.sql","utf8"));
const stable=(await user(a,"sync")).public_id;
assert(stable);
const renamed=await user(a,"profile","New_Alice","Алиса");
assert.equal(renamed.public_id,stable);
assert.equal(renamed.username,"new_alice");
assert(Math.abs(Date.parse(renamed.rename_after)-Date.now()-604800000)<30000);
assert.equal((await user(b,"sync")).people[0].public_id,stable);
assert.equal((await user(a,"profile","new_alice","A")).rename_after,renamed.rename_after);
await assert.rejects(user(a,"profile","alice","A"),/rename_cooldown/);
await assert.rejects(user(c,"profile","ALICE","C"),/name_reserved/);
await assert.rejects(user(c,"profile","new_alice","C"),/duplicate/);
await assert.rejects(db.query("select * from yeet.reserved_handles"),/permission/);
await db.exec("reset role;update yeet.people set renamed_at=now()-interval '169 hours';update yeet.reserved_handles set expires_at=now()-interval '1 hour'");
assert.equal((await user(a,"profile","Alice","Алиса")).public_id,stable);
assert.equal((await user(b,"sync")).people[0].relation,"friend");
console.log("PASS rename, reservation, 168 hours, stable IDs, private table");
await user(c, "request", "bob");
await user(b, "decline", "carol");
assert.equal((await user(c, "request", "bob")).error, "cooldown");
await user(b, "block", "alice");
assert.equal((await user(a, "sync")).people.length, 0);
assert.equal((await user(a, "find", "bob")).error, "not_found");
await user(b, "unblock", "alice");
await user(b, "request", "alice");
await user(a, "accept", "bob");
await user(a, "remove", "bob");
assert.deepEqual((await user(b, "sync")).people, []);
for (let i = 0; i < 26; i++) await user(c, "find", "bob");
assert.equal((await user(c, "find", "bob")).error, "rate_limit");
const pair = await crypto.subtle.generateKey("Ed25519", true, [
  "sign",
  "verify",
]);
const endpoint = Buffer.from(
  await crypto.subtle.exportKey("raw", pair.publicKey),
).toString("hex");
const timestamp = Math.floor(Date.now() / 1000);
const signature = Buffer.from(
  await crypto.subtle.sign(
    "Ed25519",
    pair.privateKey,
    Buffer.from(`yeet-bind-v1|${a}|${endpoint}|${timestamp}`),
  ),
).toString("base64");
const proof = { endpoint, timestamp, signature };
assert(await verifyDevice(a, proof));
assert(!(await verifyDevice(c, proof)));
assert(!(await verifyDevice(a, proof, Date.now() + 200000)));
await db.close();
console.log(
  "PASS PostgreSQL isolation, names, requests, devices, blocks, limits, Ed25519 proofs",
);
