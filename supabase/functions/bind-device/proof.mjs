export async function verifyDevice(uid, body, now = Date.now()) {
  const { endpoint, timestamp, signature } = body;
  if (!/^[0-9a-f]{64}$/.test(endpoint) || !Number.isSafeInteger(timestamp) ||
      Math.abs(now / 1000 - timestamp) > 180 || typeof signature !== "string" || signature.length !== 88) return false;
  const bytes = Uint8Array.from(endpoint.match(/../g), p => parseInt(p,16));
  const key = await crypto.subtle.importKey("raw", bytes, "Ed25519", false, ["verify"]);
  const msg = new TextEncoder().encode(`yeet-bind-v1|${uid}|${endpoint}|${timestamp}`);
  return crypto.subtle.verify("Ed25519",key,Uint8Array.from(atob(signature),c=>c.charCodeAt(0)),msg);
}
