/**
 * AnimationClipSection (TASK-59) — minimal authoring surface for animation
 * clips over a regular atlas, inside the Inspector next to the Sprite2D the
 * clip binds to.
 *
 * A clip is a named scene-level definition: atlas image (defaults to the
 * sprite's own asset), frame rectangles generated from a regular grid
 * (tile size / columns / spacing / frame count, mirroring TilesetMetadata),
 * a per-frame duration and a loop flag. Creating a clip also binds it to the
 * selected entity's Sprite2D (`clip` + `clip_auto_play` values); playback
 * itself runs in the preview (Play mode auto-play, or the Play/Stop buttons
 * here) and stopping restores the authored sprite.
 *
 * All writes go through the WASM bridge (`upsert_animation_clip`,
 * `set_sprite_animation_clip`); success emits `bevy-scene-changed` so the
 * scene snapshot refreshes immediately.
 *
 * Markers (TASK-66): the bound clip's timed markers (`AnimationMarker`,
 * TASK-60 emission semantics) are authored here — create with name + ms,
 * edit inline, delete — by upserting the whole clip definition with the
 * updated `markers` list (same channel as clip creation; the bridge
 * revalidates name uniqueness and in-cycle times, and every rejection is
 * shown in the status line, never console-only).
 *
 * TASK-82: recreating an existing name preserves its markers that still
 * fit the new cycle (reported in the status line); the bound clip can be
 * deleted from the select (entities the backend reports as linked are
 * named in a warning); Play/Pause/Resume/Seek drive the existing bridge
 * playback intents and the live frame/time/last-marker state from
 * `get_animation_state` is shown and polled here.
 *
 * TASK-94: the bound clip can be renamed in place (draft input + Rename
 * button, same Save-draft pattern as marker rows): the bridge renames
 * the definition preserving frames/markers/settings and updates every
 * by-name Sprite2D/instance binding, reporting them in the status line.
 * An empty or already-taken name is a visible error and changes nothing;
 * logic `actuator.set_animation` nodes in the loaded logic graph still
 * naming the old clip are reported as a warning (separate assets, never
 * silently rewritten).
 *
 * TASK-767: opening the bound clip shows its frames (one row per
 * atlas rect, in playback order) next to its markers. TASK-822/E3-01:
 * frame rows also edit per-frame exposure in 60 Hz ticks and reorder
 * frames (whole-definition upsert, bridge revalidates). These are
 * sprite clips only — skeleton bone clips live in the Rigging Studio,
 * and neither surface offers the other's clips.
 */

import { useCallback, useEffect, useRef, useState } from "react";
import { getEditorGateway } from "../../services/EditorGateway";
import InspectorSection from "../InspectorSection";
import type {
  AnimationClip,
  AnimationMarker,
  AtlasRect,
} from "../../hooks/useSceneState";

export interface AnimationClipSectionProps {
  /** Stable id of the inspected authored entity. */
  entityId: string;
  /** The entity's Sprite2D asset reference (the default atlas). */
  spriteAsset: string;
  /** Clip currently bound on the entity's Sprite2D ("" when none). */
  currentClip: string;
  /** Scene-level clip definitions. */
  clips: AnimationClip[];
  /** Instance children cannot be rebound from the scene document. */
  disabled?: boolean;
}

// TASK-822/E3-01: exposures are authored in 60 Hz ticks (3 ticks =
// 50 ms, 9 ticks = 150 ms) and persisted in ms, mirroring the Rust
// model (`ticks_to_ms`/`ms_to_ticks` in animation_clip.rs). A clip
// without `frame_durations_ms` is legacy-uniform: every frame uses
// `frame_duration_ms` exactly — never an averaged value.
const TICKS_PER_SECOND = 60;
const MIN_FRAME_TICKS = 1;
const MAX_FRAME_TICKS = 120;

function ticksToMs(ticks: number): number {
  return Math.round((ticks * 1000) / TICKS_PER_SECOND);
}

function msToTicks(ms: number): number {
  return Math.round((ms * TICKS_PER_SECOND) / 1000);
}

function effectiveDurationsMs(def: AnimationClip): number[] {
  return def.frames.map(
    (_, i) => def.frame_durations_ms?.[i] ?? def.frame_duration_ms,
  );
}

function cycleMsOf(def: AnimationClip): number {
  return effectiveDurationsMs(def).reduce((sum, ms) => sum + ms, 0);
}

function frameIndexAtMs(def: AnimationClip, elapsedMs: number): number | null {
  if (def.frames.length === 0) {
    return null;
  }
  const durations = effectiveDurationsMs(def);
  const cycle = durations.reduce((sum, ms) => sum + ms, 0);
  if (cycle <= 0) {
    return 0;
  }
  const shown = def.loop ? elapsedMs % cycle : Math.min(elapsedMs, cycle - 1);
  let start = 0;
  for (let i = 0; i < durations.length; i++) {
    if (shown < start + durations[i]) {
      return i;
    }
    start += durations[i];
  }
  return durations.length - 1;
}

function regularGridFrames(
  tileW: number,
  tileH: number,
  columns: number,
  spacing: number,
  frameCount: number,
): AtlasRect[] {
  const cols = Math.max(1, Math.floor(columns) || 1);
  const frames: AtlasRect[] = [];
  for (let i = 0; i < frameCount; i++) {
    frames.push({
      x: (i % cols) * (tileW + spacing),
      y: Math.floor(i / cols) * (tileH + spacing),
      w: tileW,
      h: tileH,
    });
  }
  return frames;
}

function parseResult(raw: unknown): { ok: boolean; error?: string } {
  try {
    const parsed = typeof raw === "string" ? JSON.parse(raw) : raw;
    return parsed ?? { ok: false, error: "empty bridge result" };
  } catch {
    return { ok: false, error: String(raw) };
  }
}

