/**
 * WebMCP session build lane (TASK-589, PG-12 R16): validate and
 * request a build of the graphic session from the browser.
 *
 * This module is the session-local face of the TASK-587 typed
 * game operations (`plan` / `build` / `status` / `cancel` /
 * `export` / `verify` in `editor-build-cli` + the TS `GameSdk`).
 * The `game.*` capability passports carry `cli`/`sdk` surfaces
 * only (no `web-mcp` surface in the committed inventory), so
 * these tools are NOT catalog-derived: they are session tools
 * the adapter announces only when they are effective in the
 * current browser session —
 *
 *   - `build.plan` — read-only local plan over this origin's
 *     project storage (the TASK-586 handoff planner): ordered
 *     scenes, estimate, blocking diagnostics and the revision
 *     fingerprint. No host, no writes.
 *   - `build.prepare` — after TWO separate confirmations
 *     (destination, then execution of the preparation), builds
 *     the downloadable handoff package for one precise revision
 *     and triggers its download. It produces DATA: the payload
 *     always carries `executed: false` /
 *     `native_build_executed: false` and the exact native
 *     commands; it never claims a native build ran.
 *   - `build.status` / `build.cancel` — progress and
 *     cancellation of an in-flight preparation (or host
 *     execution), by the `operation_id` the start call returned.
 *   - `build.verify` — re-plans the session source and compares
 *     the revision fingerprint with the prepared package:
 *     `verified` when they still match, `revision_conflict`
 *     when the project moved after preparation.
 *   - `build.execute` — registered ONLY when a real host
 *     executor is injected (`hasHost()`): confirms destination
 *     and execution separately, binds the expected revision,
 *     reports host progress/cancel, and merges the host's
 *     identity into the result. No host channel exists in the
 *     browser today (TASK-581: `serve-bundle.mjs` is static,
 *     there is no host RPC channel), so in production this tool
 *     is simply not announced — announcing a non-effective
 *     operation would be the dishonest default this task bans.
 *
 * Every payload carries the session identity
 * (`project_name`, `project_version`, `revision` = the plan
 * fingerprint, the same revision notion TASK-587 pins from
 * `game.plan`; a host execution re-derives it natively and its
 * identity merges over this one). Consent is per-session:
 * `revoke()` cancels in-flight work and refuses later
 * prepare/execute calls with `consent_revoked` until a new
 * session replaces this one. TASK-601 keeps every response on
 * ONE revision: plans re-collect until two reads agree (a
 * mutation mid-collect yields the settled revision or typed
 * `revision_conflict`, never a phantom mix), and prepare/execute
 * deliver nothing on drift. TASK-606 lets prepare pack its ONE
 * request-local capture for the plan checks and the builder
 * alike (no second collect, no cross-request cache) while the
 * builder's verify re-collect remains the final drift check: a
 * mid-build edit still fails typed `revision_conflict` with
 * zero downloads. An explicit unknown `operation_id` is
 * `not_found` — never the last operation reused. Failures are
 * typed (`WebMcpBuildError` with a stable `cause`): the adapter maps
 * them onto its `{ok:false, tool, error:{code, message, cause}}`
 * shape exactly like dispatcher failures.
 *
 * The module never touches the network, the filesystem outside
 * the injected source seam, or the retired TS SDK package
 * (`frontend/src/sdk`, removed TASK-629): the OPFS-backed
 * defaults come from the TASK-586 handoff service, and the host
 * executor is an injected seam a future Studio link implements.
 */

import {
  BUILD_EXPORT_PHASES,
  BUILD_EXPORT_PROFILES,
  BUILD_EXPORT_TARGETS,
  BuildExportCancelledError,
  buildBuildExportPackageFromSnapshot,
  buildExportResultInfo,
  buildExportSourceFromOpfs,
  captureBuildExportSnapshot,
  defaultBuildDestination,
  downloadBuildExportPackage,
  planBuildExport,
  planBuildExportFromOpfs,
  validateBuildDestination,
  type BuildExportPackage,
  type BuildExportPlan,
  type BuildExportSource,
} from "./build-export-handoff";

