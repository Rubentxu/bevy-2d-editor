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
 * TASK-354: there is no playtest.verify/inspect WASM bridge —
 * the shared replay core (`crate::playtest` over
 * gameplay-runtime/bevy) is native-only, so the browser
 * playtest step stops typed `not_run`. The panel therefore
 * labels replay-JSON paste as an advanced escape (no project
 * replay selector can exist without a bridge) and renders any
 * playtest result that does carry a diagnosis as separated
 * facts / hypotheses / correction — never as proven cause.
 *
 * Composition, not duplication: proposals a flow publishes
 * are mirrored into the GUI pending book and appear in the
 * ChangeWorkbench tab (where they can also be reviewed and
 * approved with the existing workbench UI); the Apply /
 * Reject buttons below are one-step playground flows over
 * the same ChangeSet book, not a second approval surface.
 */

import { useCallback, useState } from "react";
import {
  getEditorGateway,
  type PlaygroundReport,
  type PlaygroundSnapshotGraphic,
  type PlaygroundStepOutcome,
} from "../services/EditorGateway";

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
  } else if (/not ready|not started|bridge.*not|engine.*not|wasm.*not/.test(text)) {
    message =
      "The editor hasn't finished loading yet. Wait a few seconds, then try again.";
  } else if (/invalid|parse|json|deserial|unexpected token/.test(text)) {
    message =
      "The data sent isn't valid (JSON or structure). Check the flow steps or pasted replay, then try again.";
  } else if (stepKind && /(unknown|unrecognized|unsupported)[^.]*\b(step|kind)\b/.test(text)) {
    message = `Step "${stepKind}" was not recognized by the playground core. Check the step type, then try again.`;
  } else if (/generator/.test(text) && /not found|unknown|not installed/.test(text)) {
    message =
      "That generator isn't installed in this project. Check the generator id (installed generators live under generators/<id>.generator.json), then try again.";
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

function stepFailureMessage(outcome: PlaygroundStepOutcome): string {
  return humanizeBridgeError(rawText(outcome.failure?.error), "step", outcome.kind)
    .message;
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

/**
 * TASK-354: structured rendering of a playtest step detail, in
 * three visually separated layers mirroring the native causal
 * diagnosis (`CausalDiagnosis::to_value`, playtest.rs). Renders
 * only fields actually present — on the browser lane the
 * playtest step stops typed `not_run` (failure, no detail), so
 * nothing here is simulated. Facts lead with the stable entity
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
  const correction = asRecord(d.correction) ??
    (diagnosis ? asRecord(diagnosis.correction) : null);
  const hypotheses =
    diagnosis && Array.isArray(diagnosis.hypotheses)
      ? diagnosis.hypotheses
      : [];
  const tick = observation?.tick ?? d.first_divergent_tick;
  const hasFacts =
    observation !== null || tick !== undefined || d.outcome === "diverged";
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
                <li>
                  Entity (stable id): {fmtVal(observation.entity_id)}
                </li>
                <li>
                  Name (display only, never identity):{" "}
                  {fmtVal(observation.entity_name)}
                </li>
                <li>
                  Field: {fmtVal(observation.difference_kind)}
                  {observation.axis !== undefined &&
                  observation.axis !== null
                    ? ` (axis ${fmtVal(observation.axis)})`
                    : ""}
                </li>
                <li>
                  Expected (recorded): {fmtVal(observation.expected)} ·
                  Observed (playback): {fmtVal(observation.actual)}
                </li>
              </>
            )}
            {factDetail && <li>{factDetail}</li>}
          </ul>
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
            {typeof correction.code === "string"
              ? ` · ${correction.code}`
              : ""}
          </p>
          {typeof correction.reason === "string" && (
            <p>{correction.reason}</p>
          )}
          {Array.isArray(correction.candidate_entity_ids) &&
            correction.candidate_entity_ids.length > 0 && (
              <p>
                Candidate stable ids:{" "}
                {correction.candidate_entity_ids.map(fmtVal).join(", ")}
              </p>
            )}
          <p className="pg-hint">
            A staged proposal follows from a supported hypothesis; it is
            not proof that the hypothesis is the cause. Review it in the
            Workbench before applying anything.
          </p>
        </div>
      )}
    </>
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

export default function PlaygroundPanel() {
  const [flowId, setFlowId] = useState("gui-flow-1");
  const [steps, setSteps] = useState<StepJson[]>([]);
  const [report, setReport] = useState<PlaygroundReport | null>(null);
  const [snapshot, setSnapshot] = useState<PlaygroundSnapshotGraphic | null>(null);
  const [error, setError] = useState<PanelError | null>(null);
  const [busy, setBusy] = useState(false);
  const [lastPublishedId, setLastPublishedId] = useState<string | null>(null);

  // Experiment builder fields (defaults mirror the proven
  // platformer fixture the native lane tests use).
  const [experimentId, setExperimentId] = useState("pg-exp");
  const [variantId, setVariantId] = useState("v43");
  // TASK-352: no generator.list/generator.describe bridge reaches
  // the GUI yet (editor-wasm exports only playground run/snapshot),
  // so the id stays typed; validate it visibly instead of faking a
  // pickable list. Parameters are raw JSON ({} = schema defaults).
  const [generatorId, setGeneratorId] = useState("gen.platformer.fragment");
  const [generatorParameters, setGeneratorParameters] = useState("{}");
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
    setSteps([
      { step: "discover", query: {} },
      { step: "snapshot" },
    ]);
    setReport(null);
    setError(null);
  };

  const addExperimentAndPublish = () => {
    const genId = generatorId.trim();
    if (!genId) {
      setError({
        message:
          "Experiment needs a generator id. Type the exact id of an installed generator (e.g. gen.platformer.fragment) — installed generators are stored under generators/<id>.generator.json.",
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
      if (parsed === null || typeof parsed !== "object" || Array.isArray(parsed)) {
        throw new Error("parameters must be a JSON object");
      }
      parameters = parsed as Record<string, unknown>;
    } catch (e) {
      setError({
        message:
          "Generator parameters must be a JSON object (e.g. {} or {\"platform_count\": 3}). Omitted keys use the generator's declared defaults.",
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
          "Playtest needs replay JSON. Paste a recorded replay document (advanced escape) — note the browser step stops typed not_run; replay verification runs on the native SDK/CLI/MCP lane.",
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

  return (
    <section className="pg-panel" data-testid="playground-panel" aria-label="Playground workspace">
      <header className="pg-header">
        <h2>Playground</h2>
        <p className="pg-subtitle">
          Compose a flow over the shared playground core (discover → experiment →
          publish → preview → apply/reject → annotate → playtest → snapshot). Published
          proposals also appear in the Workbench tab.
        </p>
      </header>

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
        <button type="button" data-testid="pg-starter" onClick={loadStarterFlow}>
          Starter flow
        </button>
        <button type="button" data-testid="pg-clear" onClick={() => setSteps([])}>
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
              onClick={() =>
                setSteps((prev) => prev.filter((_, j) => j !== i))
              }
            >
              ✕
            </button>
          </li>
        ))}
      </ol>
      {steps.length === 0 && (
        <p className="pg-empty">No steps yet — load the starter flow or add steps below.</p>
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
            <input aria-label="Experiment id" value={experimentId} onChange={(e) => setExperimentId(e.target.value)} />
          </label>
          <label>
            Variant id
            <input aria-label="Variant id" value={variantId} onChange={(e) => setVariantId(e.target.value)} />
          </label>
          <label>
            Generator id
            <input
              aria-label="Generator id"
              data-testid="pg-generator-id"
              aria-describedby="pg-generator-hint"
              placeholder="gen.platformer.fragment"
              value={generatorId}
              onChange={(e) => setGeneratorId(e.target.value)}
            />
            <span className="pg-hint" id="pg-generator-hint" data-testid="pg-generator-hint">
              Exact id of an installed generator (e.g. gen.platformer.fragment;
              installed under generators/&lt;id&gt;.generator.json). The GUI can't list
              or describe generators yet. On this browser lane the experiment step
              stops as typed not_run — generation runs on the SDK/CLI lane.
            </span>
          </label>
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
              JSON object; {"{}"} applies the generator's schema defaults. Not
              checked against its declared schema here (no generator.describe
              bridge yet).
            </span>
          </label>
          <label>
            Seed
            <input aria-label="Seed" inputMode="numeric" value={seed} onChange={(e) => setSeed(e.target.value)} />
          </label>
          <label>
            Origin
            <select aria-label="Origin" value={origin} onChange={(e) => setOrigin(e.target.value)}>
              <option value="Agent">Agent</option>
              <option value="Human">Human</option>
            </select>
          </label>
          <label>
            Actor
            <input aria-label="Actor" value={actor} onChange={(e) => setActor(e.target.value)} />
          </label>
          <button type="button" data-testid="pg-add-experiment" onClick={addExperimentAndPublish}>
            Add experiment + publish
          </button>
        </section>

        <section className="pg-builder" aria-label="Annotate">
          <h3>Annotate</h3>
          <label>
            Entity id
            <input aria-label="Entity id" data-testid="pg-entity-id" value={entityId} onChange={(e) => setEntityId(e.target.value)} />
          </label>
          <label>
            Note
            <input aria-label="Annotation note" value={annotationBody} onChange={(e) => setAnnotationBody(e.target.value)} />
          </label>
          <button type="button" data-testid="pg-add-annotate" onClick={addAnnotate}>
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
            <span className="pg-hint" id="pg-replay-hint" data-testid="pg-replay-hint">
              Advanced escape only: there is no replay selector or
              verify/inspect bridge in the browser yet — the shared replay
              core is native-only, so this step stops typed not_run here.
              Replay verification (playtest.verify / inspect) runs on the
              native SDK/CLI/MCP lane. Pasting only composes the step.
            </span>
          </label>
          <label className="pg-check">
            <input
              type="checkbox"
              checked={proposeCorrection}
              onChange={(e) => setProposeCorrection(e.target.checked)}
            />
            Request a correction hypothesis on drift (native lane only)
          </label>
          <span className="pg-hint" data-testid="pg-correction-hint">
            A correction is only ever a staged proposal or a typed refusal
            based on a hypothesis — never applied here, and never proof of
            the cause. On this browser lane the step stops not_run before
            any hypothesis exists.
          </span>
          <button type="button" data-testid="pg-add-playtest" onClick={addPlaytest}>
            Add playtest step
          </button>
        </section>
      </div>

      {snapshot && (
        <section className="pg-snapshot" data-testid="pg-snapshot-view" aria-label="Workspace snapshot">
          <h3>Snapshot</h3>
          <p>
            Scene: {scene?.name ?? "(open document)"} · entities:{" "}
            {scene?.entity_count ?? "?"} · revision: {snapshot.document_revision}
          </p>
          <p>
            Pending proposals: {snapshot.pending_changes.length} · held experiments:{" "}
            {snapshot.experiments.length} · annotations: {snapshot.annotations.length}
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
                    onClick={() => runOneStep({ step: "preview_change", change_id: cs.id })}
                  >
                    Preview
                  </button>
                  <button
                    type="button"
                    data-testid={`pg-apply-${cs.id}`}
                    disabled={busy}
                    onClick={() => runOneStep({ step: "apply_change", change_id: cs.id })}
                  >
                    Apply
                  </button>
                  <button
                    type="button"
                    data-testid={`pg-reject-${cs.id}`}
                    disabled={busy}
                    onClick={() => runOneStep({ step: "reject_change", change_id: cs.id })}
                  >
                    Reject
                  </button>
                </li>
              ))}
            </ul>
          )}
          {lastPublishedId && (
            <p className="pg-note">Last published proposal: {lastPublishedId}</p>
          )}
          {snapshot.not_run.length > 0 && (
            <details>
              <summary>Declared NOT_RUN surfaces</summary>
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
        <section className="pg-report" data-testid="pg-report" aria-label="Flow report">
          <h3>
            Report — {report.completed ? "completed" : "stopped at a failed step"}
          </h3>
          <ol>
            {report.steps.map((outcome) => (
              <li key={outcome.index} data-testid={`pg-step-${outcome.index}-${outcome.kind}`}>
                <span>
                  {outcome.index + 1}. {outcome.kind} — {outcome.status}
                </span>
                {outcome.failure && (
                  <>
                    <p className="pg-error" data-testid={`pg-step-error-${outcome.index}`}>
                      {stepFailureMessage(outcome)}
                    </p>
                    <details data-testid={`pg-step-error-detail-${outcome.index}`}>
                      <summary>Technical details for diagnostics</summary>
                      <pre>{JSON.stringify(outcome.failure.error, null, 2)}</pre>
                    </details>
                  </>
                )}
                {outcome.kind === "playtest" && outcome.detail != null && (
                  <PlaytestDetailSections
                    detail={outcome.detail}
                    index={outcome.index}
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