function notifySceneChanged(): void {
  window.dispatchEvent(new Event("bevy-scene-changed"));
}

// TASK-70: Play/Stop queue a playback intent in the preview runtime and
// return no result, so the section confirms the outcome by polling the
// live playback state (`get_animation_state`) instead of assuming the
// click took effect. A bridge throw or a state that never arrives within
// the deadline is reported in the same clip-status line as create/assign.
// TASK-340: this is a bounded confirm loop after a user action (≤5 s),
// not idle polling — the steady-state display below resyncs at ≥1 s.
const PLAYBACK_CONFIRM_TIMEOUT_MS = 5000;
const PLAYBACK_CONFIRM_STEP_MS = 100;

function sleep(ms: number): Promise<void> {
  return new Promise((resolve) => setTimeout(resolve, ms));
}

function playbackErrorText(e: unknown): string {
  return e instanceof Error ? e.message : String(e);
}

// TASK-82: full live state behind `get_animation_state` (preview_runtime):
// frame index, elapsed time, playing/finished flags and the most recently
// crossed marker. The section polls it while a clip is bound so the
// displayed frame/time/last-marker track real playback (pause freezes
// them, seek teleports the clock, resume continues).
interface PlaybackState {
  clip: string | null;
  playing: boolean;
  finished: boolean;
  frame_index: number | null;
  elapsed_ms: number;
  marker_fires: number;
  last_marker: string | null;
}

interface MarkerRowProps {
  marker: AnimationMarker;
  disabled?: boolean;
  onSave: (originalName: string, draftName: string, draftMs: string) => void;
  onDelete: (name: string) => void;
}

/**
 * One authored marker row (TASK-66): static text for the persisted
 * name/time plus inline draft inputs for editing. The parent keys rows by
 * `name:elapsed_ms`, so a successful save remounts the row with the new
 * persisted values while typing never fights a prop update.
 */
function MarkerRow({ marker, disabled, onSave, onDelete }: MarkerRowProps) {
  const [draftName, setDraftName] = useState(marker.name);
  const [draftMs, setDraftMs] = useState(String(marker.elapsed_ms));
  return (
    <div data-testid={`clip-marker-row-${marker.name}`}>
      <span data-testid={`clip-marker-text-${marker.name}`}>
        {marker.name} at {marker.elapsed_ms} ms
      </span>{" "}
      <label>
        Name{" "}
        <input
          type="text"
          value={draftName}
          onChange={(e) => setDraftName(e.target.value)}
          disabled={disabled}
          data-testid={`clip-marker-edit-name-${marker.name}`}
        />
      </label>{" "}
      <label>
        ms{" "}
        <input
          type="number"
          min="0"
          value={draftMs}
          onChange={(e) => setDraftMs(e.target.value)}
          disabled={disabled}
          data-testid={`clip-marker-edit-ms-${marker.name}`}
        />
      </label>{" "}
      <button
        type="button"
        onClick={() => onSave(marker.name, draftName, draftMs)}
        disabled={disabled}
        data-testid={`clip-marker-save-${marker.name}`}
      >
        Save
      </button>{" "}
      <button
        type="button"
        onClick={() => onDelete(marker.name)}
        disabled={disabled}
        data-testid={`clip-marker-delete-${marker.name}`}
      >
        Delete
      </button>
    </div>
  );
}

interface FrameRowProps {
  frame: AtlasRect;
  index: number;
  /** Effective exposure in ms; the ticks draft seeds from it. */
  exposureMs: number;
  frameCount: number;
  disabled?: boolean;
  onSetTicks: (index: number, rawTicks: string) => void;
  onMove: (index: number, direction: -1 | 1) => void;
}

// TASK-822/E3-01: one editable frame row — atlas rect (unchanged
// TASK-767 text), exposure in 60 Hz ticks, and reorder arrows. The
// parent key includes the exposure so a bridge refresh re-seeds the
// draft instead of fighting the author's typing.
function FrameRow({
  frame,
  index,
  exposureMs,
  frameCount,
  disabled,
  onSetTicks,
  onMove,
}: FrameRowProps) {
  const [draftTicks, setDraftTicks] = useState(String(msToTicks(exposureMs)));
  return (
    <div data-testid={`clip-frame-row-${index}`}>
      Frame {index}: x={frame.x} y={frame.y} w={frame.w} h={frame.h} (
      {exposureMs} ms){" "}
      <button
        type="button"
        onClick={() => onMove(index, -1)}
        disabled={disabled || index === 0}
        data-testid={`clip-frame-left-${index}`}
        aria-label={`Move frame ${index} earlier`}
      >
        ◀
      </button>{" "}
      <button
        type="button"
        onClick={() => onMove(index, 1)}
        disabled={disabled || index === frameCount - 1}
        data-testid={`clip-frame-right-${index}`}
        aria-label={`Move frame ${index} later`}
      >
        ▶
      </button>{" "}
      <label>
        Ticks{" "}
        <input
          type="number"
          min={MIN_FRAME_TICKS}
          max={MAX_FRAME_TICKS}
          value={draftTicks}
          onChange={(e) => setDraftTicks(e.target.value)}
          disabled={disabled}
          data-testid={`clip-frame-ticks-input-${index}`}
        />
      </label>{" "}
      <button
        type="button"
        onClick={() => onSetTicks(index, draftTicks)}
        disabled={disabled}
        data-testid={`clip-frame-ticks-set-${index}`}
      >
        Set ticks
      </button>
    </div>
  );
}

