import {
  useCallback,
  useEffect,
  useMemo,
  useState,
  useRef,
  type ReactNode,
} from "react";
import { createPortal } from "react-dom";
import CodeMirror, { Extension, EditorView } from "@uiw/react-codemirror";
import { rust } from "@codemirror/lang-rust";
import { vscodeDark } from "@uiw/codemirror-theme-vscode";

import { useCodeFiles } from "../hooks/useCodeFiles";
import type { SourceFile } from "../services/code-files";
import PromptDialog from "./PromptDialog";
import ConfirmDialog from "./ConfirmDialog";
import CodeUnsavedChangesDialog from "./CodeUnsavedChangesDialog";
import {
  PendingIntentGate,
  clampSelectionOffsets,
  decideSessionRestore,
  type CodeEditorReturnSession,
} from "../hooks/code-file-intent";
import type { NavigationTarget } from "../types/navigation";

/**
 * TASK-469: the save/discard pair the composition root holds for the
 * dirty guard. Declared once here and imported by App.tsx (type-only)
 * instead of restating the pair per consumer; `save` is the strict
 * hook save — it rejects unless the active draft was confirmed in
 * storage, and the guard continues only on fulfillment.
 */
export interface CodeEditorActions {
  save: () => Promise<void>;
  discard: () => Promise<void>;
  /**
   * TASK-781: return keyboard focus to the editor surface.
   * The composition root calls this after the code-leave
   * guard settles by cancel, so cancelling a tool change
   * lands the user back in their draft — cursor and
   * selection intact — instead of on the tab that opened
   * the dialog. Optional: compositions without the editor
   * simply skip the restore.
   */
  focusEditor?: () => void;
  /**
   * TASK-523: live draft snapshot for project-backup export — the
   * exact text/dirty state of the active file (render-mirrored ref,
   * never a stale closure), or null when no file is open. Optional
   * so older registrations keep compiling.
   */
  getDraft?: () => {
    id: string;
    opfsPath: string;
    content: string;
    dirty: boolean;
  } | null;
}

/**
 * TASK-470: a file-switch/create intent deferred behind the
 * unsaved-changes decision. Nothing is issued (no read, no
 * create) until the user saves, discards or cancels.
 * TASK-492: every offer carries a unique intentId and is
 * claimed through `PendingIntentGate`, so the dialog resolves
 * exactly once — cancel/escape during the save flight settles
 * it, and the save's later completion claims no continuation.
 */
type PendingFileIntent =
  | { intentId: number; kind: "open"; id: string }
  | { intentId: number; kind: "create"; name: string };

/**
 * Props for CodeEditor — extends the hook's state with navigation support.
 */
export interface CodeEditorProps {
  /** Jump-to-source navigation target from App.tsx pendingNavigation state. */
  navigationTarget?: NavigationTarget | null;
  /** Called when the editor has scrolled to the navigation target. */
  onEditorReady?: () => void;
  /**
   * TASK-28: report dirty state (and current file name) up to the
   * composition root so the document dirty guard can defer mode
   * switches instead of unmounting this editor over unsaved edits.
   */
  onDirtyChange?: (dirty: boolean, fileName: string | null) => void;
  /**
   * TASK-28: register save/discard actions with the composition
   * root (refs today; null on unmount). `discard` reloads the
   * current file, dropping edits by explicit user choice.
   */
  registerCodeActions?: (actions: CodeEditorActions | null) => void;
  /**
   * TASK-781: return-session slot held by the composition
   * root (this editor unmounts on every mode exit). The
   * editor mirrors the active file + cursor here on every
   * selection change and reopens that file at that cursor
   * on the next mount. Optional: isolated mounts fall back
   * to a mount-local slot (no cross-mode memory).
   */
  codeSessionRef?: { current: CodeEditorReturnSession | null };
}

