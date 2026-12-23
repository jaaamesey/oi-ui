// The compiler's threads share memory, which browsers only allow on pages served with these headers. GitHub Pages can't send them, so this adds them.
addEventListener("install", () => skipWaiting());
addEventListener("activate", (e) => e.waitUntil(clients.claim()));
addEventListener("fetch", (e) => {
  if (e.request.cache === "only-if-cached" && e.request.mode !== "same-origin") return;
  e.respondWith(fetch(e.request).then((r) => {
    if (!r.status) return r;
    const headers = new Headers(r.headers);
    headers.set("cross-origin-opener-policy", "same-origin");
    headers.set("cross-origin-embedder-policy", "require-corp");
    return new Response(r.body, { status: r.status, statusText: r.statusText, headers });
  }));
});
