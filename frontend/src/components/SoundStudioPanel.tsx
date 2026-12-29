/**
 * SoundStudioPanel (TASK-776) — full-window Sonido studio over the shared
 * StudioWindow route.
 *
 * Presentation only: every sound decision runs in Rust through the
 * `audio_studio_*` bridge (editor-model SoundRecipe/SoundStudioSession):
 * preset selection, seed, ADSR envelope validation, deterministic WAV
 * rendering, fingerprint report, preview transport state and the
 * test-pickup event programmer (tick + one emission per epoch, restart
 * opens a new epoch). React captures intent and, when the host reports an
 * output device, dispatches the Rust-rendered WAV through the browser Web
 * Audio adapter. Synthesis is never a listening claim: the panel always
 * shows the declared NOT_RUN audible status and surfaces the typed
 * `device_absent` limit whenever no output device is available.
 */

import {
  useCallback,
  useEffect,
  useRef,
  useState,
  type CSSProperties,
} from "react";
import { getBridgeFn } from "../services/EditorGateway";

interface SoundRecipeView {
  preset: string;
  seed: number;
  duration_ms: number;
  attack_ms: number;
  decay_ms: number;
  sustain_level: number;
  release_ms: number;
}

interface PcmSummaryView {
  channels: number;
  sample_rate_hz: number;
  sample_count: number;
  fingerprint: string;
}

type PreviewView =
  | { state: "stopped" }
  | { state: "playing"; tick: number; fingerprint: string };

interface EmissionView {
  event: string;
  tick: number;
  epoch: number;
  preset: string;
  seed: number;
  fingerprint: string;
  channels: number;
  sample_rate_hz: number;
  sample_count: number;
  output: "available" | "device_absent";
  audible: boolean;
  listening_verified: boolean;
  limit?: string | null;
}

interface SoundStateView {
  recipe: SoundRecipeView;
  presets: string[];
  output: "available" | "device_absent";
  output_limit?: string | null;
  tick: number;
  epoch: number;
  preview: PreviewView;
  emissions: EmissionView[];
  emission_count: number;
  report: PcmSummaryView | null;
  listening: { verified: boolean; status: string };
}

interface PreviewOutcomeView {
  status: "playing" | "stopped" | "device_absent";
  output: "available" | "device_absent";
  tick: number;
  report?: PcmSummaryView;
  listening_verified: boolean;
  limit?: string | null;
}

interface PickupOutcomeView {
  status: "emitted" | "duplicate_ignored";
  // Emitted carries the emission record (tick/epoch live inside it);
  // duplicate_ignored carries tick/first_tick at the top level.
  emission?: { tick: number; epoch: number };
  event?: string;
  tick?: number;
  epoch?: number;
  first_tick?: number;
  emission_count?: number;
}

interface RestartOutcomeView {
  previous_epoch: number;
  epoch: number;
  tick: number;
}

interface BridgeResult {
  ok: boolean;
  error?: string | { code?: string; message?: string };
  state?: SoundStateView;
  outcome?: PreviewOutcomeView | PickupOutcomeView | RestartOutcomeView;
  summary?: PcmSummaryView;
  wav_base64?: string;
}

const TEST_PICKUP_EVENT_ID = "pickup_test";

function errorMessage(error: BridgeResult["error"]): string {
  if (typeof error === "string") return error;
  if (error && typeof error === "object") {
    return error.message ?? error.code ?? "sound studio bridge error";
  }
  return "sound studio bridge error";
}

function parseResult(raw: unknown): BridgeResult {
  try {
    const parsed = typeof raw === "string" ? JSON.parse(raw) : raw;
    if (parsed && typeof parsed === "object") return parsed as BridgeResult;
  } catch {
    // fall through to the loud error below
  }
  return { ok: false, error: "unparsable sound studio bridge result" };
}

function bridgeCall(name: string, ...args: unknown[]): BridgeResult {
  const fn = getBridgeFn(name);
  if (typeof fn !== "function") {
    return { ok: false, error: `sound studio bridge unavailable (${name})` };
  }
  try {
    return parseResult(fn(...args));
  } catch (error) {
    return {
      ok: false,
      error: error instanceof Error ? error.message : String(error),
    };
  }
}

