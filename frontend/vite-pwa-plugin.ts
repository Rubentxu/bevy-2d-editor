import { createHash } from "crypto";
import {
  existsSync,
  readFileSync,
  readdirSync,
  statSync,
  writeFileSync,
} from "fs";
import { dirname, isAbsolute, join, resolve, sep } from "path";
import { fileURLToPath } from "url";
import type { Plugin } from "vite";

const __dirname = dirname(fileURLToPath(import.meta.url));

/**
 * TASK-529 (DIST-10): generate the installable-PWA surface of the
 * autonomous production bundle — `sw.js` (from `sw.template.js`)
 * and `build-identity.json` — versioned against the bundle's own
 * content identity.
 *
 * Identity: the buildId is a SHA-256 over the sorted
 * `relpath + sha256(file)` entries of `index.html`, the manifest,
 * the icons and every file under `assets/`. Any byte change in the
 * shipped JS/CSS/WASM/fonts changes the id, and the generated
 * service worker (whose bytes therefore change) is what browsers
 * use to detect a new version. The candidate identity from
 * TASK-520 is assigned later, by packaging, outside the bundle;
 * this in-bundle id is the version the SW caches are named after,
 * and `build-identity.json` declares exactly that derivation.
 *
 * The precache list is the coherent shell only: `index.html`, the
 * manifest, the icons and the content-hashed `assets/` files that
 * actually exist in `dist/`. Project/sample data under
 * `examples/`, `gallery/` and `kits/` is deliberately excluded —
 * the worker never caches it (see `sw.template.js`).
 *
 * A bundle missing its entry script, stylesheet, WASM or manifest
 * fails the build loudly rather than shipping a broken PWA.
 */

function walkFiles(dirAbs: string, relBase: string): string[] {
  const out: string[] = [];
  for (const entry of readdirSync(dirAbs, { withFileTypes: true })) {
    const rel = relBase ? `${relBase}/${entry.name}` : entry.name;
    const abs = join(dirAbs, entry.name);
    if (entry.isDirectory()) out.push(...walkFiles(abs, rel));
    else if (entry.isFile()) out.push(rel);
  }
  return out.sort();
}

function sha256File(abs: string): string {
  return createHash("sha256").update(readFileSync(abs)).digest("hex");
}

export function pwaPlugin(): Plugin {
  let outDir = resolve(__dirname, "dist");
  return {
    name: "bevy2d-pwa",
    apply: "build",
    configResolved(config) {
      outDir = isAbsolute(config.build.outDir)
        ? config.build.outDir
        : resolve(config.root, config.build.outDir);
    },
    closeBundle() {
      const assetsDir = resolve(outDir, "assets");
      if (!existsSync(assetsDir) || !statSync(assetsDir).isDirectory()) {
        throw new Error(
          `[pwa] assets directory missing in bundle: ${assetsDir}`,
        );
      }
      const assetFiles = walkFiles(assetsDir, "assets");
      const hasJs = assetFiles.some((f) => f.endsWith(".js"));
      const hasCss = assetFiles.some((f) => f.endsWith(".css"));
      const wasmFiles = assetFiles.filter((f) => f.endsWith(".wasm"));
      const shellFiles = [
        "index.html",
        "manifest.webmanifest",
        join("pwa", "icon-192.png"),
        join("pwa", "icon-512.png"),
      ];
      for (const rel of shellFiles) {
        const abs = resolve(outDir, rel);
        if (
          !existsSync(abs) ||
          !statSync(abs).isFile() ||
          statSync(abs).size === 0
        ) {
          throw new Error(
            `[pwa] required PWA shell file missing/empty in bundle: ${rel}`,
          );
        }
      }
      if (!hasJs || !hasCss || wasmFiles.length !== 1) {
        throw new Error(
          `[pwa] bundle must contain JS, CSS and exactly one WASM asset (js=${hasJs} css=${hasCss} wasm=${wasmFiles.length})`,
        );
      }

      const identityFiles = [...shellFiles, ...assetFiles].sort();
      const hash = createHash("sha256");
      let precacheBytes = 0;
      for (const rel of identityFiles) {
        const abs = resolve(outDir, rel);
        precacheBytes += statSync(abs).size;
        hash.update(`${rel.split(sep).join("/")}\0${sha256File(abs)}\n`);
      }
      const buildId = hash.digest("hex").slice(0, 20);

      const precacheUrls = [...shellFiles, ...assetFiles].map((rel) =>
        rel.split(sep).join("/"),
      );
      const template = readFileSync(
        resolve(__dirname, "sw.template.js"),
        "utf8",
      );
      const swSource = template
        .replaceAll("__BUILD_ID__", buildId)
        .replaceAll("__PRECACHE_URLS__", JSON.stringify(precacheUrls));
      if (
        swSource.includes('"__BUILD_ID__"') ||
        swSource.includes("= __PRECACHE_URLS__;")
      ) {
        // (The template's header comment mentions the placeholder
        // names in prose; only the quoted/assignment forms must be
        // substituted.)
        throw new Error(
          "[pwa] sw.template.js placeholders were not fully substituted",
        );
      }
      writeFileSync(resolve(outDir, "sw.js"), swSource);
      writeFileSync(
        resolve(outDir, "build-identity.json"),
        `${JSON.stringify(
          {
            buildId,
            identity:
              "sha256 over index.html + manifest.webmanifest + pwa icons + assets/ (relpath + per-file sha256), truncated to 20 hex chars",
            precache: { files: precacheUrls.length, bytes: precacheBytes },
            note: "In-bundle content identity (TASK-529). The TASK-520 candidate_id is assigned by packaging outside the bundle; SW caches are named bevy2d-{precache,runtime}-<buildId>.",
          },
          null,
          2,
        )}\n`,
      );
      console.log(
        `[pwa] buildId=${buildId} precache ${precacheUrls.length} files (${precacheBytes} bytes) -> sw.js + build-identity.json`,
      );
    },
  };
}
