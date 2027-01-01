// node --test reports/test.js        the inbox with a pretend Cloudflare around it; nothing leaves this computer
import assert from "node:assert/strict";
import { test } from "node:test";
import worker from "./worker.js";

const MOST = { text: 48 * 1024, picture: 2 * 1024 * 1024, file: 5 * 1024 * 1024 };
const DAILY = 200;

const PNG = Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 1, 2, 3]);
const NONE = Buffer.alloc(0);

function report({ text = "Restitcher 0.1.0 on Linux\nNote:\nä gap", picture = PNG, file = NONE, head } = {}) {
  const t = Buffer.from(text);
  return Buffer.concat([Buffer.from(head ?? `restitcher-report 1 ${t.length} ${picture.length} ${file.length}\n`), t, picture, file]);
}

function cloudflare() {
  const stored = new Map(), senders = new Map();
  const env = {
    SENDERS: { limit: async ({ key }) => (senders.set(key, (senders.get(key) ?? 0) + 1), { success: senders.get(key) <= 3 }) },
    REPORTS: {
      put: async (k, v, o) => void stored.set(k, { v: Buffer.from(v), o }),
      get: async (k) => (stored.has(k) ? "1" : null),
      list: async ({ prefix }) => ({ keys: [...stored.keys()].filter((k) => k.startsWith(prefix)) }),
    },
  };
  let n = 0;
  /** From someone new each time, unless `from` is given. A header that is null is left out. */
  const send = async (body, { from = `198.51.100.${n++}`, path = "/report", method = "POST", ...headers } = {}) => {
    const h = { "content-type": "application/x-restitcher-report", "cf-connecting-ip": from, "content-length": String(body.length), ...headers };
    for (const k in h) if (h[k] === null) delete h[k];
    const r = await worker.fetch(new Request("https://inbox.example.com" + path, { method, headers: h, body: ["GET", "HEAD"].includes(method) ? undefined : body }), env);
    return [r.status, (await r.text()).trim()];
  };
  return { env, send, senders, stored };
}

test("a report is stored as it came, for 90 days", async () => {
  const { send, stored } = cloudflare();
  const body = report({ file: Buffer.from("<svg/>") });
  const [status, text] = await send(body);
  assert.equal(status, 201);
  assert.match(text, /^number [2-9A-HJKMNP-Z]{3}-[2-9A-HJKMNP-Z]{3}$/);
  const [[key, { v, o }]] = [...stored];
  assert.match(key, /^\d{8}T\d{6}Z-/);
  assert.ok(key.endsWith(text.slice(7)));
  assert.deepEqual(v, body);
  assert.deepEqual(o, { expirationTtl: 90 * 86400 });
});

test("nothing can be read, and only a report gets in", async () => {
  const { send, stored } = cloudflare();
  for (const method of ["GET", "HEAD", "PUT", "DELETE"]) assert.equal((await send(report(), { method }))[0], 405, method);
  for (const path of ["/", "/reports", "/report/", "/report/ABC-DEF", "/paused"]) assert.equal((await send(report(), { path }))[0], 404, path);
  assert.equal((await send(report(), { "content-type": "text/plain" }))[0], 415);
  assert.equal((await send(report(), { "content-length": null }))[0], 411);
  assert.equal((await send(report(), { "content-length": "-1" }))[0], 411);
  assert.deepEqual(await send(Buffer.from("hello")), [400, "not a report"]);
  assert.equal(stored.size, 0);
});

test("a browser may send one from our page, and from no other", async () => {
  const { env, send, stored } = cloudflare();
  const page = "https://restitcher.github.io";
  const ask = await worker.fetch(new Request("https://inbox.example.com/report", { method: "OPTIONS", headers: { origin: page } }), env);
  assert.equal(ask.status, 204);
  assert.equal(ask.headers.get("access-control-allow-origin"), page);
  assert.equal(ask.headers.get("access-control-allow-methods"), "POST");
  assert.equal(ask.headers.get("access-control-allow-headers"), "content-type");
  assert.equal(stored.size, 0);
  assert.equal((await send(Buffer.alloc(0), { method: "OPTIONS", path: "/" }))[0], 404);
  assert.equal((await send(report(), { origin: page }))[0], 201);
  for (const origin of ["https://example.com", "https://restitcher.github.io.example.com", "null"]) assert.equal((await send(report(), { origin }))[0], 403, origin);
  assert.equal(stored.size, 1);
  // The page has to be able to read a refusal too, or it can't say why.
  const r = await worker.fetch(new Request("https://inbox.example.com/report", { method: "GET", headers: { origin: page } }), env);
  assert.deepEqual([r.status, r.headers.get("access-control-allow-origin")], [405, page]);
});

