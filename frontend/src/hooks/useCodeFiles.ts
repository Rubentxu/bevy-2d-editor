import { useEffect, useState, useCallback, useRef } from "react";
import {
  SourceFile,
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
  const [files, setFiles] = useState<SourceFile[]>([]);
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
   * Refresh the file list from the backend. Does NOT clear errors.
   * Defensively tolerates string-or-object shape from listSourceFiles.
   * When the sources/ directory is empty, logs a warning instead of an error
   * to avoid console error flood (per design.md §T2.3).
   */
  // TASK-340: equality guard — an unchanged list keeps the previous
  // reference so degraded polls never re-render consumers.
  const applyFiles = useCallback((list: SourceFile[]) => {
    setFiles((prev) =>
      JSON.stringify(prev) === JSON.stringify(list) ? prev : list,
    );
  }, []);

  const refresh = useCallback(async () => {
    try {
      const raw = await listSourceFiles();
      // Defensive: tolerate string-or-object shape. The Rust binding may return
      // the array directly or as a JSON-serialized string depending on the
      // serde path taken in the WASM binding.
      let list: SourceFile[];
      if (typeof raw === "string") {
        try {
          list = JSON.parse(raw) as SourceFile[];
        } catch {
          // If parsing fails, treat as empty to avoid flooding the console.
          console.warn("useCodeFiles: refresh received unparseable raw:", raw);
          list = [];
        }
      } else if (Array.isArray(raw)) {
        list = raw as SourceFile[];
      } else {
        console.warn(
          "useCodeFiles: refresh received unexpected shape:",
          typeof raw,
        );
        list = [];
      }
      applyFiles(list);
    } catch (e) {
      // Only log as error if we genuinely cannot reach the backend.
      // Empty OPFS is NOT an error — it simply means no source files exist yet.
      const rawMsg = e instanceof Error ? e.message : String(e);
      // Normalize: if the error is an empty object or empty string, treat it as
      // "no source files yet" rather than a real error (WASM bindings sometimes
      // throw plain objects without a message property).
      const isEmptyError =
        rawMsg === "{}" ||
        rawMsg === "[object Object]" ||
        rawMsg === "" ||
        rawMsg.includes("empty") ||
        rawMsg.includes("ENOENT") ||
        rawMsg.includes("not found") ||
        rawMsg.includes("source");

      if (isEmptyError) {
        console.warn("useCodeFiles: no source files yet:", rawMsg);
        applyFiles([]);
      } else {
        console.error("useCodeFiles: refresh failed:", e);
        setError(rawMsg);
      }
    }
  }, [applyFiles]);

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
        setError(null);
      } catch (e) {
        console.error("useCodeFiles: delete failed:", e);
        setError(e instanceof Error ? e.message : String(e));
      }
    },
    [refresh, applyLastSaved],
  );

  // Initial fetch + polling refresh.
  // TASK-340: the fast cadence rises from 500 ms to 1000 ms — no
  // sub-second polling of the bridge. Justification for keeping any
  // poll: the file list can change outside this hook's own
  // create/delete/save handlers (e.g. another editor surface writing
  // OPFS) with no JS event, so a ≥1 s degraded poll bounds staleness;
  // own mutations still refresh immediately. When no source files
  // exist, clamp the interval to 5s. Pause entirely on blur to avoid
  // background activity when the tab is inactive (per design.md §T2.3).
  useEffect(() => {
    refresh();
    let intervalId: ReturnType<typeof setInterval> | null = null;
    const FAST_INTERVAL = 1000;
    const SLOW_INTERVAL = 5000;

    const scheduleNext = () => {
      if (intervalId !== null) return;
      const delay = files.length === 0 ? SLOW_INTERVAL : FAST_INTERVAL;
      intervalId = setTimeout(() => {
        intervalId = null;
        refresh().then(scheduleNext);
      }, delay);
    };

    // Pause on blur, resume on focus.
    const handleVisibility = () => {
      if (document.visibilityState === "visible") {
        refresh().then(scheduleNext);
      } else {
        // Clear any pending timeout when hiding.
        if (intervalId !== null) {
          clearTimeout(intervalId);
          intervalId = null;
        }
      }
    };
    document.addEventListener("visibilitychange", handleVisibility);

    // Kick off the first poll after the initial refresh.
    scheduleNext();

    return () => {
      if (intervalId !== null) clearTimeout(intervalId);
      document.removeEventListener("visibilitychange", handleVisibility);
    };
  }, [refresh, files.length]);

  return {
    // State
    files,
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
