import { createRoot } from "react-dom/client";
import { useEffect, useState, createContext, useContext, useRef } from "react";
import { invoke } from "@tauri-apps/api/core";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { open } from "@tauri-apps/plugin-dialog";
import {
  House,
  ArrowUpFromLine,
  ArrowDownToLine,
  History,
  Settings,
  Plus,
  Copy,
  FileArchive,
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
  FileText,
  Image as ImageIcon,
  Music2,
  Film,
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
import { useAppearance, Ribbons, Flight } from "./Appearance";
const mac = /Mac/.test(navigator.platform);
function Kind({ file }: { file: string }) {
  const ext = file.split(".").pop()?.toLowerCase() || "";
  const Icon = /^(png|jpe?g|gif|webp|heic)$/.test(ext)
    ? ImageIcon
    : /^(mp4|mov|mkv|avi)$/.test(ext)
      ? Film
      : /^(mp3|wav|flac|ogg)$/.test(ext)
        ? Music2
        : /^(zip|rar|7z|tar|gz)$/.test(ext)
          ? FileArchive
          : FileText;
  return <Icon />;
}

type Job = {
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
type View = {
  code: string;
  lan: string;
  pictures: Record<string, string>;
  latest: Record<string, number>;
  online: Record<string, boolean>;
  id: string;
  error: string;
  folder: string;
  contacts: Record<string, string>;
  active: Job | null;
  history: Job[];
};
const colors = ["#caff33", "#6edcff", "#b799ff", "#ff9970", "#ff82bd"];
const unit = (n: number) => {
  let i = 0;
  while (n >= 1024 && i < 4) {
    i++;
    n /= 1024;
  }
  return (
    Number(n.toFixed(1)).toLocaleString("ru") +
    " " +
    ["Б", "КБ", "МБ", "ГБ", "ТБ"][i]
  );
};
const rate = (n: number) => (n ? unit(n) + "/с" : "—");
const short = (s: string) => s.slice(0, 7) + "…" + s.slice(-5);
const labels: Record<string, string> = {
  packing: "Упаковка папки…",
  ask: "Входящий файл",
  wait: "Ждём подтверждения",
  connect: "Подключение",
  paused: "На паузе",
  transfer: "Передача",
};
function Mark() {
  return (
    <svg viewBox="0 0 64 40" width="54" fill="currentColor">
      <path d="M17 2H45L63 20 45 38H17L29 26 0 23 38 20 6 15 29 13Z" />
    </svg>
  );
}
const basename = (p: string) => p.split(/[\\/]/).pop();
type Pending = { id: string; path: string; key: string };
function Portrait({ id, refresh }: { id: string; refresh: () => void }) {
  return (
    <label className="portrait">
      Выбрать аватар для друзей
      <input
        hidden
        type="file"
        accept="image/png,image/jpeg,image/webp"
        onChange={async (e) => {
          const f = e.target.files?.[0];
          if (!f) return;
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
type Message = { key: number; mine: boolean; time: number; text: string };
function Chat({ id, v, attach }: { id: string; v: View; attach: () => void }) {
  const [rows, setRows] = useState<Message[]>([]),
    [text, edit] = useState(sessionStorage["draft-" + id] || ""),
    [busy, setBusy] = useState(false),
    [error, fail] = useState("");
  const box = useRef<HTMLDivElement>(null);
  const version = v.latest[id];
  useEffect(() => {
    let live = true;
    invoke<Message[]>("messages", { id })
      .then((m) => {
        if (live) {
          setRows(m);
          localStorage["seen-" + id] = String(version);
        }
      })
      .catch(() => fail("Не удалось открыть историю"));
    return () => {
      live = false;
    };
  }, [id, version]);
  useEffect(() => {
    if (box.current) box.current.scrollTop = box.current.scrollHeight;
  }, [rows]);
  async function submit() {
    if (!text.trim() || busy) return;
    setBusy(true);
    fail("");
    try {
      await invoke("chat", { id, text: text.trim() });
      sessionStorage.removeItem("draft-" + id);
      edit("");
    } catch (e) {
      fail(String(e));
    } finally {
      setBusy(false);
    }
  }
  return (
    <section className="conversation">
      <div className="line">
        <Avatar name={v.contacts[id]} id={id} />
        <div>
          <h2>{v.contacts[id]}</h2>
          <small>{v.online[id] ? "В сети" : "Связь не подтверждена"}</small>
        </div>
        <button onClick={attach}>
          <FolderOpen />
          Отправить файл
        </button>
      </div>
      <div className="bubbles" ref={box}>
        {!rows.length && (
          <p>
            Начните разговор с {v.contacts[id]}. Для доставки оба должны быть в
            сети.
          </p>
        )}
        {rows.map((m) => (
          <div key={m.key} className={m.mine ? "bubble mine" : "bubble"}>
            {m.text}
            <small>
              {new Date(m.time * 1000).toLocaleString("ru", {
                day: "numeric",
                month: "short",
                hour: "2-digit",
                minute: "2-digit",
              })}
              {m.mine ? " · Доставлено" : ""}
            </small>
          </div>
        ))}
      </div>
      {error && <small className="error">{error}</small>}
      <div className="line">
        <textarea
          autoFocus
          maxLength={2000}
          readOnly={busy}
          placeholder="Сообщение…   Shift + Enter для новой строки"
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
          disabled={busy || !text.trim()}
          onClick={submit}
        >
          {busy ? "Отправка…" : "Отправить"}
        </button>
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
          if (live && data) setPic("data:image/jpeg;base64," + data);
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
          <small>
            {j.status === "transfer"
              ? j.incoming
                ? "Получение"
                : "Отправка"
              : labels[j.status]}
          </small>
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
                      {rate(j.speed)}
                      <small>
                        {j.speed
                          ? Math.ceil((j.size - j.done) / j.speed) + " с"
                          : "—"}
                      </small>
                    </div>
                  </>
                ) : (
                  <span className="spin" />
                )}
                <div className="grow" />
                {progress && !j.incoming && (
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
            Статистика · {j.route || "…"} <ChevronDown />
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
    active: null,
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
  const [room, enter] = useState("");
  const [page, go] = useState("Панель"),
    [peer, select] = useState(""),
    [modal, show] = useState(""),
    [msg, say] = useState(""),
    [paths, file] = useState<string[]>([]),
    [queue, enqueue] = useState<Pending[]>([]),
    [hover, hoverId] = useState(""),
    [limit, setLimit] = useState(Number(localStorage.limit || 0)),
    [test, result] = useState(""),
    [, refresh] = useState(0),
    [drag, highlight] = useState(false);
  const requestedSearch = useRef("");
  const { props, picker } = useAppearance();
  const [query, filter] = useState(""),
    [scope, scopeTo] = useState("Все"),
    [find, search] = useState("");
  useEffect(() => {
    filter(requestedSearch.current);
    requestedSearch.current = "";
    scopeTo("Все");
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
    invoke("set_limit", { mb: limit }).catch((e) => say(String(e)));
  }, [limit]);
  useEffect(() => {
    result("");
  }, [peer]);
  async function measure() {
    result("Измеряем…");
    try {
      const [ping, up, down, route] = await invoke<
        [number, number, number, string]
      >("speed_test", { id: peer });
      result(
        route +
          " · " +
          ping.toFixed(0) +
          " мс · ↑ " +
          rate(up) +
          " · ↓ " +
          rate(down),
      );
    } catch (e) {
      result(String(e));
    }
  }
  function send() {
    enqueue((q) => [
      ...q,
      ...paths.map((path) => ({ id: peer, path, key: crypto.randomUUID() })),
    ]);
    file([]);
    show("");
    go("Панель");
  }
  useEffect(() => {
    const next = queue[0];
    if (!next || v.active || !v.id) return;
    let live = true;
    const timer = setTimeout(async () => {
      try {
        await invoke("send_file", { id: next.id, path: next.path });
      } catch (e) {
        if (String(e).includes("Уже идёт")) {
          set(await invoke<View>("snapshot"));
          enqueue((q) => [...q]);
          return;
        }
        say(String(e));
      }
      enqueue((q) => q.filter((i) => i.key !== next.key));
      if (live) set(await invoke<View>("snapshot"));
    }, 80);
    return () => {
      live = false;
      clearTimeout(timer);
    };
  }, [queue, v.active, v.id, v.history.length]);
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
  const win = getCurrentWindow();
  const friends = Object.entries(v.contacts);
  useEffect(() => {
    let alive = true;
    async function sync() {
      try {
        const next = await invoke<View>("snapshot");
        if (alive) set(next);
      } catch (e) {
        say(String(e));
      } finally {
        if (alive) setTimeout(sync, 350);
      }
    }
    sync();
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
        if (id) select(id);
        else if (
          !document.querySelector(".dialog") &&
          !document.querySelector(".conversation")
        )
          select("");
        file(p.paths);
        show("send");
      }
    });
    return () => {
      alive = false;
      unsub.then((fn) => fn());
    };
  }, []);
  useEffect(() => {
    if (!msg) return;
    const t = setTimeout(() => say(""), 4200);
    return () => clearTimeout(t);
  }, [msg]);
  useEffect(() => {
    if (v.active?.status === "ask") {
      go("Панель");
      show("");
    }
  }, [v.active?.token]);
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
      page === "Панель" ||
      ((page !== "Полученные" || j.incoming) &&
        (scope === "Все" ||
          (scope === "Ошибки"
            ? j.status === "error"
            : scope === "Отправлено"
              ? !j.incoming
              : j.incoming)) &&
        [j.file, v.contacts[j.peer]]
          .join(" ")
          .toLowerCase()
          .includes(query.trim().toLowerCase())),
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
    if (page === "История") {
      scopeTo("Все");
      filter(term);
      requestedSearch.current = "";
    } else go("История");
  }
  function openChat(id: string) {
    select(id);
    enter(id);
    go("Чат");
    show("");
  }

  const add = (
    <button className="primary" onClick={() => show("add")}>
      <Plus />
      Добавить друга
    </button>
  );
  const drop = (
    <button
      className="drop"
      onClick={() => (friends.length ? pick() : show("add"))}
    >
      <Flight />
      <b>Перетащите файлы или папку</b>
      <span>
        или <em>выберите</em> на компьютере
      </span>
    </button>
  );
  return (
    <Pictures.Provider value={v.pictures}>
      <div className={mac ? "app mac" : "app"} {...props}>
        <Ribbons />
        <header data-tauri-drag-region>
          <div data-tauri-drag-region className="grow" />
          <button aria-label="Свернуть" onClick={() => win.minimize()}>
            <Minus />
          </button>
          <button aria-label="Развернуть" onClick={() => win.toggleMaximize()}>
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
          <button
            className="lookup"
            onClick={() => {
              search("");
              show("search");
            }}
          >
            <Search />
            Поиск <kbd>{mac ? "⌘ K" : "Ctrl K"}</kbd>
          </button>
          {["Панель", "Отправить", "Полученные", "История"].map((s, i) => {
            const Icon = [House, ArrowUpFromLine, ArrowDownToLine, History][i];
            return (
              <button
                key={s}
                className={page === s ? "chosen" : ""}
                onClick={() => {
                  select("");
                  i === 1 ? show(friends.length ? "send" : "add") : go(s);
                }}
              >
                <Icon />
                {s}
                {i === 0 && v.active && page !== "Панель" && (
                  <span className="mini">
                    {v.active.size
                      ? Math.floor((v.active.done * 100) / v.active.size) + "%"
                      : "…"}
                  </span>
                )}
              </button>
            );
          })}
          <h4>
            Друзья{" "}
            <button title="Добавить друга" onClick={() => show("add")}>
              <Plus />
            </button>
          </h4>
          <div className="friends">
            {friends.map(([id, n]) => (
              <button
                key={id}
                data-peer={id}
                className={
                  hover === id
                    ? "target"
                    : page === "Чат" && room === id
                      ? "chosen"
                      : ""
                }
                onClick={() => {
                  select(id);
                  enter(id);
                  go("Чат");
                }}
              >
                <Avatar id={id} name={n} />
                <b>{n}</b>
                {v.latest[id] != null &&
                  String(v.latest[id]) !== localStorage["seen-" + id] && (
                    <span className="unread" title="Новое сообщение">
                      ✉
                    </span>
                  )}
                <i
                  className={v.online[id] ? "on" : "off"}
                  title={
                    v.online[id]
                      ? "В сети"
                      : id in v.online
                        ? "Недоступен"
                        : "Проверяем…"
                  }
                />
              </button>
            ))}
            {!friends.length && (
              <small>Добавьте друга по ID, чтобы отправить файл.</small>
            )}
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
            <Avatar name={nick} id="0" />
            <b>{nick}</b>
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
                <h1>{page === "Панель" ? "Передачи" : page}</h1>
                <div className="line">
                  <button
                    className="folder-btn"
                    onClick={openFolder}
                    title="Открыть папку загрузок"
                  >
                    <FolderOpen />
                  </button>
                  <button onClick={() => show("add")}>
                    <Copy />
                    Мой ID
                  </button>
                </div>
              </div>
              {page !== "Панель" && (
                <>
                  <div className="line history-tools">
                    <label className="searchbox">
                      <Search />
                      <input
                        placeholder="Имя файла или друга"
                        value={query}
                        onChange={(e) => filter(e.target.value)}
                      />
                    </label>
                    <select
                      aria-label="Фильтр истории"
                      value={scope}
                      onChange={(e) => scopeTo(e.target.value)}
                    >
                      {(page === "Полученные"
                        ? ["Все", "Ошибки"]
                        : ["Все", "Получено", "Отправлено", "Ошибки"]
                      ).map((t) => (
                        <option key={t}>{t}</option>
                      ))}
                    </select>
                  </div>
                  {page === "История" && (
                    <small>
                      За последние {v.history.length} операций · Получено{" "}
                      {total(true)} · Отправлено {total(false)}
                    </small>
                  )}
                </>
              )}
              {!!queue.length && (
                <section className="queue">
                  <b>Очередь · {queue.length}</b>
                  {queue.map((item, index) => (
                    <div className="line" key={item.key}>
                      <b>
                        {basename(item.path)} → {v.contacts[item.id]}
                      </b>
                      {index > 0 && (
                        <button
                          title="Переместить вверх"
                          onClick={() =>
                            enqueue((q) => {
                              const next = [...q];
                              [next[index], next[index - 1]] = [
                                next[index - 1],
                                next[index],
                              ];
                              return next;
                            })
                          }
                        >
                          <ArrowUp />
                        </button>
                      )}
                      <button
                        title="Убрать"
                        onClick={() =>
                          enqueue((q) => q.filter((x) => x.key !== item.key))
                        }
                      >
                        <X />
                      </button>
                    </div>
                  ))}
                </section>
              )}
              {v.error && <p>{v.error}</p>}
              {page === "Панель" && (
                <>
                  {v.active ? (
                    <Active
                      key={v.active.token}
                      j={v.active}
                      name={v.contacts[v.active.peer] || short(v.active.peer)}
                    />
                  ) : !friends.length ? (
                    <section className="welcome">
                      <div>
                        <ShieldCheck />
                        <h2>С кем делимся?</h2>
                        <p>
                          Обменяйтесь ID и добавьте друг друга.
                          <br />
                          Каждый файл принимаете вручную.
                        </p>
                        {add}
                      </div>
                      <div className="art">
                        <Flight />
                      </div>
                    </section>
                  ) : (
                    drop
                  )}
                  <div className="recent">
                    <h3>Недавние</h3>
                    <button onClick={() => go("История")}>
                      Вся история <ChevronRight />
                    </button>
                  </div>
                </>
              )}
              {rows.slice(0, page === "Панель" ? 3 : 50).map((j) => (
                <div key={j.token} className="row line">
                  <span className="file">
                    <Kind file={j.file} />
                  </span>
                  <div>
                    <b title={j.file}>{j.file}</b>
                    <small>
                      {j.incoming ? "↓ " : "↑ "}
                      {v.contacts[j.peer] || short(j.peer)} · {unit(j.size)}
                      {j.finished
                        ? " · " +
                          new Date(j.finished * 1000).toLocaleString("ru", {
                            day: "numeric",
                            month: "short",
                            hour: "2-digit",
                            minute: "2-digit",
                          })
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
                  {j.status === "done" && <Check />}
                </div>
              ))}
              {!rows.length && (
                <div className="empty">
                  <History />
                  {v.history.length
                    ? "Нет подходящих передач"
                    : "Здесь появятся завершённые передачи"}
                </div>
              )}
              {page === "Панель" && v.active && drop}
              {page === "Панель" && (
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
                    {friends.filter(([id]) => v.online[id]).length} в сети
                  </span>
                </footer>
              )}
              {page === "Полученные" && (
                <p>
                  <FolderOpen /> {v.folder}
                </p>
              )}
            </>
          )}
        </main>
        {modal && (
          <div
            className="shade"
            onMouseDown={(e) => {
              if (e.target === e.currentTarget) show("");
            }}
          >
            <section
              className={"dialog " + modal}
              role="dialog"
              aria-modal="true"
              onKeyDown={(e) => {
                if (e.key === "Escape") show("");
              }}
            >
              <button
                autoFocus
                aria-label="Закрыть"
                className="close"
                onClick={() => show("")}
              >
                <X />
              </button>
              {modal === "theme" ? (
                picker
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
                      <Avatar id={id} name={n} />
                      <b>{n}</b>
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
                  <button className="result" onClick={() => showHistory(find)}>
                    <Files />
                    Поиск в истории
                  </button>
                  <button className="result" onClick={() => show("add")}>
                    <UserRoundPlus />
                    Добавить друга
                  </button>
                </>
              ) : modal === "add" ? (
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
              ) : modal === "settings" ? (
                <>
                  <h2>Настройки</h2>
                  <div className="line">
                    <Avatar id="0" name={nick} />
                    {portrait("0")}
                    {v.pictures["0"] && (
                      <button
                        title="Убрать аватар"
                        onClick={() => invoke("change_avatar", { data: "" })}
                      >
                        <Trash2 />
                      </button>
                    )}
                  </div>
                  <small>Фото увидят взаимно добавленные друзья.</small>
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
                          Math.max(0, Math.floor(Number(e.target.value) || 0)),
                        ),
                      )
                    }
                  />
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
                  <button className="probe" onClick={() => show("theme")}>
                    <Palette />
                    Оформление и анимации
                  </button>{" "}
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
                    <button disabled={choosing} onClick={() => downloads(true)}>
                      По умолчанию
                    </button>
                  </div>
                  <small>
                    Только для новых передач. Для докачки выберите прежнюю
                    папку.
                  </small>
                </>
              ) : (
                <>
                  <h2>Отправить файл</h2>
                  <select value={peer} onChange={(e) => select(e.target.value)}>
                    <option value="">Выберите друга</option>
                    {friends.map(([id, n]) => (
                      <option key={id} value={id}>
                        {n} · {short(id)}
                      </option>
                    ))}
                  </select>
                  {peer && (
                    <>
                      <div className="line">
                        <Avatar name={v.contacts[peer] || "?"} id={peer} />
                        <small>Аватар друга обновляется автоматически</small>
                      </div>
                      <button
                        className="probe"
                        disabled={test === "Измеряем…"}
                        onClick={measure}
                      >
                        Тест соединения · 4 МБ
                      </button>
                      {test && <p>{test}</p>}
                      <details>
                        <summary>Проверить ID</summary>
                        <code>{peer}</code>
                        <button
                          onClick={() =>
                            run("contact", { id: peer, name: null })
                          }
                        >
                          <Trash2 />
                          Удалить друга
                        </button>
                      </details>
                    </>
                  )}
                  {!friends.length ? (
                    add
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
                          {mac ? "⌘V" : "Ctrl+V"} — вставить скриншот или текст
                        </small>
                      )}
                      <button
                        className="primary submit"
                        disabled={!peer || !paths.length}
                        onClick={send}
                      >
                        {v.active || queue.length ? "В очередь" : "Отправить"}
                        {paths.length > 1 ? " · " + paths.length : ""}
                      </button>
                    </>
                  )}
                </>
              )}
            </section>
          </div>
        )}
        {drag && <div className="shade drag">Отпустите файл</div>}
        {msg && <div className="toast">{msg}</div>}
      </div>
    </Pictures.Provider>
  );
}
createRoot(document.getElementById("root")!).render(<App />);
