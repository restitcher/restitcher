// What only a browser can do for the window: files, downloads, a second copy for the work, and sending a report.
import init, { font, start } from "./restitcher.js";

const at = (id) => document.getElementById(id);
const here = (name) => new URL(name, import.meta.url);
const BROKEN = "Something went wrong. Please reload the page.";
let app, program, helper;

function say(text) {
  at("window").style.visibility = "hidden";
  at("wait").hidden = false;
  at("wait").classList.add("stopped");
  at("says").textContent = text;
}

function newHelper() {
  helper?.terminate();
  helper = new Worker(here("worker.js"), { type: "module" });
  helper.onmessage = ({ data }) => {
    if (!data) newHelper();
    app.done(data ?? undefined);
  };
  helper.onerror = () => {
    newHelper();
    app.done(undefined);
  };
  helper.postMessage(program);
}

/** All files of a dropped folder, with the folders in their names. */
async function inside(entry, folder = "") {
  if (entry.isFile) return [[folder + entry.name, await new Promise((yes, no) => entry.file(yes, no))]];
  const reader = entry.createReader(), all = [];
  for (;;) {
    const some = await new Promise((yes, no) => reader.readEntries(yes, no)); // a hundred at a time
    if (!some.length) return all;
    for (const e of some) all.push(...(await inside(e, `${folder}${entry.name}/`)));
  }
}

const MOST = 200 * 1024 * 1024;

async function open(files) {
  try {
    files = await files;
    if (!files.length) return;
    if (files.reduce((sum, [, f]) => sum + f.size, 0) > MOST) throw new Error("too large");
    const data = await Promise.all(files.map(([, f]) => f.arrayBuffer()));
    files.forEach(([name], i) => app.file(name, new Uint8Array(data[i])));
  } catch (e) {
    console.error(e); // without a file, the window says that it couldn't be read
  }
  app.open();
}

/** Starts the window. A phone may take its picture away while the page is in the background; then it starts again on a new canvas. */
async function show(again = 0) {
  const old = at("window"), canvas = old.cloneNode();
  if (again) app.close();
  if (again > 5) return say(BROKEN);
  old.replaceWith(canvas);
  app = await start(canvas, page);
  canvas.addEventListener("webglcontextlost", () => show(again + 1).catch(() => say(BROKEN)), { once: true });
}

const picker = Object.assign(document.createElement("input"), { type: "file", multiple: true });
picker.onchange = () => open([...picker.files].map((f) => [f.name, f]));

const page = {
  chooseFiles() {
    picker.value = ""; // the same file again counts too
    picker.click();
  },
  work: (job) => helper.postMessage(job, [job.buffer]),
  download(name, data) {
    const a = Object.assign(document.createElement("a"), { href: URL.createObjectURL(new Blob([data])), download: name });
    a.click();
    setTimeout(() => URL.revokeObjectURL(a.href), 60_000);
  },
  /** The only thing that is ever sent, and only after a press on Send. */
  async send(inbox, body) {
    try {
      const headers = { "content-type": "application/x-restitcher-report" };
      const r = await fetch(inbox, { method: "POST", headers, body, credentials: "omit", referrerPolicy: "no-referrer", signal: AbortSignal.timeout(120_000) });
      app.sent(r.status, await r.text());
    } catch {
      app.sent(undefined, "");
    }
  },
};

// Anywhere on the page. Without this, a file dropped next to the window would replace the page.
addEventListener("dragover", (e) => e.preventDefault(), true);
addEventListener("drop", (e) => {
  e.preventDefault();
  if (!app) return;
  // Only a folder has to be asked for what is in it. All of this has to happen before the event is over.
  const all = [...e.dataTransfer.items].filter((i) => i.kind === "file").map((i) => {
    const entry = i.webkitGetAsEntry?.(), file = i.getAsFile();
    return entry?.isDirectory ? inside(entry) : file ? [[file.name, file]] : [];
  });
  open(Promise.all(all).then((lists) => lists.flat()));
}, true);

try {
  program = await WebAssembly.compileStreaming(fetch(here("restitcher_bg.wasm")));
  await init({ module_or_path: program });
  const face = await new FontFace("Fredoka", font(), { weight: "300 700" }).load();
  document.fonts.add(face);
  await show();
  newHelper();
  addEventListener("error", () => say(BROKEN));
  at("wait").hidden = true;
  at("window").focus({ preventScroll: true });
} catch (e) {
  console.error(e);
  say("Your browser can't show this. Try a newer one, or get the app.");
}
