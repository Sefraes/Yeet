import { imageSize } from "npm:image-size@2.0.2";

Deno.serve(async (req: Request) => {
  const reject = (status: number) => new Response(null, { status });
  const authorization = req.headers.get("authorization");
  const nick = req.headers.get("x-yeet-handle");
  if (req.method !== "POST" || !authorization?.startsWith("Bearer "))
    return reject(401);
  if (!nick || !/^[a-z][a-z0-9_]{2,23}$/.test(nick)) return reject(400);
  const url = Deno.env.get("SUPABASE_URL");
  const key =
    JSON.parse(Deno.env.get("SUPABASE_SECRET_KEYS") || "{}").default ||
    Deno.env.get("SUPABASE_SERVICE_ROLE_KEY");
  if (!url || !key) return reject(503);
  try {
    const auth = await fetch(url + "/auth/v1/user", {
      headers: { apikey: key, authorization },
    });
    if (!auth.ok) return reject(401);
    const user = await auth.json();
    if (!user.id || user.is_anonymous || !user.email_confirmed_at)
      return reject(403);
    const headers: Record<string, string> = { apikey: key };
    if (!key.startsWith("sb_secret_")) headers.authorization = "Bearer " + key;
    const rpc = (digest: string | null) =>
      fetch(url + "/rest/v1/rpc/yeet_avatar", {
        method: "POST",
        headers: { ...headers, "content-type": "application/json" },
        body: JSON.stringify({ uid: user.id, nick, digest }),
      });
    const allowed = await rpc(null);
    if (!allowed.ok) return reject(403);
    const owner = await allowed.json();
    if (!owner) return reject(403);
    const bucket = url + "/storage/v1/object/yeet-avatars";
    const path = bucket + "/" + owner;
    if (req.headers.get("x-yeet-action") === "read") {
      const r = await fetch(path, { headers });
      return r.ok
        ? new Response(r.body, {
            headers: {
              "content-type": "application/octet-stream",
              "cache-control": "private,no-store",
            },
          })
        : reject(404);
    }
    if (owner !== user.id || req.headers.get("x-yeet-action") !== "write")
      return reject(403);
    const size = Number(req.headers.get("content-length") || 0);
    if (size > 5242880) return reject(413);
    const reader = req.body?.getReader();
    const chunks: Uint8Array[] = [];
    let total = 0;
    while (reader) {
      const { done, value } = await reader.read();
      if (done) break;
      total += value.length;
      if (total > 5242880) return reject(413);
      chunks.push(value);
    }
    const bytes = new Uint8Array(await new Blob(chunks).arrayBuffer());
    let hash = "";
    if (bytes.length) {
      const { width, height, type } = imageSize(bytes);
      if (
        !type ||
        !["png", "gif", "jpg", "webp"].includes(type) ||
        !width ||
        !height ||
        width * height > 16777216
      )
        return reject(415);
      hash = Array.from(
        new Uint8Array(await crypto.subtle.digest("SHA-256", bytes)),
        (b) => b.toString(16).padStart(2, "0"),
      ).join("");
      const upload = await fetch(path, {
        method: "POST",
        headers: {
          ...headers,
          "x-upsert": "true",
          "content-type": type === "jpg" ? "image/jpeg" : "image/" + type,
        },
        body: bytes,
      });
      if (!upload.ok) return reject(502);
    } else {
      const remove = await fetch(bucket, {
        method: "DELETE",
        headers: { ...headers, "content-type": "application/json" },
        body: JSON.stringify({ prefixes: [owner] }),
      });
      if (!remove.ok) return reject(502);
    }
    return reject((await rpc(hash)).ok ? 204 : 502);
  } catch {
    return reject(400);
  }
});
