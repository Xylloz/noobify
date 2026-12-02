// POST /api/feedback: what someone sends from noobify's feedback form (a bug, a wish, a
// word), passed on to a private Discord channel (FEEDBACK_WEBHOOK_URL, a Worker
// secret) and kept nowhere here. Sent only when its sender clicks Send.
//
// The ask: JSON, at most 4096 bytes,
//   { "category": "bug" | "feature" | "feedback",
//     "message": "...",       1 to 2000 characters
//     "contact": "...",       optional, up to 120
//     "diagnostics": "..." }  optional, up to 1500
// and "website", a field no person fills in: an ask with it filled is answered as sent
// and goes nowhere. One address sends at most 3 an hour (counted in the StatsCounter
// object named "feedback", by a salted hash of the address held in memory alone).
// Discord is told never to ping anyone from what it says (`allowed_mentions`).
import { FEEDBACK_NAME } from "./stats.js";

export const FEEDBACK_MAX_BYTES = 4096;
const CATEGORIES = {
  bug: { title: "Bug report", color: 0xe05252 },
  feature: { title: "Feature request", color: 0xecb870 },
  feedback: { title: "Feedback", color: 0x80a0dc },
};

const answer = (status, body, headers = {}) => Response.json(body, { status, headers: { "cache-control": "no-store", ...headers } });
const no = (status, error, headers) => answer(status, { ok: false, error }, headers);

// The body, read no further than one byte past `max`: null if it is longer.
async function capped(request, max) {
  if (!request.body) return new Uint8Array(0);
  const reader = request.body.getReader();
  const parts = [];
  let size = 0;
  for (;;) {
    const { done, value } = await reader.read();
    if (done) break;
    size += value.byteLength;
    if (size > max) {
      try {
        await reader.cancel();
      } catch {}
      return null;
    }
    parts.push(value);
  }
  const all = new Uint8Array(size);
  let at = 0;
  for (const p of parts) {
    all.set(p, at);
    at += p.byteLength;
  }
  return all;
}

const chars = (s) => [...s].length;

// Secrets that have no business in a report, taken out of it whatever sent them.
export function scrub(text) {
  return text
    .replace(/https?:\/\/(?:[\w-]+\.)*discord(?:app)?\.com\/api\/(?:v\d+\/)?webhooks\/\S*/gi, "[removed webhook]")
    .replace(/\bBearer\s+\S+/gi, "Bearer [removed]")
    .replace(/[A-Za-z0-9_\-+=]{32,}/g, "[removed]");
}

// Text that can't open or close a code block: no two backticks side by side.
export function unfenced(text) {
  return text.replace(/`(?=`)/g, "`​");
}

// The ask, checked: { category, message, contact?, diagnostics?, trap } or an error.
export function checked(body) {
  if (!body || typeof body !== "object" || Array.isArray(body)) return { error: "the body must be a JSON object" };
  const trap = typeof body.website === "string" ? body.website.trim() !== "" : body.website !== undefined && body.website !== null && body.website !== "";
  if (!Object.hasOwn(CATEGORIES, body.category)) return { error: 'category must be "bug", "feature" or "feedback"', trap };
  if (typeof body.message !== "string") return { error: "message is required", trap };
  const message = body.message.trim();
  if (chars(message) < 1 || chars(message) > 2000) return { error: "message must be 1 to 2000 characters", trap };
  const optional = (name, max) => {
    const v = body[name];
    if (v === undefined || v === null) return { value: "" };
    if (typeof v !== "string") return { error: `${name} must be text` };
    const t = v.trim();
    return chars(t) > max ? { error: `${name} must be at most ${max} characters` } : { value: t };
  };
  const contact = optional("contact", 120);
  if (contact.error) return { error: contact.error, trap };
  const diagnostics = optional("diagnostics", 1500);
  if (diagnostics.error) return { error: diagnostics.error, trap };
  return { category: body.category, message, contact: contact.value, diagnostics: diagnostics.value, trap };
}

// What Discord is sent for it.
export function embedFor(f, now = new Date()) {
  const kind = CATEGORIES[f.category];
  let description = unfenced(scrub(f.message));
  if (f.diagnostics) description += "\n\n**Diagnostics**\n```\n" + unfenced(scrub(f.diagnostics)) + "\n```";
  const embed = { title: kind.title, color: kind.color, description, timestamp: now.toISOString() };
  if (f.contact) embed.fields = [{ name: "Contact", value: unfenced(scrub(f.contact)) }];
  return { allowed_mentions: { parse: [] }, embeds: [embed] };
}

export async function feedback(request, env) {
  if (request.method !== "POST") return no(405, "POST only", { allow: "POST" });
  const length = Number(request.headers.get("content-length"));
  if (Number.isFinite(length) && length > FEEDBACK_MAX_BYTES) return no(413, `at most ${FEEDBACK_MAX_BYTES} bytes`);
  const type = (request.headers.get("content-type") || "").split(";")[0].trim().toLowerCase();
  if (type !== "application/json") return no(415, "Content-Type must be application/json");
  const bytes = await capped(request, FEEDBACK_MAX_BYTES);
  if (!bytes) return no(413, `at most ${FEEDBACK_MAX_BYTES} bytes`);
  let body;
  try {
    body = JSON.parse(new TextDecoder("utf-8", { fatal: true }).decode(bytes));
  } catch {
    return no(400, "the body isn't valid JSON");
  }
  const f = checked(body);
  if (f.trap) return answer(200, { ok: true });
  if (f.error) return no(400, f.error);
  const hook = env && env.FEEDBACK_WEBHOOK_URL;
  if (!hook) return no(503, "feedback can't be taken right now");
  let allowed;
  try {
    const stub = env.STATS.get(env.STATS.idFromName(FEEDBACK_NAME));
    const said = await stub.fetch("https://stats/feedback-allow", { method: "POST", body: JSON.stringify({ ip: request.headers.get("cf-connecting-ip") || "" }) });
    allowed = await said.json();
  } catch {
    return no(503, "feedback can't be taken right now");
  }
  if (!allowed || !allowed.ok) {
    return no(429, "too much feedback from here this hour; try again later", allowed && allowed.retryAfter ? { "retry-after": String(allowed.retryAfter) } : {});
  }
  let sent;
  try {
    sent = await fetch(hook, { method: "POST", headers: { "content-type": "application/json" }, body: JSON.stringify(embedFor(f)) });
  } catch {
    sent = null;
  }
  if (!sent || !sent.ok) return no(502, "feedback couldn't be passed on; try again later");
  return answer(200, { ok: true });
}
