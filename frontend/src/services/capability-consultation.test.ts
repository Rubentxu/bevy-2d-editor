/**
 * TASK-793 headless node proof for capability consultation:
 * the generated catalog (`capability-catalog.ts`) must equal the
 * committed `crates/editor-protocol/capabilities.json` golden
 * recomputed here, and `consultCapability` must keep the three
 * axes separate — published contract, this-session availability
 * (ui-only = visual-only), and last checked effect (absent =
 * not-run, never upgraded from static evidence). No browser, no
 * bridge: session facts are plain inputs, exactly what the
 * Playground panel passes.
 *
 * Compiled and run by the shared Node runner
 * (`node tools/pipeline-inventory/node-proofs.mjs --profile quick`,
 * pinned in its quick profile — same harness as the other proofs).
 * Also runnable by hand from the repo root:
 *   OUT=$(mktemp -d)
 *   frontend/node_modules/.bin/tsc \
 *     frontend/src/services/capability-consultation.test.ts \
 *     --outDir "$OUT" --module commonjs --target es2022 \
 *     --moduleResolution node10 --strict --skipLibCheck --esModuleInterop
 *   node "$OUT/services/capability-consultation.test.js"
 */

import { CAPABILITY_CATALOG } from "./capability-catalog";
import {
  checkedEffectForStep,
  consultCapability,
  lastEffectsFromSteps,
  type CapabilitySessionFacts,
} from "./capability-consultation";

let assertions = 0;
function check(label: string, condition: boolean): void {
  assertions += 1;
  if (!condition) {
    throw new Error(`assertion failed: ${label}`);
  }
}
function eq(label: string, actual: unknown, expected: unknown): void {
  assertions += 1;
  if (!Object.is(actual, expected)) {
    throw new Error(
      `assertion failed: ${label}: expected ${String(expected)}, got ${String(actual)}`,
    );
  }
}

const emptySession: CapabilitySessionFacts = {
  hasSnapshot: false,
  documentRevision: null,
  lastEffects: {},
};

