import { chromium } from "playwright-core";
import { resolve } from "node:path";
import { strict as assert } from "node:assert";
const b = await chromium.launch({
  channel: process.env.YEET_BROWSER || "msedge",
  headless: true,
});
try {
  const page = await b.newPage({
    viewport: { width: 850, height: 620 },
    deviceScaleFactor: Number(process.env.YEET_DPR || 1),
  });
  page.setDefaultTimeout(3500);
  const errors = [];
  page.on("pageerror", (e) => errors.push(String(e)));
  await page.route("http://yeet.test/**", (r) => {
    const p = new URL(r.request().url()).pathname;
    return r.fulfill({
      path: resolve("dist", p === "/" ? "index.html" : p.substring(1)),
    });
  });
  await page.addInitScript(() => {
    const contacts = { abc: "Сергей", def: "Вика", xyz: "Денис" };
    const library = ["", "loading", "paused", "shared", "done", "waiting"].map(
      (status, i) => ({
        id: i === 0 ? "a".repeat(64) : String(i),
        managed: i === 0,
        available: true,
        visibility: "friends",
        description: "Тестовая публикация",
        name: [
          "Фотографии",
          "Наш проект",
          "Исходные материалы",
          "Общий архив.zip",
          "Черновик.txt",
          "Декабрь",
        ][i],
        folder: i < 3,
        author: "abc",
        size: 11111111,
        done: 3333333,
        sources: 2,
        status,
        error: "",
        seed: true,
        seen: 200 - i,
      }),
    );
    window.library = library;
    window.calls = [];
    let n = 0;
    const callbacks = {};
    window.events = {};
    window.__TAURI_INTERNALS__ = {
      metadata: {
        currentWindow: { label: location.search === "?mini" ? "mini" : "main" },
        currentWebview: { label: "main" },
      },
      transformCallback: (fn) => {
        callbacks[++n] = fn;
        return n;
      },
      unregisterCallback: () => {},
      invoke: async (cmd, args) => {
        window.calls.push([cmd, args]);
        if (cmd === "plugin:event|listen")
          window.events[args.event] = callbacks[args.handler];
        if (cmd === "snapshot")
          return {
            contacts,
            session_ready: true,
            account: {
              configured: true,
              signed: true,
              offline: false,
              name: "Маша",
              username: "masha",
              blocked: [],
              people: [
                {
                  name: "Сергей",
                  username: "sergey",
                  devices: ["abc"],
                  relation: "friend",
                },
              ],
            },
            drive: { denied: [], participate: false, stats: [] },
            id: "mine",
            ...window.networkFixture,
            error: "",
            pictures: {},
            latest: {},
            online: { abc: true, def: false, xyz: true },
            active: window.jobs || [],
            history: window.completed || [],
            folder: "C:/Downloads",
            code: "",
            lan: "",
          };
        if (cmd === "publication_files") return [
          {index:0,path:"folder",folder:true,size:0},
          {index:1,path:"nested",folder:true,size:0},
          {index:2,path:"nested/a.txt",folder:false,size:512},
          {index:3,path:"b.txt",folder:false,size:1024}
        ];
        if (cmd === "library_items") return library;
        if (cmd === "received_file")
          return args.mode === "preview" ? window.preview : "";
        if (cmd === "messages")
          return (
            window.rows || [
              {
                key: 1,
                mine: false,
                time: 999,
                text: "Привет! Вот фотографии.",
              },
              { key: 2, mine: false, time: 1000, text: "Всё здесь" },
              { key: 3, mine: true, time: 1002, text: "Спасибо!" },
            ]
          );
        return 1;
      },
    };
    localStorage.motion = "off";
  });
  await page.goto("http://yeet.test/");
  const click = (s) =>
    page.locator("aside button").filter({ hasText: s }).first().click();
  await page.locator(".hero").first().waitFor();
  if(process.env.YEET_NETWORK_ONLY){
    await page.evaluate(()=>{
      Object.defineProperty(navigator,"clipboard",{value:{writeText:async text=>{window.report=text}}});
      window.networkFixture={relay:"online",relay_only:true,last_probe:"relay"};
      window.events["yeet-changed"]({});
    });
    await page.locator(".profile").first().click();
    await page.getByText("Сеть и интеграция",{exact:true}).first().click();
    const status=page.locator(".network-status");
    await status.getByText("Через relay",{exact:true}).waitFor();
    await status.getByRole("button").click();
    const report=await page.evaluate(()=>window.report);
    assert(report.includes("Только relay")&&report.includes("Подключён"));
    assert(!/abc|mine|Сергей|masha|Downloads/.test(report));
    await page.evaluate(()=>{
      window.networkFixture={relay:"unavailable",last_probe:"timeout",online:{},error:"secret-token C:/private 192.168.1.1"};
      window.events["yeet-changed"]({});
    });
    await status.getByText(/не ответил вовремя/).waitFor();
    await status.getByRole("button").click();
    assert(!/secret|private|192\.168/.test(await page.evaluate(()=>window.report)));
    assert(await status.evaluate(e=>e.scrollWidth<=e.clientWidth));
    assert.deepEqual(errors,[]);
    console.log("PASS network status, relay-only, timeout, report privacy");
  } else {
  if (process.env.YEET_SCREENSHOTS)
    await page.screenshot({ path: "target/quality-931/home.png" });
  for (const name of [
    "Главная",
    "Общий диск",
    "Активность",
    "Друзья",
    "Игры",
    "Передачи",
  ]) {
    await click(name);
    await page.locator("h1", { hasText: name }).waitFor();
  }
  await click("Друзья");
  await page.locator(".buddy").filter({hasText:"Вика"}).click({button:"right"});
  await page.getByText("Закрепить",{exact:true}).click();
  assert.equal(await page.locator(".friends button").first().getAttribute("data-peer"),"def");
  await click("Активность");
  await page.locator(".news").getByText("Превью",{exact:true}).click();
  await page.getByText("Открыть превью").waitFor();
  await click("Игры");
  await page.getByText("Игры друзей",{exact:true}).first().click();
  await page.getByText("Опубликовать игру",{exact:true}).click();
  const desc=page.getByPlaceholder("Описание",{exact:true});
  for (const prop of ["backgroundColor","borderRadius","fontFamily","fontSize","color","padding"]) {
    assert.equal(await desc.evaluate((e,k)=>getComputedStyle(e)[k],prop),await page.getByPlaceholder("Название",{exact:true}).evaluate((e,k)=>getComputedStyle(e)[k],prop));
  }
  await desc.fill("Тест");
  assert(await page.getByText("Опубликовать для друзей").isDisabled());
  await click("Общий диск");
  await page.locator(".disk").first().click({button:"right"});
  await page.locator(".friend-menu").getByText("Скопировать имя").waitFor();
  await page.keyboard.press("Escape");
  await page.getByText("Выбрать", { exact: true }).first().click();
  await page.getByTitle("nested",{exact:true}).click();
  assert(await page.getByText("Файлов выбрано · 1 · 512 Б").isVisible());
  await page.getByText("Всю папку в очередь").click();
  await click("Общий диск");
  await page.getByText("Опубликовать", { exact: true }).click();
  await page.locator(".publish").waitFor();
  await page.keyboard.press("Escape");
  for (const [i, t] of [
    "Графит",
    "Полночь",
    "Снег",
    "Сияние",
    "Прилив",
    "Закат",
  ].entries()) {
    await click("Оформление");
    await page.locator(".theme-grid").getByText(t, { exact: true }).click();
    await page.getByLabel("Голубой", { exact: true }).click();
    await page.keyboard.press("Escape");
    assert.equal(
      await page.locator(".app").getAttribute("data-theme"),
      ["graphite", "black", "white", "aurora", "tide", "ember"][i],
    );
    assert.equal(
      await page
        .locator(".app")
        .evaluate((e) => e.style.getPropertyValue("--lime")),
      i === 2 ? "#006896" : "#6edcff",
    );
    assert(
      await page.evaluate(() =>
        [...document.querySelectorAll("main,aside")].every(
          (e) => e.scrollWidth <= e.clientWidth + 1,
        ),
      ),
    );
    if (i === 2)
      if (process.env.YEET_SCREENSHOTS)
        await page.screenshot({ path: "target/quality-931/disk.png" });
  }
  await click("Сергей");
  await page.locator(".conversation").waitFor();
  assert.equal(await page.locator(".friends .chosen").getAttribute("data-peer"),"abc");
  await page.getByLabel("Доставлено",{exact:true}).first().waitFor();
  await page.evaluate(() =>
    window.events["tauri://drag-drop"]({
      payload: { paths: ["example.txt"], position: { x: 400, y: 310 } },
    }),
  );
  await page.locator(".pending").getByText("example.txt").waitFor();
  await page.keyboard.press("Escape");
  const calls = await page.evaluate(() => window.calls);
  assert.equal(calls.filter(([cmd]) => cmd === "snapshot").length, 1);
  assert.deepEqual(
    calls.filter(([cmd]) => cmd === "library_action").map((x) => x[1].action),
    ["download"],
  );
  await page.evaluate(() => window.events["yeet-changed"]({}));
  assert.equal(
    await page.evaluate(
      () => window.calls.filter(([cmd]) => cmd === "snapshot").length,
    ),
    2,
  );
  assert.equal(await page.locator(".entry.grouped").count(), 1);
  if (process.env.YEET_SCREENSHOTS)
    await page.screenshot({ path: "target/quality-931/chat.png" });
  await page.locator("[data-peer=abc]").first().click({ button: "right" });
  await page.getByText("Разрешения", { exact: true }).click();
  await page.getByLabel("Доступ к моим публикациям в каталоге").click();
  assert(
    await page.evaluate(() =>
      window.calls.some(
        ([op, args]) => op === "drive" && args.data.allow === false,
      ),
    ),
  );
  await page.keyboard.press("Escape");
  await page.evaluate(() =>
    window.events["yeet-link"]({
      payload: "yeet://publication/" + "a".repeat(64),
    }),
  );
  await page.locator(".publication").waitFor();
  assert.equal(
    await page.evaluate(
      () => window.calls.filter(([cmd]) => cmd === "library_action").length,
    ),
    1,
  );
  await page.keyboard.press("Escape");
  await page.evaluate(() =>
    window.events["yeet-update"]({
      payload: { phase: "ready", done: 8192, version: "0.9.5", notes: "Тест" },
    }),
  );
  await page.locator(".update-pill").click();
  await page
    .getByText("Установка станет доступна после завершения передач")
    .waitFor();
  await page.evaluate(() => {
    window.library[1].status = "done";
    window.events["yeet-changed"]({});
  });
  await page.locator(".update .primary").click();
  assert(
    !(await page.evaluate(() =>
      window.calls.some(([cmd]) => cmd === "install_update"),
    )),
  );
  await page.keyboard.press("Escape");
  await click("Оформление");
  await page.getByText("Фон и цвета", { exact: true }).waitFor();
  assert.equal(await page.locator(".more input[type=range]").count(), 3);
  await page.keyboard.press("Escape");
  await page.locator(".profile").first().click();
  await page.getByText("Звуки", { exact: true }).first().click();
  assert.equal(await page.locator(".sound").count(), 8);
  await page.keyboard.press("Escape");
  await click("Главная");
  await click("Активность");
  await page.getByText("Рейтинг друзей",{exact:true}).click();
  await page.getByText("Участвовать в рейтинге").waitFor();
  await page.keyboard.press("Escape");
  await click("Общий диск");
  const input = page.getByPlaceholder("Файл, друг или ссылка YEET");
  const base = "https://sefraes.github.io/Yeet/#publication/";
  await input.fill(base + "a".repeat(64));
  await input.press("Enter");
  await page.locator(".publication").waitFor();
  await page.keyboard.press("Escape");
  await input.fill(base + "b".repeat(64));
  await input.press("Enter");
  await page.getByText(/Публикация удалена или недоступна/).waitFor();
  await page.evaluate(() => {
    const noon = new Date(2026, 1, 1, 12).getTime() / 1000;
    window.rows = Array.from({ length: 140 }, (_, i) => ({
      key: i + 20,
      mine: i % 4 < 2,
      time: noon + i * 15 + (i > 132 ? 86400 : 0),
      text:
        i === 136
          ? "https://example.net/" + "a".repeat(140)
          : [
              "Привет! Ты получил исходники?",
              "Я добавил второй архив",
              "Да, всё открывается",
              "Сейчас отправлю фотографии",
            ][i % 4],
    }));
    window.jobs = [
      {
        token: 9001,
        peer: "abc",
        incoming: false,
        status: "transfer",
        file: "Фотографии_из_путешествия_очень_длинное_название_без_пробелов_2026_исходники.zip",
        size: 1073741824,
        done: 536870912,
        speed: 13107200,
        elapsed: 41,
        samples: [0, 1, 2],
        peak: 2,
        message: "",
        route: "P2P",
      },
    ];
    window.completed = [
      {
        ...window.jobs[0],
        file: "Фото.png",
        size: 4000,
        finished: noon + 88600,
        incoming: true,
        status: "done",
        token: 9002,
      },
    ];
    const canvas = document.createElement("canvas");
    canvas.width = 160;
    canvas.height = 100;
    const c = canvas.getContext("2d");
    const gradient = c.createLinearGradient(0, 0, 160, 100);
    gradient.addColorStop(0, "#6642bc");
    gradient.addColorStop(1, "#e89466");
    c.fillStyle = gradient;
    c.fillRect(0, 0, 160, 100);
    window.preview = canvas.toDataURL();
    window.events["yeet-changed"]({});
  });
  await click("Сергей");
  const box = page.locator(".bubbles");
  await page.locator(".thread img").waitFor();
  await page.waitForFunction(
    () => document.querySelector(".thread img")?.naturalWidth > 0,
  );
  assert.equal(await page.locator(".bubble").count(), 140);
  assert.equal(await page.locator(".day").count(), 2);
  assert(
    await box.evaluate(
      (e) => e.scrollHeight - e.scrollTop - e.clientHeight < 10,
    ),
  );
  await page.locator(".thread .transfer-card progress").waitFor();
  await page.locator(".inline-link").click({ button: "right" });
  await page.getByText("Копировать ссылку", { exact: true }).waitFor();
  await page.keyboard.press("Escape");
  await box.evaluate((e) => (e.scrollTop = 215));
  await page.waitForTimeout(100);
  await page.evaluate(() => {
    window.jobs[0].done = 805306368;
    window.events["yeet-changed"]({});
  });
  await page
    .locator(".file-status")
    .getByText(/75%/)
    .or(page.getByText(/75%/))
    .first()
    .waitFor();
  assert(Math.abs((await box.evaluate((e) => e.scrollTop)) - 215) < 2);
  await box.evaluate((e) => (e.scrollTop = e.scrollHeight));
  const sizes = [
    [850, 620],
    [1100, 750],
    [1280, 800],
    [1920, 1080],
  ];
  for (const [width, height] of sizes) {
    await page.setViewportSize({ width, height });
    for (let i = 0; i < 6; i++) {
      await click("Оформление");
      await page.locator(".theme-grid button").nth(i).click();
      await page.locator(".accentline .auto").click();
      if (width === 850)
        for (let k = 0; k < 8; k++) {
          await page.locator(".settings-nav button").nth(k).click();
          assert(
            await page
              .locator(".settings-body")
              .evaluate((e) => e.scrollWidth <= e.clientWidth + 1),
            "settings " + k + " theme " + i,
          );
        }
      await page.keyboard.press("Escape");
      await page.waitForTimeout(50);
      assert(
        await page.evaluate(() =>
          [
            ...document.querySelectorAll(
              ".thread,.composer,.bubbles,.transfer-card,main,aside",
            ),
          ].every((e) => e.scrollWidth <= e.clientWidth + 1),
        ),
        "overflow " + width + " " + i,
      );
      assert(
        await box.evaluate(
          (e) => e.scrollHeight - e.scrollTop - e.clientHeight < 10,
        ),
        "scroll " + width + " " + i,
      );
      if (process.env.YEET_SCREENSHOTS && width === 1100 && i === 3)
        await page.screenshot({ path: "target/quality-931/active.png" });
    }
  }
  await click("Оформление");
  await page
    .locator(".settings-body")
    .evaluate((e) => (e.scrollTop = e.scrollHeight));
  assert(
    await page
      .locator(".settings-body")
      .evaluate(
        (e) =>
          Math.abs(
            e.getBoundingClientRect().top -
              e.querySelector("h2").getBoundingClientRect().top,
          ) < 2,
      ),
  );
  const hex = page.getByLabel("Градиент 2 HEX");
  await hex.fill("#ddeeaa");
  await hex.press("Enter");
  assert.equal(
    await page
      .locator(".app")
      .evaluate((e) => e.style.getPropertyValue("--edge")),
    "#ddeeaa",
  );
  await page.locator(".more input[type=range]").first().fill("27");
  assert(
    (
      await page
        .locator(".app")
        .evaluate((e) => e.style.getPropertyValue("--layer"))
    ).includes("73%"),
  );
  await page.locator(".settings-nav button").last().click();
  for (const phase of ["checking", "error", "current", "download", "ready"]) {
    await page.evaluate(
      (phase) =>
        window.events["yeet-update"]({
          payload: {
            phase,
            message: "Ошибка проверки",
            version: ["download", "ready"].includes(phase)
              ? "0.9.4"
              : undefined,
            done: 32,
            total: 100,
            notes: "Обновление",
          },
        }),
      phase,
    );
    if (phase === "checking")
      assert(await page.locator(".update-status button").isDisabled());
    if (phase === "error") await page.getByText("Ошибка проверки").waitFor();
    if (phase === "current")
      await page.getByText("Установлена актуальная версия").waitFor();
    if (phase === "download") await page.locator(".update progress").waitFor();
    if (phase === "ready")
      await page.getByText(/Установка станет доступна/).waitFor();
  }
  console.log(
    "PASS 24 chat layouts, eight categories, scroll, long link, image preview, updates, HTTPS ACL path",
  );
  await page.setViewportSize({ width: 356, height: 420 });
  await page.goto("http://yeet.test/?mini");
  await page.locator(".mini-window progress").first().waitFor();
  await page
    .locator(".mini-window progress")
    .first()
    .locator("..")
    .getByRole("button")
    .first()
    .click();
  assert(
    await page.evaluate(() =>
      window.calls.some(
        ([op, args]) => op === "library_action" && args.action === "pause",
      ),
    ),
  );
  if (process.env.YEET_SCREENSHOTS)
    await page.screenshot({ path: "target/quality-931/mini.png" });
  assert.deepEqual(errors, []);
  console.log(
    "PASS grouping, permissions, link consent, updater consent, custom theme",
  );
  console.log(
    "PASS six themes, accent, six pages, activity, chat, drag and drop, publish dialog, explicit download, event refresh",
  );
  }
} finally {
  await b.close();
}
