import { shareLink } from "../links/publication.js";
import { Fragment, useState, useEffect } from "react";
import { invoke } from "@tauri-apps/api/core";
import { open } from "@tauri-apps/plugin-dialog";
import {
  Eye,
  ArrowDownToLine,
  Files,
  FolderOpen,
  HardDrive,
  Pause,
  Play,
  Plus,
  Search,
  Link2,
  Settings2,
  X,
} from "lucide-react";
import { unit, Kind } from "./FileInfo";

export type LibraryItem = {
  game?: {
    title: string;
    description: string;
    cover: string;
    version: string;
    platform: string;
    executable: string;
  };
  installed?: boolean;
  update?: string;
  id: string;
  name: string;
  folder: boolean;
  author: string;
  size: number;
  done: number;
  sources: number;
  status: string;
  error: string;
  seed: boolean;
  seen: number;
  description?: string;
  visibility?: string;
  audience?: string[];
  managed?: boolean;
  source_ids?: string[];
  partial?: boolean;
  owned?: boolean;
  available?: boolean;
};
const labels: Record<string, string> = {
  cancelled: "Отменено",
  shared: "Моя публикация",
  queued: "В очереди",
  loading: "Загрузка",
  waiting: "Ожидание источников",
  paused: "На паузе",
  done: "Скачано",
  error: "Ошибка",
};
type Notice = { say: (message: string) => void };
export function Publish({
  friends,
  account,
  item,
  say,
  close,
}: Notice & {
  account: import("./Accounts").Account;
  item?: LibraryItem;
  friends: [string, string][];
  close: () => void;
}) {
  const managed = !!account.username;
  const [visibility, scope] = useState(
    item?.visibility || (managed ? "friends" : "selected"),
  );
  const [title, rename] = useState(item?.name || ""),
    [description, describe] = useState(item?.description || "");
  const [confirm, removing] = useState(false);
  const [path, file] = useState(""),
    [audience, choose] = useState<string[]>(item?.audience || []),
    [busy, setBusy] = useState(false);
  async function pick(directory: boolean) {
    try {
      const selected = await open({ directory, multiple: false });
      if (selected) file(selected);
    } catch (e) {
      say(String(e));
    }
  }
  async function publish() {
    setBusy(true);
    try {
      const details = {
        title,
        description,
        visibility,
        audience: visibility === "selected" ? audience : [],
      };
      if (item?.managed)
        await invoke("drive", {
          op: "edit",
          data: { ...details, id: item.id },
        });
      else
        await invoke("publish", {
          path,
          audience,
          details: managed ? { ...details, previous: item?.id } : null,
        });
      say(item ? "Публикация обновлена" : "Публикация добавлена на общий диск");
      close();
    } catch (e) {
      say(String(e));
    } finally {
      setBusy(false);
    }
  }
  return (
    <>
      <h2>{item ? "Настройки публикации" : "Общий диск"}</h2>
      {!item && (
        <div className="line">
          <button className="pick" disabled={busy} onClick={() => pick(false)}>
            <Files />
            Файл
          </button>
          <button className="pick" disabled={busy} onClick={() => pick(true)}>
            <FolderOpen />
            Папка
          </button>
        </div>
      )}
      {path && <b title={path}>{path.split(/[\\/]/).pop()}</b>}
      {item && !item.managed && (
        <small>
          Старая публикация. При сохранении создаётся новая ссылка с выбранным
          доступом. Раздача старой версии на этом компьютере остановится. Ранее
          полученные копии останутся у друзей.
        </small>
      )}
      {managed && (
        <>
          <input
            placeholder={path.split(/[\\/]/).pop() || "Название"}
            value={title}
            onChange={(e) => rename(e.target.value)}
            maxLength={150}
          />
          <textarea
            className="meta"
            placeholder="Описание"
            value={description}
            onChange={(e) => describe(e.target.value)}
            maxLength={1500}
          />
          <div className="line tabs">
            {Object.entries({
              friends: "Все друзья",
              selected: "Выбрать",
              private: "Только я",
            }).map(([v, n]) => (
              <button
                key={v}
                className={visibility === v ? "chosen" : ""}
                onClick={() => scope(v)}
              >
                {n}
              </button>
            ))}
          </div>
        </>
      )}
      {visibility === "selected" &&
        (managed
          ? account.people
              .filter((p) => p.relation === "friend")
              .map((p) => [p.username, p.name + " · @" + p.username])
          : friends
        ).map(([id, n]) => (
          <label key={id} className="line choice">
            <input
              type="checkbox"
              checked={audience.includes(id)}
              onChange={(e) =>
                choose(
                  e.target.checked
                    ? [...audience, id]
                    : audience.filter((x) => x !== id),
                )
              }
            />
            {n}
          </label>
        ))}
      <small>
        Исходные файлы останутся на месте.
        {!managed && " Войдите для публикации в постоянном каталоге."}
      </small>
      <button
        className="primary submit"
        disabled={
          (!!item && !managed) ||
          (!item && !path) ||
          (visibility === "selected" && !audience.length) ||
          busy ||
          (!!item && !title.trim())
        }
        onClick={publish}
      >
        {busy ? "Проверяем файлы…" : item ? "Сохранить" : "Опубликовать"}
      </button>
      {item && (
        <button
          className="probe"
          onClick={() => {
            if (!confirm) {
              removing(true);
              return;
            }
            (item.managed
              ? invoke("drive", { op: "delete", data: { id: item.id } })
              : invoke("library_action", {
                  action: "remove_legacy",
                  id: item.id,
                  seed: false,
                })
            )
              .then(() => close())
              .catch((e) => say(String(e)));
          }}
        >
          {confirm
            ? "Снять с публикации? Копии останутся"
            : "Удалить публикацию"}
        </button>
      )}
    </>
  );
}

