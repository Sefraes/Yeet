import { useEffect, useMemo, useRef, useState } from "react";
import { activity, type History } from "./feed";
import type { Account } from "./Accounts";
import type { View } from "./main";
import type { LibraryItem } from "./Library";
import { UserRoundPlus, Files, Radio, RefreshCw } from "lucide-react";

export function useFeed(
  account: Account,
  drive: View["drive"],
  items: LibraryItem[],
  say: (s: string) => void,
) {
  const key = "feed-" + account.username;
  const last = useRef<{ key: string; history: History } | null>(null);
  const [enabled, toggle] = useState(localStorage.yeetFeed !== "off");
  const result = useMemo(() => {
    if (
      !account.signed ||
      !account.username ||
      account.offline ||
      !drive ||
      drive.unavailable
    )
      return;
    let prev = last.current?.key === key ? last.current.history : undefined;
    if (!prev) {
      try {
        const saved = JSON.parse(localStorage.getItem(key) || "null");
        if (
          saved &&
          Array.isArray(saved.cards) &&
          Array.isArray(saved.events) &&
          Array.isArray(saved.friends)
        )
          prev = saved;
      } catch {}
    }
    return activity(account, items, prev);
  }, [key, account, drive, items]);
  useEffect(() => {
    if (!result) return;
    if (result.notify && enabled) say("Новая активность друзей");
    const json = JSON.stringify(result.history);
    if (
      last.current?.key !== key ||
      json !== JSON.stringify(last.current.history)
    ) {
      last.current = { key, history: result.history };
      try {
        localStorage.setItem(key, json);
      } catch {}
    }
  }, [result]);
  return {
    rows: result?.rows || [],
    enabled,
    change: () => {
      localStorage.yeetFeed = enabled ? "off" : "on";
      toggle(!enabled);
    },
  };
}
const events = {
  new: ["Новая публикация", Files],
  update: ["Публикация обновлена", RefreshCw],
  source: ["Новый источник", Radio],
  friend: ["Теперь в друзьях", UserRoundPlus],
} as const;
type Feed = ReturnType<typeof useFeed>;
export function FriendsFeed({
  feed,
  open,
}: {
  feed: Feed;
  open: (r: Feed["rows"][number]) => void;
}) {
  const [now, tick] = useState(Date.now);
  useEffect(() => {
    const t = setInterval(() => tick(Date.now()), 30000);
    return () => clearInterval(t);
  }, []);
  return (
    <>
      <h2>Активность друзей</h2>
      <button
        role="switch"
        className="participation"
        aria-checked={feed.enabled}
        onClick={feed.change}
      >
        Уведомления в YEET
        <i />
      </button>
      {!feed.rows.length && <small>Новых событий пока нет</small>}
      {feed.rows.map((row) => {
        const [label, Icon] = events[row.kind];
        const m = Math.max(0, Math.floor((now - row.time) / 60000));
        const age =
          m < 1
            ? "сейчас"
            : m < 60
              ? m + " мин назад"
              : m < 1440
                ? Math.floor(m / 60) + " ч назад"
                : Math.floor(m / 1440) + " дн назад";
        return (
          <button
            key={row.key}
            className="friend-event"
            onClick={() => open(row)}
          >
            <Icon />
            <span>
              {row.name} · {label}
              {row.title && <small>{row.title}</small>}
            </span>
            <small>{age}</small>
          </button>
        );
      })}
    </>
  );
}
