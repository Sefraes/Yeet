import { chromium } from "playwright-core";
import { strict as assert } from "node:assert";
import { resolve } from "node:path";
import {
  publicationId,
  appBase,
  webBase,
  shareLink,
} from "../links/publication.js";
const id = "ab99".repeat(16);
for (const base of [appBase, webBase]) {
  assert.equal(publicationId(" " + base + id + " "), id);
  assert.equal(shareLink(id), webBase + id);
  for (const extra of [
    "",
    id.slice(1),
    id + "b",
    id + "?download",
    id + "/",
    "z".repeat(64),
    "../" + id,
  ])
    assert.equal(publicationId(base + extra), undefined);
}
assert.equal(
  publicationId(webBase.replace(".io", ".io.invalid") + id),
  undefined,
);
const b = await chromium.launch({
  channel: process.env.YEET_BROWSER || "msedge",
});
try {
  const page = await b.newPage({ viewport: { width: 390, height: 750 } });
  const origin = webBase.split("#")[0];
  await page.route("**/*", (route) => {
    const url = route.request().url();
    assert(url.startsWith(origin) && !url.includes(id));
    return route.fulfill({
      path: resolve("links", url.slice(origin.length) || "index.html"),
    });
  });
  await page.goto(webBase + id);
  const launch = page.locator("#launch");
  assert.equal(await launch.getAttribute("href"), appBase + id);
  assert(await launch.isVisible());
  assert(await page.locator("#download").isVisible());
  assert.match(await page.locator("#download").getAttribute("href"), /latest\/download\/YEET-Installer\.exe$/);
  assert(!(await page.locator("head").innerHTML()).includes(id));
  assert(await page.evaluate(() => document.body.scrollWidth <= innerWidth));
  if (process.env.YEET_SCREENSHOTS)
    await page.screenshot({ path: "target/quality-931/links.png" });
  await page.goto(webBase + "bad");
  await launch.waitFor({ state: "hidden", timeout: 2000 });
  assert.equal(await launch.getAttribute("href"), null);
  console.log(
    "PASS full IDs, both link formats, invalid inputs, static page, private fragment, mobile layout",
  );
} finally {
  await b.close();
}
