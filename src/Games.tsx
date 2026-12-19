import { useState } from "react";
import {
  Plus,
  Search,
  Play,
  Download,
  FolderOpen,
  ShieldCheck,
  Trash2,
  Settings2,
} from "lucide-react";
import { invoke } from "@tauri-apps/api/core";
import { open } from "@tauri-apps/plugin-dialog";
import type { LibraryItem } from "./Library";
import { unit } from "./FileInfo";
const platform = /Mac/.test(navigator.platform) ? "macos" : "windows";

async function resize(file: File) {
  if (
    file.size > 12 * 1024 * 1024 ||
    !/^image\/(png|jpeg|webp)$/.test(file.type)
  )
    throw Error("Выберите JPEG, PNG или WebP до 12 МБ");
  const image = await createImageBitmap(file);
  try {
    const canvas = document.createElement("canvas");
    canvas.width = 480;
    canvas.height = 216;
    const scale = Math.max(
      canvas.width / image.width,
      canvas.height / image.height,
    );
    const w = image.width * scale,
      h = image.height * scale;
    canvas
      .getContext("2d")!
      .drawImage(image, (480 - w) / 2, (216 - h) / 2, w, h);
    for (const q of [0.8, 0.6, 0.4, 0.25]) {
      const data = canvas.toDataURL("image/jpeg", q).split(",")[1];
      if (data.length <= 65536) return data;
    }
    throw Error("Выберите другую обложку");
  } finally {
    image.close();
  }
}
export function Games({
  items,
  friends,
  signed,
  say,
  transfer,
  edit,
}: {
  items: LibraryItem[];
  friends: Record<string, string>;
  signed: boolean;
  say: (s: string) => void;
  transfer: () => void;
  edit: (i: LibraryItem) => void;
}) {
  const [tab, select] = useState(0),
    [search, filter] = useState(""),
    [publish, form] = useState(false),
    [busy, wait] = useState(false);
  const [path, folder] = useState(""),
    [executable, exe] = useState(""),
    [title, name] = useState(""),
    [description, describe] = useState(""),
    [version, release] = useState("1.0.0"),
    [cover, art] = useState("");
  const tabs = ["Библиотека", "Игры друзей", "Мои игры"];
  const all = items.filter(
    (i) =>
      i.game &&
      (i.available || i.installed) &&
      [i.game.title, friends[i.author], i.game.description]
        .join(" ")
        .toLowerCase()
        .includes(search.toLowerCase().trim()),
  );
  async function run(action: () => Promise<void>) {
    wait(true);
    try {
      await action();
    } catch (e) {
      say(String(e));
    } finally {
      wait(false);
    }
  }
  function action(id: string, action: string) {
    run(async () => {
      const path =
        action === "install"
          ? await open({
              directory: true,
              multiple: false,
              title: "Выберите папку для установки версии",
            })
          : null;
      if (action === "install" && !path) return;
      await invoke("game_action", { id, action, path });
      say(
        {
          launch: "Игра запущена",
          remove: "Игра удалена",
          verify: "Все файлы совпадают с подписанной публикацией",
          install: "Игра добавлена в очередь",
        }[action] || "Готово",
      );
      if (action === "install") transfer();
    });
  }
  function card(i: LibraryItem) {
    const g = i.game!;
    const update = items.find((n) => n.id === i.update);
    return (
      <article className="game" key={i.id}>
        <img src={"data:image/jpeg;base64," + g.cover} alt={g.title} />
        <strong>{g.title}</strong>
        <small>
          {friends[i.author]?.split(" · ")[0]} · {g.version} · {unit(i.size)} ·{" "}
          {g.platform === "macos" ? "macOS" : "Windows"}
        </small>
        <p>{g.description}</p>
        <div className="controls">
          {i.owned ? (
            <button onClick={() => edit(i)}>
              <Settings2 />
              Доступ
            </button>
          ) : i.installed ? (
            <>
              <button
                className="primary"
                onClick={() => action(i.id, "launch")}
              >
                <Play />
                Играть
              </button>
              <button
                title="Проверить целостность"
                onClick={() => action(i.id, "verify")}
              >
                <ShieldCheck />
              </button>
              <button
                title="Удалить игру"
                onClick={() => action(i.id, "remove")}
              >
                <Trash2 />
              </button>
              {update && (
                <button
                  title="Полная установка рядом с текущей версией"
                  onClick={() => action(update.id, "install")}
                >
                  <Download />
                  Обновить до {update.game?.version}
                </button>
              )}
            </>
          ) : i.status ? (
            <button onClick={transfer}>
              {i.status === "done" ? "Скачано как папка" : "Открыть передачи"}
            </button>
          ) : (
            <button
              disabled={g.platform !== platform}
              onClick={() => action(i.id, "install")}
            >
              <Download />
              {g.platform === platform ? "Установить" : "Другая платформа"}
            </button>
          )}
        </div>
      </article>
    );
  }
  const list = all.filter((i) =>
    tab === 0 ? i.installed : tab === 1 ? !i.owned && i.available : i.owned,
  );
  const newer = all
    .filter((i) => !i.owned && !i.installed && i.available)
    .slice(0, 4);
  return (
    <section className="games" inert={busy}>
      <div className="controls">
        <div className="chips">
          {tabs.map((t, i) => (
            <button
              className={tab === i ? "chosen" : ""}
              key={t}
              onClick={() => {
                select(i);
                form(false);
              }}
            >
              {t}
            </button>
          ))}
        </div>
        <button onClick={() => form(!publish)}>
          <Plus />
          {publish ? "Закрыть" : "Опубликовать игру"}
        </button>
      </div>
      {publish ? (
        !signed ? (
          <p>Для публикации войдите в аккаунт YEET.</p>
        ) : (
          <form
            className="game-form news"
            onSubmit={(e) => {
              e.preventDefault();
              run(async () => {
                await invoke("publish", {
                  path,
                  audience: [],
                  details: {
                    title,
                    description,
                    visibility: "friends",
                    audience: [],
                    game: {
                      title,
                      description,
                      cover,
                      version,
                      platform,
                      executable,
                    },
                  },
                });
                form(false);
                select(2);
                say("Игра опубликована для друзей");
              });
            }}
          >
            <h3>Новая версия игры</h3>
            <small>
              Друзья увидят всю выбранную папку. Для обновления сохраните
              название и повысьте версию. Обновление устанавливается отдельно.
            </small>
            <input
              required
              placeholder="Название"
              maxLength={70}
              value={title}
              onChange={(e) => name(e.target.value)}
            />
            <textarea
              aria-label="Описание игры"
              rows={3}
              required
              placeholder="Описание"
              maxLength={500}
              value={description}
              onChange={(e) => describe(e.target.value)}
            />
            <input
              aria-label="Версия"
              required
              placeholder="1.0.0"
              value={version}
              onChange={(e) => release(e.target.value)}
            />
            <label className="cover">
              {cover ? (
                <img alt="Обложка" src={"data:image/jpeg;base64," + cover} />
              ) : (
                "Выбрать обложку"
              )}
              <input
                hidden
                type="file"
                accept="image/jpeg,image/png,image/webp"
                onChange={(e) => {
                  const f = e.target.files?.[0];
                  if (f) run(async () => art(await resize(f)));
                }}
              />
            </label>
            <button
              type="button"
              onClick={() =>
                run(async () => {
                  const p = await open({ directory: true, multiple: false });
                  if (p) {
                    folder(p);
                    exe("");
                  }
                })
              }
            >
              <FolderOpen />
              {path || "Папка игры"}
            </button>
            <button
              type="button"
              disabled={!path}
              onClick={() =>
                run(async () => {
                  const p = await open({
                    defaultPath: path,
                    multiple: false,
                    directory: false,
                    filters:
                      platform === "windows"
                        ? [{ name: "Программа", extensions: ["exe"] }]
                        : undefined,
                  });
                  if (!p) return;
                  const root =
                      path.replaceAll("\\", "/").replace(/\/$/, "") + "/",
                    file = p.replaceAll("\\", "/");
                  if (!file.startsWith(root))
                    throw Error("Выберите программу внутри папки игры");
                  exe(file.slice(root.length));
                })
              }
            >
              <Play />
              {executable || "Исполняемый файл"}
            </button>
            <button className="primary" disabled={!cover || !executable}>
              Опубликовать для друзей
            </button>
          </form>
        )
      ) : (
        <>
          <div className="controls">
            <h3>{tab === 0 ? "Установленные игры" : tabs[tab]}</h3>
            <label className="searchbox">
              <Search />
              <input
                placeholder="Поиск игр…"
                value={search}
                onChange={(e) => filter(e.target.value)}
              />
            </label>
          </div>
          {!list.length && (
            <small>
              {search
                ? "Ничего не найдено"
                : tab === 0
                  ? "Установленных игр пока нет."
                  : tab === 1
                    ? "Пока нет доступных игр друзей."
                    : "Вы ещё не публиковали игры."}
            </small>
          )}
          <div className="shelf">{list.map(card)}</div>
          {tab === 0 && !!newer.length && (
            <>
              <h3>Новые игры друзей</h3>
              <div className="shelf">{newer.map(card)}</div>
            </>
          )}
        </>
      )}
    </section>
  );
}
