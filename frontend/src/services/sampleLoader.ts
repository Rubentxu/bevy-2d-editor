/**
 * Production loader for the canonical example projects in
 * `examples/` at the repo root, served by the Vite dev/preview server
 * at `/examples/<sample-id>/...` (see `vite.config.ts`).
 *
 * Registered samples (TASK-148):
 *   - `platformer-minimal` — the tour sample, auto-loaded by
 *     `components/TutorialStepper.tsx` when the Welcome Tour opens.
 *   - `demo-plataformas` — the platformer demo built with the editor
 *     GUI (TASK-144); openable from the GUI via the onboarding banner,
 *     the File menu, and the command palette.
 *
 * For each entry in a sample's file table the loader fetches
 * `/examples/<sample-id>/<localPath>`:
 *   - `text` entries are written to OPFS via `window.opfs_save_file`.
 *   - `texture` entries (PNG sprites under `resources/`) are fetched
 *     as bytes and imported through the same `import_asset_file`
 *     bridge the GUI import uses (`services/asset-files.ts`), so the
 *     binary body and its `.meta.json` sidecar land exactly as a
 *     manual import would leave them.
 *
 * Text writes through the raw `opfs_save_file` bridge bypass the
 * engine's in-memory project-store mirror, and `load_project` reads
 * only that mirror — so after writing, the loader calls
 * `window.rehydrate_project_store` (registered unconditionally by
 * `engine-bridge.ts` for this flow) to re-read OPFS into the mirror.
 * Without it the caller would see "project.json not found".
 *
 * Failures are best-effort: a single fetch/save error does not abort
 * the loop. All errors are collected into a single `errors[]` array
 * and surfaced via the `MountResult` shape, so the caller can show one
 * concatenated message. The function never throws.
 *
 * This module does NOT call `load_project` — that is the caller's
 * responsibility (the TutorialStepper bridge and the scene handlers
 * invoke it after this returns). Splitting the two keeps the loader
 * reusable from contexts that want raw OPFS writes without an engine
 * reload.
 *
 * Note: `demo-plataformas` ships copies of its two logic graphs under
 * `logic-graphs/`, but they are byte-identical to the engine's
 * built-in recipes (`crates/editor-bevy/recipes/`) that the scene's
 * LogicBindings reference (`lga_recipe_jump`, `lga_recipe_proximity`),
 * so they are deliberately not mounted as user graphs — the builtins
 * are already registered wherever the editor runs.
 *
 * @see docs/sddk/load-sample-real-loader/specification.md REQ-1
 * @see docs/sddk/load-sample-real-loader/design.md §2
 */

import { getBridgeFn } from "./EditorGateway";

export interface OpfsFileEntry {
  readonly opfsPath: string;
  readonly localPath: string;
}

/** Repo example projects openable from the GUI. */
export type SampleId = "platformer-minimal" | "demo-plataformas";

export type SampleFileKind = "text" | "texture";

export interface SampleFileEntry extends OpfsFileEntry {
  /** `text` → `opfs_save_file`; `texture` → `import_asset_file`. */
  readonly kind: SampleFileKind;
}

export interface SampleDefinition {
  readonly id: SampleId;
  /** Human-visible example name (menus, toasts). */
  readonly label: string;
  readonly files: readonly SampleFileEntry[];
}

/**
 * Canonical mapping from OPFS path (where the editor reads from) to
 * `examples/platformer-minimal/<file>` (where the loader fetches from).
 * The shape is single-source — `tests/helpers/sample-loader.ts` imports
 * `OPFS_FILES` so production code and tests share one mapping table.
 */
const PLATFORMER_MINIMAL_FILES: readonly SampleFileEntry[] = [
  { opfsPath: "project.json", localPath: "project.json", kind: "text" },
  {
    opfsPath: "schemas/game.PlayerController.schema.json",
    localPath: "schemas/game.PlayerController.schema.json",
    kind: "text",
  },
  {
    opfsPath: "schemas/game.EnemyPatrol.schema.json",
    localPath: "schemas/game.EnemyPatrol.schema.json",
    kind: "text",
  },
  {
    opfsPath: "scenes/main.scene.json",
    localPath: "scenes/main.scene.json",
    kind: "text",
  },
  {
    opfsPath: "assets/characters/player.asset.json",
    localPath: "scene-assets/characters/player.actor.json",
    kind: "text",
  },
  {
    opfsPath: "assets/characters/enemy.asset.json",
    localPath: "scene-assets/characters/enemy.actor.json",
    kind: "text",
  },
  {
    opfsPath: "assets/environment/ground.asset.json",
    localPath: "scene-assets/environment/ground.fragment.json",
    kind: "text",
  },
  {
    opfsPath: "assets/effects/pickup.asset.json",
    localPath: "scene-assets/effects/pickup.actor.json",
    kind: "text",
  },
  {
    opfsPath: "logic_graphs/contact-death.logic.json",
    localPath: "logic-graphs/contact-death.logic.json",
    kind: "text",
  },
];

const demoTexture = (name: string): SampleFileEntry => ({
  opfsPath: `resources/${name}`,
  localPath: `resources/${name}`,
  kind: "texture",
});

