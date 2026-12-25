// node --test web/test.js        the built page's program without a browser: does it write the same files as the command?
// Needs `python3 scripts/web.py` and `cargo build --workspace` first.
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { mkdtempSync, readdirSync, readFileSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { basename, join } from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";

const ROOT = fileURLToPath(new URL("..", import.meta.url));
const SITE = join(ROOT, "dist/web");
const COMMAND = process.env.RESTITCHER ?? join(ROOT, "target/debug/restitcher");
const APP = join(SITE, readdirSync(SITE).find((f) => f.startsWith("app-")));
const { default: init, work } = await import(join(APP, "restitcher.js"));
await init({ module_or_path: readFileSync(join(APP, "restitcher_bg.wasm")) });

/** The same message the window sends: how long the first part is, that part, then the files. */
function ask(job, files) {
  const head = Buffer.from(JSON.stringify([job, files.map(([name, data]) => [name, data.length])]));
  const size = Buffer.alloc(8);
  size.writeBigUInt64LE(BigInt(head.length));
  const answer = Buffer.from(work(Buffer.concat([size, head, ...files.map((f) => f[1])])));
  const end = 8 + Number(answer.readBigUInt64LE());
  return { done: JSON.parse(answer.subarray(8, end))[0], data: answer.subarray(end) };
}

const sample = (name) => join(ROOT, "tests/synthetic", name);
const folder = mkdtempSync(join(tmpdir(), "restitcher-"));
process.on("exit", () => rmSync(folder, { recursive: true }));

function command(input, to, output) {
  const file = join(folder, output);
  const r = spawnSync(COMMAND, ["convert", input, file, "--to", to, "--allow-loss", "--force"], { encoding: "utf8" });
  assert.equal(r.status, 0, r.stderr);
  return file;
}
const read = (file, name = basename(file)) => [name, readFileSync(file)];

const vemb = command(sample("shapes.svg"), "vemb", "made.vemb");
const font = readdirSync(sample("font")).map((f) => read(join(sample("font"), f)));
const bbf = command(sample("font/font.json"), "vemb", "made.bbf");
for (const [from, files, input, to, output] of [
  ["inkstitch", [read(sample("shapes.svg"))], sample("shapes.svg"), "vemb", "a.vemb"],
  ["inkstitch", [read(sample("shapes.svg"))], sample("shapes.svg"), "zigzag", "a.zigzag.svg"],
  ["zigzag", [read(sample("shapes.zigzag.svg"))], sample("shapes.zigzag.svg"), "inkstitch", "b.svg"],
  ["zigzag", [read(sample("shapes.zigzag.svg"))], sample("shapes.zigzag.svg"), "vemb", "b.vemb"],
  ["vemb", [read(vemb)], vemb, "inkstitch", "c.svg"],
  ["vemb", [read(vemb)], vemb, "zigzag", "c.zigzag.svg"],
  ["inkstitch", font, sample("font/font.json"), "vemb", "d.bbf"],
  ["inkstitch", font, sample("font/font.json"), "zigzag", "d.ttf"],
  ["vemb", [read(bbf)], bbf, "zigzag", "e.ttf"],
]) {
  test(`${from} to ${to}: ${output}`, () => {
    const { Opened } = ask("Open", files).done;
    assert.equal(Opened.from, from);
    assert.ok(Opened.choices.some(([id]) => id === to));
    const { done, data } = ask({ Convert: { from, to, output } }, files);
    assert.equal(done.Saved?.file, output, JSON.stringify(done));
    assert.ok(data.equals(readFileSync(command(input, to, output))), "not the same as from the command");
  });
}

test("what isn't a design is refused in words", () => {
  for (const name of ["a.svg", "a.vemb", "a.bbf", "a.zip", "font.json", "a.xyz"]) {
    const { Trouble } = ask("Open", [[name, Buffer.from("not a design")]]).done;
    assert.ok(Trouble?.text.length > 10, name);
  }
});

test("the page asks nothing of other addresses", () => {
  const page = readFileSync(join(SITE, "index.html"), "utf8");
  for (const [, address] of page.matchAll(/(?:src|href)="([^"]+)"/g)) {
    const link = page.includes(`<a href="${address}"`) || page.includes(`<a class="get" href="${address}"`);
    assert.ok(link || !/^(\/|\w+:)/.test(address), address);
  }
  assert.match(page, /default-src 'none'/);
});