/** Stable public codes (TASK-176 parity, adapter-owned mapping). */
export type WebMcpBuildPublicCode =
  "invalid_input" | "not_found" | "store_error";

/** Typed failure of a session build call; `cause` rides verbatim in the tool error. */
export class WebMcpBuildError extends Error {
  readonly code: WebMcpBuildPublicCode;
  readonly cause: string;

  constructor(code: WebMcpBuildPublicCode, cause: string, message: string) {
    super(message);
    this.name = "WebMcpBuildError";
    this.code = code;
    this.cause = cause;
  }
}

function invalid(cause: string, message: string): WebMcpBuildError {
  return new WebMcpBuildError("invalid_input", cause, message);
}

function store(cause: string, message: string): WebMcpBuildError {
  return new WebMcpBuildError("store_error", cause, message);
}

/** Identity block present in EVERY session build payload. */
export interface WebMcpBuildIdentity {
  project_name: string | null;
  project_version: string | null;
  /** Plan fingerprint of the session revision (TASK-587 notion). */
  revision: string | null;
  [key: string]: unknown;
}

/** Progress reported by a host executor (and mirrored by status). */
export interface WebMcpHostProgress {
  phase?: string;
  percent?: number | null;
  label?: string;
}

/** What a linked Studio/host executor is asked to run. */
export interface WebMcpHostBuildRequest {
  operationId: string;
  destination: string;
  profile: string;
  target: string;
  startScenePath: string | null;
  identity: WebMcpBuildIdentity;
  expectedRevision: string;
  plan: {
    fingerprint: string;
    projectName: string;
    projectVersion: string;
    fileCount: number;
    estimateBytes: number;
  };
  onProgress: (progress: WebMcpHostProgress) => void;
  isCancelled: () => boolean;
}

/** Host result: the host attests execution; its identity merges over the session one. */
export interface WebMcpHostBuildResult {
  ok: boolean;
  phase?: string;
  identity?: Record<string, unknown>;
  next_action?: string;
  error?: string;
  [key: string]: unknown;
}

/**
 * Seam a real Studio/host link implements (TASK-581 found no
 * host channel in the browser page today, so production injects
 * none). `build.execute` is announced only when this exists.
 */
export interface WebMcpHostBuildExecutor {
  /** Live probe; false at call time fails typed `host_disconnected`. */
  isConnected?: () => boolean;
  execute: (request: WebMcpHostBuildRequest) => Promise<WebMcpHostBuildResult>;
  cancel?: (operationId: string) => void | Promise<void>;
}

export interface WebMcpBuildSessionDeps {
  /** Project source seam; defaults to this origin's OPFS project. */
  source?: BuildExportSource;
  /** Download trigger; defaults to the browser download (TASK-586). */
  downloadPackage?: (pkg: BuildExportPackage) => void;
  /** Linked host executor; absent = no `build.execute` tool. */
  hostExecutor?: WebMcpHostBuildExecutor;
  /** Test seam forwarded to the package builder's phase delay. */
  phaseDelayMs?: number;
  now?: () => number;
  generateOperationId?: () => string;
}

export interface WebMcpBuildSession {
  /** True only when a host executor was injected. */
  hasHost(): boolean;
  /** True after `revoke()` until this session is replaced. */
  isRevoked(): boolean;
  /** Cancel in-flight work and refuse later prepare/execute calls. */
  revoke(): void;
  plan(args?: Record<string, unknown>): Promise<Record<string, unknown>>;
  prepare(args: Record<string, unknown>): Promise<Record<string, unknown>>;
  execute(args: Record<string, unknown>): Promise<Record<string, unknown>>;
  status(args?: Record<string, unknown>): Promise<Record<string, unknown>>;
  cancel(args?: Record<string, unknown>): Promise<Record<string, unknown>>;
  verify(args?: Record<string, unknown>): Promise<Record<string, unknown>>;
}

// ── Session catalog entries (announced alongside the derived catalog) ──

