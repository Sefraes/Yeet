import { publicationId, shareLink } from "../links/publication.js";
import {
  FileCard,
  transferState,
  Leaders,
  Sounds,
  Mini,
  UpdateInfo,
  installedVersion,
  useEvents,
  readURL,
} from "./Extras";
import {
  SlidersHorizontal,
  Info,
  Monitor,
  LockKeyhole,
  Clock,
  CheckCheck,
  Link2,
  Send,
  Paperclip,
  Volume2,
  Trophy,
  Mailbox,
  UserRound,
  Shield,
  MessageCircle,
  Ban,
  FileUp,
  Download,
} from "lucide-react";

import { Accounts, guest, devices, type Account } from "./Accounts";
import { listen } from "@tauri-apps/api/event";
import { Kind, unit } from "./FileInfo";
import { FriendsFeed, useFeed } from "./FriendsFeed";
import { Contents, Player, Preview, type Track } from "./Contents";
import { Games } from "./Games";
import { Disk, Publish, type LibraryItem } from "./Library";
import { createRoot } from "react-dom/client";
import {
  useEffect,
  useLayoutEffect,
  useState,
  createContext,
  useContext,
  useRef,
} from "react";
import { invoke } from "@tauri-apps/api/core";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { open } from "@tauri-apps/plugin-dialog";
import {
  House,
  HardDrive,
  Gamepad2,
  ArrowRightLeft,
  Pin,
  History,
  Settings,
  Plus,
  Copy,
  ChevronDown,
  Pause,
  Play,
  X,
  Square,
  Minus,
  Check,
  ShieldCheck,
  Trash2,
  ArrowUpRight,
  ArrowDownLeft,
  Search,
  Palette,
  Files,
  ArrowUp,
  Wifi,
  UserRoundPlus,
  ChevronRight,
  FolderOpen,
} from "lucide-react";
import "@fontsource-variable/manrope";
import "./style.css";
import "./themes.css";
import "./extras.css";
import "./quality.css";
import "./library.css";
import { useAppearance, Ribbons, Flight } from "./Appearance";
const windows = /Win/.test(navigator.platform);
if (windows) {
  window.addEventListener(
    "contextmenu",
    (event) => event.preventDefault(),
    true,
  );
  window.addEventListener(
    "keydown",
    (event) => {
      if (
        ["F5", "F12"].includes(event.key) ||
        (event.ctrlKey &&
          ["KeyR", "KeyS", "KeyP", "KeyU", "KeyL", "KeyO"].includes(
            event.code,
          )) ||
        (event.altKey && ["ArrowLeft", "ArrowRight"].includes(event.key))
      ) {
        event.preventDefault();
      }
    },
    true,
  );
}
const mac = /Mac/.test(navigator.platform);
export type Job = {
  finished?: number;
  resumed: number;
  token: number;
  peer: string;
  file: string;
  incoming: boolean;
  status: string;
  size: number;
  done: number;
  speed: number;
  elapsed: number;
  peak: number;
  route: string;
  samples: number[];
  message: string;
};
export type View = {
  restrictions?: Record<string, string[]>;
  drive?: {
    unavailable?: boolean;
    denied?: string[];
    participate: boolean;
    stats: { day: string; sent: number; received: number; username: string }[];
  };
  chat_revision?: number;
  received_message?: number;
  upload_rate?: number;
  updating_blocked?: boolean;
  account?: Account;
  session_ready?: boolean;
  relay?: string;
  relay_only?: boolean;
  last_probe?: string;
  pending?: Pending[];
  code: string;
  lan: string;
  pictures: Record<string, string>;
  latest: Record<string, number>;
  online: Record<string, boolean>;
  id: string;
  error: string;
  folder: string;
  contacts: Record<string, string>;
  active: Job[];
  history: Job[];
};
const colors = ["#caff33", "#6edcff", "#b799ff", "#ff9970", "#ff82bd"];
const rate = (n: number) => (n ? unit(n) + "/с" : "—");
const short = (_: string) => "Бывший контакт";
function Mark() {
  return (
    <svg viewBox="0 0 64 40" width="54" fill="currentColor">
      <path d="M17 2H45L63 20 45 38H17L29 26 0 23 38 20 6 15 29 13Z" />
    </svg>
  );
}
const basename = (p: string) => p.split(/[\\/]/).pop();
type Pending = { error?: string; id: string; path: string; key: string };
function Portrait({ id, refresh }: { id: string; refresh: () => void }) {
  return (
    <label className="portrait">
      Выбрать аватар для друзей
      <input
        hidden
        type="file"
        accept="image/png,image/jpeg,image/webp,image/gif"
        onChange={async (e) => {
          const f = e.target.files?.[0];
          if (!f) return;
          if (f.size > 5242880) return window.alert("Выберите аватар до 5 МБ");
          if (
            id === "0" &&
            (await invoke<View>("snapshot")).account?.username
          ) {
            try {
              await invoke("change_avatar", {
                data: (await readURL(f)).split(",")[1],
              });
              refresh();
            } catch (x) {
              window.alert(String(x));
            }
            return;
          }
          const image = await createImageBitmap(f);
          const canvas = document.createElement("canvas");
          canvas.width = canvas.height = 120;
          const side = Math.min(image.width, image.height);
          canvas
            .getContext("2d")!
            .drawImage(
              image,
              (image.width - side) / 2,
              (image.height - side) / 2,
              side,
              side,
              0,
              0,
              120,
              120,
            );
          image.close();
          await invoke("change_avatar", {
            data: canvas.toDataURL("image/jpeg", 0.85).split(",")[1],
          });
          localStorage.removeItem("pic-0");
          refresh();
        }}
      />
    </label>
  );
}
const Pictures = createContext<Record<string, string>>({});
type Message = {
  key: number;
  read?: boolean;
  receipt?: boolean;
  unconfirmed?: boolean;
  peer: string;
  mine: boolean;
  time: number;
  text: string;
};
const stamp = (time: number) =>
  new Date(time * 1000).toLocaleTimeString("ru", {
    hour: "2-digit",
    minute: "2-digit",
  });
const dateLabel = (time: number) =>
  new Date(time * 1000).toLocaleDateString("ru", {
    day: "numeric",
    month: "long",
    year: "numeric",
  });
