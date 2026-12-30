/**
 * PlayPreviewBanner — persistent preview-mode label (TASK-362).
 *
 * Entering Play empties Outline/Properties and hides the bottom
 * Tools dock, leaving the canvas full-size with only the Stop
 * button changed. This banner (rendered by AppShell through the
 * DockLayout `banner` row, only while `editorMode === "play"`)
 * says plainly that the scene is a preview, states that the
 * Outline/Properties panels show no content and the Tools dock is
 * hidden, and repeats the exit action next to the explanation so
 * leaving never depends on finding the toolbar Stop button.
 *
 * `onStop` is the same handler every other Stop surface receives
 * (`handlers.handleTogglePlay` in AppShell): it exits the WASM
 * play mode and returns to the document that was active before
 * Play. Dock prefs (visibility, collapsed state, sizes) and the
 * selection are never mutated on Play entry/exit, so the panels
 * come back exactly as they were — the banner only labels that.
 *
 * TASK-380: the text used to claim Outline/Properties were
 * "hidden", but only their content empties in Play — their dock
 * headers stay rendered. The copy now says the panels show no
 * content while previewing (which is what happens); only the
 * bottom Tools dock is actually hidden. Hiding the headers was
 * rejected as the larger change: the right dock keeps its split
 * divider/body layout in Play, and leaving the shell untouched
 * guarantees the return-to-editing layout and header testids are
 * exactly as before.
 *
 * Text is in English, matching the rest of the visible UI.
 *
 * TASK-788: while previewing, the banner also carries the
 * per-tick Play controls — pause/resume, advance exactly one
 * tick while paused, and the live inspection line (tick, actor,
 * camera, held input, resources) published by the preview world
 * at frame end. All of it is transient runtime state; Stop
 * discards it and restores the authoring scene untouched.
 */

import { useEffect, useState } from "react";
import {
  getPlayTickInspection,
  setPlayPaused,
  stepPlayOnce,
  type PlayTickInspection,
} from "../services/scene-assets";

export interface PlayPreviewBannerProps {
  /** Same handler as every Stop button (`handleTogglePlay`). */
  onStop: () => void;
}

/** Compact number for the inspection line (actor/camera pose). */
function fmt(n: number | null | undefined): string {
  return n === null || n === undefined ? "—" : n.toFixed(1);
}