/** Catalog-shaped entry for one session build tool. */
export interface WebMcpBuildCatalogEntry {
  id: string;
  api: string;
  operation: string;
  status: string;
  adapter: string;
  effect: string;
  required_permission: string;
  contract: string;
  session_only: true;
}

const BUILD_ENTRIES: Record<string, WebMcpBuildCatalogEntry> = {
  "build.plan": {
    id: "webmcp-session:build.plan",
    api: "webmcp-session",
    operation: "build.plan",
    status: "available",
    adapter: "frontend",
    effect: "read",
    required_permission: "project.read",
    contract: "TASK-587 game.plan (session mirror over TASK-586 planner)",
    session_only: true,
  },
  "build.prepare": {
    id: "webmcp-session:build.prepare",
    api: "webmcp-session",
    operation: "build.prepare",
    status: "available",
    adapter: "frontend",
    effect: "write",
    required_permission: "project.write",
    contract:
      "TASK-586 downloadable handoff package; never a native build (TASK-587 game.build stays CLI/SDK/host-side)",
    session_only: true,
  },
  "build.status": {
    id: "webmcp-session:build.status",
    api: "webmcp-session",
    operation: "build.status",
    status: "available",
    adapter: "frontend",
    effect: "read",
    required_permission: "project.read",
    contract: "TASK-587 game.status (session operation registry)",
    session_only: true,
  },
  "build.cancel": {
    id: "webmcp-session:build.cancel",
    api: "webmcp-session",
    operation: "build.cancel",
    status: "available",
    adapter: "frontend",
    effect: "external-write",
    required_permission: "project.external-write",
    contract: "TASK-587 game.cancel (session operation registry)",
    session_only: true,
  },
  "build.verify": {
    id: "webmcp-session:build.verify",
    api: "webmcp-session",
    operation: "build.verify",
    status: "available",
    adapter: "frontend",
    effect: "read",
    required_permission: "project.read",
    contract: "TASK-587 game.verify (prepared-package revision check)",
    session_only: true,
  },
  "build.execute": {
    id: "webmcp-session:build.execute",
    api: "webmcp-session",
    operation: "build.execute",
    status: "available",
    adapter: "host",
    effect: "external-write",
    required_permission: "project.external-write",
    contract:
      "TASK-587 game.build via linked host executor (announced only when linked)",
    session_only: true,
  },
};

/** Session entries to announce; `build.execute` only with a linked host. */
export function webmcpBuildCatalogEntries(
  hasHost: boolean,
): WebMcpBuildCatalogEntry[] {
  const names = [
    "build.plan",
    "build.prepare",
    "build.status",
    "build.cancel",
    "build.verify",
  ];
  if (hasHost) names.push("build.execute");
  return names.map((name) => BUILD_ENTRIES[name]);
}

// ── Argument helpers ─────────────────────────────────────────────────

function argOptString(
  args: Record<string, unknown>,
  key: string,
): string | undefined {
  const value = args[key];
  if (value === undefined || value === null) return undefined;
  if (typeof value === "string" && value.length > 0) return value;
  throw invalid(
    "invalid_argument",
    `argument \`${key}\` must be a non-empty string`,
  );
}

function argBool(args: Record<string, unknown>, key: string): boolean {
  const value = args[key];
  if (value === undefined || value === null) return false;
  if (typeof value === "boolean") return value;
  throw invalid("invalid_argument", `argument \`${key}\` must be a boolean`);
}

/**
 * Two SEPARATE confirmations (AC2): destination first, execution
 * second. Neither implies the other, and both are checked before
 * any planning/building work starts.
 */
function requireConfirmations(args: Record<string, unknown>): void {
  if (!argBool(args, "confirm_destination")) {
    throw invalid(
      "confirmation_required",
      "destination not confirmed: pass `confirm_destination: true` with the `destination` you authorize",
    );
  }
  if (!argBool(args, "confirm_execution")) {
    throw invalid(
      "confirmation_required",
      "execution not confirmed: pass `confirm_execution: true` as a separate authorization from the destination",
    );
  }
}

