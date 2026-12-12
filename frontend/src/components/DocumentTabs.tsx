/**
 * DocumentTabs — TASK-27 spike prototype, consolidated by TASK-28.
 *
 * A tab bar over the global EditorMode: every document mode opened
 * this session stays reachable in one click, with dirty dots for
 * scene/asset/code. Activation and closing are delegated to
 * `handlers.handleActivateDocumentTab` / `handleCloseDocumentTab`,
 * which own the dirty guards — this component is pure presentation.
 *
 * TASK-28 close semantics: every tab except scene (the workspace
 * root; a scene document closes by deleting its scene tab) carries
 * a close button. Closing a dirty document asks via the guard
 * dialog; closing a clean one is one action and the tab disappears
 * immediately (Ctrl+1..4 then index the remaining tabs, so a closed
 * document can never be reactivated by a stale shortcut).
 *
 * Play/world are modes, not documents (AC3): they never appear
 * here — the controller only registers document modes, and this
 * component defensively filters anything else out.
 */
import type { EditorMode } from "./MenuBar";

const TAB_LABELS: Record<string, string> = {
  scene: "Scene",
  logic: "Logic",
  code: "Code",
  "asset-authoring": "Asset",
};

/** TASK-28 AC3: play/world are never document tabs. */
const DOCUMENT_MODES: ReadonlySet<string> = new Set([
  "scene",
  "logic",
  "code",
  "asset-authoring",
]);

export interface DocumentTabsProps {
  tabs: EditorMode[];
  activeMode: EditorMode;
  assetDirty: boolean;
  sceneDirty: boolean;
  codeDirty: boolean;
  assetLabel: string | null;
  onActivate: (mode: EditorMode) => void;
  onClose: (mode: EditorMode) => void;
}

export default function DocumentTabs({
  tabs,
  activeMode,
  assetDirty,
  sceneDirty,
  codeDirty,
  assetLabel,
  onActivate,
  onClose,
}: DocumentTabsProps) {
  const documentTabs = tabs.filter((mode) => DOCUMENT_MODES.has(mode));
  return (
    <div
      data-testid="task27-doc-tabs"
      role="tablist"
      aria-label="Open documents"
      style={{ display: "flex", gap: 4, padding: "4px 8px", flexWrap: "wrap" }}
    >
      {documentTabs.map((mode, index) => {
        const dirty =
          mode === "asset-authoring"
            ? assetDirty
            : mode === "scene"
              ? sceneDirty
              : mode === "code"
                ? codeDirty
                : false;
        const label =
          mode === "asset-authoring" && assetLabel
            ? `Asset: ${assetLabel}`
            : (TAB_LABELS[mode] ?? mode);
        return (
          <span
            key={mode}
            style={{ display: "inline-flex", alignItems: "center" }}
          >
            <button
              type="button"
              role="tab"
              aria-selected={mode === activeMode}
              data-testid={`task27-doc-tab-${mode}`}
              onClick={() => onActivate(mode)}
              title={`Activate ${label} (Ctrl+${index + 1})`}
              style={{
                fontWeight: mode === activeMode ? 700 : 400,
                opacity: mode === activeMode ? 1 : 0.75,
              }}
            >
              {label}
              {dirty && (
                <span
                  aria-label="Unsaved changes"
                  data-testid={`task27-doc-tab-${mode}-dirty`}
                >
                  {" ●"}
                </span>
              )}
            </button>
            {mode !== "scene" && (
              <button
                type="button"
                data-testid={`task28-doc-tab-${mode}-close`}
                aria-label={`Close ${label}`}
                title={`Close ${label}`}
                onClick={(e) => {
                  e.stopPropagation();
                  onClose(mode);
                }}
                style={{
                  marginLeft: 2,
                  padding: "0 4px",
                  cursor: "pointer",
                }}
              >
                ×
              </button>
            )}
          </span>
        );
      })}
    </div>
  );
}
