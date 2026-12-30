/**
 * ScreenFlowPanel (TASK-778) — full-window screen-flow studio over the
 * shared StudioWindow route.
 *
 * Presentation only: every flow decision runs in Rust through the
 * `screen_flow_*` bridge (`editor_bevy::screen_flow` +
 * `screen_flow_session`): graph selection, transition edits, draft
 * validation with the broken-link origin, the save gate (a broken
 * draft never overwrites the saved config), reopen-from-saved, and
 * the keyboard preview stack (pause → settings → back → resume
 * keeps the root level and the focused item). The JSON on the wire
 * is the same `ScreenFlowConfig` contract the agent consumes.
 *
 * Preview keyboard: while the preview region holds focus, Escape /
 * ArrowDown / ArrowUp / Enter drive the Rust stack (the panel
 * claims those keys in the capture phase before StudioWindow's
 * Escape-to-leave handler).
 */

import {
  useCallback,
  useEffect,
  useRef,
  useState,
  type CSSProperties,
} from "react";
import { getBridgeFn } from "../services/EditorGateway";

interface ScreenItemView {
  id: string;
  action: string;
}

interface ScreenView {
  id: string;
  phase: string;
  items: ScreenItemView[];
}

interface TransitionView {
  from: string;
  event: string;
  to: string;
  kind: string;
}

interface ConfigView {
  root: string;
  screens: ScreenView[];
  transitions: TransitionView[];
  automatic: Array<{ from: string; to: string; kind: string }>;
}

interface ErrorView {
  kind: string;
  message: string;
  origin?: string;
  id?: string;
  from?: string;
  event?: string;
  screen?: string;
  item?: string;
}

interface PreviewView {
  stack: string[];
  top: string;
  phase: string;
  focused: string | null;
  depth: number;
  blocks_simulation: boolean;
  pending_action: string | null;
}

interface StateView {
  config: ConfigView;
  saved_config: ConfigView;
  selected: string;
  dirty: boolean;
  valid: boolean;
  validation_error: ErrorView | null;
  preview: PreviewView;
}

interface BridgeResult {
  ok: boolean;
  error?: ErrorView;
  state?: StateView;
}

const NAV_KINDS = ["push", "pop", "pop_to_root", "replace"];

function errorMessage(error: BridgeResult["error"]): string {
  if (!error) return "screen flow bridge error";
  return error.message ?? error.kind ?? "screen flow bridge error";
}

function parseResult(raw: unknown): BridgeResult {
  try {
    const parsed = typeof raw === "string" ? JSON.parse(raw) : raw;
    if (parsed && typeof parsed === "object") return parsed as BridgeResult;
  } catch {
    // fall through to the loud error below
  }
  return {
    ok: false,
    error: { kind: "unparsable", message: "unparsable screen flow bridge result" },
  };
}

function bridgeCall(name: string, ...args: unknown[]): BridgeResult {
  const fn = getBridgeFn(name);
  if (typeof fn !== "function") {
    return {
      ok: false,
      error: {
        kind: "unavailable",
        message: `screen flow bridge unavailable (${name})`,
      },
    };
  }
  try {
    return parseResult(fn(...args));
  } catch (error) {
    return {
      ok: false,
      error: {
        kind: "bridge_throw",
        message: error instanceof Error ? error.message : String(error),
      },
    };
  }
}

interface Props {
  onClose: () => void;
  onDraftDirtyChange?: (dirty: boolean) => void;
}

const panelStyle: CSSProperties = {
  flex: 1,
  minWidth: 0,
  minHeight: 0,
  display: "grid",
  gridTemplateColumns: "minmax(320px, 1.2fr) minmax(320px, 1fr)",
  gap: 16,
  padding: 16,
  overflow: "auto",
};

const cardStyle: CSSProperties = {
  border: "1px solid var(--color-border, #444)",
  borderRadius: 6,
  padding: 12,
  background: "var(--color-surface, #1e1e24)",
  display: "flex",
  flexDirection: "column",
  gap: 10,
};

const rowStyle: CSSProperties = {
  display: "flex",
  alignItems: "center",
  gap: 8,
};

const labelStyle: CSSProperties = {
  minWidth: 110,
  fontSize: 13,
};