/**
 * Code editor surface — Rust syntax-highlighted CodeMirror 6 backed by
 * the Project's OPFS source store.
 *
 * Mirrors the LogicGraphEditor single-component grain (palette + canvas in one).
 * File list panel on the left; CodeMirror on the right.
 *
 * Save trigger: Ctrl+S (Windows/Linux) / Cmd+S (Mac).
 * Load/save failures surface as a dismissible error bar at the top of the editor.
 *
 * TASK-134 (F3): this component mounts from the right outline dock,
 * but a ~320px strip cannot host a code editor (TASK-129 F3: the
 * empty state wrapped mid-button at the strip edge). Following the
 * TASK-131 LogicGraphEditor pattern, when the center dock canvas
 * (`.dock-center-canvas`) exists the whole surface portals into it;
 * in compact layout (center unmounted on the Outline tab) it renders
 * in place at full width as before.
 *
 * TASK-781: leaving code mode and coming back recovers the
 * active file and cursor from the return session held above
 * this component; cancelling the unsaved-changes guard
 * (Escape included) hands focus back to this surface; Tab
 * and Shift+Tab traverse out of the editor to the file list
 * and document tabs instead of trapping the keyboard user.
 */
export default function CodeEditor({
  navigationTarget,
  onEditorReady,
  onDirtyChange,
  registerCodeActions,
  codeSessionRef,
}: CodeEditorProps = {}) {
  const {
    files,
    listError,
    currentId,
    content,
    dirty,
    error,
    open,
    save,
    saveFromShortcut,
    create,
    setContent,
    delete: deleteFile,
  } = useCodeFiles();

  // EditorView ref for programmatic scroll navigation
  const viewRef = useRef<EditorView | null>(null);

  // TASK-781: return-session slot (see the prop doc). The
  // internal fallback keeps isolated mounts working without
  // cross-mode memory; the composition root supplies the
  // durable slot so the file + cursor survive unmount.
  const internalSessionRef = useRef<CodeEditorReturnSession | null>(null);
  const sessionRef = codeSessionRef ?? internalSessionRef;

  // TASK-781: focus back into the editor after a guard dialog
  // settles by cancel. The dialog restores focus to its
  // opener on unmount and re-asserts it one frame later
  // (TASK-42 backstop in useDialogKeyboard); landing two
  // frames out puts the editor last in that settle order,
  // so the user resumes typing in the draft they kept.
  const focusEditor = useCallback(() => {
    requestAnimationFrame(() => {
      requestAnimationFrame(() => {
        viewRef.current?.focus();
      });
    });
  }, []);

  // TASK-134 (F3): portal target — the center dock canvas region,
  // rendered by CenterDock next to this dock-mounted surface. This
  // component only mounts in code mode, so a mount-time lookup is
  // enough; absent host (compact Outline tab) keeps in-place render.
  const [centerHost, setCenterHost] = useState<HTMLElement | null>(null);
  useEffect(() => {
    const host = document.querySelector<HTMLElement>(".dock-center-canvas");
    if (host) setCenterHost(host);
  }, []);

  const renderSurface = useCallback(
    (surface: ReactNode): ReactNode => {
      if (!centerHost) return surface;
      return createPortal(
        <div className="code-editor-host" data-testid="code-editor-host">
          {surface}
        </div>,
        centerHost,
      );
    },
    [centerHost],
  );

  // TASK-28: lift dirty state + save/discard actions to the
  // composition root for the document dirty guard. Reporting is
  // change-only (ref-guarded) to avoid render loops via App state.
  const reportedDirtyRef = useRef<{ dirty: boolean; file: string | null }>({
    dirty: false,
    file: null,
  });
  const currentFileName =
    currentId !== null
      ? (files.find((f) => f.id === currentId)?.name ?? currentId)
      : null;
  // TASK-523: render-mirrored live draft for backup export (same
  // latest-ref pattern as saveRef below) — `getDraft` reads this, so
  // it always sees the current text even between effect runs.
  const draftSnapshotRef = useRef<{
    id: string | null;
    content: string;
    dirty: boolean;
  }>({ id: null, content: "", dirty: false });
  draftSnapshotRef.current = { id: currentId, content, dirty };
  useEffect(() => {
    const prev = reportedDirtyRef.current;
    if (prev.dirty === dirty && prev.file === currentFileName) return;
    reportedDirtyRef.current = { dirty, file: currentFileName };
    onDirtyChange?.(dirty, currentFileName);
  }, [dirty, currentFileName, onDirtyChange]);

  // Latest save/open for the discard closure (reload current file).
  const saveRef = useRef(save);
  saveRef.current = save;
  const openRef = useRef(open);
  openRef.current = open;
  const currentIdForDiscardRef = useRef<string | null>(null);
  useEffect(() => {
    currentIdForDiscardRef.current = currentId;
  }, [currentId]);
  useEffect(() => {
    registerCodeActions?.({
      getDraft: () => {
        const snap = draftSnapshotRef.current;
        if (!snap.id) return null;
        return {
          id: snap.id,
          opfsPath: `sources/${snap.id}.rs`,
          content: snap.content,
          dirty: snap.dirty,
        };
      },
      save: () => saveRef.current(),
      discard: async () => {
        const id = currentIdForDiscardRef.current;
        // TASK-470: explicit reload — bypass the dirty guard that
        // now protects the draft on ordinary opens.
        if (id) await openRef.current(id, { forceReload: true });
      },
      focusEditor,
    });
    return () => registerCodeActions?.(null);
  }, [registerCodeActions, focusEditor]);

  // On unmount the dirty report must not linger in the composition
  // root (the guard already resolved before any guarded unmount).
  const onDirtyChangeRef = useRef(onDirtyChange);
  onDirtyChangeRef.current = onDirtyChange;
  useEffect(() => {
    return () => {
      reportedDirtyRef.current = { dirty: false, file: null };
      onDirtyChangeRef.current?.(false, null);
    };
  }, []);

  // Scroll to target line when navigationTarget changes
  useEffect(() => {
    if (!navigationTarget || !viewRef.current) return;
    if (viewRef.current.state.doc.lines < navigationTarget.line) return;
    try {
      const lineStart = viewRef.current.state.doc.line(
        navigationTarget.line,
      ).from;
      viewRef.current.dispatch({
        selection: { anchor: lineStart },
        effects: EditorView.scrollIntoView(lineStart, { y: "center" }),
      });
      onEditorReady?.();
    } catch {
      // Line number out of range — ignore
    }
  }, [navigationTarget, onEditorReady]);

  // TASK-781: returning to code mode recovers the file left
  // open. A fresh mount starts with no active file; when the
  // return session names one (and no jump-to-source for a
  // different file owns the landing), reopen it once. The
  // latch is per mount: a failed reopen (file removed while
  // away) surfaces through the hook error and never retries
  // in a loop.
  const restoreAttemptedRef = useRef(false);
  const pendingRestoreRef = useRef<CodeEditorReturnSession | null>(null);
  useEffect(() => {
    if (restoreAttemptedRef.current) return;
    const session = sessionRef.current;
    if (
      decideSessionRestore({
        sessionFileId: session?.fileId ?? null,
        navigationFileId: navigationTarget?.fileId ?? null,
        activeFileId: currentId,
      }) !== "restore" ||
      !session
    ) {
      return;
    }
    restoreAttemptedRef.current = true;
    pendingRestoreRef.current = session;
    void open(session.fileId).catch(() => undefined);
  }, [currentId, navigationTarget, open, sessionRef]);

  // TASK-781: land the remembered cursor on the reopened
  // file. Runs once the open has applied (active id and text
  // committed, view created); offsets clamp into the
  // reopened document, which may have shrunk while away. The
  // pending restore stays armed until the editor first gains
  // focus (see the focus handler in the extensions below):
  // Tabbing into the surface collapses the DOM selection
  // before CodeMirror syncs it, so the apply-time dispatch
  // alone does not survive a keyboard entry.
  const restoreDispatchedRef = useRef(false);
  useEffect(() => {
    const pending = pendingRestoreRef.current;
    if (!pending || restoreDispatchedRef.current) return;
    if (currentId === null) return;
    if (currentId !== pending.fileId) {
      pendingRestoreRef.current = null;
      return;
    }
    const view = viewRef.current;
    if (!view) return;
    restoreDispatchedRef.current = true;
    const { anchor, head } = clampSelectionOffsets(
      pending.anchor,
      pending.head,
      view.state.doc.length,
    );
    const main = view.state.selection.main;
    if (main.anchor !== anchor || main.head !== head) {
      view.dispatch({
        selection: { anchor, head },
        effects: EditorView.scrollIntoView(anchor, { y: "center" }),
      });
    }
  }, [currentId, content]);

  // Error toast visibility
  const [errorVisible, setErrorVisible] = useState(false);
  const [errorMessage, setErrorMessage] = useState<string | null>(null);

  // T3.2 — dialog state (replaces window.prompt/confirm)
  const [createFileDialogOpen, setCreateFileDialogOpen] = useState(false);
  // TASK-470 + TASK-492: deferred open/create intent behind the
  // unsaved decision, gated for single resolution. The gate (ref)
  // is the authority every handler claims through — continuations
  // never trust the render closure captured before an `await`.
  // React state only mirrors it for rendering/busy.
  const pendingGateRef = useRef<PendingIntentGate<PendingFileIntent> | null>(
    null,
  );
  if (pendingGateRef.current === null) {
    pendingGateRef.current = new PendingIntentGate<PendingFileIntent>();
  }
  const pendingIntentSeqRef = useRef(0);
  const [pendingIntent, setPendingIntentState] =
    useState<PendingFileIntent | null>(null);
  const [pendingBusy, setPendingBusy] = useState(false);
  const syncPendingFromGate = useCallback(() => {
    const gate = pendingGateRef.current;
    if (!gate) return;
    setPendingIntentState(gate.intent);
    setPendingBusy(gate.busy);
  }, []);
  const offerPendingIntent = useCallback(
    (
      intent: { kind: "open"; id: string } | { kind: "create"; name: string },
    ) => {
      const intentId = ++pendingIntentSeqRef.current;
      pendingGateRef.current?.open({
        ...intent,
        intentId,
      } as PendingFileIntent);
      syncPendingFromGate();
    },
    [syncPendingFromGate],
  );
  const [deleteFileId, setDeleteFileId] = useState<string | null>(null);
  const [deleteFileName, setDeleteFileName] = useState("");

  // Show error toast whenever the hook reports an error; hide it
  // once the hook clears it (TASK-469: a recovered save must not
  // leave the previous failure on screen).
  useEffect(() => {
    if (error) {
      setErrorMessage(error);
      setErrorVisible(true);
    } else {
      setErrorVisible(false);
      setErrorMessage(null);
    }
  }, [error]);

  const dismissError = useCallback(() => {
    setErrorVisible(false);
    setErrorMessage(null);
  }, []);

  // Ctrl+S / Cmd+S → save. TASK-469: the shortcut goes through the
  // non-rejecting wrapper so failures surface in the error bar
  // instead of becoming unhandled rejections.
  useEffect(() => {
    const handler = (e: KeyboardEvent) => {
      if ((e.ctrlKey || e.metaKey) && e.key === "s") {
        e.preventDefault();
        void saveFromShortcut();
      }
    };
    window.addEventListener("keydown", handler);
    return () => window.removeEventListener("keydown", handler);
  }, [saveFromShortcut]);

  // onChange fires on every keystroke. Skip no-op programmatic syncs
  // by comparing against the hook's current content.
  const handleChange = useCallback(
    (value: string) => {
      if (value === content) return;
      setContent(value);
    },
    [setContent, content],
  );

  // TASK-781: mirror the live cursor into the return session
  // on every selection/text change (ref write only — no
  // re-render), so leaving and returning to code mode lands
  // on the same file at the same cursor.
  const sessionListener = useMemo(
    () =>
      EditorView.updateListener.of((update) => {
        if (!update.selectionSet && !update.docChanged) return;
        const fileId = currentIdForDiscardRef.current;
        if (!fileId) return;
        const sel = update.state.selection.main;
        sessionRef.current = {
          fileId,
          anchor: sel.anchor,
          head: sel.head,
        };
      }),
    [sessionRef],
  );

  // TASK-781 AC3: Tab/Shift+Tab leave the editor for the
  // surrounding chrome instead of CodeMirror's default
  // indent commands, which trap keyboard users inside the
  // surface with no way back to the file list or the
  // document tabs. The view enables tab-focus mode on
  // creation (see onCreateEditor), CodeMirror's sanctioned
  // switch: Tab bindings go away and the browser's own
  // focus order takes over. Indentation stays available
  // via Ctrl+[ / Ctrl+].
  const tabTraverse = useMemo(
    () =>
      EditorView.domEventHandlers({
        // TASK-781: first keyboard/programmatic focus after a
        // return-restore re-applies the remembered selection
        // (Tab entry collapses the DOM selection first). A
        // pointer press wins instead: mousedown disarms the
        // pending restore below, so a click places the caret
        // exactly where the user clicked.
        focus(_event, view) {
          const pending = pendingRestoreRef.current;
          if (!pending) return false;
          pendingRestoreRef.current = null;
          if (currentIdForDiscardRef.current !== pending.fileId) {
            return false;
          }
          const { anchor, head } = clampSelectionOffsets(
            pending.anchor,
            pending.head,
            view.state.doc.length,
          );
          const main = view.state.selection.main;
          if (main.anchor !== anchor || main.head !== head) {
            view.dispatch({ selection: { anchor, head } });
          }
          return false;
        },
        mousedown() {
          pendingRestoreRef.current = null;
          return false;
        },
      }),
    [],
  );

  // Extensions for CodeMirror: Rust language + VS Code dark theme.
  const extensions = useMemo<Extension[]>(
    () => [rust(), sessionListener, tabTraverse],
    [sessionListener, tabTraverse],
  );

  const runCreate = useCallback(
    async (name: string, force: boolean) => {
      try {
        await create(name, { force });
      } catch (e) {
        console.error("CodeEditor: create failed:", e);
      }
    },
    [create],
  );

  // TASK-470: guarded file open. Reopening the active file keeps
  // the draft untouched; switching away from a dirty draft defers
  // behind the save/discard/cancel decision (no read issued yet);
  // a clean switch opens directly.
  // TASK-518 AC3: clicking the active file is an explicit stay —
  // delegate to the hook (no render-closure early return) so its
  // keep-active decision supersedes an open of another file that
  // is still in flight; the late reply is then dropped silently.
  const requestOpen = useCallback(
    async (id: string) => {
      if (id === currentId) {
        try {
          await open(id);
        } catch (e) {
          console.error("CodeEditor: open failed:", e);
        }
        return;
      }
      if (dirty) {
        offerPendingIntent({ kind: "open", id });
        return;
      }
      try {
        await open(id);
      } catch (e) {
        console.error("CodeEditor: open failed:", e);
      }
    },
    [currentId, dirty, open, offerPendingIntent],
  );

  const handleCreateFileSubmit = useCallback(
    async (name: string) => {
      setCreateFileDialogOpen(false);
      // TASK-470: with a dirty draft, ask first — the file is not
      // created until the user saves or discards (cancel creates
      // nothing).
      if (dirty && currentId) {
        offerPendingIntent({ kind: "create", name });
        return;
      }
      await runCreate(name, false);
    },
    [dirty, currentId, runCreate, offerPendingIntent],
  );

  // TASK-470: resolve the deferred intent reusing the TASK-469
  // strict save — a rejected save keeps dialog, intent and draft
  // (the cause surfaces in the editor error bar); discard forces
  // the switch/creation past the hook dirty guard.
  // TASK-492: every resolution is claimed through the gate with
  // the intent id captured at claim time. A cancel/escape or a
  // newer offer during the save flight settles/supersedes that
  // id, so the flight's completion claims no continuation; a
  // double click claims the save slot (and later the
  // continuation) at most once.
  const handlePendingSave = useCallback(async () => {
    const gate = pendingGateRef.current;
    if (!gate) return;
    const claimed = gate.beginSave();
    if (!claimed) return;
    syncPendingFromGate();
    try {
      await save();
    } catch {
      gate.failSave(claimed.intentId);
      syncPendingFromGate();
      return;
    }
    const intent = gate.claimSaveContinuation(claimed.intentId);
    if (!intent) return;
    syncPendingFromGate();
    if (intent.kind === "open") {
      try {
        await open(intent.id);
      } catch (e) {
        console.error("CodeEditor: open failed:", e);
      }
    } else {
      await runCreate(intent.name, false);
    }
  }, [save, open, runCreate, syncPendingFromGate]);

  const handlePendingDiscard = useCallback(async () => {
    const gate = pendingGateRef.current;
    if (!gate) return;
    const intent = gate.claimDiscard();
    if (!intent) return;
    syncPendingFromGate();
    if (intent.kind === "open") {
      try {
        await open(intent.id, { forceReload: true });
      } catch (e) {
        console.error("CodeEditor: open failed:", e);
      }
    } else {
      await runCreate(intent.name, true);
    }
  }, [open, runCreate, syncPendingFromGate]);

  const handlePendingCancel = useCallback(() => {
    pendingGateRef.current?.cancel();
    syncPendingFromGate();
    // TASK-781: the draft, cursor and selection never left
    // the editor — hand keyboard focus back to it.
    focusEditor();
  }, [syncPendingFromGate, focusEditor]);

  const handleDeleteFile = useCallback(
    (id: string) => {
      const file = files.find((f) => f.id === id);
      setDeleteFileId(id);
      setDeleteFileName(file?.name ?? id);
    },
    [files],
  );

  const handleDeleteFileConfirm = useCallback(async () => {
    if (!deleteFileId) return;
    await deleteFile(deleteFileId);
    setDeleteFileId(null);
    setDeleteFileName("");
  }, [deleteFileId, deleteFile]);

  const handleDeleteFileCancel = useCallback(() => {
    setDeleteFileId(null);
    setDeleteFileName("");
  }, []);

  const handleNewClick = useCallback(() => {
    setCreateFileDialogOpen(true);
  }, []);

  // ── Render ────────────────────────────────────────────────────────────────

  if (files.length === 0) {
    return renderSurface(
      <div
        data-testid="code-editor"
        style={{
          display: "flex",
          flexDirection: "column",
          alignItems: "center",
          justifyContent: "center",
          height: "100%",
          width: "100%",
          color: "#888",
          fontFamily: "var(--font-mono, monospace)",
          fontSize: 14,
          gap: 12,
          padding: 16,
          textAlign: "center",
          boxSizing: "border-box",
        }}
      >
        {/* TASK-471: a failed list read is not an empty folder —
            say so instead of claiming there are no files yet. */}
        {listError && (
          <div
            data-testid="code-list-error"
            role="alert"
            style={{
              maxWidth: 420,
              padding: "6px 12px",
              background: "#5a2d0c",
              color: "#ffd9a0",
              fontSize: 12,
            }}
          >
            Couldn’t refresh the source file list: {listError}
          </div>
        )}
        <span style={{ maxWidth: 420 }}>
          {listError ? "Source file list unavailable" : "No source files yet"}
        </span>
        <button
          onClick={handleNewClick}
          style={{ padding: "4px 12px", cursor: "pointer" }}
        >
          + New File
        </button>
        {/* TASK-28 repair: the create dialog state was only rendered
            in the non-empty branch below, so "+ Create one" in this
            empty state set state nothing rendered (dead button). */}
        {createFileDialogOpen && (
          <PromptDialog
            title="New File"
            label="File name"
            placeholder="main.rs"
            defaultValue="main.rs"
            onConfirm={handleCreateFileSubmit}
            onCancel={() => setCreateFileDialogOpen(false)}
          />
        )}
        {pendingIntent && (
          <CodeUnsavedChangesDialog
            logicalPath={currentFileName ?? "source file"}
            onSave={() => void handlePendingSave()}
            onDiscard={() => void handlePendingDiscard()}
            onCancel={handlePendingCancel}
            busy={pendingBusy}
          />
        )}
      </div>,
    );
  }

  return renderSurface(
    <div
      style={{ display: "flex", height: "100%", width: "100%" }}
      data-testid="code-editor"
    >
      {/* ── File list panel ────────────────────────────────────────────── */}
      <div
        style={{
          width: 200,
          borderRight: "1px solid #3c3c3c",
          display: "flex",
          flexDirection: "column",
          background: "#1e1e1e",
          color: "#cccccc",
          fontSize: 13,
        }}
      >
        <div
          style={{
            padding: "8px 8px 4px",
            fontWeight: 600,
            fontSize: 11,
            textTransform: "uppercase",
            color: "#888",
            letterSpacing: "0.05em",
          }}
        >
          Source Files
        </div>

        {/* TASK-471: on a failed refresh the list below is the last
            known one — flag it instead of silently presenting it
            as current (or, worse, as empty). */}
        {listError && (
          <div
            data-testid="code-list-error"
            role="alert"
            style={{
              padding: "6px 12px",
              background: "#5a2d0c",
              color: "#ffd9a0",
              fontSize: 12,
            }}
          >
            Couldn’t refresh the source file list: {listError}
          </div>
        )}

        {/* File list */}
        <div style={{ flex: 1, overflowY: "auto" }}>
          {files.map((file: SourceFile) => (
            <FileListItem
              key={file.id}
              file={file}
              isActive={file.id === currentId}
              onOpen={() => void requestOpen(file.id)}
              onDelete={() => void handleDeleteFile(file.id)}
            />
          ))}
        </div>

        {/* New file button */}
        <div style={{ padding: 8, borderTop: "1px solid #3c3c3c" }}>
          <button
            onClick={handleNewClick}
            style={{
              width: "100%",
              padding: "4px 8px",
              cursor: "pointer",
              background: "#2d2d2d",
              color: "#cccccc",
              border: "1px solid #3c3c3c",
              borderRadius: 3,
              fontSize: 12,
            }}
          >
            + New File
          </button>
        </div>
      </div>

      {/* ── Editor panel ───────────────────────────────────────────────── */}
      <div style={{ flex: 1, display: "flex", flexDirection: "column" }}>
        {/* Error toast */}
        {errorVisible && errorMessage && (
          <div
            style={{
              padding: "6px 12px",
              background: "#c0392b",
              color: "#fff",
              fontSize: 12,
              display: "flex",
              justifyContent: "space-between",
              alignItems: "center",
              cursor: "pointer",
            }}
            onClick={dismissError}
            title="Click to dismiss"
          >
            <span>{errorMessage}</span>
            <span style={{ opacity: 0.7 }}>✕</span>
          </div>
        )}

        {/* Status bar */}
        {currentId && (
          <div
            style={{
              padding: "4px 12px",
              background: "#252526",
              borderBottom: "1px solid #3c3c3c",
              fontSize: 11,
              color: dirty ? "#ce9178" : "#6a9955",
              fontFamily: "var(--font-mono, monospace)",
            }}
          >
            {files.find((f) => f.id === currentId)?.name ?? currentId}
            {dirty ? " • unsaved" : ""}
          </div>
        )}

        {/* CodeMirror editor */}
        {currentId ? (
          <div style={{ flex: 1, overflow: "hidden" }}>
            <CodeMirror
              value={content}
              height="100%"
              extensions={extensions}
              theme={vscodeDark}
              onChange={handleChange}
              style={{ height: "100%" }}
              basicSetup={true}
              onCreateEditor={(view) => {
                viewRef.current = view;
                // TASK-781 AC3: never trap the keyboard user
                // in the surface — Tab/Shift+Tab traverse to
                // the surrounding chrome (browser order).
                view.setTabFocusMode(true);
              }}
            />
          </div>
        ) : (
          <div
            style={{
              flex: 1,
              display: "flex",
              alignItems: "center",
              justifyContent: "center",
              color: "#666",
              fontFamily: "var(--font-mono, monospace)",
              fontSize: 14,
            }}
          >
            Select a file from the list
          </div>
        )}
      </div>

      {/* T3.2 — in-app dialogs replacing window.prompt/confirm */}
      {createFileDialogOpen && (
        <PromptDialog
          title="New File"
          label="File name"
          placeholder="main.rs"
          defaultValue="main.rs"
          onConfirm={handleCreateFileSubmit}
          onCancel={() => setCreateFileDialogOpen(false)}
        />
      )}

      {pendingIntent && (
        <CodeUnsavedChangesDialog
          logicalPath={currentFileName ?? "source file"}
          onSave={() => void handlePendingSave()}
          onDiscard={() => void handlePendingDiscard()}
          onCancel={handlePendingCancel}
          busy={pendingBusy}
        />
      )}

      {deleteFileId && (
        <ConfirmDialog
          title="Delete Source File"
          message={`Delete "${deleteFileName}"? This cannot be undone.`}
          confirmLabel="Delete"
          onConfirm={handleDeleteFileConfirm}
          onCancel={handleDeleteFileCancel}
          danger
        />
      )}
    </div>,
  );
}

