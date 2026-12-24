import { defineConfig, type Plugin } from "vite";
import react from "@vitejs/plugin-react";
import wasm from "vite-plugin-wasm";
import { createReadStream, existsSync, readdirSync, statSync } from "fs";
import { dirname, resolve, sep } from "path";
import { fileURLToPath } from "url";
import { wasmPackPlugin } from "./vite-wasm-pack-plugin";

const __dirname = dirname(fileURLToPath(import.meta.url));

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
 * Production `vite build` output is unaffected (same limitation the
 * pre-existing tour loader documented as REQ-9).
 *
 * TASK-370: the same middleware also serves the composition
 * gallery at `/gallery/...` (manifests plus the generated
 * `/gallery/index.json` listing) and the gallery source
 * packages at `/kits/...`, so the EditorGateway gallery read
 * lane can fetch real manifests in dev/preview instead of
 * falling through to the SPA fallback. Production builds
 * still ship no gallery files (REQ-9 limitation above); the
 * gateway surfaces that as a typed fetch error, never as an
 * empty listing.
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

export default defineConfig({
  plugins: [react(), wasm(), wasmPackPlugin(), repoStaticPlugin()],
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