export default function ScreenFlowPanel({
  onDraftDirtyChange,
}: Props) {
  const [state, setState] = useState<StateView | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const [saveOutcome, setSaveOutcome] = useState<"saved" | "blocked" | null>(
    null,
  );
  const [editFrom, setEditFrom] = useState<string>("");
  const [editEvent, setEditEvent] = useState<string>("");
  const [editTo, setEditTo] = useState<string>("");
  const [editKind, setEditKind] = useState<string>("push");
  const previewRef = useRef<HTMLDivElement>(null);
  const editorInitRef = useRef(false);

  const apply = useCallback(
    (res: BridgeResult): BridgeResult | null => {
      if (!res.ok) {
        setError(errorMessage(res.error));
        if (res.state) setState(res.state);
        return null;
      }
      setError(null);
      if (res.state) setState(res.state);
      return res;
    },
    [],
  );

  useEffect(() => {
    onDraftDirtyChange?.(false);
    const res = bridgeCall("screen_flow_get");
    if (res.ok && res.state) {
      setState(res.state);
    } else {
      setError(errorMessage(res.error));
    }
  }, [onDraftDirtyChange]);

  // Initialize the transition editor from the first declared edge.
  useEffect(() => {
    if (editorInitRef.current || !state) return;
    const first = state.config.transitions[0];
    if (first) {
      setEditFrom(first.from);
      setEditEvent(first.event);
      setEditTo(first.to);
      setEditKind(first.kind);
      editorInitRef.current = true;
    }
  }, [state]);

  const loadEdgeIntoEditor = (edge: TransitionView) => {
    setEditFrom(edge.from);
    setEditEvent(edge.event);
    setEditTo(edge.to);
    setEditKind(edge.kind);
  };

  const selectScreen = (screenId: string) => {
    setNotice(null);
    apply(bridgeCall("screen_flow_select", screenId));
  };

  const applyTransition = () => {
    setNotice(null);
    setSaveOutcome(null);
    const res = apply(
      bridgeCall(
        "screen_flow_set_transition",
        editFrom,
        editEvent,
        editTo.trim(),
        editKind,
      ),
    );
    if (res?.state) {
      setNotice(
        res.state.valid
          ? "Transición aplicada al borrador (válida)."
          : `Transición aplicada al borrador (inválida): ${res.state.validation_error?.message ?? ""}`,
      );
    }
  };

  const save = () => {
    const res = bridgeCall("screen_flow_save");
    if (res.state) setState(res.state);
    if (res.ok) {
      setError(null);
      setSaveOutcome("saved");
      setNotice("Flujo guardado.");
    } else {
      setSaveOutcome("blocked");
      setError(errorMessage(res.error));
      setNotice(
        `Escritura bloqueada: ${errorMessage(res.error)}`,
      );
    }
  };

  const reopen = () => {
    setSaveOutcome(null);
    const res = apply(bridgeCall("screen_flow_reopen"));
    if (res) setNotice("Borrador reabierto desde la configuración guardada.");
  };

  const previewEvent = useCallback(
    (event: string) => {
      const res = apply(bridgeCall("screen_flow_preview", event));
      if (!res) {
        // Typed preview refusals still return state; keep the
        // message visible without losing the stack readout.
        const raw = bridgeCall("screen_flow_get");
        if (raw.state) setState(raw.state);
      }
    },
    [apply],
  );

  // Preview keyboard: claim navigation keys only while the preview
  // region itself holds focus. Registered in the capture phase by
  // this (child) panel before StudioWindow's Escape-to-leave
  // listener, and stopped there so the scene behind never sees them.
  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      const region = previewRef.current;
      if (!region || document.activeElement !== region) return;
      const event =
        e.key === "Escape"
          ? "escape"
          : e.key === "ArrowDown"
            ? "focus_next"
            : e.key === "ArrowUp"
              ? "focus_prev"
              : e.key === "Enter"
                ? "activate"
                : null;
      if (!event) return;
      e.preventDefault();
      e.stopPropagation();
      e.stopImmediatePropagation();
      previewEvent(event);
    };
    window.addEventListener("keydown", onKeyDown, true);
    return () => window.removeEventListener("keydown", onKeyDown, true);
  }, [previewEvent]);

  const config = state?.config;
  const preview = state?.preview;
  const eventsForFrom = config
    ? Array.from(
        new Set(
          config.transitions
            .filter((t) => t.from === editFrom)
            .map((t) => t.event),
        ),
      )
    : [];

  return (
    <div data-testid="screen-flow-panel" style={panelStyle}>
      <div style={{ display: "flex", flexDirection: "column", gap: 14 }}>
        <section style={cardStyle} aria-label="Grafo de pantallas">
          <h2 style={{ margin: 0, fontSize: 14 }}>
            Grafo {config ? `(raíz: ${config.root})` : ""}
          </h2>
          {config?.screens.map((screen) => (
            <button
              key={screen.id}
              type="button"
              data-testid={`screen-flow-node-${screen.id}`}
              data-selected={state?.selected === screen.id ? "true" : "false"}
              onClick={() => selectScreen(screen.id)}
              style={{
                textAlign: "left",
                padding: "8px 10px",
                borderRadius: 6,
                border:
                  state?.selected === screen.id
                    ? "2px solid var(--color-accent, #7ab8ff)"
                    : "1px solid var(--color-border, #444)",
                background: "var(--color-bg, #15151b)",
                color: "inherit",
                cursor: "pointer",
              }}
            >
              <strong>{screen.id}</strong>
              <span style={{ opacity: 0.75, marginLeft: 8 }}>
                {screen.phase}
              </span>
              {screen.items.length > 0 && (
                <span style={{ display: "block", fontSize: 12, opacity: 0.85 }}>
                  {screen.items
                    .map((item) => `${item.id} → ${item.action}`)
                    .join(" · ")}
                </span>
              )}
            </button>
          ))}
        </section>

        <section style={cardStyle} aria-label="Transiciones">
          <h2 style={{ margin: 0, fontSize: 14 }}>Transiciones</h2>
          {config?.transitions.map((edge) => (
            <button
              key={`${edge.from}:${edge.event}`}
              type="button"
              data-testid={`screen-flow-edge-${edge.from}-${edge.event}`}
              data-from={edge.from}
              data-event={edge.event}
              data-to={edge.to}
              data-kind={edge.kind}
              onClick={() => loadEdgeIntoEditor(edge)}
              style={{
                textAlign: "left",
                padding: "6px 10px",
                fontFamily: "monospace",
                fontSize: 13,
              }}
            >
              {edge.from} —{edge.event}→ {edge.to} ({edge.kind})
            </button>
          ))}
        </section>
      </div>

      <div style={{ display: "flex", flexDirection: "column", gap: 14 }}>
        <section style={cardStyle} aria-label="Editar transición">
          <h2 style={{ margin: 0, fontSize: 14 }}>Editar transición</h2>
          <div style={rowStyle}>
            <label htmlFor="screen-flow-edit-from" style={labelStyle}>
              Desde
            </label>
            <select
              id="screen-flow-edit-from"
              data-testid="screen-flow-edit-from"
              value={editFrom}
              onChange={(e) => {
                const from = e.target.value;
                setEditFrom(from);
                const first = state?.config.transitions.find(
                  (t) => t.from === from,
                );
                if (first) loadEdgeIntoEditor(first);
              }}
            >
              {config?.screens.map((s) => (
                <option key={s.id} value={s.id}>
                  {s.id}
                </option>
              ))}
            </select>
          </div>
          <div style={rowStyle}>
            <label htmlFor="screen-flow-edit-event" style={labelStyle}>
              Evento
            </label>
            <select
              id="screen-flow-edit-event"
              data-testid="screen-flow-edit-event"
              value={editEvent}
              onChange={(e) => setEditEvent(e.target.value)}
            >
              {eventsForFrom.map((event) => (
                <option key={event} value={event}>
                  {event}
                </option>
              ))}
            </select>
          </div>
          <div style={rowStyle}>
            <label htmlFor="screen-flow-edit-to" style={labelStyle}>
              Destino
            </label>
            <input
              id="screen-flow-edit-to"
              data-testid="screen-flow-edit-to"
              type="text"
              value={editTo}
              list="screen-flow-screen-ids"
              onChange={(e) => setEditTo(e.target.value)}
            />
            <datalist id="screen-flow-screen-ids">
              {config?.screens.map((s) => (
                <option key={s.id} value={s.id} />
              ))}
            </datalist>
          </div>
          <div style={rowStyle}>
            <label htmlFor="screen-flow-edit-kind" style={labelStyle}>
              Tipo
            </label>
            <select
              id="screen-flow-edit-kind"
              data-testid="screen-flow-edit-kind"
              value={editKind}
              onChange={(e) => setEditKind(e.target.value)}
            >
              {NAV_KINDS.map((kind) => (
                <option key={kind} value={kind}>
                  {kind}
                </option>
              ))}
            </select>
          </div>
          <div style={rowStyle}>
            <button
              type="button"
              data-testid="screen-flow-apply-transition"
              onClick={applyTransition}
            >
              Aplicar transición
            </button>
            <button
              type="button"
              data-testid="screen-flow-save"
              onClick={save}
            >
              Guardar flujo
            </button>
            <button
              type="button"
              data-testid="screen-flow-reopen"
              onClick={reopen}
            >
              Reabrir guardado
            </button>
          </div>
          <div
            data-testid="screen-flow-validation"
            data-valid={state ? String(state.valid) : "false"}
            data-dirty={state ? String(state.dirty) : "false"}
            style={{ fontSize: 13 }}
          >
            {state?.valid
              ? "Válido"
              : `Inválido: ${state?.validation_error?.message ?? "sin detalle"}`}
          </div>
          {state && !state.valid && state.validation_error && (
            <div
              data-testid="screen-flow-validation-error"
              data-kind={state.validation_error.kind}
              data-origin={state.validation_error.origin ?? ""}
              style={{ fontSize: 13, color: "var(--color-danger, #ff8a8a)" }}
            >
              {state.validation_error.message}
            </div>
          )}
          <div
            data-testid="screen-flow-save-outcome"
            data-outcome={saveOutcome ?? "none"}
            style={{ fontSize: 13 }}
          >
            {saveOutcome === "saved"
              ? "Guardado"
              : saveOutcome === "blocked"
                ? "Escritura bloqueada"
                : ""}
          </div>
        </section>

        <section style={cardStyle} aria-label="Previsualización">
          <h2 style={{ margin: 0, fontSize: 14 }}>Previsualización</h2>
          <div
            ref={previewRef}
            tabIndex={0}
            data-testid="screen-flow-preview"
            data-stack={preview ? preview.stack.join("/") : ""}
            data-phase={preview?.phase ?? ""}
            data-focused={preview?.focused ?? ""}
            data-depth={preview ? String(preview.depth) : ""}
            data-top={preview?.top ?? ""}
            style={{
              padding: 12,
              borderRadius: 6,
              border: "1px solid var(--color-border, #444)",
              background: "var(--color-bg, #15151b)",
              outline: "none",
            }}
          >
            <div>
              Pila: {preview ? preview.stack.join(" → ") : "sin estado"}
            </div>
            <div>
              Fase: {preview?.phase ?? ""} · Foco:{" "}
              {preview?.focused ?? "—"} · Profundidad:{" "}
              {preview?.depth ?? ""}
            </div>
            <div style={{ fontSize: 12, opacity: 0.75 }}>
              Con el foco aquí: Escape · ↑ ↓ · Enter navegan con teclado.
            </div>
          </div>
          <div style={rowStyle}>
            <button
              type="button"
              data-testid="screen-flow-preview-escape"
              onClick={() => previewEvent("escape")}
            >
              Escape
            </button>
            <button
              type="button"
              data-testid="screen-flow-preview-focus-prev"
              onClick={() => previewEvent("focus_prev")}
            >
              ↑ foco
            </button>
            <button
              type="button"
              data-testid="screen-flow-preview-focus-next"
              onClick={() => previewEvent("focus_next")}
            >
              ↓ foco
            </button>
            <button
              type="button"
              data-testid="screen-flow-preview-activate"
              onClick={() => previewEvent("activate")}
            >
              Enter
            </button>
            <button
              type="button"
              data-testid="screen-flow-preview-reset"
              onClick={() => previewEvent("reset")}
            >
              Reiniciar preview
            </button>
          </div>
        </section>

        {(error || notice) && (
          <section style={cardStyle} aria-label="Avisos">
            {error && (
              <div data-testid="screen-flow-error" style={{ fontSize: 13 }}>
                {error}
              </div>
            )}
            {notice && (
              <div data-testid="screen-flow-notice" style={{ fontSize: 13 }}>
                {notice}
              </div>
            )}
          </section>
        )}
      </div>
    </div>
  );
}
