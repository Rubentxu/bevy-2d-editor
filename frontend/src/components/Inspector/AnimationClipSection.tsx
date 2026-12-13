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
 */

import { useCallback, useEffect, useState } from "react";
import InspectorSection from "../InspectorSection";
import type { AnimationClip, AtlasRect } from "../../hooks/useSceneState";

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
            onClick={() => bridge().start_animation_clip(entityId)}
            disabled={disabled || !boundClip}
            data-testid="clip-play-btn"
          >
            Play
          </button>{" "}
          <button
            type="button"
            onClick={() => bridge().stop_animation_clip(entityId)}
            disabled={disabled || !boundClip}
            data-testid="clip-stop-btn"
          >
            Stop
          </button>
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