// ── FileListItem ────────────────────────────────────────────────────────────

interface FileListItemProps {
  file: SourceFile;
  isActive: boolean;
  onOpen: () => void;
  onDelete: () => void;
}

function FileListItem({ file, isActive, onOpen, onDelete }: FileListItemProps) {
  return (
    <div
      onClick={onOpen}
      onKeyDown={(e) => {
        // TASK-781 AC3: the file list is keyboard operable —
        // Tab reaches an entry, Enter/Space opens it (same
        // activation as the click).
        if (e.key === "Enter" || e.key === " ") {
          e.preventDefault();
          onOpen();
        }
      }}
      tabIndex={0}
      role="button"
      aria-label={`Open ${file.name}`}
      aria-current={isActive || undefined}
      data-testid="code-file-item"
      data-file-id={file.id}
      style={{
        padding: "6px 8px",
        cursor: "pointer",
        background: isActive ? "#37373d" : "transparent",
        color: isActive ? "#e0e0e0" : "#cccccc",
        borderLeft: isActive ? "2px solid #007acc" : "2px solid transparent",
        fontSize: 13,
        display: "flex",
        justifyContent: "space-between",
        alignItems: "center",
        userSelect: "none",
      }}
    >
      <span
        style={{
          overflow: "hidden",
          textOverflow: "ellipsis",
          whiteSpace: "nowrap",
          flex: 1,
        }}
        title={file.name}
      >
        {file.name}
      </span>
      <button
        onClick={(e) => {
          e.stopPropagation();
          onDelete();
        }}
        title={`Delete ${file.name}`}
        aria-label={`Delete ${file.name}`}
        style={{
          background: "none",
          border: "none",
          color: "#888",
          cursor: "pointer",
          padding: "0 2px",
          fontSize: 11,
          lineHeight: 1,
          flexShrink: 0,
          marginLeft: 4,
        }}
      >
        ✕
      </button>
    </div>
  );
}
