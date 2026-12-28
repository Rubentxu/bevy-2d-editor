/**
 * archcheck-frontend — fixture tests (TASK-723 AST scanner).
 *
 * Covers:
 *   - scanner: static import, multiline import, re-export, dynamic import,
 *     type-level import query
 *   - scanner: tsconfig path alias and real module resolution (not path
 *     segment matching) — engine-bridge.ts vs engine-bridge-utils.ts
 *   - scanner: nested imports across the frontend/src tree, SKIP_DIRS
 *   - scanner: comment/string/template mentions do NOT produce false positives
 *   - classification: test/proof files explicitly classified as test,
 *     excluded from production boundary violations/baseline
 *   - allowlist: per-file + per-directory + forbidden consumer paths
 *   - ratchet: new violations fail, known violations pass, orphans reported
 *   - seed: skips test files; baseline round-trip preserves entries
 */

import {
  existsSync,
  mkdirSync,
  mkdtempSync,
  rmSync,
  writeFileSync,
} from "node:fs";
import { join } from "node:path";
import { tmpdir } from "node:os";

import {
  findTestImports,
  findViolations,
  isAllowed,
  loadBaseline,
  ratchet,
  scanFile,
  scanWorkspace,
  seed,
  writeBaseline,
  type BridgeImport,
} from "./check.ts";

let failures = 0;
const tmpRoot = mkdtempSync(join(tmpdir(), "archcheck-frontend-test-"));

function expect(label: string, cond: boolean): void {
  if (cond) {
    console.log(`  PASS  ${label}`);
  } else {
    console.log(`  FAIL  ${label}`);
    failures++;
  }
}

function makeFrontend(tree: Record<string, string>): void {
  // Every fixture gets the bridge declaration target so real module
  // resolution (not just path matching) is exercised.
  const all: Record<string, string> = {
    "frontend/src/engine-bridge.ts": "export const x = 1;\n",
    ...tree,
  };
  for (const [relPath, content] of Object.entries(all)) {
    const abs = join(tmpRoot, relPath);
    mkdirSync(join(abs, ".."), { recursive: true });
    writeFileSync(abs, content);
  }
}

function bridgeImport(
  file: string,
  overrides: Partial<BridgeImport> = {},
): BridgeImport {
  return {
    file,
    line: 1,
    text: 'import { x } from "../engine-bridge"',
    specifier: "../engine-bridge",
    kind: "static-import",
    scope: "production",
    ...overrides,
  };
}

function cleanup(): void {
  if (existsSync(tmpRoot)) {
    rmSync(tmpRoot, { recursive: true, force: true });
  }
}

