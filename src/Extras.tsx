import { version } from "../package.json";
import { useEffect, useState, useRef } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import {
  Eye,
  RefreshCw,
  ArrowDown,
  ArrowUp,
  Pause,
  Play,
  X,
  FolderOpen,
  File,
  Volume2,
  Upload,
  ChevronRight,
} from "lucide-react";
import { unit, Kind } from "./FileInfo";
import { useAppearance } from "./Appearance";
import type { LibraryItem } from "./Library";
import type { Job, View } from "./main";

const sounds = {
  message: "Новое сообщение",
  incoming: "Входящий файл",
  download: "Начало скачивания",
  received: "Загрузка завершена",
  sent: "Отправка завершена",
  error: "Ошибка передачи",
  request: "Заявка в друзья",
  update: "Обновление готово",
};
type EventName = keyof typeof sounds;
let ctx: AudioContext | undefined;
export function readURL(f: File) {
  return new Promise<string>((ok, no) => {
    const reader = new FileReader();
    reader.onload = () => ok(String(reader.result));
    reader.onerror = no;
    reader.readAsDataURL(f);
  });
}
export async function play(k: EventName) {
  const mode = localStorage["sound-" + k],
    volume = Number(localStorage.volume ?? 0.35);
  if (mode === "off" || !volume) return;
  if (mode === "custom") {
    const src = await invoke<string>("local_media", { key: k });
    if (src) {
      const a = new Audio(src);
      a.volume = volume;
      await a.play();
      return;
    }
  }
  ctx ??= new AudioContext();
  await ctx.resume();
  const g = ctx.createGain(),
    o = ctx.createOscillator(),
    t = ctx.currentTime;
  o.frequency.value = [618, 480, 555, 790, 880, 230, 680, 720][
    Object.keys(sounds).indexOf(k)
  ];
  o.frequency.setValueAtTime(
    o.frequency.value * (k === "error" ? 0.72 : 1.26),
    t + 0.075,
  );
  g.gain.setValueAtTime(0.17 * volume, t);
  g.gain.exponentialRampToValueAtTime(0.0001, t + 0.32);
  o.connect(g).connect(ctx.destination);
  o.start();
  o.stop(t + 0.34);
}
export function Sounds({ say }: { say: (s: string) => void }) {
  const [, redraw] = useState(0);
  async function mode(key: EventName, m: string, value = "") {
    try {
      await invoke("local_media", { key, value });
      localStorage["sound-" + key] = m;
      redraw((x) => x + 1);
    } catch (e) {
      say(String(e));
    }
  }
  return (
    <>
      <label className="line">
        Громкость
        <input
          type="range"
          min="0"
          max="1"
          step=".01"
          value={localStorage.volume ?? 0.35}
          onChange={(e) => {
            localStorage.volume = e.target.value;
            redraw((x) => x + 1);
          }}
        />
        <output>
          {Math.round(Number(localStorage.volume ?? 0.35) * 100)}%
        </output>
      </label>
      {(Object.keys(sounds) as EventName[]).map((k) => (
        <div key={k} className="line sound">
          <span className="grow">{sounds[k]}</span>
          <select
            value={localStorage["sound-" + k] || "default"}
            onChange={(e) => mode(k, e.target.value)}
          >
            <option value="default">Стандарт</option>
            {localStorage["sound-" + k] === "custom" && (
              <option value="custom">Свой</option>
            )}
            <option value="off">Выкл.</option>
          </select>
          <label title="MP3, WAV, OGG">
            <Upload size={16} />
            <input
              hidden
              type="file"
              accept=".mp3,.wav,.ogg"
              onChange={async (e) => {
                const f = e.target.files?.[0];
                if (!f) return;
                const mime = (
                  { mp3: "mpeg", wav: "wav", ogg: "ogg" } as Record<
                    string,
                    string
                  >
                )[f.name.split(".").pop()!.toLowerCase()];
                if (!mime || f.size > 16 * 1024 * 1024)
                  return say("Выберите MP3, WAV или OGG до 16 МБ");
                const data = (await readURL(f)).replace(
                  /^data:.*?;/,
                  "data:audio/" + mime + ";",
                );
                await mode(k, "custom", data);
                e.target.value = "";
              }}
            />
          </label>
          <button
            title="Прослушать"
            onClick={() => play(k).catch(() => say("Не удалось воспроизвести"))}
          >
            <Volume2 />
          </button>
        </div>
      ))}
    </>
  );
}
export const installedVersion = version;
type Update = {
  version: string;
  phase: string;
  done: number;
  total: number;
  message: string;
  notes: string;
};
export function useEvents(v: View, items: LibraryItem[]) {
  const [update, set] = useState<Update>();
  const old = useRef<{ v: View; items: LibraryItem[] } | null>(null);
  useEffect(() => {
    let fresh = true;
    const u = listen<Update>("yeet-update", (e) => {
      fresh = false;
      set(e.payload);
      if (e.payload?.phase === "ready") play("update").catch(() => {});
    });
    u.then(() => invoke<Update | null>("update_status"))
      .then((s) => {
        if (fresh && s?.phase) set(s);
      })
      .catch(() => {});
    return () => {
      fresh = false;
      u.then((f) => f());
    };
  }, []);
  useEffect(() => {
    if (!v.id) return;
    const prev = old.current;
    old.current = { v, items };
    if (!prev) return;
    const sound = (k: EventName) => play(k).catch(() => {});
    if (
      Object.keys(v.latest).some(
        (k) =>
          v.latest[k] !== prev.v.latest[k] &&
          v.received_message !== prev.v.received_message,
      )
    )
      sound("message");
    for (const j of v.active) {
      const before = prev.v.active.find((x) => x.token === j.token);
      if (!before && j.status === "ask") sound("incoming");
      if (j.incoming && j.status === "transfer" && before?.status === "ask")
        sound("download");
    }
    for (const j of v.history)
      if (!prev.v.history.some((x) => x.token === j.token))
        sound(
          j.status === "done" ? (j.incoming ? "received" : "sent") : "error",
        );
    const previous = new Map(prev.items.map((x) => [x.id, x]));
    for (const i of items) {
      const p = previous.get(i.id);
      if (p && p.status !== i.status) {
        if (i.status === "loading" && !["waiting", "paused"].includes(p.status))
          sound("download");
        if (i.status === "done") sound("received");
        if (i.status === "error") sound("error");
      }
    }
    if (
      v.account?.people.some(
        (p) =>
          p.relation === "incoming" &&
          !prev.v.account?.people.some(
            (x) => x.username === p.username && x.relation === "incoming",
          ),
      )
    )
      sound("request");
  }, [v, items]);
  return update;
}
export function UpdateInfo({
  u,
  busy,
  say,
}: {
  u?: Update;
  busy: boolean;
  say: (s: string) => void;
}) {
  const [confirmed, confirm] = useState(false);
  if (!u || ["checking", "current", "error"].includes(u.phase)) {
    const checking = u?.phase === "checking";
    return (
      <section className="update-status" aria-live="polite">
        <span>
          {checking
            ? "Проверяем обновления…"
            : u?.phase === "current"
              ? "Установлена актуальная версия"
              : u?.phase === "error"
                ? u.message
                : "Версия ещё не проверена"}
        </span>
        <button
          disabled={checking}
          onClick={() => invoke("check_update").catch((e) => say(String(e)))}
        >
          <RefreshCw size={16} />
          {u?.phase === "error" ? "Повторить" : "Проверить"}
        </button>
      </section>
    );
  }
  return (
    <div className="update">
      <b>YEET {u.version}</b>
      <p>{u.notes}</p>
      {u.phase === "download" ? (
        <>
          <progress value={u.total ? u.done : undefined} max={u.total || 1} />
          <small>
            {unit(u.done || u.total || 0)}
            {u.total ? " из " + unit(u.total) : ""} загружено
          </small>
        </>
      ) : busy ? (
        <>
          <small>{unit(u.done || u.total || 0)} · Подпись проверена</small>
          <small>Установка станет доступна после завершения передач</small>
        </>
      ) : (
        <>
          <small>{unit(u.done || u.total || 0)} · Подпись проверена</small>
          <button
            className="primary"
            onClick={() =>
              confirmed
                ? invoke("install_update", { version: u.version }).catch(
                    (e) => {
                      say(String(e));
                      confirm(false);
                    },
                  )
                : confirm(true)
            }
          >
            {confirmed
              ? "Подтвердить и перезапустить"
              : "Установить обновление"}
          </button>
        </>
      )}
    </div>
  );
}
export function Leaders({
  v,
  say,
  Avatar,
}: {
  v: View;
  say: (s: string) => void;
  Avatar: React.ComponentType<{ id: string; name: string }>;
}) {
  const [period, choose] = useState(7),
    [field, sort] = useState<"sent" | "received">("sent");
  const result = new Map<string, number>(),
    since =
      Date.parse(new Date().toISOString().slice(0, 10)) -
      (period - 1) * 86400000;
  for (const x of v.drive?.stats || []) {
    const within = !period || !x.day || Date.parse(x.day) >= since;
    result.set(
      x.username,
      (result.get(x.username) || 0) + (within ? x[field] || 0 : 0),
    );
  }
  const list = [...result].sort(
    (a, b) => b[1] - a[1] || a[0].localeCompare(b[0]),
  );
  const mine = v.account?.username;
  return (
    <>
      <h2>Среди друзей</h2>
      <div className="line tabs">
        {[
          [7, "Неделя"],
          [30, "Месяц"],
          [0, "Всё время"],
        ].map(([n, t]) => (
          <button
            key={n}
            className={period === n ? "chosen" : ""}
            onClick={() => choose(Number(n))}
          >
            {t}
          </button>
        ))}
      </div>
      <div className="line tabs">
        <button
          className={field === "sent" ? "chosen" : ""}
          onClick={() => sort("sent")}
        >
          Отправлено
        </button>
        <button
          className={field === "received" ? "chosen" : ""}
          onClick={() => sort("received")}
        >
          Скачано
        </button>
      </div>
      <div className="ranks">
        {list.map(([username, bytes], i) => {
          const me = username === mine;
          const person = v.account?.people.find((p) => p.username === username);
          const id = me
            ? "0"
            : person?.devices.find((d) => v.pictures[d]) ||
              person?.devices[0] ||
              "0";
          return (
            <div key={username} className={me ? "rank self" : "rank"}>
              <b>{i + 1}</b>
              <Avatar
                id={id}
                name={(me ? v.account?.name : person?.name) || username}
              />
              <span>
                @{username}
                {me && " · Вы"}
              </span>
              <strong>{unit(bytes)}</strong>
            </div>
          );
        })}
        {!list.length && <small>Пока нет участников</small>}
      </div>
      <button
        className="participation"
        role="switch"
        aria-checked={!!v.drive?.participate}
        onClick={() =>
          invoke("drive", {
            op: "participate",
            data: { enabled: !v.drive?.participate },
          }).catch((e) => say(String(e)))
        }
      >
        Участвовать в рейтинге
        <i />
      </button>
      <small>
        Друзьям видны объёмы по данным приложений участников. Данные не
        подтверждены независимо. Дни считаются по UTC.
      </small>
    </>
  );
}
const labels: Record<string, string> = {
  packing: "Упаковка папки…",
  ask: "Входящий файл",
  wait: "Ждём подтверждения",
  connect: "Подключение",
  paused: "На паузе",
  transfer: "Передача",
};
export function transferState(j: Job) {
  if (j.status === "done") return j.incoming ? "Получено" : "Доставлено";
  if (j.status === "transfer") return j.incoming ? "Получение" : "Отправка";
  if (j.status === "error") return "Ошибка";
  return labels[j.status] || "Подключение";
}
export function FileCard({ j }: { j: Job }) {
  const [preview, set] = useState(""),
    [err, fail] = useState("");
  const done = j.status === "done",
    canPause = ["paused", "transfer"].includes(j.status);
  const act = (cmd: string) => invoke("action", { cmd, token: j.token });
  const [missing, markMissing] = useState(false);
  const image = /\.(gif|jpe?g|png|webp)$/i.test(j.file);
  const media = image || /\.(mp4|webm|mp3|wav|ogg|md|log|txt)$/i.test(j.file);
  const local = done && j.incoming;
  const thumbnail = local && image && j.size <= 8388608;
  const show = async (mode: string) => {
    try {
      const data = await invoke<string>("received_file", {
        token: j.token,
        mode,
      });
      fail("");
      markMissing(false);
      if (mode === "preview") set(data);
    } catch (e) {
      fail(String(e));
      if (mode === "check" || String(e).includes("перемещён")) {
        markMissing(true);
        set("");
      }
    }
  };
  const node = useRef<HTMLDivElement>(null);
  useEffect(() => {
    if (!local) return;
    let visible = false;
    const check = () => {
      if (visible) show("check");
    };
    const observer = new IntersectionObserver(([entry]) => {
      visible = entry.isIntersecting;
      if (visible) show(thumbnail ? "preview" : "check");
      else if (image) set("");
    });
    observer.observe(node.current!);
    window.addEventListener("focus", check);
    return () => {
      observer.disconnect();
      window.removeEventListener("focus", check);
    };
  }, [j.token, local, missing, thumbnail]);
  const suffix = j.file.split(".").pop()!;
  const kind =
    j.file.includes(".") && suffix.length < 10 ? suffix.toUpperCase() : "Файл";
  const state = transferState(j);
  return (
    <div
      ref={node}
      className={"transfer-card" + (!j.incoming ? " outgoing" : "")}
    >
      <div className="file-top">
        <span className="file-icon">
          <Kind file={j.file} />
        </span>
        <div className="file-name">
          <b title={j.file}>{j.file}</b>
          <small>
            {kind} · {unit(j.size)}
            {done && j.elapsed > 0 ? " · " + Math.ceil(j.elapsed) + " с" : ""}
          </small>
        </div>
        {local &&
          (missing ? (
            <button
              title="Проверить снова"
              onClick={() => show(thumbnail ? "preview" : "check")}
            >
              <RefreshCw />
            </button>
          ) : (
            <>
              {media && j.size <= 8388608 && !image && (
                <button
                  title={preview ? "Скрыть" : "Просмотр"}
                  onClick={() => (preview ? set("") : show("preview"))}
                >
                  <Eye />
                </button>
              )}
              {media && (
                <button title="Открыть файл" onClick={() => show("open")}>
                  <File />
                </button>
              )}
              <button title="Открыть папку" onClick={() => show("folder")}>
                <FolderOpen />
              </button>
            </>
          ))}
        {j.status === "ask" && (
          <button onClick={() => act("accept")}>Принять</button>
        )}
        {canPause && (
          <button
            title="Пауза / продолжить"
            onClick={() => act(j.status === "paused" ? "resume" : "pause")}
          >
            {j.status === "paused" ? <Play /> : <Pause />}
          </button>
        )}
        {!done && j.status !== "error" && (
          <button title="Отменить" onClick={() => act("cancel")}>
            <X />
          </button>
        )}
      </div>
      {thumbnail && !preview && !err ? (
        <div className="image-space" aria-hidden />
      ) : preview.startsWith("data:image/") ? (
        <img
          src={preview}
          alt={j.file}
          onError={() => {
            set("");
            fail("Не удалось показать изображение");
          }}
        />
      ) : preview.startsWith("data:audio/") ? (
        <audio controls src={preview} />
      ) : preview.startsWith("data:video/") ? (
        <video controls src={preview} />
      ) : preview ? (
        <pre>
          {new TextDecoder().decode(
            Uint8Array.from(atob(preview.split(",")[1]), (x) =>
              x.charCodeAt(0),
            ),
          )}
        </pre>
      ) : null}
      {canPause && <progress value={j.done} max={j.size || 1} />}
      <small className="file-status">
        {j.incoming ? <ArrowDown /> : <ArrowUp />}
        {state}
        {canPause && " · " + Math.floor((100 * j.done) / (j.size || 1)) + "%"}
        {j.status === "transfer" &&
          j.speed > 0 &&
          " · " +
            unit(j.speed) +
            "/с · " +
            Math.ceil(Math.max(0, j.size - j.done) / j.speed) +
            " с"}
        {!!j.finished && (
          <time>
            {new Date(j.finished * 1000).toLocaleTimeString("ru", {
              hour: "2-digit",
              minute: "2-digit",
            })}
          </time>
        )}
      </small>
      {(err || j.status === "error") && (
        <small className="error">{err || j.message}</small>
      )}
    </div>
  );
}
export function Mini() {
  const { props } = useAppearance();
  const [v, set] = useState<View>(),
    [items, rows] = useState<LibraryItem[]>([]),
    [graph, points] = useState<number[][]>([]),
    [rates, speeds] = useState<Record<string, number>>({});
  useEffect(() => {
    let busy = false,
      prev = new Map<string, number>(),
      last = performance.now();
    async function tick() {
      if (busy || document.hidden) return;
      busy = true;
      try {
        const [view, list] = await Promise.all([
          invoke<View>("snapshot"),
          invoke<LibraryItem[]>("library_items"),
        ]);
        set(view);
        rows(list);
        const now = performance.now(),
          r: Record<string, number> = {};
        for (const x of list)
          if (x.status === "loading")
            r[x.id] = Math.max(
              0,
              ((x.done - (prev.get(x.id) ?? x.done)) * 1000) / (now - last),
            );
        prev = new Map(list.map((x) => [x.id, x.done]));
        last = now;
        speeds(r);
        const values = [true, false].map((incoming) =>
          view.active.reduce(
            (n, j) =>
              n +
              (j.incoming === incoming && j.status === "transfer"
                ? j.speed
                : 0),
            incoming
              ? Object.values(r).reduce((a, b) => a + b, 0)
              : view.upload_rate || 0,
          ),
        );
        points((g) => [...g.slice(-39), values]);
      } finally {
        busy = false;
      }
    }
    tick();
    const id = setInterval(tick, 900);
    document.addEventListener("visibilitychange", tick);
    return () => {
      clearInterval(id);
      document.removeEventListener("visibilitychange", tick);
    };
  }, []);
  const max = Math.max(1, ...graph.flat());
  return (
    <div className="app mini-window" {...props}>
      <div className="line">
        <b className="grow">YEET</b>
        <button onClick={() => invoke("main_window")}>
          Открыть <ChevronRight />
        </button>
      </div>
      <div className="line">
        {["Скачивание", "Отправка"].map((n, i) => (
          <div className="grow" key={n}>
            <small>{n}</small>
            <b>{unit(graph.at(-1)?.[i] || 0)}/с</b>
            <svg viewBox="0 0 160 32">
              <polyline
                fill="none"
                stroke={i ? "var(--muted)" : "var(--lime)"}
                strokeWidth="2"
                points={graph
                  .map((x, j) => [j * 4, 31 - (29 * x[i]) / max].join(","))
                  .join(" ")}
              />
            </svg>
          </div>
        ))}
      </div>
      <small>
        В очереди ·{" "}
        {(v?.pending?.length || 0) +
          items.filter((x) => ["queued", "waiting"].includes(x.status)).length}
      </small>
      {v?.active.map((j) => (
        <FileCard key={j.token} j={j} />
      ))}
      {items
        .filter((x) =>
          ["paused", "loading", "queued", "waiting"].includes(x.status),
        )
        .map((x) => (
          <div key={x.id}>
            <div className="line">
              <b className="grow" title={x.name}>
                {x.name}
              </b>
              <small>
                {rates[x.id]
                  ? Math.ceil((x.size - x.done) / rates[x.id]) + " с"
                  : "—"}
              </small>
              {[x.status === "paused" ? "resume" : "pause", "cancel"].map(
                (action) => (
                  <button
                    key={action}
                    title={
                      action === "resume"
                        ? "Продолжить"
                        : action === "pause"
                          ? "Пауза"
                          : "Отменить"
                    }
                    onClick={() =>
                      invoke("library_action", {
                        id: x.id,
                        action,
                        seed: false,
                      })
                    }
                  >
                    {action === "resume" ? (
                      <Play />
                    ) : action === "pause" ? (
                      <Pause />
                    ) : (
                      <X />
                    )}
                  </button>
                ),
              )}
            </div>
            <progress max={x.size || 1} value={x.done} />
          </div>
        ))}
    </div>
  );
}
