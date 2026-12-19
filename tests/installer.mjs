import { chromium } from "playwright-core";
import { resolve } from "node:path";
import assert from "node:assert/strict";
const browser = await chromium.launch({
  channel: process.env.YEET_BROWSER || "msedge",
});
try {
  const p = await browser.newPage({ viewport: { width: 520, height: 420 } });
  p.setDefaultTimeout(4000);
  await p.route("http://setup.test/**", (r) => {
    const path = new URL(r.request().url()).pathname;
    return r.fulfill({
      path: resolve(
        "installer/dist",
        path === "/" ? "index.html" : path.slice(1),
      ),
    });
  });
  await p.addInitScript(() => {
    let n = 0,
      callbacks = {},
      events = {},
      reject;
    window.__TAURI_INTERNALS__ = {
      transformCallback: (f) => {
        callbacks[++n] = f;
        return n;
      },
      invoke: async (cmd, args) => {
        if (cmd === "local_version") return "0.9.4-0";
        if (cmd === "releases")
          return ["0.9.5-1", "0.9.4", "0.9.3"].map((version) => ({
            version,
            preview: version.includes("-"),
            date: "2026-12-01T10:00:00Z",
            size: 8388608,
          }));
        if (cmd === "plugin:event|listen")
          events[args.event] = callbacks[args.handler];
        if (cmd === "install") {
          window.requested = args.version;
          events.progress({ payload: [1048576, 524288] });
          return new Promise((_, fail) => (reject = fail));
        }
        if (cmd === "cancel") reject("Загрузка отменена");
      },
    };
  });
  await p.goto("http://setup.test/");
  const choice = p.getByLabel("Версия", { exact: true });
  await p.getByText("Установлена 0.9.4-0").waitFor();
  assert.equal(await choice.inputValue(), "0.9.4");
  await choice.selectOption("0.9.3");
  assert.equal(await choice.inputValue(), "0.9.3");
  await p.getByText("Preview", { exact: true }).click();
  assert.equal(await choice.inputValue(), "0.9.5-1");
  await p.getByText("Обновить YEET").click();
  await p.getByText(/0.5 МБ\/с.*14 с/).waitFor();
  assert.equal(await p.evaluate(() => window.requested), "0.9.5-1");
  await p.getByText("Отменить").click();
  await p.getByText("Загрузка отменена").waitFor();
  assert(
    await p.evaluate(
      () =>
        document.body.scrollHeight <= 420 && document.body.scrollWidth <= 520,
    ),
  );
  console.log(
    "PASS mock installer channel, version, progress, ETA, cancellation and layout",
  );
} finally {
  await browser.close();
}
