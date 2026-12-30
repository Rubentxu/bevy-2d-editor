/**
 * PlaygroundPanel — TASK-269 graphic workspace over the
 * shared playground core.
 *
 * The panel only composes flow JSON and renders reports:
 * every step (discover, experiment, publish, preview,
 * apply/reject, annotate, playtest, snapshot) executes in
 * the Rust core (`GraphicPlaygroundSession` over the same
 * discovery/experiment/ChangeSet/selection/playtest cores
 * the SDK/CLI/MCP lane runs), reached through the WASM
 * bridge. There is no React-exclusive editing logic here.
 *
 * TASK-354 visor, TASK-369 bridge: the shared replay core
 * (`crate::playtest` over gameplay-runtime/bevy) now compiles
 * for wasm32, so the browser playtest step really verifies the
 * pasted replay against the reference Lab world and the
 * diagnosis arrives by document StableId. Paste stays labelled
 * an advanced escape (recordings are not project documents, so
 * there is no replay selector), and results render as separated
 * facts / hypotheses / correction — never as proven cause.
 *
 * TASK-371: the experiment step's generator picker is
 * populated live from `listPlaygroundGenerators` (TASK-368
 * bridge over the hydrated registry) and choosing a
 * generator loads its `parameters_schema` via
 * `describePlaygroundGenerator`; the typed id stays as a
 * manual override. Generation execution itself stays on
 * the native lane — here the step still stops typed
 * `not_run`. TASK-378: an empty installed list (fresh
 * project, no `generators/*.generator.json` records) is
 * said out loud with where generators come from, and the
 * pre-filled id is still described so it shows its schema
 * or the typed not-installed reason.
 *
 * TASK-552: the same honesty in editor language — the
 * header names the goal and the first action, the empty
 * generator state gives the exact terminal install command
 * (verified in `kits/generators/README.md` / the CLI
 * `generator-install` flags), and typed `not_run` statuses
 * are labelled "not run yet" without dropping the token.
 *
 * Composition, not duplication: proposals a flow publishes
 * are mirrored into the GUI pending book and appear in the
 * ChangeWorkbench tab (where they can also be reviewed and
 * approved with the existing workbench UI); the Apply /
 * Reject buttons below are one-step playground flows over
 * the same ChangeSet book, not a second approval surface.
 *
 * TASK-793 capability consultation: asking for a capability id
 * answers three separate questions from the generated inventory
 * catalog plus this session's own facts — the published contract
 * (with its required permission reported, never granted), whether
 * this browser session can reach it (ui-only entries are labelled
 * visual-only actions), and the last effect this panel actually
 * checked (with document revision and cause; absent is not-run,
 * never upgraded from the static passport evidence).
 */

import { useCallback, useEffect, useRef, useState } from "react";
import {
  getEditorGateway,
  type GeneratorDescription,
  type GeneratorSummary,
  type PlaygroundReport,
  type PlaygroundSnapshotGraphic,
  type PlaygroundStepOutcome,
} from "../services/EditorGateway";
import { diffDetailFromReportDetail } from "../services/changeset-verification";
import ChangeSetDiffView from "./ChangeSetDiffView";
import {
  consultCapability,
  lastEffectsFromSteps,
  type CheckedEffect,
} from "../services/capability-consultation";

type StepJson = Record<string, unknown>;

function stepKind(step: StepJson): string {
  return typeof step.step === "string" ? step.step : "?";
}

/** User-facing panel error (TASK-349): one human line plus the
 * original bridge/session text, shown only inside the collapsed
 * diagnostics expander — never as the main message. */
interface PanelError {
  message: string;
  detail: string | null;
}

function rawText(error: unknown): string {
  if (typeof error === "string") return error;
  try {
    return JSON.stringify(error) ?? String(error);
  } catch {
    return String(error);
  }
}

/** TASK-349: translate a bridge/session failure into one human
 * line (what failed, what to do); the raw error survives only as
 * collapsed diagnostics detail. */
function humanizeBridgeError(
  raw: string,
  context: "flow" | "snapshot" | "step",
  stepKind?: string,
): PanelError {
  const detail = raw.trim() ? raw : null;
  const text = raw.toLowerCase();
  let message: string;
  if (/not available|export.*missing|missing.*export/.test(text)) {
    message =
      "The editor bridge isn't available yet. Wait for the scene to load, then try again.";
  } else if (/timeout|timed out/.test(text)) {
    message =
      "The operation took too long and was cancelled. Try again; if it keeps happening, reload the scene.";
  } else if (
    /not ready|not started|bridge.*not|engine.*not|wasm.*not/.test(text)
  ) {
    message =
      "The editor hasn't finished loading yet. Wait a few seconds, then try again.";
  } else if (/invalid|parse|json|deserial|unexpected token/.test(text)) {
    message =
      "The data sent isn't valid (JSON or structure). Check the flow steps or pasted replay, then try again.";
  } else if (
    stepKind &&
    /(unknown|unrecognized|unsupported)[^.]*\b(step|kind)\b/.test(text)
  ) {
    message = `Step "${stepKind}" was not recognized by the playground core. Check the step type, then try again.`;
  } else if (/not_run/.test(text)) {
    // TASK-552: typed not_run failures (status `failed`,
    // error code `not_run`) must read as "not run yet" —
    // checked before the generator branch, whose `unknown`
    // alternative would otherwise match `wasm32-unknown-unknown`.
    message =
      "This step was not run yet in this browser panel (not_run): running a generator happens on the native SDK/CLI lane, not here. The technical details below show the exact typed reason.";
  } else if (
    /generator/.test(text) &&
    /not found|unknown|not installed/.test(text)
  ) {
    message =
      "That generator isn't installed in this project yet. This panel can't install generators — there is no install button here. To add one, run editor-scene-cli generator-install --project-dir <proj> --from kits/generators/platformer-native in a terminal from your project folder (replace <proj> with your project folder), then press Reload generators.";
  } else if (context === "snapshot") {
    message =
      "Couldn't load the Playground state. Reload the scene, then try again.";
  } else if (context === "step") {
    message = `Step "${stepKind ?? "in the flow"}" couldn't be completed. Check its data (ids and JSON), then try again.`;
  } else {
    message =
      "The flow couldn't run. Check the steps (valid ids and JSON), then try again.";
  }
  return { message, detail };
}

