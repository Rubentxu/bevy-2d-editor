import { test, expect } from "@playwright/test";
import { existsSync, readdirSync, readFileSync } from "node:fs";
import { join, relative } from "node:path";
import { fileURLToPath } from "node:url";

/**
 * Window-surface fitness function (TASK-19 AC2).
 *
 * Ratchet semantics, following the archcheck-inventory idiom
 * (`tools/archcheck-globals`): the allowlists below enumerate TODAY's
 * violations exactly (file -> binding -> count). Each scan must match its
 * allowlist EXACTLY, so a new violation, a grown count, or a stale entry
 * (violation fixed but list not shrunk) all fail. The lists can only shrink;
 * migrating a component to a service means deleting its line here in the
 * same change.
 *
 * Rules:
 *  (a) No `components/` (or `features/`, if it appears) file imports
 *      `services/bridge-call` directly — components must reach the engine
 *      through services. The six inventoried components below are the
 *      residual backlog for that migration.
 *  (b) No code outside `engine-bridge.ts` / `services/EditorGateway.ts`
 *      assigns to `window.*`. Reads are not policed here; mutation is.
 *  (c) Test-only operations inventoried in TASK-19 live on the DEV-gated
 *      `window.__editorTest__` namespace and never as top-level
 *      `(window as any).<name> =` assignments in `engine-bridge.ts`.
 */

const srcRoot = fileURLToPath(new URL("../src", import.meta.url));

const BRIDGE_CALL_ALLOWLIST: Record<string, number> = {
  "components/AddComponentButton.tsx": 1,
  "components/ChangeWorkbenchPanel.tsx": 1,
  "components/ProjectAssetBrowser.tsx": 1,
  "components/RuntimePreviewInspector.tsx": 1,
  "components/SchemaAuthoringPanel.tsx": 1,
  "components/SearchTab.tsx": 1,
  "components/StatusBar.tsx": 2,
};

const WINDOW_MUTATION_EXEMPT = new Set([
  "engine-bridge.ts",
  "services/EditorGateway.ts",
]);

const WINDOW_MUTATION_ALLOWLIST: Record<string, Record<string, number>> = {
  "App.tsx": { __openAIPanel: 1 },
  "hooks/useEditorWorkspaceController.ts": {
    __openAIPanel: 1,
    __openAIPanelPending: 1,
    __setEditorMode: 1,
    __setSelectedEntityId: 1,
  },
  "services/validation-center.ts": {
    __recordAIProposalFailure: 1,
    __registerSchemaIssue: 1,
  },
};

const WINDOW_ASSIGN_PATTERNS: RegExp[] = [
  /\(\s*window\s+as\s+any\s*\)\s*\.\s*(\w+)\s*=(?![=>])/g,
  /\(\s*window\s+as\s+unknown\s+as\s*\{[^}]*\}\s*\)\s*\.\s*(\w+)\s*=(?![=>])/gs,
  /\bwindow\s*\.\s*(\w+)\s*=(?![=>])/g,
  /\bwindow\s*\[\s*["'](\w+)["']\s*\]\s*=(?![=>])/g,
];

/** Top-level names moved onto `window.__editorTest__` by TASK-19 AC1. */
const MOVED_TEST_OPS = [
  "__engineReady",
  "__engineInitState",
  "__rehydrateProjectStore",
  "__initProjectStoreForTest",
  "__getEditorMode",
  "__allowEngineInit",
  "sendMoveSprite",
  "submit_plugin_change_set",
];

function listSourceFiles(dir: string): string[] {
  if (!existsSync(dir)) return [];
  const out: string[] = [];
  for (const entry of readdirSync(dir, { withFileTypes: true })) {
    const full = join(dir, entry.name);
    if (entry.isDirectory()) out.push(...listSourceFiles(full));
    else if (/\.(ts|tsx)$/.test(entry.name)) out.push(full);
  }
  return out;
}

function rel(file: string): string {
  return relative(srcRoot, file).split(/[\\/]/).join("/");
}

test.describe("window surface fitness (TASK-19 AC2)", { tag: ["@domain"] }, () => {
  test("components/features import bridge-call only per allowlist", () => {
    const actual: Record<string, number> = {};
    for (const base of ["components", "features"]) {
      for (const file of listSourceFiles(join(srcRoot, base))) {
        const text = readFileSync(file, "utf8");
        const fromImports =
          text.match(/from\s+["'][^"']*services\/bridge-call["']/g) ?? [];
        const sideEffectImports =
          text.match(/import\s+["'][^"']*services\/bridge-call["']/g) ?? [];
        const count = fromImports.length + sideEffectImports.length;
        if (count > 0) actual[rel(file)] = count;
      }
    }
    expect(
      actual,
      "bridge-call imports in components/features must match the ratchet allowlist exactly (new/grown = fail; fixed = shrink the list)",
    ).toEqual(BRIDGE_CALL_ALLOWLIST);
  });

  test("window mutation outside engine-bridge/EditorGateway stays within allowlist", () => {
    const actual: Record<string, Record<string, number>> = {};
    for (const file of listSourceFiles(srcRoot)) {
      const r = rel(file);
      if (WINDOW_MUTATION_EXEMPT.has(r)) continue;
      const text = readFileSync(file, "utf8");
      const bindings: Record<string, number> = {};
      for (const pattern of WINDOW_ASSIGN_PATTERNS) {
        for (const m of text.matchAll(pattern)) {
          bindings[m[1]] = (bindings[m[1]] ?? 0) + 1;
        }
      }
      if (Object.keys(bindings).length > 0) actual[r] = bindings;
    }
    expect(
      actual,
      "window.* assignments outside engine-bridge.ts/EditorGateway.ts must match the ratchet allowlist exactly (new/grown = fail; fixed = shrink the list)",
    ).toEqual(WINDOW_MUTATION_ALLOWLIST);
  });

  test("test-only operations stay on the DEV-gated __editorTest__ namespace", () => {
    const bridge = readFileSync(join(srcRoot, "engine-bridge.ts"), "utf8");
    expect(bridge).toContain("__editorTest__");
    expect(bridge).toContain("import.meta.env.DEV");
    for (const name of MOVED_TEST_OPS) {
      expect(
        bridge,
        `${name} must not be assigned at top level; it belongs on window.__editorTest__ (TASK-19 AC1)`,
      ).not.toMatch(new RegExp(`\\(window as any\\)\\.${name}\\s*=(?![=>])`));
    }
  });
});
