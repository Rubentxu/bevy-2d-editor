import { defineConfig, type Plugin } from "vite";
import react from "@vitejs/plugin-react";
import wasm from "vite-plugin-wasm";
import {
  copyFileSync,
  createReadStream,
  existsSync,
  mkdirSync,
  readFileSync,
  readdirSync,
  statSync,
  writeFileSync,
} from "fs";
import { dirname, isAbsolute, join, resolve, sep } from "path";
import { fileURLToPath } from "url";
import { wasmPackPlugin } from "./vite-wasm-pack-plugin";
import { pwaPlugin } from "./vite-pwa-plugin";

const __dirname = dirname(fileURLToPath(import.meta.url));

/**
 * TASK-329: Content-Security-Policy for the served bundle, injected as a
 * `<meta>` so it travels with the built `dist/` (the README static-server
 * path gets it with no server headers). Vite dev (`ctx.server` set) needs
 * `'unsafe-inline'` scripts for the React preamble/HMR client; the
 * production build omits it there (and `'unsafe-eval'` in dev only, for
 * the vite HMR stack and spec bridge stubs built with `new Function`).
 * Directive rationale, by what the app loads:
 *  - `default-src 'self'` baseline; `object-src 'none'`; base/form locked.
 *  - `script-src 'self' 'wasm-unsafe-eval'`: bundled module + wasm-pack
 *    glue (`WebAssembly.instantiate` requires wasm-unsafe-eval).
 *  - `style-src 'unsafe-inline'`: index.html inline `<style>`, React
 *    style attributes, CodeMirror runtime style injection.
 *  - `img-src`/`media-src`/`font-src`: `'self'` plus `data:`/`blob:` for
 *    canvas/OPFS-blob previews and generated thumbnails.
 *  - `connect-src`: `'self'` (same-origin /examples, /gallery, /kits
 *    fetches) plus localhost http(s) (local AI proxy, default
 *    http://localhost:11435, user-configurable) and ws in dev (HMR).
 *    OPFS is not a network fetch; WebMCP is a browser API, not a fetch.
 *  - `worker-src 'self' blob:`: no app workers today; kept minimal for
 *    bundled library workers.
 * `frame-ancestors`/`report-uri` are ignored inside `<meta>` per spec and
 * are therefore not emitted.
 */
function cspPlugin(): Plugin {
  const buildPolicy = [
    "default-src 'self'",
    "script-src 'self' 'wasm-unsafe-eval'",
    "style-src 'self' 'unsafe-inline'",
    "img-src 'self' data: blob:",
    "font-src 'self' data:",
    "media-src 'self' blob: data:",
    "connect-src 'self' http://localhost:* https://localhost:*",
    "worker-src 'self' blob:",
    "object-src 'none'",
    "base-uri 'self'",
    "form-action 'self'",
  ].join("; ");
  const devPolicy = buildPolicy
    .replace(
      "script-src 'self'",
      "script-src 'self' 'unsafe-inline' 'unsafe-eval'",
    )
    .replace(
      "connect-src 'self'",
      "connect-src 'self' ws://localhost:* wss://localhost:*",
    );
  return {
    name: "csp",
    transformIndexHtml: {
      order: "pre",
      handler(html, ctx) {
        const policy = ctx.server ? devPolicy : buildPolicy;
        return html.replace(
          "</head>",
          `<meta http-equiv="Content-Security-Policy" content="${policy}" />\n  </head>`,
        );
      },
    },
  };
}

const MIME_TYPES: Record<string, string> = {
  ".json": "application/json",
  ".png": "image/png",
  ".jpg": "image/jpeg",
  ".jpeg": "image/jpeg",
  ".svg": "image/svg+xml",
  ".md": "text/markdown; charset=utf-8",
};