/** TASK-552: user-facing label for a step status. The raw
 * contract token stays visible (precise, and the regression
 * specs assert it); a typed `not_run` — carried either as
 * the status or as the failure error code (observed live:
 * status `failed`, code `not_run`) — gains its plain
 * meaning "not run yet". */
function statusLabel(outcome: PlaygroundStepOutcome): string {
  const code = asRecord(outcome.failure?.error)?.code;
  if (outcome.status === "not_run" || code === "not_run") {
    return `${outcome.status} — not run yet (not_run: running a generator happens on the native SDK/CLI lane, not in this browser panel)`;
  }
  return outcome.status;
}

function stepFailureMessage(outcome: PlaygroundStepOutcome): string {
  return humanizeBridgeError(
    rawText(outcome.failure?.error),
    "step",
    outcome.kind,
  ).message;
}

function asRecord(v: unknown): Record<string, unknown> | null {
  return v !== null && typeof v === "object" && !Array.isArray(v)
    ? (v as Record<string, unknown>)
    : null;
}

function fmtVal(v: unknown): string {
  if (v === undefined || v === null) return "—";
  return typeof v === "string" ? v : JSON.stringify(v);
}

/** One declared generator parameter (TASK-371), read from
 * the verbatim `parameters_schema` JSON Schema:
 * `properties` carry type/default, `required` the
 * mandatory names. */
interface SchemaParam {
  name: string;
  type: string;
  hasDefault: boolean;
  defaultValue: unknown;
  required: boolean;
}

function schemaParams(schema: unknown): SchemaParam[] {
  const root = asRecord(schema);
  const properties = root ? asRecord(root.properties) : null;
  if (!properties) return [];
  const requiredRaw = root?.required;
  const required = new Set(
    Array.isArray(requiredRaw)
      ? requiredRaw.filter((v): v is string => typeof v === "string")
      : [],
  );
  return Object.entries(properties)
    .sort(([a], [b]) => a.localeCompare(b))
    .map(([name, raw]) => {
      const prop = asRecord(raw);
      return {
        name,
        type: typeof prop?.type === "string" ? prop.type : "any",
        hasDefault: prop !== null && "default" in prop,
        defaultValue: prop?.default,
        required: required.has(name),
      };
    });
}

function schemaDefaults(schema: unknown): Record<string, unknown> {
  const defaults: Record<string, unknown> = {};
  for (const p of schemaParams(schema)) {
    if (p.hasDefault) defaults[p.name] = p.defaultValue;
  }
  return defaults;
}

/** True when the parameters box still holds only `{}`
 * (or nothing) — the one case where seeding schema
 * defaults on describe must not clobber user input. */
function isEmptyJsonObjectText(text: string): boolean {
  const trimmed = text.trim();
  if (!trimmed) return true;
  try {
    const parsed: unknown = JSON.parse(trimmed);
    return (
      parsed !== null &&
      typeof parsed === "object" &&
      !Array.isArray(parsed) &&
      Object.keys(parsed).length === 0
    );
  } catch {
    return false;
  }
}

/**
 * TASK-354: structured rendering of a playtest step detail, in
 * three visually separated layers mirroring the native causal
 * diagnosis (`CausalDiagnosis::to_value`, playtest.rs). Renders
 * only fields actually present — a failed step carries no
 * detail and nothing here is simulated. Facts lead with the stable entity
 * id; the name is display-only. Hypotheses and any correction
 * are labelled as such, never as a proven cause.
 */
