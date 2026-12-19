// Stages files locally. Does not publish a release or change Git.
import {
  readFileSync,
  readdirSync,
  mkdirSync,
  writeFileSync,
  copyFileSync,
  constants,
} from "node:fs";
import { createHash } from "node:crypto";
import { resolve, join } from "node:path";
const root = resolve(process.argv[2] || "target/release-assets");
const { version } = JSON.parse(readFileSync("src-tauri/tauri.conf.json"));
const notes = readFileSync("CHANGELOG.md", "utf8")
  .replace(/\r\n/g, "\n")
  .split("## " + version + "\n")[1]
  ?.split("\n## ")[0]
  .trim();
if (!notes) throw new Error("Missing changelog for " + version);
const files = readdirSync(root, { recursive: true }).filter(
  (x) => !x.startsWith("ready"),
);
const output = join(root, "ready");
const platforms = {};
mkdirSync(output, { recursive: true });
for (const [platform, suffix] of [
  ["windows-x86_64", "-setup.exe"],
  ["darwin-aarch64", ".app.tar.gz"],
]) {
  const choices = files.filter((f) => f.endsWith(suffix));
  if (!choices.length && platform === "darwin-aarch64") continue;
  if (choices.length !== 1) throw new Error("Expected one " + suffix);
  const src = join(root, choices[0]);
  const signature = readFileSync(src + ".sig", "utf8").trim();
  const trusted = Buffer.from(signature, "base64")
    .toString()
    .split("\n")
    .find((x) => x.startsWith("trusted comment:"));
  if (!trusted?.split("\t").includes("version:" + version))
    throw new Error("Signed version mismatch");
  const dest = "Yeet-" + version + "-" + platform + suffix;
  copyFileSync(src, join(output, dest), constants.COPYFILE_EXCL);
  copyFileSync(
    src + ".sig",
    join(output, dest + ".sig"),
    constants.COPYFILE_EXCL,
  );
  platforms[platform] = {
    signature,
    url:
      "https://github.com/Sefraes/Yeet/releases/download/v" +
      version +
      "/" +
      dest,
  };
}
for (const name of ["YEET-Installer.exe", "YEET-Installer.exe.sig"]) {
  const matches = files.filter(
    (f) => f.replaceAll("\\", "/").split("/").pop() === name,
  );
  if (matches.length !== 1) throw Error("Expected one " + name);
  copyFileSync(
    join(root, matches[0]),
    join(output, name),
    constants.COPYFILE_EXCL,
  );
}
writeFileSync(
  join(output, "latest.json"),
  JSON.stringify(
    { version, notes, pub_date: new Date().toISOString(), platforms },
    null,
    2,
  ),
  { flag: "wx" },
);

const sums = readdirSync(output)
  .sort()
  .map(
    (name) =>
      createHash("sha256")
        .update(readFileSync(join(output, name)))
        .digest("hex") +
      "  " +
      name,
  );
writeFileSync(join(output, "SHA256SUMS.txt"), sums.join("\n") + "\n", {
  flag: "wx",
});