/**
 * TASK-148: serve the repo-root `examples/` projects at
 * `/examples/<sample-id>/...` in dev and preview.
 *
 * `services/sampleLoader.ts` fetches example files from those URLs.
 * `server.fs.allow: [".."]` alone does not register such a route —
 * without this middleware the request falls through to the SPA
 * fallback and the loader writes `index.html` into OPFS where a
 * project file belongs. Only files under the real `examples/`
 * directory are served; everything else falls through untouched.
 *
 * TASK-522: the production build no longer has the REQ-9 gap.
 * `bundleStaticPlugin` below copies the announced files into
 * `dist/` (the two registered samples from the shared
 * `bundle-inventory.json`, the gallery manifests + generated
 * index + the one source file per manifest the gateway fetches,
 * and the root licenses), so a plain static server serves the
 * same URLs with no checkout. This middleware remains the
 * dev/preview source for those URLs.
 *
 * TASK-370: the same middleware also serves the composition
 * gallery at `/gallery/...` (manifests plus the generated
 * `/gallery/index.json` listing) and the gallery source
 * packages at `/kits/...`, so the EditorGateway gallery read
 * lane can fetch real manifests in dev/preview instead of
 * falling through to the SPA fallback.
 */
function repoStaticPlugin(): Plugin {
  const dirs: Record<string, string> = {
    "/examples/": resolve(__dirname, "..", "examples"),
    "/gallery/": resolve(__dirname, "..", "gallery"),
    "/kits/": resolve(__dirname, "..", "kits"),
  };
  const galleryDir = dirs["/gallery/"];
  const serve = (
    req: { url?: string },
    res: {
      statusCode: number;
      setHeader(name: string, value: string): void;
      end(body?: string): void;
    },
    next: () => void,
  ) => {
    const url = req.url ?? "";
    // Generated gallery index (TASK-370): the directory is the
    // single source of truth, so a newly shipped manifest is
    // listed without any frontend code change.
    if (url.split("?")[0] === "/gallery/index.json") {
      const manifests = readdirSync(galleryDir)
        .filter((name) => name.endsWith(".gallery.json"))
        .sort()
        .map((name) => `/gallery/${name}`);
      res.setHeader("Content-Type", "application/json");
      res.end(JSON.stringify({ manifests }));
      return;
    }
    const prefix = Object.keys(dirs).find((candidate) =>
      url.startsWith(candidate),
    );
    if (!prefix) {
      next();
      return;
    }
    const baseDir = dirs[prefix];
    const rel = decodeURIComponent(url.slice(prefix.length).split("?")[0]);
    const filePath = resolve(baseDir, rel);
    if (filePath !== baseDir && !filePath.startsWith(baseDir + sep)) {
      res.statusCode = 403;
      res.end("Forbidden");
      return;
    }
    if (!existsSync(filePath) || !statSync(filePath).isFile()) {
      res.statusCode = 404;
      res.end("Not found");
      return;
    }
    const ext = filePath.slice(filePath.lastIndexOf(".")).toLowerCase();
    res.setHeader(
      "Content-Type",
      MIME_TYPES[ext] ?? "application/octet-stream",
    );
    createReadStream(filePath).pipe(res as never);
  };
  return {
    name: "repo-static",
    configureServer(server) {
      server.middlewares.use(serve as never);
    },
    configurePreviewServer(server) {
      server.middlewares.use(serve as never);
    },
  };
}

interface BundleInventoryFile {
  readonly opfsPath: string;
  readonly localPath: string;
  readonly kind: string;
}

interface BundleInventory {
  readonly samples: Readonly<
    Record<string, { readonly label: string; readonly files: readonly BundleInventoryFile[] }>
  >;
}

/**
 * TASK-522: make the production `dist/` autonomous — copy exactly
 * the announced static files the app fetches at runtime, next to
 * the built `index.html`/`assets/`:
 *
 *  - each registered sample's files (`examples/<id>/<localPath>`)
 *    from the shared `bundle-inventory.json` table the loader in
 *    `src/services/sampleLoader.ts` reads — nothing else under
 *    `examples/` (no feedback notes, screenshots, or exports);
 *  - the gallery (`gallery/*.gallery.json` plus a generated
 *    `gallery/index.json` with the same shape the dev middleware
 *    produces) and, per manifest, the single source file the
 *    gateway fetches (`kits/<…>/kit.json`, `kits/<…>/generator.json`,
 *    or the example-scene file) under its repo-relative path;
 *  - `LICENSE-MIT` / `LICENSE-APACHE` at the bundle root.
 *
 * A missing or empty announced file fails the build loudly: the
 * bundle must never ship a reference it cannot resolve. Audit the
 * result with `scripts/check-bundle-assets.mjs`.
 */
