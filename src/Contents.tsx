import { useEffect, useState } from "react";
import { invoke, convertFileSrc } from "@tauri-apps/api/core";
import {
  Eye,
  X,
  Folder,
  ChevronRight,
  ChevronDown,
  Check,
  Minus,
} from "lucide-react";
import { Kind, unit } from "./FileInfo";
import type { LibraryItem } from "./Library";

type Entry = { index: number; path: string; folder: boolean; size: number };
export function Contents({
  item,
  finish,
}: {
  item: LibraryItem;
  finish: () => void;
}) {
  const [view, preview] = useState<Entry>();
  const [entries, load] = useState<Entry[]>([]),
    [error, fail] = useState(""),
    [picked, choose] = useState(new Set<number>()),
    [collapsed, fold] = useState(new Set<string>());
  const [busy, wait] = useState(false);
  useEffect(() => {
    invoke<Entry[]>("publication_files", { id: item.id })
      .then((rows) => {
        if (Array.isArray(rows)) {
          fail("");
          load(rows);
        } else fail("Нет данных");
      })
      .catch((e) => fail(String(e)));
  }, [item.id, item.folder, item.sources]);
  const rows = entries.slice(1);
  const parents = new Set(
    rows.map((e) => e.path.slice(0, Math.max(0, e.path.lastIndexOf("/")))),
  );
  const leaves = rows.filter((e) => !e.folder || !parents.has(e.path));
  const files = rows.filter((e) => !e.folder && picked.has(e.index));
  const counts = new Map<string, [number, number]>();
  const visible = rows.filter((e) => {
    let show = true;
    let path = e.path;
    for (let p = path.lastIndexOf("/"); p >= 0; p = path.lastIndexOf("/")) {
      path = path.slice(0, p);
      if (collapsed.has(path)) show = false;
      if (e.folder && parents.has(e.path)) continue;
      const c = counts.get(path) || [0, 0];
      c[0]++;
      if (picked.has(e.index)) c[1]++;
      counts.set(path, c);
    }
    return show;
  });
  function toggle(entry: Entry, on: boolean) {
    const next = new Set(picked);
    for (const e of leaves)
      if (
        entry.index === 0 ||
        e.index === entry.index ||
        (entry.folder && e.path.startsWith(entry.path + "/"))
      ) {
        if (on) next.add(e.index);
        else next.delete(e.index);
      }
    choose(next);
  }
  if (view)
    return (
      <Preview item={item} entry={view} close={() => preview(undefined)} />
    );
  if (!entries.length)
    return <small>{error || "Получаем список файлов…"}</small>;
  return (
    <>
      {!item.folder ? (
        <button onClick={() => preview(entries[0])}>
          <Eye />
          Предпросмотр
        </button>
      ) : (
        <>
          <div className="filetree">
            {[entries[0], ...visible].map((e) => {
              const [total, n] =
                e.index === 0
                  ? [leaves.length, picked.size]
                  : counts.get(e.path) || [0, 0];
              const all = total ? n === total : picked.has(e.index);
              const hidden = collapsed.has(e.path);
              return (
                <div
                  key={e.index}
                  style={{
                    paddingLeft: Math.min(7, e.path.split("/").length - 1) * 15,
                  }}
                >
                  {e.folder && e.index !== 0 ? (
                    <button
                      title={hidden ? "Развернуть" : "Свернуть"}
                      onClick={() => {
                        const s = new Set(collapsed);
                        if (hidden) s.delete(e.path);
                        else s.add(e.path);
                        fold(s);
                      }}
                    >
                      {hidden ? <ChevronRight /> : <ChevronDown />}
                    </button>
                  ) : (
                    <i />
                  )}
                  <button
                    role="checkbox"
                    aria-checked={all || (n ? "mixed" : false)}
                    title={e.path}
                    onClick={() => toggle(e, !all)}
                  >
                    <i>{all ? <Check /> : n ? <Minus /> : null}</i>
                    {e.folder ? <Folder /> : <Kind file={e.path} />}
                    <span>
                      {e.index ? e.path.split("/").pop() : "Выбрать всё"}
                    </span>
                    {!e.folder && <small>{unit(e.size)}</small>}
                  </button>
                  {!e.folder && (
                    <button title="Предпросмотр" onClick={() => preview(e)}>
                      <Eye />
                    </button>
                  )}
                </div>
              );
            })}
          </div>
          <small>
            Файлов выбрано · {files.length} ·{" "}
            {unit(files.reduce((a, e) => a + e.size, 0))}
          </small>
          {error && <small className="error">{error}</small>}
          <button
            disabled={busy || !picked.size}
            onClick={() => {
              wait(true);
              invoke("download_selected", { id: item.id, indices: [...picked] })
                .then(finish)
                .catch((e) => {
                  wait(false);
                  fail(String(e));
                });
            }}
          >
            Скачать выбранное
          </button>
        </>
      )}
    </>
  );
}

