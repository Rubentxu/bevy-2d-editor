import {
  useEffect,
  useState,
  useCallback,
  useRef,
  useSyncExternalStore,
} from "react";
import { CodeFileListController } from "./code-file-list-controller";
import {
  listSourceFiles,
  readSourceFile,
  writeSourceFile,
  createSourceFile,
  deleteSourceFile,
} from "../services/code-files";

/**
 * React hook for source file state and operations.
 *
 * Manages:
 * - File list (list of all source files)
 * - Current file id and content
 * - Dirty state (content has unsaved edits, computed against last-saved snapshot)
 * - Error state (last operation error)
 * - Polling refresh for file list (≥1 s degraded; own create/delete
 *   operations invalidate immediately via `refresh`)
 *
 * Does NOT manage undo/redo — source files are raw text edits without
 * an operation log (per design.md §Scope discipline).
 *
 * Race-condition guards:
 * - `setContent` only marks dirty when content actually changes (vs last-saved snapshot)
 * - TASK-469: `save` is strict — it resolves only when the call-time
 *   snapshot reached storage and the live draft still equals it, and
 *   rejects with the cause otherwise. Writes serialize through a
 *   tail promise so overlapping saves cannot land out of order;
 *   same-revision repeats share the in-flight attempt.
 * `saveFromShortcut` wraps the strict save for Ctrl+S: it never
 * rejects, it surfaces the cause through `error` instead.
 * - `deleteFile` reads current id from a ref (not closure) to avoid stale read on rapid switch
 * - `refresh` does NOT clear errors from other operations (toast flicker prevention)
 * - TASK-471: the list and its poll live in `CodeFileListController`.
 *   A failed read keeps the last good list and records the cause in
 *   `listError` (consuming the service's normalized shape — no
 *   reinterpretation, no matching on the error text); a valid empty
 *   list is a success with `listError: null`. Hiding/unmounting
 *   during a read leaves zero timers and drops the result; coming
 *   back starts one read. Own create/delete refresh immediately
 *   through the same single-flight chain (coalesced, never
 *   concurrent with a poll read).
 * - TASK-470: every open/create-open takes the next request number;
 *   only the latest request may replace the document or set/clear
 *   `error`. A late response from a superseded request is dropped
 *   whole (no document swap, no error set, no error cleared).
 *   Opening a different file over a dirty draft is refused unless
 *   forced: the caller must first resolve the TASK-469 save/discard
 *   decision (save strictly confirms the draft; discard is the
 *   explicit force). Reopening the active file is a no-op that
 *   keeps the draft.
 */
/** Options for `open`: `forceReload` skips the dirty guard (explicit discard/reload). */
export interface OpenOptions {
  forceReload?: boolean;
}

/** Options for `create`: `force` skips the dirty guard (explicit discard after the guard). */
export interface CreateOptions {
  force?: boolean;
}

type OpenOutcome =
  | { applied: true; ok: true }
  | { applied: true; ok: false; error: string }
  | { applied: false };