function PlaytestDetailSections({
  detail,
  index,
}: {
  detail: unknown;
  index: number;
}) {
  const d = asRecord(detail);
  if (!d) return null;
  const diagnosis = asRecord(d.diagnosis);
  const observation = diagnosis ? asRecord(diagnosis.observation) : null;
  const correction =
    asRecord(d.correction) ??
    (diagnosis ? asRecord(diagnosis.correction) : null);
  const hypotheses =
    diagnosis && Array.isArray(diagnosis.hypotheses)
      ? diagnosis.hypotheses
      : [];
  const tick = observation?.tick ?? d.first_divergent_tick;
  // TASK-634: the unified contrast + temporal window the Rust
  // API returns (`contrast`, `temporal_window`) — rendered
  // verbatim so GUI and API Rust open the same window. The
  // report's structured first difference is the fallback for
  // envelopes produced before the contrast field existed.
  const contrast = asRecord(d.contrast);
  const report = asRecord(d.report);
  const firstDiffRaw = report ? asRecord(report.first_difference) : null;
  const firstDiffEntry = firstDiffRaw
    ? Object.entries(firstDiffRaw)[0]
    : undefined;
  const firstDiffKind = firstDiffEntry?.[0];
  const firstDiff = firstDiffEntry ? asRecord(firstDiffEntry[1]) : null;
  const firstDiffField = (() => {
    if (!firstDiffKind) return undefined;
    if (firstDiffKind === "EntityAxis") {
      const axis = firstDiff?.axis;
      return typeof axis === "number" && axis >= 0 && axis <= 2
        ? `translation.${"xyz"[axis]}`
        : "translation";
    }
    if (firstDiffKind === "EnemyDirection") return "enemy_direction";
    if (
      firstDiffKind === "EntityMissingInPlayback" ||
      firstDiffKind === "EntityExtraInPlayback"
    )
      return "presence";
    if (firstDiffKind === "LabEvents") return "lab_events";
    if (firstDiffKind === "StateSummary") return "state_summary";
    if (firstDiffKind === "EncodingDrift") return "digest";
    return firstDiffKind;
  })();
  const windowTicks = Array.isArray(d.temporal_window)
    ? d.temporal_window
    : Array.isArray(report?.window)
      ? report.window
      : [];
  const hasFacts =
    observation !== null ||
    contrast !== null ||
    tick !== undefined ||
    d.outcome === "diverged" ||
    d.outcome === "incompatible";
  const factDetail =
    (typeof observation?.detail === "string" ? observation.detail : null) ??
    (typeof d.detail === "string" ? d.detail : null) ??
    (typeof asRecord(d.report)?.detail === "string"
      ? (asRecord(d.report)?.detail as string)
      : null);
  return (
    <>
      {hasFacts && (
        <div
          className="pg-divergence"
          data-testid={`pg-step-divergence-${index}`}
        >
          <h4>First divergence (observed facts)</h4>
          <ul>
            <li>Tick: {fmtVal(tick)}</li>
            {observation && (
              <>
                <li>Entity (stable id): {fmtVal(observation.entity_id)}</li>
                <li>
                  Name (display only, never identity):{" "}
                  {fmtVal(observation.entity_name)}
                </li>
                <li>
                  Field: {fmtVal(observation.difference_kind)}
                  {observation.axis !== undefined && observation.axis !== null
                    ? ` (axis ${fmtVal(observation.axis)})`
                    : ""}
                </li>
                <li>
                  Expected (recorded): {fmtVal(observation.expected)} · Observed
                  (playback): {fmtVal(observation.actual)}
                </li>
              </>
            )}
            {!observation && (contrast !== null || firstDiff !== null) && (
              <>
                {contrast && (
                  <li>
                    Layer: {fmtVal(contrast.layer)} · kind{" "}
                    {fmtVal(contrast.kind)}
                  </li>
                )}
                <li>
                  Entity:{" "}
                  {fmtVal(
                    contrast?.entity_name ??
                      firstDiff?.name ??
                      "none (package header)",
                  )}
                </li>
                <li>Field: {fmtVal(contrast?.field ?? firstDiffField)}</li>
                {contrast && (
                  <li>
                    Expected (recorded): {fmtVal(contrast.expected)} · Observed
                    (playback): {fmtVal(contrast.actual)}
                  </li>
                )}
              </>
            )}
            {factDetail && <li>{factDetail}</li>}
          </ul>
          {windowTicks.length > 0 && (
            <div
              className="pg-divergence-window"
              data-testid={`pg-divergence-window-${index}`}
            >
              <h5>Temporal window</h5>
              <ul>
                {windowTicks.map((w, i) => {
                  const wr = asRecord(w);
                  return (
                    <li key={i}>
                      Tick {fmtVal(wr?.tick)}: {fmtVal(wr?.status)}
                    </li>
                  );
                })}
              </ul>
            </div>
          )}
        </div>
      )}
      {hypotheses.length > 0 && (
        <div
          className="pg-hypotheses"
          data-testid={`pg-step-hypotheses-${index}`}
        >
          <h4>Hypotheses — not a proven cause</h4>
          <ul>
            {hypotheses.map((h, i) => {
              const hr = asRecord(h);
              return (
                <li key={i}>
                  {fmtVal(hr?.kind)} — {fmtVal(hr?.support)}:{" "}
                  {fmtVal(hr?.evidence)}
                </li>
              );
            })}
          </ul>
        </div>
      )}
      {correction && (
        <div
          className="pg-correction"
          data-testid={`pg-step-correction-${index}`}
        >
          <h4>Correction proposal (staged only, never applied here)</h4>
          <p>
            Status: {fmtVal(correction.status)}
            {correction.status === "proposed"
              ? ` · entity (stable id): ${fmtVal(correction.entity_id)}`
              : ""}
            {typeof correction.change_id === "string"
              ? ` · proposal: ${correction.change_id}`
              : ""}
            {typeof correction.code === "string" ? ` · ${correction.code}` : ""}
          </p>
          {typeof correction.reason === "string" && <p>{correction.reason}</p>}
          {Array.isArray(correction.candidate_entity_ids) &&
            correction.candidate_entity_ids.length > 0 && (
              <p>
                Candidate stable ids:{" "}
                {correction.candidate_entity_ids.map(fmtVal).join(", ")}
              </p>
            )}
          <p className="pg-hint">
            A staged proposal follows from a supported hypothesis; it is not
            proof that the hypothesis is the cause. Review it in the Workbench
            before applying anything.
          </p>
        </div>
      )}
    </>
  );
}

/** TASK-786 AC1: structured per-component diff for preview/apply step
 * outcomes, rendered from the Rust core's detail (the raw JSON stays
 * available in the diagnostics expander below). */
function StepDiffDetail({
  detail,
  index,
  onJumpToEntity,
}: {
  detail: unknown;
  index: number;
  onJumpToEntity?: (entityId: string) => void;
}) {
  const parsed = diffDetailFromReportDetail(detail);
  if (!parsed) return null;
  return (
    <ChangeSetDiffView
      diff={parsed.diff}
      scope={parsed.scope}
      capability={parsed.capability}
      onJumpToEntity={onJumpToEntity}
      testIdPrefix={`pg-diff-${index}`}
    />
  );
}

function publishedIdFrom(report: PlaygroundReport): string | null {
  for (let i = report.steps.length - 1; i >= 0; i--) {
    const outcome = report.steps[i];
    if (outcome.kind !== "publish_variant" || outcome.status !== "ok") continue;
    const detail = outcome.detail as { id?: unknown } | null;
    if (detail && typeof detail.id === "string") return detail.id;
  }
  return null;
}

