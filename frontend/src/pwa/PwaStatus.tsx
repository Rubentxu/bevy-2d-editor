import { useSyncExternalStore } from "react";
import {
  applyWaitingUpdate,
  dismissWaitingUpdate,
  getPwaStatus,
  promptInstall,
  subscribePwaStatus,
} from "./registerPwa";

/**
 * TASK-529: the only PWA chrome in the editor — an update offer
 * (never a silent reload) and, when the browser has actually
 * offered installation, an install button. Renders nothing in dev,
 * on unsupported browsers, when already installed standalone, or
 * when no update is waiting.
 *
 * `hasUnsavedChanges` is the App root's dirty aggregate (scene
 * op-log, asset and code documents, World workspace): when true
 * the banner says so before offering the reload, which is the
 * consent AC #2 requires ("no reload a session with a draft
 * without consent").
 */

const cardStyle: React.CSSProperties = {
  position: "fixed",
  right: 16,
  bottom: 16,
  zIndex: 9999,
  maxWidth: 340,
  padding: "12px 14px",
  borderRadius: 10,
  border: "1px solid #4a4a6a",
  background: "#23233d",
  color: "#eee",
  boxShadow: "0 8px 24px rgba(0,0,0,0.45)",
  fontFamily: "system-ui, sans-serif",
  fontSize: 13,
  lineHeight: 1.45,
};

const buttonStyle: React.CSSProperties = {
  padding: "6px 12px",
  borderRadius: 6,
  border: "1px solid #6b6b9e",
  background: "#34345c",
  color: "#fff",
  cursor: "pointer",
  fontSize: 13,
};

const ghostButtonStyle: React.CSSProperties = {
  ...buttonStyle,
  background: "transparent",
  border: "1px solid transparent",
  color: "#bbb",
};

function shortBuildId(id: string | null): string | null {
  return id ? id.slice(0, 8) : null;
}

export default function PwaStatus({
  hasUnsavedChanges,
}: {
  hasUnsavedChanges: boolean;
}) {
  const status = useSyncExternalStore(
    subscribePwaStatus,
    getPwaStatus,
    getPwaStatus,
  );

  if (status.updateAvailable) {
    const current = shortBuildId(status.currentBuildId);
    const waiting = shortBuildId(status.waitingBuildId);
    return (
      <div style={cardStyle} role="status" data-testid="pwa-update-banner">
        <div style={{ fontWeight: 600, marginBottom: 4 }}>
          New editor version available
        </div>
        <div>
          {current && waiting
            ? `Build ${current} → ${waiting}. `
            : "A new build of the editor was deployed on this origin. "}
          {hasUnsavedChanges
            ? "You have unsaved changes. Updating reloads the editor — save first if you do not want to lose them. "
            : "Updating reloads the editor to the new version; saved projects on this origin stay in place. "}
          Until you confirm, this session keeps running the current version —
          nothing updates silently.
        </div>
        <div style={{ display: "flex", gap: 8, marginTop: 10 }}>
          <button
            type="button"
            style={buttonStyle}
            data-testid="pwa-update-now"
            onClick={applyWaitingUpdate}
          >
            {hasUnsavedChanges
              ? "Save risk understood — update & reload"
              : "Update & reload"}
          </button>
          <button
            type="button"
            style={ghostButtonStyle}
            data-testid="pwa-update-dismiss"
            onClick={dismissWaitingUpdate}
          >
            Not now
          </button>
        </div>
      </div>
    );
  }

  if (status.installAvailable && !status.standalone) {
    return (
      <div style={cardStyle} data-testid="pwa-install-card">
        <div style={{ marginBottom: 8 }}>
          Install Bevy 2D Editor as an app on this device? After the first load
          it reopens offline; your projects stay in this origin&apos;s storage.
        </div>
        <button
          type="button"
          style={buttonStyle}
          data-testid="pwa-install-btn"
          onClick={() => void promptInstall()}
        >
          Install app
        </button>
      </div>
    );
  }

  return null;
}
