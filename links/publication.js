export const webBase = "https://sefraes.github.io/Yeet/#publication/";
export const appBase = "yeet://publication/";
export function publicationId(input) {
  const text = input.trim();
  const base = [appBase, webBase].find((b) => text.startsWith(b));
  if (!base) return;
  const id = text.slice(base.length);
  if (/^[a-f0-9]{64}$/.test(id)) return id;
}
export function shareLink(id) {
  if (publicationId(appBase + id) !== id)
    throw Error("Некорректный номер публикации");
  return webBase + id;
}