interface OperationRecord {
  operationId: string;
  kind: "prepare" | "execute";
  phase: string;
  percent: number | null;
  label: string | null;
  identity: WebMcpBuildIdentity;
  destination: string | null;
  packageSha256: string | null;
  packageFingerprint: string | null;
  cancelled: boolean;
  finished: boolean;
}

function defaultOperationId(): string {
  return `op_${Date.now()}_${Math.floor(Math.random() * 1e6).toString(36)}`;
}

function planPayload(plan: BuildExportPlan): Record<string, unknown> {
  return {
    project_name: plan.projectName,
    project_version: plan.projectVersion,
    icon_path: plan.iconPath,
    start_scene_path: plan.startScenePath,
    start_resolution: plan.startResolution,
    // TASK-791 AC2: the campaign entry rides the web plan the
    // same way the native `game.plan` summary reports it.
    campaign: plan.campaign
      ? {
          path: plan.campaign.path,
          entry_level_id: plan.campaign.entryLevelId,
          level_ids: [...plan.campaign.levelIds],
        }
      : null,
    estimate_bytes: plan.estimateBytes,
    file_count: plan.fileCount,
    fingerprint: plan.fingerprint,
    scenes: plan.scenes.map((scene) => ({
      path: scene.path,
      scene_id: scene.sceneId,
      name: scene.name,
      bytes: scene.bytes,
      sha256: scene.sha256,
      short_version: scene.shortVersion,
      is_start: scene.isStart,
    })),
    diagnostics: plan.diagnostics.map((d) => ({
      code: d.code,
      message: d.message,
      origin_path: d.originPath,
      origin_ref: d.originRef,
      blocking: d.blocking,
    })),
  };
}

function identityOf(plan: BuildExportPlan): WebMcpBuildIdentity {
  return {
    project_name: plan.projectName,
    project_version: plan.projectVersion,
    revision: plan.fingerprint,
  };
}

function emptyIdentity(): WebMcpBuildIdentity {
  return { project_name: null, project_version: null, revision: null };
}