function Chat({ id, v, attach }: { id: string; v: View; attach: () => void }) {
  const [rows, setRows] = useState<Message[]>([]),
    [text, edit] = useState(sessionStorage["draft-" + id] || ""),
    [busy, setBusy] = useState(false),
    [error, fail] = useState("");
  const box = useRef<HTMLDivElement>(null);
  const bottom = useRef(true);
  const previousTop = useRef(0);
  const content = useRef<HTMLDivElement>(null);
  const input = useRef<HTMLTextAreaElement>(null);
  const [menu, context] = useState<{
    x: number;
    y: number;
    text: string;
    url?: string;
  }>();
  useEffect(() => {
    if (!menu) return;
    const close = () => context(undefined);
    window.addEventListener("click", close);
    window.addEventListener("blur", close);
    window.addEventListener("keydown", close);
    return () => {
      window.removeEventListener("click", close);
      window.removeEventListener("blur", close);
      window.removeEventListener("keydown", close);
    };
  }, [menu]);
  async function copy(value: string) {
    try {
      await navigator.clipboard.writeText(value);
      fail("");
    } catch {
      fail("Не удалось скопировать текст");
    }
  }
  useLayoutEffect(() => {
    const el = input.current;
    if (el) {
      el.style.height = "auto";
      el.style.height = Math.min(128, el.scrollHeight) + "px";
    }
  }, [text]);
  const group = devices(v.account || guest, id);
  const version = group.map((d) => v.latest[d] || 0).join("/");
  const online = group.some((d) => v.online[d]);
  const avatar =
    group.find((d) => v.online[d] && v.pictures[d]) ||
    group.find((d) => v.pictures[d]) ||
    id;
  useEffect(() => {
    let live = true;
    invoke<Message[]>("messages", { id })
      .then((m) => {
        if (live) {
          setRows(m);
          for (const d of group)
            localStorage["seen-" + d] = String(v.latest[d]);
        }
      })
      .catch(() => fail("Не удалось открыть историю"));
    return () => {
      live = false;
    };
  }, [id, version, v.chat_revision]);
  const [pending, waiting] = useState(0);
  const receipts = useRef(new Set<string>());
  useEffect(() => {
    const boxEl = box.current!;
    const seen = new Set<Element>();
    function send() {
      if (document.hidden || !document.hasFocus() || boxEl.closest("[inert]"))
        return;
      const batch = new Map<string, number[]>();
      for (const node of seen) {
        const { peer, receipt } = (node as HTMLElement).dataset;
        if (!peer || !receipt || receipts.current.has(peer)) continue;
        if (!batch.has(peer)) batch.set(peer, []);
        batch.get(peer)!.push(Number(receipt));
      }
      for (const [peer, keys] of batch) {
        receipts.current.add(peer);
        invoke("mark_read", { id: peer, keys })
          .catch(() => {})
          .finally(() => receipts.current.delete(peer));
      }
    }
    const observer = new IntersectionObserver(
      (entries) => {
        for (const row of entries)
          if (row.isIntersecting) seen.add(row.target);
          else seen.delete(row.target);
        send();
      },
      { root: boxEl, threshold: 0.1 },
    );
    boxEl
      .querySelectorAll("[data-receipt]")
      .forEach((node) => observer.observe(node));
    window.addEventListener("focus", send);
    const interval = setInterval(send, 5000);
    return () => {
      observer.disconnect();
      window.removeEventListener("focus", send);
      clearInterval(interval);
    };
  }, [rows, online]);
  useLayoutEffect(() => {
    const el = box.current!;
    const resize = new ResizeObserver(() => {
      if (bottom.current) {
        el.scrollTop = el.scrollHeight;
        previousTop.current = el.scrollTop;
      }
    });
    resize.observe(content.current!);
    resize.observe(el);
    return () => resize.disconnect();
  }, []);
  const timeline = [
    ...rows,
    ...v.history.filter((j) => group.includes(j.peer)),
  ];
  const when = (item: Message | Job) =>
    "time" in item ? item.time : item.finished || 0;
  timeline.sort((a, b) => when(a) - when(b));
  function connected(a?: Message | Job, b?: Message | Job) {
    return (
      a &&
      b &&
      "mine" in a &&
      "mine" in b &&
      a.mine === b.mine &&
      b.time - a.time < 180 &&
      dateLabel(a.time) === dateLabel(b.time)
    );
  }
  async function submit(retry?: Message) {
    if ((!retry && !text.trim()) || busy) return;
    const random = crypto.getRandomValues(new Uint32Array(2));
    const key =
      retry?.key ?? ((random[0] & 0xfffff) + 1) * 4294967296 + random[1];
    const body = retry?.text ?? text.trim();
    setBusy(true);
    waiting(key);
    fail("");
    try {
      await invoke("chat", {
        id: retry?.peer || id,
        text: body,
        key,
        retry: !!retry,
      });
      if (!retry) {
        sessionStorage.removeItem("draft-" + id);
        edit("");
      }
    } catch (e) {
      if (!retry) {
        const saved = await invoke<Message[]>("messages", { id }).catch(
          () => [],
        );
        if (saved.some((r) => r.key === key && r.mine)) {
          sessionStorage.removeItem("draft-" + id);
          edit("");
        }
      }
      fail(String(e));
    } finally {
      waiting(0);
      setBusy(false);
    }
  }
  return (
    <section className="conversation" data-room={id}>
      <div className="line">
        <Avatar name={v.contacts[id]} id={avatar} />
        <div>
          <h2>{v.contacts[id]}</h2>
          <small>{online ? "В сети" : "Не в сети"}</small>
        </div>
        <button className="attach-top" onClick={attach}>
          <FolderOpen />
          Отправить файл
        </button>
      </div>
      <div
        className="bubbles"
        ref={box}
        onScroll={(e) => {
          const el = e.currentTarget;
          if (el.scrollHeight - el.scrollTop - el.clientHeight < 36)
            bottom.current = true;
          else if (el.scrollTop < previousTop.current) bottom.current = false;
          previousTop.current = el.scrollTop;
        }}
      >
        <div className="thread" ref={content}>
          {!timeline.length &&
            !v.active.some((j) => group.includes(j.peer)) && (
              <p className="start-chat">
                Напишите первое сообщение или перетащите файл в чат.
              </p>
            )}
          {timeline.map((item, i) => {
            const time = when(item),
              prev = timeline[i - 1];
            const split =
              time && (!prev || dateLabel(when(prev)) !== dateLabel(time));
            const grouped = connected(prev, item);
            return (
              <div
                key={
                  "token" in item
                    ? "job-" + item.token
                    : "message-" + item.peer + item.mine + item.key
                }
                className={"entry" + (grouped ? " grouped" : "")}
              >
                {split ? (
                  <div className="day">
                    <span>{dateLabel(time)}</span>
                  </div>
                ) : null}
                {"token" in item ? (
                  <FileCard j={item} />
                ) : (
                  <div
                    data-receipt={
                      !item.mine && item.receipt && !item.read
                        ? item.key
                        : undefined
                    }
                    data-peer={item.peer}
                    className={"bubble" + (item.mine ? " mine" : "")}
                    onContextMenu={(e) => {
                      e.preventDefault();
                      const url = (
                        e.target as HTMLElement
                      ).closest<HTMLElement>("[data-url]")?.dataset.url;
                      context({
                        text: item.text,
                        url,
                        x: Math.min(e.clientX, innerWidth - 236),
                        y: Math.min(e.clientY, innerHeight - 107),
                      });
                    }}
                  >
                    {item.text
                      .split(/((?:https?:\/\/|yeet:\/\/)[^\s]+)/gi)
                      .map((part, k) =>
                        k % 2 ? (
                          <button
                            key={k}
                            className="inline-link"
                            data-url={part}
                            title="Скопировать ссылку"
                            onClick={() => copy(part)}
                          >
                            {part}
                          </button>
                        ) : (
                          part
                        ),
                      )}
                    <small>
                      {stamp(time)}
                      {item.mine &&
                        (item.read ? (
                          <CheckCheck
                            className="read"
                            size={15}
                            aria-label="Прочитано"
                          />
                        ) : pending === item.key ? (
                          <Clock size={14} aria-label="Отправка" />
                        ) : item.unconfirmed ? (
                          <button
                            disabled={busy}
                            className="error"
                            onClick={() => submit(item)}
                          >
                            ! Повторить
                          </button>
                        ) : (
                          <Check size={14} aria-label="Доставлено" />
                        ))}
                    </small>
                  </div>
                )}
              </div>
            );
          })}
          {v.active
            .filter((j) => group.includes(j.peer))
            .map((j) => (
              <FileCard key={j.token} j={j} />
            ))}
          {(v.pending || [])
            .filter((p) => group.includes(p.id))
            .map((p) => (
              <small key={p.key}>
                {p.path.split(/[\\/]/).pop()} · {p.error || "В очереди"}
              </small>
            ))}
        </div>
      </div>
      {menu && (
        <div className="friend-menu" style={{ left: menu.x, top: menu.y }}>
          <button onClick={() => copy(menu.text)}>
            <Copy />
            Копировать текст
          </button>
          {menu.url && (
            <button onClick={() => copy(menu.url!)}>
              <Link2 />
              Копировать ссылку
            </button>
          )}
        </div>
      )}
      <div className="composer-wrap">
        {error && <small className="error">{error}</small>}
        <div className="line composer">
          <button title="Прикрепить файл" onClick={attach}>
            <Paperclip />
          </button>
          <textarea
            autoFocus
            ref={input}
            rows={1}
            maxLength={2000}
            readOnly={busy}
            placeholder="Написать сообщение…"
            title="Enter — отправить, Shift + Enter — новая строка"
            value={text}
            onChange={(e) =>
              edit((sessionStorage["draft-" + id] = e.target.value))
            }
            onKeyDown={(e) => {
              if (
                e.key === "Enter" &&
                !e.shiftKey &&
                !e.nativeEvent.isComposing
              ) {
                e.preventDefault();
                submit();
              }
            }}
          />
          <button
            className="primary"
            aria-label="Отправить"
            disabled={busy || !text.trim()}
            onClick={() => submit()}
          >
            <Send />
          </button>
        </div>
      </div>
    </section>
  );
}
function Avatar({ name, id }: { name: string; id: string }) {
  const hash = useContext(Pictures)[id];
  const [pic, setPic] = useState("");
  useEffect(() => {
    let live = true;
    setPic("");
    if (hash)
      invoke<string>("avatar", { id })
        .then((data) => {
          if (live && data)
            setPic(
              "data:image/" +
                (data.startsWith("R0lG")
                  ? "gif"
                  : data.startsWith("iVB")
                    ? "png"
                    : data.startsWith("UklG")
                      ? "webp"
                      : "jpeg") +
                ";base64," +
                data,
            );
        })
        .catch(() => {});
    return () => {
      live = false;
    };
  }, [id, hash]);
  if (pic) return <img className="avatar" alt="" src={pic} />;
  return (
    <span
      className="avatar"
      style={{
        background:
          "linear-gradient(145deg," +
          colors[parseInt(id[0], 16) % 5] +
          ",#262533)",
      }}
    >
      {name[0]?.toUpperCase()}
    </span>
  );
}
function Active({ j, name }: { j: Job; name: string }) {
  const [expanded, toggle] = useState(false);
  const act = (cmd: string) => invoke("action", { token: j.token, cmd });
  const pct = j.size ? Math.floor((j.done / j.size) * 100) : 0;
  const progress = ["transfer", "paused"].includes(j.status);
  const peak = Math.max(1, ...j.samples);
  const points = j.samples
    .map((s, i) =>
      [
        (i * 800) / Math.max(1, j.samples.length - 1),
        94 - (86 * s) / peak,
      ].join(","),
    )
    .join(" ");
  return (
    <section className="active">
      <div className="top">
        <div className="details">
          <div className="line">
            <Avatar name={name} id={j.peer} />
            <div>
              <b>{name}</b>
              <small>{j.incoming ? "Отправляет файл" : "Получатель"}</small>
            </div>
          </div>
          <div className="line">
            <span className="file">
              <Kind file={j.file} />
            </span>
            <div>
              <b title={j.file}>{j.file}</b>
              <small>{unit(j.size)}</small>
            </div>
          </div>
        </div>
        <div className="stats">
          <small>{transferState(j)}</small>
          {j.status === "ask" ? (
            <>
              <p>
                Принимайте только ожидаемые файлы. Автопроверка на вирусы не
                подключена.
              </p>
              <button className="primary" onClick={() => act("accept")}>
                Принять
              </button>{" "}
              <button onClick={() => act("cancel")}>Отклонить</button>
            </>
          ) : (
            <>
              <div className="line">
                {progress ? (
                  <>
                    <strong>{pct}%</strong>
                    <div>
                      {rate(j.status === "transfer" ? j.speed : 0)}
                      <small>
                        {j.status === "transfer" && j.speed
                          ? Math.ceil((j.size - j.done) / j.speed) + " с"
                          : "—"}
                      </small>
                    </div>
                  </>
                ) : (
                  <span className="spin" />
                )}
                <div className="grow" />
                {progress && (
                  <button
                    title="Пауза / продолжить"
                    onClick={() =>
                      act(j.status === "paused" ? "resume" : "pause")
                    }
                  >
                    {j.status === "paused" ? <Play /> : <Pause />}
                  </button>
                )}
                <button title="Отменить" onClick={() => act("cancel")}>
                  <X />
                </button>
              </div>
              <progress max="100" value={pct} />
            </>
          )}
        </div>
      </div>
      {progress && (
        <>
          <button
            className="expand"
            aria-expanded={expanded}
            onClick={() => toggle(!expanded)}
          >
            Статистика <ChevronDown />
          </button>
          <div className={"graph " + (expanded ? "show" : "")}>
            <div>
              <svg viewBox="0 0 800 100" preserveAspectRatio="none">
                <polygon
                  points={"0,100 " + points + " 800,100"}
                  opacity=".13"
                  fill="currentColor"
                />
                <polyline
                  points={points}
                  fill="none"
                  stroke="currentColor"
                  strokeWidth="2"
                />
              </svg>
              <div className="line">
                Средняя {rate((j.done - j.resumed) / j.elapsed)} · Пик{" "}
                {rate(j.peak)} ·
                {j.resumed > 0 && <>Докачка с {unit(j.resumed)} · </>} Передано{" "}
                {unit(j.done)} · Осталось {unit(j.size - j.done)}
              </div>
            </div>
          </div>
        </>
      )}
    </section>
  );
}
function NetworkStatus({ v, say }: { v: View; say: (value: string) => void }) {
  const relay = new Map([
    ["online", "Подключён"],
    ["unavailable", "Нет связи, повторяем подключение"],
    ["denied", "Сервер отклонил подключение"],
    ["incompatible", "Несовместимая версия протокола"],
  ]);
  const probe = new Map([
    ["direct", "Прямое соединение"],
    ["relay", "Через relay"],
    ["connected", "Успешно"],
    ["timeout", "Друг не ответил вовремя"],
    ["unreachable", "Друг офлайн или адрес пока недоступен"],
    ["handshake", "Не удалось завершить обмен с другом"],
  ]);
  const rows = [
    [
      "P2P-узел",
      v.error
        ? "Ошибка запуска, повторяем"
        : !v.id
          ? "Запускается"
          : v.relay_only
            ? "Только relay · UDP недоступен"
            : "Запущен",
    ],
    [
      "Relay",
      !v.id ? "Ожидание запуска" : relay.get(v.relay || "") || "Подключение…",
    ],
    [
      "Связь с друзьями",
      Object.values(v.online).some(Boolean)
        ? "Есть связь"
        : "Нет подтверждённых соединений",
    ],
    [
      "Последняя проверка друга",
      probe.get(v.last_probe || "") || "Ещё не проводилась",
    ],
  ];
  async function copy() {
    // Only fixed labels. Never serialize snapshots, errors, paths or endpoint addresses.
    const report = [
      "YEET " +
        installedVersion +
        " · " +
        (windows ? "Windows" : mac ? "macOS" : "Desktop"),
      ...rows.map((row) => row.join(" — ")),
    ].join("\n");
    try {
      await navigator.clipboard.writeText(report);
      say("Диагностика скопирована");
    } catch {
      say("Не удалось скопировать отчёт");
    }
  }
  return (
    <section className="network-status">
      <h3>Сеть</h3>
      {rows.map(([name, value]) => (
        <div key={name}>
          <span>{name}</span>
          <b>{value}</b>
        </div>
      ))}
      <button onClick={copy}>
        <Copy size={16} />
        Копировать диагностику
      </button>
    </section>
  );
}

