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
} from "../services/EditorGateway";

type StepJson = Record<string, unknown>;

function stepKind(step: StepJson): string {
  return typeof step.step === "string" ? step.step : "?";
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
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [lastPublishedId, setLastPublishedId] = useState<string | null>(null);

  // Experiment builder fields (defaults mirror the proven
  // platformer fixture the native lane tests use).
  const [experimentId, setExperimentId] = useState("pg-exp");
  const [variantId, setVariantId] = useState("v43");
  const [generatorId, setGeneratorId] = useState("gen.platformer.fragment");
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
      setError(result.error);
    }
  }, []);

  const runFlow = useCallback(
    async (flowSteps: StepJson[]) => {
      if (flowSteps.length === 0) {
        setError("Add at least one step before running the flow.");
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
          setError(result.error);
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
                generator_id: generatorId,
                seed: Number.isFinite(seedNum) ? seedNum : 0,
                parameters: {},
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
      setError("Annotate needs an entity id (from the snapshot or preview).");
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
      setError("Playtest needs replay JSON (recorded replay document text).");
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
        <p className="pg-error" role="alert" data-testid="pg-error">
          {error}
        </p>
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
            <input aria-label="Generator id" data-testid="pg-generator-id" value={generatorId} onChange={(e) => setGeneratorId(e.target.value)} />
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
            Replay JSON
            <textarea
              aria-label="Replay JSON"
              data-testid="pg-replay"
              rows={3}
              value={replayText}
              onChange={(e) => setReplayText(e.target.value)}
            />
          </label>
          <label className="pg-check">
            <input
              type="checkbox"
              checked={proposeCorrection}
              onChange={(e) => setProposeCorrection(e.target.checked)}
            />
            Propose correction on drift
          </label>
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
            <p className="pg-note">Last published: {lastPublishedId}</p>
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
                  <pre className="pg-error">{JSON.stringify(outcome.failure.error, null, 2)}</pre>
                )}
                {outcome.detail != null && (
                  <details>
                    <summary>detail</summary>
                    <pre>{JSON.stringify(outcome.detail, null, 2)?.slice(0, 4000)}</pre>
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