try {
  // ── Scanner: detects a single bridge import ──────────────────────────────
  {
    makeFrontend({
      "frontend/src/hooks/useFoo.ts":
        'import { getSnapshot } from "../engine-bridge";\n',
      "frontend/src/components/Bar.tsx":
        "export const Bar = () => null;\n",
    });
    const result = scanWorkspace(tmpRoot);
    expect("scanner: finds bridge import in hooks", result.imports.length === 1);
    expect(
      "scanner: source file path is repo-relative",
      result.imports[0].file === "frontend/src/hooks/useFoo.ts",
    );
    expect("scanner: line is 1-based", result.imports[0].line === 1);
    expect(
      "scanner: static import classified production",
      result.imports[0].kind === "static-import" &&
        result.imports[0].scope === "production",
    );
    const direct = scanFile(join(tmpRoot, "frontend/src/hooks/useFoo.ts"), tmpRoot);
    expect("scanner: scanFile exported helper matches", direct.length === 1);
  }
  cleanup();

  // ── Scanner: module resolution guards similarly-named files ──────────────
  {
    makeFrontend({
      "frontend/src/engine-bridge-utils.ts": "export const y = 2;\n",
      "frontend/src/hooks/useFoo.ts":
        'import { x } from "../engine-bridge-utils";\n',
    });
    const result = scanWorkspace(tmpRoot);
    expect(
      "scanner: ignores imports of similarly-named files",
      result.imports.length === 0,
    );
  }
  cleanup();

  // ── Scanner: multiline imports (regex escaped these) ─────────────────────
  {
    makeFrontend({
      "frontend/src/hooks/useFoo.ts":
        "import {\n  getSnapshot,\n  type Foo,\n} from\n  \"../engine-bridge\";\n",
    });
    const result = scanWorkspace(tmpRoot);
    expect("scanner: multiline import detected", result.imports.length === 1);
    expect(
      "scanner: multiline import reports its start line",
      result.imports[0].line === 1,
    );
    expect(
      "scanner: multiline import has collapsed text",
      !result.imports[0].text.includes("\n"),
    );
  }
  cleanup();

  // ── Scanner: tsconfig path alias resolves to the bridge ──────────────────
  {
    makeFrontend({
      "frontend/tsconfig.json": JSON.stringify({
        compilerOptions: {
          target: "ES2022",
          module: "ESNext",
          moduleResolution: "bundler",
          baseUrl: ".",
          paths: { "@/*": ["src/*"] },
        },
      }),
      "frontend/src/engine-bridge-utils.ts": "export const y = 2;\n",
      "frontend/src/hooks/useFoo.ts":
        'import { x } from "@/engine-bridge";\n' +
        'import { y } from "@/engine-bridge-utils";\n',
    });
    const result = scanWorkspace(tmpRoot);
    expect("scanner: alias import resolved to bridge", result.imports.length === 1);
    expect(
      "scanner: alias specifier preserved",
      result.imports[0].specifier === "@/engine-bridge",
    );
  }
  cleanup();

  // ── Scanner: re-exports (export ... from) ────────────────────────────────
  {
    makeFrontend({
      "frontend/src/hooks/useFoo.ts":
        'export { x } from "../engine-bridge";\n' +
        "export type {\n  Foo,\n} from \"../engine-bridge\";\n" +
        'export * from "../engine-bridge";\n',
    });
    const result = scanWorkspace(tmpRoot);
    expect("scanner: re-exports detected", result.imports.length === 3);
    expect(
      "scanner: all re-export edges classified reexport",
      result.imports.every((i) => i.kind === "reexport"),
    );
    expect(
      "scanner: multiline re-export start line",
      result.imports.some((i) => i.line === 2),
    );
  }
  cleanup();

  // ── Scanner: dynamic import() and type-level import query ────────────────
  {
    makeFrontend({
      "frontend/src/hooks/useFoo.ts":
        "export async function load() {\n" +
        '  const mod = await import("../engine-bridge");\n' +
        "  return mod;\n" +
        "}\n" +
        'export type Snapshot = import("../engine-bridge").Snapshot;\n',
    });
    const result = scanWorkspace(tmpRoot);
    expect("scanner: dynamic + type import detected", result.imports.length === 2);
    const dynamic = result.imports.find((i) => i.kind === "dynamic-import");
    expect(
      "scanner: dynamic import line/kind",
      dynamic !== undefined && dynamic.line === 2,
    );
    expect(
      "scanner: type-level import query classified",
      result.imports.some((i) => i.kind === "import-type" && i.line === 5),
    );
  }
  cleanup();

  // ── Scanner: scans deeply nested files ──────────────────────────────────
  {
    makeFrontend({
      "frontend/src/scene-session/internals/connector.ts":
        'import { forceReload } from "../../engine-bridge";\n',
    });
    const result = scanWorkspace(tmpRoot);
    expect("scanner: walks nested directories", result.imports.length === 1);
    expect(
      "scanner: nested file path preserved",
      result.imports[0].file === "frontend/src/scene-session/internals/connector.ts",
    );
  }
  cleanup();

  // ── Scanner: skips node_modules and build artifacts ─────────────────────
  {
    makeFrontend({
      "node_modules/some-pkg/engine-bridge.ts":
        'import { x } from "../engine-bridge";\n',
    });
    const result = scanWorkspace(tmpRoot);
    expect("scanner: skips node_modules", result.imports.length === 0);
  }
  cleanup();

  // ── Scanner: comments and strings do NOT trigger false positives ────────
  {
    makeFrontend({
      "frontend/src/hooks/useFoo.ts":
        "// import { x } from \"../engine-bridge\";\n" +
        "/* export * from \"../engine-bridge\"; */\n" +
        "/* see engine-bridge.ts for details */\n" +
        'export const s = "import { x } from \"../engine-bridge\"";\n' +
        'export const t = `import("../engine-bridge")`;\n' +
        "export const x = 1;\n",
    });
    const result = scanWorkspace(tmpRoot);
    expect(
      "scanner: ignores engine-bridge mentions in comments/strings",
      result.imports.length === 0,
    );
  }
  cleanup();

  // ── Classification: test/prod explicit ──────────────────────────────────
  {
    makeFrontend({
      "frontend/src/services/validation-center.test.ts":
        'import { getEngineBridge } from "../engine-bridge";\n',
      "frontend/src/services/scenes-discard.test.ts":
        "import {\n  detectDiscardCapability,\n} from \"../engine-bridge\";\n",
      "frontend/src/services/importers.ts":
        'import { getEngineBridge } from "../engine-bridge";\n',
    });
    const result = scanWorkspace(tmpRoot);
    const prod = result.imports.filter((i) => i.scope === "production");
    const tests = findTestImports(result.imports);
    const violations = findViolations(result.imports);
    expect("classification: total edges found", result.imports.length === 3);
    expect("classification: 1 production edge", prod.length === 1);
    expect("classification: 2 test edges", tests.length === 2);
    expect(
      "classification: only production file is violation",
      violations.length === 1 &&
        violations[0].file === "frontend/src/services/importers.ts",
    );
    expect(
      "classification: test import does not fail ratchet on its own",
      ratchet(
        findViolations(
          result.imports.filter((i) => i.scope === "test"),
        ),
        { schema_version: 1, entries: [] },
      ).status === "ok",
    );
  }
  cleanup();

  // ── Classification: test-only workspace has no prod violations ──────────
  {
    makeFrontend({
      "frontend/src/services/foo.test.ts":
        'import { getEngineBridge } from "../engine-bridge";\n',
    });
    const result = scanWorkspace(tmpRoot);
    expect(
      "classification: test-only import classified test",
      result.imports.length === 1 && result.imports[0].scope === "test",
    );
    expect(
      "classification: test-only workspace yields 0 violations",
      findViolations(result.imports).length === 0,
    );
  }
  cleanup();

  // ── Allowlist: App.tsx (bootstrap) is allowed ───────────────────────────
  expect(
    "allowlist: App.tsx is allowed (bootstrap)",
    isAllowed("frontend/src/App.tsx"),
  );
  expect(
    "allowlist: main.tsx is allowed (bootstrap)",
    isAllowed("frontend/src/main.tsx"),
  );
  expect(
    "allowlist: services/EditorGateway.ts is allowed (sanctioned adapter)",
    isAllowed("frontend/src/services/EditorGateway.ts"),
  );
  expect(
    "allowlist: services/bridge-call.ts is allowed (helper)",
    isAllowed("frontend/src/services/bridge-call.ts"),
  );
  expect(
    "allowlist: wasm/ files are allowed (generated)",
    isAllowed("frontend/src/wasm/editor_core.d.ts"),
  );
  expect(
    "allowlist: types/ files are allowed (ambient)",
    isAllowed("frontend/src/types/schema.ts"),
  );

  // ── Allowlist: consumer paths are NOT allowed ───────────────────────────
  expect(
    "allowlist: components/ is not allowed",
    !isAllowed("frontend/src/components/MenuBar.tsx"),
  );
  expect(
    "allowlist: hooks/ is not allowed",
    !isAllowed("frontend/src/hooks/useSceneState.ts"),
  );
  expect(
    "allowlist: scene-session/ is not allowed",
    !isAllowed("frontend/src/scene-session/index.ts"),
  );
  expect(
    "allowlist: utils/ is not allowed",
    !isAllowed("frontend/src/utils/strings.ts"),
  );

  // ── findViolations filters out allowed imports and test scope ───────────
  {
    const allImports: BridgeImport[] = [
      bridgeImport("frontend/src/App.tsx", { line: 5 }),
      bridgeImport("frontend/src/hooks/useFoo.ts", { line: 3 }),
      bridgeImport("frontend/src/services/EditorGateway.ts", { line: 1 }),
      bridgeImport("frontend/src/hooks/useFoo.test.ts", {
        line: 7,
        scope: "test",
      }),
    ];
    const v = findViolations(allImports);
    expect("findViolations: returns only disallowed production", v.length === 1);
    expect(
      "findViolations: the violation is the hook",
      v[0].file === "frontend/src/hooks/useFoo.ts",
    );
    expect(
      "findViolations: test edge excluded from violations",
      findTestImports(allImports).length === 1,
    );
  }

  // ── Ratchet: new violation fails ────────────────────────────────────────
  {
    const violations: BridgeImport[] = [
      bridgeImport("frontend/src/hooks/useFoo.ts"),
    ];
    const r = ratchet(violations, { schema_version: 1, entries: [] });
    expect("ratchet: new violation → status=violation", r.status === "violation");
    expect("ratchet: newViolations has 1 entry", r.newViolations.length === 1);
  }

  // ── Ratchet: known violation passes ─────────────────────────────────────
  {
    const violations: BridgeImport[] = [
      bridgeImport("frontend/src/hooks/useFoo.ts"),
    ];
    const baseline = {
      schema_version: 1,
      entries: [{ file: "frontend/src/hooks/useFoo.ts", owner: "H2.x", reason: "..." }],
    };
    const r = ratchet(violations, baseline);
    expect("ratchet: known violation → status=ok", r.status === "ok");
    expect("ratchet: knownViolations has 1 entry", r.knownViolations.length === 1);
    expect("ratchet: no new violations", r.newViolations.length === 0);
  }

  // ── Ratchet: orphan detected when baseline entry has no matching import ─
  {
    const violations: BridgeImport[] = [
      bridgeImport("frontend/src/hooks/useFoo.ts"),
    ];
    const baseline = {
      schema_version: 1,
      entries: [
        { file: "frontend/src/hooks/useFoo.ts", owner: "H2.x", reason: "..." },
        { file: "frontend/src/hooks/useMigrated.ts", owner: "H2.x", reason: "migrated" },
      ],
    };
    const r = ratchet(violations, baseline);
    expect("ratchet: orphan entry detected", r.orphanEntries.length === 1);
    expect("ratchet: orphan does not fail", r.status === "ok");
  }

  // ── Seed: baseline only captures production violations ──────────────────
  {
    makeFrontend({
      "frontend/src/hooks/useFoo.ts":
        'import { x } from "../engine-bridge";\n',
      "frontend/src/hooks/useFoo.test.ts":
        'import { x } from "../engine-bridge";\n',
    });
    seed(tmpRoot);
    const baseline = loadBaseline(tmpRoot);
    expect("seed: one production entry seeded", baseline.entries.length === 1);
    expect(
      "seed: test file not seeded",
      baseline.entries[0].file === "frontend/src/hooks/useFoo.ts",
    );
  }
  cleanup();

  // ── Baseline round-trip ─────────────────────────────────────────────────
  {
    const original = {
      schema_version: 1,
      entries: [
        { file: "frontend/src/hooks/useFoo.ts", owner: "H2.4", reason: "snapshot reader" },
        { file: "frontend/src/components/Bar.tsx", owner: "H2.4", reason: "scene export" },
      ],
    };
    writeBaseline(tmpRoot, original);
    const loaded = loadBaseline(tmpRoot);
    expect("baseline round-trip: schema_version preserved", loaded.schema_version === 1);
    expect("baseline round-trip: entry count preserved", loaded.entries.length === 2);
    expect(
      "baseline round-trip: first file preserved",
      loaded.entries[0].file === "frontend/src/hooks/useFoo.ts",
    );
    expect(
      "baseline round-trip: owner preserved",
      loaded.entries[0].owner === "H2.4",
    );
    expect(
      "baseline round-trip: reason preserved",
      loaded.entries[0].reason === "snapshot reader",
    );
  }

  console.log("");
  if (failures === 0) {
    console.log("archcheck-frontend tests: all pass");
  } else {
    console.log(`archcheck-frontend tests: ${failures} failure(s)`);
    process.exit(1);
  }
} finally {
  cleanup();
}
