/**
 * DocumentTabs — TASK-27 spike prototype.
 *
 * A minimal tab bar over the global EditorMode: every document mode
 * opened this session stays reachable in one click, with a dirty dot
 * on the scene/asset tabs. Activation is delegated to
 * `handlers.handleActivateDocumentTab`, which owns the dirty guard —
 * this component is pure presentation.
 */
import type { EditorMode } from "./MenuBar";

const TAB_LABELS: Record<string, string> = {
  scene: "Scene",
  logic: "Logic",
  code: "Code",
  "asset-authoring": "Asset",
};

export interface DocumentTabsProps {
  tabs: EditorMode[];
  activeMode: EditorMode;
  assetDirty: boolean;
  sceneDirty: boolean;
  assetLabel: string | null;
  onActivate: (mode: EditorMode) => void;
}

export default function DocumentTabs({
  tabs,
  activeMode,
  assetDirty,
  sceneDirty,
  assetLabel,
  onActivate,
}: DocumentTabsProps) {
  return (
    <div
      data-testid="task27-doc-tabs"
      role="tablist"
      aria-label="Open documents"
      style={{ display: "flex", gap: 4, padding: "4px 8px", flexWrap: "wrap" }}
    >
      {tabs.map((mode, index) => {
        const dirty =
          mode === "asset-authoring"
            ? assetDirty
            : mode === "scene"
              ? sceneDirty
              : false;
        const label =
          mode === "asset-authoring" && assetLabel
            ? `Asset: ${assetLabel}`
            : (TAB_LABELS[mode] ?? mode);
        return (
          <button
            key={mode}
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
        );
      })}
    </div>
  );
}
