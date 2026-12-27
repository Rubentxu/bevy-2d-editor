/**
 * PlayWindowDialog — explicit handoff of a precise project
 * revision to the local host for the native `play-window`
 * player (TASK-581, PG-08 R16).
 *
 * The browser page cannot launch a native window, connect to a
 * host service, or run anything on the machine — and this dialog
 * never pretends otherwise. Confirming only (a) builds a
 * downloadable package of ONE precise revision (saved /
 * temporary snapshot / saved-after-save) from this origin's
 * OPFS, and (b) shows the exact terminal command
 * (`play-window --scene … --project …`, TASK-575) plus the
 * package SHA-256 to verify before extracting. The user runs
 * the command themselves; nothing is launched or connected
 * silently, and a snapshot never mutates the draft or history
 * (AC1/AC2).
 *
 * With unsaved scene edits the revision choice is explicit and
 * required before Confirm enables: save first (existing
 * receipt-confirmed save flow) or a temporary snapshot
 * (package-only overlay; draft and history untouched). Cancel
 * (button or Escape) closes with zero effects.
 *
 * The origin line is part of AC3's honesty: the project lives in
 * THIS origin's storage, and opening the editor on another
 * port/origin shows a different (empty) project — changing port
 * never carries OPFS over.
 *
 * Text is in English, matching the rest of the visible UI.
 */

import { useEffect, useRef, useState } from "react";
import { useDialogKeyboard } from "../hooks/useDialogKeyboard";
import type {
  PlayWindowDialogState,
  PlayWindowDirtyChoice,
  PlayWindowHandoffMode,
} from "../services/play-window-handoff";

export interface PlayWindowDialogProps {
  /** Dialog state machine (never `closed` while mounted). */
  state: Exclude<PlayWindowDialogState, { kind: "closed" }>;
  /** Open scene's display name, for the current-scene radio label. */
  currentSceneName: string | null;
  /** Whether the open scene has unsaved edits. */
  dirty: boolean;
  /** `window.location.origin` — the storage this package came from. */
  origin: string;
  onConfirm: (args: {
    mode: PlayWindowHandoffMode;
    choice: PlayWindowDirtyChoice | "saved";
  }) => void;
  onCancel: () => void;
  /** Error → back to the choice screen (draft preserved). */
  onBack: () => void;
}