export default function PlayPreviewBanner({ onStop }: PlayPreviewBannerProps) {
  // TASK-788: per-tick inspection of the live attempt. The banner
  // only mounts in Play, so the poll lives and dies with it; the
  // snapshot is transient runtime state (tick/actor/camera/input/
  // resources) — the authored document, selection, zoom and
  // history stay editor-side and are restored by Stop untouched.
  const [snap, setSnap] = useState<PlayTickInspection | null>(null);

  useEffect(() => {
    let alive = true;
    const poll = async () => {
      try {
        const next = await getPlayTickInspection();
        if (alive && next) setSnap(next);
      } catch {
        // Bridge not ready yet; the next poll retries.
      }
    };
    void poll();
    const id = setInterval(() => void poll(), 250);
    return () => {
      alive = false;
      clearInterval(id);
    };
  }, []);

  const paused = snap?.paused ?? false;
  const handleTogglePause = () => {
    void setPlayPaused(!paused).catch(() => {});
  };
  const handleStep = () => {
    void stepPlayOnce().catch(() => {});
  };
  return (
    <div
      className="play-preview-banner"
      data-testid="play-preview-banner"
      role="status"
      aria-label="Preview mode"
      style={{
        display: "flex",
        alignItems: "center",
        flexWrap: "wrap",
        // TASK-362: as a flex container the banner sized to its
        // max-content (~1588px on one line) and overflowed the
        // 1280px banner row. Pin it to the row width so the text
        // wraps instead (measured in the task362 spec).
        width: "100%",
        maxWidth: "100%",
        minWidth: 0,
        boxSizing: "border-box",
        gap: "var(--space-2, 8px) var(--space-3, 12px)",
        padding: "6px var(--space-3, 12px)",
        background: "var(--color-warning-bg)",
        color: "var(--color-warning-text)",
        borderBottom: "1px solid var(--color-warning-border)",
        fontSize: "var(--fs-sm)",
        flexShrink: 0,
      }}
    >
      <span
        data-testid="play-preview-banner-text"
        style={{ flex: "1 1 0%", minWidth: 0 }}
      >
        <strong>Preview mode</strong> — you are watching the scene run, not
        editing it. Outline and Properties show no content and the bottom Tools
        dock is hidden while previewing. Press Stop to go back to editing; your
        panels, dock layout and selection will be restored.
      </span>
      <span
        data-testid="play-preview-inspection"
        style={{
          display: "flex",
          flexWrap: "wrap",
          gap: "4px 12px",
          minWidth: 0,
        }}
      >
        <span data-testid="play-preview-tick">
          Tick {snap ? snap.tick : "—"}
          {snap ? ` (${snap.phase})` : ""}
        </span>
        <span data-testid="play-preview-actor">
          {snap?.actor
            ? `${snap.actor.name} x=${fmt(snap.actor.x)} y=${fmt(snap.actor.y)}${
                snap.actor.gravity != null
                  ? ` g=${fmt(snap.actor.gravity)}`
                  : ""
              }`
            : "Actor —"}
        </span>
        <span data-testid="play-preview-camera">
          {snap?.camera
            ? `Camera x=${fmt(snap.camera.x)} y=${fmt(snap.camera.y)}`
            : "Camera —"}
        </span>
        <span data-testid="play-preview-input">
          {snap
            ? `Input ◀${snap.input.left ? "●" : "○"} ▶${snap.input.right ? "●" : "○"} ⤒${snap.input.jump ? "●" : "○"}`
            : "Input —"}
        </span>
        <span data-testid="play-preview-resources">
          {snap
            ? `Score ${snap.resources.score}/${snap.resources.total_pickups} (${snap.resources.outcome})`
            : "Resources —"}
        </span>
      </span>
      <button
        type="button"
        onClick={handleTogglePause}
        data-testid="play-preview-pause"
        aria-pressed={paused}
        style={{
          padding: "4px 10px",
          minHeight: "24px",
          border: "1px solid var(--color-warning-border)",
          borderRadius: "var(--radius-sm)",
          background: "var(--color-bg)",
          color: "var(--color-warning-text)",
          fontSize: "var(--fs-xs)",
          fontWeight: 600,
          cursor: "pointer",
          whiteSpace: "nowrap",
          flexShrink: 0,
        }}
      >
        {paused ? "▶ Resume" : "❚❚ Pause"}
      </button>
      <button
        type="button"
        onClick={handleStep}
        data-testid="play-preview-step"
        disabled={!paused}
        title="Advance exactly one tick while paused"
        style={{
          padding: "4px 10px",
          minHeight: "24px",
          border: "1px solid var(--color-warning-border)",
          borderRadius: "var(--radius-sm)",
          background: "var(--color-bg)",
          color: "var(--color-warning-text)",
          fontSize: "var(--fs-xs)",
          fontWeight: 600,
          cursor: paused ? "pointer" : "not-allowed",
          opacity: paused ? 1 : 0.5,
          whiteSpace: "nowrap",
          flexShrink: 0,
        }}
      >
        ⏭ Step tick
      </button>
      <button
        type="button"
        onClick={onStop}
        data-testid="play-preview-exit"
        style={{
          display: "flex",
          alignItems: "center",
          gap: "4px",
          padding: "4px 10px",
          minHeight: "24px",
          border:
            "1px solid var(--color-border-hi, var(--color-warning-border))",
          borderRadius: "var(--radius-sm)",
          background: "var(--color-danger)",
          color: "var(--color-bg)",
          fontSize: "var(--fs-xs)",
          fontWeight: 600,
          cursor: "pointer",
          whiteSpace: "nowrap",
          flexShrink: 0,
        }}
      >
        ■ Stop preview — back to editing
      </button>
    </div>
  );
}