async function main(): Promise<void> {
  // Dynamic specifiers keep this dependency-free under the bare
  // `tsc` node-proof compile (no @types/node in the frontend).
  const fsModule = (await import("node:f" + "s")) as {
    readFileSync(path: string, encoding: "utf8"): string;
    existsSync(path: string): boolean;
  };
  const cwd =
    (globalThis as { process?: { cwd(): string } }).process?.cwd() ?? ".";
  const golden = JSON.parse(
    fsModule.readFileSync(
      `${cwd}/crates/editor-protocol/capabilities.json`,
      "utf8",
    ),
  ) as {
    version: number;
    capabilities: Array<{
      id: string;
      api: string;
      operation: string;
      status: string;
      adapter: string;
      surfaces: string[];
      ui_only_surfaces?: string[];
    }>;
    passports: Array<{
      id: string;
      contract: string;
      effect: string;
      required_permission: string;
      evidence: string;
      declared: boolean;
      implemented: boolean;
      authorized: boolean;
      verified: boolean;
      exception: string | null;
    }>;
  };

  // 1. Generated catalog == golden recomputed (order + fields).
  eq(
    "catalog length == golden length",
    CAPABILITY_CATALOG.length,
    golden.capabilities.length,
  );
  const passportsById = new Map(golden.passports.map((p) => [p.id, p]));
  for (let i = 0; i < golden.capabilities.length; i++) {
    const cap = golden.capabilities[i];
    const passport = passportsById.get(cap.id);
    const entry = CAPABILITY_CATALOG[i];
    check(`golden passport exists for ${cap.id}`, passport !== undefined);
    if (!passport) continue;
    eq(`${cap.id} order`, entry.id, cap.id);
    eq(`${cap.id} api`, entry.api, cap.api);
    eq(`${cap.id} operation`, entry.operation, cap.operation);
    eq(`${cap.id} status`, entry.status, cap.status);
    eq(`${cap.id} adapter`, entry.adapter, cap.adapter);
    eq(`${cap.id} contract`, entry.contract, passport.contract);
    eq(`${cap.id} effect`, entry.effect, passport.effect);
    eq(
      `${cap.id} permission`,
      entry.requiredPermission,
      passport.required_permission,
    );
    eq(`${cap.id} evidence`, entry.evidence, passport.evidence);
    eq(`${cap.id} declared`, entry.declared, passport.declared);
    eq(`${cap.id} implemented`, entry.implemented, passport.implemented);
    eq(`${cap.id} authorized`, entry.authorized, passport.authorized);
    eq(`${cap.id} verified`, entry.verified, passport.verified);
    eq(`${cap.id} exception`, entry.exception, passport.exception);
    eq(
      `${cap.id} surfaces`,
      JSON.stringify(entry.surfaces),
      JSON.stringify(passportIdSurfaces(golden, cap.id)),
    );
    eq(
      `${cap.id} uiOnlySurfaces`,
      JSON.stringify(entry.uiOnlySurfaces),
      JSON.stringify(cap.ui_only_surfaces ?? []),
    );
  }

  // 2. rig.get: published pass evidence, session available, but
  //    NO checked effect in this session — static evidence must
  //    not upgrade the last-effect axis, and no permission granted.
  const rig = consultCapability("rig.get", emptySession);
  check("rig.get found", rig.found === true);
  if (rig.found) {
    eq("rig.get contract", rig.entry.contract, "editor-scene-cli rig-get");
    eq("rig.get permission", rig.requiredPermission, "project.read");
    eq("rig.get permissionGranted", rig.permissionGranted, false);
    eq("rig.get publishedEvidence", rig.publishedEvidence, "pass");
    eq("rig.get verifiedStatic", rig.verifiedStatic, true);
    eq("rig.get session", rig.sessionAvailability, "available");
    eq("rig.get webmcpRegistered", rig.webmcpRegistered, true);
    eq("rig.get isVisualOnly", rig.isVisualOnly, false);
    eq("rig.get lastEffect", rig.lastEffect, null);
    eq("rig.get lastEffectOutcome", rig.lastEffectOutcome, "not-run");
    check(
      "rig.get not-run cause is explicit",
      rig.lastEffectCause.includes("no checked effect"),
    );
  }

  // 3. UI-only entry: published, but visual-only in every session.
  const select = consultCapability("editor.selectEntity", emptySession);
  check("editor.selectEntity found", select.found === true);
  if (select.found) {
    eq("selectEntity session", select.sessionAvailability, "visual-only");
    eq("selectEntity isVisualOnly", select.isVisualOnly, true);
    check(
      "selectEntity cause names visual-only",
      select.sessionCause.includes("visual-only"),
    );
    eq("selectEntity publishedEvidence", select.publishedEvidence, "ui-only");
    eq("selectEntity lastEffectOutcome", select.lastEffectOutcome, "not-run");
  }

  // 4. Native-only entry: published on CLI/SDK/MCP/CodeMode, not
  //    available in this browser session.
  const discovery = consultCapability("discovery.query", emptySession);
  check("discovery.query found", discovery.found === true);
  if (discovery.found) {
    eq(
      "discovery.query session",
      discovery.sessionAvailability,
      "not-on-surface",
    );
    check(
      "discovery.query cause lists native surfaces",
      discovery.sessionCause.includes("cli"),
    );
  }

  // 5. Last checked effect from panel steps: snapshot step ok →
  //    pass with revision + cause; an unmapped step invents
  //    nothing; a typed not_run stays not-run.
  const effects = lastEffectsFromSteps(
    [
      { kind: "discover", status: "ok", cause: "step discover ok" },
      {
        kind: "run_experiment",
        status: "failed",
        errorCode: "not_run",
        cause: "native lane",
      },
      { kind: "snapshot", status: "ok", cause: "step snapshot ok" },
    ],
    "rev-after-run",
  );
  eq("mapped effects count", Object.keys(effects).length, 2);
  eq(
    "snapshot effect outcome",
    effects["playground.snapshot"]?.outcome,
    "pass",
  );
  eq(
    "snapshot effect revision",
    effects["playground.snapshot"]?.revision,
    "rev-after-run",
  );
  const snapshotConsult = consultCapability("playground.snapshot", {
    hasSnapshot: true,
    documentRevision: "rev-after-run",
    lastEffects: effects,
  });
  check("playground.snapshot found", snapshotConsult.found === true);
  if (snapshotConsult.found) {
    eq("snapshot lastEffectOutcome", snapshotConsult.lastEffectOutcome, "pass");
    eq(
      "snapshot lastEffect revision",
      snapshotConsult.lastEffect?.revision,
      "rev-after-run",
    );
    check(
      "snapshot cause cites the step",
      snapshotConsult.lastEffectCause.includes("snapshot"),
    );
  }
  eq(
    "run_experiment maps to no capability",
    checkedEffectForStep(
      {
        kind: "run_experiment",
        status: "failed",
        errorCode: "not_run",
        cause: "native lane",
      },
      "rev",
    ),
    null,
  );
  const notRunEffect = checkedEffectForStep(
    {
      kind: "discover",
      status: "failed",
      errorCode: "not_run",
      cause: "native lane only",
    },
    "rev",
  );
  eq("typed not_run stays not-run", notRunEffect?.effect.outcome, "not-run");
  const deniedEffect = checkedEffectForStep(
    {
      kind: "apply_change",
      status: "failed",
      errorCode: "permission_denied",
      cause: "needs project.write",
    },
    "rev",
  );
  eq("permission denial is denied", deniedEffect?.effect.outcome, "denied");
  eq(
    "denied maps to change_set.apply",
    deniedEffect?.capabilityId,
    "change_set.apply",
  );

  // 6. Unknown id: nothing published, nothing invented.
  const unknown = consultCapability("unknown.capability", emptySession);
  eq("unknown id not found", unknown.found, false);
  if (!unknown.found) {
    check(
      "unknown cause names the unpublished id",
      unknown.notFoundCause.includes("not in the published inventory"),
    );
  }

  // 7. AC4: no TypeScript SDK reintroduced; the catalogs are
  //    generated protocol data and the panel consults through the
  //    consultation module, never a sdk import.
  eq(
    "frontend/src/sdk absent",
    fsModule.existsSync(`${cwd}/frontend/src/sdk`),
    false,
  );
  const catalogSource = fsModule.readFileSync(
    `${cwd}/frontend/src/services/capability-catalog.ts`,
    "utf8",
  );
  check(
    "capability catalog is generated",
    catalogSource.includes(
      "GENERATED by `python3 scripts/generate-capability-catalog.py`",
    ),
  );
  const webmcpSource = fsModule.readFileSync(
    `${cwd}/frontend/src/services/webmcp-catalog.ts`,
    "utf8",
  );
  check("webmcp catalog is generated", webmcpSource.includes("GENERATED by"));
  const panelSource = fsModule.readFileSync(
    `${cwd}/frontend/src/components/PlaygroundPanel.tsx`,
    "utf8",
  );
  check(
    "panel imports the consultation module",
    panelSource.includes("capability-consultation"),
  );
  check(
    "panel does not import a TypeScript SDK",
    !panelSource.includes('from "../sdk') &&
      !panelSource.includes("from '../sdk"),
  );

  // eslint-disable-next-line no-console
  console.log(
    `capability-consultation proof: PASS (${assertions} assertions, catalog ${CAPABILITY_CATALOG.length} entries == golden v${golden.version})`,
  );
}

function passportIdSurfaces(
  golden: { passports: Array<{ id: string; surfaces?: string[] }> },
  id: string,
): string[] {
  const passport = golden.passports.find((p) => p.id === id);
  // Golden passports carry their own surfaces; fall back via the
  // entry surfaces when absent (defensive; golden v4 has them).
  return passport?.surfaces ?? [];
}

void main();