/** Create one browser-session build lane (one consent scope). */
export function createWebMcpBuildSession(
  deps: WebMcpBuildSessionDeps = {},
): WebMcpBuildSession {
  const host = deps.hostExecutor;
  const generateOperationId = deps.generateOperationId ?? defaultOperationId;
  let revoked = false;
  let lastPlan: BuildExportPlan | null = null;
  let lastOperationId: string | null = null;
  const operations = new Map<string, OperationRecord>();

  async function collectPlan(): Promise<BuildExportPlan> {
    return deps.source
      ? await planBuildExport(deps.source)
      : await planBuildExportFromOpfs();
  }

  // TASK-601: a plan must name ONE stored revision. Two collects
  // that disagree mean the source moved mid-collect (the first
  // may mix files from both revisions); a third settles which
  // revision is current. A source that never settles fails typed
  // revision_conflict instead of publishing a phantom snapshot.
  async function currentPlan(): Promise<BuildExportPlan> {
    const first = await collectPlan();
    const second = await collectPlan();
    if (first.fingerprint === second.fingerprint) {
      lastPlan = second;
      return second;
    }
    const third = await collectPlan();
    if (
      third.fingerprint === second.fingerprint ||
      third.fingerprint === first.fingerprint
    ) {
      lastPlan = third;
      return third;
    }
    throw invalid(
      "revision_conflict",
      `project source moved while planning (read ${first.fingerprint.slice(0, 12)}, then ${second.fingerprint.slice(0, 12)}, then ${third.fingerprint.slice(0, 12)}); re-plan when it settles`,
    );
  }

  function hostConnected(): boolean | null {
    if (!host) return null;
    return typeof host.isConnected === "function" ? host.isConnected() : true;
  }

  function requireNotRevoked(): void {
    if (revoked) {
      throw store(
        "consent_revoked",
        "this WebMCP session was revoked; prepare/execute are refused until a new session is registered",
      );
    }
  }

  function resolveDestination(
    args: Record<string, unknown>,
    plan: BuildExportPlan,
  ): string {
    const destination =
      argOptString(args, "destination") ??
      defaultBuildDestination(plan.projectName);
    const problem = validateBuildDestination(destination, plan.topLevelEntries);
    if (problem?.blocking) {
      throw invalid(problem.code, problem.message);
    }
    return destination;
  }

  function requirePlanUsable(plan: BuildExportPlan): void {
    const blocking = plan.diagnostics.filter((d) => d.blocking);
    if (blocking.length > 0) {
      throw invalid(
        "blocking_diagnostics",
        `session project is not buildable yet: ${blocking.map((d) => d.message).join(" ")}`,
      );
    }
  }

  function requireExpectedRevision(
    args: Record<string, unknown>,
    plan: BuildExportPlan,
  ): void {
    const expected = argOptString(args, "expected_revision");
    if (expected !== undefined && expected !== plan.fingerprint) {
      throw invalid(
        "revision_conflict",
        `expected revision ${expected} does not match the current session revision ${plan.fingerprint}; re-plan first`,
      );
    }
  }

  function profileTarget(args: Record<string, unknown>): {
    profile: string;
    target: string;
  } {
    const profile = argOptString(args, "profile") ?? BUILD_EXPORT_PROFILES[0];
    const target = argOptString(args, "target") ?? BUILD_EXPORT_TARGETS[0];
    return { profile, target };
  }

  function newRecord(
    kind: "prepare" | "execute",
    phase: string,
    plan: BuildExportPlan,
    destination: string,
  ): OperationRecord {
    const record: OperationRecord = {
      operationId: generateOperationId(),
      kind,
      phase,
      percent: null,
      label: null,
      identity: identityOf(plan),
      destination,
      packageSha256: null,
      packageFingerprint: null,
      cancelled: false,
      finished: false,
    };
    operations.set(record.operationId, record);
    lastOperationId = record.operationId;
    return record;
  }

  function findRecord(args: Record<string, unknown>): OperationRecord | null {
    const id = argOptString(args, "operation_id") ?? lastOperationId;
    if (id === null) return null;
    return operations.get(id) ?? null;
  }

  async function plan(
    args: Record<string, unknown> = {},
  ): Promise<Record<string, unknown>> {
    profileTarget(args);
    const current = await currentPlan();
    const blocked = current.diagnostics.some((d) => d.blocking);
    return {
      ok: true,
      tool: "build.plan",
      operation: "plan",
      phase: blocked ? "blocked" : "planned",
      executed: false,
      native_build_executed: false,
      host_required: false,
      identity: identityOf(current),
      plan: planPayload(current),
      next_action: blocked
        ? "Resolve the blocking diagnostics, then re-plan."
        : "Confirm a destination, then confirm execution separately to prepare the package.",
    };
  }

  async function prepare(
    args: Record<string, unknown>,
  ): Promise<Record<string, unknown>> {
    requireNotRevoked();
    requireConfirmations(args);
    const { profile, target } = profileTarget(args);
    const startScenePath = argOptString(args, "start_scene_path") ?? null;
    // TASK-606: ONE capture of this request feeds both the plan
    // checks below and the package builder — the builder packs
    // the snapshot bytes instead of collecting the source again.
    // The snapshot is local to this call: never cached across
    // requests or projects, so a later prepare always re-reads.
    // A capture mixed by a mid-collect edit is never delivered:
    // the builder's verify re-collect (TASK-601 final drift
    // check, conserved below) fingerprints a different revision
    // and the pinned check refuses it here first when pinned.
    const source = deps.source ?? buildExportSourceFromOpfs();
    const snapshot = await captureBuildExportSnapshot(source);
    const current = snapshot.plan;
    lastPlan = current;
    requirePlanUsable(current);
    const destination = resolveDestination(args, current);
    requireExpectedRevision(args, current);
    const record = newRecord("prepare", "preparing", current, destination);
    const builderOptions = {
      mode: "build" as const,
      profile,
      target,
      destination,
      startScenePath,
      openedFingerprint: current.fingerprint,
      phaseDelayMs: deps.phaseDelayMs ?? 0,
      isCancelled: () => record.cancelled || revoked,
      onPhase: (phase: string, index: number) => {
        record.phase = "preparing";
        record.label = phase;
        record.percent =
          BUILD_EXPORT_PHASES.length > 1
            ? Math.round((index / (BUILD_EXPORT_PHASES.length - 1)) * 100)
            : null;
      },
    };
    let pkg: BuildExportPackage;
    try {
      pkg = await buildBuildExportPackageFromSnapshot(
        source,
        snapshot,
        builderOptions,
      );
    } catch (error) {
      record.finished = true;
      if (
        error instanceof BuildExportCancelledError ||
        record.cancelled ||
        revoked
      ) {
        record.phase = "cancelled";
        throw store(
          "cancelled",
          "build preparation cancelled; nothing was downloaded",
        );
      }
      record.phase = "failed";
      throw store(
        "prepare_failed",
        error instanceof Error ? error.message : String(error),
      );
    }
    // TASK-601 (AC2) final drift check, conserved: the builder's
    // verify phase re-collected the source just before packing
    // (`fingerprintAfter`). Deliver only while nothing moved
    // during preparation and the packed revision is still the
    // pinned one when the caller pinned it. Any drift fails
    // typed revision_conflict, zero downloads.
    const pinnedRevision = argOptString(args, "expected_revision");
    if (
      pkg.changedDuringBuild ||
      (pinnedRevision !== undefined && pkg.plan.fingerprint !== pinnedRevision)
    ) {
      record.finished = true;
      record.phase = "failed";
      throw invalid(
        "revision_conflict",
        `project moved during preparation: packed revision ${pkg.plan.fingerprint}, current revision ${pkg.manifest.fingerprintAfter}; nothing was downloaded — re-plan and prepare again`,
      );
    }
    record.finished = true;
    record.phase = "prepared";
    record.percent = 100;
    record.packageSha256 = pkg.packageSha256;
    record.packageFingerprint = pkg.plan.fingerprint;
    record.identity = identityOf(pkg.plan);
    const info = buildExportResultInfo(pkg);
    let downloaded = true;
    try {
      (deps.downloadPackage ?? downloadBuildExportPackage)(pkg);
    } catch {
      downloaded = false;
    }
    return {
      ok: true,
      tool: "build.prepare",
      operation: "prepare",
      phase: "prepared",
      executed: false,
      native_build_executed: false,
      host_required: true,
      operation_id: record.operationId,
      identity: record.identity,
      destination: info.destination,
      profile: info.profile,
      target: info.target,
      package_sha256: info.packageSha256,
      download_name: info.downloadName,
      downloaded,
      file_count: info.fileCount,
      estimate_bytes: info.estimateBytes,
      changed_during_build: info.changedDuringBuild,
      changed_since_opened: info.changedSinceOpened,
      commands: info.commands,
      next_action:
        "No native build ran in the browser. Run the exact commands on a host (editor-build-cli), or link Studio and use build.execute.",
    };
  }

  async function execute(
    args: Record<string, unknown>,
  ): Promise<Record<string, unknown>> {
    if (!host) {
      throw store(
        "host_unavailable",
        "no linked host executor in this session; build.execute is not announced without one",
      );
    }
    requireNotRevoked();
    requireConfirmations(args);
    if (hostConnected() === false) {
      throw store(
        "host_disconnected",
        "linked host is disconnected; nothing was executed",
      );
    }
    const { profile, target } = profileTarget(args);
    const current = await currentPlan();
    requirePlanUsable(current);
    const destination = resolveDestination(args, current);
    requireExpectedRevision(args, current);
    const record = newRecord("execute", "executing", current, destination);
    let result: WebMcpHostBuildResult;
    try {
      result = await host.execute({
        operationId: record.operationId,
        destination,
        profile,
        target,
        startScenePath:
          argOptString(args, "start_scene_path") ?? current.startScenePath,
        identity: record.identity,
        expectedRevision: current.fingerprint,
        plan: {
          fingerprint: current.fingerprint,
          projectName: current.projectName,
          projectVersion: current.projectVersion,
          fileCount: current.fileCount,
          estimateBytes: current.estimateBytes,
        },
        onProgress: (progress) => {
          if (progress.phase) record.phase = progress.phase;
          if (progress.percent !== undefined) record.percent = progress.percent;
          if (progress.label) record.label = progress.label;
        },
        isCancelled: () => record.cancelled || revoked,
      });
    } catch (error) {
      record.finished = true;
      record.phase = record.cancelled || revoked ? "cancelled" : "failed";
      throw store(
        record.cancelled || revoked ? "cancelled" : "host_failed",
        error instanceof Error ? error.message : String(error),
      );
    }
    record.finished = true;
    if (!result.ok) {
      record.phase = "failed";
      throw store(
        "host_failed",
        typeof result.error === "string" ? result.error : "host build failed",
      );
    }
    // TASK-601: a result built for a superseded revision is never
    // presented as success — re-plan and require the bound
    // revision (and any revision the host attests) to still hold.
    let settledPlan: BuildExportPlan;
    try {
      settledPlan = await currentPlan();
    } catch (error) {
      record.finished = true;
      record.phase = "failed";
      throw error;
    }
    const hostRevision =
      typeof result.identity?.revision === "string"
        ? result.identity.revision
        : undefined;
    if (
      settledPlan.fingerprint !== current.fingerprint ||
      (hostRevision !== undefined && hostRevision !== current.fingerprint)
    ) {
      record.finished = true;
      record.phase = "failed";
      throw invalid(
        "revision_conflict",
        `project moved during host build: bound revision ${current.fingerprint}, current revision ${settledPlan.fingerprint}; re-plan before executing again`,
      );
    }
    if (typeof result.phase === "string" && result.phase.length > 0) {
      record.phase = result.phase;
    }
    const identity: WebMcpBuildIdentity = {
      ...record.identity,
      ...(result.identity ?? {}),
    };
    record.identity = identity;
    return {
      ok: true,
      tool: "build.execute",
      operation: "build",
      phase: record.phase,
      executed: true,
      native_build_executed: true,
      operation_id: record.operationId,
      identity,
      destination,
      profile,
      target,
      progress: { percent: record.percent, label: record.label },
      next_action:
        typeof result.next_action === "string"
          ? result.next_action
          : "Verify the built output at the destination with build.verify / game.verify.",
    };
  }

  function statusPayload(
    record: OperationRecord | null,
    freshPlan?: BuildExportPlan,
  ): Record<string, unknown> {
    if (!record) {
      return {
        ok: true,
        tool: "build.status",
        operation: "status",
        phase: "idle",
        executed: false,
        native_build_executed: false,
        operation_id: null,
        identity: freshPlan
          ? identityOf(freshPlan)
          : lastPlan
            ? identityOf(lastPlan)
            : emptyIdentity(),
        destination: null,
        progress: { percent: null, label: null },
        host_connected: hostConnected(),
        next_action: "Run build.plan, then build.prepare or build.execute.",
      };
    }
    return {
      ok: true,
      tool: "build.status",
      operation: record.kind === "execute" ? "build" : "prepare",
      phase: record.phase,
      executed:
        record.kind === "execute" &&
        record.finished &&
        record.phase !== "failed" &&
        record.phase !== "cancelled",
      native_build_executed:
        record.kind === "execute" &&
        record.finished &&
        record.phase !== "failed" &&
        record.phase !== "cancelled",
      operation_id: record.operationId,
      identity: record.identity,
      destination: record.destination,
      package_sha256: record.packageSha256,
      progress: { percent: record.percent, label: record.label },
      host_connected: hostConnected(),
      next_action: record.finished
        ? "Operation finished; see its result payload."
        : "Call build.cancel with this operation_id to cancel from the GUI/agent.",
    };
  }

  async function status(
    args: Record<string, unknown> = {},
  ): Promise<Record<string, unknown>> {
    const id = argOptString(args, "operation_id");
    if (id !== undefined && !operations.has(id)) {
      throw new WebMcpBuildError(
        "not_found",
        "not_found",
        `unknown build operation_id: ${id}`,
      );
    }
    const record = findRecord(args);
    if (record) return statusPayload(record);
    // TASK-601: idle status reads the CURRENT revision — re-plan
    // instead of quoting the cached lastPlan. (Status OF an
    // operation above keeps that operation's own revision.)
    return statusPayload(null, await currentPlan());
  }

  async function cancel(
    args: Record<string, unknown> = {},
  ): Promise<Record<string, unknown>> {
    const record = findRecord(args);
    if (!record) {
      const explicitId = argOptString(args, "operation_id");
      throw new WebMcpBuildError(
        "not_found",
        "not_found",
        explicitId !== undefined
          ? `unknown build operation_id: ${explicitId}`
          : "no build operation to cancel in this session",
      );
    }
    if (record.finished) {
      return {
        ok: true,
        tool: "build.cancel",
        operation: record.kind === "execute" ? "build" : "prepare",
        phase: record.phase,
        executed: false,
        native_build_executed: false,
        operation_id: record.operationId,
        identity: record.identity,
        cancelled: false,
        next_action: "Operation already finished; nothing to cancel.",
      };
    }
    record.cancelled = true;
    if (record.kind === "execute" && host?.cancel) {
      await host.cancel(record.operationId);
    }
    return {
      ok: true,
      tool: "build.cancel",
      operation: record.kind === "execute" ? "build" : "prepare",
      phase: "cancelling",
      executed: false,
      native_build_executed: false,
      operation_id: record.operationId,
      identity: record.identity,
      cancelled: true,
      next_action:
        "Cancellation requested; poll build.status for the final phase.",
    };
  }

  async function verify(
    args: Record<string, unknown> = {},
  ): Promise<Record<string, unknown>> {
    const explicitId = argOptString(args, "operation_id");
    let record: OperationRecord | null;
    if (explicitId !== undefined) {
      // TASK-601 (AC1): an indicated id that does not name a
      // prepared package is an error — never verify the most
      // recent preparation instead. Omitting the id (below)
      // keeps the documented last-prepared fallback.
      const found = operations.get(explicitId);
      if (
        !found ||
        found.kind !== "prepare" ||
        found.packageFingerprint === null
      ) {
        throw new WebMcpBuildError(
          "not_found",
          "not_found",
          `unknown prepared build operation_id: ${explicitId}`,
        );
      }
      record = found;
    } else {
      record = findRecord(args);
      if (
        !record ||
        record.kind !== "prepare" ||
        record.packageFingerprint === null
      ) {
        // Fall back to the most recent prepared package.
        record =
          [...operations.values()]
            .reverse()
            .find(
              (r) => r.kind === "prepare" && r.packageFingerprint !== null,
            ) ?? null;
      }
      if (!record || record.packageFingerprint === null) {
        throw new WebMcpBuildError(
          "not_found",
          "not_found",
          "no prepared package in this session to verify; run build.prepare first",
        );
      }
    }
    const current = await currentPlan();
    if (current.fingerprint !== record.packageFingerprint) {
      throw invalid(
        "revision_conflict",
        `session revision moved since preparation: prepared ${record.packageFingerprint}, current ${current.fingerprint}`,
      );
    }
    return {
      ok: true,
      tool: "build.verify",
      operation: "verify",
      phase: "verified",
      executed: false,
      native_build_executed: false,
      operation_id: record.operationId,
      identity: identityOf(current),
      destination: record.destination,
      package_sha256: record.packageSha256,
      verified_revision: current.fingerprint,
      next_action:
        "Prepared package still matches the session revision. A native build itself is verified host-side (game.verify).",
    };
  }

  return {
    hasHost: () => host !== undefined,
    isRevoked: () => revoked,
    revoke(): void {
      revoked = true;
      for (const record of operations.values()) {
        if (!record.finished) record.cancelled = true;
      }
    },
    plan,
    prepare,
    execute,
    status,
    cancel,
    verify,
  };
}