export default function AnimationClipSection({
  entityId,
  spriteAsset,
  currentClip,
  clips,
  disabled = false,
}: AnimationClipSectionProps) {
  const [name, setName] = useState(currentClip || "idle");
  const [tileW, setTileW] = useState("64");
  const [tileH, setTileH] = useState("64");
  const [columns, setColumns] = useState("3");
  const [spacing, setSpacing] = useState("0");
  const [frameCount, setFrameCount] = useState("4");
  const [duration, setDuration] = useState("200");
  const [loop, setLoop] = useState(true);
  const [autoPlay, setAutoPlay] = useState(true);
  const [status, setStatus] = useState<string | null>(null);
  // Direct bridge writes do not move the kernel revision token, so the React
  // scene snapshot can lag behind clip writes. The section therefore reads
  // the authoritative clip list (and tracks its own binding) from the bridge
  // on mount/entity change and after every successful mutation.
  const [localClips, setLocalClips] = useState<AnimationClip[]>(clips);
  const [boundClip, setBoundClip] = useState(currentClip);
  const [playbackState, setPlaybackState] = useState<PlaybackState | null>(
    null,
  );
  // TASK-340: last bridge-read playback state + read time. The live
  // display ticks locally every 200 ms by projecting this snapshot
  // forward (the same presentation-clock pattern RigStudioPanel
  // uses); the bridge is re-read only at the ≥1 s resync cadence
  // below, replacing the former 200 ms WASM poll. Marker fields lag
  // the bridge by at most one resync window.
  const bridgePlaybackRef = useRef<{
    state: PlaybackState;
    readAt: number;
  } | null>(null);
  const applyBridgePlayback = useCallback((state: PlaybackState | null) => {
    bridgePlaybackRef.current = state
      ? { state, readAt: performance.now() }
      : null;
    setPlaybackState(state);
  }, []);
  const [seekMs, setSeekMs] = useState("0");

  // TASK-329/TASK-723: read the bridge registry through the gateway,
  // never window.* or engine-bridge directly.
  // eslint-disable-next-line @typescript-eslint/no-explicit-any
  const bridge = (): any => getEditorGateway().bridge as any;

  const readBridgeClips = useCallback((): AnimationClip[] | null => {
    try {
      const raw = bridge().get_animation_clips?.();
      const parsed = typeof raw === "string" ? JSON.parse(raw) : raw;
      return Array.isArray(parsed) ? (parsed as AnimationClip[]) : null;
    } catch {
      return null;
    }
  }, []);

  const refreshClips = useCallback(() => {
    const fresh = readBridgeClips();
    if (fresh) setLocalClips(fresh);
    // Bridge unavailable (tests/native): fall back to the prop list.
  }, [readBridgeClips]);

  useEffect(() => {
    // TASK-82: the prop snapshot can lag direct bridge writes (see the
    // localClips note above), so re-read this entity's authoritative
    // Sprite2D `clip` binding from the bridge snapshot when present.
    // Without this, returning to an entity bound through the bridge
    // showed it as unbound and disabled clip actions (e.g. Delete).
    let bridgeBound: string | null = null;
    try {
      const raw = bridge().get_scene_snapshot?.();
      const snap = typeof raw === "string" ? JSON.parse(raw) : raw;
      const entity = (snap?.entities ?? []).find(
        (e: any) => e?.id === entityId,
      );
      const sprite = (entity?.components ?? []).find(
        (c: any) => c?.type_id === "editor.Sprite2D",
      );
      if (sprite) {
        bridgeBound =
          typeof sprite.values?.clip === "string" ? sprite.values.clip : "";
      }
    } catch {
      bridgeBound = null;
    }
    setBoundClip(bridgeBound ?? currentClip);
    applyBridgePlayback(null);
    refreshClips();
    // Only on entity change: props are the stale-by-design seed.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [entityId]);

  const readPlaybackState = useCallback((): PlaybackState | null => {
    try {
      const raw = bridge().get_animation_state?.(entityId);
      if (raw == null) return null;
      const parsed = typeof raw === "string" ? JSON.parse(raw) : raw;
      if (!parsed || typeof parsed !== "object") return null;
      return {
        clip: typeof parsed.clip === "string" ? parsed.clip : null,
        playing: parsed.playing === true,
        finished: parsed.finished === true,
        frame_index:
          typeof parsed.frame_index === "number" ? parsed.frame_index : null,
        elapsed_ms:
          typeof parsed.elapsed_ms === "number" ? parsed.elapsed_ms : 0,
        marker_fires:
          typeof parsed.marker_fires === "number" ? parsed.marker_fires : 0,
        last_marker:
          typeof parsed.last_marker === "string" ? parsed.last_marker : null,
      };
    } catch {
      return null;
    }
  }, [entityId]);

  const boundClipDef = localClips.find((clip) => clip.name === boundClip);
  const boundMarkers: AnimationMarker[] = boundClipDef?.markers ?? [];
  const cycleMs = boundClipDef ? cycleMsOf(boundClipDef) : 0;

  // TASK-340: bridge resync cadence for the playback display (was a
  // 200 ms WASM poll). Between resyncs the 200 ms tick is a purely
  // local presentation clock projecting the last bridge snapshot
  // forward — pause/seek/resume handlers below re-read the bridge
  // immediately through applyBridgePlayback, so their displays stay
  // exact; only external playback changes wait ≤1 s for the resync.
  const PLAYBACK_RESYNC_MS = 1000;
  const projectPlayback = (
    base: PlaybackState,
    readAt: number,
    def: AnimationClip | undefined,
  ): PlaybackState => {
    if (!base.playing || base.finished || !def || def.frames.length === 0) {
      return base;
    }
    // TASK-822: project over per-frame exposures (legacy-uniform
    // clips walk identical durations, so their display is unchanged).
    const cycle = cycleMsOf(def);
    if (cycle <= 0) {
      return base;
    }
    const elapsed = base.elapsed_ms + (performance.now() - readAt);
    if (!def.loop && elapsed >= cycle) {
      return {
        ...base,
        playing: false,
        finished: true,
        elapsed_ms: cycle,
        frame_index: def.frames.length - 1,
      };
    }
    const shown = def.loop ? elapsed % cycle : elapsed;
    return {
      ...base,
      elapsed_ms: shown,
      frame_index: frameIndexAtMs(def, shown) ?? base.frame_index,
    };
  };
  const samePlayback = (
    a: PlaybackState | null,
    b: PlaybackState | null,
  ): boolean =>
    a === b ||
    (a !== null &&
      b !== null &&
      a.clip === b.clip &&
      a.playing === b.playing &&
      a.finished === b.finished &&
      a.frame_index === b.frame_index &&
      a.elapsed_ms === b.elapsed_ms &&
      a.marker_fires === b.marker_fires &&
      a.last_marker === b.last_marker);

  // TASK-82: keep the displayed frame/time/last-marker tracking live
  // playback while a clip is bound (pause freezes the values, seek jumps
  // them, resume advances again). Polling stops on unbind/unmount.
  useEffect(() => {
    if (!boundClip) {
      applyBridgePlayback(null);
      return;
    }
    const tick = () => {
      const now = performance.now();
      const cached = bridgePlaybackRef.current;
      if (!cached || now - cached.readAt >= PLAYBACK_RESYNC_MS) {
        const fresh = readPlaybackState();
        if (fresh) {
          bridgePlaybackRef.current = { state: fresh, readAt: now };
          setPlaybackState((prev) =>
            samePlayback(prev, fresh) ? prev : fresh,
          );
          return;
        }
        if (!cached) return;
      }
      if (cached) {
        const projected = projectPlayback(
          cached.state,
          cached.readAt,
          boundClipDef,
        );
        setPlaybackState((prev) =>
          samePlayback(prev, projected) ? prev : projected,
        );
      }
    };
    tick();
    const timer = setInterval(tick, 200);
    return () => clearInterval(timer);
    // boundClipDef: projection timing follows the bound definition.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [boundClip, entityId, readPlaybackState, boundClipDef]);

  // TASK-94: rename draft for the bound clip, seeded from the persisted
  // binding (marker-row pattern: typing never fights a prop update, the
  // draft re-seeds only when the bound clip itself changes).
  const [renameDraft, setRenameDraft] = useState(currentClip);
  useEffect(() => {
    setRenameDraft(boundClip);
  }, [boundClip, entityId]);

  // Marker create-form drafts (TASK-66). Markers belong to the bound clip;
  // inherited scenes without any simply carry an empty list.
  const [markerName, setMarkerName] = useState("");
  const [markerMs, setMarkerMs] = useState("0");

  // Client-side mirror of the model rules (`AnimationClip::validate`):
  // non-empty name, unique within the clip, `0 <= elapsed_ms < cycle`.
  // The bridge revalidates on upsert; rejected values never reach it.
  const validateMarker = (
    rawName: string,
    rawMs: string,
    excludeName?: string,
  ): { name: string; ms: number } | { error: string } => {
    const trimmed = rawName.trim();
    if (!trimmed) {
      return { error: "Marker name must not be empty." };
    }
    const ms = Number(rawMs);
    if (
      rawMs.trim() === "" ||
      !Number.isFinite(ms) ||
      !Number.isInteger(ms) ||
      ms < 0
    ) {
      return {
        error: "Marker time must be a whole number of milliseconds, 0 or more.",
      };
    }
    if (cycleMs <= 0) {
      return {
        error:
          "Clip cycle duration is zero; fix the clip frames or frame duration before adding markers.",
      };
    }
    if (ms >= cycleMs) {
      return {
        error: `Marker at ${ms} ms is outside the clip cycle (must be less than ${cycleMs} ms).`,
      };
    }
    const duplicate = boundMarkers.some(
      (m) => m.name.trim() === trimmed && m.name !== excludeName,
    );
    if (duplicate) {
      return {
        error: `A marker named "${trimmed}" already exists in clip "${boundClip}".`,
      };
    }
    return { name: trimmed, ms };
  };

  const persistMarkers = (
    nextMarkers: AnimationMarker[],
    successMessage: string,
  ): boolean => {
    if (!boundClipDef) {
      setStatus("Bind a clip first to edit its markers.");
      return false;
    }
    const updated: AnimationClip = { ...boundClipDef, markers: nextMarkers };
    const result = parseResult(
      bridge().upsert_animation_clip(JSON.stringify(updated)),
    );
    if (!result.ok) {
      setStatus(`Marker update failed: ${result.error ?? "unknown error"}`);
      return false;
    }
    setStatus(successMessage);
    refreshClips();
    notifySceneChanged();
    return true;
  };

  const handleAddMarker = () => {
    if (!boundClipDef) {
      setStatus("Bind a clip first to add markers to it.");
      return;
    }
    const validated = validateMarker(markerName, markerMs);
    if ("error" in validated) {
      setStatus(validated.error);
      return;
    }
    const added = persistMarkers(
      [...boundMarkers, { name: validated.name, elapsed_ms: validated.ms }],
      `Marker "${validated.name}" added at ${validated.ms} ms to clip "${boundClip}"`,
    );
    if (added) {
      setMarkerName("");
      setMarkerMs("0");
    }
  };

  const handleSaveMarker = (
    originalName: string,
    draftName: string,
    draftMs: string,
  ) => {
    if (!boundClipDef) {
      setStatus("Bind a clip first to edit its markers.");
      return;
    }
    const validated = validateMarker(draftName, draftMs, originalName);
    if ("error" in validated) {
      setStatus(validated.error);
      return;
    }
    const next = boundMarkers.map((m) =>
      m.name === originalName
        ? { name: validated.name, elapsed_ms: validated.ms }
        : m,
    );
    persistMarkers(
      next,
      `Marker "${validated.name}" saved at ${validated.ms} ms`,
    );
  };

  // TASK-822/E3-01: whole-definition upsert for frame edits (same
  // channel as markers). The bridge revalidates exposures (1..=120
  // ticks), frame bounds and marker cycle fit; every rejection is
  // shown in the status line, never console-only.
  const persistClipDef = (
    updated: AnimationClip,
    successMessage: string,
  ): boolean => {
    const result = parseResult(
      bridge().upsert_animation_clip(JSON.stringify(updated)),
    );
    if (!result.ok) {
      setStatus(`Frame update failed: ${result.error ?? "unknown error"}`);
      return false;
    }
    setStatus(successMessage);
    refreshClips();
    notifySceneChanged();
    return true;
  };

  const handleSetFrameTicks = (index: number, rawTicks: string) => {
    if (!boundClipDef) {
      setStatus("Bind a clip first to edit its frames.");
      return;
    }
    const ticks = Number(rawTicks);
    if (
      rawTicks.trim() === "" ||
      !Number.isFinite(ticks) ||
      !Number.isInteger(ticks) ||
      ticks < MIN_FRAME_TICKS ||
      ticks > MAX_FRAME_TICKS
    ) {
      setStatus(
        `Exposure for frame ${index} must be a whole number of ticks from ${MIN_FRAME_TICKS} to ${MAX_FRAME_TICKS}.`,
      );
      return;
    }
    // Materialize every frame's exact current exposure first: other
    // frames keep their values, nothing is averaged (AC5).
    const durations = effectiveDurationsMs(boundClipDef);
    durations[index] = ticksToMs(ticks);
    persistClipDef(
      { ...boundClipDef, frame_durations_ms: durations },
      `Frame ${index} exposure set to ${ticks} ticks (${durations[index]} ms) in clip "${boundClip}"`,
    );
  };

  const handleMoveFrame = (index: number, direction: -1 | 1) => {
    if (!boundClipDef) {
      setStatus("Bind a clip first to edit its frames.");
      return;
    }
    const target = index + direction;
    if (target < 0 || target >= boundClipDef.frames.length) {
      return;
    }
    const frames = [...boundClipDef.frames];
    const [moved] = frames.splice(index, 1);
    frames.splice(target, 0, moved);
    const durations = effectiveDurationsMs(boundClipDef);
    const [movedDuration] = durations.splice(index, 1);
    durations.splice(target, 0, movedDuration);
    persistClipDef(
      { ...boundClipDef, frames, frame_durations_ms: durations },
      `Frame ${index} moved to ${target} in clip "${boundClip}"`,
    );
  };

  const handleDeleteMarker = (markerToDelete: string) => {
    if (!boundClipDef) {
      setStatus("Bind a clip first to edit its markers.");
      return;
    }
    persistMarkers(
      boundMarkers.filter((m) => m.name !== markerToDelete),
      `Marker "${markerToDelete}" deleted from clip "${boundClip}"`,
    );
  };

  const handleCreate = () => {
    const frames = regularGridFrames(
      Number(tileW) || 0,
      Number(tileH) || 0,
      Number(columns) || 1,
      Number(spacing) || 0,
      Math.max(0, Number(frameCount) || 0),
    );
    const frameDurationMs = Number(duration) || 0;
    const clipName = name.trim();
    // TASK-82 (AC1): recreating an existing name must not silently drop
    // its markers. Carry over every marker that still fits the new cycle
    // (the bridge revalidates `elapsed_ms < cycle`); markers outside the
    // new cycle are dropped and named in the status line.
    const knownClips = readBridgeClips() ?? localClips;
    const existing = knownClips.find((c) => c.name === clipName);
    const newCycleMs = frames.length * frameDurationMs;
    const existingMarkers = existing?.markers ?? [];
    const preservedMarkers = existingMarkers.filter(
      (m) => m.elapsed_ms < newCycleMs,
    );
    const droppedMarkers = existingMarkers.filter(
      (m) => m.elapsed_ms >= newCycleMs,
    );
    // TASK-822: recreating with the same frame count keeps the
    // authored per-frame exposures instead of flattening to uniform.
    const carriedDurations =
      existing?.frame_durations_ms &&
      existing.frame_durations_ms.length === frames.length
        ? existing.frame_durations_ms
        : undefined;
    const clip: AnimationClip = {
      name: clipName,
      atlas: spriteAsset,
      frames,
      frame_duration_ms: frameDurationMs,
      loop,
      markers: preservedMarkers,
      ...(carriedDurations ? { frame_durations_ms: carriedDurations } : {}),
    };
    const created = parseResult(
      bridge().upsert_animation_clip(JSON.stringify(clip)),
    );
    if (!created.ok) {
      setStatus(`Create failed: ${created.error ?? "unknown error"}`);
      return;
    }
    const bound = parseResult(
      bridge().set_sprite_animation_clip(entityId, clip.name, autoPlay),
    );
    if (!bound.ok) {
      setStatus(
        `Clip created but bind failed: ${bound.error ?? "unknown error"}`,
      );
      return;
    }
    let message = `Clip "${clip.name}" created and bound`;
    if (existing) {
      message += `; preserved ${preservedMarkers.length} marker(s) from existing clip "${clip.name}"`;
      if (droppedMarkers.length > 0) {
        message += `; dropped marker(s) outside the new cycle: ${droppedMarkers
          .map((m) => m.name)
          .join(", ")}`;
      }
    }
    setStatus(message);
    setBoundClip(clip.name);
    refreshClips();
    notifySceneChanged();
  };

  const handleAssign = (clipName: string) => {
    const bound = parseResult(
      bridge().set_sprite_animation_clip(entityId, clipName, autoPlay),
    );
    if (!bound.ok) {
      setStatus(`Assign failed: ${bound.error ?? "unknown error"}`);
      return;
    }
    setStatus(clipName ? `Bound to "${clipName}"` : "Clip unbound");
    setBoundClip(clipName);
    refreshClips();
    notifySceneChanged();
  };

  // TASK-82 (AC2): delete the bound clip definition. The backend reports
  // every entity that had it linked (`linked_entities`) and unbinds them;
  // the warning stays visible in the status line, and this entity's local
  // binding/selection clears so the clip disappears from the select.
  const handleDeleteClip = () => {
    const target = boundClip;
    if (!target) {
      setStatus("Bind or select a clip first to delete it.");
      return;
    }
    if (typeof bridge().delete_animation_clip !== "function") {
      setStatus("Delete failed: delete_animation_clip is not available.");
      return;
    }
    const result = parseResult(bridge().delete_animation_clip(target));
    if (!result.ok) {
      setStatus(`Delete failed: ${result.error ?? "unknown error"}`);
      return;
    }
    const stringList = (value: unknown): string[] =>
      Array.isArray(value)
        ? value.filter((v): v is string => typeof v === "string")
        : [];
    const linked = stringList(
      (result as unknown as { linked_entities?: unknown }).linked_entities,
    );
    // TASK-419: the shared delete cascade also unbinds instance
    // bindings; surface them like rename does.
    const linkedInstances = stringList(
      (result as unknown as { linked_instances?: unknown }).linked_instances,
    );
    setBoundClip("");
    applyBridgePlayback(null);
    refreshClips();
    notifySceneChanged();
    if (linked.length > 0 || linkedInstances.length > 0) {
      let message = `Clip "${target}" deleted. Warning:`;
      if (linked.length > 0) {
        message += ` it was bound on ${linked.join(", ")}; those bindings were cleared.`;
      }
      if (linkedInstances.length > 0) {
        message += ` Instance bindings were cleared on ${linkedInstances.join(", ")}.`;
      }
      setStatus(message);
    } else {
      setStatus(`Clip "${target}" deleted`);
    }
  };

  // TASK-94 (AC1-AC3): rename the bound clip in place. Client-side mirror
  // of the model rules (non-empty, not the current name, not taken by
  // another clip) so rejections are visible without touching the bridge;
  // the bridge (`rename_animation_clip`) revalidates and updates every
  // by-name Sprite2D/instance binding, reporting them back. Logic nodes
  // still naming the old clip are reported as a warning, never rewritten.
  const handleRenameClip = () => {
    const target = boundClip;
    if (!target) {
      setStatus("Bind a clip first to rename it.");
      return;
    }
    const next = renameDraft.trim();
    if (!next) {
      setStatus("Clip name must not be empty.");
      return;
    }
    if (next === target) {
      setStatus(`Clip "${target}" already has that name`);
      return;
    }
    const knownClips = readBridgeClips() ?? localClips;
    if (knownClips.some((clip) => clip.name === next)) {
      setStatus(`Rename failed: a clip named "${next}" already exists.`);
      return;
    }
    if (typeof bridge().rename_animation_clip !== "function") {
      setStatus("Rename failed: rename_animation_clip is not available.");
      return;
    }
    const result = parseResult(bridge().rename_animation_clip(target, next));
    if (!result.ok) {
      setStatus(`Rename failed: ${result.error ?? "unknown error"}`);
      return;
    }
    const stringList = (value: unknown): string[] =>
      Array.isArray(value)
        ? value.filter((v): v is string => typeof v === "string")
        : [];
    const linked = stringList(
      (result as unknown as { linked_entities?: unknown }).linked_entities,
    );
    const linkedInstances = stringList(
      (result as unknown as { linked_instances?: unknown }).linked_instances,
    );
    const logicRefsRaw = (result as unknown as { logic_references?: unknown })
      .logic_references;
    const logicRefs =
      typeof logicRefsRaw === "number" && logicRefsRaw > 0 ? logicRefsRaw : 0;
    setBoundClip(next);
    refreshClips();
    notifySceneChanged();
    let message = `Clip "${target}" renamed to "${next}"`;
    if (linked.length > 0) {
      message += `; bindings updated on ${linked.join(", ")}`;
    }
    if (linkedInstances.length > 0) {
      message += `; instance bindings updated on ${linkedInstances.join(", ")}`;
    }
    if (logicRefs > 0) {
      message += `; Warning: ${logicRefs} logic node(s) in the loaded logic graph still reference "${target}"; update them in the Logic editor.`;
    }
    setStatus(message);
  };

  const waitForPlaybackState = async (
    predicate: (state: PlaybackState) => boolean,
  ): Promise<PlaybackState | null> => {
    const deadline = Date.now() + PLAYBACK_CONFIRM_TIMEOUT_MS;
    while (Date.now() < deadline) {
      const state = readPlaybackState();
      if (state && predicate(state)) {
        applyBridgePlayback(state);
        return state;
      }
      await sleep(PLAYBACK_CONFIRM_STEP_MS);
    }
    return readPlaybackState();
  };

  const handlePlay = async () => {
    const clipName = boundClip;
    try {
      bridge().start_animation_clip(entityId);
    } catch (e) {
      setStatus(`Play failed: ${playbackErrorText(e)}`);
      return;
    }
    const deadline = Date.now() + PLAYBACK_CONFIRM_TIMEOUT_MS;
    while (Date.now() < deadline) {
      if (readPlaybackState()?.playing) {
        setStatus(`Clip "${clipName}" playing`);
        return;
      }
      await sleep(PLAYBACK_CONFIRM_STEP_MS);
    }
    setStatus(
      `Play failed: clip "${clipName}" did not start; no playing state was reported.`,
    );
  };

  const handleStop = async () => {
    const clipName = boundClip;
    try {
      bridge().stop_animation_clip(entityId);
    } catch (e) {
      setStatus(`Stop failed: ${playbackErrorText(e)}`);
      return;
    }
    const deadline = Date.now() + PLAYBACK_CONFIRM_TIMEOUT_MS;
    while (Date.now() < deadline) {
      const state = readPlaybackState();
      if (state !== null && !state.playing && state.clip === null) {
        setStatus(`Clip "${clipName}" stopped`);
        return;
      }
      await sleep(PLAYBACK_CONFIRM_STEP_MS);
    }
    setStatus(
      `Stop failed: clip "${clipName}" is still playing; no stopped state was reported.`,
    );
    applyBridgePlayback(readPlaybackState());
  };

  // TASK-82 (AC3): pause freezes the playback clock in the preview
  // runtime (frame and elapsed stop advancing) until resume/seek/play.
  const handlePause = async () => {
    const clipName = boundClip;
    try {
      bridge().pause_animation_clip(entityId);
    } catch (e) {
      setStatus(`Pause failed: ${playbackErrorText(e)}`);
      return;
    }
    const state = await waitForPlaybackState(
      (s) => !s.playing && !s.finished && s.clip !== null,
    );
    if (state && !state.playing && state.clip !== null) {
      applyBridgePlayback(state);
      setStatus(
        `Clip "${clipName}" paused at frame ${state.frame_index ?? "?"} (${Math.round(state.elapsed_ms)} ms)`,
      );
      return;
    }
    setStatus(
      `Pause failed: clip "${clipName}" did not pause; no paused state was reported.`,
    );
  };

  const handleResume = async () => {
    const clipName = boundClip;
    try {
      bridge().resume_animation_clip(entityId);
    } catch (e) {
      setStatus(`Resume failed: ${playbackErrorText(e)}`);
      return;
    }
    const state = await waitForPlaybackState((s) => s.playing);
    if (state?.playing) {
      applyBridgePlayback(state);
      setStatus(`Clip "${clipName}" resumed`);
      return;
    }
    setStatus(
      `Resume failed: clip "${clipName}" did not resume; no playing state was reported.`,
    );
  };

  const handleSeek = async () => {
    const clipName = boundClip;
    const targetMs = Number(seekMs);
    if (seekMs.trim() === "" || !Number.isFinite(targetMs) || targetMs < 0) {
      setStatus("Seek failed: enter a time in ms, 0 or more.");
      return;
    }
    try {
      bridge().seek_animation_clip(entityId, targetMs);
    } catch (e) {
      setStatus(`Seek failed: ${playbackErrorText(e)}`);
      return;
    }
    // Confirm on the frame the seek target lands on (loop wraps, a
    // non-looping clip clamps to its last frame), mirroring the model.
    let expectedFrame: number | null = null;
    if (
      boundClipDef &&
      boundClipDef.frames.length > 0 &&
      cycleMsOf(boundClipDef) > 0
    ) {
      expectedFrame = frameIndexAtMs(boundClipDef, targetMs);
    }
    const state = await waitForPlaybackState((s) =>
      expectedFrame === null
        ? s.clip !== null && s.elapsed_ms >= targetMs
        : s.clip !== null && s.frame_index === expectedFrame,
    );
    if (state && state.clip !== null) {
      applyBridgePlayback(state);
      setStatus(
        `Clip "${clipName}" seeked to ${targetMs} ms (frame ${state.frame_index ?? "?"})`,
      );
      return;
    }
    setStatus(
      `Seek failed: clip "${clipName}" did not reach ${targetMs} ms; no seeked state was reported.`,
    );
  };

  const numberField = (
    testId: string,
    label: string,
    value: string,
    setValue: (v: string) => void,
  ) => (
    <label>
      {label}{" "}
      <input
        type="number"
        min="0"
        value={value}
        onChange={(e) => setValue(e.target.value)}
        data-testid={testId}
      />
    </label>
  );

  return (
    <InspectorSection
      id="animation-clip"
      title="Animation"
      defaultCollapsed={false}
      badge={boundClip ? 1 : undefined}
    >
      <div data-testid="animation-clip-section">
        <div>
          <label>
            Clip{" "}
            <select
              value={boundClip}
              onChange={(e) => handleAssign(e.target.value)}
              disabled={disabled}
              data-testid="clip-assign-select"
            >
              <option value="">(none)</option>
              {localClips.map((clip) => (
                <option key={clip.name} value={clip.name}>
                  {clip.name}
                </option>
              ))}
            </select>
          </label>{" "}
          <label>
            <input
              type="checkbox"
              checked={autoPlay}
              onChange={(e) => setAutoPlay(e.target.checked)}
              data-testid="clip-autoplay-input"
            />{" "}
            Auto-play in Play mode
          </label>
        </div>

        <div>
          <label>
            New clip name{" "}
            <input
              type="text"
              value={name}
              onChange={(e) => setName(e.target.value)}
              disabled={disabled}
              data-testid="clip-name-input"
            />
          </label>
        </div>
        <div>
          {numberField("clip-tile-w-input", "Tile W", tileW, setTileW)}{" "}
          {numberField("clip-tile-h-input", "Tile H", tileH, setTileH)}{" "}
          {numberField("clip-columns-input", "Columns", columns, setColumns)}
        </div>
        <div>
          {numberField("clip-spacing-input", "Spacing", spacing, setSpacing)}{" "}
          {numberField(
            "clip-frame-count-input",
            "Frames",
            frameCount,
            setFrameCount,
          )}{" "}
          {numberField(
            "clip-duration-input",
            "Frame ms",
            duration,
            setDuration,
          )}
        </div>
        <div>
          <label>
            <input
              type="checkbox"
              checked={loop}
              onChange={(e) => setLoop(e.target.checked)}
              data-testid="clip-loop-input"
            />{" "}
            Loop
          </label>{" "}
          <button
            type="button"
            onClick={handleCreate}
            disabled={disabled}
            data-testid="clip-create-btn"
          >
            Create &amp; bind clip
          </button>
        </div>

        <div>
          <button
            type="button"
            onClick={() => void handlePlay()}
            disabled={disabled || !boundClip}
            data-testid="clip-play-btn"
          >
            Play
          </button>{" "}
          <button
            type="button"
            onClick={() => void handlePause()}
            disabled={disabled || !boundClip}
            data-testid="clip-pause-btn"
          >
            Pause
          </button>{" "}
          <button
            type="button"
            onClick={() => void handleResume()}
            disabled={disabled || !boundClip}
            data-testid="clip-resume-btn"
          >
            Resume
          </button>{" "}
          <button
            type="button"
            onClick={() => void handleStop()}
            disabled={disabled || !boundClip}
            data-testid="clip-stop-btn"
          >
            Stop
          </button>{" "}
          <button
            type="button"
            onClick={handleDeleteClip}
            disabled={disabled || !boundClip}
            data-testid="clip-delete-btn"
          >
            Delete clip
          </button>
        </div>
        <div>
          <label>
            Rename bound clip{" "}
            <input
              type="text"
              value={renameDraft}
              onChange={(e) => setRenameDraft(e.target.value)}
              disabled={disabled || !boundClip}
              data-testid="clip-rename-input"
            />
          </label>{" "}
          <button
            type="button"
            onClick={handleRenameClip}
            disabled={disabled || !boundClip}
            data-testid="clip-rename-btn"
          >
            Rename clip
          </button>
        </div>
        <div>
          <label>
            Seek (ms){" "}
            <input
              type="number"
              min="0"
              value={seekMs}
              onChange={(e) => setSeekMs(e.target.value)}
              disabled={disabled || !boundClip}
              data-testid="clip-seek-ms-input"
            />
          </label>{" "}
          <button
            type="button"
            onClick={() => void handleSeek()}
            disabled={disabled || !boundClip}
            data-testid="clip-seek-btn"
          >
            Seek
          </button>
        </div>
        <div data-testid="clip-playback-state" role="status">
          {playbackState && playbackState.clip ? (
            <>
              Frame: {playbackState.frame_index ?? "?"}
              {" · "}
              Time: {Math.round(playbackState.elapsed_ms)} ms
              {" · "}
              {playbackState.playing
                ? "playing"
                : playbackState.finished
                  ? "finished"
                  : "paused"}
              {" · "}
              Last marker: {playbackState.last_marker ?? "(none)"}
            </>
          ) : (
            "No playback running"
          )}
        </div>

        <div>
          <div>Markers{boundClipDef ? ` of clip "${boundClip}"` : ""}</div>
          {disabled && (
            <div data-testid="clip-disabled-note">
              Instance children are read-only here: animation clips and markers
              cannot be changed. Edit them on the source entity.
            </div>
          )}
          {!boundClipDef ? (
            <div data-testid="clip-marker-no-clip">
              Bind a clip first to add markers to it.
            </div>
          ) : (
            <>
              <div data-testid="clip-marker-cycle-hint">
                Cycle: {cycleMs} ms (marker times must be from 0 to{" "}
                {Math.max(0, cycleMs - 1)} ms).
              </div>
              {/* TASK-767 (AC1): opening a bound clip shows its frames —
                  one row per atlas rect, in playback order, next to
                  the markers below. TASK-822/E3-01: rows also edit
                  exposure ticks and order. Sprite clips only: bone
                  (skeleton) clips live in the Rigging Studio, never
                  here. */}
              <div>
                <div>{`Frames of clip "${boundClip}"`}</div>
                <div data-testid="clip-frames-list">
                  {boundClipDef.frames.map((frame, i) => (
                    <FrameRow
                      key={`${i}:${effectiveDurationsMs(boundClipDef)[i]}`}
                      frame={frame}
                      index={i}
                      exposureMs={effectiveDurationsMs(boundClipDef)[i]}
                      frameCount={boundClipDef.frames.length}
                      disabled={disabled}
                      onSetTicks={handleSetFrameTicks}
                      onMove={handleMoveFrame}
                    />
                  ))}
                </div>
              </div>
              {boundMarkers.length === 0 ? (
                <div data-testid="clip-markers-empty">No markers yet.</div>
              ) : (
                <div data-testid="clip-marker-list">
                  {boundMarkers.map((marker) => (
                    <MarkerRow
                      key={`${marker.name}:${marker.elapsed_ms}`}
                      marker={marker}
                      disabled={disabled}
                      onSave={handleSaveMarker}
                      onDelete={handleDeleteMarker}
                    />
                  ))}
                </div>
              )}
              <div>
                <label>
                  Marker name{" "}
                  <input
                    type="text"
                    value={markerName}
                    onChange={(e) => setMarkerName(e.target.value)}
                    disabled={disabled}
                    data-testid="clip-marker-name-input"
                  />
                </label>{" "}
                <label>
                  Time (ms){" "}
                  <input
                    type="number"
                    min="0"
                    value={markerMs}
                    onChange={(e) => setMarkerMs(e.target.value)}
                    disabled={disabled}
                    data-testid="clip-marker-ms-input"
                  />
                </label>{" "}
                <button
                  type="button"
                  onClick={handleAddMarker}
                  disabled={disabled}
                  data-testid="clip-marker-add-btn"
                >
                  Add marker
                </button>
              </div>
            </>
          )}
        </div>

        {status && (
          <div data-testid="clip-status" role="status">
            {status}
          </div>
        )}
      </div>
    </InspectorSection>
  );
}