function Preview({
  item,
  entry,
  close,
}: {
  item: LibraryItem;
  entry: Entry;
  close: () => void;
}) {
  const [active, start] = useState(false),
    [error, fail] = useState(""),
    [text, render] = useState(""),
    [url, source] = useState(""),
    [mime, type] = useState(""),
    [done, progress] = useState(0),
    [token, key] = useState(""),
    [more, ask] = useState(false);
  const ext = entry.path.split(".").pop()?.toLowerCase() || "";
  const image = /^(png|jpe?g|gif|webp)$/.test(ext),
    plain = /^(txt|log|csv|md)$/.test(ext),
    media = /^(mp4|m4v|webm|mp3|wav|flac|ogg|m4a)$/.test(ext);
  const size = plain ? Math.min(entry.size, 65536) : entry.size;
  useEffect(() => {
    if (!active) return;
    let live = true,
      t = "",
      object = "",
      timer = 0;
    const stop = () => invoke("stop_preview", { token: t }).catch(() => {});
    async function begin() {
      const [id, kind, length] = await invoke<[string, string, number]>(
        "start_preview",
        { id: item.id, index: entry.index },
      );
      t = id;
      if (!live) {
        stop();
        return;
      }
      key(id);
      type(kind);
      if (media) {
        source(convertFileSrc(id, "yeetmedia"));
        timer = window.setInterval(() => {
          invoke<number>("preview_budget", { token: id, more: false })
            .then((left) => {
              if (live) ask(left === 0);
            })
            .catch(() => {});
        }, 700);
        return;
      }
      const chunks: ArrayBuffer[] = [];
      for (let offset = 0; offset < size && live;) {
        const chunk = await invoke<ArrayBuffer>("read_preview", {
          token: id,
          offset,
        });
        if (!live) return;
        if (!chunk.byteLength || length !== entry.size)
          throw Error("Неполный ответ источника");
        chunks.push(chunk);
        offset += chunk.byteLength;
        progress(offset);
      }
      stop();
      if (plain)
        render(new TextDecoder("utf-8", { fatal: true }).decode(chunks[0]));
      else {
        object = URL.createObjectURL(new Blob(chunks, { type: kind }));
        source(object);
      }
    }
    begin().catch((e) => {
      if (t) stop();
      if (live)
        fail(
          e instanceof TypeError
            ? "Для этого формата требуется скачивание."
            : String(e),
        );
    });
    return () => {
      live = false;
      clearInterval(timer);
      if (t) stop();
      if (object) URL.revokeObjectURL(object);
    };
  }, [active, item.id, entry.index]);
  const events = {
    controls: true,
    preload: "metadata",
    src: url,
    onError: () =>
      fail("Источник недоступен или формат требует полного скачивания."),
    onProgress: (e: React.SyntheticEvent<HTMLMediaElement>) => {
      const el = e.currentTarget;
      if (!Number.isFinite(el.duration) || !el.duration) return;
      let seconds = 0;
      for (let i = 0; i < el.buffered.length; i++)
        seconds += el.buffered.end(i) - el.buffered.start(i);
      progress(Math.round((size * seconds) / el.duration));
    },
  };
  return (
    <div className="remote">
      <div className="line">
        <strong>{entry.path}</strong>
        <button title="Закрыть просмотр" onClick={close}>
          <X />
        </button>
      </div>
      {error ? (
        <small className="error">{error}</small>
      ) : !active ? (
        <>
          <small>
            {plain
              ? "Текст UTF-8 · первые " + unit(size)
              : image && size <= 8388608
                ? "Изображение нужно получить целиком в память · " + unit(size)
                : media
                  ? "Буфер до 4 МБ за один шаг. Небольшой файл может загрузиться целиком."
                  : "Для этого формата или размера требуется скачивание."}
          </small>
          {(plain || media || (image && size <= 8388608)) && (
            <button onClick={() => start(true)}>
              <Eye />
              Открыть превью
            </button>
          )}
        </>
      ) : (
        <>
          {text && <pre>{text}</pre>}
          {url &&
            (image ? (
              <img
                alt={entry.path}
                src={url}
                onError={() => fail("Не удалось прочитать изображение")}
              />
            ) : mime.startsWith("video") ? (
              <video {...events} />
            ) : (
              <audio {...events} />
            ))}
          <progress max={size || 1} value={done || undefined} />
          <small>
            {media
              ? "Буфер · " + Math.round((done / size) * 100) + "%"
              : unit(done) + " из " + unit(size)}
          </small>
          {more && (
            <button
              onClick={() =>
                invoke("preview_budget", { token, more: true }).then(() =>
                  ask(false),
                )
              }
            >
              Загрузить ещё до 4 МБ
            </button>
          )}
        </>
      )}
    </div>
  );
}