test("something too large is refused before it is read", async () => {
  const headers = new Headers({ "content-type": "application/x-restitcher-report", "content-length": "8000000" });
  const request = { url: "https://inbox.example.com/report", method: "POST", headers, arrayBuffer: () => assert.fail("read it") };
  assert.equal((await worker.fetch(request, cloudflare().env)).status, 413);
});

test("what doesn't have the right shape is refused", async () => {
  const { send } = cloudflare();
  const ok = async (b) => (await send(b))[0] === 201;
  assert.ok(await ok(report()));
  assert.ok(await ok(report({ picture: NONE })));
  assert.ok(!(await ok(Buffer.concat([report(), Buffer.from("x")]))), "something after the end");
  assert.ok(!(await ok(report().subarray(0, -1))), "cut off");
  assert.ok(!(await ok(report({ head: "restitcher-report 2 38 11 0\n" }))));
  assert.ok(!(await ok(report({ head: "restitcher-report 1 -38 11 0\n" }))));
  assert.ok(!(await ok(report({ text: "hello" }))));
  assert.ok(!(await ok(report({ text: "Restitcher 1\n\u001b[2J" }))), "control characters");
  assert.ok(!(await ok(report({ picture: Buffer.from("<html>not a picture") }))));
  assert.ok(!(await ok(report({ text: "Restitcher 1".padEnd(MOST.text + 1) }))));
  assert.ok(!(await ok(report({ file: Buffer.alloc(MOST.file + 1) }))));
  const bad = report({ text: "Restitcher 1 abc", picture: NONE });
  bad[bad.length - 1] = 0xff;
  assert.ok(!(await ok(bad)), "not UTF-8");
  assert.ok(!(await ok(NONE)));
});

test("the largest report the app can make fits", async () => {
  const picture = Buffer.concat([PNG, Buffer.alloc(MOST.picture - PNG.length)]);
  const body = report({ text: "Restitcher 1".padEnd(MOST.text), picture, file: Buffer.alloc(MOST.file) });
  assert.equal((await cloudflare().send(body))[0], 201);
});

test("one sender can't flood it, and the address is never stored", async () => {
  const { send, senders, stored } = cloudflare();
  const answers = [];
  for (let i = 0; i < 50; i++) answers.push(await send(report(), { from: `2001:db8:1:2:aaaa::${i}` })); // one person has all of these
  assert.equal(answers.filter(([s]) => s === 201).length, 3);
  assert.deepEqual(answers.at(-1), [429, "wait"]);
  assert.equal(stored.size, 3);
  assert.equal((await send(report()))[0], 201, "someone else still can");
  assert.ok(!/2001:?0?db8|198\.51/i.test(JSON.stringify([[...senders], [...stored]])));
});

test("a day has an end", async () => {
  const { send, stored } = cloudflare();
  const today = new Date().toISOString().slice(0, 10).replaceAll("-", "");
  for (let i = 0; i < DAILY; i++) stored.set("20200101T000000Z-" + i, {}); // another day doesn't count
  for (let i = 1; i < DAILY; i++) stored.set(today + "T000000Z-" + i, {});
  assert.equal((await send(report()))[0], 201);
  assert.deepEqual(await send(report()), [429, "full"]);
});

test("the off switch", async () => {
  const { send, stored } = cloudflare();
  stored.set("paused", {});
  assert.deepEqual(await send(report()), [503, "paused"]);
  stored.delete("paused");
  assert.equal((await send(report()))[0], 201);
});

test("when something breaks, it doesn't say what", async () => {
  for (const [part, what] of [["REPORTS", "put"], ["REPORTS", "list"], ["REPORTS", "get"], ["SENDERS", "limit"]]) {
    const { env, send } = cloudflare();
    env[part][what] = async () => { throw new Error("some detail"); };
    assert.deepEqual(await send(report()), [503, "not working"], what);
  }
});
