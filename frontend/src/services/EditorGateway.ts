/**
 * EditorGateway — the typed, injectable boundary between the React
 * frontend and the Rust/WASM editor core.
 *
 * Replaces the three competing seams that previously sat side by side:
 *   1. `(window as any).<function>` globals populated by
 *      `engine-bridge.ts` at boot.
 *   2. Bare `engine-bridge.ts` named exports (e.g. `dispatchCommand`).
 *   3. Service wrappers (`scenes.ts`, `scene-assets.ts`, ...) that
 *      re-read the same globals.
 *
 * The gateway stays a thin typed object: every method is a one-liner
 * over a WASM export, and the only state it owns is the readiness
 * promise that callers can `await` once. The existing `(window as any)`
 * surface remains intact while consumers migrate; new code MUST go
 * through the gateway.
 *
 * Scope of this initial cut (D1):
 *   - Scene Document read and dispatch (replaces polling loops in
 *     `useSceneState` and the `window.get_scene_snapshot` /
 *     `window.dispatch_command` calls in scenes.ts).
 *   - Scene Asset catalog + body read (replaces the equivalent
 *     `window.*` reads in `useSceneAssets`).
 *   - Play Mode entry/exit/snapshot (used by the runtime preview
 *     inspector and the TopBar play button).
 *   - AI context proposal (replaces the polling + `window.dispatch_command`
 *     dance in `useAIAssistant`).
 *
 * The remaining WASM exports keep their `(window as any)` aliases for
 * now; they migrate in subsequent Wave D units.
 */

import { waitForEditorReady } from "../editor-ready/wait";
import { parseTypedWasmError } from "./typed-wasm-error";
import {
  DiscardExportUnavailableError,
  getEngineBridge,
} from "../engine-bridge";

// TASK-723: re-export the typed discard error from the sanctioned boundary
// so services/consumers do not import engine-bridge directly.
export { DiscardExportUnavailableError };

/**
 * Read result for scene snapshots and asset bodies. We model the
 * `null` case explicitly because the bridge exposes `null` to indicate
 * the editor has not loaded a document yet; that is a legitimate state,
 * not an error.
 */
export type ReadResult<T> =
  | { ok: true; value: T }
  | {
      ok: false;
      error: string;
      code?: string;
      receipt?: ApproveSelectedOpsResult;
    };

/**
 * Window event dispatched by the engine-bridge wrappers after a
 * scene-mutating WASM call succeeds (`load_scene_json`, `load_scene`,
 * `dispatch_command`, `undo`, `redo`) so `useSceneState` can fetch
 * the new snapshot immediately instead of waiting for its degraded
 * revision poll (TASK-53). The bridge uses the literal name; keep
 * both sides in sync.
 */
export const SCENE_CHANGED_EVENT = "bevy-scene-changed";

/**
 * Dispatch result for a typed command envelope. The inverse is
 * preserved by the editor core for undo/redo; the snapshot is the
 * post-apply scene so callers can avoid a second round-trip.
 */
export interface DispatchResult {
  inverse?: unknown;
  snapshot?: unknown;
  error?: string;
  /**
   * Stable machine-readable cause code (TASK-442): the Rust
   * `ErrorCode` wire string when the thrown WASM value carried one
   * (TASK-336 parsing), or `EXPORT_NOT_AVAILABLE_CODE` when the
   * dispatch binding itself is absent — a capability gap, never a
   * mutation failure. Absent for legacy plain-text throws.
   */
  code?: string;
  /**
   * Post-dispatch revision token captured by the gateway in the same
   * turn as the dispatch result (TASK-428): the embedded `snapshot`
   * is the document at exactly this revision. `null` means the
   * revision is explicitly unknown (async bridge or binding
   * unavailable) — callers must not attribute the snapshot to any
   * guessed revision; the explicit fallback is to publish it with
   * an unknown revision and let the next revision check refetch a
   * coherent pair.
   */
  revision?: string | null;
}

/**
 * One coherent scene observation (TASK-428, TASK-438): a snapshot
 * plus the revision token of the SAME observation, or an explicit
 * signal that no coherent pair could be observed. Since TASK-438
 * the pair comes from ONE Rust read (`get_scene_observation` —
 * snapshot + token captured atomically by the focus slot owner),
 * so coherence is structural: no mutation can land between the
 * two halves. Bridges without that export (or answering a
 * malformed envelope) fall back explicitly to the TASK-428 legacy
 * bracket — rev → snapshot → rev across three calls, `ok` only
 * when both tokens match (the Rust token is monotonic per
 * mutation — `"{revision}:{scene_id}"`, TASK-53, and never
 * reissued on reload since TASK-437 — so equality proves no
 * mutation landed during the read). `revision: null` on an `ok`
 * observation means the revision binding is unavailable: the
 * snapshot is real state, explicitly unattributed. `unstable`
 * means the scene kept moving across every bracket attempt;
 * callers keep their previous coherent pair instead of publishing
 * a snapshot attributed to another revision.
 *
 * TASK-462: the Rust envelope now names the session access state
 * (`access: "present" | "contended" | "poisoned" | "absent"`), so
 * "no scene focused" (a valid `ok` with `snapshot: null` and
 * revision `"0:"`) is told apart from "session not readable right
 * now". `contended` (lock busy, or no session installed) means
 * NOTHING was read: callers keep their last known pair and
 * surface a warning — the legacy bracket must not run here, its
 * separate reads would collapse to the same empty pair and
 * publish it as scene state. `poisoned` (a previous holder
 * panicked under the lock; permanent for this session) surfaces
 * as a persistent `error` with code `session_poisoned`, likewise
 * publishing nothing. Recovery is the next `ok`: one coherent
 * pair attributed to its own revision, nothing mixed across the
 * gap.
 */
export type SceneObservation =
  | { status: "ok"; snapshot: unknown; revision: string | null }
  | { status: "unstable"; attempts: number }
  | { status: "contended"; access: "contended" | "absent" }
  | { status: "error"; error: string; code?: string };

/** TASK-462 cause code for a poisoned session lock. */
export const SESSION_POISONED_CODE = "session_poisoned";

/**
 * TASK-505 cause code: an edit was refused BEFORE running because a
 * detached focus is pending custody (gateway-local synthetic code,
 * never a Rust `ErrorCode`). The producing command did not run, so
 * retrying it AFTER a successful custody restore is no repeat.
 */
export const CUSTODY_PENDING_CODE = "custody_pending";

/**
 * TASK-508 cause codes for dispatch results that cannot be taken
 * at face value (gateway-local synthetic codes, never Rust
 * `ErrorCode`s): the result FORM is malformed
 * (`malformed_dispatch_result`), or its form is fine but the
 * requested effect could not be confirmed against the returned
 * snapshot (`effect_unconfirmed` — sin efecto),
 * is indeterminate (`effect_indeterminate` — no se puede atribuir),
 * or is a legitimate no-op (`effect_no_op` — the requested state
 * already held and the revision did not advance). None of these is
 * ever published as a confirmed success.
 */
export const MALFORMED_DISPATCH_RESULT_CODE = "malformed_dispatch_result";
export const EFFECT_UNCONFIRMED_CODE = "effect_unconfirmed";
export const EFFECT_INDETERMINATE_CODE = "effect_indeterminate";
export const EFFECT_NO_OP_CODE = "effect_no_op";

/**
 * TASK-508: validate the FORM of a dispatch result before anyone
 * trusts it. The real Rust binding only ever returns
 * `{ inverse: Command, snapshot: SceneDocument }` (both fields
 * non-optional in `CommandResult`) or throws, so a success-shaped
 * value missing those fields, a non-object payload (`null`, a bare
 * string, an array), a contradictory error+snapshot pair, or a
 * revision token that cannot belong to the embedded snapshot is
 * malformed — an explicit error with code
 * `MALFORMED_DISPATCH_RESULT_CODE`, never a success with guessed
 * data. `inverse: null` stays valid (explicit no-inverse lanes in
 * legacy bridges); a non-null inverse must be a command object
 * carrying its `type` tag. An empty-string `error` counts as
 * absent (the TASK-442 verifiers' historical reading).
 */
export function validateDispatchResultShape(
  result: unknown,
):
  | { ok: true }
  | { ok: false; cause: string; code: typeof MALFORMED_DISPATCH_RESULT_CODE } {
  const malformed = (cause: string) =>
    ({
      ok: false as const,
      cause,
      code: MALFORMED_DISPATCH_RESULT_CODE,
    }) as const;
  const isPlain = (value: unknown): value is Record<string, unknown> =>
    typeof value === "object" && value !== null && !Array.isArray(value);
  if (!isPlain(result)) {
    return malformed(
      `dispatch result is not an object (got ${result === null ? "null" : Array.isArray(result) ? "array" : typeof result})`,
    );
  }
  const errorValue: unknown = result.error;
  const hasError = typeof errorValue === "string" && errorValue.length > 0;
  if (errorValue !== undefined && typeof errorValue !== "string") {
    return malformed("dispatch result `error` field is not a string");
  }
  const codeValue: unknown = result.code;
  if (
    codeValue !== undefined &&
    (typeof codeValue !== "string" || codeValue.length === 0)
  ) {
    return malformed("dispatch result `code` field is not a non-empty string");
  }
  const revisionValue: unknown = result.revision;
  let revisionSceneId: string | null = null;
  if (revisionValue !== undefined && revisionValue !== null) {
    if (typeof revisionValue !== "string" || revisionValue.length === 0) {
      return malformed("dispatch result `revision` is not a revision token");
    }
    const sep = revisionValue.indexOf(":");
    const counter = sep < 0 ? NaN : Number(revisionValue.slice(0, sep));
    if (sep < 0 || !Number.isInteger(counter) || counter < 0) {
      return malformed(
        `dispatch result revision "${revisionValue}" is not a "{counter}:{scene_id}" token`,
      );
    }
    revisionSceneId = revisionValue.slice(sep + 1);
  }
  if (hasError) {
    if (result.snapshot !== undefined) {
      return malformed(
        "dispatch result carries both an error and a snapshot (contradictory)",
      );
    }
    if (
      result.inverse !== undefined &&
      result.inverse !== null &&
      !isPlain(result.inverse)
    ) {
      return malformed("dispatch result `inverse` is not a command object");
    }
    return { ok: true };
  }
  if (codeValue !== undefined) {
    return malformed("successful dispatch result carries a cause `code`");
  }
  if (!("inverse" in result)) {
    return malformed(
      "successful dispatch result is missing the `inverse` field",
    );
  }
  const inverse: unknown = result.inverse;
  if (inverse !== null && !isPlain(inverse)) {
    return malformed(
      "dispatch result `inverse` is not a command object or null",
    );
  }
  if (
    isPlain(inverse) &&
    (typeof inverse.type !== "string" || inverse.type.length === 0)
  ) {
    return malformed("dispatch result `inverse` carries no command `type` tag");
  }
  const snapshot: unknown = result.snapshot;
  if (!isPlain(snapshot)) {
    return malformed(
      "successful dispatch result is missing a document `snapshot`",
    );
  }
  if (typeof snapshot.scene_id !== "string" || snapshot.scene_id.length === 0) {
    return malformed("dispatch snapshot has no usable `scene_id`");
  }
  if (
    typeof snapshot.name !== "string" ||
    typeof snapshot.version !== "string"
  ) {
    return malformed("dispatch snapshot has no usable `name`/`version`");
  }
  if (!Array.isArray(snapshot.entities)) {
    return malformed("dispatch snapshot has no `entities` array");
  }
  for (const entity of snapshot.entities) {
    if (!isPlain(entity)) {
      return malformed("dispatch snapshot entity is not an object");
    }
    if (typeof entity.id !== "string" || entity.id.length === 0) {
      return malformed("dispatch snapshot entity has no usable `id`");
    }
    if (typeof entity.name !== "string") {
      return malformed("dispatch snapshot entity has no usable `name`");
    }
    if (entity.components !== undefined && !Array.isArray(entity.components)) {
      return malformed("dispatch snapshot entity `components` is not an array");
    }
  }
  if (revisionSceneId !== null && revisionSceneId !== snapshot.scene_id) {
    return malformed(
      `dispatch revision "${String(revisionValue)}" does not belong to snapshot scene "${snapshot.scene_id}" (incoherent pair)`,
    );
  }
  return { ok: true };
}

/**
 * TASK-509: cause codes for one undo/redo operation attributed to
 * itself. The attributed lanes (`undo_operation`/`redo_operation`
 * envelopes) carry these strings from Rust verbatim
 * (`scene_session::undo_redo_failure_code`); the legacy lane below
 * derives the same codes from the TASK-481 message texts, which
 * are the stable legacy contract. `custody_pending` already exists
 * above as the TASK-505 gateway-local code with the same string.
 * None of these is retried automatically: the empty-history and
 * never-ran causes ran nothing, and `focus_not_restored` with
 * `applied: true` forbids repeating the operation (restore the
 * pending custody instead).
 */
export const MALFORMED_UNDO_RESULT_CODE = "malformed_undo_result";
export const NOTHING_TO_UNDO_CODE = "nothing_to_undo";
export const NOTHING_TO_REDO_CODE = "nothing_to_redo";
export const HISTORY_NO_ACTIVE_DOCUMENT_CODE = "no_active_document";
export const HISTORY_SESSION_UNAVAILABLE_CODE = "session_unavailable";
export const HISTORY_FOCUS_NOT_RESTORED_CODE = "focus_not_restored";
export const HISTORY_APPLIER_ERROR_CODE = "applier_error";

/** Which history operation an attributed result describes. */
export type UndoRedoOpName = "undo" | "redo";

/** Operation-log state captured with the operation itself (TASK-509). */
export interface UndoRedoLogState {
  size: number;
  cursor: number;
  can_undo: boolean;
  can_redo: boolean;
  dirty: boolean;
}

/**
 * TASK-509 attributed undo/redo outcome: the snapshot, revision
 * and log of the operation that actually ran, captured together
 * by the core (`undo_operation` envelope) — never recomposed from
 * reads taken after the operation returned, where an interleaved
 * mutation could substitute its own revision/log (or its error)
 * behind this result. On the legacy bridge lane (no attributed
 * export) the success snapshot is the one the legacy call itself
 * returned and `revision`/`log` stay explicitly `null` (unknown),
 * never guessed from a later read. A failure keeps its typed
 * `code`; `applied: true` marks the applied-but-unlanded outcome
 * (detached custody), which additionally carries that operation's
 * own snapshot/revision/log when the lane provides them.
 */
export type UndoRedoResult =
  | {
      ok: true;
      op: UndoRedoOpName;
      snapshot: unknown;
      revision: string | null;
      log: UndoRedoLogState | null;
    }
  | {
      ok: false;
      op: UndoRedoOpName;
      error: string;
      code: string;
      applied: boolean;
      snapshot?: unknown;
      revision?: string | null;
      log?: UndoRedoLogState | null;
    };

function undoSnapshotSceneId(
  snapshot: unknown,
  isPlain: (value: unknown) => value is Record<string, unknown>,
): string | null {
  if (!isPlain(snapshot)) return null;
  if (typeof snapshot.scene_id !== "string" || snapshot.scene_id.length === 0) {
    return null;
  }
  if (
    typeof snapshot.name !== "string" ||
    typeof snapshot.version !== "string"
  ) {
    return null;
  }
  if (!Array.isArray(snapshot.entities)) return null;
  for (const entity of snapshot.entities) {
    if (!isPlain(entity)) return null;
    if (typeof entity.id !== "string" || entity.id.length === 0) return null;
    if (typeof entity.name !== "string") return null;
    if (entity.components !== undefined && !Array.isArray(entity.components)) {
      return null;
    }
  }
  return snapshot.scene_id;
}

function undoRevisionSceneId(revision: unknown): string | null {
  if (typeof revision !== "string" || revision.length === 0) return null;
  const sep = revision.indexOf(":");
  const counter = sep < 0 ? NaN : Number(revision.slice(0, sep));
  if (sep < 0 || !Number.isInteger(counter) || counter < 0) return null;
  return revision.slice(sep + 1);
}

function isUndoLogState(
  value: unknown,
  isPlain: (value: unknown) => value is Record<string, unknown>,
): value is UndoRedoLogState {
  if (!isPlain(value)) return false;
  return (
    Number.isInteger(value.size) &&
    (value.size as number) >= 0 &&
    Number.isInteger(value.cursor) &&
    (value.cursor as number) >= -1 &&
    typeof value.can_undo === "boolean" &&
    typeof value.can_redo === "boolean" &&
    typeof value.dirty === "boolean"
  );
}

