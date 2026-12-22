// DoreenOS service worker: lets the installed app open while the PC is off.
// Network first: when the PC answers you always get the newest files (and a copy is kept);
// when it doesn't, the last copy opens instead and the page shows LINK LOST until the PC is back.

// Change the number to throw away every cached file on the next visit, and to reload open pages once.
const CACHE = "doreenos-shell-v2";

// Live data and pairing never come from the cache.
const NEVER_CACHED = ["/view", "/ws", "/health"];

/** True for /pair and anything under it, such as /pair/status. */
function isPairing(path) {
  return path === "/pair" || path.startsWith("/pair/");
}

self.addEventListener("install", (event) => {
  // "reload" goes past the browser's own kept files, which can be from before an update.
  const shell = ["/", "/manifest.webmanifest"].map((path) => new Request(path, { cache: "reload" }));
  event.waitUntil(caches.open(CACHE).then((cache) => cache.addAll(shell)));
  self.skipWaiting(); // take over without waiting for every old tab to close
});

self.addEventListener("activate", (event) => {
  event.waitUntil(replaceOldVersion());
});

/** Drops older caches. If there was one, open pages may still show the old, unstyled version, whose
 *  own script can't load any more, so they are reloaded from here. */
async function replaceOldVersion() {
  const old = (await caches.keys()).filter((name) => name !== CACHE);
  await Promise.all(old.map((name) => caches.delete(name)));
  await self.clients.claim();
  if (old.length === 0) return;
  const pages = await self.clients.matchAll({ type: "window" });
  // Not awaited: the reload itself waits until this worker is active.
  for (const page of pages) page.navigate(page.url).catch(() => {});
}

self.addEventListener("fetch", (event) => {
  const request = event.request;
  const url = new URL(request.url);
  if (request.method !== "GET" || url.origin !== self.location.origin) return;
  // Returning without respondWith: the browser handles it as if the worker weren't here.
  if (NEVER_CACHED.includes(url.pathname) || isPairing(url.pathname)) return;

  event.respondWith(
    // "no-cache" asks the PC whether the file changed, so an old page never outlives an update.
    fetch(request, { cache: "no-cache" })
      .then((response) => {
        // Only keep plain successful answers: no redirects, errors or partial content.
        if (response.status === 200 && response.type === "basic") {
          const copy = response.clone(); // a response body can be read once: keep a copy
          event.waitUntil(caches.open(CACHE).then((cache) => cache.put(request, copy)));
        }
        return response;
      })
      .catch(async () => {
        const cached = await caches.match(request, { ignoreSearch: request.mode === "navigate" });
        if (cached) return cached;
        // Any page address falls back to the app itself.
        if (request.mode === "navigate") return (await caches.match("/")) ?? Response.error();
        return Response.error();
      }),
  );
});
