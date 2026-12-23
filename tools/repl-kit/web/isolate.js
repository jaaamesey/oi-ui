// Lets the compiler's threads share memory, which needs headers GitHub Pages can't send: sw.js adds them, from the next time the page loads.
// Wait for this before starting the app. On a first visit it loads the page again, once, so nobody has typed anything yet.
export async function isolate() {
  const once = "oi-isolating";
  if (crossOriginIsolated) return sessionStorage.removeItem(once);
  if (!navigator.serviceWorker || sessionStorage.getItem(once)) return; // It didn't help, so carry on without: the examples still run.
  const { serviceWorker } = navigator;
  const controlled = new Promise((ok) => { if (serviceWorker.controller) ok(true); else serviceWorker.addEventListener("controllerchange", () => ok(true)) });
  await serviceWorker.register(new URL("./sw.js", import.meta.url));
  // On a poor connection, starting without beats not starting.
  if (!(await Promise.race([controlled, new Promise((ok) => setTimeout(ok, 3000))]))) return;
  sessionStorage.setItem(once, "1");
  location.reload();
  await new Promise(() => {});
}