function bundleStaticPlugin(): Plugin {
  const repoRoot = resolve(__dirname, "..");
  let outDir = resolve(__dirname, "dist");
  const inventory = JSON.parse(
    readFileSync(resolve(__dirname, "bundle-inventory.json"), "utf8"),
  ) as BundleInventory;

  const copyAnnounced = (sourceAbs: string, bundleRel: string): void => {
    if (!existsSync(sourceAbs) || !statSync(sourceAbs).isFile()) {
      throw new Error(
        `[bundle-static] announced file missing in checkout: ${sourceAbs} (bundle path ${bundleRel})`,
      );
    }
    if (statSync(sourceAbs).size === 0) {
      throw new Error(`[bundle-static] announced file is empty: ${sourceAbs}`);
    }
    const destAbs = resolve(outDir, bundleRel);
    mkdirSync(dirname(destAbs), { recursive: true });
    copyFileSync(sourceAbs, destAbs);
  };

  return {
    name: "bundle-static-assets",
    apply: "build",
    configResolved(config) {
      outDir = isAbsolute(config.build.outDir)
        ? config.build.outDir
        : resolve(config.root, config.build.outDir);
    },
    closeBundle() {
      let copied = 0;
      for (const [sampleId, definition] of Object.entries(inventory.samples)) {
        for (const file of definition.files) {
          copyAnnounced(
            resolve(repoRoot, "examples", sampleId, file.localPath),
            join("examples", sampleId, file.localPath),
          );
          copied += 1;
        }
      }
      const galleryDir = resolve(repoRoot, "gallery");
      const manifestNames = readdirSync(galleryDir)
        .filter((name) => name.endsWith(".gallery.json"))
        .sort();
      for (const name of manifestNames) {
        copyAnnounced(resolve(galleryDir, name), join("gallery", name));
        copied += 1;
        const manifest = JSON.parse(
          readFileSync(resolve(galleryDir, name), "utf8"),
        ) as { kind?: string; source?: { path?: string } };
        const sourcePath = manifest.source?.path;
        if (!sourcePath) {
          throw new Error(`[bundle-static] gallery manifest ${name} declares no source.path`);
        }
        // Same resolution the gateway applies in `gallerySourceUrl`.
        const sourceRel =
          manifest.kind === "kit"
            ? `${sourcePath}/kit.json`
            : manifest.kind === "generator"
              ? `${sourcePath}/generator.json`
              : sourcePath;
        copyAnnounced(resolve(repoRoot, sourceRel), sourceRel);
        copied += 1;
      }
      writeFileSync(
        resolve(outDir, "gallery", "index.json"),
        `${JSON.stringify({ manifests: manifestNames.map((n) => `/gallery/${n}`) })}\n`,
      );
      for (const license of ["LICENSE-MIT", "LICENSE-APACHE"]) {
        copyAnnounced(resolve(repoRoot, license), license);
        copied += 1;
      }
      console.log(
        `[bundle-static] copied ${copied} announced files into ${outDir} (examples/, gallery/, gallery sources, licenses)`,
      );
    },
  };
}

export default defineConfig({
  plugins: [
    cspPlugin(),
    react(),
    wasm(),
    wasmPackPlugin(),
    repoStaticPlugin(),
    bundleStaticPlugin(),
    pwaPlugin(),
  ],
  server: {
    fs: {
      allow: [".."],
    },
  },
  optimizeDeps: {
    include: [
      "@uiw/react-codemirror",
      "@codemirror/lang-rust",
      "@uiw/codemirror-theme-vscode",
    ],
    exclude: ["./src/wasm/editor_core.js"],
  },
});