/**
 * TASK-509: validate the FORM of an attributed undo/redo envelope
 * before anyone trusts it (TASK-508 discipline for the history
 * seam): the outcome tag, the snapshot/revision/log triple's
 * internal coherence (the token must belong to the snapshot's
 * scene), and the failure lane's code/message/applied fields. An
 * applied-but-unlanded failure must carry its detached triple; a
 * never-ran failure must carry none. Anything else is malformed —
 * an explicit typed error, never a success with guessed data and
 * never a re-read to repair the envelope.
 */
export function validateUndoRedoEnvelopeShape(
  result: unknown,
  op: UndoRedoOpName,
):
  | { ok: true }
  | { ok: false; cause: string; code: typeof MALFORMED_UNDO_RESULT_CODE } {
  const malformed = (cause: string) =>
    ({
      ok: false as const,
      cause,
      code: MALFORMED_UNDO_RESULT_CODE,
    }) as const;
  const isPlain = (value: unknown): value is Record<string, unknown> =>
    typeof value === "object" && value !== null && !Array.isArray(value);
  if (!isPlain(result)) {
    return malformed(
      `${op} operation result is not an object (got ${result === null ? "null" : Array.isArray(result) ? "array" : typeof result})`,
    );
  }
  const outcome: unknown = result.outcome;
  if (outcome !== "applied" && outcome !== "failed") {
    return malformed(
      `${op} operation result \`outcome\` is not "applied"/"failed"`,
    );
  }
  const checkTriple = (): string | null => {
    const sceneId = undoSnapshotSceneId(result.snapshot, isPlain);
    if (sceneId === null) {
      return `${op} operation snapshot is not a valid scene document`;
    }
    const revisionSceneId = undoRevisionSceneId(result.revision);
    if (revisionSceneId === null) {
      return `${op} operation revision is not a "{counter}:{scene_id}" token`;
    }
    if (revisionSceneId !== sceneId) {
      return `${op} operation revision does not belong to its snapshot scene (incoherent pair)`;
    }
    if (!isUndoLogState(result.log, isPlain)) {
      return `${op} operation log state is malformed`;
    }
    return null;
  };
  if (outcome === "applied") {
    const bad = checkTriple();
    return bad ? malformed(bad) : { ok: true };
  }
  if (typeof result.code !== "string" || result.code.length === 0) {
    return malformed(`${op} failure envelope carries no cause \`code\``);
  }
  if (typeof result.message !== "string") {
    return malformed(`${op} failure envelope carries no \`message\``);
  }
  if (typeof result.applied !== "boolean") {
    return malformed(`${op} failure envelope carries no boolean \`applied\``);
  }
  if (result.applied) {
    const bad = checkTriple();
    return bad
      ? malformed(`applied-but-unlanded ${op} failure: ${bad}`)
      : { ok: true };
  }
  if (
    result.snapshot !== undefined ||
    result.revision !== undefined ||
    result.log !== undefined
  ) {
    return malformed(
      `never-ran ${op} failure carries a snapshot/revision/log (contradictory)`,
    );
  }
  return { ok: true };
}

/**
 * TASK-509 legacy lane: derive the typed cause of a thrown legacy
 * `undo`/`redo` from its TASK-481 message text. Only the stable,
 * verbatim Rust messages are classified (empty history, no active
 * document, custody pending, session unavailable, focus
 * write-back); anything else keeps the generic applier-error code
 * with its message verbatim. `applied` is true only for the
 * message that states the operation WAS applied in the detached
 * focus — that outcome must never be repeated.
 */
export function classifyLegacyUndoFailure(
  message: string,
  op: UndoRedoOpName,
): { code: string; applied: boolean } {
  if (message.startsWith("Nothing to undo")) {
    return { code: NOTHING_TO_UNDO_CODE, applied: false };
  }
  if (message.startsWith("Nothing to redo")) {
    return { code: NOTHING_TO_REDO_CODE, applied: false };
  }
  if (message.startsWith("No scene loaded")) {
    return { code: HISTORY_NO_ACTIVE_DOCUMENT_CODE, applied: false };
  }
  if (message.includes("detached custody pending")) {
    return { code: CUSTODY_PENDING_CODE, applied: false };
  }
  if (message.includes("session unavailable")) {
    return { code: HISTORY_SESSION_UNAVAILABLE_CODE, applied: false };
  }
  if (message.includes("Focus write-back to session failed")) {
    return {
      code: HISTORY_FOCUS_NOT_RESTORED_CODE,
      applied: message.includes("WAS applied"),
    };
  }
  void op;
  return { code: HISTORY_APPLIER_ERROR_CODE, applied: false };
}

/**
 * TASK-505: pending detached-custody state (TASK-490 core:
 * `get_pending_custody_status`). `clear` = no detached focus awaits
 * restore; `pending` names the custodied origin identity WITHOUT
 * taking the focus. Distinct from the operation outcome
 * (applied/rejected/not-run) carried by dispatch errors:
 * consumers branch on this typed state, never on error text.
 */
export type CustodyStatus =
  | { status: "clear" }
  | {
      status: "pending";
      originPath: string | null;
      sceneId: string | null;
      revision: number;
    };

/**
 * TASK-505: outcome of an explicit custody restore
 * (`restore_pending_detached_focus`). `restored` = the custodied
 * document + history landed in their origin slot (the producing
 * operation was NOT repeated); `clear` = nothing was pending;
 * `failed` = the landing was refused (custody retained — the error
 * names it) or the export is unavailable (`export_not_available`).
 */
export interface RestoreCustodyResult {
  custody: "restored" | "clear" | "failed";
  error?: string;
  code?: string;
}

export interface SceneAssetCatalogSnapshot {
  entries: ReadonlyArray<{
    asset_id: string;
    logical_path: string;
    role: string;
    current_version: number;
  }>;
  warnings: ReadonlyArray<unknown>;
}

export interface PlayModeState {
  playing: boolean;
  startTransformCount: number;
}

/** Summary of a pending ChangeSet in the ChangeWorkbench. */
export interface PendingChangeSetSummary {
  id: string;
  origin: string;
  actor: string;
  rationale: string;
  op_count: number;
  submitted_at_ms: number;
  /** Observed base revision (TASK-248); absent on legacy proposals. */
  base_revision?: string;
}

/** Per-component breakdown kind (TASK-786), mirroring the Rust
 * `ComponentDiffKind` wire (`added`/`removed`/`modified`). */
export type ComponentDiffKind = "added" | "removed" | "modified";

/** One changed leaf field inside a component diff (TASK-786). */
export interface ComponentFieldDiff {
  path: string;
  before: unknown;
  after: unknown;
}

/** Per-component difference for one entity (TASK-786 AC1):
 * `component_type_id` is `""` for entity-record changes
 * (`name`/`parent`). */
export interface ComponentDiff {
  entity_id: string;
  component_type_id: string;
  kind: ComponentDiffKind;
  fields: ComponentFieldDiff[];
}

/** Inspectable base-vs-preview diff (TASK-786): entity/instance
 * identity lists plus the per-component breakdown. */
export interface ChangeSetDiff {
  added_entities: string[];
  removed_entities: string[];
  modified_entities: string[];
  added_instances: string[];
  removed_instances: string[];
  modified_instances: string[];
  component_diffs?: ComponentDiff[];
}

/** Scope a proposal itself declares, derived in Rust from its typed
 * ops (TASK-786 AC4): surfaces plus every named entity, instance and
 * component type id, in first-mention order. */
export interface ProposalScope {
  surfaces: string[];
  entity_ids: string[];
  instance_ids: string[];
  component_type_ids: string[];
}

/** Discardable preview receipt (TASK-786 AC2): the transactional
 * core's verdict over a clone — nothing was written to produce it. */
export interface ChangeSetPreviewReceipt {
  change_id: string;
  base_revision: string;
  preview_revision: string;
  diff: ChangeSetDiff;
  /** Declared scope; absent on older cores. */
  scope?: ProposalScope | null;
  /** Authorized capability route (`change_set.preview`). */
  capability?: string;
}

/** One executed playground flow step (TASK-269 graphic lane). */
export interface PlaygroundStepOutcome {
  index: number;
  kind: string;
  status: string;
  detail: unknown;
  failure?: { index: number; kind: string; error: unknown } | null;
}

/** Report of one playground flow execution (native shape). */
export interface PlaygroundReport {
  flow_id: string;
  scene_path: string;
  steps: PlaygroundStepOutcome[];
  completed: boolean;
  failure?: { index: number; kind: string; error: unknown } | null;
}

/** Graphic playground workspace snapshot (TASK-269). */
export interface PlaygroundSnapshotGraphic {
  scene: unknown;
  document_revision: string;
  pending_changes: PendingChangeSetSummary[];
  experiments: unknown[];
  annotations: unknown[];
  not_run: string[];
}

/**
 * Installed-generator discovery summary (TASK-368), mirroring
 * the native `GeneratorSummary` wire shape verbatim. The core
 * carries no human-readable description text; the picker
 * labels entries with `id` (plus version/class when shown).
 */
export interface GeneratorSummary {
  id: string;
  version: string;
  algorithm_version: number;
  class: "native" | "sandbox";
  entry: string;
  seed_sensitive: boolean;
  budget: { timeout_ms: number; max_output_bytes: number };
  permissions: { network: boolean; write_assets: boolean };
  input_kind?: string;
  output_kind: string;
}

/**
 * Full generator description (TASK-368): the summary plus
 * install grants and the verbatim `parameters_schema` — a JSON
 * Schema for the parameters object (`properties` carry each
 * parameter's type/default, `required` the mandatory names).
 */
export interface GeneratorDescription {
  id: string;
  version: string;
  algorithm_version: number;
  class: "native" | "sandbox";
  entry: string;
  seed_sensitive: boolean;
  budget: { timeout_ms: number; max_output_bytes: number };
  permissions: { network: boolean; write_assets: boolean };
  grants: { network: boolean; write_assets: boolean };
  parameters_schema: unknown;
  input_kind?: string;
  output_kind: string;
}

/**
 * Composition gallery wire shapes (TASK-370), mirroring the
 * native `editor_application::gallery` serde shapes verbatim.
 * `license`, `source_version`, `source_parameters_schema`,
 * `seed`, `target_path` and `next_offset` are absent (not
 * null) when the core has no value, hence optional here.
 * Remix has no browser lane yet (NOT_RUN); example-scene
 * instantiate rides the ChangeSet lane (TASK-375, see
 * `proposeGalleryInstantiate` below).
 */
export type GalleryKindName = "kit" | "generator" | "example_scene";

export interface GalleryManifest {
  format_version: number;
  id: string;
  title: string;
  description: string;
  kind: GalleryKindName;
  version: string;
  license?: string;
  source: { path: string; expected_id: string };
  parameters_schema: unknown;
  dependencies: Array<{ id: string; min_version?: string }>;
  recipe: { kind: string; ids: string[] };
  preview: { summary: string; artifacts: string[] };
  test_ref: { file: string; name: string; command: string };
  /** Runnable example command (CLI/Rust); TASK-629 renamed the historical `sdk_example` key. */
  example: string;
  default_target_path?: string;
  tags: string[];
}

export interface GallerySummary {
  id: string;
  title: string;
  kind: GalleryKindName;
  version: string;
  license?: string;
  resolves: boolean;
}

export interface GalleryListResult {
  total: number;
  entries: GallerySummary[];
  next_offset?: number;
  notes: string[];
}

export interface GalleryEntry {
  manifest: GalleryManifest;
  resolves: boolean;
  source_version?: string;
  source_parameters_schema?: unknown;
  source_dependencies: Array<{ id: string; min_version?: string }>;
  derived_facts: string[];
  notes: string[];
}

export interface GalleryPreview {
  entry_id: string;
  ready: boolean;
  blockers: string[];
  planned_effects: string[];
  effective_parameters: unknown;
  seed?: number;
  target_path?: string;
  /** TASK-785 executed character blueprint facts (ready character previews only). */
  character_preview?: CharacterPreviewInfo;
  notes: string[];
}

/**
 * TASK-785 high-level character recipe, mirroring the Rust
 * `editor_model::CharacterRecipe` serde shape verbatim. Built
 * once in Rust (`character_recipe_for_entry`) and forwarded
 * unchanged into the rig bridge — the panel never assembles a
 * character bone by bone.
 */
export interface CharacterRecipeData {
  kit_id: string;
  kit_version: string;
  gallery_entry_id?: string;
  template: string;
  rig_params: {
    size: number;
    segments: number;
    limb_pairs: number;
    limb_segments: number;
  };
  build: number;
  palette?: number;
  seed: number;
}

/** TASK-785 verifiable origin stamped on generated instances. */
export interface CharacterOriginData {
  gallery_entry_id?: string;
  kit_id: string;
  kit_version: string;
  template: string;
  seed: number;
  size: number;
  segments: number;
  build: number;
  palette?: number;
  output_fingerprint: string;
}

/** TASK-785 executed preview facts for a character generator entry. */
export interface CharacterPreviewInfo {
  recipe: CharacterRecipeData;
  template: string;
  bones: number;
  slots: number;
  skins: string[];
  clips: string[];
  colliders: number;
  palette_index: number;
  output_fingerprint: string;
}

/** TASK-785 result of generating one character into the document. */
export interface CharacterInstantiationResult {
  instance_id: string;
  definition_id: string;
  origin: CharacterOriginData;
  revision: string | null;
}

export interface GalleryQuery {
  name_contains?: string;
  kind?: GalleryKindName;
  offset?: number;
  limit?: number;
}

export interface GalleryPreviewRequest {
  params?: unknown;
  seed?: number;
  target_path?: string;
}

/** Summary of an applied ChangeSet from the operation log. */
export interface ChangeSetSummary {
  change_id: string;
  origin: string;
  actor: string;
  applied_at_ms: number;
  ops_touched: number;
}

/**
 * Ops restored as pending after a (partial) approval: the unapplied tail,
 * failed op included on the error path. `ops` mirrors the payload exposed
 * by `get_pending_change_set_ops` for that restored ChangeSet.
 */
export interface ApproveSelectedOpsRemaining {
  id: string;
  op_count: number;
  ops: unknown[];
}

/** The op that broke a mid-apply approval, with its cause. */
export interface ApproveSelectedOpsFailure {
  /** Original op index, or null when not attributable to a single op. */
  index: number | null;
  error: string;
  /** Stable Rust `ErrorCode` wire string (TASK-336), or null when the failure lane carries no code. */
  code?: string | null;
}

/**
 * Receipt of approving selected ops (explicit-partial contract, no
 * rollback — see `approve_selected_ops` in editor-wasm). `applied` stays a
 * count for backward compatibility; `applied_indices` adds which ops.
 * `remaining` is null only when no ops stay pending. On failure the same
 * receipt travels inside the thrown error string; the gateway surfaces it
 * as `receipt` on the `{ok: false}` branch and `error` as the cause text.
 */
export interface ApproveSelectedOpsResult {
  applied: number;
  applied_indices: number[];
  failed: ApproveSelectedOpsFailure | null;
  remaining: ApproveSelectedOpsRemaining | null;
  error?: string;
  /** Stable Rust `ErrorCode` wire string mirroring `failed.code` (TASK-336). */
  code?: string;
}

// ─────────────────────────────────────────────────────────────────────────────
// World Workspace types (ADR-0037)
// ─────────────────────────────────────────────────────────────────────────────

/**
 * How a world lays out its levels on the canvas.
 * Wire values mirror the Rust enum (`#[serde(tag = "kind", rename_all = "snake_case")]`
 * in `crates/editor-model/src/world.rs`): `free`/`grid`/`horizontal`/`vertical`/`custom`.
 * TASK-450: PascalCase literals made `set_layout_policy_wasm` reject `Free`.
 */
export type LayoutPolicy =
  | { kind: "free" }
  | { kind: "grid"; cell_size: number }
  | { kind: "horizontal" }
  | { kind: "vertical" }
  | { kind: "custom"; value: string };

/** Direction of a WorldLink. */
export type LinkDirection = "north" | "south" | "east" | "west" | "undirected";

/** One-way / bidirectional discriminator for WorldLink. */
export type WorldLinkKind =
  | { kind: "OneWay" }
  | { kind: "Bidirectional" }
  | { kind: "Custom"; value: string };

