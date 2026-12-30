import {
  useEffect,
  useState,
  useCallback,
  useRef,
  useSyncExternalStore,
} from "react";
import { CodeFileListController } from "./code-file-list-controller";
import { codeSavedMessage } from "./toast-feedback";
import { useToastsOptional } from "./useToasts";
import {
  decideCreateAutoOpen,
  decideDeleteApply,
  decideSaveConflict,
  decideDiagnosticPublish,
  decideDraftDiagnosticPublish,
  decideOpenApply,
  decideOpenRequest,
  decideSaveWriteAfterDelete,
  isDraftDirty,
  saveAttemptKey,
  type ActiveDraftSnapshot,
  type DraftStamp,
  type IssuanceSnapshot,
} from "./code-file-intent";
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
 * TASK-550: a shortcut save that cleaned a dirty draft confirms
 * with a brief success toast naming the file; an already-clean
 * repeat stays silent (the Saved indicator already shows it).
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
 * - TASK-492: the request number is a navigation *intention*
 *   token (open, create and delete all take one). At apply time
 *   the token is checked together with the draft identity and
 *   revision captured at issuance (`code-file-intent.ts`): an
 *   edit typed while a read/create is in flight is the last
 *   intention — the late reply is dropped and the dirty draft
 *   and destination are kept (also on the forced path). Every
 *   draft carries a unique id, so reopening the same file can
 *   never share a save attempt with the previous draft. A
 *   creation superseded by a later navigation stays in the
 *   catalog but neither steals focus nor touches `error`.
 * - TASK-518: ONE active-draft identity (`ActiveDraftSnapshot`:
 *   file id + draft id + revision + text + last-saved text,
 *   captured synchronously from the draft refs — never from
 *   render state) governs text, `dirty` and every asynchronous
 *   diagnostic. Save captures that snapshot (a same-tick edit
 *   is what gets written and compared), `dirty` and the
 *   open/create guards derive from it via `isDraftDirty`, and a
 *   late save/create/delete result may publish or clear `error`
 *   only while the draft revision / navigation intention it was
 *   issued from is still live (`decideDiagnosticPublish`,
 *   `decideDraftDiagnosticPublish`, `decideDeleteApply`). Save
 *   and delete serialize through one mutation tail in call
 *   order; deleting the active file tombstones its draft id so
 *   a save queued behind the delete cannot recreate the file
 *   (`decideSaveWriteAfterDelete`). Re-clicking the active
 *   file while another open is in flight is an explicit stay:
 *   it supersedes the pending intention and keeps the draft
 *   (`decideOpenRequest`, TASK-518 AC3).
 * - TASK-781: the strict save re-reads storage at write time
 *   (`decideSaveConflict`): an external write that moved the
 *   file away from both the last-saved text and the snapshot
 *   refuses the overwrite, keeps the draft and publishes the
 *   conflict through the same exact-revision diagnostic rules.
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
  // TASK-550: optional so isolated mounts (list-only consumers in
  // test harnesses) degrade to a no-op instead of throwing.
  const { addToast } = useToastsOptional();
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
  // TASK-518: `dirty` is derived below from the unified draft
  // snapshot (refs), the same source the guards and save read —
  // not from a second render-state comparison. Every mutation
  // updates the refs and their state mirrors together, so the
  // snapshot at render time is the draft being displayed.
  const [lastSavedContent, setLastSavedContent] = useState<string>("");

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
  // TASK-492: each draft also carries a unique id — revision alone
  // resets to 0 on reopen and would collide in the save key.
  const draftSeqRef = useRef(0);
  const newDraft = useCallback(
    () => ({
      draftId: ++draftSeqRef.current,
      revision: 0,
    }),
    [],
  );
  const activeDraft = useRef<{ draftId: number; revision: number }>({
    draftId: 0,
    revision: 0,
  });
  // Synchronous mirror of `content`: after an edit lands while a
  // write is in flight, state may still show the call-time snapshot.
  const contentRef = useRef("");
  // TASK-518: ONE mutation tail serializes saves and deletes in
  // call order, so a save and a delete of the same file land in
  // storage in the order they were issued — never interleaved.
  // A same id+revision save repeat shares the in-flight attempt.
  const mutationTailRef = useRef<Promise<void>>(Promise.resolve());
  // TASK-518: draft ids tombstoned by a delete of the active
  // file. A save attempt reaching the tail head after its
  // draft was tombstoned must not write (it would recreate the
  // deleted file). Ids are unique/monotonic, so entries never
  // collide with a later draft.
  const deletedDraftIdsRef = useRef<Set<number>>(new Set());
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
  // TASK-470 + TASK-492: navigation intention identity. Each
  // issued open/create/delete takes the next number; only the
  // latest intention may apply its response, and then only if
  // the draft it issued from is still untouched (see header).
  const intentSeqRef = useRef(0);
  // TASK-518: the single synchronous snapshot of the active
  // draft. Every operation (open guard, save capture, create
  // guard, delete tombstone, diagnostic publish checks, the
  // render-derived `dirty`) reads THIS shape from the refs, so
  // text, dirtiness and diagnostics can never disagree about
  // which draft is live.
  const draftSnapshotNow = useCallback(
    (): ActiveDraftSnapshot => ({
      fileId: currentIdRef.current,
      draftId: activeDraft.current.draftId,
      revision: activeDraft.current.revision,
      content: contentRef.current,
      lastSavedContent: lastSavedRef.current,
    }),
    [],
  );
  const liveStamp = useCallback(
    (): DraftStamp => draftSnapshotNow(),
    [draftSnapshotNow],
  );
  const liveIssuance = useCallback((): IssuanceSnapshot => {
    const snap = draftSnapshotNow();
    return {
      intentId: intentSeqRef.current,
      draftId: snap.draftId,
      revision: snap.revision,
      content: snap.content,
    };
  }, [draftSnapshotNow]);
  // Exact-revision diagnostic publish (TASK-518): a late async
  // cause reaches `error` only while the draft revision that
  // produced it is still the live one.
  const publishDiagnostic = useCallback(
    (issued: DraftStamp, message: string) => {
      if (decideDiagnosticPublish(issued, liveStamp()) === "publish") {
        setError(message);
      }
    },
    [liveStamp],
  );
  // Live-draft verdict publish (TASK-518): for diagnostics
  // generated because the draft itself moved — publishes while
  // that same draft is still active, whatever its revision.
  const publishDraftDiagnostic = useCallback(
    (draftId: number, message: string) => {
      if (
        decideDraftDiagnosticPublish(draftId, activeDraft.current.draftId) ===
        "publish"
      ) {
        setError(message);
      }
    },
    [],
  );
  const dirty = isDraftDirty(draftSnapshotNow());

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
      // TASK-518: classify against the unified draft snapshot.
      // Re-clicking the active file (unforced) is an explicit
      // stay: take the next intention number WITHOUT issuing a
      // read, superseding any open of another file still in
      // flight, and keep the active draft untouched.
      const request = decideOpenRequest({
        requestedId: id,
        activeId: currentIdRef.current,
        dirty: isDraftDirty(draftSnapshotNow()),
        force: opts.force,
      });
      if (request === "keep-active") {
        ++intentSeqRef.current;
        return { applied: false };
      }
      if (request === "refuse-dirty") {
        throw new Error("Unsaved changes in the active source file.");
      }
      // TASK-492: capture the intention and the draft issued from.
      // Checked again when the reply lands: a newer navigation
      // supersedes silently; an edit during the flight drops the
      // reply and keeps the dirty draft and destination.
      const issuedSnap = draftSnapshotNow();
      const issued: IssuanceSnapshot = {
        intentId: ++intentSeqRef.current,
        draftId: issuedSnap.draftId,
        revision: issuedSnap.revision,
        content: issuedSnap.content,
      };
      const editedDuringOpen = (): OpenOutcome => {
        const message =
          `Opening "${id}" was superseded by an edit in the active file; ` +
          "your changes were kept. Open it again to switch.";
        setError(message);
        return { applied: true, ok: false, error: message };
      };
      let result: Awaited<ReturnType<typeof readSourceFile>>;
      try {
        result = await readSourceFile(id);
      } catch (e) {
        const decision = decideOpenApply(issued, liveIssuance());
        if (decision === "drop-superseded") return { applied: false };
        if (decision === "drop-edited") return editedDuringOpen();
        const message = e instanceof Error ? e.message : String(e);
        console.error("useCodeFiles: open failed:", e);
        setError(message);
        return { applied: true, ok: false, error: message };
      }
      const decision = decideOpenApply(issued, liveIssuance());
      if (decision === "drop-superseded") return { applied: false };
      if (decision === "drop-edited") return editedDuringOpen();
      if (!result.ok) {
        setError(result.error);
        return { applied: true, ok: false, error: result.error };
      }
      // New draft identity: an in-flight save of the previous file
      // must not confirm (or mark clean) this one.
      activeDraft.current = newDraft();
      contentRef.current = result.value;
      setCurrentId(id);
      setContentState(result.value);
      applyLastSaved(result.value);
      setError(null);
      return { applied: true, ok: true };
    },
    [applyLastSaved, draftSnapshotNow, liveIssuance, newDraft],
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
   *
   * TASK-518: the capture is the unified draft snapshot — file
   * id, draft id, revision AND the live ref text, never render
   * state. An edit landing in the same tick as the save call is
   * therefore what gets written and compared (AC1); a later edit
   * during the write stays dirty against the written text.
   * Diagnostics publish only under the TASK-518 rules: a write
   * failure publishes only while its exact draft revision is
   * still live, the changed-during-save verdict only while the
   * same draft is active. An attempt reaching the tail head
   * after its draft was tombstoned by a delete skips the write
   * entirely — it must not recreate the removed file (AC2).
   */
  const save = useCallback(async () => {
    const snap = draftSnapshotNow();
    const id = snap.fileId;
    if (!id) {
      const message = "No matching source file";
      setError(message);
      throw new Error(message);
    }
    const draft = activeDraft.current;
    const issued: DraftStamp = {
      draftId: snap.draftId,
      revision: snap.revision,
    };
    const snapshot = snap.content;
    const key = saveAttemptKey(id, draft.draftId, draft.revision);
    const inFlight = saveInFlightRef.current;
    if (inFlight && inFlight.key === key) return inFlight.promise;

    const attempt = async (): Promise<void> => {
      if (
        decideSaveWriteAfterDelete({
          draftId: issued.draftId,
          deletedDraftIds: deletedDraftIdsRef.current,
        }) === "skip-deleted"
      ) {
        const message =
          "The active source file was removed before the save could run.";
        publishDraftDiagnostic(issued.draftId, message);
        throw new Error(message);
      }
      // TASK-781: external-change guard. Re-read storage at
      // write time; if another writer moved the file away from
      // both the last-saved text and this snapshot, refuse the
      // overwrite — the draft stays in the editor and the
      // conflict surfaces (the dialog, when present, re-arms
      // through the same rejection). A failed re-read (missing
      // file, bridge hiccup) decides nothing: the write below
      // keeps its create/overwrite semantics and surfaces its
      // own cause.
      let stored: Awaited<ReturnType<typeof readSourceFile>> | null = null;
      try {
        stored = await readSourceFile(id);
      } catch {
        stored = null;
      }
      if (
        stored?.ok &&
        decideSaveConflict({
          storedContent: stored.value,
          lastSavedContent: snap.lastSavedContent,
          snapshot,
        }) === "conflict"
      ) {
        const message =
          "The file changed on disk while you were editing. " +
          "Your draft was kept; review the editor content before saving again.";
        publishDiagnostic(issued, message);
        throw new Error(message);
      }
      let result: Awaited<ReturnType<typeof writeSourceFile>>;
      try {
        result = await writeSourceFile(id, snapshot);
      } catch (e) {
        const message = e instanceof Error ? e.message : String(e);
        publishDiagnostic(issued, message);
        throw new Error(message);
      }
      if (!result.ok) {
        publishDiagnostic(issued, result.error);
        throw new Error(result.error);
      }
      // The active file/draft moved on while writing: storage got
      // the snapshot, but it does not confirm the current draft.
      // No diagnostic is published over the new draft's slot.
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
        publishDraftDiagnostic(issued.draftId, message);
        throw new Error(message);
      }
      setError(null);
    };

    const promise = mutationTailRef.current
      .catch(() => undefined)
      .then(attempt);
    mutationTailRef.current = promise;
    saveInFlightRef.current = { key, promise };
    const clearInFlight = () => {
      if (saveInFlightRef.current?.promise === promise) {
        saveInFlightRef.current = null;
      }
    };
    promise.then(clearInFlight, clearInFlight);
    return promise;
  }, [
    applyLastSaved,
    draftSnapshotNow,
    publishDiagnostic,
    publishDraftDiagnostic,
  ]);

  // A shortcut has no navigation guard to report the failure:
  // the attempt already published the cause under the TASK-518
  // rules, so the shortcut only swallows the strict rejection
  // (publishing here unconditionally would resurrect a stale
  // diagnostic over a draft that has since moved on).
  const saveFromShortcut = useCallback(async () => {
    const id = currentIdRef.current;
    if (!id) return;
    // TASK-550: confirm a save that actually cleaned a dirty
    // draft — naming the file, briefly. An already-clean Ctrl+S
    // stays silent: the Saved indicator already says it, and a
    // toast would only duplicate that visible state. A rejected
    // save keeps the existing error-bar surfacing, no toast.
    const wasDirty = isDraftDirty(draftSnapshotNow());
    try {
      await save();
    } catch {
      // Surfaced through `error` by the attempt when publishable.
      return;
    }
    if (wasDirty) {
      const fileName = files.find((f) => f.id === id)?.name ?? id;
      addToast(codeSavedMessage(fileName), "success");
    }
  }, [save, files, addToast, draftSnapshotNow]);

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
      // TASK-518: the dirty guard reads the unified snapshot.
      if (!force && isDraftDirty(draftSnapshotNow())) {
        const message = "Unsaved changes in the active source file.";
        setError(message);
        throw new Error(message);
      }
      // TASK-492: creation is a navigation intention issued now.
      // The auto-open at the end re-checks it (and the draft)
      // against whatever the user did during the flights below.
      // TASK-518: the issuance stamp is the unified snapshot, so
      // a late create failure publishes only while that exact
      // draft revision is still live (and the intention latest).
      const issuedSnap = draftSnapshotNow();
      const issuedIntentId = ++intentSeqRef.current;
      const issuedDraftId = issuedSnap.draftId;
      const issuedRevision = issuedSnap.revision;
      let id: string;
      try {
        id = await createSourceFile(name);
      } catch (e) {
        // Superseded while creating: stay silent — a stale
        // failure must not steal the diagnostic from the
        // intention that replaced this one. TASK-518: an edit
        // during the flight (revision moved) drops it too.
        if (issuedIntentId !== intentSeqRef.current) return;
        console.error("useCodeFiles: create failed:", e);
        publishDiagnostic(
          issuedSnap,
          e instanceof Error ? e.message : String(e),
        );
        return;
      }
      // Always refresh: a created file belongs in the catalog
      // even when its auto-open is superseded below.
      await refresh();
      const decision = decideCreateAutoOpen({
        issuedIntentId,
        currentIntentId: intentSeqRef.current,
        issuedDraftId,
        currentDraftId: activeDraft.current.draftId,
        issuedRevision,
        currentRevision: activeDraft.current.revision,
        force,
        dirtyNow: isDraftDirty(draftSnapshotNow()),
      });
      if (decision === "skip-superseded") return;
      if (decision === "skip-edited") {
        setError(
          force
            ? `Created "${name}" but did not open it because the active file was edited while it was being created. Open it from the file list to continue.`
            : `Created "${name}" but did not open it because the active file has unsaved changes. Open it from the file list to continue.`,
        );
        return;
      }
      const outcome = await performOpen(id, { force: true });
      if (outcome.applied && !outcome.ok) {
        setError(`Created "${name}" but could not open it: ${outcome.error}`);
      }
    },
    [draftSnapshotNow, publishDiagnostic, refresh, performOpen],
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
      // TASK-492: deleting is the latest navigation intention —
      // an open/create flight issued before it must not apply
      // over the reset this delete may perform.
      const issuedIntentId = ++intentSeqRef.current;
      const issuedSnap = draftSnapshotNow();
      // TASK-518 AC2: serialize with saves on the one mutation
      // tail. Call order is storage order: a save already ahead
      // of this delete in the queue lands first and is then
      // removed; a save issued after it queues behind it. When
      // the delete reaches the tail head it tombstones the
      // draft that was active at issuance, so a save attempt
      // queued behind it checks the tombstone and skips its
      // write — the removed file is never recreated.
      const operation = async (): Promise<void> => {
        if (id === issuedSnap.fileId) {
          deletedDraftIdsRef.current.add(issuedSnap.draftId);
        }
        await deleteSourceFile(id);
        // TASK-518: the reset/clear applies only while this
        // delete's intention is still the latest. A late delete
        // landing after a newer open must neither reset the new
        // document (it may even have reopened the same id) nor
        // clear the newer intention's diagnostic.
        const apply = decideDeleteApply(issuedIntentId, intentSeqRef.current);
        if (apply === "apply" && id === currentIdRef.current) {
          activeDraft.current = newDraft();
          contentRef.current = "";
          setCurrentId(null);
          setContentState("");
          applyLastSaved("");
        }
        await refresh();
        if (apply === "apply") {
          // Clears only the operation error: a refresh failure
          // from that read stays visible in `listError`
          // (TASK-471).
          setError(null);
        }
      };
      const promise = mutationTailRef.current
        .catch(() => undefined)
        .then(operation);
      mutationTailRef.current = promise;
      try {
        await promise;
      } catch (e) {
        console.error("useCodeFiles: delete failed:", e);
        // TASK-518: a delete failure publishes only while its
        // intention is latest AND the exact draft revision it
        // was issued from is still live.
        if (issuedIntentId === intentSeqRef.current) {
          publishDiagnostic(
            issuedSnap,
            e instanceof Error ? e.message : String(e),
          );
        }
      }
    },
    [applyLastSaved, draftSnapshotNow, newDraft, publishDiagnostic, refresh],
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
