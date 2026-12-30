/**
 * Capability consultation (TASK-793): the browser-panel mirror
 * of the Rust channel view (`editor_protocol::channel_view`).
 *
 * A consultation answers three separate questions and never lets
 * one axis stand in for another:
 *
 * 1. Published contract — the generated catalog entry (from the
 *    `capabilities.json` golden, TASK-171/187): contract source,
 *    effect, required permission, declared surfaces and the
 *    static passport evidence. The permission is reported, never
 *    granted: appearing in the inventory attributes no permission
 *    to this session (TASK-594 AC2).
 * 2. Session availability — whether the operation is reachable
 *    in *this* browser session: `ui-only` entries are visual-only
 *    actions (widget state, no protocol operation to dispatch);
 *    entries whose published surfaces are all native
 *    (cli/sdk/mcp/code-mode) are not available in the browser
 *    session even though their contract is published; entries
 *    declaring gui/web-mcp are available here, with WebMCP
 *    registration (generated catalog) noted separately.
 * 3. Last checked effect — the last outcome this panel session
 *    actually observed for the capability (a playground step run
 *    through the Rust core), with the document revision observed
 *    after it and its cause. Absent means `not-run`: the static
 *    passport evidence (`pass` for native ops) is a declaration
 *    signal from the adapter crate's gate, never a session effect.
 *
 * Data sources are only the generated catalogs
 * (`capability-catalog.ts`, `webmcp-catalog.ts`) and panel-session
 * facts passed in by the caller. No TypeScript SDK is involved:
 * the retired SDK package (TASK-629) is not reintroduced (AC4) —
 * the web adapter keeps consuming generated protocol data.
 */

import {
  CAPABILITY_CATALOG,
  type CapabilityCatalogEntry,
} from "./capability-catalog";
import { WEBMCP_CATALOG } from "./webmcp-catalog";

export type SessionAvailability =
  | "available"
  | "visual-only"
  | "not-implemented"
  | "not-on-surface"
  | "surface-absent";

export type CheckedOutcome = "pass" | "failed" | "denied" | "not-run";

/** The last effect this panel session checked for a capability. */
export interface CheckedEffect {
  /** Surface the effect was observed on (the panel runs `gui`). */
  surface: string;
  /** Document revision observed after the run, when known. */
  revision: string | null;
  outcome: CheckedOutcome;
  /** Read-back proof on pass; typed failure/denial reason otherwise. */
  cause: string;
}

/** Panel-session facts a consultation is answered against. */
export interface CapabilitySessionFacts {
  /** A playground snapshot has been loaded in this session. */
  hasSnapshot: boolean;
  /** Latest observed document revision, when a snapshot exists. */
  documentRevision: string | null;
  /** Last checked effect per capability id, this session only. */
  lastEffects: Readonly<Record<string, CheckedEffect>>;
}

export type CapabilityConsultation =
  | {
      found: true;
      entry: CapabilityCatalogEntry;
      /** 1. Published contract (static passport fields). */
      publishedEvidence: string;
      verifiedStatic: boolean;
      requiredPermission: string;
      /** Always false: the inventory grants no permission. */
      permissionGranted: false;
      /** 2. Session availability in this browser session. */
      sessionAvailability: SessionAvailability;
      sessionCause: string;
      /** Whether the generated WebMCP catalog registers this id. */
      webmcpRegistered: boolean;
      isVisualOnly: boolean;
      /** 3. Last checked effect this session, if any. */
      lastEffect: CheckedEffect | null;
      lastEffectOutcome: CheckedOutcome;
      lastEffectCause: string;
    }
  | {
      found: false;
      queriedId: string;
      /** Why nothing is published under this id in this session. */
      notFoundCause: string;
    };

const NOT_RUN_CAUSE =
  "no checked effect in this panel session yet; the published " +
  "contract and its static evidence are not execution evidence (not-run)";

/**
 * Playground step kind → capability id, for the last-effect axis
 * only. This is a panel-session mapping (which Rust-core step the
 * panel ran), never a catalog: steps without an exact inventoried
 * counterpart (`run_experiment`, `publish_variant`, `playtest`,
 * `annotate_entity`) are deliberately unmapped, so consulting
 * their neighbours never invents a checked effect.
 */
export const PLAYGROUND_STEP_CAPABILITY: Readonly<Record<string, string>> = {
  discover: "discovery.query",
  snapshot: "playground.snapshot",
  preview_change: "change_set.preview",
  apply_change: "change_set.apply",
  reject_change: "change_set.reject",
};

