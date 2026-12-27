/**
 * Service worker template (TASK-529). The Vite PWA plugin replaces
 * __BUILD_ID__ and __PRECACHE_URLS__ at build time and writes the
 * result as `dist/sw.js`. Never edit the built copy.
 *
 * Honest caching contract:
 *  - Every cache is named after the bundle's content-hash buildId,
 *    so a version is one coherent set: `index.html` plus the
 *    content-hashed files under `/assets/` (JS/CSS/WASM/fonts,
 *    immutable by name), the manifest and the icons. That set is
 *    precached at install; hashed assets fetched later (lazy
 *    chunks) runtime-cache under the same buildId.
 *  - Nothing else is cached. Same-origin project data
 *    (`/examples/`, `/gallery/`, `/kits/`) is network-only: it is
 *    never frozen in the SW cache, and opening a project that is
 *    not already in OPFS needs the network. Cross-origin requests
 *    (e.g. the user's local AI proxy) and non-GET requests are
 *    never intercepted. No credentials or project bytes are stored
 *    by the worker; project persistence remains OPFS (TASK-523).
 *  - Updates are never silent: install deliberately does NOT call
 *    skipWaiting(). The waiting worker keeps the old coherent
 *    version serving until the page — only after the user's
 *    explicit click — posts SKIP_WAITING. Activation deletes every
 *    other `bevy2d-` cache, so old and new files never mix.
 */

const BUILD_ID = "__BUILD_ID__";
const PRECACHE_CACHE = `bevy2d-precache-${BUILD_ID}`;
const RUNTIME_CACHE = `bevy2d-runtime-${BUILD_ID}`;
const CACHE_PREFIX = "bevy2d-";
const PRECACHE_URLS = __PRECACHE_URLS__;

function scopeUrl(path) {
  return new URL(path, self.registration.scope).href;
}

self.addEventListener("install", (event) => {
  event.waitUntil(
    (async () => {
      const cache = await caches.open(PRECACHE_CACHE);
      await cache.addAll(PRECACHE_URLS.map((path) => scopeUrl(path)));
      // No skipWaiting() here on purpose: see the header contract.
    })(),
  );
});

self.addEventListener("activate", (event) => {
  event.waitUntil(
    (async () => {
      const names = await caches.keys();
      await Promise.all(
        names
          .filter(
            (name) =>
              name.startsWith(CACHE_PREFIX) &&
              name !== PRECACHE_CACHE &&
              name !== RUNTIME_CACHE,
          )
          .map((name) => caches.delete(name)),
      );
      await self.clients.claim();
    })(),
  );
});

async function matchAny(request) {
  for (const cacheName of [PRECACHE_CACHE, RUNTIME_CACHE]) {
    const cache = await caches.open(cacheName);
    const hit = await cache.match(request, { ignoreSearch: true });
    if (hit) return hit;
  }
  return undefined;
}

async function cacheFirstHashed(request) {
  const hit = await matchAny(request);
  if (hit) return hit;
  const response = await fetch(request);
  // Only complete, successful responses enter the runtime cache;
  // range/partial responses must never poison a hashed asset.
  if (response && response.ok && !request.headers.get("range")) {
    const cache = await caches.open(RUNTIME_CACHE);
    await cache.put(request, response.clone());
  }
  return response;
}

self.addEventListener("fetch", (event) => {
  const request = event.request;
  if (request.method !== "GET") return;
  let url;
  try {
    url = new URL(request.url);
  } catch {
    return;
  }
  if (url.origin !== self.location.origin) return; // AI proxy etc.: untouched

  const scopePath = new URL(self.registration.scope).pathname;
  const relPath = url.pathname.startsWith(scopePath)
    ? url.pathname.slice(scopePath.length)
    : url.pathname.replace(/^\/+/, "");

  if (request.mode === "navigate") {
    // Serve the precached shell of the ACTIVE build, online or
    // offline. A deployed new version arrives only via the waiting
    // worker + user consent, never by swapping a navigation.
    event.respondWith(
      (async () => {
        const cache = await caches.open(PRECACHE_CACHE);
        const hit = await cache.match(scopeUrl("index.html"), {
          ignoreSearch: true,
        });
        if (hit) return hit;
        return fetch(request);
      })(),
    );
    return;
  }

  if (
    relPath.startsWith("assets/") ||
    relPath === "manifest.webmanifest" ||
    relPath.startsWith("pwa/")
  ) {
    event.respondWith(cacheFirstHashed(request));
    return;
  }

  // Everything else same-origin is network-only by omission: no
  // respondWith, nothing cached. This covers /examples, /gallery,
  // /kits, licenses and build-identity.json.
});

self.addEventListener("message", (event) => {
  const data = event.data || {};
  if (data.type === "SKIP_WAITING") {
    self.skipWaiting();
    return;
  }
  if (data.type === "GET_BUILD_ID") {
    const port = event.ports && event.ports[0];
    if (port) port.postMessage({ buildId: BUILD_ID });
  }
});