/** A single placed Level Scene Asset inside a WorldDocument. */
export interface WorldLevelRef {
  level_id: string;
  asset_ref: string;
  position: [number, number];
  dimensions?: [number, number];
  tags: string[];
  streaming: "AlwaysResident" | "OnDemand" | "Manual";
}

/** A directed connection between two levels. */
export interface WorldLink {
  id: string;
  from: string;
  to: string;
  direction: LinkDirection;
  kind: WorldLinkKind;
  entrance?: { level_id: string; anchor: string };
  exit?: { level_id: string; anchor: string };
}

/** Snapshot of a world for the canvas / frontend consumption. */
export interface WorldSummary {
  id: string;
  world_id: string;
  name: string;
  layout_policy: LayoutPolicy;
  levels: WorldLevelRef[];
  links: WorldLink[];
  current_version: number;
  updated_at: number;
}

/** Catalog entry for a world. */
export interface WorldCatalogEntry {
  world_id: string;
  logical_path: string;
  current_version: number;
  updated_at: number;
  created_at: number;
}

/** Severity level for topology issues. */
export type TopologySeverity = "Warning" | "Error";

/** Issue code for topology validation errors. */
export type TopologyIssueCode =
  | "Unreachable"
  | "InvalidReciprocal"
  | "MissingNeighbour"
  | "MissingLevelRef"
  | "Cycle";

// TASK-770 AC3: the Rust wire emits snake_case codes/severities
// (`missing_level_ref`, `error`, …) while the types above declare
// PascalCase. Consumers compare against the declared values, so the
// gateway normalizes at this boundary; unknown values pass through
// untouched instead of being silently rewritten.
const TOPOLOGY_CODE_WIRE: Record<string, TopologyIssueCode> = {
  unreachable: "Unreachable",
  invalid_reciprocal: "InvalidReciprocal",
  missing_neighbour: "MissingNeighbour",
  missing_level_ref: "MissingLevelRef",
  cycle: "Cycle",
};

const TOPOLOGY_SEVERITY_WIRE: Record<string, TopologySeverity> = {
  warning: "Warning",
  error: "Error",
};

function normalizeTopologyIssue(issue: TopologyIssue): TopologyIssue {
  return {
    ...issue,
    code: TOPOLOGY_CODE_WIRE[issue.code] ?? issue.code,
    severity: TOPOLOGY_SEVERITY_WIRE[issue.severity] ?? issue.severity,
  };
}

/** A single topology validation issue. */
export interface TopologyIssue {
  code: TopologyIssueCode;
  world_id: string;
  level_id?: string;
  link_id?: string;
  severity: TopologySeverity;
  message: string;
}

/** World Workspace API surface. */
export interface WorldApi {
  /** Create a new World Document. */
  createWorld(name: string): Promise<ReadResult<WorldSummary>>;
  /** Save the active World Document. */
  saveWorld(): Promise<ReadResult<WorldSummary>>;
  /** Load a World Document by name. */
  loadWorld(name: string): Promise<ReadResult<WorldSummary>>;
  /** List all world catalog entries. */
  listWorlds(): Promise<ReadResult<WorldCatalogEntry[]>>;
  /** Delete a World Document. */
  deleteWorld(worldId: string): Promise<ReadResult<void>>;
  /** Validate world topology and return issues. */
  validateTopology(worldId: string): Promise<ReadResult<TopologyIssue[]>>;
  /** Place a level in the active world at the given position. */
  placeLevel(
    levelId: string,
    x: number,
    y: number,
  ): Promise<ReadResult<WorldSummary>>;
  /** Add a new level (existing Scene Asset) to the active world. */
  addLevel(
    levelId: string,
    assetRef: string,
    x: number,
    y: number,
  ): Promise<ReadResult<WorldSummary>>;
  /** Connect two levels with a directional link. */
  connectLevels(
    from: string,
    to: string,
    direction: string,
    kind: string,
  ): Promise<ReadResult<WorldSummary>>;
  /** Remove a link from the active world. */
  removeLink(linkId: string): Promise<ReadResult<WorldSummary>>;
  /** Set the layout policy of the active world. */
  setLayoutPolicy(policy: LayoutPolicy): Promise<ReadResult<WorldSummary>>;
  /** Open a level from the world workspace (returns asset ref). */
  openLevel(levelId: string): Promise<ReadResult<string>>;
}

/** TASK-771: generation manifest sent to the Rust world generator.
 * `seed` omitted/null surfaces the typed missing-seed error. */
export interface WorldGenParamsInput {
  seed?: number | null;
  width: number;
  height: number;
}

/** TASK-771: rectangular cell region chosen in Mundo. */
export interface WorldRegionInput {
  x: number;
  y: number;
  width: number;
  height: number;
}

/** TASK-771: one placement as carried in a region diff. */
export interface WorldRegionPlacement {
  prefab_id: string;
  cell: [number, number];
  source: string;
}

/** TASK-771: discardable regeneration review from the Rust core. */
export interface WorldRegionPreview {
  region: WorldRegionInput;
  current_hash: string;
  candidate_hash: string;
  seed_changed: boolean;
  manual_cells: [number, number][];
  review_hash: string;
  diff: {
    region: WorldRegionInput;
    int_grid: { cell: [number, number]; before: number; after: number }[];
    tiles: {
      cell: [number, number];
      before: { tileset_id: string; local_index: number } | null;
      after: { tileset_id: string; local_index: number } | null;
    }[];
    placements_added: WorldRegionPlacement[];
    placements_removed: WorldRegionPlacement[];
  };
}

/** TASK-771: adoption result (persisted state + effective hash). */
export interface WorldAdoptResult {
  state: unknown;
  world_hash: string;
}

export interface EditorGateway {
  /** Whether the gateway has been wired to a live WASM bridge. */
  isReady(): boolean;
  /**
   * Returns a promise that resolves when the bridge and the Bevy
   * engine have both completed. Safe to call multiple times; each
   * call returns the same shared promise.
   */
  whenReady(): Promise<void>;
  /** Scene Document lifecycle. */
  getSceneSnapshot(): Promise<ReadResult<unknown>>;
  /**
   * Cheap scalar scene revision token (`"{revision}:{scene_id}"`,
   * TASK-53). Resolves `null` when the WASM binding is unavailable
   * or unparsable — callers then fetch the snapshot unconditionally
   * (legacy degrade, never a silently stale scene).
   */
  getSceneRevision(): Promise<string | null>;
  /** Model content-hash revision (TASK-786) — the token
   * `PendingChangeSet.base_revision` guards on, unlike the
   * counter token above. Null when unavailable. */
  getDocumentRevision(): Promise<string | null>;
  /**
   * ONE coherent observation of the active scene (TASK-428/438):
   * a single Rust read (snapshot + revision token atomically),
   * with the legacy rev→snapshot→rev bracket as the explicit
   * fallback for bridges without the coherent export. Never
   * returns a snapshot attributed to a different revision — see
   * `SceneObservation`.
   */
  observeSceneSnapshot(maxAttempts?: number): Promise<SceneObservation>;
  /**
   * TASK-505: pending detached-custody status from the core
   * (`get_pending_custody_status`): `clear`, or the custodied
   * origin identity while a restore is pending. A missing export
   * or malformed answer is an explicit `ReadResult` error — never
   * a fabricated `clear`.
   */
  getPendingCustodyStatus(): Promise<ReadResult<CustodyStatus>>;
  /**
   * TASK-505: explicitly restore the pending custody WITHOUT
   * repeating the command that produced it. `restored` lands
   * document + history in the origin slot; `clear` means nothing
   * was pending; `failed` retains custody (retry the restore,
   * never the operation) or names the missing export.
   */
  restorePendingCustody(): Promise<RestoreCustodyResult>;
  dispatchCommand(envelope: unknown): Promise<DispatchResult>;
  /**
   * TASK-509: undo attributed to its own operation — snapshot,
   * revision and log captured together by the core gesture (or,
   * on a legacy bridge without the attributed export, the legacy
   * call's own returned snapshot with revision/log explicitly
   * unknown). Never recomposes the result from later reads, so an
   * interleaved mutation cannot be credited as this undo (or its
   * diagnosis); failures keep their typed cause and are never
   * retried automatically.
   */
  undoScene(): Promise<UndoRedoResult>;
  /** TASK-509: redo counterpart of `undoScene`. */
  redoScene(): Promise<UndoRedoResult>;
  loadScene(json: string): Promise<ReadResult<unknown>>;
  /** Scene Asset catalog + body access. */
  getSceneAssetCatalog(): Promise<ReadResult<SceneAssetCatalogSnapshot>>;
  getSceneAssetDocumentJson(): Promise<ReadResult<string | null>>;
  /** Play mode. */
  enterPlayMode(): Promise<ReadResult<PlayModeState>>;
  exitPlayMode(): Promise<ReadResult<PlayModeState>>;
  /** AI context proposal. */
  propose(args: {
    prompt: string;
    scene: string;
    schemas: string;
    sourceFiles?: ReadonlyArray<{ id: string; content: string }>;
  }): Promise<ReadResult<unknown>>;
  /** Change Workbench — pending ChangeSet registry (ADR-0039). */
  /** Submit a new pending ChangeSet for approval. Returns the change-set ID. */
  submitPendingChangeSet(cs: unknown): Promise<ReadResult<string>>;
  /** Get all pending ChangeSets awaiting approval. */
  getPendingChangeSets(): Promise<ReadResult<PendingChangeSetSummary[]>>;
  /** Discardable preview of a pending ChangeSet over a clone
   * (TASK-786, `change_set.preview`): per-component diffs, revisions
   * and declared scope. A stale proposal returns its typed cause. */
  previewChangeSet(id: string): Promise<ReadResult<ChangeSetPreviewReceipt>>;
  /** Approve all ops in a pending ChangeSet and apply them. */
  approveChangeSet(id: string): Promise<ReadResult<void>>;
  /** Approve only the selected op indices in a pending ChangeSet. */
  approveSelectedOps(
    id: string,
    indices: number[],
  ): Promise<ReadResult<ApproveSelectedOpsResult>>;
  /** Reject and discard a pending ChangeSet. */
  rejectChangeSet(id: string): Promise<ReadResult<void>>;
  /** Get recent ChangeSet summaries from the operation log. */
  getChangeSetSummaries(): Promise<ReadResult<ChangeSetSummary[]>>;
  /** Playground workspace (TASK-269): run one composed flow. */
  runPlaygroundFlow(flow: unknown): Promise<ReadResult<PlaygroundReport>>;
  /** Playground workspace diagnosis over the open document. */
  getPlaygroundSnapshot(): Promise<ReadResult<PlaygroundSnapshotGraphic>>;
  /** Installed generators for the playground picker (TASK-368). */
  listPlaygroundGenerators(): Promise<ReadResult<GeneratorSummary[]>>;
  /** One installed generator's description + parameter schema (TASK-368). */
  describePlaygroundGenerator(
    id: string,
  ): Promise<ReadResult<GeneratorDescription>>;
  /** Verify a replay against the reference Lab world (TASK-369):
   * the shared `verify_replay_text` envelope (`outcome`, verdict
   * or divergence `report`, `first_divergent_tick`, determinism
   * declaration). Errors surface the typed `{code, message}`. */
  verifyPlaygroundReplay(
    replayJson: string,
    windowRadius?: number | null,
  ): Promise<ReadResult<unknown>>;
  /** Contrast a replay (TASK-634): the shared envelope incl.
   * package incompatibilities (`outcome: "incompatible"`,
   * `contrast`, bounded `temporal_window`, separated
   * `verification_layers`) — the Game Inspector window. */
  contrastPlaygroundReplay(
    replayJson: string,
    windowRadius?: number | null,
  ): Promise<ReadResult<unknown>>;
  /** Recorded-side replay inspection (TASK-369, no playback). */
  inspectPlaygroundReplay(
    replayJson: string,
    centerTick?: number | null,
    radius?: number | null,
  ): Promise<ReadResult<unknown>>;
  /** Verify + causally diagnose a replay against the open
   * document (TASK-369): envelope carries `diagnosis` with the
   * divergent entity resolved by `StableId`. Stages nothing. */
  diagnosePlaygroundReplay(
    replayJson: string,
    entityId?: string | null,
  ): Promise<ReadResult<unknown>>;
  /** Composition gallery listing (TASK-370 read lane). */
  listGallery(query?: GalleryQuery): Promise<ReadResult<GalleryListResult>>;
  /** One gallery entry: manifest + resolution verdict (TASK-370). */
  describeGallery(id: string): Promise<ReadResult<GalleryEntry>>;
  /** Preview one gallery entry against the live project (TASK-370). */
  previewGallery(
    id: string,
    request?: GalleryPreviewRequest,
  ): Promise<ReadResult<GalleryPreview>>;
  /** Propose instantiating an example-scene gallery entry as a
   * pending ChangeSet (TASK-375): builds the single typed
   * `CreateGallerySceneFile` op (manifest default target + the
   * exact source scene document, current scene revision stamped
   * as `base_revision` when available) and submits it through the
   * existing pending-ChangeSet lane. Returns the ChangeSet id for
   * Workbench approval — nothing is applied here. Kit/generator
   * entries fail typed: their C09 registry installs have no safe
   * document-ChangeSet inverse and stay on the native path. */
  proposeGalleryInstantiate(id: string): Promise<ReadResult<string>>;
  /** TASK-771: save a generation manifest on a level asset (Rust-validated). */
  saveWorldManifest(
    assetRef: string,
    params: WorldGenParamsInput,
  ): Promise<ReadResult<unknown>>;
  /** TASK-771: pure region preview (never mutates the document). */
  previewWorldRegion(
    assetRef: string,
    candidate: WorldGenParamsInput,
    region: WorldRegionInput,
  ): Promise<ReadResult<WorldRegionPreview>>;
  /** TASK-771: adopt a candidate manifest; `previewJson` is the reviewed
   * preview JSON or null (the Rust gate refuses unreviewed seed changes
   * over manual overrides). */
  adoptWorldRegion(
    assetRef: string,
    candidate: WorldGenParamsInput,
    previewJson: string | null,
  ): Promise<ReadResult<WorldAdoptResult>>;
  /** TASK-785: generate one character from a Rust-built gallery
   * recipe into the active document's rig (the
   * `rig_studio_instantiate_character` bridge over
   * `RigOp::InstantiateCharacterRecipe`). Forwards the recipe
   * unchanged, threads the observed rig revision as the CAS
   * token and returns the new instance identity plus its
   * stamped origin. This is generation, not C09 kit
   * installation. */
  instantiateCharacterRecipe(
    recipe: CharacterRecipeData,
  ): Promise<ReadResult<CharacterInstantiationResult>>;
  /** World Workspace (ADR-0037). */
  world: WorldApi;
  /**
   * Typed bridge access for service adapters. Services keep their public
   * signatures but route every WASM call through the gateway's bridge so
   * `window.*` is never touched outside engine-bridge/EditorGateway.
   */
  bridge: WindowWithBridge | null;
}

/**
 * Typed engine bridge — one optional property per binding registered by
 * `engine-bridge.initEngine()` into its internal registry (TASK-329:
 * reached by import, not via `window`). Generated from the wasm .d.ts.
 * No payload-shape fields (dimensions, entrance, error, ...) live here.
 */
