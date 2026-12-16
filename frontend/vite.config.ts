import { defineConfig, type Plugin } from "vite";
import react from "@vitejs/plugin-react";
import wasm from "vite-plugin-wasm";
import { createReadStream, existsSync, statSync } from "fs";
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
 */
function examplesStaticPlugin(): Plugin {
  const examplesDir = resolve(__dirname, "..", "examples");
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
    if (!url.startsWith("/examples/")) {
      next();
      return;
    }
    const rel = decodeURIComponent(
      url.slice("/examples/".length).split("?")[0],
    );
    const filePath = resolve(examplesDir, rel);
    if (filePath !== examplesDir && !filePath.startsWith(examplesDir + sep)) {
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
    name: "examples-static",
    configureServer(server) {
      server.middlewares.use(serve as never);
    },
    configurePreviewServer(server) {
      server.middlewares.use(serve as never);
    },
  };
}

export default defineConfig({
  plugins: [react(), wasm(), wasmPackPlugin(), examplesStaticPlugin()],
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