export default function PlayWindowDialog({
  state,
  currentSceneName,
  dirty,
  origin,
  onConfirm,
  onCancel,
  onBack,
}: PlayWindowDialogProps) {
  const { ref: overlayRef, onKeyDown: handleKeyDown } =
    useDialogKeyboard(onCancel);
  const [mode, setMode] = useState<PlayWindowHandoffMode>(
    state.kind === "done" ? "current-scene" : state.mode,
  );
  const [choice, setChoice] = useState<PlayWindowDirtyChoice | null>(null);
  const [copyState, setCopyState] = useState<"idle" | "copied" | "failed">(
    "idle",
  );
  const firstRadioRef = useRef<HTMLInputElement>(null);
  const closeRef = useRef<HTMLButtonElement>(null);

  const isDone = state.kind === "done";
  useEffect(() => {
    if (isDone) {
      closeRef.current?.focus();
    } else {
      firstRadioRef.current?.focus();
    }
  }, [isDone]);

  const working = state.kind === "working";
  const confirmDisabled =
    working || (dirty && state.kind === "choose" && choice === null);

  const handleCopy = async () => {
    if (state.kind !== "done") return;
    try {
      await navigator.clipboard.writeText(state.result.command);
      setCopyState("copied");
    } catch {
      setCopyState("failed");
    }
  };

  return (
    <div
      ref={overlayRef}
      className="dialog-overlay"
      data-testid="play-window-dialog"
      onClick={(e) => {
        if (e.target === e.currentTarget) onCancel();
      }}
      onKeyDown={handleKeyDown}
    >
      <div
        className="dialog"
        role="dialog"
        aria-modal="true"
        aria-labelledby="play-window-dialog-title"
        style={{ maxWidth: 640 }}
      >
        <h3 id="play-window-dialog-title" style={{ marginBottom: 8 }}>
          Play in native window
        </h3>

        {state.kind === "done" ? (
          <>
            <p style={{ color: "#cbd5e0", fontSize: 14, lineHeight: 1.5 }}>
              <strong>Package downloaded — nothing was launched.</strong>{" "}
              {state.result.downloadName} holds {state.result.fileCount} file(s)
              of this project ({state.result.revision} revision). Verify its
              SHA-256, extract it, and run the command below in a terminal to
              open the native window yourself.
            </p>
            <dl
              data-testid="play-window-result"
              style={{ fontSize: 13, lineHeight: 1.6, color: "#cbd5e0" }}
            >
              <div>
                <dt style={{ display: "inline", fontWeight: 600 }}>Scene: </dt>
                <dd style={{ display: "inline" }}>
                  {state.result.sceneName ?? state.result.sceneId ?? "?"} (
                  {state.result.scenePath})
                </dd>
              </div>
              {state.result.startResolution && (
                <div>
                  <dt style={{ display: "inline", fontWeight: 600 }}>
                    Start scene resolved from:{" "}
                  </dt>
                  <dd style={{ display: "inline" }}>
                    {state.result.startResolution}
                  </dd>
                </div>
              )}
              <div>
                <dt style={{ display: "inline", fontWeight: 600 }}>
                  Package SHA-256:{" "}
                </dt>
                <dd
                  style={{ display: "inline", wordBreak: "break-all" }}
                  data-testid="play-window-result-sha"
                >
                  {state.result.packageSha256}
                </dd>
              </div>
              <div>
                <dt style={{ display: "inline", fontWeight: 600 }}>
                  Scene SHA-256:{" "}
                </dt>
                <dd
                  style={{ display: "inline", wordBreak: "break-all" }}
                  data-testid="play-window-scene-sha"
                >
                  {state.result.sceneSha256}
                </dd>
              </div>
            </dl>
            <pre
              data-testid="play-window-result-command"
              style={{
                fontSize: 12,
                lineHeight: 1.5,
                background: "var(--color-bg-inset, #1a202c)",
                padding: 10,
                borderRadius: 6,
                overflowX: "auto",
                whiteSpace: "pre",
              }}
            >
              {state.result.command}
            </pre>
            {copyState === "copied" && (
              <p role="status" style={{ fontSize: 13 }}>
                Command copied.
              </p>
            )}
            {copyState === "failed" && (
              <p role="status" style={{ fontSize: 13 }}>
                Copy failed — select the command text above and copy it
                manually.
              </p>
            )}
            <div className="dialog-actions">
              <button
                type="button"
                onClick={() => void handleCopy()}
                data-testid="play-window-copy-btn"
              >
                Copy command
              </button>
              <button
                ref={closeRef}
                type="button"
                className="primary"
                onClick={onCancel}
                data-testid="play-window-close-btn"
              >
                Close
              </button>
            </div>
          </>
        ) : (
          <>
            <p style={{ color: "#cbd5e0", fontSize: 14, lineHeight: 1.5 }}>
              This page cannot launch a native window or connect to your
              machine. Confirming downloads a package of one precise revision
              plus the exact <code>play-window</code> command to run in a
              terminal — nothing is launched, connected or executed from here.
            </p>
            <p
              data-testid="play-window-origin"
              style={{ color: "#cbd5e0", fontSize: 13, lineHeight: 1.5 }}
            >
              This project lives in this origin&apos;s browser storage (
              <code>{origin}</code>). Opening the editor on another port or
              origin shows a different, empty project — it does not carry this
              one over.
            </p>

            {state.kind === "error" && (
              <p
                role="alert"
                data-testid="play-window-error"
                style={{ color: "#fbd38d", fontSize: 14, lineHeight: 1.5 }}
              >
                {state.message}
              </p>
            )}

            <fieldset style={{ margin: "10px 0" }}>
              <legend style={{ fontWeight: 600, fontSize: 14 }}>
                Which scene opens in the window?
              </legend>
              <label
                style={{ display: "block", fontSize: 14, padding: "4px 0" }}
              >
                <input
                  ref={firstRadioRef}
                  type="radio"
                  name="play-window-mode"
                  data-testid="play-window-mode-current"
                  checked={mode === "current-scene"}
                  disabled={working}
                  onChange={() => setMode("current-scene")}
                />{" "}
                Current scene
                {currentSceneName ? ` — ${currentSceneName}` : ""}
              </label>
              <label
                style={{ display: "block", fontSize: 14, padding: "4px 0" }}
              >
                <input
                  type="radio"
                  name="play-window-mode"
                  data-testid="play-window-mode-start"
                  checked={mode === "project-start"}
                  disabled={working}
                  onChange={() => setMode("project-start")}
                />{" "}
                Project from its start scene (project.json{" "}
                <code>active_scene</code>)
              </label>
            </fieldset>

            {dirty ? (
              <fieldset style={{ margin: "10px 0" }}>
                <legend style={{ fontWeight: 600, fontSize: 14 }}>
                  The current scene has unsaved edits. Package which revision?
                </legend>
                <label
                  style={{ display: "block", fontSize: 14, padding: "4px 0" }}
                >
                  <input
                    type="radio"
                    name="play-window-revision"
                    data-testid="play-window-revision-save"
                    checked={choice === "save-first"}
                    disabled={working}
                    onChange={() => setChoice("save-first")}
                  />{" "}
                  Save first, then package the saved revision
                </label>
                <label
                  style={{ display: "block", fontSize: 14, padding: "4px 0" }}
                >
                  <input
                    type="radio"
                    name="play-window-revision"
                    data-testid="play-window-revision-snapshot"
                    checked={choice === "snapshot"}
                    disabled={working}
                    onChange={() => setChoice("snapshot")}
                  />{" "}
                  Temporary snapshot — package the current edits without saving
                  (draft and history stay untouched)
                </label>
              </fieldset>
            ) : (
              <p style={{ color: "#cbd5e0", fontSize: 13, lineHeight: 1.5 }}>
                The current scene is saved; the package will hold the saved
                revision exactly as stored in this origin.
              </p>
            )}

            {working && (
              <p role="status" style={{ fontSize: 13 }}>
                Preparing the package from this origin&apos;s storage…
              </p>
            )}

            <div className="dialog-actions">
              {state.kind === "error" ? (
                <button
                  type="button"
                  onClick={onBack}
                  data-testid="play-window-back-btn"
                >
                  Back
                </button>
              ) : null}
              <button
                type="button"
                onClick={onCancel}
                data-testid="play-window-cancel-btn"
              >
                Cancel
              </button>
              <button
                type="button"
                className="primary"
                disabled={confirmDisabled}
                data-testid="play-window-confirm-btn"
                onClick={() =>
                  onConfirm({
                    mode,
                    choice: dirty ? (choice ?? "snapshot") : "saved",
                  })
                }
              >
                {dirty
                  ? "Download package"
                  : "Download package (saved revision)"}
              </button>
            </div>
          </>
        )}
      </div>
    </div>
  );
}
