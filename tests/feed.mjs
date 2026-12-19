import assert from "node:assert/strict";
import { activity } from "../src/feed.ts";
const friend = (username) => ({
  username,
  name: username,
  devices: [username + "1"],
  relation: "friend",
});
const account = {
  username: "me",
  people: [friend("a"), friend("b")],
  blocked: [],
};
const item = {
  id: "work",
  managed: true,
  available: true,
  visibility: "friends",
  author: "a1",
  name: "shared",
  seen: 1,
};
const a = activity(account, [item]);
assert.equal(a.notify, false);
assert.equal(a.rows.length, 1);
const b = activity(
  account,
  [
    {
      ...item,
      name: "changed",
      source_ids: ["a1", "b1", "b1", "me1", "other"],
    },
  ],
  a.history,
);
assert.deepEqual(b.rows.map((x) => x.kind).sort(), ["new", "source", "update"]);
assert.equal(
  activity(
    account,
    [{ ...item, name: "changed", source_ids: ["b1"] }],
    b.history,
  ).notify,
  false,
);
assert.equal(
  activity({ ...account, blocked: ["a"] }, [item], b.history).rows.length,
  0,
);
for (const patch of [
  { owned: true },
  { available: false },
  { managed: false },
  { visibility: "private" },
  { author: "me1" },
])
  assert.equal(
    activity(account, [{ ...item, ...patch }], b.history).rows.length,
    0,
  );
assert.equal(
  activity(
    { ...account, people: [...account.people, friend("c")] },
    [],
    b.history,
  ).rows[0].kind,
  "friend",
);
assert.equal(
  activity(
    account,
    Array.from({ length: 50 }, (_, i) => ({ ...item, id: String(i) })),
  ).rows.length,
  40,
);
console.log(
  "PASS activity ACL, blocks, sources, deduplication, updates, friends, limit",
);

const stable = structuredClone(account);
stable.people[0].public_id = "stable-account";
const prior = activity(stable, [item]);
stable.people[0].username = "renamed";
stable.people[0].name = "Updated name";
const after = activity(stable, [item], prior.history);
assert.equal(after.notify, false);
assert.equal(after.rows.length, 1);
assert.equal(after.rows[0].name, "Updated name");
console.log("PASS rename keeps feed identity");