export function Disk({
  inspect,
  items,
  edit,
  link,
  downloads,
  friends,
  publish,
  say,
  folder,
}: Notice & {
  inspect: (item: LibraryItem) => void;
  items: LibraryItem[];
  edit: (x: LibraryItem) => void;
  link: (url: string) => void;
  downloads: boolean;
  friends: Record<string, string>;
  publish: () => void;
  folder: string;
}) {
  const [query, filter] = useState("");
  const [menu, context] = useState<{ x: number; y: number; id: string }>();
  useEffect(() => {
    if (!menu) return;
    const dismiss = () => context(undefined);
    window.addEventListener("click", dismiss);
    window.addEventListener("blur", dismiss);
    window.addEventListener("keydown", dismiss);
    return () => {
      window.removeEventListener("click", dismiss);
      window.removeEventListener("blur", dismiss);
      window.removeEventListener("keydown", dismiss);
    };
  }, [menu]);
  const isLink = /^(yeet|https):/i.test(query.trim());
  function act(id: string, action: string, enabled = false) {
    invoke("library_action", { id, action, seed: enabled })
      .then(() => {
        if (action === "download") say("Добавлено в загрузки");
      })
      .catch((e) => say(String(e)));
  }
  const rows = items.filter(
    (x) =>
      (!downloads || (x.status && x.status !== "shared")) &&
      [x.name, friends[x.author]]
        .join(" ")
        .toLowerCase()
        .includes(query.trim().toLowerCase()),
  );
  if (!downloads) rows.sort((a, b) => Number(!!b.owned) - Number(!!a.owned));
  const selected = rows.find((i) => i.id === menu?.id);
  return (
    <>
      {selected && menu && (
        <div className="friend-menu" style={{ left: menu.x, top: menu.y }}>
          {selected.available && (
            <button onClick={() => inspect(selected)}>
              <Eye />
              Открыть публикацию
            </button>
          )}
          {selected.owned && (
            <button onClick={() => edit(selected)}>
              <Settings2 />
              Настроить доступ
            </button>
          )}
          {selected.managed && selected.available && (
            <button
              onClick={() =>
                navigator.clipboard
                  .writeText(shareLink(selected.id))
                  .then(() => say("Ссылка скопирована"))
                  .catch(() => say("Не удалось скопировать ссылку"))
              }
            >
              <Link2 />
              Скопировать ссылку
            </button>
          )}
          <button
            onClick={() =>
              navigator.clipboard
                .writeText(selected.name)
                .catch(() => say("Не удалось скопировать имя"))
            }
          >
            <Files />
            Скопировать имя
          </button>
        </div>
      )}
      {!downloads && (
        <div className="line history-tools">
          <label className="searchbox">
            <Search />
            <input
              placeholder="Файл, друг или ссылка YEET"
              value={query}
              onChange={(e) => filter(e.target.value)}
              onKeyDown={(e) => {
                if (e.key === "Enter" && isLink && !e.nativeEvent.isComposing) {
                  e.preventDefault();
                  link(query);
                }
              }}
            />
          </label>
          {!downloads && (
            <button className="primary" onClick={publish}>
              <Plus />
              Опубликовать
            </button>
          )}
        </div>
      )}
      {!downloads && isLink && (
        <button onClick={() => link(query)}>Открыть ссылку</button>
      )}
      {rows.map((x, index) => {
        const local = ["shared", "done"].includes(x.status);
        const paused = ["paused", "error", "waiting", "cancelled"].includes(
          x.status,
        );
        return (
          <Fragment key={x.id}>
            {!downloads &&
              (index === 0 || !!rows[index - 1].owned !== !!x.owned) && (
                <h3>{x.owned ? "Мои публикации" : "Публикации друзей"}</h3>
              )}
            <div
              className="row line disk"
              onContextMenu={(e) => {
                e.preventDefault();
                context({
                  id: x.id,
                  x: Math.min(innerWidth - 264, e.clientX),
                  y: Math.min(innerHeight - 201, e.clientY),
                });
              }}
            >
              <span className="file">
                {x.folder ? <FolderOpen /> : <Kind file={x.name} />}
              </span>
              <div>
                <b title={x.name}>{x.name}</b>
                <small>
                  {friends[x.author] ? friends[x.author] + " · " : ""}
                  {!local && x.status ? unit(x.done) + " / " : ""}
                  {unit(x.size)} · {labels[x.status] || "Публикация"} ·
                  Источников в сети: {x.sources}
                </small>
                {x.description && (
                  <small title={x.description}>{x.description}</small>
                )}
                {x.managed && !x.available && (
                  <small>Публикация недоступна</small>
                )}
                {x.error && <small className="error">{x.error}</small>}
                {x.status && !local && (
                  <progress value={x.done} max={x.size || 1} />
                )}
              </div>
              {!x.owned && !x.folder && x.available && !local && (
                <button title="Предпросмотр" onClick={() => inspect(x)}>
                  <Eye />
                </button>
              )}
              {x.managed && x.available && (
                <button
                  title="Скопировать ссылку"
                  onClick={() =>
                    navigator.clipboard
                      .writeText(shareLink(x.id))
                      .then(() => say("Ссылка скопирована"))
                      .catch(() => say("Не удалось скопировать ссылку"))
                  }
                >
                  <Link2 />
                </button>
              )}
              {x.owned && (
                <button title="Изменить публикацию" onClick={() => edit(x)}>
                  <Settings2 />
                </button>
              )}
              {local && x.partial ? (
                <small>Часть папки</small>
              ) : local ? (
                <button
                  disabled={x.managed && !x.available}
                  onClick={() => act(x.id, "seed", !x.seed)}
                  title="Управление раздачей на этом устройстве"
                >
                  {x.seed ? <Pause /> : <Play />}
                  {x.seed
                    ? "Остановить"
                    : x.status === "done"
                      ? "Стать источником"
                      : "Раздавать"}
                </button>
              ) : !x.status ? (
                <button
                  onClick={() =>
                    x.folder ? inspect(x) : act(x.id, "download")
                  }
                >
                  <ArrowDownToLine />
                  {x.game
                    ? "Игра"
                    : x.folder
                      ? "Выбрать"
                      : x.sources
                        ? "Скачать"
                        : "В очередь"}
                </button>
              ) : (
                <>
                  {x.status !== "cancelled" && (
                    <button
                      title="Отменить"
                      onClick={() => act(x.id, "cancel")}
                    >
                      <X />
                    </button>
                  )}
                  {paused && (
                    <button
                      title="Продолжить"
                      onClick={() => act(x.id, "resume")}
                    >
                      <Play />
                    </button>
                  )}
                  {(!paused || x.status === "waiting") && (
                    <button
                      title="Приостановить"
                      onClick={() => act(x.id, "pause")}
                    >
                      <Pause />
                    </button>
                  )}
                </>
              )}
            </div>
          </Fragment>
        );
      })}
      {!downloads && !rows.length && (
        <div className="empty">
          <HardDrive />
          {query
            ? "Ничего не найдено"
            : downloads
              ? "Здесь появятся загрузки с общего диска"
              : "Здесь появятся ваши публикации и файлы друзей"}
        </div>
      )}
      {downloads && !!rows.length && (
        <small className="location">{folder}</small>
      )}
    </>
  );
}