export interface WindowWithBridge {
  // ── Scene Document + commands ────────────────────────────────────────────
  load_scene_json?: (json: string) => Promise<string> | string;
  dispatch_command?: (json: string) => Promise<string> | string;
  get_scene_snapshot?: () => Promise<string> | string;
  get_scene_revision?: () => Promise<string> | string;
  get_document_revision?: () => Promise<string> | string;
  get_scene_observation?: () => Promise<string> | string;
  undo?: () => Promise<string> | string;
  redo?: () => Promise<string> | string;
  // TASK-509 attributed envelopes (JSON strings, never throw).
  undo_operation?: () => Promise<string> | string;
  redo_operation?: () => Promise<string> | string;
  get_pending_custody_status?: () => Promise<string> | string;
  restore_pending_detached_focus?: () => Promise<string> | string;
  get_log_state?: () => Promise<string> | string;
  scene_create?: (name: string) => Promise<string> | string;
  scene_create_copy?: (name: string) => Promise<string> | string;
  scene_delete?: (id: string) => Promise<string> | string;
  scene_rename?: (id: string, newName: string) => Promise<string> | string;
  scene_switch?: (id: string) => Promise<string> | string;
  scene_switch_commit?: (id: string) => Promise<string> | string;
  scene_discard_and_switch?: (id: string) => Promise<string> | string;
  discard_scene_changes?: (id: string) => Promise<string> | string;
  list_scenes?: () => Promise<string> | string;
  list_scenes_extended?: () => Promise<string> | string;
  get_current_scene_id?: () => Promise<string | undefined> | string | undefined;
  save_scene?: (name: string) => Promise<string> | string;
  load_scene?: (name: string) => Promise<string> | string;
  load_project?: () => Promise<string> | string;
  project_exists?: () => Promise<string> | string;
  // ── Scene Assets (ADR-0008) ──────────────────────────────────────────────
  get_scene_asset_catalog_json?: () => Promise<string> | string;
  get_asset_document_json?: () => Promise<string> | string;
  set_asset_document_wasm?: (assetJson: string) => Promise<string> | string;
  list_scene_assets?: (roleFilter?: string | null) => Promise<string> | string;
  create_scene_asset?: (name: string, role: string) => Promise<string> | string;
  delete_scene_asset?: (assetId: string) => Promise<string> | string;
  duplicate_scene_asset?: (assetId: string) => Promise<string> | string;
  rename_scene_asset?: (
    assetId: string,
    newPath: string,
  ) => Promise<string> | string;
  open_scene_asset?: (assetId: string) => Promise<string> | string;
  /** TASK-782: read-only resource definition read-model (slot untouched). */
  scene_asset_definition_wasm?: (assetRef: string) => Promise<string> | string;
  /** TASK-771: world region regeneration bridge (JSON strings). */
  world_studio_save_manifest?: (
    assetRef: string,
    paramsJson: string,
  ) => Promise<string> | string;
  world_studio_preview_region?: (
    assetRef: string,
    candidateParamsJson: string,
    regionJson: string,
  ) => Promise<string> | string;
  world_studio_adopt_region?: (
    assetRef: string,
    candidateParamsJson: string,
    previewJson: string,
  ) => Promise<string> | string;
  close_scene_asset?: () => Promise<string> | string;
  save_scene_asset?: () => Promise<string> | string;
  list_scene_instance_layers_wasm?: (
    assetJson: string,
  ) => Promise<string> | string;
  create_scene_instance_layer_wasm?: (
    assetJson: string,
    name: string,
    kind: string,
  ) => Promise<string> | string;
  delete_scene_instance_layer_wasm?: (
    assetJson: string,
    layerId: string,
  ) => Promise<string> | string;
  place_scene_instance?: (
    assetId: string,
    translationJson?: string | null,
  ) => Promise<string> | string;
  remove_scene_instance?: (instanceId: string) => Promise<string> | string;
  replace_scene_instance_asset?: (
    instanceId: string,
    newAssetId: string,
  ) => Promise<string> | string;
  get_scene_instances?: () => Promise<string> | string;
  get_instance_components_wasm?: (
    instanceId: string,
  ) => Promise<string> | string;
  validate_overrides_wasm?: (
    instanceJson: string,
    assetJson: string,
  ) => Promise<string> | string;
  effective_values_wasm?: (
    instanceJson: string,
    assetJson: string,
  ) => Promise<string> | string;
  try_rebind_wasm?: (
    orphanedOverrideJson: string,
    assetJson: string,
  ) => Promise<string> | string;
  get_resync_reports?: () => Promise<string> | string;
  override_field_status_wasm?: (
    instanceJson: string,
  ) => Promise<string> | string;
  upsert_override_wasm?: (
    instanceId: string,
    localId: string,
    typeId: string,
    fieldPathJson: string,
    valueJson: string,
  ) => Promise<string> | string;
  revert_override_wasm?: (
    instanceId: string,
    localId: string,
    typeId: string,
    fieldPathJson: string,
  ) => Promise<string> | string;
  // ── Asset files ──────────────────────────────────────────────────────────
  list_asset_files?: () => Promise<string> | string;
  read_asset_file_bytes?: (id: string) => Promise<string> | string;
  import_asset_file?: (
    name: string,
    mimeType: string,
    bytes: Uint8Array,
  ) => Promise<string> | string;
  delete_asset_file?: (id: string) => Promise<string> | string;
  get_texture_profile?: (id: string) => Promise<string> | string;
  set_texture_profile?: (
    id: string,
    profile: string,
    derived: string,
  ) => Promise<string> | string;
  get_texture_profile_diagnostics?: () => Promise<string> | string;
  get_sprite_image_diagnostics?: () => Promise<string> | string;
  get_sprite_material_diagnostics?: () => Promise<string> | string;
  // ── Schema registry ──────────────────────────────────────────────────────
  // Real export returns a JsValue array of type ids (serde_wasm_bindgen,
  // TASK-427 characterization) — not a JSON string. Consumers narrow it.
  list_schemas?: () => Promise<unknown> | unknown;
  // TASK-810: canonical entity creation templates (JSON array).
  entity_create_templates?: () => Promise<string> | string;
  save_schema?: (typeId: string) => Promise<string> | string;
  load_schema?: (typeId: string) => Promise<string> | string;
  delete_schema?: (typeId: string) => Promise<string> | string;
  register_schema?: (json: string) => Promise<string> | string;
  unregister_schema?: (typeId: string) => Promise<string> | string;
  // Real exports return JS scalar values, not strings (generated wasm .d.ts).
  is_builtin_type?: (typeId: string) => Promise<boolean> | boolean;
  combined_registry_size?: () => Promise<number> | number;
  get_combined_schemas_json?: () => Promise<string> | string;
  create_scene_component?: (schemaJson: string) => Promise<string> | string;
  bind_scene_to_schema?: (
    typeId: string,
    sceneAssetId: string | null,
  ) => Promise<string> | string;
  list_scene_component_schemas?: () => Promise<string> | string;
  // ── Rig & Animation Studio (TASK-236/351; TASK-794 WebMCP lane) ──────────
  // Thin JSON-string exports over the shared Rust RigService in the
  // active graphic session; the WebMCP adapter executes the three
  // derived rig tools through these without touching `window`.
  get_rig_studio?: () => Promise<string> | string;
  rig_studio_set_instance_bone_rotation?: (
    instanceId: string,
    bone: string,
    rotationRad: number,
    snapRad: number,
    expectedRevision?: string | null,
    includeSnapshot?: boolean,
  ) => Promise<string> | string;
  rig_studio_edit_key?: (
    clipName: string,
    bone: string,
    keyIndex: number,
    rotationRad: number,
    expectedRevision?: string | null,
    includeSnapshot?: boolean,
  ) => Promise<string> | string;
  /** TASK-785: generate one recipe character into the active document. */
  rig_studio_instantiate_character?: (
    recipeJson: string,
    expectedRevision?: string | null,
    includeSnapshot?: boolean,
  ) => Promise<string> | string;
  // ── TASK-796 guarded graphic-session level lane (WebMCP asset.*) ─────────
  // JSON-envelope exports over the shared AssetCommand/Rust domain; the
  // WebMCP adapter executes asset.open / asset.create_tile_layer /
  // asset.paint_tile / asset.erase_tile through these.
  get_level_studio?: () => Promise<string> | string;
  level_studio_open_target?: (logicalPath: string) => Promise<string> | string;
  level_studio_create_tile_layer?: (
    assetRef: string,
    layerId: string,
    name: string,
    tilesetId: string,
    gridWidth?: number | null,
    gridHeight?: number | null,
    expectedRevision?: string | null,
    includeSnapshot?: boolean,
  ) => Promise<string> | string;
  level_studio_paint_tile?: (
    assetRef: string,
    layerId: string,
    x: number,
    y: number,
    tilesetId: string,
    localIndex: number,
    expectedRevision?: string | null,
    includeSnapshot?: boolean,
  ) => Promise<string> | string;
  level_studio_erase_tile?: (
    assetRef: string,
    layerId: string,
    x: number,
    y: number,
    expectedRevision?: string | null,
    includeSnapshot?: boolean,
  ) => Promise<string> | string;
  // ── TASK-795 guarded graphic-session animation lane (WebMCP anim.*) ─────
  // JSON-envelope exports over the shared model clip operations; the
  // WebMCP adapter executes anim.clip_list / anim.clip_upsert /
  // anim.marker_add / anim.assign through these.
  get_anim_studio?: () => Promise<string> | string;
  anim_studio_upsert_clip?: (
    clipJson: string,
    expectedSceneId?: string | null,
    expectedRevision?: string | null,
    includeSnapshot?: boolean,
  ) => Promise<string> | string;
  anim_studio_marker_add?: (
    clipName: string,
    markerName: string,
    elapsedMs: number,
    expectedSceneId?: string | null,
    expectedRevision?: string | null,
    includeSnapshot?: boolean,
  ) => Promise<string> | string;
  anim_studio_assign?: (
    entityId: string,
    clipName: string,
    autoPlay: boolean,
    expectedSceneId?: string | null,
    expectedRevision?: string | null,
    includeSnapshot?: boolean,
  ) => Promise<string> | string;
  // ── TASK-797 guarded graphic-session logic lane (WebMCP logic.*) ─────────
  // JSON-envelope exports over the shared logic domain (model apply +
  // validation registry + editor.LogicBinding projection); the WebMCP
  // adapter executes logic.open / logic.validate / logic.apply_command /
  // logic.bind through these, plus the existing async
  // open_logic_graph_asset OPFS/GUI open path.
  get_logic_studio?: () => Promise<string> | string;
  logic_studio_open_target?: (logicalPath: string) => Promise<string> | string;
  logic_studio_apply_command?: (
    logicalPath: string,
    commandJson: string,
    expectedRevision?: string | null,
    includeSnapshot?: boolean,
  ) => Promise<string> | string;
  logic_studio_validate?: (logicalPath: string) => Promise<string> | string;
  logic_studio_bind?: (
    entityId: string,
    logicalPath: string,
    expectedSceneId?: string | null,
    expectedRevision?: string | null,
    includeSnapshot?: boolean,
  ) => Promise<string> | string;
  logic_studio_tick?: (
    entityId: string,
    heldKeysJson: string,
  ) => Promise<string> | string;
  // ── Tilesets / AutoLayer ─────────────────────────────────────────────────
  list_tilesets?: () => Promise<string> | string;
  save_tileset?: (tilesetJson: string) => Promise<string> | string;
  delete_tileset?: (id: string) => Promise<string> | string;
  load_tileset?: (id: string) => Promise<string> | string;
  create_tile_layer?: (
    assetRef: string,
    layerId: string,
    name: string,
    tilesetId: string,
    gridWidth: number,
    gridHeight: number,
  ) => Promise<string> | string;
  paint_tile?: (
    assetRef: string,
    layerId: string,
    x: number,
    y: number,
    tilesetId: string,
    localIndex: number,
  ) => Promise<string> | string;
  erase_tile?: (
    assetRef: string,
    layerId: string,
    x: number,
    y: number,
  ) => Promise<string> | string;
  // Real WASM export returns a JS array via serde_wasm_bindgen (TASK-80),
  // not a JSON string — callers handle the array shape directly.
  list_scene_entities?: (
    sceneId: string,
  ) =>
    | Promise<Array<{ stable_id: string; local_id: string; name: string }>>
    | Array<{ stable_id: string; local_id: string; name: string }>;
  add_auto_rule_wasm?: (
    assetRef: string,
    layerId: string,
    ruleJson: string,
  ) => Promise<string> | string;
  update_auto_rule_wasm?: (
    assetRef: string,
    layerId: string,
    ruleIndex: number,
    ruleJson: string,
  ) => Promise<string> | string;
  remove_auto_rule_wasm?: (
    assetRef: string,
    layerId: string,
    ruleIndex: number,
  ) => Promise<string> | string;
  regenerate_auto_layer_wasm?: (
    assetRef: string,
    layerId: string,
  ) => Promise<string> | string;
  // TASK-769: read-only terrain-rule preview + revision-checked apply.
  preview_auto_layer_wasm?: (
    assetRef: string,
    layerId: string,
  ) => Promise<string> | string;
  regenerate_auto_layer_checked_wasm?: (
    assetRef: string,
    layerId: string,
    expectedSourceGeneration: number,
  ) => Promise<string> | string;
  // Real WASM export returns a JS boolean (TASK-80), not a string.
  is_auto_layer_stale_wasm?: (
    assetRef: string,
    layerId: string,
  ) => Promise<boolean> | boolean;
  // ── Logic graphs ─────────────────────────────────────────────────────────
  create_logic_graph_asset?: (
    assetId: string,
    logicalPath: string,
  ) => Promise<string> | string;
  list_logic_graph_assets?: () => Promise<string> | string;
  get_logic_graph_catalog_revision?: () => Promise<string> | string;
  get_logic_graph?: () => Promise<string> | string;
  open_logic_graph_asset?: (assetId: string) => Promise<string> | string;
  dispatch_logic_command?: (cmdJson: string) => Promise<string> | string;
  get_logic_log_state?: () => Promise<string> | string;
  undo_logic?: () => Promise<string> | string;
  redo_logic?: () => Promise<string> | string;
  get_node_descriptors?: () => Promise<string> | string;
  // ── Logic binding (PR1) ───────────────────────────────────────────────────
  bind_logic_graph_to_instance_wasm?: (
    sceneInstanceId: string,
    recipeId: string,
    fieldOverridesJs: unknown,
  ) => Promise<string> | string;
  unbind_logic_graph_from_instance_wasm?: (
    sceneInstanceId: string,
    bindingId: string,
  ) => Promise<string> | string;
  set_binding_field_override_wasm?: (
    bindingId: string,
    fieldPath: string,
    valueJs: unknown,
  ) => Promise<string> | string;
  // ── Source files (code-aware AI) ─────────────────────────────────────────
  list_source_files?: () => Promise<string> | string;
  read_source_file?: (id: string) => Promise<string> | string;
  write_source_file?: (id: string, content: string) => Promise<string> | string;
  create_source_file?: (path: string, name: string) => Promise<string> | string;
  delete_source_file?: (id: string) => Promise<string> | string;
  find_source_location?: (typeId: string) => Promise<string> | string;
  // ── Code export / BSN ────────────────────────────────────────────────────
  export_code?: (docJson: string) => Promise<string> | string;
  export_dynamic_scene_wasm?: (docJson: string) => Promise<string> | string;
  export_asset_to_bsn_wasm?: (assetId: string) => Promise<string> | string;
  import_bsn_text_to_asset_wasm?: (bsnText: string) => Promise<string> | string;
  import_bsn_asset_wasm?: (
    name: string,
    bsnText: string,
  ) => Promise<string> | string;
  // ── Validation Center ────────────────────────────────────────────────────
  get_validation_issues_wasm?: () => Promise<string> | string;
  // ── Play mode / Runtime preview ──────────────────────────────────────────
  // Real exports return void (generated wasm .d.ts); the gateway's
  // PlayModeState read therefore surfaces an explicit decode error
  // instead of a fabricated state (TASK-427 residual, no consumers).
  enter_play_mode?: () => Promise<void> | void;
  exit_play_mode?: () => Promise<void> | void;
  // TASK-788: per-tick Play inspection + bridge-queued pause/step +
  // apply-back discard (real WASM exports in editor-wasm).
  set_play_paused_wasm?: (paused: boolean) => Promise<void> | void;
  request_play_step_wasm?: () => Promise<void> | void;
  get_play_tick_inspection_wasm?: () => Promise<string> | string;
  get_runtime_deltas_wasm?: () => Promise<string> | string;
  discard_runtime_deltas_wasm?: () => Promise<string> | string;
  get_preview_metrics_wasm?: () => Promise<string> | string;
  get_preview_mapping_wasm?: () => Promise<string> | string;
  get_preview_provenance_wasm?: (stableId: string) => Promise<string> | string;
  // ── Hot reload ───────────────────────────────────────────────────────────
  hot_reload_source_wasm?: (fileId: string) => Promise<string> | string;
  hot_reload_asset_wasm?: (assetId: string) => Promise<string> | string;
  force_reload_wasm?: () => Promise<string> | string;
  // ── AI ───────────────────────────────────────────────────────────────────
  propose?: (json: string) => Promise<string> | string;
  // ── ChangeWorkbench (ADR-0039) — scene_* facade (editor-wasm scene_facade.rs) ─
  scene_submit_change_set?: (json: string) => Promise<string> | string;
  // Real export returns a JsValue array (generated wasm .d.ts: `any`).
  scene_get_pending?: () => Promise<unknown> | unknown;
  scene_approve?: (id: string) => Promise<string> | string;
  scene_approve_ops?: (
    id: string,
    indicesJson: string,
  ) => Promise<string> | string;
  scene_reject?: (id: string) => Promise<string> | string;
  // Real export returns a JsValue array (generated wasm .d.ts: `any`).
  scene_change_set_summaries?: () => Promise<unknown> | unknown;
  // Plain names engine-bridge actually assigns to window (engine-bridge.ts
  // ChangeWorkbench block). The scene_* facade names above are wasm-module
  // exports that are never copied onto window, so on the live bridge only
  // these resolve — the gateway falls back to them.
  submit_pending_change_set?: (json: string) => Promise<string> | string;
  get_pending_change_sets?: () => Promise<unknown> | unknown;
  get_pending_change_set_ops?: (id: string) => Promise<string> | string;
  approve_change_set?: (id: string) => Promise<string> | string;
  preview_pending_change_set?: (id: string) => Promise<unknown> | unknown;
  approve_selected_ops?: (
    id: string,
    indicesJson: string,
  ) => Promise<string> | string;
  reject_change_set?: (id: string) => Promise<string> | string;
  get_change_set_summaries?: () => Promise<unknown> | unknown;
  // ── Playground workspace (TASK-269 graphic lane) ─────────────────────
  playground_run_graphic?: (json: string) => Promise<string> | string;
  playground_snapshot_graphic?: () => Promise<unknown> | unknown;
  playground_generators_list?: () => Promise<unknown> | unknown;
  playground_generators_describe?: (id: string) => Promise<unknown> | unknown;
  // ── Replay bridge (TASK-369) ────────────────────────────────────
  playground_playtest_verify?: (
    replayJson: string,
    windowRadius?: number | null,
  ) => Promise<unknown> | unknown;
  playground_playtest_contrast?: (
    replayJson: string,
    windowRadius?: number | null,
  ) => Promise<unknown> | unknown;
  playground_playtest_inspect?: (
    replayJson: string,
    centerTick?: number | null,
    radius?: number | null,
  ) => Promise<unknown> | unknown;
  playground_playtest_diagnose?: (
    replayJson: string,
    entityId?: string | null,
  ) => Promise<unknown> | unknown;
  scene_playground_run?: (json: string) => Promise<string> | string;
  scene_playground_snapshot?: () => Promise<unknown> | unknown;
  // ── Composition gallery (TASK-370 read lane) ───────────────────────────
  scene_gallery_list?: (
    payloadJson: string,
    queryJson: string,
  ) => Promise<unknown> | unknown;
  scene_gallery_describe?: (
    payloadJson: string,
    entryId: string,
  ) => Promise<unknown> | unknown;
  scene_gallery_preview?: (
    payloadJson: string,
    entryId: string,
    requestJson: string,
  ) => Promise<unknown> | unknown;
  // ── Runtime causality (ADR-0052) ─────────────────────────────────────────
  get_rebuild_cause_wasm?: () => Promise<string> | string | null;
  get_logic_activation_events_wasm?: () => Promise<string> | string | null;
  // ── World Workspace (ADR-0037) ───────────────────────────────────────────
  create_world_wasm?: (name: string) => Promise<string> | string;
  save_world_wasm?: () => Promise<string> | string;
  load_world_wasm?: (name: string) => Promise<string> | string;
  list_worlds_wasm?: () => Promise<string> | string;
  delete_world_wasm?: (worldId: string) => Promise<string> | string;
  validate_world_topology_wasm?: (worldId: string) => Promise<string> | string;
  place_level_in_world_wasm?: (
    levelId: string,
    x: number,
    y: number,
  ) => Promise<string> | string;
  add_level_to_world_wasm?: (
    levelId: string,
    assetRef: string,
    x: number,
    y: number,
  ) => Promise<string> | string;
  connect_levels_wasm?: (
    from: string,
    to: string,
    direction: string,
    kind: string,
  ) => Promise<string> | string;
  remove_link_wasm?: (linkId: string) => Promise<string> | string;
  set_layout_policy_wasm?: (policyJson: string) => Promise<string> | string;
  open_level_from_world_wasm?: (levelId: string) => Promise<string> | string;
  // ── External Source Importers (ADR-0041 / v0.93) ─────────────────────────
  list_importers_wasm?: (kind?: string | null) => Promise<string> | string;
  register_importer_wasm?: (json: string) => Promise<string> | string;
  import_external_source_wasm?: (
    kind: string,
    sourceUri: string,
    bytesB64: string,
    targetResourceRef: string,
  ) => Promise<string> | string;
  reimport_external_source_wasm?: (assetId: string) => Promise<string> | string;
  get_external_source_wasm?: (assetId: string) => Promise<string> | string;
  // ── Asset command surface (ADR-0007) ─────────────────────────────────────
  dispatch_asset_command?: (cmdJson: string) => Promise<string> | string;
  get_asset_log_state?: () => Promise<string> | string;
  undo_asset?: () => Promise<string> | string;
  redo_asset?: () => Promise<string> | string;
  // ── Engine ready signal ──────────────────────────────────────────────────
  __bevyEngineStarted?: boolean;
}

