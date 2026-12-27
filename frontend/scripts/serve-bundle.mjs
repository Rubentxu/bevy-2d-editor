/**
 * Minimal static server for the autonomous production bundle
 * (TASK-522). Serves a built `dist/` directory — or the extracted
 * web tarball contents — with no Vite dev server and no checkout:
 *
 *   node scripts/serve-bundle.mjs [rootDir] [--port N] [--host H]
 *
 * Defaults: root = `../dist` relative to this script, host
 * 127.0.0.1, port `$PORT` or 8000. Env overrides: `BUNDLE_ROOT`,
 * `HOST`, `PORT`.
 *
 * Contract (DIST-03 AC #2):
 *  - `*.wasm` is served as `application/wasm`; JS/CSS/JSON/fonts/
 *    images get correct MIME types.
 *  - A missing file is a `404 text/plain` — never the SPA fallback.
 *    The `index.html` fallback applies only to extension-less
 *    navigation paths, so `/examples/…/missing.json` or
 *    `/gallery/index.json` can never be misread as HTML/JSON.
 *  - Path traversal outside the root is a 404.
 */
import { createServer } from "node:http";
import { readFile, stat } from "node:fs/promises";
import { dirname, extname, join, normalize, resolve, sep } from "node:path";
import { fileURLToPath } from "node:url";
import process from "node:process";

const MIME_TYPES = {
  ".html": "text/html; charset=utf-8",
  ".js": "text/javascript; charset=utf-8",
  ".mjs": "text/javascript; charset=utf-8",
  ".css": "text/css; charset=utf-8",
  ".json": "application/json; charset=utf-8",
  ".webmanifest": "application/manifest+json; charset=utf-8",
  ".wasm": "application/wasm",
  ".png": "image/png",
  ".jpg": "image/jpeg",
  ".jpeg": "image/jpeg",
  ".svg": "image/svg+xml",
  ".ico": "image/x-icon",
  ".woff": "font/woff",
  ".woff2": "font/woff2",
  ".ttf": "font/ttf",
  ".md": "text/markdown; charset=utf-8",
  ".txt": "text/plain; charset=utf-8",
};

function parseArgs(argv) {
  const options = { root: null, port: null, host: null };
  for (let i = 0; i < argv.length; i += 1) {
    const arg = argv[i];
    if (arg === "--port") options.port = Number(argv[++i]);
    else if (arg === "--host") options.host = argv[++i];
    else if (arg.startsWith("--port=")) options.port = Number(arg.slice("--port=".length));
    else if (arg.startsWith("--host=")) options.host = arg.slice("--host=".length);
    else if (!arg.startsWith("--") && options.root === null) options.root = arg;
    else throw new Error(`serve-bundle: unexpected argument ${arg}`);
  }
  return options;
}

const scriptDir = dirname(fileURLToPath(import.meta.url));
const args = parseArgs(process.argv.slice(2));
const root = resolve(
  args.root ?? process.env.BUNDLE_ROOT ?? join(scriptDir, "..", "dist"),
);
const port = args.port ?? (process.env.PORT ? Number(process.env.PORT) : 8000);
const host = args.host ?? process.env.HOST ?? "127.0.0.1";
if (!Number.isInteger(port) || port < 0 || port > 65535) {
  console.error(`serve-bundle: invalid port ${port}`);
  process.exit(2);
}

async function sendFile(res, method, filePath) {
  const body = method === "HEAD" ? undefined : await readFile(filePath);
  const ext = extname(filePath).toLowerCase();
  // TASK-529: sw.js / build-identity.json / the manifest must
  // revalidate on every fetch — the service-worker update check
  // and the page's build-identity read depend on never serving a
  // stale copy from an HTTP cache. They keep the default no-cache
  // branch below explicitly rather than by accident.
  const baseName = filePath.split(sep).pop() ?? "";
  const alwaysRevalidate =
    baseName === "sw.js" ||
    baseName === "build-identity.json" ||
    baseName === "manifest.webmanifest";
  res.writeHead(200, {
    "content-type": MIME_TYPES[ext] ?? "application/octet-stream",
    "content-length": (await stat(filePath)).size,
    "cache-control": alwaysRevalidate
      ? "no-cache"
      : filePath.endsWith(`${sep}index.html`)
      ? "no-cache"
      : filePath.includes(`${sep}assets${sep}`)
        ? "public, max-age=31536000, immutable"
        : "no-cache",
  });
  res.end(body);
}

function send404(res, method) {
  const body = method === "HEAD" ? undefined : "Not found\n";
  res.writeHead(404, {
    "content-type": "text/plain; charset=utf-8",
    "content-length": body ? Buffer.byteLength(body) : 0,
  });
  res.end(body);
}

const server = createServer(async (req, res) => {
  const method = req.method ?? "GET";
  if (method !== "GET" && method !== "HEAD") {
    res.writeHead(405, { allow: "GET, HEAD" });
    res.end("Method not allowed\n");
    return;
  }
  let pathname;
  try {
    pathname = decodeURIComponent(new URL(req.url ?? "/", "http://bundle.local").pathname);
  } catch {
    send404(res, method);
    return;
  }
  const rel = normalize(pathname).replace(/^([/\\])+/, "");
  const filePath = resolve(join(root, rel));
  if (filePath !== root && !filePath.startsWith(root + sep)) {
    send404(res, method);
    return;
  }
  try {
    const info = await stat(filePath);
    if (info.isFile()) {
      await sendFile(res, method, filePath);
      return;
    }
    if (info.isDirectory()) {
      await sendFile(res, method, join(filePath, "index.html"));
      return;
    }
  } catch {
    // Fall through to the SPA-fallback decision below.
  }
  // SPA fallback: only extension-less navigation paths. Any missing
  // path that looks like a file (has an extension) is a plain 404,
  // so a missing sample/gallery/asset can never be served as HTML.
  const lastSegment = pathname.split("/").pop() ?? "";
  const acceptsHtml = (req.headers.accept ?? "").includes("text/html");
  if (!lastSegment.includes(".") && acceptsHtml) {
    try {
      await sendFile(res, method, join(root, "index.html"));
      return;
    } catch {
      // No index.html in the bundle root: plain 404 below.
    }
  }
  send404(res, method);
});

server.listen(port, host, () => {
  console.log(`[serve-bundle] serving ${root} at http://${host}:${port}/`);
});
