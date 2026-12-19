import type { Account } from "./Accounts";
import type { LibraryItem } from "./Library";

type Event = {
  who: string;
  id?: string;
  kind: "friend" | "source" | "new" | "update";
  time: number;
};
type Card = { id: string; author: string; stamp: number; sources: string[] };
export type History = { friends: string[]; cards: Card[]; events: Event[] };

export function activity(
  account: Account,
  items: LibraryItem[],
  prev?: History,
  now = Date.now(),
) {
  const friends = account.people.filter(
    (p) =>
      p.relation === "friend" &&
      p.username !== account.username &&
      !account.blocked.includes(p.username),
  );
  const people = new Map(friends.map((p) => [p.public_id || p.username, p]));
  const owner = new Map(
    friends.flatMap((p) =>
      p.devices.map((d) => [d, p.public_id || p.username] as const),
    ),
  );
  const visible = items.filter(
    (i) =>
      i.managed &&
      i.available &&
      !i.owned &&
      owner.has(i.author) &&
      i.visibility !== "private",
  );
  const byId = new Map(visible.map((i) => [i.id, i]));
  const history: History = {
    friends: [...people.keys()],
    cards: [],
    events: [],
  };
  const changed: Event[] = [];
  for (const who of history.friends)
    if (prev && !prev.friends.includes(who))
      changed.push({ who, kind: "friend", time: now });
  const old = new Map(prev?.cards.map((c) => [c.id, c]));
  for (const i of visible) {
    const author = owner.get(i.author)!;
    const sources = [
      ...new Set(
        (i.source_ids || [])
          .map((d) => owner.get(d))
          .filter((u): u is string => !!u && u !== author),
      ),
    ];
    let stamp = 0;
    for (const c of JSON.stringify([i.name, i.description, i.visibility]))
      stamp = (Math.imul(31, stamp) + c.charCodeAt(0)) | 0;
    history.cards.push({ id: i.id, author, stamp, sources });
    const before = old.get(i.id);
    if (!before)
      changed.push({
        kind: "new",
        who: author,
        id: i.id,
        time: Math.min(now, i.seen * 1000 || now),
      });
    else {
      if (before.stamp !== stamp)
        changed.push({ kind: "update", who: author, id: i.id, time: now });
      for (const who of sources)
        if (!before.sources.includes(who))
          changed.push({ kind: "source", who, id: i.id, time: now });
    }
  }
  const cards = new Map(history.cards.map((x) => [x.id, x]));
  const seen = new Set<string>();
  const rows = [];
  for (const e of [...changed, ...(prev?.events || [])].sort(
    (a, b) => b.time - a.time,
  )) {
    const friend = people.get(e.who);
    const card = e.id ? cards.get(e.id) : null;
    if (
      !friend ||
      (e.kind !== "friend" &&
        (!card ||
          (e.kind === "source"
            ? !card.sources.includes(e.who)
            : card.author !== e.who)))
    )
      continue;
    const key = [e.who, e.kind, e.id].join(":");
    if (seen.has(key)) continue;
    seen.add(key);
    history.events.push(e);
    rows.push({
      ...e,
      key,
      device: friend.devices[0],
      name: friend.name || friend.username,
      title: e.id ? byId.get(e.id)?.name : "",
    });
    if (rows.length === 40) break;
  }
  return { history, rows, notify: !!prev && changed.length > 0 };
}
