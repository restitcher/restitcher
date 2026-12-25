// The inbox for problem reports from the app: a Cloudflare Worker that takes in one report at a time and keeps it for 90 days.
// It also comes from the web page of the app; browsers ask first whether that page may send something here.
// Nothing can be read, listed or changed from outside, nothing is mailed, and nothing in a report is ever opened or run here.
//
// A report is one POST to /report. Its body: a line `restitcher-report 1 TEXT PICTURE FILE` with the size of each part in bytes, then the text,
// the picture (PNG) and the design file, one after the other. A part that isn't there has the size 0. The answer is `number ABC-234`.

const KB = 1024, MB = 1024 * KB;
const MOST = { text: 48 * KB, picture: 2 * MB, file: 5 * MB };
/** Reports in a day (UTC), from everyone together. Each is one write to KV, and Cloudflare's free plan allows 1000. */
const DAILY = 200;
const KEEP = 90 * 24 * 3600;

/** The one page that may. A program doesn't ask, so this holds back other people's pages and nothing else. */
const PAGE = "https://restitcher.github.io";

const answer = (status, text) =>
  new Response(text + "\n", { status, headers: { "content-type": "text/plain", "cache-control": "no-store", "access-control-allow-origin": PAGE } });
/** What a browser wants to know before it sends a report. */
const may = () =>
  new Response(null, {
    status: 204,
    headers: { "access-control-allow-origin": PAGE, "access-control-allow-methods": "POST", "access-control-allow-headers": "content-type", "access-control-max-age": "7200" },
  });

export default {
  async fetch(request, env) {
    try {
      return await take(request, env);
    } catch {
      return answer(503, "not working");
    }
  },
};

async function take(request, env) {
  if (new URL(request.url).pathname !== "/report") return answer(404, "nothing here");
  if (request.method === "OPTIONS") return may();
  if ((request.headers.get("origin") ?? PAGE) !== PAGE) return answer(403, "not from this page");
  if (request.method !== "POST") return answer(405, "only POST");
  if (request.headers.get("content-type") !== "application/x-restitcher-report") return answer(415, "not a report");
  const size = request.headers.get("content-length") ?? "";
  if (!/^\d+$/.test(size)) return answer(411, "say how long it is");
  if (Number(size) > 64 + MOST.text + MOST.picture + MOST.file) return answer(413, "too large");

  const now = new Date().toISOString().replace(/[-:]|\.\d+/g, ""); // 20260131T235959Z
  const today = now.slice(0, 8);
  // Only a scrambled form of the address is counted, and nothing of it is stored with the report. In IPv6 the first half says whose it is.
  const sender = request.headers.get("cf-connecting-ip")?.split(":").slice(0, 4).join(":");
  if (!(await env.SENDERS.limit({ key: await scramble(today + sender) })).success) return answer(429, "wait");
  if (await env.REPORTS.get("paused")) return answer(503, "paused"); // the off switch: an entry with this name

  const body = await request.arrayBuffer();
  if (!isReport(body)) return answer(400, "not a report");
  if ((await env.REPORTS.list({ prefix: today })).keys.length >= DAILY) return answer(429, "full");
  const number = newNumber();
  await env.REPORTS.put(`${now}-${number}`, body, { expirationTtl: KEEP });
  return answer(201, "number " + number);
}

function isReport(body) {
  const bytes = new Uint8Array(body);
  const head = /^restitcher-report 1 (\d{1,7}) (\d{1,7}) (\d{1,7})\n/.exec(String.fromCharCode(...bytes.subarray(0, 64)));
  if (!head) return false;
  const [text, picture, file] = head.slice(1).map(Number);
  const start = head[0].length;
  if (text > MOST.text || picture > MOST.picture || file > MOST.file || start + text + picture + file !== bytes.length) return false;
  const words = new TextDecoder().decode(bytes.subarray(start, start + text));
  const png = [0x89, 0x50, 0x4e, 0x47];
  return /^Restitcher \d/.test(words) && !/[\0-\x09\x0b-\x1f\x7f-\x9f\ufffd]/.test(words) && (!picture || png.every((b, i) => bytes[start + text + i] === b));
}

/** Short enough to read out, without letters that look like others. */
function newNumber() {
  const letters = "23456789ABCDEFGHJKMNPQRSTUVWXYZ";
  const n = [...crypto.getRandomValues(new Uint32Array(6))].map((v) => letters[v % letters.length]).join("");
  return n.slice(0, 3) + "-" + n.slice(3);
}

async function scramble(text) {
  return String(new Uint32Array(await crypto.subtle.digest("SHA-256", new TextEncoder().encode(text))));
}