function readBridge(): WindowWithBridge | null {
  if (typeof window === "undefined") return null;
  // TASK-329: the live bridge is the engine-bridge registry object,
  // reached by import -- never by reading bridge functions off `window`
  // (production exposes only the Rust `opfs_*`/`onFrameEnd` contract).
  return getEngineBridge() as unknown as WindowWithBridge;
}

/**
 * TASK-710 (R26 b12): the typed bridge-export map, derived from
 * `WindowWithBridge` above — the single source of argument/return
 * shapes for every registered binding. `BridgeArgs<K>` /
 * `BridgeAwaitedReturn<K>` / `BridgeSyncReturn<K>` infer a binding's
 * own tuple and returns; a wrong name, arity, argument type or
 * assigned return type is a compile error (proofs in
 * `bridge-call.test.ts`). `services/bridge-call.ts` re-exports these
 * so existing importers keep one path.
 */
export type BridgeCallableName = Extract<
  {
    [K in keyof WindowWithBridge]: NonNullable<WindowWithBridge[K]> extends (
      ...a: never[]
    ) => unknown
      ? K
      : never;
  }[keyof WindowWithBridge],
  keyof WindowWithBridge
>;

type BridgeFn<K extends BridgeCallableName> = NonNullable<WindowWithBridge[K]>;

/** Argument tuple inferred from the bridge binding's own signature. */
export type BridgeArgs<K extends BridgeCallableName> =
  BridgeFn<K> extends (...args: infer A) => unknown ? A : never;

/** Awaited return inferred from the bridge binding's own signature. */
export type BridgeAwaitedReturn<K extends BridgeCallableName> =
  BridgeFn<K> extends (...args: never[]) => infer R ? Awaited<R> : never;

/**
 * Synchronous return: the non-Promise arm of the binding's return
 * union. A binding typed as only returning a Promise yields `never`
 * here, so reading it synchronously is a compile error instead of a
 * Promise object silently treated as a value.
 */
export type BridgeSyncReturn<K extends BridgeCallableName> =
  BridgeFn<K> extends (...args: never[]) => infer R
    ? Exclude<R, Promise<unknown>>
    : never;

/**
 * TASK-710: typed resolution of a bridge binding by name from the
 * live gateway bridge. Returns the binding with its declared
 * signature, or `undefined` when the registry holds no callable
 * under that name (absent export — never a present-looking stub).
 * New call sites must use this (or `callBridge`/`callBridgeSync` in
 * `bridge-call.ts`), not the free-string `getBridgeFn` below.
 */
export function getBridgeFnTyped<K extends BridgeCallableName>(
  name: K,
): BridgeFn<K> | undefined {
  const fn = (getEditorGateway().bridge as Record<string, unknown> | null)?.[
    name
  ];
  return typeof fn === "function" ? (fn as BridgeFn<K>) : undefined;
}

/**
 * Resolve a bridge binding by name from the live gateway bridge.
 * Returns undefined when the binding is unavailable (callers keep their
 * existing typeof-guard/degraded behaviour). TASK-329 migration seam for
 * the components that used to index `(window as any)[name]`.
 *
 * @deprecated TASK-710: free-string access loses argument/return
 * inference. Use `getBridgeFnTyped(name)` (typed by
 * `WindowWithBridge`) or `callBridge`/`callBridgeSync` from
 * `bridge-call.ts`. Kept for the existing component callers, which
 * migrate in the following R26 slices; do not use in new code.
 */
export function getBridgeFn(
  name: string,
): ((...args: unknown[]) => unknown) | undefined {
  const fn = (getEditorGateway().bridge as Record<string, unknown> | null)?.[
    name
  ];
  return typeof fn === "function"
    ? (fn as (...args: unknown[]) => unknown)
    : undefined;
}

/**
 * TASK-336: map a thrown WASM value onto `{error, code}`. Typed
 * write/export throws are the shared `{code, message}` JSON
 * string; legacy plain-string throws keep `code` absent and the
 * raw text as `error` (identical to the pre-336 behaviour).
 * TASK-623: the parser is bridge-local (`typed-wasm-error.ts`,
 * reading the Rust `error_object()` contract) — no SDK import.
 */
function wasmThrownError(e: unknown): { error: string; code?: string } {
  const raw = e instanceof Error ? e.message : String(e);
  const typed = parseTypedWasmError(raw);
  return typed.code
    ? { error: typed.message, code: typed.code }
    : { error: typed.message };
}

/**
 * TASK-442: stable code for the capability-unavailable lane — the
 * bridge binding is absent from the live registry. This is a
 * gateway-local synthetic code (never a Rust `ErrorCode`): the
 * failure happened before any WASM export ran, so no mutation was
 * attempted and the correct consumer reaction is degradation +
 * silent reprobe, not a mutation-failure report. The human text
 * keeps the historical `"<label> export not available"` wording so
 * existing string matches keep working; branch on `code`.
 */
export const EXPORT_NOT_AVAILABLE_CODE = "export_not_available";

/**
 * True when an error result reports a missing bridge binding
 * (capability unavailable) rather than a failed operation. An
 * explicit `code` is authoritative in BOTH directions (TASK-459):
 * a non-empty code other than `EXPORT_NOT_AVAILABLE_CODE` is a
 * real rejection even when the human text happens to match the
 * historical legs (`"export not available"`, `"bridge binding ...
 * unavailable"`) — e.g. a core `invalid_input` whose message
 * quotes the legacy wording must keep its rejection lane. The
 * text fallback applies only when no explicit code is present
 * (plain `Error`s thrown by `bridge-call`, the controller's
 * catch lane).
 */
export function isExportUnavailableError(
  error: string | undefined,
  code?: string | null,
): boolean {
  if (typeof code === "string" && code.length > 0) {
    return code === EXPORT_NOT_AVAILABLE_CODE;
  }
  if (error === undefined) return false;
  return (
    error.includes("export not available") ||
    /bridge binding .* unavailable/.test(error)
  );
}

/**
 * TASK-710 (R26 b12): typed unavailable-export error for the throw
 * lanes (`callBridge`/`callBridgeSync` in `bridge-call.ts`). The
 * gateway's result lanes already distinguish indisponibilidad as
 * `{ok: false, code: EXPORT_NOT_AVAILABLE_CODE}`; this class gives
 * the throwing lanes the same machine-readable distinction, so
 * consumers branch on `code`/`isBridgeExportUnavailableError`
 * instead of matching message text. The human text keeps the
 * historical `"<name> export not available"` wording, so the text
 * lane of `isExportUnavailableError` keeps matching unchanged.
 * Thrown before any binding runs: no mutation was attempted.
 */
export class BridgeExportUnavailableError extends Error {
  readonly code: string = EXPORT_NOT_AVAILABLE_CODE;
  readonly exportName: string;

  constructor(exportName: string) {
    super(`${exportName} export not available`);
    this.name = "BridgeExportUnavailableError";
    this.exportName = exportName;
  }
}

/**
 * True when a thrown value is a typed unavailable-export error —
 * `BridgeExportUnavailableError` here, or the engine-bridge discard
 * twin (`DiscardExportUnavailableError`, same `code` + `exportName`
 * shape, kept separate to avoid an import cycle). Duck-typed on the
 * discriminant so both classes pass without coupling the modules.
 */
export function isBridgeExportUnavailableError(
  e: unknown,
): e is BridgeExportUnavailableError {
  if (e === null || typeof e !== "object") return false;
  const candidate = e as { code?: unknown; exportName?: unknown };
  return (
    candidate.code === EXPORT_NOT_AVAILABLE_CODE &&
    typeof candidate.exportName === "string"
  );
}

/**
 * TASK-427: consolidated bridge-result decoding. Legitimate wire
 * formats differ per export and are preserved — only the silent
 * fallbacks are gone:
 * - `"json"`: the export returns a JSON string. Empty or invalid
 *   JSON, or a non-string result, is an explicit decode error
 *   (never a raw string or `null` cast onto `T`).
 * - `"json-or-js"`: the export returns a JsValue — an object passes
 *   through untouched; a string must contain valid JSON.
 * - `"text"`: the export returns a plain-text string (e.g. a
 *   ChangeSet id); any string is the value, a non-string errors.
 * - `"void"`: success carries no value (the export's result shape
 *   is irrelevant); the value is `undefined`, as before.
 * `emptyAsNull` is the one declared exception: the scene snapshot
 * lane encodes "no document open" as an empty string (real core:
 * JsValue null), so the snapshot read alone maps `""` to `null`.
 * Optional `shape` guards reject parsed values of an incompatible
 * shape instead of handing them to consumers typed for another.
 */
type BridgeResultFormat = "json" | "json-or-js" | "text" | "void";

interface BridgeDecodeOptions {
  emptyAsNull?: boolean;
  shape?: (value: unknown) => boolean;
  shapeLabel?: string;
}

function describeRawResult(raw: unknown): string {
  if (raw === null) return "null";
  if (Array.isArray(raw)) return "array";
  return typeof raw;
}

function decodeBridgeResult<T>(
  raw: unknown,
  format: BridgeResultFormat,
  label: string,
  options?: BridgeDecodeOptions,
): ReadResult<T> {
  const fail = (cause: string): ReadResult<T> => ({
    ok: false,
    error: `${label}: ${cause}`,
  });
  if (format === "void") return { ok: true, value: undefined as T };
  if (format === "text") {
    if (typeof raw !== "string") {
      return fail(
        `incompatible bridge response: expected text, got ${describeRawResult(raw)}`,
      );
    }
    return { ok: true, value: raw as T };
  }
  let value: unknown;
  if (format === "json") {
    if (typeof raw !== "string") {
      return fail(
        `incompatible bridge response: expected JSON string, got ${describeRawResult(raw)}`,
      );
    }
    if (raw.length === 0) {
      return options?.emptyAsNull
        ? { ok: true, value: null as T }
        : fail("empty bridge response where JSON was expected");
    }
    try {
      value = JSON.parse(raw) as unknown;
    } catch (e) {
      return fail(
        `invalid JSON bridge response: ${e instanceof Error ? e.message : String(e)}`,
      );
    }
  } else {
    // json-or-js
    if (typeof raw !== "string") {
      value = raw;
    } else if (raw.length === 0) {
      return options?.emptyAsNull
        ? { ok: true, value: null as T }
        : fail("empty bridge response where JSON was expected");
    } else {
      try {
        value = JSON.parse(raw) as unknown;
      } catch (e) {
        return fail(
          `invalid JSON bridge response: ${e instanceof Error ? e.message : String(e)}`,
        );
      }
    }
  }
  if (options?.shape && !options.shape(value)) {
    return fail(
      `incompatible bridge response shape${options.shapeLabel ? `: expected ${options.shapeLabel}` : ""}`,
    );
  }
  return { ok: true, value: value as T };
}

/**
 * Invoke one bridge export and decode its result through the
 * consolidated core. A missing export and a thrown WASM value keep
 * the established `{ok: false, error, code}` contract.
 */
