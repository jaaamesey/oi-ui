// The part of the page that programs run in.
let page, used, latest = 0, changes = false;
// A program can't be taken out of a page again, so each gets a page of its own.
function open() {
  const old = document.getElementById("preview"), frame = old.cloneNode();
  page = { frame, ready: new Promise((ok) => { frame.onready = ok }) };
  used = false;
  old.replaceWith(frame);
}
const tell = (what) => page.frame.contentWindow.postMessage(what, "*");

/** Runs what `app` sends, which is the worker it's in, and says how that goes. */
export function preview(app) {
  open();
  app.addEventListener("message", async ({ data: { preview } }) => {
    // Each new program has to be told.
    if (preview && "changes" in preview && preview.changes !== changes) tell({ changes: changes = preview.changes });
    if (!preview?.wasm) return;
    const mine = ++latest;
    if (used) open();
    await page.ready;
    if (mine !== latest) return;
    used = true;
    tell(preview);
  });
  addEventListener("message", ({ source, data }) => {
    if (source !== page.frame.contentWindow) return;
    if (data.ready) return page.frame.onready();
    if (data.running && changes) tell({ changes });
    app.postMessage({ preview: data });
  });
}
