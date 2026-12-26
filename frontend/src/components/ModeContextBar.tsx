/**
 * ModeContextBar — persistent orientation bar for active mode, target, and actions.
 *
 * Phase 2.1 PR1 (ui-workflow-overhaul: Context and Mode Orientation)
 *
 * Displays:
 *   - Mode badge: Scene | Asset Authoring | Logic | Code | Play
 *   - Active target: current scene name, asset logical path, logic graph name, or file
 *   - Dirty indicator (●/○) when the active document has unsaved changes
 *   - Primary mode actions: Play/Stop, Save, Back to Scene
 *
 * Height budget: ~28px. Must NOT increase chrome by more than 32px.
 *
 * CSS tokens: var(--color-*), var(--z-*), var(--space-*)
 * data-testid: mode-context-bar
 */

import type { EditorMode } from "./MenuBar";
import type { LogState } from "../hooks/useLogState";

export interface ModeContextBarProps {
  editorMode: EditorMode;
  /** Scene mode: current scene name */
  currentSceneName?: string | null;
  /** Asset-authoring mode: open asset logical path */
  activeAssetPath?: string | null;
  /** Asset-authoring dirty state */
  assetDirty?: boolean;
  /** Scene mode dirty state */
  sceneDirty?: boolean;
  /** Scene mode pending op count, appended to the dirty label */
  sceneDirtyOps?: number;
  /** Logic mode: active graph id */
  activeLogicGraphId?: string | null;
  /** Code mode: current file name */
  activeCodeFileName?: string | null;
  /** Code mode dirty state (TASK-547: same lifted App state the code
   * editor reports via onDirtyChange — one source of truth). */
  codeDirty?: boolean;
  /** Play mode: whether we are currently playing */
  isPlaying?: boolean;
  /** Primary mode action: toggle play/stop */
  onTogglePlay?: () => void;
  /** Primary mode action: save (scene, asset or code file) */
  onSave?: () => void;
  /** Asset-authoring: back to scene */
  onBackToScene?: () => void;
  /** Scene mode: can undo (for action availability) */
  canUndo?: boolean;
  /** Scene mode: can redo (for action availability) */
  canRedo?: boolean;
  /** Asset-authoring: can undo */
  assetCanUndo?: boolean;
  /** Asset-authoring: can redo */
  assetCanRedo?: boolean;
}

const MODE_LABELS: Record<EditorMode, string> = {
  scene: "Scene",
  "asset-authoring": "Asset Authoring",
  logic: "Logic",
  code: "Code",
  play: "Play",
  world: "World",
};

const MODE_DOMAINS: Record<EditorMode, string> = {
  scene: "scene",
  "asset-authoring": "asset",
  logic: "logic",
  code: "code",
  play: "runtime",
  world: "world",
};

