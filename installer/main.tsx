import { createRoot } from "react-dom/client";
import { useEffect, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { invoke } from "@tauri-apps/api/core";
import { getCurrentWindow } from "@tauri-apps/api/window";
import {
  X,
  Download,
  ChevronDown,
  ShieldCheck,
  RefreshCw,
  Monitor,
} from "lucide-react";
import "@fontsource-variable/manrope";
import "./style.css";
import logo from "../links/yeet.svg";

type Build = { version: string; preview: boolean; date: string; size: number };
const mb = (n: number) => (n / 1048576).toFixed(1) + " МБ";
function App() {
  const [all, set] = useState<Build[]>([]),
    [preview, channel] = useState(false),
    [selected, select] = useState(""),
    [local, installed] = useState<string | null>(),
    [status, phase] = useState("load"),
    [msg, note] = useState(""),
    [[done, speed], meter] = useState([0, 0]);
  const list = all.filter((b) => b.preview === preview),
    b = list.find((x) => x.version === selected) || list[0],
    busy = status === "fetch" || status === "wizard";
  async function reload() {
    phase("load");
    note("");
    select("");
    set([]);
    try {
      set(await invoke<Build[]>("releases"));
    } catch (e) {
      note(String(e));
    } finally {
      phase("idle");
    }
  }
  useEffect(() => {
    invoke<string | null>("local_version").then(installed);
    listen<[number, number]>("progress", (e) => meter(e.payload));
    listen("wizard", () => phase("wizard"));
    reload();
  }, []);
  async function start() {
    phase("fetch");
    meter([0, 0]);
    note("");
    try {
      installed(await invoke<string>("install", { version: b.version }));
      note("Установка завершена. YEET можно открыть из меню «Пуск».");
    } catch (e) {
      note(String(e));
    } finally {
      phase("idle");
    }
  }
  return (
    <main>
      <header data-tauri-drag-region>
        <img src={logo} width={40} />
        YEET <span>Installer</span>
        <button
          aria-label="Закрыть"
          disabled={status === "wizard"}
          onClick={() => getCurrentWindow().close()}
        >
          <X />
        </button>
      </header>
      <aside>
        <Monitor size={16} />
        Windows x64{" "}
        <span>
          {local
            ? "Установлена " + local
            : local === null
              ? "YEET не установлен"
              : ""}
        </span>
        <button
          disabled={busy || status === "load"}
          onClick={reload}
          aria-label="Обновить список"
        >
          <RefreshCw size={16} />
        </button>
      </aside>
      <nav>
        {["Стабильные", "Preview"].map((x, i) => (
          <button
            disabled={busy}
            key={x}
            aria-pressed={preview === !!i}
            onClick={() => {
              channel(!!i);
              select("");
              note("");
            }}
          >
            {x}
          </button>
        ))}
      </nav>
      <section>
        <label>
          <select
            aria-label="Версия"
            disabled={!b || busy}
            value={b?.version || ""}
            onChange={(e) => {
              select(e.target.value);
              note("");
            }}
          >
            {!b && (
              <option>
                {status === "load" ? "Ищем версии…" : "Нет доступных версий"}
              </option>
            )}
            {list.map((x) => (
              <option key={x.version} value={x.version}>
                YEET {x.version}
              </option>
            ))}
          </select>
          <ChevronDown size={17} />
        </label>
        <div>
          {b && (
            <>
              {new Date(b.date).toLocaleDateString("ru")} · {mb(b.size)}
            </>
          )}
        </div>
      </section>
      <article role="status">
        {status === "fetch" && b ? (
          <>
            <progress max={b.size} value={done} />
            {mb(done)} из {mb(b.size)} · {mb(speed)}/с ·{" "}
            {speed ? Math.ceil((b.size - done) / speed) + " с" : "подключение…"}
          </>
        ) : status === "wizard" ? (
          "Завершите установку в открывшемся мастере."
        ) : (
          msg || (
            <>
              <ShieldCheck size={21} />
              Подпись проверим до запуска. Папку и запуск YEET можно выбрать в
              мастере установки.
            </>
          )
        )}
      </article>
      <button
        className="action"
        disabled={!b || status === "wizard"}
        onClick={busy ? () => invoke("cancel") : start}
      >
        {busy ? <X size={18} /> : <Download size={18} />}
        {status === "wizard"
          ? "Мастер открыт"
          : busy
            ? "Отменить"
            : local === b?.version && b
              ? "Переустановить"
              : local
                ? "Обновить YEET"
                : "Установить YEET"}
      </button>
    </main>
  );
}
createRoot(document.getElementById("root")!).render(<App />);