const preferences = [
  ["settings", "Основные", SlidersHorizontal],
  ["identity", "Аккаунт и профиль", UserRound],
  ["limits", "Передачи и загрузки", ArrowRightLeft],
  ["theme", "Оформление", Palette],
  ["sounds", "Звуки", Volume2],
  ["privacy", "Конфиденциальность", LockKeyhole],
  ["system", "Сеть и интеграция", Monitor],
  ["updates", "О приложении", Info],
] as const;
function App() {
  const [v, set] = useState<View>({
    id: "",
    code: "",
    lan: "",
    online: {},
    pictures: {},
    latest: {},
    contacts: {},
    folder: "",
    active: [],
    history: [],
    error: "",
  });
  useEffect(() => {
    const old = localStorage.getItem("pic-0");
    if (
      old?.startsWith("data:image/jpeg;base64,") &&
      !localStorage.avatarMigrated
    ) {
      invoke("change_avatar", { data: old.split(",")[1] })
        .then(() => {
          localStorage.removeItem("pic-0");
          localStorage.avatarMigrated = "1";
        })
        .catch(() => {});
    }
  }, []);
  const [items, setItems] = useState<LibraryItem[]>([]);
  const [seedOffer, offerSeed] = useState<LibraryItem>();
  const lastJobs = useRef(new Map<string, string>());
  useEffect(() => {
    const completed = items.find(
      (i) =>
        i.status === "done" &&
        !i.seed &&
        !i.partial &&
        i.available !== false &&
        ["queued", "waiting", "loading"].includes(
          lastJobs.current.get(i.id) || "",
        ),
    );
    if (completed) offerSeed(completed);
    lastJobs.current = new Map(items.map((i) => [i.id, i.status]));
  }, [items]);
  useEffect(() => {
    if (!seedOffer) return;
    const t = setTimeout(() => offerSeed(undefined), 15000);
    return () => clearTimeout(t);
  }, [seedOffer]);
  const [tray, setTray] = useState(localStorage.tray === "1");
  const [room, enter] = useState("");
  const [page, go] = useState("Главная"),
    [peer, select] = useState(""),
    [modal, show] = useState(""),
    [msg, say] = useState(""),
    [paths, file] = useState<string[]>([]),
    [sending, setSending] = useState(false),
    [explorer, setExplorer] = useState(false),
    [hover, hoverId] = useState(""),
    [downloadLimit, setDownloadLimit] = useState(
      Number(localStorage.downloadLimit || 0),
    ),
    [limit, setLimit] = useState(Number(localStorage.limit || 0)),
    [test, result] = useState(""),
    [, refresh] = useState(0),
    [drag, highlight] = useState(false);
  const requestedSearch = useRef("");
  const { props, picker } = useAppearance();
  const category = preferences.find(([key]) => key === modal);
  const previousFocus = useRef<HTMLElement | null>(null);
  useLayoutEffect(() => {
    if (!modal) {
      previousFocus.current?.focus({ preventScroll: true });
      previousFocus.current = null;
      return;
    }
    const dlg = document.querySelector<HTMLElement>(".dialog");
    if (
      !dlg?.contains(document.activeElement) &&
      document.activeElement instanceof HTMLElement
    )
      previousFocus.current = document.activeElement;
    if (
      category &&
      !dlg?.querySelector(".settings-nav")?.contains(document.activeElement)
    )
      dlg
        ?.querySelector<HTMLElement>("[aria-current=page]")
        ?.focus({ preventScroll: true });
  }, [modal]);
  const [query, filter] = useState(""),
    [scope, scopeTo] = useState("Все"),
    [find, search] = useState("");
  useEffect(() => {
    filter(requestedSearch.current);
    requestedSearch.current = "";
    scopeTo(page === "Активность" ? "Все события" : "Все");
  }, [page]);
  useEffect(() => {
    function keys(e: KeyboardEvent) {
      if (e.key === "Escape") {
        show("");
        return;
      }
      if (!(e.metaKey || e.ctrlKey) || modal) return;
      if (e.code === "KeyK") {
        e.preventDefault();
        search("");
        show("search");
      }
      if (e.code === "Comma") {
        e.preventDefault();
        show("settings");
      }
    }
    window.addEventListener("keydown", keys);
    return () => window.removeEventListener("keydown", keys);
  }, [modal]);
  const [nick, rename] = useState(localStorage.nick || "Мой профиль");
  const portrait = (id: string) => (
    <Portrait id={id} refresh={() => refresh((n) => n + 1)} />
  );
  useEffect(() => {
    localStorage.limit = String(limit);
    localStorage.downloadLimit = String(downloadLimit);
    invoke("set_limit", { mb: limit, download: downloadLimit }).catch((e) =>
      say(String(e)),
    );
  }, [limit, downloadLimit]);
  useEffect(() => {
    result("");
  }, [peer]);
  async function measure() {
    result("Измеряем…");
    try {
      const [ping, up, down, route] = await invoke<
        [number, number, number, string]
      >("speed_test", { id: peer });
      result(ping.toFixed(0) + " мс · ↑ " + rate(up) + " · ↓ " + rate(down));
    } catch (e) {
      result(String(e));
    }
  }
  const queue = v.pending || [];
  const account = v.account || guest;
  const update = useEvents(v, items);
  const feed = useFeed(account, v.drive, items, say);
  const [editing, editItem] = useState<LibraryItem>(),
    [filterId, filterFriend] = useState(""),
    [focus, setFocus] = useState(""),
    [uri, setUri] = useState(""),
    [menu, context] = useState<{ id: string; x: number; y: number }>();
  const person = account.people.find((p) => p.devices.includes(peer));
  const opened = items.find((i) => i.id === focus && i.available);
  const busyUpdate =
    !!v.updating_blocked ||
    !!v.active.length ||
    items.some((x) => x.status === "loading");
  const [driveBusy, resolving] = useState(false);
  const resolveLink = (url: string) => {
    setUri(url);
    show("link");
  };
  useEffect(() => {
    const li = listen<string>("yeet-link", (e) => resolveLink(e.payload));
    invoke<string>("current_link")
      .then((url) => {
        if (typeof url === "string" && url) resolveLink(url);
      })
      .catch(() => {});
    return () => {
      li.then((f) => f());
    };
  }, []);
  useEffect(() => {
    if (!uri || !v.session_ready || !account.username || driveBusy) return;
    const id = publicationId(uri);
    setUri("");
    if (!id) {
      say("Неверная ссылка YEET");
      show("");
      return;
    }
    resolving(true);
    invoke("drive", { op: "sync", data: {} })
      .then(() => invoke<LibraryItem[]>("library_items"))
      .then((list) => {
        if (!list.some((i) => i.id === id && i.managed && i.available))
          throw Error("Публикация удалена или недоступна");
        setItems(list);
        setFocus(id);
        show("publication");
      })
      .catch((e) => {
        say(String(e));
        show("");
      })
      .finally(() => resolving(false));
  }, [uri, v.session_ready, account.username, driveBusy]);
  useEffect(() => {
    const off = () => context(undefined);
    window.addEventListener("click", off);
    window.addEventListener("blur", off);
    return () => {
      window.removeEventListener("click", off);
      window.removeEventListener("blur", off);
    };
  }, []);
  useEffect(() => {
    if (page !== "Общий диск") filterFriend("");
  }, [page]);
  async function manage(op: string) {
    try {
      if (person)
        await invoke("account", { op, form: { username: person.username } });
      else if (op === "remove")
        await invoke("contact", { id: peer, name: null });
      show("");
      go("Главная");
    } catch (e) {
      say(String(e));
    }
  }
  const incoming = account.people.filter(
    (p) => p.relation === "incoming",
  ).length;
  useEffect(() => {
    if (account.signed && !account.username && !account.offline)
      show("account");
  }, [account.signed, account.username, account.offline]);
  const attempted = useRef(false);
  useEffect(() => {
    if (!v.id || !v.session_ready || !account.configured || attempted.current)
      return;
    attempted.current = true;
    if (!account.signed && !modal && !Object.keys(v.contacts).length)
      show("account");
  }, [v.id, v.session_ready, account.configured, account.signed]);
  async function send() {
    if (sending || !peer) return;
    setSending(true);
    const failed = [];
    for (const path of paths) {
      try {
        await invoke("send_file", { id: peer, path });
      } catch (e) {
        say(String(e));
        failed.push(path);
      }
    }
    file(failed);
    setSending(false);
    if (!failed.length) {
      show("");
      say("Добавлено в очередь");
      if (page !== "Чат") go("Передачи");
    }
  }
  function changeQueue(key: string, action: string) {
    invoke("queue_action", { key, action }).catch((e) => say(String(e)));
  }
  useEffect(() => {
    async function paste(e: ClipboardEvent) {
      if (
        (e.target instanceof HTMLTextAreaElement &&
          !e.clipboardData?.files.length) ||
        e.target instanceof HTMLInputElement ||
        !e.clipboardData ||
        (modal && modal !== "send")
      )
        return;
      const img = Array.from(e.clipboardData.files).find(
        (f) => f.type === "image/png",
      );
      const text = e.clipboardData.getData("text/plain");
      if (!img && !text) return;
      e.preventDefault();
      try {
        if ((img?.size || text.length) > 16777216) throw "Максимум 16 МБ";
        const data = img
          ? new Uint8Array(await img.arrayBuffer())
          : new TextEncoder().encode(text);
        file([
          await invoke<string>("clipboard_file", {
            png: !!img,
            bytes: Array.from(data),
          }),
        ]);
        show("send");
      } catch (e) {
        say(String(e));
      }
    }
    window.addEventListener("paste", paste);
    return () => window.removeEventListener("paste", paste);
  }, [modal]);
  const [choosing, choose] = useState(false);
  async function downloads(reset = false) {
    choose(true);
    try {
      const path = reset
        ? null
        : await open({
            title: "Куда сохранять полученные файлы",
            directory: true,
            multiple: false,
          });
      if (!reset && !path) return;
      await invoke("set_folder", { path });
      set(await invoke<View>("snapshot"));
      say("Папка загрузок сохранена");
    } catch (e) {
      say(String(e));
    } finally {
      choose(false);
    }
  }
  useEffect(() => {
    invoke("tray_preference", { enabled: tray }).catch((e) => say(String(e)));
  }, [tray]);
  const win = getCurrentWindow();
  const [track, listenTo] = useState<Track>();
  useEffect(() => {
    if (track && !items.some((x) => x.id === track.item.id && x.available))
      listenTo(undefined);
  }, [items, track]);
  const pinKey = "pins-" + v.id;
  const [pins, setPins] = useState<string[]>([]),
    [ranking, rank] = useState(false);
  useEffect(() => {
    setPins((localStorage.getItem(pinKey) || "").split(",").filter(Boolean));
  }, [pinKey]);
  const friends = Object.entries(v.contacts)
    .filter(([id]) => devices(account, id)[0] === id)
    .sort(([a], [b]) => Number(pins.includes(b)) - Number(pins.includes(a)));
  const isOnline = (id: string) =>
    devices(account, id).some((d) => v.online[d]);
  const profileName = account.name || nick;
  useEffect(() => {
    let alive = true;
    let busy = false,
      dirty = false;
    async function sync() {
      if (busy) {
        dirty = true;
        return;
      }
      busy = true;
      do {
        dirty = false;
        await Promise.all([
          invoke<View>("snapshot")
            .then((value) => {
              if (alive) set(value);
            })
            .catch((e) => say(String(e))),
          invoke<LibraryItem[]>("library_items")
            .then((value) => {
              if (alive) setItems(value);
            })
            .catch((e) => say(String(e))),
        ]);
      } while (alive && dirty);
      busy = false;
    }
    const updates = listen("yeet-changed", sync);
    updates.then(sync).catch((e) => {
      say(String(e));
      sync();
    });
    if (windows)
      invoke<boolean>("explorer_menu", { enabled: null })
        .then(setExplorer)
        .catch(() => {});
    const fromExplorer = async () => {
      const picked = await invoke<string[]>("take_files");
      if (alive && Array.isArray(picked) && picked.length) {
        select("");
        file((prev) => [...new Set([...prev, ...picked])]);
        show("send");
      }
    };
    const shell = listen("yeet-files", fromExplorer);
    shell.then(fromExplorer).catch((e) => say(String(e)));
    const unsub = getCurrentWebview().onDragDropEvent(({ payload: p }) => {
      const target = (pos: { x: number; y: number }) =>
        document
          .elementFromPoint(pos.x / devicePixelRatio, pos.y / devicePixelRatio)
          ?.closest<HTMLElement>("[data-peer]")?.dataset.peer || "";
      const id =
        p.type === "over" || p.type === "enter" ? target(p.position) : "";
      hoverId(id);
      highlight(!id && (p.type === "over" || p.type === "enter"));
      if (p.type === "drop") {
        const id = target(p.position);
        const chat =
          document.querySelector<HTMLElement>(".conversation")?.dataset.room;
        if (!document.querySelector(".dialog")) select(id || chat || "");
        else if (id) select(id);
        file(p.paths);
        show("send");
      }
    });
    return () => {
      alive = false;
      updates.then((fn) => fn());
      shell.then((fn) => fn());

      unsub.then((fn) => fn());
    };
  }, []);
  useEffect(() => {
    if (!msg) return;
    const t = setTimeout(() => say(""), 4200);
    return () => clearTimeout(t);
  }, [msg]);
  const asking = [...v.active].reverse().find((j) => j.status === "ask")?.token;
  useEffect(() => {
    if (asking != null) {
      go("Передачи");
      show("");
    }
  }, [asking]);
  async function pick(directory = false) {
    const p = await open({ multiple: !directory, directory });
    if (p) {
      file(Array.isArray(p) ? p : [p]);
      show("send");
    }
  }
  async function run(cmd: string, args: Record<string, unknown>) {
    try {
      await invoke(cmd, args);
      show("");
      {
        select(args.name ? String(args.id).split("@")[0] : "");
        if (paths.length && args.name) show("send");
      }
    } catch (e) {
      say(String(e));
    }
  }
  const copy = async () => {
    try {
      await navigator.clipboard.writeText(v.id);
      say("ID скопирован");
    } catch {
      say("Выделите ID и нажмите Ctrl+C");
    }
  };
  const rows = v.history.filter(
    (j) =>
      (scope === "Все" ||
        (scope === "Ошибки"
          ? j.status === "error"
          : scope === "Отправлено"
            ? !j.incoming
            : j.incoming)) &&
      [j.file, v.contacts[j.peer]]
        .join(" ")
        .toLowerCase()
        .includes(query.trim().toLowerCase()),
  );
  const total = (incoming: boolean) =>
    unit(
      v.history.reduce(
        (sum, j) =>
          sum + (j.status === "done" && j.incoming === incoming ? j.size : 0),
        0,
      ),
    );
  const openFolder = () =>
    invoke("open_downloads").catch((e) => say(String(e)));
  const foundFiles = find.trim()
    ? v.history
        .filter((j) => j.file.toLowerCase().includes(find.trim().toLowerCase()))
        .slice(0, 5)
    : [];
  const found = friends.filter(([_, n]) =>
    n.toLowerCase().includes(find.trim().toLowerCase()),
  );

  function showHistory(term: string) {
    requestedSearch.current = term;
    show("");
    if (page === "Передачи") {
      scopeTo("Все");
      filter(term);
      requestedSearch.current = "";
    } else go("Передачи");
  }
  function openChat(id: string) {
    select(id);
    enter(id);
    go("Чат");
    show("");
  }

  const onlineCount = friends.filter(([id]) => isOnline(id)).length;
  const match = (s: string) =>
    s.toLowerCase().includes(query.trim().toLowerCase());
  const searchField = (label: string) => (
    <label className="searchbox">
      <Search />
      <input
        placeholder={label}
        value={query}
        onChange={(e) => filter(e.target.value)}
      />
    </label>
  );
  const chips = (values: string[]) => (
    <div className="chips">
      {values.map((s) => (
        <button
          key={s}
          className={s === scope ? "chosen" : ""}
          onClick={() => scopeTo(s)}
        >
          {s}
        </button>
      ))}
    </div>
  );
  const [fileMenu, fileActions] = useState<{
    job: Job;
    x: number;
    y: number;
  }>();
  useEffect(() => {
    const off = () => fileActions(undefined);
    window.addEventListener("click", off);
    window.addEventListener("blur", off);
    window.addEventListener("keydown", off);
    return () => {
      window.removeEventListener("click", off);
      window.removeEventListener("blur", off);
      window.removeEventListener("keydown", off);
    };
  }, []);
  const recentMenu = (e: React.MouseEvent, job: Job) => {
    context(undefined);
    e.preventDefault();
    e.stopPropagation();
    fileActions({
      job,
      x: Math.min(innerWidth - 248, e.clientX),
      y: Math.min(innerHeight - 155, e.clientY),
    });
  };
  const friendMenu = (e: React.MouseEvent, id: string) => {
    fileActions(undefined);
    e.preventDefault();
    select(id);
    context({
      id,
      x: Math.min(innerWidth - 245, e.clientX),
      y: Math.max(0, Math.min(innerHeight - 410, e.clientY)),
    });
  };
  const drop = (
    <button
      className="drop"
      onClick={() => (friends.length ? pick() : show("add"))}
    >
      <Flight />
      <b>Отправить файлы</b>
      <span>Перетащите сюда или выберите файлы</span>
    </button>
  );
  return (
    <Pictures.Provider value={v.pictures}>
      <Player.Provider
        value={(t) => {
          show("");
          listenTo(t);
        }}
      >
        <div className={mac ? "app mac" : "app"} {...props}>
          <div className="wallpaper" />
          <Ribbons />
          <header data-tauri-drag-region>
            <div data-tauri-drag-region className="grow" />
            {update?.version && (
              <button className="update-pill" onClick={() => show("updates")}>
                <Download size={13} /> {update.version} ·{" "}
                {update.phase === "ready"
                  ? busyUpdate
                    ? "после передач"
                    : "Установить"
                  : update.total
                    ? Math.round((update.done / update.total) * 100) + "%"
                    : "Загрузка"}
              </button>
            )}
            <button aria-label="Свернуть" onClick={() => win.minimize()}>
              <Minus />
            </button>
            <button
              aria-label="Развернуть"
              onClick={() => win.toggleMaximize()}
            >
              <Square />
            </button>
            <button aria-label="Закрыть Yeet" onClick={() => win.close()}>
              <X />
            </button>
          </header>
          <aside inert={!!modal}>
            <div className="brand">
              <Mark />
              Yeet
            </div>
            {mac && update?.version && (
              <button onClick={() => show("updates")}>
                <Download />
                {update.version} ·{" "}
                {update.phase === "ready" ? "Обновить" : "Загрузка"}
              </button>
            )}
            {[
              "Главная",
              "Общий диск",
              "Активность",
              "Игры",
              "Передачи",
              "Друзья",
            ].map((s, i) => {
              const Icon = [
                House,
                HardDrive,
                Mailbox,
                Gamepad2,
                ArrowRightLeft,
                UserRoundPlus,
              ][i];
              return (
                <button
                  key={s}
                  className={page === s ? "chosen" : ""}
                  onClick={() => {
                    select("");
                    go(s);
                  }}
                >
                  <Icon />
                  {s}
                  {i === 4 && v.active.length > 0 && (
                    <span className="mini">{v.active.length}</span>
                  )}
                </button>
              );
            })}
            <h4>
              Друзья{" "}
              {incoming > 0 && (
                <button className="requests" onClick={() => show("add")}>
                  {incoming}
                </button>
              )}
              <button title="Добавить друга" onClick={() => show("add")}>
                <Plus />
              </button>
            </h4>
            <div className="friends">
              {friends.map(([id, n]) => (
                <button
                  key={id}
                  data-peer={id}
                  onContextMenu={(e) => friendMenu(e, id)}
                  className={
                    hover === id
                      ? "target"
                      : page === "Чат" && devices(account, id).includes(room)
                        ? "chosen"
                        : ""
                  }
                  onClick={() => {
                    select(id);
                    enter(id);
                    go("Чат");
                  }}
                >
                  <Avatar
                    id={
                      devices(account, id).find(
                        (d) => v.pictures[d] && v.online[d],
                      ) ||
                      devices(account, id).find((d) => v.pictures[d]) ||
                      id
                    }
                    name={n}
                  />
                  <b title={n}>{n.split(" · @")[0]}</b>
                  {pins.includes(id) && <Pin size={14} />}
                  {devices(account, id).some(
                    (d) =>
                      v.latest[d] != null &&
                      String(v.latest[d]) !== localStorage["seen-" + d],
                  ) && (
                    <span className="unread" title="Новое сообщение">
                      <Mailbox size={14} />
                    </span>
                  )}
                  <i
                    className={isOnline(id) ? "on" : "off"}
                    title={
                      isOnline(id)
                        ? "В сети"
                        : id in v.online
                          ? "Недоступен"
                          : "Проверяем…"
                    }
                  />
                </button>
              ))}
              {!friends.length && <small>Найдите друга по @username.</small>}
            </div>
            <button className="look" onClick={() => show("theme")}>
              <Palette />
              Оформление
            </button>
            <button
              className="profile"
              title="Настройки"
              onClick={() => show("settings")}
            >
              <Avatar name={profileName} id="0" />
              <b>{profileName}</b>
              <Settings />
            </button>
          </aside>
          <main inert={!!modal}>
            {page === "Чат" && v.contacts[room] ? (
              <Chat
                key={room}
                id={room}
                v={v}
                attach={() => {
                  select(room);
                  show("send");
                }}
              />
            ) : (
              <>
                <div className="title">
                  <h1>{page}</h1>
                  {page === "Главная" && searchField("Поиск файлов…")}
                  {page === "Друзья" && (
                    <button onClick={() => show("add")}>
                      <UserRoundPlus />
                      Добавить друга {incoming || ""}
                    </button>
                  )}
                  {page === "Передачи" && (
                    <button onClick={openFolder}>
                      <FolderOpen />
                      Папка загрузок
                    </button>
                  )}
                </div>
                {page === "Друзья" && (
                  <>
                    <div className="controls">
                      {chips(["Все", "В сети", "Не в сети"])}{" "}
                      {searchField("Поиск друзей…")}
                    </div>
                    {friends
                      .filter(
                        ([id, n]) =>
                          match(n) &&
                          (scope === "Все" ||
                            isOnline(id) === (scope === "В сети")),
                      )
                      .map(([id, n]) => (
                        <div
                          key={id}
                          className="row line buddy"
                          data-peer={id}
                          onContextMenu={(e) => friendMenu(e, id)}
                        >
                          <Avatar id={id} name={n} />
                          <div>
                            <b>{n}</b>
                            <small>
                              {isOnline(id) ? "● В сети" : "○ Не в сети"}
                            </small>
                          </div>
                          <button onClick={() => openChat(id)}>
                            <MessageCircle />
                            Чат
                          </button>
                          <button
                            title="Действия друга"
                            onClick={(e) => {
                              e.stopPropagation();
                              friendMenu(e, id);
                            }}
                          >
                            •••
                          </button>
                        </div>
                      ))}
                    {!friends.length && (
                      <small>Найдите друга по @username.</small>
                    )}
                  </>
                )}
                {page === "Активность" && (
                  <>
                    <div className="chips">
                      <button
                        className={!ranking ? "chosen" : ""}
                        onClick={() => rank(false)}
                      >
                        <Mailbox />
                        Лента новостей
                      </button>
                      <button
                        className={ranking ? "chosen" : ""}
                        onClick={() => rank(true)}
                      >
                        <Trophy />
                        Рейтинг друзей
                      </button>
                    </div>
                    {ranking ? (
                      <Leaders v={v} say={say} Avatar={Avatar} />
                    ) : (
                      <>
                        <div className="controls">
                          {chips(["Все события", "Публикации", "Друзья"])}
                          {searchField("Поиск событий…")}
                        </div>
                        <FriendsFeed
                          portrait={(r) => (
                            <Avatar id={r.device || ""} name={r.name} />
                          )}
                          items={items}
                          feed={{
                            ...feed,
                            rows: feed.rows.filter(
                              (r) =>
                                match(r.name + " " + (r.title || "")) &&
                                (scope === "Все" ||
                                  scope === "Все события" ||
                                  (r.kind === "friend") ===
                                    (scope === "Друзья")),
                            ),
                          }}
                          open={(row) => {
                            if (row.id) resolveLink(shareLink(row.id));
                            else if (row.device) {
                              select(row.device);
                              show("friend");
                            } else show("add");
                          }}
                        />
                      </>
                    )}
                  </>
                )}
                {page === "Передачи" && (
                  <>
                    <div className="summary">
                      {[
                        [
                          "Активные передачи",
                          v.active.length +
                            items.filter((x) => x.status === "loading").length,
                        ],
                        ["Получено", total(true)],
                        ["Отправлено", total(false)],
                      ].map(([label, val]) => (
                        <div key={label}>
                          <small>{label}</small>
                          <b>{val}</b>
                        </div>
                      ))}
                    </div>
                    <div className="controls">
                      {chips(["Все", "Получено", "Отправлено", "Ошибки"])}
                      {searchField("Поиск файлов…")}
                    </div>
                  </>
                )}
                {account.offline && (
                  <small>
                    Список друзей не обновляется. Сохранённые контакты доступны.
                  </small>
                )}
                {(page === "Общий диск" || page === "Передачи") && (
                  <>
                    {filterId && page === "Общий диск" && (
                      <button onClick={() => filterFriend("")}>
                        {v.contacts[filterId]} <X />
                      </button>
                    )}
                    {v.drive?.unavailable && (
                      <small>
                        Не удалось обновить каталог. Доступ к публикациям
                        проверим при подключении.
                      </small>
                    )}
                    <Disk
                      key={page}
                      inspect={(x) => {
                        setFocus(x.id);
                        show("publication");
                      }}
                      items={
                        filterId && page === "Общий диск"
                          ? items.filter((i) =>
                              devices(account, filterId).includes(i.author),
                            )
                          : page === "Передачи"
                            ? items.filter(
                                (i) =>
                                  scope !== "Отправлено" &&
                                  (scope !== "Ошибки" ||
                                    i.status === "error") &&
                                  match(
                                    i.name + " " + (v.contacts[i.author] || ""),
                                  ),
                              )
                            : items
                      }
                      link={resolveLink}
                      edit={(x) => {
                        editItem(x);
                        show("publish");
                      }}
                      downloads={page === "Передачи"}
                      friends={Object.fromEntries(friends)}
                      publish={() => {
                        editItem(undefined);
                        show(
                          account.username || friends.length
                            ? "publish"
                            : "add",
                        );
                      }}
                      say={say}
                      folder={v.folder}
                    />
                  </>
                )}
                {page === "Игры" && (
                  <Games
                    items={items}
                    friends={v.contacts}
                    signed={!!account.username}
                    say={say}
                    transfer={() => go("Передачи")}
                    edit={(i) => {
                      editItem(i);
                      show("publish");
                    }}
                  />
                )}
                {(page === "Передачи" || page === "Главная") && (
                  <>
                    {!!queue.length && (
                      <section className="queue">
                        <b>Очередь · {queue.length}</b>
                        {queue.map((item, index) => (
                          <div className="line" key={item.key}>
                            <div>
                              <b>
                                {basename(item.path)} → {v.contacts[item.id]}
                              </b>
                              <small>
                                {item.error ||
                                  (isOnline(item.id)
                                    ? "Подготовка…"
                                    : "Когда друг будет в сети")}
                              </small>
                            </div>
                            {item.error && (
                              <button
                                title="Повторить"
                                onClick={() => changeQueue(item.key, "retry")}
                              >
                                <Play />
                              </button>
                            )}
                            {index > 0 && (
                              <button
                                title="Переместить в начало"
                                onClick={() => changeQueue(item.key, "first")}
                              >
                                <ArrowUp />
                              </button>
                            )}
                            <button
                              title="Убрать"
                              onClick={() => changeQueue(item.key, "cancel")}
                            >
                              <X />
                            </button>
                          </div>
                        ))}
                      </section>
                    )}
                    {v.error && <p>{v.error}</p>}
                    {v.active
                      .filter(
                        (j) =>
                          page === "Главная" ||
                          (scope !== "Ошибки" &&
                            (scope === "Все" ||
                              j.incoming === (scope === "Получено")) &&
                            match(j.file + " " + (v.contacts[j.peer] || ""))),
                      )
                      .map((j) => (
                        <Active
                          key={j.token}
                          j={j}
                          name={v.contacts[j.peer] || short(j.peer)}
                        />
                      ))}
                    {page === "Передачи" && (
                      <button
                        className="probe"
                        onClick={() => show(friends.length ? "send" : "add")}
                      >
                        <Plus />
                        Отправить файл
                      </button>
                    )}
                    {page === "Главная" && (
                      <>
                        <small>
                          {v.active.length
                            ? "Активных передач: " + v.active.length
                            : "Нет активных передач"}{" "}
                          · Друзей в сети: {onlineCount}
                        </small>
                        <div className="hero">
                          {drop}
                          <button
                            onClick={() => {
                              editItem(undefined);
                              show(
                                account.username || friends.length
                                  ? "publish"
                                  : "add",
                              );
                            }}
                          >
                            <FolderOpen />
                            Поделиться папкой
                          </button>
                          <button onClick={() => show("add")}>
                            <UserRoundPlus />
                            Добавить друга
                          </button>
                        </div>
                        <div className="recent">
                          <h3>Недавние файлы</h3>
                          <button onClick={() => go("Передачи")}>
                            Вся история <ChevronRight />
                          </button>
                        </div>
                        {chips(["Все", "Получено", "Отправлено"])}
                      </>
                    )}
                    {(page === "Главная" ? rows.slice(0, 5) : rows).map((j) => (
                      <div
                        key={j.token}
                        className="row line"
                        onContextMenu={(e) => recentMenu(e, j)}
                      >
                        <span className="file">
                          <Kind file={j.file} />
                        </span>
                        <div>
                          <b title={j.file}>{j.file}</b>
                          <small>
                            {j.incoming ? "↓ " : "↑ "}
                            {v.contacts[j.peer] || short(j.peer)} ·{" "}
                            {unit(j.size)}
                            {j.finished
                              ? " · " +
                                new Date(j.finished * 1000).toLocaleString(
                                  "ru",
                                  {
                                    day: "numeric",
                                    month: "short",
                                    hour: "2-digit",
                                    minute: "2-digit",
                                  },
                                )
                              : ""}
                          </small>
                        </div>
                        <span className={j.status} title={j.message}>
                          {j.status === "done"
                            ? j.incoming
                              ? "Получено"
                              : "Доставлено"
                            : j.message}
                        </span>
                        <button
                          title="Действия с файлом"
                          onClick={(e) => recentMenu(e, j)}
                        >
                          •••
                        </button>
                      </div>
                    ))}
                    {!rows.length &&
                      !(
                        page === "Передачи" &&
                        items.some((i) => i.status && i.status !== "shared")
                      ) && (
                        <div className="empty">
                          <History />
                          {v.history.length
                            ? "Нет подходящих передач"
                            : "Здесь появятся завершённые передачи"}
                        </div>
                      )}

                    {page === "Главная" && (
                      <footer>
                        <span>
                          <ShieldCheck />
                          Шифрование
                        </span>
                        <span title="Объём за последние 50 операций">
                          <ArrowDownLeft />
                          {total(true)} <ArrowUpRight />
                          {total(false)}
                        </span>
                        <span title="Доступные друзья">
                          <i />
                          {friends.filter(([id]) => isOnline(id)).length} в сети
                        </span>
                      </footer>
                    )}
                  </>
                )}
              </>
            )}
          </main>
          {track && (
            <section
              className="player"
              key={track.item.id + ":" + track.entry.index}
            >
              <Preview {...track} player close={() => listenTo(undefined)} />
            </section>
          )}
          {modal && (
            <div
              className="shade"
              onMouseDown={(e) => {
                if (e.target === e.currentTarget) show("");
              }}
            >
              <section
                className={"dialog " + (category ? "preferences" : modal)}
                aria-label={category ? "Настройки" : undefined}
                role="dialog"
                aria-modal="true"
                onKeyDown={(e) => {
                  if (e.key === "Tab") {
                    const entries = Array.from(
                      e.currentTarget.querySelectorAll<HTMLElement>(
                        "button:not(:disabled),input:not(:disabled),select,textarea,summary,[tabindex='0']",
                      ),
                    ).filter((x) => x.getClientRects().length);
                    const last = entries.at(-1);
                    if (e.shiftKey && document.activeElement === entries[0]) {
                      e.preventDefault();
                      last?.focus();
                    }
                    if (!e.shiftKey && document.activeElement === last) {
                      e.preventDefault();
                      entries[0]?.focus();
                    }
                  }
                  if (e.key === "Escape") show("");
                }}
              >
                <button
                  autoFocus={!category}
                  aria-label="Закрыть"
                  className="close"
                  onClick={() => show("")}
                >
                  <X />
                </button>
                {category ? (
                  <>
                    <nav className="settings-nav">
                      <h2>Настройки</h2>
                      {preferences.map(([key, label, Icon]) => (
                        <button
                          key={key}
                          aria-current={key === modal ? "page" : undefined}
                          onClick={() => show(key)}
                        >
                          <Icon />
                          {label}
                        </button>
                      ))}
                    </nav>
                    <div className="settings-body" key={modal}>
                      <h2>{category[1]}</h2>
                      {modal === "settings" ? (
                        <>
                          <p>Поведение окна</p>
                          <label className="line choice">
                            <input
                              type="checkbox"
                              checked={tray}
                              onChange={(e) => {
                                setTray(e.target.checked);
                                localStorage.tray = e.target.checked
                                  ? "1"
                                  : "0";
                              }}
                            />
                            При закрытии сворачивать в трей
                          </label>

                          <small>
                            В трее YEET продолжит принимать сообщения и
                            передавать файлы.
                          </small>
                          <p>Быстрые действия</p>
                          <div className="shortcuts">
                            {[
                              ["Поиск", "K"],
                              ["Настройки", ","],
                              ["Вставить файл в чат", "V"],
                            ].map(([n, k]) => (
                              <div key={n}>
                                {n}
                                <kbd>
                                  {mac ? "⌘" : "Ctrl"} + {k}
                                </kbd>
                              </div>
                            ))}
                          </div>
                        </>
                      ) : modal === "identity" ? (
                        <>
                          <div className="line">
                            <Avatar id="0" name={nick} />
                            {portrait("0")}
                            {v.pictures["0"] && (
                              <button
                                title="Убрать аватар"
                                onClick={() =>
                                  invoke("change_avatar", { data: "" }).catch(
                                    (e) => say(String(e)),
                                  )
                                }
                              >
                                <Trash2 />
                              </button>
                            )}
                          </div>
                          <small>Фото увидят взаимно добавленные друзья.</small>
                          {!account.signed && (
                            <>
                              <p>Локальное имя</p>
                              <input
                                maxLength={24}
                                defaultValue={nick}
                                onChange={(e) => {
                                  rename(
                                    (localStorage.nick =
                                      e.target.value.trim() || "Мой профиль"),
                                  );
                                }}
                              />
                            </>
                          )}

                          <Accounts
                            user={account}
                            settings
                            close={() => show("")}
                            legacy={() => show("legacy")}
                          />
                        </>
                      ) : modal === "limits" ? (
                        <>
                          <p>Полученные файлы</p>
                          <code>{v.folder}</code>
                          <div className="line" style={{ margin: "12px 0" }}>
                            <button
                              className="primary"
                              disabled={choosing}
                              onClick={() => downloads()}
                            >
                              <FolderOpen />
                              Выбрать папку
                            </button>
                            <button
                              disabled={choosing}
                              onClick={() => downloads(true)}
                            >
                              По умолчанию
                            </button>
                          </div>
                          <small>
                            Только для новых передач. Для докачки выберите
                            прежнюю папку.
                          </small>
                          <p>Лимит загрузки, МБ/с · 0 без ограничений</p>
                          <input
                            type="number"
                            min={0}
                            max={10000}
                            value={downloadLimit || ""}
                            placeholder="Без ограничений"
                            onChange={(e) =>
                              setDownloadLimit(
                                Math.min(
                                  10000,
                                  Math.max(
                                    0,
                                    Math.floor(Number(e.target.value) || 0),
                                  ),
                                ),
                              )
                            }
                          />
                          <p>Лимит отдачи, МБ/с · 0 без ограничений</p>
                          <input
                            type="number"
                            min={0}
                            max={10000}
                            value={limit || ""}
                            placeholder="Без ограничений"
                            onChange={(e) =>
                              setLimit(
                                Math.min(
                                  10000,
                                  Math.max(
                                    0,
                                    Math.floor(Number(e.target.value) || 0),
                                  ),
                                ),
                              )
                            }
                          />
                        </>
                      ) : modal === "theme" ? (
                        picker
                      ) : modal === "sounds" ? (
                        <Sounds say={say} />
                      ) : modal === "privacy" ? (
                        <>
                          <p>Разрешения друзей</p>
                          <small>
                            Выберите друга, чтобы изменить доступ к файлам и
                            сообщениям.
                          </small>
                          {friends.map(([friend, n]) => (
                            <button
                              className="setting-row"
                              key={friend}
                              onClick={() => {
                                select(friend);
                                show("friend");
                              }}
                            >
                              <Avatar id={friend} name={n} />
                              {n}
                              <ChevronRight />
                            </button>
                          ))}
                          {!friends.length && (
                            <small>Пока нет добавленных друзей</small>
                          )}
                          {account.signed && (
                            <>
                              <p>Статистика</p>
                              <label className="line choice">
                                <input
                                  type="checkbox"
                                  checked={!!v.drive?.participate}
                                  onChange={(e) =>
                                    invoke("drive", {
                                      op: "participate",
                                      data: { enabled: e.target.checked },
                                    }).catch((e) => say(String(e)))
                                  }
                                />
                                Участвовать в рейтинге друзей
                              </label>
                              <small>
                                Друзья увидят объёмы завершённых передач без
                                названий файлов.
                              </small>
                            </>
                          )}
                        </>
                      ) : modal === "system" ? (
                        <>
                          <NetworkStatus v={v} say={say} />
                          <p>Интеграция с системой</p>
                          {windows && (
                            <label className="line choice">
                              <input
                                type="checkbox"
                                checked={explorer}
                                onChange={(e) =>
                                  invoke<boolean>("explorer_menu", {
                                    enabled: e.target.checked,
                                  })
                                    .then(setExplorer)
                                    .catch((e) => say(String(e)))
                                }
                              />
                              «Отправить через YEET» в Проводнике
                            </label>
                          )}
                          {windows && (
                            <>
                              <button
                                className="probe"
                                onClick={() =>
                                  invoke("firewall_settings").catch((e) =>
                                    say(String(e)),
                                  )
                                }
                              >
                                <ShieldCheck />
                                Разрешения брандмауэра Windows
                              </button>
                              <small>
                                Если Windows не показала запрос, проверьте
                                доступ Yeet для вашей частной сети.
                              </small>
                            </>
                          )}

                          <p>Ссылки YEET</p>
                          <small>
                            Ссылки yeet:// открываются установленным
                            приложением. Если переход не сработал, вставьте
                            ссылку в поиск на общем диске.
                          </small>
                        </>
                      ) : (
                        <>
                          <div className="about-brand">
                            <Mark />
                            <div>
                              <strong>YEET</strong>
                              <small>0.10.0</small>
                            </div>
                          </div>
                          <small>Установленная версия {installedVersion}</small>
                          <p>Обновления</p>
                          <UpdateInfo u={update} busy={busyUpdate} say={say} />
                          <small>
                            Проверяем при запуске и каждые четыре часа.
                            Установка только после вашего подтверждения.
                          </small>
                        </>
                      )}
                    </div>
                  </>
                ) : modal === "link" ? (
                  <>
                    <h2>Ссылка YEET</h2>
                    {!account.username ? (
                      <button onClick={() => show("account")}>
                        Войти для просмотра
                      </button>
                    ) : (
                      <p>Проверяем доступ…</p>
                    )}
                  </>
                ) : modal === "publication" ? (
                  opened ? (
                    <>
                      <h2>{opened.name}</h2>
                      <p>{opened.description}</p>
                      <small>
                        {unit(opened.size)} ·{" "}
                        {v.contacts[opened.author] || "Моя публикация"} ·
                        Источников в сети: {opened.sources}
                      </small>
                      {opened.game ? (
                        <button
                          className="primary"
                          onClick={() => {
                            show("");
                            go("Игры");
                          }}
                        >
                          <Gamepad2 />
                          Открыть в играх
                        </button>
                      ) : (
                        <>
                          {!opened.owned && opened.status !== "done" && (
                            <Contents
                              key={opened.id}
                              item={opened}
                              finish={() => {
                                show("");
                                go("Передачи");
                              }}
                            />
                          )}
                          <button
                            className="primary"
                            onClick={async () => {
                              try {
                                if (!opened.status)
                                  await invoke("library_action", {
                                    id: opened.id,
                                    action: "download",
                                    seed: false,
                                  });
                                show("");
                                go(opened.owned ? "Общий диск" : "Передачи");
                              } catch (e) {
                                say(String(e));
                              }
                            }}
                          >
                            {opened.status
                              ? "Открыть"
                              : opened.folder
                                ? "Всю папку в очередь"
                                : opened.sources
                                  ? "Скачать"
                                  : "В очередь"}
                          </button>
                        </>
                      )}
                    </>
                  ) : (
                    <p>Публикация недоступна</p>
                  )
                ) : modal === "friend" ? (
                  <>
                    <Avatar id={peer} name={v.contacts[peer] || ""} />
                    <h2>{v.contacts[peer]}</h2>
                    <small>{isOnline(peer) ? "В сети" : "Не в сети"}</small>
                    {["chat", "files"].map((k) => (
                      <label className="line" key={k}>
                        <input
                          type="checkbox"
                          checked={
                            !v.restrictions?.[
                              person
                                ? person.public_id
                                  ? "user:" + person.public_id
                                  : "@" + person.username
                                : peer
                            ]?.includes(k)
                          }
                          onChange={(e) =>
                            invoke("permission", {
                              id: peer,
                              kind: k,
                              allow: e.target.checked,
                            }).catch((e) => say(String(e)))
                          }
                        />
                        {k === "chat"
                          ? "Получать сообщения на этом устройстве"
                          : "Принимать файлы на этом устройстве"}
                      </label>
                    ))}
                    {person && (
                      <label className="line">
                        <input
                          type="checkbox"
                          checked={!v.drive?.denied?.includes(person.username)}
                          onChange={(e) =>
                            invoke("drive", {
                              op: "permission",
                              data: {
                                username: person.username,
                                allow: e.target.checked,
                              },
                            }).catch((e) => say(String(e)))
                          }
                        />
                        Доступ к моим публикациям в каталоге
                      </label>
                    )}
                    <button
                      onClick={() => {
                        filterFriend(peer);
                        go("Общий диск");
                        show("");
                      }}
                    >
                      Открыть публикации
                    </button>
                  </>
                ) : modal === "remove" || modal === "block" ? (
                  <>
                    <h2>
                      {modal === "remove"
                        ? "Удалить из друзей"
                        : "Заблокировать"}{" "}
                      {v.contacts[peer]}?
                    </h2>
                    <button className="primary" onClick={() => manage(modal)}>
                      Подтвердить
                    </button>
                  </>
                ) : modal === "publish" ? (
                  <Publish
                    account={account}
                    item={editing}
                    friends={friends}
                    say={say}
                    close={() => show("")}
                  />
                ) : modal === "search" ? (
                  <>
                    <h2>Быстрый поиск</h2>
                    <input
                      ref={(node) => {
                        if (node && document.activeElement !== node && !find)
                          node.focus();
                      }}
                      placeholder="Друг или файл"
                      value={find}
                      onChange={(e) => search(e.target.value)}
                      onKeyDown={(e) => {
                        if (e.key === "Enter") {
                          if (found.length) openChat(found[0][0]);
                          else showHistory(find);
                        }
                      }}
                    />
                    {found.map(([id, n]) => (
                      <button
                        className="result"
                        key={id}
                        onClick={() => openChat(id)}
                      >
                        <Avatar
                          id={
                            devices(account, id).find(
                              (d) => v.pictures[d] && v.online[d],
                            ) ||
                            devices(account, id).find((d) => v.pictures[d]) ||
                            id
                          }
                          name={n}
                        />
                        <b title={n}>{n.split(" · @")[0]}</b>
                        <ChevronRight />
                      </button>
                    ))}
                    {foundFiles.map((j) => (
                      <button
                        key={j.token}
                        className="result"
                        onClick={() => showHistory(j.file)}
                      >
                        <Kind file={j.file} />
                        <b>{j.file}</b>
                        <small>{unit(j.size)}</small>
                      </button>
                    ))}
                    <button
                      className="result"
                      onClick={() => showHistory(find)}
                    >
                      <Files />
                      Поиск в истории
                    </button>
                    <button className="result" onClick={() => show("add")}>
                      <UserRoundPlus />
                      Добавить друга
                    </button>
                  </>
                ) : modal === "add" || modal === "account" ? (
                  <Accounts
                    key={modal}
                    user={account}
                    settings={modal === "account"}
                    close={() => {
                      show(paths.length ? "send" : "");
                    }}
                    legacy={() => show("legacy")}
                  />
                ) : modal === "legacy" ? (
                  <form
                    onSubmit={(e) => {
                      e.preventDefault();
                      const d = new FormData(e.currentTarget);
                      run("contact", {
                        id: String(d.get("id")).trim(),
                        name: String(d.get("name")).trim(),
                      });
                    }}
                  >
                    <h2>Добавить друга</h2>
                    <p>Ваш ID устройства</p>
                    <div className="line">
                      <code>{v.id || v.error || "Подключение…"}</code>
                      <button
                        type="button"
                        disabled={!v.id}
                        title="Скопировать ID"
                        onClick={copy}
                      >
                        <Copy />
                      </button>
                    </div>
                    <div className="line codes">
                      {[v.code, v.lan].map((code, i) => (
                        <button
                          type="button"
                          key={i}
                          disabled={!code}
                          onClick={async () => {
                            try {
                              await navigator.clipboard.writeText(code);
                              say("Код скопирован");
                            } catch {
                              say("Выделите код вручную");
                            }
                          }}
                        >
                          {i ? <Wifi /> : <Copy />}
                          {i ? "Код Wi-Fi" : "Код связи"}
                        </button>
                      ))}
                    </div>
                    <details>
                      <summary>Как подключить другое устройство?</summary>
                      <p>
                        Обменяйтесь кодами и вставьте код друга вместо ID. Код
                        Wi-Fi содержит локальный адрес и работает в одной сети.
                        Для интернета используйте код связи.
                      </p>
                      {v.code && <code>{v.code}</code>}
                      {v.lan && <code>{v.lan}</code>}
                    </details>
                    <small>
                      Сверьте ID и добавьте друг друга на обоих устройствах.
                    </small>
                    <input
                      required
                      name="name"
                      maxLength={24}
                      placeholder="Имя друга"
                    />
                    <input
                      required
                      name="id"
                      placeholder="ID или код связи друга"
                    />
                    <button className="primary" disabled={!v.id}>
                      Добавить или обновить
                    </button>
                  </form>
                ) : (
                  <>
                    <h2>Отправить файл</h2>
                    <select
                      value={peer}
                      onChange={(e) => select(e.target.value)}
                    >
                      <option value="">Выберите друга</option>
                      {friends.map(([id, n]) => (
                        <option key={id} value={id}>
                          {n}
                        </option>
                      ))}
                    </select>
                    {peer && (
                      <>
                        <div className="line">
                          <Avatar name={v.contacts[peer] || "?"} id={peer} />
                          <small>
                            {isOnline(peer)
                              ? "В сети"
                              : "Отправим, когда друг появится в сети"}
                          </small>
                        </div>
                        <details>
                          <summary>Дополнительно</summary>
                          <button
                            className="probe"
                            disabled={test === "Измеряем…"}
                            onClick={measure}
                          >
                            Проверить связь
                          </button>
                          {test && <p>{test}</p>}
                          {account.people.some((p) =>
                            p.devices.includes(peer),
                          ) ? (
                            <button onClick={() => show("add")}>
                              Управление друзьями
                            </button>
                          ) : (
                            <button
                              onClick={() =>
                                run("contact", { id: peer, name: null })
                              }
                            >
                              <Trash2 />
                              Удалить друга
                            </button>
                          )}
                        </details>
                      </>
                    )}
                    {!friends.length ? (
                      <button className="primary" onClick={() => show("add")}>
                        <Plus />
                        Добавить друга
                      </button>
                    ) : (
                      <>
                        <div className="line">
                          <button className="pick" onClick={() => pick()}>
                            Файлы
                          </button>
                          <button className="pick" onClick={() => pick(true)}>
                            <FolderOpen />
                            Папка ZIP
                          </button>
                        </div>
                        {paths.length ? (
                          <div className="pending">
                            {paths.map((p) => (
                              <small key={p} title={p}>
                                {basename(p)}
                              </small>
                            ))}
                          </div>
                        ) : (
                          <small>
                            {mac ? "⌘V" : "Ctrl+V"} — вставить скриншот или
                            текст
                          </small>
                        )}
                        <button
                          className="primary submit"
                          disabled={!peer || !paths.length || sending}
                          onClick={send}
                        >
                          {sending
                            ? "Подготовка…"
                            : peer && !isOnline(peer)
                              ? "В очередь"
                              : "Отправить"}
                          {paths.length > 1 ? " · " + paths.length : ""}
                        </button>
                      </>
                    )}
                  </>
                )}
              </section>
            </div>
          )}
          {fileMenu && (
            <div
              className="friend-menu"
              style={{ left: fileMenu.x, top: fileMenu.y }}
            >
              <button
                onClick={() =>
                  navigator.clipboard
                    .writeText(fileMenu.job.file)
                    .catch(() => say("Не удалось скопировать"))
                }
              >
                <Copy />
                Скопировать имя
              </button>
              {fileMenu.job.incoming && fileMenu.job.status === "done" && (
                <button
                  onClick={() =>
                    invoke("received_file", {
                      token: fileMenu.job.token,
                      mode: "folder",
                    }).catch((e) => say(String(e)))
                  }
                >
                  <FolderOpen />
                  Открыть папку
                </button>
              )}
              {v.contacts[fileMenu.job.peer] && (
                <button
                  onClick={() =>
                    openChat(
                      devices(account, fileMenu.job.peer)[0] ||
                        fileMenu.job.peer,
                    )
                  }
                >
                  <MessageCircle />
                  Открыть чат
                </button>
              )}
            </div>
          )}
          {menu && (
            <div
              className="friend-menu"
              style={{ left: menu.x, top: menu.y }}
              onContextMenu={(e) => e.preventDefault()}
            >
              <button
                onClick={() => {
                  enter(menu.id);
                  go("Чат");
                }}
              >
                <MessageCircle />
                Открыть чат
              </button>
              <button
                onClick={() => {
                  const ids = pins.includes(menu.id)
                    ? pins.filter((x) => x !== menu.id)
                    : [menu.id, ...pins];
                  localStorage.setItem(pinKey, ids.join(","));
                  setPins(ids);
                }}
              >
                <Pin />
                {pins.includes(menu.id) ? "Открепить" : "Закрепить"}
              </button>
              <button onClick={() => pick()}>
                <FileUp />
                Отправить файл
              </button>
              <button
                onClick={() => {
                  filterFriend(menu.id);
                  go("Общий диск");
                }}
              >
                <HardDrive />
                Публикации
              </button>
              <button onClick={() => show("friend")}>
                <UserRound />
                Профиль
              </button>
              <button onClick={() => show("friend")}>
                <Shield />
                Разрешения
              </button>
              <button onClick={() => show("remove")}>
                <Trash2 />
                Удалить из друзей
              </button>
              {person && (
                <button onClick={() => show("block")}>
                  <Ban />
                  Заблокировать
                </button>
              )}
            </div>
          )}
          {drag && <div className="shade drag">Отпустите файл</div>}
          {msg ? (
            <div className="toast">{msg}</div>
          ) : (
            seedOffer &&
            !modal && (
              <div className="toast line">
                <span>Скачано · {seedOffer.name.slice(0, 35)}</span>
                <button
                  onClick={() => {
                    invoke("library_action", {
                      id: seedOffer.id,
                      action: "seed",
                      seed: true,
                    }).catch((e) => say(String(e)));
                    offerSeed(undefined);
                  }}
                >
                  Стать источником
                </button>
                <button
                  title="Не раздавать"
                  onClick={() => offerSeed(undefined)}
                >
                  <X />
                </button>
              </div>
            )
          )}
        </div>
      </Player.Provider>
    </Pictures.Provider>
  );
}
createRoot(document.getElementById("root")!).render(
  getCurrentWindow().label === "mini" ? <Mini /> : <App />,
);