/** `examples/demo-plataformas/` — project, scene, and sprite textures. */
const DEMO_PLATAFORMAS_FILES: readonly SampleFileEntry[] = [
  { opfsPath: "project.json", localPath: "project.json", kind: "text" },
  {
    opfsPath: "scenes/DemoPlataformas.scene.json",
    localPath: "scenes/DemoPlataformas.scene.json",
    kind: "text",
  },
  demoTexture("player.png"),
  demoTexture("player-sheet.png"),
  demoTexture("tile-platform.png"),
  demoTexture("coin.png"),
  demoTexture("coin-sheet.png"),
  demoTexture("goal.png"),
  demoTexture("goal-sheet.png"),
];

/** Registry of example projects the GUI can open. Single source of truth. */
export const SAMPLES: Readonly<Record<SampleId, SampleDefinition>> = {
  "platformer-minimal": {
    id: "platformer-minimal",
    label: "Platformer-Minimal",
    files: PLATFORMER_MINIMAL_FILES,
  },
  "demo-plataformas": {
    id: "demo-plataformas",
    label: "Demo-Plataformas",
    files: DEMO_PLATAFORMAS_FILES,
  },
};

/**
 * TASK-543: the single featured example behind the one-click CTAs
 * (WelcomeOverlay and the empty Hierarchy). One id, one source: both
 * surfaces call the same guarded `handleOpenSample` with this id, so
 * the first-run guidance can never drift between entry points. The
 * other registered example stays reachable from the File menu and
 * the no-saved-project dialog (TASK-542).
 */
export const FEATURED_SAMPLE_ID: SampleId = "demo-plataformas";

/**
 * The tour sample's files, kept under the historical name: tests and
 * the Node-side helper share this exact mapping table.
 */
export const OPFS_FILES: ReadonlyArray<OpfsFileEntry> =
  PLATFORMER_MINIMAL_FILES;

export interface MountResult {
  /** True iff every file of the sample was written successfully. */
  ok: boolean;
  /** Number of files that were written without error. */
  written: number;
  /** Per-file error messages; empty on success. */
  errors: string[];
}

interface OpfsSaveFileBridge {
  (path: string, content: string): Promise<{ ok: boolean; error?: string }>;
}

declare global {
  interface Window {
    opfs_save_file?: OpfsSaveFileBridge;
  }
}

function errorMessage(e: unknown): string {
  return e instanceof Error ? e.message : String(e);
}

function textureAssetName(entry: SampleFileEntry): string {
  return entry.opfsPath.startsWith("resources/")
    ? entry.opfsPath.slice("resources/".length)
    : entry.opfsPath;
}

function textureMimeType(entry: SampleFileEntry): string {
  return entry.localPath.endsWith(".png")
    ? "image/png"
    : "application/octet-stream";
}

/**
 * Fetch every file of `id` from the dev/preview server and write it to
 * OPFS (text via `opfs_save_file`, textures via the GUI's
 * `import_asset_file` path), then rehydrate the engine mirror so a
 * following `load_project()` sees the example. Best-effort: collects
 * per-file errors into `errors[]` and returns `{ok: false}` if any
 * entry failed. Never throws. Does NOT call `load_project`.
 */
export async function mountSample(id: SampleId): Promise<MountResult> {
  const definition = SAMPLES[id];
  if (!definition) {
    return { ok: false, written: 0, errors: [`Unknown sample id: ${id}`] };
  }
  const errors: string[] = [];
  let written = 0;
  let wroteText = false;
  const save = window.opfs_save_file;
  if (typeof save !== "function") {
    return {
      ok: false,
      written: 0,
      errors: ["opfs_save_file bridge is not registered on window"],
    };
  }
  for (const entry of definition.files) {
    const url = `/examples/${id}/${entry.localPath}`;
    try {
      const resp = await fetch(url);
      if (!resp.ok) {
        errors.push(`${entry.localPath}: HTTP ${resp.status}`);
        continue;
      }
      if (entry.kind === "texture") {
        const bytes = new Uint8Array(await resp.arrayBuffer());
        // Dynamic import keeps this module Node-importable (tests
        // import the file tables in Node); the texture path only
        // runs in the browser.
        const { importAssetFile } = await import("./asset-files");
        await importAssetFile(
          textureAssetName(entry),
          textureMimeType(entry),
          bytes,
        );
        written += 1;
      } else {
        const text = await resp.text();
        const result = await save(entry.opfsPath, text);
        if (!result?.ok) {
          errors.push(`${entry.opfsPath}: ${result?.error ?? "unknown"}`);
        } else {
          written += 1;
          wroteText = true;
        }
      }
    } catch (e) {
      errors.push(`${entry.localPath}: ${errorMessage(e)}`);
    }
  }
  if (wroteText) {
    const rehydrate = getBridgeFn("rehydrate_project_store");
    if (typeof rehydrate === "function") {
      try {
        await rehydrate();
      } catch (e) {
        errors.push(`rehydrate_project_store: ${errorMessage(e)}`);
      }
    } else {
      errors.push(
        "rehydrate_project_store bridge binding unavailable; reload the page and retry",
      );
    }
  }
  return { ok: errors.length === 0, written, errors };
}

/**
 * Backwards-compatible entry point for the tour sample. Equivalent to
 * `mountSample("platformer-minimal")`.
 */
export async function mountPlatformerMinimal(): Promise<MountResult> {
  return mountSample("platformer-minimal");
}
