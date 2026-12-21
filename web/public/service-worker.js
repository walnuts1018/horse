const OFFLINE_GENERATION = "v16";
const CACHE_NAME = `horse-static-${OFFLINE_GENERATION}`;
const OFFLINE_URL = "/offline.html";
const OFFLINE_SCRIPT = "/offline-shell.js";
const API_PATHS = ["/graphql", "/auth/", "/events", "/documents", "/purchases/", "/exports/"];
const STATIC_DESTINATIONS = new Set(["script", "style", "font", "image"]);

self.addEventListener("install", (event) => {
  // キャッシュが揃う前に新しいWorkerへ切り替えると、オフライン時に欠けたキャッシュを使ってしまう。
  event.waitUntil(
    (async () => {
      const cache = await caches.open(CACHE_NAME);
      await cache.addAll(
        [OFFLINE_URL, OFFLINE_SCRIPT, "/icons/horse-192.png"].map(
          (url) => new Request(new URL(url, self.location.origin), { cache: "reload" }),
        ),
      );
      // ローリング更新中は旧Podが同じURLに応答するため、HTMLとJSの世代を確認してから切り替える。
      const [html, script] = await Promise.all(
        [OFFLINE_URL, OFFLINE_SCRIPT].map(async (url) => (await cache.match(url))?.text()),
      );
      if (
        !html?.includes(
          `<meta name="horse-offline-generation" content="${OFFLINE_GENERATION}" />`,
        ) ||
        !script?.startsWith(`// horse-offline-generation: ${OFFLINE_GENERATION}\n`)
      ) {
        throw new Error("Offline shell generation mismatch");
      }
      await self.skipWaiting();
    })(),
  );
});

self.addEventListener("activate", (event) => {
  event.waitUntil(
    caches
      .keys()
      .then((keys) =>
        Promise.all(
          keys
            .filter((key) => key.startsWith("horse-static-") && key !== CACHE_NAME)
            .map((key) => caches.delete(key)),
        ),
      )
      .then(() => self.clients.claim()),
  );
});

self.addEventListener("fetch", (event) => {
  const request = event.request;
  const url = new URL(request.url);
  if (request.method !== "GET" || url.origin !== self.location.origin) return;
  if (API_PATHS.some((path) => url.pathname === path || url.pathname.startsWith(path))) return;

  if (request.mode === "navigate") {
    event.respondWith(
      fetch(request).catch(async () => {
        const cache = await caches.open(CACHE_NAME);
        return (await cache.match(OFFLINE_URL)) ?? Response.error();
      }),
    );
    return;
  }

  if (url.pathname === OFFLINE_SCRIPT && request.destination === "script") {
    event.respondWith(
      caches
        .open(CACHE_NAME)
        .then((cache) => cache.match(OFFLINE_SCRIPT))
        .then((cached) => cached ?? fetch(request)),
    );
    return;
  }

  if (
    !STATIC_DESTINATIONS.has(request.destination) ||
    !(url.pathname.startsWith("/assets/") || url.pathname.startsWith("/icons/"))
  )
    return;
  event.respondWith(
    (async () => {
      try {
        const response = await fetch(request);
        if (
          response.ok &&
          response.type === "basic" &&
          !/\b(?:private|no-store)\b/i.test(response.headers.get("cache-control") ?? "")
        ) {
          try {
            const cache = await caches.open(CACHE_NAME);
            await cache.put(request, response.clone());
          } catch {
            // Cache Storageが利用できない場合もオンライン応答を返す。
          }
        }
        return response;
      } catch {
        let cached;
        try {
          cached = await caches.match(request);
        } catch {
          cached = undefined;
        }
        if (cached) return cached;
        throw new Error("Static resource is unavailable offline");
      }
    })(),
  );
});