export function useCodeFiles() {
  // TASK-471: list + polling state lives in the controller; this
  // hook only wires it to React and owns the document operations.
  const listControllerRef = useRef<CodeFileListController | null>(null);
  if (listControllerRef.current === null) {
    listControllerRef.current = new CodeFileListController({
      fetchList: listSourceFiles,
    });
  }
  const listController = listControllerRef.current;
  const { files, listError } = useSyncExternalStore(
    listController.subscribe,
    listController.getSnapshot,
  );
  const [currentId, setCurrentId] = useState<string | null>(null);
  const [content, setContentState] = useState<string>("");
  const [error, setError] = useState<string | null>(null);

  // lastSavedContent: snapshot of content at the last successful save (or open).
  // dirty is derived: content !== lastSavedContent. Avoids "always dirty" bug
  // when CM6 onChange fires on programmatic state sync.
  const [lastSavedContent, setLastSavedContent] = useState<string>("");
  const dirty = content !== lastSavedContent;

  // currentIdRef lets async callbacks (deleteFile, save) read the
  // LATEST id rather than the closure-captured one. Prevents the
  // stale-closure race when the user rapidly opens a different file
  // after triggering a delete. Synced in the render body (the
  // latest-ref pattern used across this codebase) so an in-flight
  // save observes a switch in the same commit that renders it.
  const currentIdRef = useRef<string | null>(null);
  currentIdRef.current = currentId;

  // TASK-469: draft identity + revision for the strict save contract.
  // `open`/`deleteFile` replace the draft object; `setContent` bumps
  // its revision. A save only confirms the draft it launched from.
  const activeDraft = useRef({ revision: 0 });
  // Synchronous mirror of `content`: after an edit lands while a
  // write is in flight, state may still show the call-time snapshot.
  const contentRef = useRef("");
  // Serializes writes (overlapping saves cannot land out of order in
  // storage); a same id+revision repeat shares the in-flight attempt.
  const saveTailRef = useRef<Promise<void>>(Promise.resolve());
  const saveInFlightRef = useRef<{
    key: string;
    promise: Promise<void>;
  } | null>(null);
  // TASK-470: synchronous mirror of lastSavedContent so the open/
  // create dirty guard reads the draft state at call time, not the
  // last rendered state.
  const lastSavedRef = useRef("");
  const applyLastSaved = useCallback((value: string) => {
    lastSavedRef.current = value;
    setLastSavedContent(value);
  }, []);
  // TASK-470: open request identity. Each issued request takes the
  // next number; only the latest number may apply its response.
  const openRequestSeqRef = useRef(0);

  /**
   * TASK-471: immediate list refresh (own create/delete call this).
   * Delegates to the controller's single-flight chain: resolves
   * after a read launched at-or-after the call settles, never runs
   * a query concurrently with a poll read, and never clears the
   * operation `error` — a failed read lands in `listError` instead.
   */
  const refresh = useCallback(
    () => listController.refreshNow(),
    [listController],
  );

  /**
   * TASK-470: issue one open request and apply its response only
   * if it is still the latest request when it lands. A superseded
   * response changes nothing — it neither replaces the document
   * nor sets/clears `error` (so it cannot erase a newer error).
   * The unforced path refuses to replace a dirty draft and treats
   * reopening the active file as a no-op (draft preserved, no
   * request issued).
   */
  const performOpen = useCallback(
    async (id: string, opts: { force: boolean }): Promise<OpenOutcome> => {
      if (!opts.force) {
        if (id === currentIdRef.current) return { applied: false };
        if (contentRef.current !== lastSavedRef.current) {
          throw new Error("Unsaved changes in the active source file.");
        }
      }
      const seq = ++openRequestSeqRef.current;
      let result: Awaited<ReturnType<typeof readSourceFile>>;
      try {
        result = await readSourceFile(id);
      } catch (e) {
        if (seq !== openRequestSeqRef.current) return { applied: false };
        const message = e instanceof Error ? e.message : String(e);
        console.error("useCodeFiles: open failed:", e);
        setError(message);
        return { applied: true, ok: false, error: message };
      }
      if (seq !== openRequestSeqRef.current) return { applied: false };
      if (!result.ok) {
        setError(result.error);
        return { applied: true, ok: false, error: result.error };
      }
      // New draft identity: an in-flight save of the previous file
      // must not confirm (or mark clean) this one.
      activeDraft.current = { revision: 0 };
      contentRef.current = result.value;
      setCurrentId(id);
      setContentState(result.value);
      applyLastSaved(result.value);
      setError(null);
      return { applied: true, ok: true };
    },
    [applyLastSaved],
  );

  /**
   * Open a source file by id, loading its content from OPFS.
   * Reopening the active file keeps the current draft; opening a
   * different file over unsaved changes rejects unless
   * `forceReload` is set (the explicit discard path).
   * @param id - The source file's id (path)
   */
  const open = useCallback(
    async (id: string, options?: OpenOptions) => {
      await performOpen(id, { force: options?.forceReload ?? false });
    },
    [performOpen],
  );

  /**
   * TASK-469: strict save for the navigation guard ("Save and
   * leave"). Resolves only when the call-time snapshot reached
   * storage AND the live draft still equals it; rejects with the
   * cause otherwise (mirrored to `error` too). The guard continues
   * only on fulfillment, so a rejection keeps dialog, text and
   * destination untouched. Captures id/content/draft at invocation
   * to avoid stale-closure races if the file switches mid-write.
   */
  const save = useCallback(async () => {
    const id = currentId;
    if (!id) {
      const message = "No matching source file";
      setError(message);
      throw new Error(message);
    }
    const draft = activeDraft.current;
    const snapshot = content;
    const key = `${id}#${draft.revision}`;
    const inFlight = saveInFlightRef.current;
    if (inFlight && inFlight.key === key) return inFlight.promise;

    const attempt = async (): Promise<void> => {
      let result: Awaited<ReturnType<typeof writeSourceFile>>;
      try {
        result = await writeSourceFile(id, snapshot);
      } catch (e) {
        const message = e instanceof Error ? e.message : String(e);
        setError(message);
        throw new Error(message);
      }
      if (!result.ok) {
        setError(result.error);
        throw new Error(result.error);
      }
      // The active file/draft moved on while writing: storage got
      // the snapshot, but it does not confirm the current draft.
      if (currentIdRef.current !== id || activeDraft.current !== draft) {
        throw new Error("The active source file changed during save.");
      }
      // Record what was really written first, so `dirty` keeps the
      // difference against storage when the text moved on mid-write.
      // Returning to the snapshot text leaves nothing unsaved.
      applyLastSaved(snapshot);
      if (contentRef.current !== snapshot) {
        const message =
          "The document changed during save. Review and save again.";
        setError(message);
        throw new Error(message);
      }
      setError(null);
    };

    const promise = saveTailRef.current.catch(() => undefined).then(attempt);
    saveTailRef.current = promise;
    saveInFlightRef.current = { key, promise };
    const clearInFlight = () => {
      if (saveInFlightRef.current?.promise === promise) {
        saveInFlightRef.current = null;
      }
    };
    promise.then(clearInFlight, clearInFlight);
    return promise;
  }, [currentId, content, applyLastSaved]);

  // A shortcut has no navigation guard to report the failure:
  // convert the strict rejection into the editor error state.
  const saveFromShortcut = useCallback(async () => {
    if (!currentId) return;
    try {
      await save();
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    }
  }, [currentId, save]);

  /**
   * TASK-470: create a new source file and open it — once.
   * Refuses before creating anything while the active draft is
   * dirty (unless `force`, the explicit discard path), so a
   * pending navigation decision can never leak a created file.
   * If creation succeeds but the open fails (or is superseded),
   * the cause stays visible naming the created file; create is
   * never retried implicitly, so no duplicate is triggered — the
   * refreshed list offers the existing file to open instead.
   * @param name - Display name (e.g., "main.rs")
   */
  const create = useCallback(
    async (name: string, options?: CreateOptions) => {
      const force = options?.force ?? false;
      if (!force && contentRef.current !== lastSavedRef.current) {
        const message = "Unsaved changes in the active source file.";
        setError(message);
        throw new Error(message);
      }
      let id: string;
      try {
        id = await createSourceFile(name);
      } catch (e) {
        console.error("useCodeFiles: create failed:", e);
        setError(e instanceof Error ? e.message : String(e));
        return;
      }
      await refresh();
      if (!force && contentRef.current !== lastSavedRef.current) {
        setError(
          `Created "${name}" but did not open it because the active file has unsaved changes. Open it from the file list to continue.`,
        );
        return;
      }
      const outcome = await performOpen(id, { force: true });
      if (outcome.applied && !outcome.ok) {
        setError(
          `Created "${name}" but could not open it: ${outcome.error}`,
        );
      }
    },
    [refresh, performOpen],
  );

  /**
   * Update the in-memory content. Dirty is derived (see top of hook),
   * so no-op setContent calls do not mark dirty.
   * @param s - New content string
   */
  const setContent = useCallback((s: string) => {
    if (s === contentRef.current) return;
    activeDraft.current.revision++;
    contentRef.current = s;
    setContentState(s);
  }, []);

  /**
   * Delete a source file by id.
   * If the deleted file is currently open, resets state.
   * Uses currentIdRef to avoid stale-closure on rapid file switch.
   * @param id - The source file's id
   */
  const deleteFile = useCallback(
    async (id: string) => {
      try {
        await deleteSourceFile(id);
        if (id === currentIdRef.current) {
          activeDraft.current = { revision: 0 };
          contentRef.current = "";
          setCurrentId(null);
          setContentState("");
          applyLastSaved("");
        }
        await refresh();
        // Clears only the operation error: a refresh failure from
        // that read stays visible in `listError` (TASK-471).
        setError(null);
      } catch (e) {
        console.error("useCodeFiles: delete failed:", e);
        setError(e instanceof Error ? e.message : String(e));
      }
    },
    [refresh, applyLastSaved],
  );

  // TASK-471: initial fetch + polling live in the controller (1 s
  // fast cadence when files exist, 5 s while the known list is empty
  // — TASK-340 degraded poll: the list can change outside this
  // hook's own handlers, e.g. another surface writing OPFS, with no
  // JS event; own mutations refresh immediately via `refresh`).
  // This effect only maps mount/visibility onto start/stop/
  // setVisible, so hiding or unmounting during a read leaves zero
  // timers and no settle-after-exit can reschedule (the old effect
  // re-created itself on every length change and its in-flight
  // `.then(scheduleNext)` survived both hide and unmount).
  useEffect(() => {
    const handleVisibility = () => {
      listController.setVisible(document.visibilityState === "visible");
    };
    handleVisibility();
    listController.start();
    document.addEventListener("visibilitychange", handleVisibility);
    return () => {
      document.removeEventListener("visibilitychange", handleVisibility);
      listController.stop();
    };
  }, [listController]);

  return {
    // State
    files,
    // TASK-471: last list-read failure (verbatim cause); null when
    // the last read succeeded — including a valid empty list. A
    // non-null value means `files` is the last known good list.
    listError,
    currentId,
    content,
    dirty,
    error,

    // Operations
    open,
    save,
    saveFromShortcut,
    create,
    setContent,
    delete: deleteFile,
    refresh,
  };
}