export default function PlaygroundPanel({
  onJumpToEntity,
}: {
  /** TASK-786 AC1: jump from a previewed diff to the affected entity. */
  onJumpToEntity?: (entityId: string) => void;
}) {
  const [flowId, setFlowId] = useState("gui-flow-1");
  const [steps, setSteps] = useState<StepJson[]>([]);
  const [report, setReport] = useState<PlaygroundReport | null>(null);
  const [snapshot, setSnapshot] = useState<PlaygroundSnapshotGraphic | null>(
    null,
  );
  const [error, setError] = useState<PanelError | null>(null);
  const [busy, setBusy] = useState(false);
  const [lastPublishedId, setLastPublishedId] = useState<string | null>(null);
  // TASK-793: capability consultation query + consulted id. The
  // answer is recomputed per render from the generated catalog and
  // this session's report/snapshot, so a later run updates the
  // last-effect axis without re-asking.
  const [capabilityQuery, setCapabilityQuery] = useState("rig.get");
  const [consultedCapabilityId, setConsultedCapabilityId] = useState<
    string | null
  >(null);

  // Experiment builder fields (defaults mirror the proven
  // platformer fixture the native lane tests use).
  const [experimentId, setExperimentId] = useState("pg-exp");
  const [variantId, setVariantId] = useState("v43");
  // TASK-371: the picker is populated live from
  // listPlaygroundGenerators (TASK-368); the typed id below
  // stays as a manual override. Choosing a generator loads
  // its parameter schema (describePlaygroundGenerator),
  // shown read-only; values stay editable in the raw-JSON
  // parameters box ({} = schema defaults, seeded from the
  // schema when the box is still untouched).
  const [generatorId, setGeneratorId] = useState("gen.platformer.fragment");
  const [generatorParameters, setGeneratorParameters] = useState("{}");
  const [generators, setGenerators] = useState<GeneratorSummary[] | null>(null);
  const [generatorsLoading, setGeneratorsLoading] = useState(false);
  const [generatorsError, setGeneratorsError] = useState<PanelError | null>(
    null,
  );
  const [description, setDescription] = useState<GeneratorDescription | null>(
    null,
  );
  const [descriptionLoading, setDescriptionLoading] = useState(false);
  const [descriptionError, setDescriptionError] = useState<PanelError | null>(
    null,
  );
  const generatorTouchedRef = useRef(false);
  const generatorIdRef = useRef(generatorId);
  const describeSeqRef = useRef(0);
  const [seed, setSeed] = useState("43");
  const [origin, setOrigin] = useState("Agent");
  const [actor, setActor] = useState("agent:playground-test");

  // Annotate / playtest builder fields.
  const [entityId, setEntityId] = useState("");
  const [annotationBody, setAnnotationBody] = useState("");
  const [replayText, setReplayText] = useState("");
  const [proposeCorrection, setProposeCorrection] = useState(false);

  const loadSnapshot = useCallback(async () => {
    const result = await getEditorGateway().getPlaygroundSnapshot();
    if (result.ok) {
      setSnapshot(result.value);
      setError(null);
    } else {
      setError(humanizeBridgeError(result.error, "snapshot"));
    }
  }, []);

  useEffect(() => {
    generatorIdRef.current = generatorId;
  }, [generatorId]);

  /** Load one generator's description + schema (TASK-371).
   * Absent ids (`generator_not_found`) surface through the
   * TASK-349 translator as one human line. Successive
   * requests supersede stale ones via the sequence ref. */
  const loadDescription = useCallback(async (id: string) => {
    const target = id.trim();
    const seq = ++describeSeqRef.current;
    if (!target) {
      setDescription(null);
      setDescriptionError(null);
      setDescriptionLoading(false);
      return;
    }
    setDescriptionLoading(true);
    setDescriptionError(null);
    try {
      const result =
        await getEditorGateway().describePlaygroundGenerator(target);
      if (seq !== describeSeqRef.current) return;
      setDescriptionLoading(false);
      if (result.ok) {
        setDescription(result.value);
        setGeneratorParameters((prev) => {
          if (!isEmptyJsonObjectText(prev)) return prev;
          const defaults = schemaDefaults(result.value.parameters_schema);
          return Object.keys(defaults).length > 0
            ? JSON.stringify(defaults)
            : prev;
        });
      } else {
        setDescription(null);
        setDescriptionError(
          humanizeBridgeError(result.error, "step", "describe_generator"),
        );
      }
    } catch (e) {
      if (seq !== describeSeqRef.current) return;
      setDescriptionLoading(false);
      setDescription(null);
      setDescriptionError(
        humanizeBridgeError(rawText(e), "step", "describe_generator"),
      );
    }
  }, []);

  /** Load the installed-generator list (TASK-371). On the
   * first load, an untouched id resolves to
   * `gen.platformer.fragment` when installed, else the
   * first entry; a loaded id's schema is described. An
   * empty list (TASK-378) still describes the current typed
   * id, so the pre-filled id always ends with its schema or
   * a visible not-installed explanation — never silence. */
  const loadGenerators = useCallback(async () => {
    setGeneratorsLoading(true);
    setGeneratorsError(null);
    try {
      const result = await getEditorGateway().listPlaygroundGenerators();
      setGeneratorsLoading(false);
      if (!result.ok) {
        setGeneratorsError(
          humanizeBridgeError(result.error, "step", "list_generators"),
        );
        return;
      }
      const list = result.value ?? [];
      setGenerators(list);
      const ids = list.map((g) => g.id);
      const current = generatorIdRef.current.trim();
      if (list.length === 0) {
        // TASK-378: no installed records in this project. The
        // pre-filled/typed id still gets its describe attempt:
        // schema when the record exists, otherwise the typed
        // not-installed explanation below the selector.
        if (current) void loadDescription(current);
        return;
      }
      if (!generatorTouchedRef.current && !ids.includes(current)) {
        const next = ids.includes("gen.platformer.fragment")
          ? "gen.platformer.fragment"
          : ids[0];
        generatorIdRef.current = next;
        setGeneratorId(next);
        void loadDescription(next);
      } else if (ids.includes(current)) {
        void loadDescription(current);
      }
    } catch (e) {
      setGeneratorsLoading(false);
      setGeneratorsError(
        humanizeBridgeError(rawText(e), "step", "list_generators"),
      );
    }
  }, [loadDescription]);

  useEffect(() => {
    void loadGenerators();
  }, [loadGenerators]);

  const runFlow = useCallback(
    async (flowSteps: StepJson[]) => {
      if (flowSteps.length === 0) {
        setError({
          message: "Add at least one step before running the flow.",
          detail: null,
        });
        return;
      }
      setBusy(true);
      setError(null);
      try {
        const result = await getEditorGateway().runPlaygroundFlow({
          flow_id: flowId.trim() || "gui-flow",
          steps: flowSteps,
        });
        if (!result.ok) {
          setError(humanizeBridgeError(result.error, "flow"));
          return;
        }
        setReport(result.value);
        const published = publishedIdFrom(result.value);
        if (published) setLastPublishedId(published);
        await loadSnapshot();
      } finally {
        setBusy(false);
      }
    },
    [flowId, loadSnapshot],
  );

  const runOneStep = useCallback(
    (step: StepJson) => {
      void runFlow([step]);
    },
    [runFlow],
  );

  const addStep = (step: StepJson) => setSteps((prev) => [...prev, step]);

  const loadStarterFlow = () => {
    setSteps([{ step: "discover", query: {} }, { step: "snapshot" }]);
    setReport(null);
    setError(null);
  };

  const addExperimentAndPublish = () => {
    const genId = generatorId.trim();
    if (!genId) {
      setError({
        message:
          "Experiment needs a generator. Choose an installed generator above, or type its exact id (for example gen.platformer.fragment). If none is installed yet, use the terminal command in the note above to install one, then press Reload generators.",
        detail: null,
      });
      return;
    }
    if (/\s/.test(genId)) {
      setError({
        message: `Generator id "${genId}" can't contain spaces. Type the exact installed id (e.g. gen.platformer.fragment).`,
        detail: null,
      });
      return;
    }
    let parameters: Record<string, unknown>;
    try {
      const parsed: unknown = JSON.parse(generatorParameters.trim() || "{}");
      if (
        parsed === null ||
        typeof parsed !== "object" ||
        Array.isArray(parsed)
      ) {
        throw new Error("parameters must be a JSON object");
      }
      parameters = parsed as Record<string, unknown>;
    } catch (e) {
      setError({
        message:
          'Generator parameters must be a JSON object (e.g. {} or {"platform_count": 3}). Omitted keys use the generator\'s declared defaults.',
        detail: e instanceof Error ? e.message : String(e),
      });
      return;
    }
    setError(null);
    const seedNum = Number.parseInt(seed, 10);
    addStep({
      step: "run_experiment",
      spec: {
        experiment_id: experimentId,
        // ExperimentBudget fields are required in JSON (no
        // serde defaults); values mirror the Rust defaults
        // (DEFAULT_MAX_VARIANTS / _STEPS_PER_VARIANT / _TOTAL).
        budget: {
          max_variants: 16,
          max_steps_per_variant: 8,
          max_total_output_bytes: 4194304,
        },
        variants: [
          {
            variant_id: variantId,
            steps: [
              {
                generator_id: genId,
                seed: Number.isFinite(seedNum) ? seedNum : 0,
                parameters,
              },
            ],
          },
        ],
      },
    });
    addStep({
      step: "publish_variant",
      experiment_id: experimentId,
      variant_id: variantId,
      origin,
      actor,
      submitted_at_ms: Date.now(),
    });
  };

  const addAnnotate = () => {
    if (!entityId.trim()) {
      setError({
        message: "Annotate needs an entity id (from the snapshot or preview).",
        detail: null,
      });
      return;
    }
    addStep({
      step: "annotate_entity",
      entity_id: entityId.trim(),
      annotation_id: `note-${Date.now()}`,
      author: actor,
      body: annotationBody.trim() || "Playground annotation",
      created_at_ms: Date.now(),
    });
  };

  const addPlaytest = () => {
    if (!replayText.trim()) {
      setError({
        message:
          "Playtest needs replay JSON. Paste a recorded replay document (advanced escape) — the browser step verifies it against the reference Lab world in-page.",
        detail: null,
      });
      return;
    }
    addStep({
      step: "playtest",
      replay: replayText,
      propose_correction: proposeCorrection,
      now_ms: Date.now(),
    });
  };

  const scene = (snapshot?.scene ?? null) as {
    entity_count?: number;
    name?: string;
  } | null;

  // TASK-793: last checked effects from this session's latest
  // report, keyed by capability id (step kinds without an exact
  // inventoried counterpart stay unmapped). Revision cited is the
  // document revision observed in the snapshot after the run.
  const sessionLastEffects: Record<string, CheckedEffect> = report
    ? lastEffectsFromSteps(
        report.steps.map((outcome) => {
          const code = asRecord(outcome.failure?.error)?.code;
          return {
            kind: outcome.kind,
            status: outcome.status,
            errorCode: typeof code === "string" ? code : null,
            cause: outcome.failure
              ? stepFailureMessage(outcome)
              : `step "${outcome.kind}" completed in this panel run`,
          };
        }),
        snapshot?.document_revision ?? null,
      )
    : {};
  const capabilityConsultation =
    consultedCapabilityId !== null
      ? consultCapability(consultedCapabilityId, {
          hasSnapshot: snapshot !== null,
          documentRevision: snapshot?.document_revision ?? null,
          lastEffects: sessionLastEffects,
        })
      : null;

  return (
    <section
      className="pg-panel"
      data-testid="playground-panel"
      aria-label="Playground workspace"
    >
      <header className="pg-header">
        <h2>Playground</h2>
        <p className="pg-subtitle">
          Try ideas here without changing your scene: add steps, run them, and
          review any proposal in the Workbench tab before applying it.
        </p>
        <p className="pg-hint" data-testid="pg-first-action">
          First step: press <strong>Starter flow</strong>, then{" "}
          <strong>Run flow</strong> — it only reads your open scene and reports
          what it finds.
        </p>
      </header>

      <section
        className="pg-capability-consultation"
        data-testid="pg-capability-consultation"
        aria-label="Capability consultation"
      >
        <h3>Capability consultation</h3>
        <p className="pg-hint">
          Ask what an operation is <strong>published</strong> as (inventory v4
          contract), whether <strong>this session</strong> can reach it, and
          what this panel <strong>last actually checked</strong> — three
          separate answers. Published evidence is not a checked effect, and
          appearing in the inventory grants no permission. Actions that only
          exist as widgets are labelled visual-only.
        </p>
        <div className="pg-row">
          <label>
            Capability id
            <input
              aria-label="Capability id"
              data-testid="pg-capability-query"
              placeholder="rig.get"
              value={capabilityQuery}
              onChange={(e) => setCapabilityQuery(e.target.value)}
              onKeyDown={(e) => {
                if (e.key === "Enter") {
                  setConsultedCapabilityId(capabilityQuery.trim());
                }
              }}
            />
          </label>
          <button
            type="button"
            data-testid="pg-capability-consult"
            onClick={() => setConsultedCapabilityId(capabilityQuery.trim())}
          >
            Consult capability
          </button>
        </div>
        {capabilityConsultation && !capabilityConsultation.found && (
          <div
            className="pg-error"
            role="alert"
            data-testid="pg-capability-notfound"
          >
            <p>
              Not in the published inventory:{" "}
              <strong>{capabilityConsultation.queriedId || "(empty)"}</strong> —{" "}
              {capabilityConsultation.notFoundCause}
            </p>
          </div>
        )}
        {capabilityConsultation && capabilityConsultation.found && (
          <div data-testid="pg-capability-result">
            <div
              className="pg-capability-published"
              data-testid="pg-capability-published"
            >
              <h4>Published contract (inventory v4)</h4>
              <p>
                {capabilityConsultation.entry.id} —{" "}
                {capabilityConsultation.entry.contract} · effect{" "}
                {capabilityConsultation.entry.effect} · status{" "}
                {capabilityConsultation.entry.status} · surfaces{" "}
                {capabilityConsultation.entry.surfaces.join(", ")}
              </p>
              <p>
                Required permission:{" "}
                <strong>{capabilityConsultation.requiredPermission}</strong> —
                reported only; the inventory and this panel grant nothing.
                Static passport evidence:{" "}
                {capabilityConsultation.publishedEvidence}
                {capabilityConsultation.verifiedStatic
                  ? " (verified by the adapter crate's contract gate — a declaration signal, not an effect checked in this session)"
                  : " (not verified by the adapter crate's contract gate)"}
                .
              </p>
            </div>
            <div
              className="pg-capability-session"
              data-testid="pg-capability-session"
            >
              <h4>Session availability</h4>
              <p>
                <strong>{capabilityConsultation.sessionAvailability}</strong>
                {capabilityConsultation.isVisualOnly
                  ? " — visual-only action (no protocol operation)"
                  : ""}
                {capabilityConsultation.webmcpRegistered
                  ? " · registered as a WebMCP tool in this session"
                  : ""}
              </p>
              <p className="pg-hint">{capabilityConsultation.sessionCause}</p>
            </div>
            <div
              className="pg-capability-last-effect"
              data-testid="pg-capability-last-effect"
            >
              <h4>Last checked effect</h4>
              <p>
                <strong>{capabilityConsultation.lastEffectOutcome}</strong>
                {" · revision: "}
                {capabilityConsultation.lastEffect?.revision ?? "—"}
              </p>
              <p className="pg-hint">
                {capabilityConsultation.lastEffectCause}
              </p>
            </div>
          </div>
        )}
      </section>

      <div className="pg-row">
        <label>
          Flow id
          <input
            aria-label="Flow id"
            data-testid="pg-flow-id"
            value={flowId}
            onChange={(e) => setFlowId(e.target.value)}
          />
        </label>
        <button
          type="button"
          data-testid="pg-starter"
          onClick={loadStarterFlow}
        >
          Starter flow
        </button>
        <button
          type="button"
          data-testid="pg-clear"
          onClick={() => setSteps([])}
        >
          Clear steps
        </button>
        <button
          type="button"
          className="pg-btn-primary"
          data-testid="pg-run-flow"
          disabled={busy}
          onClick={() => void runFlow(steps)}
        >
          {busy ? "Running…" : "Run flow"}
        </button>
        <button
          type="button"
          data-testid="pg-snapshot"
          disabled={busy}
          onClick={() => void loadSnapshot()}
        >
          Snapshot
        </button>
      </div>

      {error && (
        <div className="pg-error" role="alert" data-testid="pg-error">
          <p>{error.message}</p>
          {error.detail && (
            <details data-testid="pg-error-detail">
              <summary>Technical details for diagnostics</summary>
              <pre>{error.detail}</pre>
            </details>
          )}
        </div>
      )}

      <ol className="pg-steps" aria-label="Flow steps">
        {steps.map((step, i) => (
          <li key={`${stepKind(step)}-${i}`} className="pg-step">
            <span>
              {i + 1}. {stepKind(step)}
            </span>
            <button
              type="button"
              aria-label={`Remove step ${i + 1} ${stepKind(step)}`}
              onClick={() => setSteps((prev) => prev.filter((_, j) => j !== i))}
            >
              ✕
            </button>
          </li>
        ))}
      </ol>
      {steps.length === 0 && (
        <p className="pg-empty">
          No steps yet — press Starter flow above to add the first steps, or add
          steps below.
        </p>
      )}

      <div className="pg-builders">
        <section className="pg-builder" aria-label="Discovery">
          <h3>Discovery</h3>
          <button
            type="button"
            data-testid="pg-add-discover"
            onClick={() => addStep({ step: "discover", query: {} })}
          >
            Add discover step
          </button>
        </section>

        <section className="pg-builder" aria-label="Experiment">
          <h3>Experiment variant</h3>
          <label>
            Experiment id
            <input
              aria-label="Experiment id"
              value={experimentId}
              onChange={(e) => setExperimentId(e.target.value)}
            />
          </label>
          <label>
            Variant id
            <input
              aria-label="Variant id"
              value={variantId}
              onChange={(e) => setVariantId(e.target.value)}
            />
          </label>
          <label>
            Installed generator
            <select
              aria-label="Installed generator"
              data-testid="pg-generator-select"
              disabled={
                generatorsLoading || !generators || generators.length === 0
              }
              value={
                generators?.some((g) => g.id === generatorId.trim())
                  ? generatorId.trim()
                  : ""
              }
              onChange={(e) => {
                const next = e.target.value;
                generatorTouchedRef.current = true;
                generatorIdRef.current = next;
                setGeneratorId(next);
                void loadDescription(next);
              }}
            >
              <option value="">
                {generatorsLoading
                  ? "Loading generators…"
                  : generators !== null && generators.length === 0
                    ? "No generators installed in this project"
                    : "Choose an installed generator"}
              </option>
              {(generators ?? []).map((g) => (
                <option key={g.id} value={g.id}>
                  {g.id} ({g.class} v{g.version})
                </option>
              ))}
            </select>
          </label>
          {generatorsError && (
            <div className="pg-error" data-testid="pg-generators-error">
              <p>{generatorsError.message}</p>
              {generatorsError.detail && (
                <details>
                  <summary>Technical details for diagnostics</summary>
                  <pre>{generatorsError.detail}</pre>
                </details>
              )}
            </div>
          )}
          {!generatorsLoading &&
            generators !== null &&
            generators.length === 0 &&
            !generatorsError && (
              <p className="pg-hint" data-testid="pg-generators-empty">
                No generators installed in this project yet. A generator is a
                small add-on that builds part of a level (for example a
                platformer fragment). This panel can use an installed generator,
                but it cannot install one — that is why there is no install
                button here. To add one, run this in a terminal from your
                project folder:{" "}
                <code>
                  editor-scene-cli generator-install --project-dir &lt;proj&gt;
                  --from kits/generators/platformer-native
                </code>{" "}
                (replace &lt;proj&gt; with your project folder; the kit folder
                must be inside the project), then press Reload generators and it
                will appear in the list above.
              </p>
            )}
          <button
            type="button"
            data-testid="pg-generator-reload"
            disabled={generatorsLoading}
            onClick={() => void loadGenerators()}
          >
            Reload generators
          </button>
          <label>
            Generator id
            <input
              aria-label="Generator id"
              data-testid="pg-generator-id"
              aria-describedby="pg-generator-hint"
              placeholder="gen.platformer.fragment"
              value={generatorId}
              onChange={(e) => {
                generatorTouchedRef.current = true;
                generatorIdRef.current = e.target.value;
                setGeneratorId(e.target.value);
                if (e.target.value.trim() !== description?.id) {
                  setDescription(null);
                  setDescriptionError(null);
                }
              }}
              onBlur={() => {
                const target = generatorId.trim();
                if (target && target !== description?.id) {
                  void loadDescription(target);
                }
              }}
            />
            <span
              className="pg-hint"
              id="pg-generator-hint"
              data-testid="pg-generator-hint"
            >
              Pick an installed generator above, or type its exact id here (for
              example gen.platformer.fragment). Choosing one shows its settings
              below. This panel can describe a generator and prepare an
              experiment, but running the generator itself happens in the native
              editor (SDK/CLI) — so here the experiment step stops as not_run
              (not run yet) and does not generate anything.
            </span>
          </label>
          {descriptionLoading && (
            <p className="pg-hint" data-testid="pg-generator-schema-loading">
              Loading generator schema…
            </p>
          )}
          {descriptionError && (
            <div className="pg-error" data-testid="pg-generator-describe-error">
              <p>{descriptionError.message}</p>
              {descriptionError.detail && (
                <details>
                  <summary>Technical details for diagnostics</summary>
                  <pre>{descriptionError.detail}</pre>
                </details>
              )}
            </div>
          )}
          {description && (
            <div
              className="pg-generator-schema"
              data-testid="pg-generator-schema"
            >
              <p>
                <strong>{description.id}</strong> ({description.class}
                {" v"}
                {description.version}) parameters:
              </p>
              {schemaParams(description.parameters_schema).length === 0 ? (
                <p className="pg-hint">No declared parameters.</p>
              ) : (
                <ul>
                  {schemaParams(description.parameters_schema).map((p) => (
                    <li
                      key={p.name}
                      data-testid={`pg-generator-param-${p.name}`}
                    >
                      {p.name}: {p.type}
                      {p.hasDefault
                        ? `, default ${fmtVal(p.defaultValue)}`
                        : ""}
                      {p.required ? " (required)" : ""}
                    </li>
                  ))}
                </ul>
              )}
              <p className="pg-hint">
                From the generator's declared schema (shown read-only here).
                Edit values in the Generator parameters (JSON) box below;
                omitted keys use these defaults.
              </p>
            </div>
          )}
          <label>
            Generator parameters (JSON)
            <textarea
              aria-label="Generator parameters (JSON)"
              data-testid="pg-generator-parameters"
              aria-describedby="pg-generator-parameters-hint"
              rows={2}
              value={generatorParameters}
              onChange={(e) => setGeneratorParameters(e.target.value)}
            />
            <span className="pg-hint" id="pg-generator-parameters-hint">
              JSON object; {"{}"} applies the generator's declared defaults
              (listed above when a generator is described). Edit values here;
              they are sent as-is. Note: in this browser panel the experiment
              step stops as not_run (not run yet) — running a generator happens
              on the native SDK/CLI lane.
            </span>
          </label>
          <label>
            Seed
            <input
              aria-label="Seed"
              inputMode="numeric"
              value={seed}
              onChange={(e) => setSeed(e.target.value)}
            />
          </label>
          <label>
            Origin
            <select
              aria-label="Origin"
              value={origin}
              onChange={(e) => setOrigin(e.target.value)}
            >
              <option value="Agent">Agent</option>
              <option value="Human">Human</option>
            </select>
          </label>
          <label>
            Actor
            <input
              aria-label="Actor"
              value={actor}
              onChange={(e) => setActor(e.target.value)}
            />
          </label>
          <button
            type="button"
            data-testid="pg-add-experiment"
            onClick={addExperimentAndPublish}
          >
            Add experiment + publish
          </button>
        </section>

        <section className="pg-builder" aria-label="Annotate">
          <h3>Annotate</h3>
          <label>
            Entity id
            <input
              aria-label="Entity id"
              data-testid="pg-entity-id"
              value={entityId}
              onChange={(e) => setEntityId(e.target.value)}
            />
          </label>
          <label>
            Note
            <input
              aria-label="Annotation note"
              value={annotationBody}
              onChange={(e) => setAnnotationBody(e.target.value)}
            />
          </label>
          <button
            type="button"
            data-testid="pg-add-annotate"
            onClick={addAnnotate}
          >
            Add annotate step
          </button>
        </section>

        <section className="pg-builder" aria-label="Playtest">
          <h3>Playtest</h3>
          <label>
            Replay JSON (advanced escape — paste)
            <textarea
              aria-label="Replay JSON"
              data-testid="pg-replay"
              aria-describedby="pg-replay-hint"
              rows={3}
              value={replayText}
              onChange={(e) => setReplayText(e.target.value)}
            />
            <span
              className="pg-hint"
              id="pg-replay-hint"
              data-testid="pg-replay-hint"
            >
              Advanced escape only: there is no replay selector (recordings are
              not project documents) — paste a recorded replay JSON to compose
              the step. The step verifies it in the browser against the
              reference Lab world over the TASK-369 replay bridge; identity in
              the diagnosis is by stable id, never by name.
            </span>
          </label>
          <label className="pg-check">
            <input
              type="checkbox"
              checked={proposeCorrection}
              onChange={(e) => setProposeCorrection(e.target.checked)}
            />
            Request a correction hypothesis on drift
          </label>
          <span className="pg-hint" data-testid="pg-correction-hint">
            A correction is only ever a staged proposal or a typed refusal based
            on a hypothesis — never applied here, and never proof of the cause.
          </span>
          <button
            type="button"
            data-testid="pg-add-playtest"
            onClick={addPlaytest}
          >
            Add playtest step
          </button>
        </section>
      </div>

      {snapshot && (
        <section
          className="pg-snapshot"
          data-testid="pg-snapshot-view"
          aria-label="Workspace snapshot"
        >
          <h3>Snapshot</h3>
          <p>
            Scene: {scene?.name ?? "(open document)"} · entities:{" "}
            {scene?.entity_count ?? "?"} · revision:{" "}
            {snapshot.document_revision}
          </p>
          <p>
            Pending proposals: {snapshot.pending_changes.length} · held
            experiments: {snapshot.experiments.length} · annotations:{" "}
            {snapshot.annotations.length}
          </p>
          {snapshot.pending_changes.length > 0 && (
            <ul className="pg-pending">
              {snapshot.pending_changes.map((cs) => (
                <li key={cs.id} data-testid={`pg-pending-${cs.id}`}>
                  <span>
                    {cs.id} — {cs.origin}/{cs.actor} ({cs.op_count} ops)
                  </span>
                  <button
                    type="button"
                    data-testid={`pg-preview-${cs.id}`}
                    disabled={busy}
                    onClick={() =>
                      runOneStep({ step: "preview_change", change_id: cs.id })
                    }
                  >
                    Preview
                  </button>
                  <button
                    type="button"
                    data-testid={`pg-apply-${cs.id}`}
                    disabled={busy}
                    onClick={() =>
                      runOneStep({ step: "apply_change", change_id: cs.id })
                    }
                  >
                    Apply
                  </button>
                  <button
                    type="button"
                    data-testid={`pg-reject-${cs.id}`}
                    disabled={busy}
                    onClick={() =>
                      runOneStep({ step: "reject_change", change_id: cs.id })
                    }
                  >
                    Reject
                  </button>
                </li>
              ))}
            </ul>
          )}
          {lastPublishedId && (
            <p className="pg-note">
              Last published proposal: {lastPublishedId}
            </p>
          )}
          {snapshot.not_run.length > 0 && (
            <details>
              <summary>
                Not run yet in this panel (declared NOT_RUN surfaces)
              </summary>
              <ul>
                {snapshot.not_run.map((line) => (
                  <li key={line}>{line}</li>
                ))}
              </ul>
            </details>
          )}
        </section>
      )}

      {report && (
        <section
          className="pg-report"
          data-testid="pg-report"
          aria-label="Flow report"
        >
          <h3>
            Report —{" "}
            {report.completed ? "completed" : "stopped at a failed step"}
          </h3>
          <ol>
            {report.steps.map((outcome) => (
              <li
                key={outcome.index}
                data-testid={`pg-step-${outcome.index}-${outcome.kind}`}
              >
                <span>
                  {outcome.index + 1}. {outcome.kind} — {statusLabel(outcome)}
                </span>
                {outcome.failure && (
                  <>
                    <p
                      className="pg-error"
                      data-testid={`pg-step-error-${outcome.index}`}
                    >
                      {stepFailureMessage(outcome)}
                    </p>
                    <details
                      data-testid={`pg-step-error-detail-${outcome.index}`}
                    >
                      <summary>Technical details for diagnostics</summary>
                      <pre>
                        {JSON.stringify(outcome.failure.error, null, 2)}
                      </pre>
                    </details>
                  </>
                )}
                {outcome.kind === "playtest" && outcome.detail != null && (
                  <PlaytestDetailSections
                    detail={outcome.detail}
                    index={outcome.index}
                  />
                )}
                {(outcome.kind === "preview_change" ||
                  outcome.kind === "apply_change") &&
                  outcome.detail != null && (
                    <StepDiffDetail
                      detail={outcome.detail}
                      index={outcome.index}
                      onJumpToEntity={onJumpToEntity}
                    />
                  )}
                {outcome.detail != null && (
                  <details data-testid={`pg-step-detail-${outcome.index}`}>
                    <summary>Technical details for diagnostics</summary>
                    <pre>{JSON.stringify(outcome.detail, null, 2)}</pre>
                  </details>
                )}
              </li>
            ))}
          </ol>
        </section>
      )}
    </section>
  );
}