/** One executed playground step, reduced to the outcome facts. */
export interface ConsultationStepOutcome {
  kind: string;
  status: string;
  /** Typed error code when the step failed (`not_run`, …). */
  errorCode?: string | null;
  /** Human-readable cause for failures / read-back note for passes. */
  cause: string;
}

/**
 * Reduce one step outcome to a checked effect for its mapped
 * capability, or `null` when the step maps to no inventory id.
 * A typed `not_run` stays not-run (its cause names the lane that
 * did not run); it is never upgraded to pass.
 */
export function checkedEffectForStep(
  step: ConsultationStepOutcome,
  revision: string | null,
): { capabilityId: string; effect: CheckedEffect } | null {
  const capabilityId = PLAYGROUND_STEP_CAPABILITY[step.kind];
  if (!capabilityId) return null;
  let outcome: CheckedOutcome;
  if (step.status === "ok") {
    outcome = "pass";
  } else if (step.status === "not_run" || step.errorCode === "not_run") {
    outcome = "not-run";
  } else if (step.errorCode === "permission_denied") {
    outcome = "denied";
  } else {
    outcome = "failed";
  }
  return {
    capabilityId,
    effect: { surface: "gui", revision, outcome, cause: step.cause },
  };
}

/**
 * Latest checked effect per capability from a report's steps, in
 * step order (later steps supersede earlier ones per capability).
 */
export function lastEffectsFromSteps(
  steps: readonly ConsultationStepOutcome[],
  revision: string | null,
): Record<string, CheckedEffect> {
  const out: Record<string, CheckedEffect> = {};
  for (const step of steps) {
    const checked = checkedEffectForStep(step, revision);
    if (checked) out[checked.capabilityId] = checked.effect;
  }
  return out;
}

/**
 * Consult one capability id against the generated published
 * catalog and this session's facts. Pure: reads no bridge, grants
 * no permission, and never upgrades static evidence into a
 * checked effect.
 */
export function consultCapability(
  rawId: string,
  session: CapabilitySessionFacts,
): CapabilityConsultation {
  const id = rawId.trim();
  const entry = CAPABILITY_CATALOG.find((e) => e.id === id);
  if (!entry) {
    return {
      found: false,
      queriedId: id,
      notFoundCause:
        id === ""
          ? "no capability id given; type an inventoried id (for example rig.get) to consult its published contract"
          : `capability '${id}' is not in the published inventory (v4); no contract is invented for it`,
    };
  }

  let sessionAvailability: SessionAvailability;
  let sessionCause: string;
  if (entry.status === "ui-only") {
    sessionAvailability = "visual-only";
    sessionCause =
      "ui-only: this action lives in the frontend widget layer; no " +
      "protocol operation backs it in this or any session " +
      "(visual-only action)" +
      (entry.exception ? ` — declared exception: ${entry.exception}` : "");
  } else if (!entry.implemented) {
    sessionAvailability = "not-implemented";
    sessionCause = `'${entry.id}' is declared in the inventory but not implemented; no session can dispatch it`;
  } else if (
    entry.surfaces.includes("gui") ||
    entry.surfaces.includes("web-mcp")
  ) {
    sessionAvailability = "available";
    sessionCause = session.hasSnapshot
      ? `declared on surface(s) ${entry.surfaces.join(", ")} and this browser session has a loaded snapshot (document revision ${session.documentRevision ?? "unknown"})`
      : `declared on surface(s) ${entry.surfaces.join(", ")}; no snapshot loaded in this panel session yet, so no revision can be cited — availability here claims no checked effect`;
  } else {
    sessionAvailability = "not-on-surface";
    sessionCause =
      `published on native surface(s) ${entry.surfaces.join(", ")} only; ` +
      "not available in this browser (GUI/WebMCP) session" +
      (entry.exception ? ` — declared exception: ${entry.exception}` : "");
  }

  const lastEffect = session.lastEffects[entry.id] ?? null;
  return {
    found: true,
    entry,
    publishedEvidence: entry.evidence,
    verifiedStatic: entry.verified,
    requiredPermission: entry.requiredPermission,
    permissionGranted: false,
    sessionAvailability,
    sessionCause,
    webmcpRegistered: WEBMCP_CATALOG.some((e) => e.passportId === entry.id),
    isVisualOnly: sessionAvailability === "visual-only",
    lastEffect,
    lastEffectOutcome: lastEffect?.outcome ?? "not-run",
    lastEffectCause: lastEffect?.cause ?? NOT_RUN_CAUSE,
  };
}