interface AudioWindow extends Window {
  AudioContext?: typeof AudioContext;
  webkitAudioContext?: typeof AudioContext;
}

/** Host audio-output probe (adapter fact, never a domain decision). */
function probeAudioOutput(): boolean {
  try {
    const w = window as AudioWindow;
    const Ctor = w.AudioContext ?? w.webkitAudioContext;
    if (typeof Ctor !== "function") return false;
    const ctx = new Ctor();
    const usable = ctx.state !== "closed";
    void ctx.close?.().catch(() => {});
    return usable;
  } catch {
    return false;
  }
}

function decodeBase64(base64: string): ArrayBuffer {
  const binary = atob(base64);
  const bytes = new Uint8Array(binary.length);
  for (let i = 0; i < binary.length; i += 1) {
    bytes[i] = binary.charCodeAt(i);
  }
  return bytes.buffer;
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
  gridTemplateColumns: "minmax(280px, 1fr) minmax(320px, 1.4fr)",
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

export default function SoundStudioPanel({
  onClose,
  onDraftDirtyChange,
}: Props) {
  const [state, setState] = useState<SoundStateView | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const [lastOutcome, setLastOutcome] = useState<PreviewOutcomeView | null>(
    null,
  );
  const audioCtxRef = useRef<AudioContext | null>(null);
  const sourceRef = useRef<AudioBufferSourceNode | null>(null);

  const stopBrowserAudio = useCallback(() => {
    try {
      sourceRef.current?.stop();
    } catch {
      // already stopped
    }
    sourceRef.current?.disconnect?.();
    sourceRef.current = null;
    const ctx = audioCtxRef.current;
    audioCtxRef.current = null;
    if (ctx) void ctx.close().catch(() => {});
  }, []);

  const playWavBase64 = useCallback((base64: string) => {
    try {
      const w = window as AudioWindow;
      const Ctor = w.AudioContext ?? w.webkitAudioContext;
      if (typeof Ctor !== "function") return false;
      const ctx = new Ctor();
      audioCtxRef.current = ctx;
      void ctx.resume().catch(() => {});
      const buffer = decodeBase64(base64);
      void ctx
        .decodeAudioData(buffer)
        .then((decoded) => {
          if (audioCtxRef.current !== ctx) return;
          const source = ctx.createBufferSource();
          source.buffer = decoded;
          source.connect(ctx.destination);
          sourceRef.current = source;
          source.start();
        })
        .catch(() => {});
      return true;
    } catch {
      return false;
    }
  }, []);

  useEffect(() => {
    onDraftDirtyChange?.(false);
    const probe = probeAudioOutput();
    const res = bridgeCall("audio_studio_set_output", probe);
    if (res.ok && res.state) {
      setState(res.state);
    } else {
      const fallback = bridgeCall("audio_studio_get");
      if (fallback.ok && fallback.state) setState(fallback.state);
      else setError(errorMessage(fallback.error ?? res.error));
    }
    return () => stopBrowserAudio();
  }, [onDraftDirtyChange, stopBrowserAudio]);

  const apply = useCallback((res: BridgeResult): BridgeResult | null => {
    if (!res.ok) {
      setError(errorMessage(res.error));
      return null;
    }
    setError(null);
    if (res.state) setState(res.state);
    return res;
  }, []);

  const selectPreset = (preset: string) => {
    setNotice(null);
    apply(bridgeCall("audio_studio_set_preset", preset));
  };

  const setSeed = (raw: string) => {
    if (raw === "") return;
    const value = Number(raw);
    if (!Number.isFinite(value) || value < 0) return;
    setNotice(null);
    apply(bridgeCall("audio_studio_set_seed", Math.trunc(value)));
  };

  const setEnvelopeField = (
    field: "attack_ms" | "decay_ms" | "sustain_level" | "release_ms",
    raw: string,
  ) => {
    if (!state || raw === "") return;
    const value = Number(raw);
    if (!Number.isFinite(value)) return;
    const recipe = { ...state.recipe };
    if (field === "sustain_level") {
      recipe.sustain_level = value;
    } else {
      recipe[field] = Math.max(0, Math.round(value));
    }
    setNotice(null);
    apply(
      bridgeCall(
        "audio_studio_set_envelope",
        recipe.attack_ms,
        recipe.decay_ms,
        recipe.sustain_level,
        recipe.release_ms,
      ),
    );
  };

  const play = () => {
    setNotice(null);
    const available = probeAudioOutput();
    const res = apply(bridgeCall("audio_studio_play", available));
    if (!res) return;
    const outcome = res.outcome as PreviewOutcomeView | undefined;
    setLastOutcome(outcome ?? null);
    if (outcome?.status === "playing" && res.wav_base64) {
      playWavBase64(res.wav_base64);
      setNotice(
        "Muestra enviada a la salida del host (escucha no verificada).",
      );
    } else if (outcome?.status === "device_absent") {
      setNotice(outcome.limit ?? "device_absent");
    }
  };

  const stop = () => {
    stopBrowserAudio();
    setNotice(null);
    const res = apply(bridgeCall("audio_studio_stop"));
    if (res) {
      setLastOutcome((res.outcome as PreviewOutcomeView | undefined) ?? null);
    }
  };

  const advanceTick = () => {
    setNotice(null);
    apply(bridgeCall("audio_studio_tick"));
  };

  const testPickup = () => {
    const available = probeAudioOutput();
    const res = apply(
      bridgeCall("audio_studio_test_pickup", available, TEST_PICKUP_EVENT_ID),
    );
    if (!res) return;
    const outcome = res.outcome as PickupOutcomeView | undefined;
    if (outcome?.status === "emitted") {
      setNotice(
        `Recogida de prueba emitida en tick ${outcome.emission?.tick ?? outcome.tick ?? 0} (una sola emisión).`,
      );
    } else if (outcome?.status === "duplicate_ignored") {
      setNotice(
        `Recogida duplicada ignorada en tick ${outcome.tick ?? 0}; primera emisión en tick ${outcome.first_tick ?? 0}.`,
      );
    }
  };

  const restart = () => {
    stopBrowserAudio();
    const res = apply(bridgeCall("audio_studio_restart"));
    if (!res) return;
    const outcome = res.outcome as RestartOutcomeView | undefined;
    setLastOutcome(null);
    setNotice(
      `Reinicio: época ${outcome?.epoch ?? 0}, tick ${outcome?.tick ?? 0}.`,
    );
  };

  const exportWav = () => {
    setNotice(null);
    const res = apply(bridgeCall("audio_studio_export"));
    if (!res?.wav_base64 || !state) return;
    const bytes = new Uint8Array(decodeBase64(res.wav_base64));
    const blob = new Blob([bytes], { type: "audio/wav" });
    const url = URL.createObjectURL(blob);
    const anchor = document.createElement("a");
    anchor.href = url;
    anchor.download = `sonido-${state.recipe.preset}-seed${state.recipe.seed}.wav`;
    anchor.click();
    window.setTimeout(() => URL.revokeObjectURL(url), 0);
  };

  const recipe = state?.recipe;
  const report = state?.report ?? null;

  return (
    <div data-testid="sound-studio-panel" style={panelStyle}>
      <div style={{ display: "flex", flexDirection: "column", gap: 14 }}>
        <section style={cardStyle} aria-label="Receta de sonido">
          <h2 style={{ margin: 0, fontSize: 14 }}>Receta</h2>
          {recipe && state && (
            <>
              <div style={rowStyle}>
                <label htmlFor="sound-preset" style={labelStyle}>
                  Preset
                </label>
                <select
                  id="sound-preset"
                  data-testid="sound-preset"
                  value={recipe.preset}
                  onChange={(e) => selectPreset(e.target.value)}
                >
                  {state.presets.map((slug) => (
                    <option key={slug} value={slug}>
                      {slug}
                    </option>
                  ))}
                </select>
              </div>
              <div style={rowStyle}>
                <label htmlFor="sound-seed" style={labelStyle}>
                  Semilla
                </label>
                <input
                  id="sound-seed"
                  data-testid="sound-seed"
                  type="number"
                  min={0}
                  step={1}
                  value={recipe.seed}
                  onChange={(e) => setSeed(e.target.value)}
                />
              </div>
              <div style={rowStyle}>
                <label htmlFor="sound-attack" style={labelStyle}>
                  Ataque (ms)
                </label>
                <input
                  id="sound-attack"
                  data-testid="sound-attack"
                  type="number"
                  min={0}
                  step={1}
                  value={recipe.attack_ms}
                  onChange={(e) =>
                    setEnvelopeField("attack_ms", e.target.value)
                  }
                />
              </div>
              <div style={rowStyle}>
                <label htmlFor="sound-decay" style={labelStyle}>
                  Decaimiento (ms)
                </label>
                <input
                  id="sound-decay"
                  data-testid="sound-decay"
                  type="number"
                  min={0}
                  step={1}
                  value={recipe.decay_ms}
                  onChange={(e) => setEnvelopeField("decay_ms", e.target.value)}
                />
              </div>
              <div style={rowStyle}>
                <label htmlFor="sound-sustain" style={labelStyle}>
                  Sostenido
                </label>
                <input
                  id="sound-sustain"
                  data-testid="sound-sustain"
                  type="number"
                  min={0}
                  max={1}
                  step={0.05}
                  value={recipe.sustain_level}
                  onChange={(e) =>
                    setEnvelopeField("sustain_level", e.target.value)
                  }
                />
              </div>
              <div style={rowStyle}>
                <label htmlFor="sound-release" style={labelStyle}>
                  Liberación (ms)
                </label>
                <input
                  id="sound-release"
                  data-testid="sound-release"
                  type="number"
                  min={0}
                  step={1}
                  value={recipe.release_ms}
                  onChange={(e) =>
                    setEnvelopeField("release_ms", e.target.value)
                  }
                />
              </div>
              <div data-testid="sound-duration" style={{ fontSize: 12 }}>
                Duración: {recipe.duration_ms} ms
              </div>
            </>
          )}
          {error && (
            <div
              data-testid="sound-error"
              role="alert"
              style={{ color: "#f66" }}
            >
              {error}
            </div>
          )}
        </section>

        <section style={cardStyle} aria-label="Muestra y escucha">
          <h2 style={{ margin: 0, fontSize: 14 }}>Muestra</h2>
          <div style={rowStyle}>
            <button
              type="button"
              data-testid="sound-play"
              onClick={play}
              disabled={!state}
            >
              Reproducir
            </button>
            <button
              type="button"
              data-testid="sound-stop"
              onClick={stop}
              disabled={!state}
            >
              Detener
            </button>
            <button
              type="button"
              data-testid="sound-export"
              onClick={exportWav}
              disabled={!state}
            >
              Exportar WAV
            </button>
          </div>
          <div
            data-testid="sound-preview-status"
            data-preview-state={state?.preview.state ?? "stopped"}
          >
            Vista previa: {state?.preview.state ?? "stopped"}
            {state?.preview.state === "playing"
              ? ` (tick ${state.preview.tick})`
              : ""}
          </div>
          <div
            data-testid="sound-preview-outcome"
            data-outcome={lastOutcome?.status ?? "none"}
          >
            Último resultado: {lastOutcome?.status ?? "none"}
            {lastOutcome?.limit ? ` — ${lastOutcome.limit}` : ""}
          </div>
          <div
            data-testid="sound-output-status"
            data-output={state?.output ?? "device_absent"}
          >
            Salida del host: {state?.output ?? "device_absent"}
          </div>
          <div data-testid="sound-limit" style={{ fontSize: 12 }}>
            {state?.output_limit ?? ""}
          </div>
          <div
            data-testid="sound-listening-status"
            data-listening-verified="false"
            style={{ fontSize: 12, opacity: 0.85 }}
          >
            Escucha: {state?.listening.status ?? "NOT_RUN audible"}
          </div>
        </section>

        <section style={cardStyle} aria-label="Recogida de prueba">
          <h2 style={{ margin: 0, fontSize: 14 }}>Recogida de prueba</h2>
          <div
            data-testid="sound-pickup-link"
            data-fingerprint={report?.fingerprint ?? ""}
            style={{ fontSize: 12 }}
          >
            Resultado vinculado: {recipe?.preset ?? "-"} / semilla{" "}
            {recipe?.seed ?? 0} / huella {report?.fingerprint ?? "-"}
          </div>
          <div style={rowStyle}>
            <button
              type="button"
              data-testid="sound-tick"
              onClick={advanceTick}
            >
              Avanzar tick
            </button>
            <button
              type="button"
              data-testid="sound-test-pickup"
              onClick={testPickup}
            >
              Probar recogida
            </button>
            <button type="button" data-testid="sound-restart" onClick={restart}>
              Reiniciar
            </button>
          </div>
          <div style={{ display: "flex", gap: 16, fontSize: 13 }}>
            <span data-testid="sound-tick-value" data-tick={state?.tick ?? 0}>
              tick {state?.tick ?? 0}
            </span>
            <span
              data-testid="sound-epoch-value"
              data-epoch={state?.epoch ?? 0}
            >
              época {state?.epoch ?? 0}
            </span>
            <span
              data-testid="sound-emission-count"
              data-count={state?.emission_count ?? 0}
            >
              emisiones {state?.emission_count ?? 0}
            </span>
          </div>
          <ul
            data-testid="sound-emissions"
            style={{ margin: 0, paddingLeft: 18, fontSize: 12 }}
          >
            {(state?.emissions ?? []).map((emission, index) => (
              <li
                key={`${emission.epoch}-${emission.event}-${index}`}
                data-testid={`sound-emission-${index}`}
                data-tick={emission.tick}
                data-epoch={emission.epoch}
                data-event={emission.event}
                data-fingerprint={emission.fingerprint}
                data-audible={String(emission.audible)}
                data-listening-verified={String(emission.listening_verified)}
              >
                {emission.event} · época {emission.epoch} · tick {emission.tick}{" "}
                · {emission.preset}/seed{emission.seed} · {emission.channels}ch
                · {emission.sample_rate_hz}Hz · {emission.sample_count} muestras
                · huella {emission.fingerprint} · salida {emission.output} ·
                escucha verificado={String(emission.listening_verified)}
                {emission.limit ? ` · ${emission.limit}` : ""}
              </li>
            ))}
          </ul>
          {notice && <div data-testid="sound-notice">{notice}</div>}
        </section>
      </div>

      <div style={{ display: "flex", flexDirection: "column", gap: 14 }}>
        <section style={cardStyle} aria-label="Informe WAV">
          <h2 style={{ margin: 0, fontSize: 14 }}>Informe WAV</h2>
          {report ? (
            <dl
              data-testid="sound-report"
              data-fingerprint={report.fingerprint}
              style={{
                margin: 0,
                display: "grid",
                gridTemplateColumns: "auto 1fr",
                gap: "4px 12px",
              }}
            >
              <dt>Canales</dt>
              <dd data-testid="sound-report-channels">{report.channels}</dd>
              <dt>Frecuencia</dt>
              <dd data-testid="sound-report-rate">
                {report.sample_rate_hz} Hz
              </dd>
              <dt>Muestras</dt>
              <dd data-testid="sound-report-samples">{report.sample_count}</dd>
              <dt>Huella</dt>
              <dd data-testid="sound-report-fingerprint">
                {report.fingerprint}
              </dd>
            </dl>
          ) : (
            <div>Sin informe</div>
          )}
        </section>
        <section style={cardStyle} aria-label="Ventana">
          <p style={{ margin: 0, fontSize: 12, opacity: 0.85 }}>
            Sonido a ventana completa sobre StudioWindow. La síntesis es
            determinista en Rust; la escucha real queda declarada como NOT_RUN
            audible y un dispositivo ausente se reporta como límite tipado.
          </p>
          <button type="button" data-testid="sound-back" onClick={onClose}>
            Volver
          </button>
        </section>
      </div>
    </div>
  );
}