async function callBridgeExport<T>(
  label: string,
  invoke: (() => Promise<unknown> | unknown) | undefined,
  format: BridgeResultFormat = "json",
  options?: BridgeDecodeOptions,
): Promise<ReadResult<T>> {
  if (!invoke)
    return {
      ok: false,
      error: `${label} export not available`,
      code: EXPORT_NOT_AVAILABLE_CODE,
    };
  try {
    const raw = await invoke();
    return decodeBridgeResult<T>(raw, format, label, options);
  } catch (e) {
    const { error, code } = wasmThrownError(e);
    return { ok: false, error, code };
  }
}

/**
 * TASK-369 replay exports: JsValue-object results (not JSON
 * strings) and typed `{code, message}` JSON-string throws — the
 * same surface pattern as `describePlaygroundGenerator`. The
 * typed error's human message becomes `error`; success values
 * pass through untouched (envelope shapes stay the Rust core's).
 * The envelopes are objects, so a parsed scalar/array is an
 * explicit shape error rather than a pass-through.
 */
function callPlaytestExport(
  exportName: string,
  invoke: (() => Promise<unknown> | unknown) | undefined,
): Promise<ReadResult<unknown>> {
  return callBridgeExport<unknown>(exportName, invoke, "json-or-js", {
    shape: (v) => typeof v === "object" && v !== null && !Array.isArray(v),
    shapeLabel: "envelope object",
  });
}

async function callNoArg<T>(
  fn: (() => Promise<unknown> | unknown) | undefined,
  format: BridgeResultFormat = "json",
  options?: BridgeDecodeOptions,
): Promise<ReadResult<T>> {
  if (!fn)
    return {
      ok: false,
      error: "wasm export not available",
      code: EXPORT_NOT_AVAILABLE_CODE,
    };
  try {
    const raw = await fn();
    return decodeBridgeResult<T>(raw, format, "wasm bridge result", options);
  } catch (e) {
    const { error, code } = wasmThrownError(e);
    return { ok: false, error, code };
  }
}

/**
 * Approval failures arrive as a thrown receipt JSON string (explicit-
 * partial contract). Extract the human-readable cause for `error` and keep
 * the parsed receipt for callers that need applied/failed/remaining.
 * Non-receipt throws (transport errors) pass through as the raw message.
 */
function parseApproveReceiptError(e: unknown): {
  error: string;
  code?: string;
  receipt?: ApproveSelectedOpsResult;
} {
  const raw = e instanceof Error ? e.message : String(e);
  try {
    const parsed: unknown = JSON.parse(raw);
    if (
      parsed !== null &&
      typeof parsed === "object" &&
      "applied" in parsed &&
      "remaining" in parsed
    ) {
      const receipt = parsed as ApproveSelectedOpsResult;
      const code =
        typeof receipt.failed?.code === "string"
          ? receipt.failed.code
          : receipt.code;
      return {
        error: receipt.failed?.error ?? receipt.error ?? raw,
        code,
        receipt,
      };
    }
  } catch {
    // Not JSON — fall through to the raw message.
  }
  const { error, code } = wasmThrownError(e);
  return { error, code };
}

let singleton: EditorGateway | null = null;
let sharedReadyPromise: Promise<void> | null = null;

/**
 * Returns the process-wide EditorGateway instance. The gateway is
 * lazily wired the first time a caller asks for it, after which the
 * same instance is reused.
 */
export function getEditorGateway(): EditorGateway {
  if (singleton) return singleton;
  singleton = createEditorGateway();
  return singleton;
}

/** For tests: reset the cached gateway. */
export function __resetEditorGatewayForTests(): void {
  singleton = null;
  sharedReadyPromise = null;
}

interface GalleryPayloadData {
  manifests: GalleryManifest[];
  sources: Record<string, string>;
}

let galleryPayloadCache: Promise<GalleryPayloadData> | null = null;

function gallerySourceUrl(manifest: GalleryManifest): string {
  const base = `/${manifest.source.path}`;
  if (manifest.kind === "kit") return `${base}/kit.json`;
  if (manifest.kind === "generator") return `${base}/generator.json`;
  return base;
}

/**
 * Load the shipped gallery payload (TASK-370): the manifest
 * index and manifests from `/gallery/...`, plus each entry's
 * source package text from `/kits/...` or `/examples/...`
 * (dev/preview static routes in `vite.config.ts`). Manifest
 * fetch failures are hard errors (never an empty listing);
 * a failed source fetch simply omits that source, and the
 * WASM lane declares it unprobed in the entry notes. Cached
 * after the first success; a failure clears the cache so the
 * next call retries.
 */
function loadGalleryPayload(): Promise<GalleryPayloadData> {
  if (!galleryPayloadCache) {
    galleryPayloadCache = (async () => {
      try {
        const indexRes = await fetch("/gallery/index.json");
        if (!indexRes.ok) {
          throw new Error(
            `gallery index fetch failed: GET /gallery/index.json -> ${indexRes.status}`,
          );
        }
        const index = (await indexRes.json()) as { manifests?: string[] };
        const manifests: GalleryManifest[] = [];
        const sources: Record<string, string> = {};
        for (const url of index.manifests ?? []) {
          const res = await fetch(url);
          if (!res.ok) {
            throw new Error(
              `gallery manifest fetch failed: GET ${url} -> ${res.status}`,
            );
          }
          const manifest = (await res.json()) as GalleryManifest;
          manifests.push(manifest);
          try {
            const srcRes = await fetch(gallerySourceUrl(manifest));
            if (srcRes.ok) {
              sources[manifest.id] = await srcRes.text();
            }
          } catch {
            // Source omitted: the wasm lane notes it unprobed.
          }
        }
        return { manifests, sources };
      } catch (e) {
        galleryPayloadCache = null;
        throw e;
      }
    })();
  }
  return galleryPayloadCache;
}

/**
 * Surface a bridge failure's message: wasm exports throw the
 * shared `{code, message}` error object JSON (TASK-368/370);
 * anything else keeps its raw text.
 */
function bridgeErrorMessage(e: unknown): string {
  const raw = e instanceof Error ? e.message : String(e);
  try {
    const parsed: unknown = JSON.parse(raw);
    const message = (parsed as { message?: unknown })?.message;
    if (typeof message === "string" && message.length > 0) return message;
  } catch {
    // Not the typed error object — keep the raw message.
  }
  return raw;
}

/**
 * Create a gateway bound to a specific bridge. The bridge defaults to the
 * live engine-bridge registry (imported, TASK-329); tests may inject a mock
 * bridge to exercise the gateway contract without a browser engine.
 *
 * `createEditorGateway` returns a fresh instance each call; the singleton
 * accessor `getEditorGateway()` caches one instance for the app.
 */
