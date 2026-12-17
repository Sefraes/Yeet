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
import { useState, type CSSProperties } from "react";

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
  const props = {
    "data-theme": theme.key,
    "data-motion": motion ? "on" : "off",
    style: {
      "--lime": lime,
      "--base": theme.base,
      "--wave": theme.two,
      "--edge": theme.three,
    } as CSSProperties,
  };
  const picker = (
    <div className="theme-picker">
      <h2>Оформление</h2>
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
          aria-pressed={!custom}
          onClick={() => {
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
            onClick={() => tint((localStorage["accent-" + key] = c))}
          >
            {custom === c && <Check />}
          </button>
        ))}
      </div>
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