export default function ModeContextBar({
  editorMode,
  currentSceneName,
  activeAssetPath,
  assetDirty,
  sceneDirty,
  sceneDirtyOps,
  activeLogicGraphId,
  activeCodeFileName,
  codeDirty,
  isPlaying,
  onTogglePlay,
  onSave,
  onBackToScene,
}: ModeContextBarProps) {
  // TASK-547: code mode reads the same codeDirty the editor reports
  // (no file open → undefined hides the indicator instead of a
  // vacuous "Saved"); every other mode keeps its prior source.
  const isDirty =
    editorMode === "asset-authoring"
      ? assetDirty
      : editorMode === "scene"
        ? sceneDirty
        : editorMode === "code"
          ? activeCodeFileName
            ? codeDirty
            : undefined
          : false;

  const targetName =
    editorMode === "scene"
      ? (currentSceneName ?? "Untitled")
      : editorMode === "asset-authoring"
        ? (activeAssetPath ?? "No asset open")
        : editorMode === "logic"
          ? (activeLogicGraphId ?? "No graph open")
          : editorMode === "code"
            ? (activeCodeFileName ?? "No file open")
            : null;

  const domainDotClass = `vc-domain-dot vc-domain-dot--${MODE_DOMAINS[editorMode]}`;

  // TASK-355: one unsaved-state phrase across StatusBar, this bar and
  // the menu (`Unsaved changes` / `Saved`); the op count is diagnostic
  // detail appended only where the surface owns the log size/message.
  const dirtyLabel = !isDirty
    ? "Saved"
    : editorMode === "scene" && (sceneDirtyOps ?? 0) > 0
      ? `Unsaved changes (${sceneDirtyOps} ops pending)`
      : "Unsaved changes";

  return (
    <div
      className="mode-context-bar"
      data-testid="mode-context-bar"
      style={{
        display: "flex",
        alignItems: "center",
        gap: "var(--space-3)",
        height: "28px",
        padding: "0 var(--space-3)",
        background: "var(--color-surface)",
        borderBottom: "1px solid var(--color-border)",
        fontSize: "var(--fs-sm)",
        color: "var(--color-ink)",
        flexShrink: 0,
        overflow: "hidden",
      }}
    >
      {/* Domain dot */}
      <span
        className={domainDotClass}
        style={{
          width: "7px",
          height: "7px",
          borderRadius: "50%",
          flexShrink: 0,
        }}
        aria-hidden="true"
      />

      {/* Mode badge */}
      <span
        style={{
          fontWeight: 600,
          color: "var(--color-accent-hi)",
          flexShrink: 0,
          textTransform: "uppercase",
          letterSpacing: "0.05em",
          fontSize: "var(--fs-xs)",
        }}
        data-testid="mode-context-bar-mode"
      >
        {MODE_LABELS[editorMode]}
      </span>

      {/* Separator */}
      <span
        aria-hidden="true"
        style={{
          color: "var(--color-border-hi)",
          userSelect: "none",
          flexShrink: 0,
        }}
      >
        /
      </span>

      {/* Active target name */}
      <span
        style={{
          color: "var(--color-ink)",
          overflow: "hidden",
          textOverflow: "ellipsis",
          whiteSpace: "nowrap",
          flex: 1,
          minWidth: 0,
        }}
        data-testid="mode-context-bar-target"
        title={targetName ?? undefined}
      >
        {targetName}
      </span>

      {/* Dirty indicator */}
      {isDirty !== undefined && (
        <span
          aria-label={dirtyLabel}
          style={{
            color: isDirty ? "var(--color-warning)" : "var(--color-border-hi)",
            flexShrink: 0,
            fontSize: "var(--fs-sm)",
          }}
          data-testid="mode-context-bar-dirty"
          title={dirtyLabel}
        >
          {isDirty ? "●" : "○"}
        </span>
      )}

      {/* Primary mode actions */}
      <div
        style={{
          display: "flex",
          alignItems: "center",
          gap: "var(--space-1)",
          flexShrink: 0,
        }}
        data-testid="mode-context-bar-actions"
      >
        {/* Play / Stop — scene + play modes */}
        {(editorMode === "scene" || editorMode === "play") && onTogglePlay && (
          <button
            type="button"
            onClick={onTogglePlay}
            data-testid={
              editorMode === "play"
                ? "mode-context-bar-stop-btn"
                : "mode-context-bar-play-btn"
            }
            style={{
              display: "flex",
              alignItems: "center",
              gap: "4px",
              padding: "4px 10px",
              minHeight: "24px",
              border: "1px solid var(--color-border-hi)",
              borderRadius: "var(--radius-sm)",
              background:
                editorMode === "play"
                  ? "var(--color-danger)"
                  : "var(--color-accent)",
              color:
                editorMode === "play" ? "var(--color-bg)" : "var(--color-bg)",
              fontSize: "var(--fs-xs)",
              fontWeight: 600,
              cursor: "pointer",
              whiteSpace: "nowrap",
            }}
          >
            {editorMode === "play" ? "■ Stop" : "▶ Play"}
          </button>
        )}

        {/* Save — scene + asset-authoring + code (TASK-548: in code
            mode the bar already mirrors the file's real dirty state
            since TASK-547, so its Save is enabled exactly while the
            active file is unsaved; the routed handler saves the file
            in place. No file open → isDirty undefined → disabled.) */}
        {(editorMode === "scene" ||
          editorMode === "asset-authoring" ||
          editorMode === "code") &&
          onSave && (
            <button
              type="button"
              onClick={onSave}
              data-testid="mode-context-bar-save-btn"
              disabled={!isDirty}
              style={{
                display: "flex",
                alignItems: "center",
                gap: "4px",
                padding: "4px 10px",
                minHeight: "24px",
                border: "1px solid var(--color-border-hi)",
                borderRadius: "var(--radius-sm)",
                background: isDirty ? "var(--color-accent)" : "transparent",
                color: isDirty ? "var(--color-bg)" : "var(--color-ink-muted)",
                fontSize: "var(--fs-xs)",
                fontWeight: 600,
                cursor: isDirty ? "pointer" : "not-allowed",
                opacity: isDirty ? 1 : 0.5,
                whiteSpace: "nowrap",
              }}
            >
              Save
            </button>
          )}

        {/* Back to Scene — asset-authoring + logic + code (TASK-74:
            Logic previously exposed no action here, so there was no
            visible way out of the mode; TASK-549: code had the same
            gap — count=0, the only exits were DocumentTabs or
            closing the tab. In code mode the routed handler is the
            guarded document request, so a dirty file defers behind
            the TASK-510 code-leave dialog instead of bypassing it.) */}
        {(editorMode === "asset-authoring" ||
          editorMode === "logic" ||
          editorMode === "code") &&
          onBackToScene && (
            <button
              type="button"
              onClick={onBackToScene}
              data-testid="mode-context-bar-back-btn"
              style={{
                display: "flex",
                alignItems: "center",
                gap: "4px",
                padding: "4px 10px",
                minHeight: "24px",
                border: "1px solid var(--color-border-hi)",
                borderRadius: "var(--radius-sm)",
                background: "transparent",
                color: "var(--color-ink)",
                fontSize: "var(--fs-xs)",
                fontWeight: 600,
                cursor: "pointer",
                whiteSpace: "nowrap",
              }}
            >
              ← Back
            </button>
          )}
      </div>
    </div>
  );
}