export function createEditorGateway(bridge?: WindowWithBridge): EditorGateway {
  const resolvedBridge = bridge ?? readBridge();

  const ensureReady = (): Promise<void> => {
    // Injected bridges (tests) are considered ready immediately.
    if (bridge) return Promise.resolve();
    if (sharedReadyPromise) return sharedReadyPromise;
    const flight = waitForEditorReady();
    sharedReadyPromise = flight;
    // TASK-700: a rejected flight (e.g. readiness timeout) must not be
    // retained forever — the next attempt has to reach the engine again.
    // Invalidate only this flight: a late old rejection must not clear a
    // newer flight that has already replaced it.
    flight.then(undefined, () => {
      if (sharedReadyPromise === flight) sharedReadyPromise = null;
    });
    return flight;
  };

  const bridgeRef = (): WindowWithBridge | null => resolvedBridge;

  const readSceneSnapshot = async (): Promise<ReadResult<unknown>> => {
    await ensureReady();
    const w = bridgeRef();
    // JsValue lane: JSON string, a JS object, or null/"" for "no
    // document open" (real core returns JsValue::NULL) — the empty
    // string maps to null here and nowhere else (TASK-427).
    return callNoArg<unknown>(w?.get_scene_snapshot, "json-or-js", {
      emptyAsNull: true,
      shape: (v) =>
        v === null ||
        (typeof v === "object" && v !== null && !Array.isArray(v)),
      shapeLabel: "scene document object or null",
    });
  };

  const readSceneRevision = async (): Promise<string | null> => {
    await ensureReady();
    const w = bridgeRef();
    if (!w?.get_scene_revision) return null;
    try {
      const raw = await w.get_scene_revision();
      return typeof raw === "string" && raw.length > 0 ? raw : null;
    } catch {
      return null;
    }
  };

  /**
   * TASK-438 single-read coherent observation: ONE bridge call to
   * `get_scene_observation` returns the snapshot and its revision
   * token captured atomically by the Rust focus-slot owner, so no
   * mutation can land between the two halves of the pair (the
   * property the TASK-428 bracket buys with three calls and
   * retries). Returns `null` — the explicit "the pair cannot be
   * formed this way" signal — when the binding is absent, throws,
   * or answers a malformed envelope (non-object, revision
   * missing/empty/non-string, snapshot absent or neither null nor
   * a plain object); the caller then falls back to the legacy
   * bracket, which re-derives the verdict from the separate
   * reads and surfaces their errors. A well-formed envelope is
   * published as-is, including the legitimate no-scene pair
   * `{revision: "0:", snapshot: null}`.
   */
  const readCoherentObservation = async (): Promise<
    | { kind: "pair"; snapshot: unknown; revision: string }
    | { kind: "contended"; access: "contended" | "absent" }
    | { kind: "poisoned" }
    | null
  > => {
    await ensureReady();
    const w = bridgeRef();
    if (!w?.get_scene_observation) return null;
    let decoded: unknown;
    try {
      const raw = await w.get_scene_observation();
      decoded = typeof raw === "string" ? (JSON.parse(raw) as unknown) : raw;
    } catch {
      return null;
    }
    if (
      decoded === null ||
      typeof decoded !== "object" ||
      Array.isArray(decoded)
    ) {
      return null;
    }
    const envelope = decoded as Record<string, unknown>;
    // TASK-462: the access state is authoritative when present.
    // A non-present access means the session was NOT read — its
    // null revision/snapshot are "not read", never a publishable
    // empty scene — so it is named here and the caller must not
    // fall back to the legacy bracket (whose separate reads
    // collapse contention into that same empty pair). Envelopes
    // without an `access` field (older bridges, the Rust
    // serialization-failure signal) keep the pre-TASK-462
    // validation/fallback behavior below.
    const access = envelope.access;
    if (access === "poisoned") return { kind: "poisoned" };
    if (access === "contended" || access === "absent") {
      return { kind: "contended", access };
    }
    if (access !== undefined && access !== "present") return null;
    const revision = envelope.revision;
    if (typeof revision !== "string" || revision.length === 0) return null;
    if (!("snapshot" in envelope)) return null;
    const snapshot = envelope.snapshot;
    if (
      snapshot !== null &&
      (typeof snapshot !== "object" || Array.isArray(snapshot))
    ) {
      return null;
    }
    return { kind: "pair", snapshot, revision };
  };

  // TASK-509: one attributed history operation. The attributed
  // export's envelope is the whole result (snapshot + revision +
  // log captured by the core in the operation's own gesture);
  // the legacy lane credits only the snapshot the legacy call
  // itself returned and leaves revision/log explicitly unknown.
  // No path re-reads scene state after the operation ran.
  const runHistoryOperation = async (
    op: UndoRedoOpName,
  ): Promise<UndoRedoResult> => {
    await ensureReady();
    const w = bridgeRef();
    const fail = (
      error: string,
      code: string,
      applied = false,
      extra?: Pick<
        UndoRedoResult & { ok: false },
        "snapshot" | "revision" | "log"
      >,
    ): UndoRedoResult => ({ ok: false, op, error, code, applied, ...extra });
    const attributed = op === "undo" ? w?.undo_operation : w?.redo_operation;
    if (attributed) {
      try {
        const raw = await attributed();
        const decoded = decodeBridgeResult<unknown>(
          raw,
          "json",
          `${op}_operation`,
        );
        if (!decoded.ok) {
          return fail(decoded.error, MALFORMED_UNDO_RESULT_CODE);
        }
        const shape = validateUndoRedoEnvelopeShape(decoded.value, op);
        if (!shape.ok) {
          return fail(
            `malformed ${op} operation result: ${shape.cause}`,
            shape.code,
          );
        }
        const envelope = decoded.value as Record<string, unknown>;
        if (envelope.outcome === "applied") {
          return {
            ok: true,
            op,
            snapshot: envelope.snapshot,
            revision: envelope.revision as string,
            log: envelope.log as UndoRedoLogState,
          };
        }
        return fail(
          envelope.message as string,
          envelope.code as string,
          envelope.applied as boolean,
          envelope.snapshot !== undefined
            ? {
                snapshot: envelope.snapshot,
                revision: envelope.revision as string,
                log: envelope.log as UndoRedoLogState,
              }
            : undefined,
        );
      } catch (e) {
        const { error, code } = wasmThrownError(e);
        if (code) return fail(error, code);
        const classified = classifyLegacyUndoFailure(error, op);
        return fail(error, classified.code, classified.applied);
      }
    }
    const legacy = op === "undo" ? w?.undo : w?.redo;
    if (!legacy) {
      return fail(`${op} export not available`, EXPORT_NOT_AVAILABLE_CODE);
    }
    try {
      const raw = await legacy();
      const decoded = decodeBridgeResult<unknown>(raw, "json", op);
      if (!decoded.ok) {
        return fail(decoded.error, MALFORMED_UNDO_RESULT_CODE);
      }
      // The legacy call's OWN returned snapshot, with revision/log
      // explicitly unknown — never a token read back afterwards,
      // which could credit an interleaved foreign mutation.
      return {
        ok: true,
        op,
        snapshot: decoded.value,
        revision: null,
        log: null,
      };
    } catch (e) {
      const { error, code } = wasmThrownError(e);
      if (code) return fail(error, code);
      const classified = classifyLegacyUndoFailure(error, op);
      return fail(error, classified.code, classified.applied);
    }
  };

  return {
    isReady: () => {
      const w = bridgeRef();
      return Boolean(w?.__bevyEngineStarted);
    },
    whenReady: ensureReady,
    getSceneSnapshot: readSceneSnapshot,
    getSceneRevision: readSceneRevision,
    getDocumentRevision: async () => {
      await ensureReady();
      const w = bridgeRef();
      if (!w?.get_document_revision) return null;
      try {
        const raw = await w.get_document_revision();
        return typeof raw === "string" && raw.length > 0 ? raw : null;
      } catch {
        return null;
      }
    },
    observeSceneSnapshot: async (
      maxAttempts = 3,
    ): Promise<SceneObservation> => {
      // TASK-438 happy path: ONE Rust read yields the coherent
      // pair — no bracket, no retries, regardless of how fast the
      // scene is moving on the other side of the call. Only when
      // the pair cannot be formed this way (binding absent or
      // malformed envelope) does the explicit legacy fallback run.
      const coherent = await readCoherentObservation();
      if (coherent !== null) {
        if (coherent.kind === "contended") {
          // TASK-462: nothing was read. Return at once — the
          // legacy bracket below would re-read through the
          // collapsing separate reads and could publish an empty
          // pair as if it were the scene state.
          return { status: "contended", access: coherent.access };
        }
        if (coherent.kind === "poisoned") {
          // TASK-462: persistent failure, named as such — never
          // degraded into an empty scene or the legacy bracket.
          return {
            status: "error",
            error:
              "editor session lock poisoned — scene observation unavailable (last known document retained)",
            code: SESSION_POISONED_CODE,
          };
        }
        return {
          status: "ok",
          snapshot: coherent.snapshot,
          revision: coherent.revision,
        };
      }
      const attempts = Math.max(1, Math.floor(maxAttempts));
      for (let attempt = 0; attempt < attempts; attempt++) {
        const revBefore = await readSceneRevision();
        const snap = await readSceneSnapshot();
        if (!snap.ok) {
          return { status: "error", error: snap.error, code: snap.code };
        }
        const revAfter = await readSceneRevision();
        if (revBefore === null && revAfter === null) {
          // Revision binding unavailable: the snapshot is real
          // state, explicitly unattributed (legacy degrade —
          // callers refetch unconditionally while this lasts).
          return { status: "ok", snapshot: snap.value, revision: null };
        }
        if (revBefore !== null && revAfter === revBefore) {
          // Stable bracket: no mutation landed during the read, so
          // the snapshot belongs to exactly this revision.
          return { status: "ok", snapshot: snap.value, revision: revBefore };
        }
        // The scene moved mid-observation (or the binding came
        // alive between reads): this snapshot may belong to either
        // side of the bracket — discard it and retry. After the
        // last attempt the caller keeps its previous coherent pair.
      }
      return { status: "unstable", attempts };
    },
    dispatchCommand: async (envelope: unknown) => {
      await ensureReady();
      const w = bridgeRef();
      if (!w?.dispatch_command) {
        // TASK-442: capability unavailable, not a failed mutation —
        // no command reached the core. `code` carries the lane;
        // the text keeps the historical wording.
        return {
          error: "wasm export not available",
          code: EXPORT_NOT_AVAILABLE_CODE,
        };
      }
      try {
        const rawResult = w.dispatch_command(JSON.stringify(envelope));
        const isAsync = rawResult instanceof Promise;
        const result = isAsync ? await rawResult : rawResult;
        const decoded = decodeBridgeResult<DispatchResult>(
          result,
          "json",
          "dispatch_command",
        );
        if (!decoded.ok) {
          return { error: `non-JSON dispatch result: ${String(result)}` };
        }
        // TASK-508: the decoded JSON is not trusted by shape alone.
        // A malformed success payload (`{}`, `null`, a bare string,
        // a snapshot-less or incoherent result) becomes an explicit
        // typed error here, at the frontier, instead of flowing to
        // callers as an apparent success with invented fields.
        const shape = validateDispatchResultShape(decoded.value);
        if (!shape.ok) {
          return {
            error: `malformed dispatch result: ${shape.cause}`,
            code: shape.code,
          };
        }
        // Capture the post-dispatch revision as part of the SAME
        // observation as the embedded snapshot (TASK-428). The
        // real WASM bridge is synchronous, so reading the token
        // right here — same turn, no intervening await — cannot be
        // interleaved by another mutation: the snapshot returned
        // by Rust for this dispatch is the document at exactly
        // this revision. An async bridge can interleave a foreign
        // mutation between the dispatch resolution and any later
        // read, so its revision stays explicitly unknown (`null`)
        // instead of guessed.
        let revision: string | null = null;
        if (!isAsync && w.get_scene_revision) {
          try {
            const rawRevision = w.get_scene_revision();
            revision =
              typeof rawRevision === "string" && rawRevision.length > 0
                ? rawRevision
                : null;
          } catch {
            revision = null;
          }
        }
        return { ...decoded.value, revision };
      } catch (e) {
        // TASK-442: a thrown dispatch is a failed mutation. Parse
        // the TASK-336 typed envelope when present so the cause
        // keeps its stable `code`; legacy plain throws keep their
        // raw text verbatim (wasmThrownError passthrough).
        const { error, code } = wasmThrownError(e);
        return code ? { error, code } : { error };
      }
    },
    // TASK-509: attributed history operations (see runHistoryOperation).
    undoScene: async () => runHistoryOperation("undo"),
    redoScene: async () => runHistoryOperation("redo"),
    loadScene: async (json: string) => {
      await ensureReady();
      const w = bridgeRef();
      // The core export returns unit — success carries no value.
      return callNoArg<unknown>(
        w?.load_scene_json ? () => w.load_scene_json!(json) : undefined,
        "void",
      );
    },
    // TASK-505: typed custody surface over the TASK-490 exports.
    // Wire shapes (Rust JSON strings):
    //   status:  { custody: "clear" } |
    //            { custody: "pending", origin_path, scene_id, revision }
    //   restore: { custody: "restored" | "clear" } (throws when refused)
    // Unknown/malformed answers are explicit errors, never a
    // fabricated clear — a consumer must never conclude "no custody
    // pending" from an answer it could not read.
    getPendingCustodyStatus: async () => {
      await ensureReady();
      const w = bridgeRef();
      const result = await callNoArg<unknown>(w?.get_pending_custody_status);
      if (!result.ok) return result as ReadResult<CustodyStatus>;
      const raw = result.value;
      if (raw === null || typeof raw !== "object" || Array.isArray(raw)) {
        return {
          ok: false,
          error:
            "get_pending_custody_status: incompatible custody status shape",
        };
      }
      const envelope = raw as Record<string, unknown>;
      if (envelope.custody === "clear") {
        return { ok: true, value: { status: "clear" } };
      }
      if (envelope.custody !== "pending") {
        return {
          ok: false,
          error:
            "get_pending_custody_status: incompatible custody status shape",
        };
      }
      const originPath =
        typeof envelope.origin_path === "string" ? envelope.origin_path : null;
      if (
        envelope.origin_path !== null &&
        envelope.origin_path !== undefined &&
        originPath === null
      ) {
        return {
          ok: false,
          error:
            "get_pending_custody_status: incompatible custody status shape",
        };
      }
      const sceneId =
        typeof envelope.scene_id === "string" ? envelope.scene_id : null;
      if (
        envelope.scene_id !== null &&
        envelope.scene_id !== undefined &&
        sceneId === null
      ) {
        return {
          ok: false,
          error:
            "get_pending_custody_status: incompatible custody status shape",
        };
      }
      const revision = envelope.revision;
      if (
        typeof revision !== "number" ||
        !Number.isFinite(revision) ||
        revision < 0
      ) {
        return {
          ok: false,
          error:
            "get_pending_custody_status: incompatible custody status shape",
        };
      }
      return {
        ok: true,
        value: { status: "pending", originPath, sceneId, revision },
      };
    },
    restorePendingCustody: async (): Promise<RestoreCustodyResult> => {
      await ensureReady();
      const w = bridgeRef();
      if (!w?.restore_pending_detached_focus) {
        return {
          custody: "failed",
          error: "restore_pending_detached_focus export not available",
          code: EXPORT_NOT_AVAILABLE_CODE,
        };
      }
      try {
        const raw = await w.restore_pending_detached_focus();
        const decoded = decodeBridgeResult<{ custody?: unknown }>(
          raw,
          "json",
          "restore_pending_detached_focus",
        );
        if (!decoded.ok) {
          return {
            custody: "failed",
            error: decoded.error,
            code: decoded.code,
          };
        }
        const custody = decoded.value?.custody;
        if (custody === "restored" || custody === "clear") {
          return { custody };
        }
        return {
          custody: "failed",
          error:
            "restore_pending_detached_focus: incompatible custody outcome shape",
        };
      } catch (e) {
        // Refused landing (StillPending): custody is RETAINED in the
        // core; the error names it. Retry the restore later — never
        // repeat the operation that produced the custodied focus.
        const { error, code } = wasmThrownError(e);
        return { custody: "failed", error, code };
      }
    },
    getSceneAssetCatalog: async () => {
      await ensureReady();
      const w = bridgeRef();
      const result = await callNoArg<unknown>(w?.get_scene_asset_catalog_json);
      if (!result.ok) return result as ReadResult<SceneAssetCatalogSnapshot>;
      // Backend returns a plain array of entries; normalize to the
      // documented { entries, warnings } shape (Wave D1). Anything
      // else is an explicit error, never a silently empty catalog.
      const raw = result.value;
      if (Array.isArray(raw)) {
        return {
          ok: true,
          value: {
            entries: raw as SceneAssetCatalogSnapshot["entries"],
            warnings: [],
          } as SceneAssetCatalogSnapshot,
        };
      }
      if (raw !== null && typeof raw === "object") {
        const entries = (raw as SceneAssetCatalogSnapshot).entries;
        if (Array.isArray(entries)) {
          return {
            ok: true,
            value: { entries, warnings: [] } as SceneAssetCatalogSnapshot,
          };
        }
      }
      return {
        ok: false,
        error:
          "get_scene_asset_catalog_json: incompatible bridge response shape: expected entry array or {entries} object",
      };
    },
    getSceneAssetDocumentJson: async () => {
      await ensureReady();
      const w = bridgeRef();
      return callNoArg<string | null>(w?.get_asset_document_json);
    },
    enterPlayMode: async () => {
      await ensureReady();
      const w = bridgeRef();
      return callNoArg<PlayModeState>(w?.enter_play_mode);
    },
    exitPlayMode: async () => {
      await ensureReady();
      const w = bridgeRef();
      return callNoArg<PlayModeState>(w?.exit_play_mode);
    },
    propose: async (args) => {
      await ensureReady();
      const w = bridgeRef();
      // JSON lane: a non-JSON result is an explicit decode error,
      // never the raw string handed back as the proposal value.
      return callBridgeExport<unknown>(
        "propose",
        w?.propose ? () => w.propose!(JSON.stringify(args)) : undefined,
        "json",
      );
    },
    // ─── Change Workbench (ADR-0039) — via scene_* facade (D4.3) ────────────
    submitPendingChangeSet: async (cs) => {
      await ensureReady();
      const w = bridgeRef();
      const submit = w?.scene_submit_change_set ?? w?.submit_pending_change_set;
      // Text lane: the core returns the plain ChangeSet id string.
      return callBridgeExport<string>(
        "submit_pending_change_set",
        submit ? () => submit(JSON.stringify(cs)) : undefined,
        "text",
      );
    },
    getPendingChangeSets: async () => {
      await ensureReady();
      const w = bridgeRef();
      // Real export returns a JsValue array (generated wasm .d.ts:
      // `any`), not a JSON string — json-or-js lane (TASK-427,
      // witness-verified regression when treated as strict JSON).
      return callNoArg<PendingChangeSetSummary[]>(
        w?.scene_get_pending ?? w?.get_pending_change_sets,
        "json-or-js",
        { shape: (v) => Array.isArray(v), shapeLabel: "pending summary array" },
      );
    },
    previewChangeSet: async (id) => {
      await ensureReady();
      const w = bridgeRef();
      // TASK-786: the WASM export returns a JsValue receipt object
      // (json-or-js lane, shape-guarded). Typed preview failures
      // (revision_conflict on an expired proposal, invalid op, …)
      // surface verbatim — never an empty preview dressed as success.
      return callBridgeExport<ChangeSetPreviewReceipt>(
        "preview_pending_change_set",
        w?.preview_pending_change_set
          ? () => w.preview_pending_change_set!(id)
          : undefined,
        "json-or-js",
        {
          shape: (v) =>
            typeof v === "object" &&
            v !== null &&
            typeof (v as { change_id?: unknown }).change_id === "string" &&
            typeof (v as { diff?: unknown }).diff === "object" &&
            (v as { diff?: unknown }).diff !== null,
          shapeLabel: "preview receipt object with change_id and diff",
        },
      );
    },
    approveChangeSet: async (id) => {
      await ensureReady();
      const w = bridgeRef();
      const approve = w?.scene_approve ?? w?.approve_change_set;
      if (!approve) {
        return { ok: false, error: "approve_change_set export not available" };
      }
      try {
        await approve(id);
        return { ok: true, value: undefined };
      } catch (e) {
        const { error, code, receipt } = parseApproveReceiptError(e);
        return { ok: false, error, code, receipt };
      }
    },
    approveSelectedOps: async (id, indices) => {
      await ensureReady();
      const w = bridgeRef();
      const approveOps = w?.scene_approve_ops ?? w?.approve_selected_ops;
      if (!approveOps) {
        return {
          ok: false,
          error: "approve_selected_ops export not available",
        };
      }
      try {
        const result = await approveOps(id, JSON.stringify(indices));
        // JSON lane with receipt shape: a non-JSON or shape-breaking
        // result is an explicit error, never the raw string as value.
        return decodeBridgeResult<ApproveSelectedOpsResult>(
          result,
          "json",
          "approve_selected_ops",
          {
            shape: (v) =>
              typeof v === "object" &&
              v !== null &&
              typeof (v as { applied?: unknown }).applied === "number",
            shapeLabel: "approval receipt object with numeric applied",
          },
        );
      } catch (e) {
        const { error, code, receipt } = parseApproveReceiptError(e);
        return { ok: false, error, code, receipt };
      }
    },
    rejectChangeSet: async (id) => {
      await ensureReady();
      const w = bridgeRef();
      const reject = w?.scene_reject ?? w?.reject_change_set;
      if (!reject) {
        return { ok: false, error: "reject_change_set export not available" };
      }
      try {
        await reject(id);
        return { ok: true, value: undefined };
      } catch (e) {
        const { error, code } = wasmThrownError(e);
        return { ok: false, error, code };
      }
    },
    getChangeSetSummaries: async () => {
      await ensureReady();
      const w = bridgeRef();
      // Real export returns a JsValue array (generated wasm .d.ts:
      // `any`), not a JSON string — json-or-js lane (TASK-427).
      return callNoArg<ChangeSetSummary[]>(
        w?.scene_change_set_summaries ?? w?.get_change_set_summaries,
        "json-or-js",
        {
          shape: (v) => Array.isArray(v),
          shapeLabel: "change-set summary array",
        },
      );
    },
    // ─── Playground workspace (TASK-269 graphic lane) ───────────────────
    // TASK-427 migrated representative flow (TASK-269/368/369 lane):
    // run rides the JSON-string lane; snapshot/generators/replay ride
    // the JsValue lane. Both decode through `callBridgeExport` with
    // shape guards — invalid JSON or an incompatible shape is an
    // explicit `{ok: false}` error. Typed `{code, message}` throws
    // surface via `wasmThrownError` (message + code, as before).
    runPlaygroundFlow: async (flow) => {
      await ensureReady();
      const w = bridgeRef();
      const run = w?.playground_run_graphic ?? w?.scene_playground_run;
      return callBridgeExport<PlaygroundReport>(
        "playground_run_graphic",
        run ? () => run(JSON.stringify(flow)) : undefined,
        "json",
        {
          shape: (v) =>
            typeof v === "object" &&
            v !== null &&
            typeof (v as { flow_id?: unknown }).flow_id === "string",
          shapeLabel: "playground report object with string flow_id",
        },
      );
    },
    getPlaygroundSnapshot: async () => {
      await ensureReady();
      const w = bridgeRef();
      const read =
        w?.playground_snapshot_graphic ?? w?.scene_playground_snapshot;
      return callBridgeExport<PlaygroundSnapshotGraphic>(
        "playground_snapshot_graphic",
        read ? () => read() : undefined,
        "json-or-js",
        {
          shape: (v) =>
            typeof v === "object" &&
            v !== null &&
            Array.isArray((v as { pending_changes?: unknown }).pending_changes),
          shapeLabel: "playground snapshot object with pending_changes array",
        },
      );
    },
    // ─── Generator discovery (TASK-368 graphic seam) ──────────────────
    listPlaygroundGenerators: async () => {
      await ensureReady();
      const w = bridgeRef();
      // The bridge returns a JsValue (not a JSON string); a string
      // result must still carry valid JSON (json-or-js lane).
      return callBridgeExport<GeneratorSummary[]>(
        "playground_generators_list",
        w?.playground_generators_list
          ? () => w.playground_generators_list!()
          : undefined,
        "json-or-js",
        {
          shape: (v) => Array.isArray(v),
          shapeLabel: "generator summary array",
        },
      );
    },
    describePlaygroundGenerator: async (id) => {
      await ensureReady();
      const w = bridgeRef();
      const describe = w?.playground_generators_describe;
      return callBridgeExport<GeneratorDescription>(
        "playground_generators_describe",
        describe ? () => describe(id) : undefined,
        "json-or-js",
        {
          shape: (v) =>
            typeof v === "object" &&
            v !== null &&
            typeof (v as { id?: unknown }).id === "string",
          shapeLabel: "generator description object with string id",
        },
      );
    },
    // ─── Replay bridge (TASK-369) ───────────────────────────────────
    verifyPlaygroundReplay: async (replayJson, windowRadius) => {
      await ensureReady();
      const w = bridgeRef();
      const verify = w?.playground_playtest_verify;
      return callPlaytestExport(
        "playground_playtest_verify",
        verify ? () => verify(replayJson, windowRadius ?? null) : undefined,
      );
    },
    contrastPlaygroundReplay: async (replayJson, windowRadius) => {
      await ensureReady();
      const w = bridgeRef();
      const contrast = w?.playground_playtest_contrast;
      return callPlaytestExport(
        "playground_playtest_contrast",
        contrast ? () => contrast(replayJson, windowRadius ?? null) : undefined,
      );
    },
    inspectPlaygroundReplay: async (replayJson, centerTick, radius) => {
      await ensureReady();
      const w = bridgeRef();
      const inspect = w?.playground_playtest_inspect;
      return callPlaytestExport(
        "playground_playtest_inspect",
        inspect
          ? () => inspect(replayJson, centerTick ?? null, radius ?? null)
          : undefined,
      );
    },
    diagnosePlaygroundReplay: async (replayJson, entityId) => {
      await ensureReady();
      const w = bridgeRef();
      const diagnose = w?.playground_playtest_diagnose;
      return callPlaytestExport(
        "playground_playtest_diagnose",
        diagnose ? () => diagnose(replayJson, entityId ?? null) : undefined,
      );
    },
    // ─── Composition gallery (TASK-370 read lane) ─────────────────────
    listGallery: async (query) => {
      await ensureReady();
      const w = bridgeRef();
      const list = w?.scene_gallery_list;
      if (!list) {
        return { ok: false, error: "scene_gallery_list export not available" };
      }
      let payload: GalleryPayloadData;
      try {
        payload = await loadGalleryPayload();
      } catch (e) {
        return { ok: false, error: bridgeErrorMessage(e) };
      }
      return callBridgeExport<GalleryListResult>(
        "scene_gallery_list",
        () => list(JSON.stringify(payload), JSON.stringify(query ?? {})),
        "json-or-js",
        {
          shape: (v) =>
            typeof v === "object" &&
            v !== null &&
            Array.isArray((v as { entries?: unknown }).entries),
          shapeLabel: "gallery list object with entries array",
        },
      );
    },
    describeGallery: async (id) => {
      await ensureReady();
      const w = bridgeRef();
      const describe = w?.scene_gallery_describe;
      if (!describe) {
        return {
          ok: false,
          error: "scene_gallery_describe export not available",
        };
      }
      let payload: GalleryPayloadData;
      try {
        payload = await loadGalleryPayload();
      } catch (e) {
        return { ok: false, error: bridgeErrorMessage(e) };
      }
      return callBridgeExport<GalleryEntry>(
        "scene_gallery_describe",
        () => describe(JSON.stringify(payload), id),
        "json-or-js",
        {
          shape: (v) =>
            typeof v === "object" &&
            v !== null &&
            typeof (v as { manifest?: unknown }).manifest === "object" &&
            (v as { manifest?: unknown }).manifest !== null,
          shapeLabel: "gallery entry object with manifest object",
        },
      );
    },
    previewGallery: async (id, request) => {
      await ensureReady();
      const w = bridgeRef();
      const preview = w?.scene_gallery_preview;
      if (!preview) {
        return {
          ok: false,
          error: "scene_gallery_preview export not available",
        };
      }
      let payload: GalleryPayloadData;
      try {
        payload = await loadGalleryPayload();
      } catch (e) {
        return { ok: false, error: bridgeErrorMessage(e) };
      }
      return callBridgeExport<GalleryPreview>(
        "scene_gallery_preview",
        () =>
          preview(JSON.stringify(payload), id, JSON.stringify(request ?? {})),
        "json-or-js",
        {
          shape: (v) =>
            typeof v === "object" &&
            v !== null &&
            typeof (v as { entry_id?: unknown }).entry_id === "string",
          shapeLabel: "gallery preview object with string entry_id",
        },
      );
    },
    // TASK-375: propose (never apply) an example-scene instantiation
    // as a one-op pending ChangeSet through the existing submit lane.
    proposeGalleryInstantiate: async (id) => {
      await ensureReady();
      const w = bridgeRef();
      const submit = w?.scene_submit_change_set ?? w?.submit_pending_change_set;
      if (!submit) {
        return {
          ok: false,
          error: "scene_submit_change_set export not available",
        };
      }
      try {
        const payload = await loadGalleryPayload();
        const manifest = payload.manifests.find((m) => m.id === id);
        if (!manifest) {
          return { ok: false, error: `gallery entry '${id}' not found` };
        }
        if (manifest.kind !== "example_scene") {
          return {
            ok: false,
            error:
              `gallery entry '${id}' is a ${manifest.kind} entry; only ` +
              "example_scene entries instantiate via ChangeSet (kit/generator " +
              "C09 registry installs stay on the native path)",
          };
        }
        const targetPath = manifest.default_target_path;
        if (!targetPath) {
          return {
            ok: false,
            error: `gallery entry '${id}' declares no default target path`,
          };
        }
        const sourceText = payload.sources[id];
        if (!sourceText) {
          return {
            ok: false,
            error: `gallery source scene for '${id}' was not loaded`,
          };
        }
        let document: unknown;
        try {
          document = JSON.parse(sourceText);
        } catch {
          return {
            ok: false,
            error: `gallery source scene for '${id}' is not valid JSON`,
          };
        }
        // Stamp the observed revision when the bridge offers one
        // (the transactional CAS guard; the legacy Workbench lane
        // also accepts unguarded proposals).
        let baseRevision: string | undefined;
        try {
          const raw = w?.get_scene_revision
            ? await w.get_scene_revision()
            : null;
          if (typeof raw === "string" && raw.length > 0) {
            baseRevision = raw;
          }
        } catch {
          baseRevision = undefined;
        }
        const now = Date.now();
        const cs = {
          id: `gallery-instantiate-${id}-${now}`,
          origin: "Human",
          actor: "user",
          rationale: `Instantiate gallery entry ${id} to ${targetPath}`,
          ops: [
            {
              type: "CreateGallerySceneFile",
              entry_id: id,
              target_path: targetPath,
              document,
            },
          ],
          submitted_at_ms: now,
          ...(baseRevision ? { base_revision: baseRevision } : {}),
        };
        const result = await submit(JSON.stringify(cs));
        // Text lane: the plain ChangeSet id string is the value.
        return decodeBridgeResult<string>(
          result,
          "text",
          "scene_submit_change_set",
        );
      } catch (e) {
        return { ok: false, error: bridgeErrorMessage(e) };
      }
    },
    // TASK-785: generate one recipe character through the rig
    // bridge. The CAS token is the revision observed from
    // `get_rig_studio` in this call (`""` = expect no rig yet);
    // a conflict surfaces as the bridge's typed error, never a
    // silent overwrite.
    instantiateCharacterRecipe: async (recipe) => {
      await ensureReady();
      const w = bridgeRef();
      const instantiate = w?.rig_studio_instantiate_character;
      if (!instantiate) {
        return {
          ok: false,
          error: "rig_studio_instantiate_character export not available",
        };
      }
      let expectedRevision: string | null = null;
      try {
        if (w?.get_rig_studio) {
          const rawObserved = await w.get_rig_studio();
          const observed =
            typeof rawObserved === "string"
              ? JSON.parse(rawObserved)
              : rawObserved;
          if (observed && observed.ok) {
            expectedRevision =
              typeof observed.revision === "string" ? observed.revision : "";
          }
        }
      } catch {
        expectedRevision = null;
      }
      try {
        const raw = await instantiate(
          JSON.stringify(recipe),
          expectedRevision,
          true,
        );
        const parsed = typeof raw === "string" ? JSON.parse(raw) : raw;
        const message =
          parsed?.error?.message ??
          (typeof parsed?.error === "string" ? parsed.error : undefined);
        if (!parsed?.ok || !parsed?.state) {
          return {
            ok: false,
            error: message ?? "character generation failed",
          };
        }
        const state = parsed.state as {
          selected_instance?: string | null;
          instances?: Array<{
            id: string;
            definition_id: string;
            character_origin?: CharacterOriginData | null;
          }>;
        };
        const selected =
          state.instances?.find((i) => i.id === state.selected_instance) ??
          state.instances?.[state.instances.length - 1];
        if (!selected?.character_origin) {
          return {
            ok: false,
            error: "character generation returned no origin-stamped instance",
          };
        }
        return {
          ok: true,
          value: {
            instance_id: selected.id,
            definition_id: selected.definition_id,
            origin: selected.character_origin,
            revision:
              typeof parsed.revision === "string" ? parsed.revision : null,
          },
        };
      } catch (e) {
        return { ok: false, error: bridgeErrorMessage(e) };
      }
    },
    // ─── World Workspace (ADR-0037) ─────────────────────────────────────────
    saveWorldManifest: async (assetRef, params) => {
      await ensureReady();
      const w = bridgeRef();
      if (!w?.world_studio_save_manifest) {
        return { ok: false, error: "world_studio_save_manifest not available" };
      }
      try {
        const payload: Record<string, unknown> = { ...params };
        if (payload.seed == null) delete payload.seed;
        const result = await w.world_studio_save_manifest(
          assetRef,
          JSON.stringify(payload),
        );
        return decodeBridgeResult<unknown>(
          result,
          "json",
          "world_studio_save_manifest",
        );
      } catch (e) {
        return {
          ok: false,
          error: e instanceof Error ? e.message : String(e),
        };
      }
    },
    previewWorldRegion: async (assetRef, candidate, region) => {
      await ensureReady();
      const w = bridgeRef();
      if (!w?.world_studio_preview_region) {
        return {
          ok: false,
          error: "world_studio_preview_region not available",
        };
      }
      try {
        const payload: Record<string, unknown> = { ...candidate };
        if (payload.seed == null) delete payload.seed;
        const result = await w.world_studio_preview_region(
          assetRef,
          JSON.stringify(payload),
          JSON.stringify(region),
        );
        return decodeBridgeResult<WorldRegionPreview>(
          result,
          "json",
          "world_studio_preview_region",
          {
            shape: (v) =>
              typeof v === "object" &&
              v !== null &&
              typeof (v as { candidate_hash?: unknown }).candidate_hash ===
                "string" &&
              typeof (v as { review_hash?: unknown }).review_hash === "string",
            shapeLabel: "world regeneration preview",
          },
        );
      } catch (e) {
        return {
          ok: false,
          error: e instanceof Error ? e.message : String(e),
        };
      }
    },
    adoptWorldRegion: async (assetRef, candidate, previewJson) => {
      await ensureReady();
      const w = bridgeRef();
      if (!w?.world_studio_adopt_region) {
        return { ok: false, error: "world_studio_adopt_region not available" };
      }
      try {
        const payload: Record<string, unknown> = { ...candidate };
        if (payload.seed == null) delete payload.seed;
        const result = await w.world_studio_adopt_region(
          assetRef,
          JSON.stringify(payload),
          previewJson ?? "",
        );
        return decodeBridgeResult<WorldAdoptResult>(
          result,
          "json",
          "world_studio_adopt_region",
          {
            shape: (v) =>
              typeof v === "object" &&
              v !== null &&
              typeof (v as { world_hash?: unknown }).world_hash === "string",
            shapeLabel: "world adoption result",
          },
        );
      } catch (e) {
        return {
          ok: false,
          error: e instanceof Error ? e.message : String(e),
        };
      }
    },
    world: {
      createWorld: async (name) => {
        await ensureReady();
        const w = bridgeRef();
        if (!w?.create_world_wasm) {
          return { ok: false, error: "create_world_wasm not available" };
        }
        try {
          const result = await w.create_world_wasm(name);
          return decodeBridgeResult<WorldSummary>(
            result,
            "json",
            "create_world_wasm",
          );
        } catch (e) {
          return {
            ok: false,
            error: e instanceof Error ? e.message : String(e),
          };
        }
      },
      saveWorld: async () => {
        await ensureReady();
        const w = bridgeRef();
        if (!w?.save_world_wasm) {
          return { ok: false, error: "save_world_wasm not available" };
        }
        try {
          const result = await w.save_world_wasm();
          return decodeBridgeResult<WorldSummary>(
            result,
            "json",
            "save_world_wasm",
          );
        } catch (e) {
          return {
            ok: false,
            error: e instanceof Error ? e.message : String(e),
          };
        }
      },
      loadWorld: async (name) => {
        await ensureReady();
        const w = bridgeRef();
        if (!w?.load_world_wasm) {
          return { ok: false, error: "load_world_wasm not available" };
        }
        try {
          const result = await w.load_world_wasm(name);
          return decodeBridgeResult<WorldSummary>(
            result,
            "json",
            "load_world_wasm",
          );
        } catch (e) {
          return {
            ok: false,
            error: e instanceof Error ? e.message : String(e),
          };
        }
      },
      listWorlds: async () => {
        await ensureReady();
        const w = bridgeRef();
        return callNoArg<WorldCatalogEntry[]>(w?.list_worlds_wasm);
      },
      deleteWorld: async (worldId) => {
        await ensureReady();
        const w = bridgeRef();
        if (!w?.delete_world_wasm) {
          return { ok: false, error: "delete_world_wasm not available" };
        }
        try {
          await w.delete_world_wasm(worldId);
          return { ok: true, value: undefined };
        } catch (e) {
          return {
            ok: false,
            error: e instanceof Error ? e.message : String(e),
          };
        }
      },
      validateTopology: async (worldId) => {
        await ensureReady();
        const w = bridgeRef();
        if (!w?.validate_world_topology_wasm) {
          return {
            ok: false,
            error: "validate_world_topology_wasm not available",
          };
        }
        try {
          const result = await w.validate_world_topology_wasm(worldId);
          const decoded = decodeBridgeResult<TopologyIssue[]>(
            result,
            "json",
            "validate_world_topology_wasm",
            {
              shape: (v) => Array.isArray(v),
              shapeLabel: "topology issue array",
            },
          );
          if (!decoded.ok) return decoded;
          return { ok: true, value: decoded.value.map(normalizeTopologyIssue) };
        } catch (e) {
          return {
            ok: false,
            error: e instanceof Error ? e.message : String(e),
          };
        }
      },
      placeLevel: async (levelId, x, y) => {
        await ensureReady();
        const w = bridgeRef();
        if (!w?.place_level_in_world_wasm) {
          return {
            ok: false,
            error: "place_level_in_world_wasm not available",
          };
        }
        try {
          const result = await w.place_level_in_world_wasm(levelId, x, y);
          return decodeBridgeResult<WorldSummary>(
            result,
            "json",
            "place_level_in_world_wasm",
          );
        } catch (e) {
          return {
            ok: false,
            error: e instanceof Error ? e.message : String(e),
          };
        }
      },
      addLevel: async (levelId, assetRef, x, y) => {
        await ensureReady();
        const w = bridgeRef();
        if (!w?.add_level_to_world_wasm) {
          return { ok: false, error: "add_level_to_world_wasm not available" };
        }
        try {
          const result = await w.add_level_to_world_wasm(
            levelId,
            assetRef,
            x,
            y,
          );
          return decodeBridgeResult<WorldSummary>(
            result,
            "json",
            "add_level_to_world_wasm",
          );
        } catch (e) {
          return {
            ok: false,
            error: e instanceof Error ? e.message : String(e),
          };
        }
      },
      connectLevels: async (from, to, direction, kind) => {
        await ensureReady();
        const w = bridgeRef();
        if (!w?.connect_levels_wasm) {
          return { ok: false, error: "connect_levels_wasm not available" };
        }
        try {
          const result = await w.connect_levels_wasm(from, to, direction, kind);
          return decodeBridgeResult<WorldSummary>(
            result,
            "json",
            "connect_levels_wasm",
          );
        } catch (e) {
          return {
            ok: false,
            error: e instanceof Error ? e.message : String(e),
          };
        }
      },
      removeLink: async (linkId) => {
        await ensureReady();
        const w = bridgeRef();
        if (!w?.remove_link_wasm) {
          return { ok: false, error: "remove_link_wasm not available" };
        }
        try {
          const result = await w.remove_link_wasm(linkId);
          return decodeBridgeResult<WorldSummary>(
            result,
            "json",
            "remove_link_wasm",
          );
        } catch (e) {
          return {
            ok: false,
            error: e instanceof Error ? e.message : String(e),
          };
        }
      },
      setLayoutPolicy: async (policy) => {
        await ensureReady();
        const w = bridgeRef();
        if (!w?.set_layout_policy_wasm) {
          return { ok: false, error: "set_layout_policy_wasm not available" };
        }
        try {
          const result = await w.set_layout_policy_wasm(JSON.stringify(policy));
          return decodeBridgeResult<WorldSummary>(
            result,
            "json",
            "set_layout_policy_wasm",
          );
        } catch (e) {
          return {
            ok: false,
            error: e instanceof Error ? e.message : String(e),
          };
        }
      },
      openLevel: async (levelId) => {
        await ensureReady();
        const w = bridgeRef();
        if (!w?.open_level_from_world_wasm) {
          return {
            ok: false,
            error: "open_level_from_world_wasm not available",
          };
        }
        try {
          const result = await w.open_level_from_world_wasm(levelId);
          return decodeBridgeResult<string>(
            result,
            "json",
            "open_level_from_world_wasm",
          );
        } catch (e) {
          return {
            ok: false,
            error: e instanceof Error ? e.message : String(e),
          };
        }
      },
    },
    bridge: bridgeRef(),
  };
}
