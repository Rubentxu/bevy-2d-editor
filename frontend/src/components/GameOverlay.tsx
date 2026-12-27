import { useEffect, useState, useCallback } from "react";
import { PreviewMetrics, getPreviewMetrics } from "../services/scene-assets";
import { useHotReloadStatus } from "../hooks/useHotReloadStatus";

interface GameOverlayProps {
  onStop: () => void;
}

/**
 * GameOverlay — renders above the canvas during play mode.
 * Displays live FPS and frame time from the Bevy preview, plus a Stop button.
 * Container uses pointer-events:none so mouse input reaches the canvas;
 * only the Stop button needs pointer-events:auto.
 */
export default function GameOverlay({ onStop }: GameOverlayProps) {
  const [metrics, setMetrics] = useState<PreviewMetrics | null>(null);
  const [isRefreshing, setIsRefreshing] = useState(false);
  const {
    lastReloadedAt,
    inFlightSaves,
    refresh: refreshHotReload,
  } = useHotReloadStatus();

  const refreshMetrics = useCallback(async () => {
    try {
      const m = await getPreviewMetrics();
      // Equality guard (TASK-340): unchanged metrics keep the
      // previous object so the overlay does not re-render per poll.
      setMetrics((prev) =>
        prev &&
        Math.round(prev.fps * 10) === Math.round(m.fps * 10) &&
        Math.round(prev.frame_time_ms * 100) ===
          Math.round(m.frame_time_ms * 100) &&
        prev.rebuild_count === m.rebuild_count &&
        JSON.stringify(prev.warnings) === JSON.stringify(m.warnings) &&
        prev.match_outcome === m.match_outcome &&
        prev.match_score === m.match_score &&
        prev.match_total_pickups === m.match_total_pickups
          ? prev
          : m,
      );
    } catch {
      // silently ignore — overlay stays at last known values
    }
  }, []);

  const handleHotReloadRefresh = useCallback(async () => {
    setIsRefreshing(true);
    try {
      await refreshHotReload();
    } finally {
      setIsRefreshing(false);
    }
  }, [refreshHotReload]);

  // TASK-340: ≥1 s degraded poll (was 500 ms). Justified: FPS/frame
  // time during Play is continuous live telemetry with no Rust event
  // carrying it; the overlay only mounts in play mode. The equality
  // guard above keeps steady values render-free.
  useEffect(() => {
    void refreshMetrics();
    const id = setInterval(() => void refreshMetrics(), 1000);
    return () => clearInterval(id);
  }, [refreshMetrics]);

  return (
    <div
      className="game-overlay"
      data-testid="game-overlay"
      style={{ pointerEvents: "none" }}
    >
      {metrics && (
        <div
          className="game-overlay-metrics"
          data-testid="game-overlay-metrics"
        >
          <span data-testid="game-overlay-fps">
            {metrics.fps.toFixed(1)} FPS
          </span>
          <span data-testid="game-overlay-frame-ms">
            {metrics.frame_time_ms.toFixed(2)} ms
          </span>
          {lastReloadedAt != null && (
            <span data-testid="hot-reload-status">
              Auto-reloaded at {lastReloadedAt.toLocaleTimeString()}
            </span>
          )}
          {/* TASK-571: shared-runtime match surface. `data-outcome`
              carries the same wire names `play-scene` prints
              (playing/win/lose_hazard/lose_enemy). */}
          <span
            data-testid="game-overlay-match"
            data-outcome={metrics.match_outcome ?? "playing"}
          >
            {metrics.match_score ?? 0}/{metrics.match_total_pickups ?? 0}
          </span>
        </div>
      )}
      {metrics &&
        metrics.match_outcome != null &&
        metrics.match_outcome !== "playing" && (
          <div
            className="game-overlay-outcome"
            data-testid="game-overlay-outcome"
            data-outcome={metrics.match_outcome}
            role="status"
          >
            {metrics.match_outcome === "win"
              ? `Victory! ${metrics.match_score ?? 0}/${metrics.match_total_pickups ?? 0} seeds collected`
              : metrics.match_outcome === "lose_enemy"
                ? "Defeat — caught by the guardian"
                : metrics.match_outcome === "lose_hazard"
                  ? "Defeat — hazard"
                  : metrics.match_outcome}
          </div>
        )}
      <button
        onClick={handleHotReloadRefresh}
        aria-label="Refresh hot-reload status"
        data-testid="hot-reload-refresh-btn"
        disabled={inFlightSaves > 0 || isRefreshing}
        style={{ pointerEvents: "auto" }}
        className={`hot-reload-refresh-btn ${isRefreshing ? "spinning" : ""}`}
      >
        ↻
      </button>
      <button
        onClick={onStop}
        data-testid="game-overlay-stop-btn"
        style={{ pointerEvents: "auto" }}
        className="game-overlay-stop-btn"
      >
        ⏹ Stop
      </button>
    </div>
  );
}
