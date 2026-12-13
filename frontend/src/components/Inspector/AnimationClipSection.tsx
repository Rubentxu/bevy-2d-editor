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
 */

import { useCallback, useEffect, useState } from "react";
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
const PLAYBACK_CONFIRM_TIMEOUT_MS = 5000;
const PLAYBACK_CONFIRM_STEP_MS = 100;

function sleep(ms: number): Promise<void> {
  return new Promise((resolve) => setTimeout(resolve, ms));
}

function playbackErrorText(e: unknown): string {
  return e instanceof Error ? e.message : String(e);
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

  const bridge = (): any => window as any;

  const refreshClips = useCallback(() => {
    try {
      const raw = bridge().get_animation_clips?.();
      const parsed = typeof raw === "string" ? JSON.parse(raw) : raw;
      if (Array.isArray(parsed)) setLocalClips(parsed as AnimationClip[]);
    } catch {
      // Bridge unavailable (tests/native): fall back to the prop list.
    }
  }, []);

  useEffect(() => {
    setBoundClip(currentClip);
    refreshClips();
    // Only on entity change: props are the stale-by-design seed.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [entityId]);

  // Marker create-form drafts (TASK-66). Markers belong to the bound clip;
  // inherited scenes without any simply carry an empty list.
  const [markerName, setMarkerName] = useState("");
  const [markerMs, setMarkerMs] = useState("0");

  const boundClipDef = localClips.find((clip) => clip.name === boundClip);
  const boundMarkers: AnimationMarker[] = boundClipDef?.markers ?? [];
  const cycleMs = boundClipDef
    ? boundClipDef.frames.length * boundClipDef.frame_duration_ms
    : 0;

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
    const clip: AnimationClip = {
      name: name.trim(),
      atlas: spriteAsset,
      frames: regularGridFrames(
        Number(tileW) || 0,
        Number(tileH) || 0,
        Number(columns) || 1,
        Number(spacing) || 0,
        Math.max(0, Number(frameCount) || 0),
      ),
      frame_duration_ms: Number(duration) || 0,
      loop,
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
    setStatus(`Clip "${clip.name}" created and bound`);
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

  const readPlaybackState = (): {
    playing: boolean;
    clip: string | null;
  } | null => {
    try {
      const raw = bridge().get_animation_state?.(entityId);
      if (raw == null) return null;
      const parsed = typeof raw === "string" ? JSON.parse(raw) : raw;
      return {
        playing: parsed?.playing === true,
        clip: typeof parsed?.clip === "string" ? parsed.clip : null,
      };
    } catch {
      return null;
    }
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
            onClick={() => void handleStop()}
            disabled={disabled || !boundClip}
            data-testid="clip-stop-btn"
          >
            Stop
          </button>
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
