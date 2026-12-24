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
 */

export interface PlayPreviewBannerProps {
  /** Same handler as every Stop button (`handleTogglePlay`). */
  onStop: () => void;
}

export default function PlayPreviewBanner({ onStop }: PlayPreviewBannerProps) {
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
