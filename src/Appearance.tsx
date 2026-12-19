import {
  Check,
  Sun,
  Moon,
  Orbit,
  Waves,
  Sparkles,
  Sunset,
  Wind,
} from "lucide-react";
import { invoke } from "@tauri-apps/api/core";
import { useEffect, useState, type CSSProperties } from "react";

const themes = [
  {
    key: "graphite",
    name: "Графит",
    icon: Orbit,
    base: "#101115",
    one: "#caff33",
    two: "#6aba1d",
    three: "#356f63",
  },
  {
    key: "black",
    name: "Полночь",
    icon: Moon,
    base: "#030406",
    one: "#c6d0ff",
    two: "#737da2",
    three: "#151a2e",
  },
  {
    key: "white",
    name: "Снег",
    icon: Sun,
    base: "#f7f9fc",
    one: "#305de5",
    two: "#89bdff",
    three: "#b4bcfb",
  },
  {
    key: "aurora",
    name: "Сияние",
    icon: Sparkles,
    base: "#100e23",
    one: "#c7a6ff",
    two: "#7651ff",
    three: "#ef58cf",
  },
  {
    key: "tide",
    name: "Прилив",
    icon: Waves,
    base: "#05161d",
    one: "#54f7d8",
    two: "#0091ec",
    three: "#68ffdb",
  },
  {
    key: "ember",
    name: "Закат",
    icon: Sunset,
    base: "#211019",
    one: "#ffbc7d",
    two: "#ff6043",
    three: "#c040a5",
  },
];
const accents = ["#caff33", "#6edcff", "#b799ff", "#ff9970", "#ff82bd"];
const deep = ["#427300", "#006896", "#6642bc", "#ab420d", "#ac2068"];
function ColorField({
  label,
  value,
  save,
}: {
  label: string;
  value: string;
  save: (hex: string) => void;
}) {
  const [draft, set] = useState(value);
  useEffect(() => set(value), [value]);
  function commit() {
    const hex = draft.trim().replace(/^#?/, "#");
    if (/^#[a-f0-9]{6}$/i.test(hex)) {
      set(hex);
      save(hex);
    } else set(value);
  }
  return (
    <div>
      <small>{label}</small>
      <div className="hex">
        <input
          type="color"
          aria-label={label}
          value={value}
          onChange={(e) => save(e.target.value)}
        />
        <input
          aria-label={label + " HEX"}
          value={draft}
          maxLength={7}
          onChange={(e) => set(e.target.value)}
          onBlur={commit}
          onKeyDown={(e) => {
            if (e.key === "Enter") e.currentTarget.blur();
          }}
        />
      </div>
    </div>
  );
}
export function useAppearance() {
  const [key, set] = useState(localStorage.yeetTheme || "graphite");
  const [motion, toggle] = useState(localStorage.motion !== "off");
  const [custom, tint] = useState(
    localStorage["accent-" + key] ||
      (key === "graphite" && localStorage.accent) ||
      "",
  );
  const theme = themes.find((t) => t.key === key) || themes[0];
  const lime =
    key === "white"
      ? deep[accents.indexOf(custom)] || theme.one
      : custom || theme.one;
  type ThemeOptions = {
    accent?: string;
    base?: string;
    panel?: string;
    gradient?: string;
    edge?: string;
    opacity?: number;
    blur?: number;
    effects?: number;
  };
  const [style, change] = useState<Record<string, ThemeOptions>>(() =>
    JSON.parse(localStorage.yeetSurface || "{}"),
  );
  const [photo, background] = useState("");
  useEffect(() => {
    function sync(e: StorageEvent) {
      if (e.key === "motion") toggle(localStorage.motion !== "off");
      if (e.key === "yeetSurface")
        change(JSON.parse(localStorage.yeetSurface || "{}"));
      if (
        e.key === "yeetTheme" ||
        e.key === "accent" ||
        e.key?.startsWith("accent-")
      ) {
        const theme = localStorage.yeetTheme || "graphite";
        set(theme);
        tint(
          localStorage["accent-" + theme] ||
            (theme === "graphite" && localStorage.accent) ||
            "",
        );
      }
    }
    window.addEventListener("storage", sync);
    return () => window.removeEventListener("storage", sync);
  }, []);
  const current = style[key] || {};
  function update(options: ThemeOptions, reset = false) {
    const next = { ...style, [key]: reset ? {} : { ...current, ...options } };
    change(next);
    localStorage.yeetSurface = JSON.stringify(next);
  }
  useEffect(() => {
    invoke<string>("local_media", { key: "background" })
      .then((s) => {
        if (typeof s === "string" && s.startsWith("data:image/")) background(s);
      })
      .catch(() => {});
  }, []);
  const light = key === "white";
  function safe(color: string, bright: boolean) {
    const values = color
      .slice(1)
      .match(/../g)
      ?.map((v) => parseInt(v, 16) / 255) ?? [0, 0, 0];
    function luminance() {
      return values.reduce(
        (n, x, i) =>
          n +
          [0.2126, 0.7152, 0.0722][i] *
            (x <= 0.04045 ? x / 12.92 : ((x + 0.055) / 1.055) ** 2.4),
        0,
      );
    }
    for (
      let i = 0;
      i < 20 && (bright ? luminance() < 0.46 : luminance() > 0.08);
      i++
    )
      for (let j = 0; j < 3; j++)
        values[j] = bright
          ? values[j] + (1 - values[j]) * 0.12
          : values[j] * 0.88;
    return (
      "#" +
      values
        .map((x) =>
          Math.round(x * 255)
            .toString(16)
            .padStart(2, "0"),
        )
        .join("")
    );
  }
  const base = current.base ? safe(current.base, light) : theme.base;
  const props = {
    "data-theme": theme.key,
    "data-motion": motion ? "on" : "off",
    style: {
      "--lime": current.accent ? safe(current.accent, !light) : lime,
      "--base": base,
      "--panel": current.panel ? safe(current.panel, light) : undefined,
      "--layer":
        current.opacity != null
          ? "color-mix(in srgb,var(--panel) " +
            current.opacity +
            "%,transparent)"
          : undefined,
      "--wave": current.gradient || theme.two,
      "--wall": photo ? 'url("' + photo + '")' : undefined,
      "--blur": (current.blur ?? 0) + "px",
      "--effects":
        current.effects != null ? String(current.effects / 100) : undefined,
      "--edge": current.edge || theme.three,
    } as CSSProperties,
  };
  const picker = (
    <div className="theme-picker">
      <div className="theme-grid">
        {themes.map((t) => (
          <button
            key={t.key}
            aria-pressed={t.key === key}
            onClick={() => {
              localStorage.yeetTheme = t.key;
              set(t.key);
              tint(localStorage["accent-" + t.key] || "");
            }}
          >
            <span
              style={{
                background:
                  "radial-gradient(ellipse at 90% 115%, " +
                  t.three +
                  " 0%, transparent 58%),linear-gradient(145deg," +
                  t.base +
                  " 38%, " +
                  t.two +
                  ")",
                color: t.one,
              }}
            >
              <t.icon />
              <svg viewBox="0 0 160 60" preserveAspectRatio="none">
                {Array.from({ length: 8 }, (_, i) => (
                  <path
                    key={i}
                    d={
                      "M0 " +
                      (37 + i * 3) +
                      " Q55 " +
                      i * 6 +
                      " 95 36 T160 " +
                      i * 5
                    }
                    stroke="currentColor"
                    fill="none"
                    opacity=".52"
                  />
                ))}
              </svg>
            </span>
            <b>
              {t.name}
              {t.key === key && <Check size={16} />}
            </b>
          </button>
        ))}
      </div>
      <div className="line accentline">
        Акцент{" "}
        <button
          className="auto"
          aria-pressed={!custom && !current.accent}
          onClick={() => {
            update({ accent: undefined });
            tint("");
            localStorage["accent-" + key] = "";
            if (key === "graphite") localStorage.removeItem("accent");
          }}
        >
          Авто
        </button>
        {accents.map((c, i) => (
          <button
            key={c}
            aria-label={
              ["Лайм", "Голубой", "Сиреневый", "Персиковый", "Розовый"][i]
            }
            style={{ background: c }}
            onClick={() => {
              update({ accent: undefined });
              tint((localStorage["accent-" + key] = c));
            }}
          >
            {!current.accent && custom === c && <Check />}
          </button>
        ))}
      </div>
      <section className="more">
        <h3>Фон и цвета</h3>
        <div className="swatches">
          {(["accent", "base", "panel", "gradient", "edge"] as const).map(
            (field, i) => (
              <ColorField
                key={field}
                label={
                  ["Акцент", "Фон", "Карточки", "Градиент 1", "Градиент 2"][i]
                }
                value={
                  current[field] ||
                  [
                    lime,
                    theme.base,
                    light
                      ? "#ffffff"
                      : "#" +
                        base
                          .slice(1)
                          .match(/../g)!
                          .map((x) =>
                            Math.round(parseInt(x, 16) * 0.94 + 255 * 0.06)
                              .toString(16)
                              .padStart(2, "0"),
                          )
                          .join(""),
                    theme.two,
                    theme.three,
                  ][i]
                }
                save={(value) => update({ [field]: value })}
              />
            ),
          )}
        </div>
        <div className="sample">
          <span>Предпросмотр</span>
        </div>
        <small>Цвета автоматически корректируются для читаемости текста.</small>
        {(["opacity", "blur", "effects"] as const).map((field, i) => {
          const v =
            current[field] ??
            [
              light ? 73 : 64,
              0,
              light ? 12 : ["graphite", "black"].includes(key) ? 8 : 38,
            ][i];
          return (
            <label key={field} className="line">
              <span className="grow">
                {
                  [
                    "Прозрачность карточек",
                    "Размытие фона",
                    "Интенсивность эффектов",
                  ][i]
                }
              </span>
              <input
                type="range"
                min={0}
                max={[50, 22, 100][i]}
                value={i ? v : 100 - v}
                onChange={(e) =>
                  update({
                    [field]: i ? +e.target.value : 100 - Number(e.target.value),
                  })
                }
              />
              <output>
                {i ? v : 100 - v}
                {i === 1 ? " px" : "%"}
              </output>
            </label>
          );
        })}
        <div className="line">
          <label className="portrait">
            Выбрать фон
            <input
              hidden
              type="file"
              accept="image/png,image/jpeg,image/webp"
              onChange={(e) => {
                const f = e.target.files?.[0];
                if (!f) return;
                if (f.size > 16 * 1024 * 1024)
                  return alert("Выберите изображение до 16 МБ");
                const reader = new FileReader();
                reader.onload = () => {
                  const value = String(reader.result);
                  invoke("local_media", { key: "background", value })
                    .then(() => background(value))
                    .catch(alert);
                };
                reader.readAsDataURL(f);
              }}
            />
          </label>
          {photo && (
            <button
              onClick={() =>
                invoke("local_media", { key: "background", value: "" })
                  .then(() => background(""))
                  .catch(alert)
              }
            >
              Убрать фон
            </button>
          )}
          <button
            style={{ marginLeft: "auto" }}
            onClick={() => {
              update({}, true);
              background("");
              invoke("local_media", { key: "background", value: "" });
              tint("");
              localStorage.removeItem("accent-" + key);
              if (key === "graphite") localStorage.removeItem("accent");
              localStorage.motion = "on";
              toggle(true);
            }}
          >
            Сбросить
          </button>
        </div>
      </section>
      <button
        className="motion"
        role="switch"
        aria-checked={motion}
        onClick={() => {
          localStorage.motion = motion ? "off" : "on";
          toggle(!motion);
        }}
      >
        <Wind /> Плавные анимации <span />
      </button>
    </div>
  );
  return { props, picker };
}

export function Ribbons() {
  return (
    <svg
      aria-hidden
      className="ribbons"
      viewBox="0 0 1100 680"
      preserveAspectRatio="none"
    >
      <defs>
        <linearGradient id="flow">
          <stop stopColor="var(--edge)" />
          <stop offset=".48" stopColor="var(--wave)" />
          <stop offset=".78" stopColor="var(--lime)" />
          <stop offset="1" stopColor="var(--edge)" />
        </linearGradient>
      </defs>
      {[0, 1].map((n) => (
        <g key={n}>
          {Array.from({ length: 26 }, (_, i) => (
            <path
              key={i}
              d={
                n === 0
                  ? "M-50 " +
                    (195 + i * 5) +
                    " C380 " +
                    (770 - i * 10) +
                    " 550 " +
                    (58 + i * 15) +
                    " 1170 " +
                    (193 - i * 6)
                  : "M-50 " +
                    (600 - i * 7) +
                    " C440 " +
                    (170 + i * 17) +
                    " 710 " +
                    (810 - i * 12) +
                    " 1170 " +
                    (352 + i * 8)
              }
              fill="none"
              stroke="url(#flow)"
              strokeWidth="1.25"
              opacity={0.14 + Math.sin((i / 26) * Math.PI) * 0.46}
            />
          ))}
        </g>
      ))}
    </svg>
  );
}

export function Flight() {
  return (
    <svg className="flight" viewBox="0 0 160 112" aria-hidden>
      <defs>
        <linearGradient id="wing" x2="1" y2="1">
          <stop stopColor="white" />
          <stop offset=".48" stopColor="var(--lime)" />
          <stop offset="1" stopColor="var(--wave)" />
        </linearGradient>
      </defs>
      <g fill="none" stroke="var(--lime)" strokeLinecap="round" strokeWidth="2">
        <path
          d="M7 73l20-8m-4 23 25-11m68 9 2 9m-6-4 10-2M41 14v10m-5-5h10"
          opacity=".55"
        />
      </g>
      <path fill="url(#wing)" d="M25 51 142 10 101 99 72 76 52 95 53 64Z" />
      <path fill="#09121f" opacity=".42" d="M53 64 142 10 70 70 52 95Z" />
      <path fill="#09121f" opacity=".64" d="M52 95 70 70 78 76Z" />
      <path
        stroke="white"
        opacity=".75"
        fill="none"
        d="M25 51 142 10 70 70 101 99"
      />
    </svg>
  );
}
