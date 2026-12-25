// The second copy of the program: it does the work, so the window never stands still.
import init, { work } from "./restitcher.js";

let ready;
onmessage = async ({ data }) => {
  if (data instanceof WebAssembly.Module) {
    ready = init({ module_or_path: data });
    return;
  }
  try {
    await ready;
    postMessage(work(data));
  } catch (e) {
    console.error(e);
    postMessage(null); // page.js then starts a fresh copy
  }
};
