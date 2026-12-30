/**
 * Pure intention decisions for the code-file surface (TASK-492).
 *
 * Two race families are settled here, without React, so the
 * orderings are provable with deferred promises in Node:
 *
 * - Late replies vs. the last edit/navigation intention. Every
 *   open/create issuance takes the next intention number and
 *   captures the draft it issued from (identity + revision +
 *   content). When the reply lands, `decideOpenApply` compares
 *   all of it against the live state: a newer navigation wins
 *   silently ("drop-superseded", the TASK-470 contract — a stale
 *   reply neither replaces the document nor touches the
 *   diagnostic), while an edit typed during the flight keeps
 *   the current draft and destination ("drop-edited").
 * - TASK-518: one active-draft identity governs text, dirty and
 *   every asynchronous diagnostic. Operations capture an
 *   `ActiveDraftSnapshot` (file id + draft id + revision + text +
 *   last-saved text) from the single synchronous draft source;
 *   `isDraftDirty` derives dirtiness from that same snapshot, and
 *   `decideDiagnosticPublish` / `decideDraftDiagnosticPublish`
 *   decide whether a late result may touch the shared diagnostic
 *   slot: an exact-revision diagnostic publishes only while the
 *   draft it describes is still live untouched, while a verdict
 *   about the live draft itself (e.g. "changed during save")
 *   publishes while that draft is still the active one. Delete
 *   landing is governed by `decideDeleteApply` (its navigation
 *   intention must still be the latest), save/delete ordering by
 *   `decideSaveWriteAfterDelete` over one shared mutation tail,
 *   and re-clicking the active file by `decideOpenRequest`.
 * - TASK-781: an external write racing the draft is a save
 *   conflict (`decideSaveConflict`): storage moved away from
 *   both the last-saved text and the snapshot being written, so
 *   the write must not overwrite it — the draft is kept and the
 *   cause surfaces instead. Returning to code mode after a
 *   save-and-leave recovers the last file and cursor
 *   (`decideSessionRestore`, offsets clamped to the reopened
 *   document by `clampSelectionOffsets`).
 * - The unsaved-changes dialog resolving exactly once.
 *   `PendingIntentGate` models pending → resolving → settled
 *   per intention id. Cancel/Escape settle immediately, so a
 *   save that completes afterwards claims no continuation (the
 *   emitted write is not cancelled, only its continuation is);
 *   a failed save re-arms the same intention for retry; a newer
 *   intention supersedes the previous one outright.
 */

/** Snapshot of the strings/numbers an issuance is checked against. */
export interface IssuanceSnapshot {
  intentId: number;
  draftId: number;
  revision: number;
  content: string;
}

export type OpenApplyDecision = "apply" | "drop-superseded" | "drop-edited";

/**
 * Decide whether a settling open response may publish. A newer
 * navigation intention supersedes silently; a draft that moved
 * (new draft object, bumped revision, or different text) means
 * the user edited during the flight — the last edit wins.
 */
export function decideOpenApply(
  issued: IssuanceSnapshot,
  current: IssuanceSnapshot,
): OpenApplyDecision {
  if (issued.intentId !== current.intentId) return "drop-superseded";
  if (
    issued.draftId !== current.draftId ||
    issued.revision !== current.revision ||
    issued.content !== current.content
  ) {
    return "drop-edited";
  }
  return "apply";
}

/**
 * Save-attempt identity. The draft id is part of the key so
 * reopening the same file (a fresh draft whose revision resets
 * to 0) can never share the in-flight deduplication slot of a
 * previous draft's write (TASK-492 AC2).
 */
/**
 * TASK-518: the one identity of the active draft. Every
 * operation captures this snapshot synchronously from the draft
 * source (never from render state, which can lag a same-tick
 * edit) and every late result is checked back against a fresh
 * snapshot of the same shape.
 */
export interface ActiveDraftSnapshot {
  fileId: string | null;
  draftId: number;
  revision: number;
  content: string;
  lastSavedContent: string;
}

/** Identity+revision stamp of a draft (no text). */
export interface DraftStamp {
  draftId: number;
  revision: number;
}

/**
 * Dirtiness derived from the draft identity itself: the live
 * text against the text last confirmed for this same draft.
 * Single definition used by the render-derived `dirty`, the
 * open/create guards and the create auto-open decision.
 */
export function isDraftDirty(
  snapshot: Pick<ActiveDraftSnapshot, "content" | "lastSavedContent">,
): boolean {
  return snapshot.content !== snapshot.lastSavedContent;
}

export type DiagnosticPublishDecision = "publish" | "drop";

/**
 * May an asynchronous result produced from `issued` publish its
 * diagnostic on the live draft? Only while the exact same draft
 * revision is still active: a file switch (new draft id) or an
 * edit during the flight (revision bump) drops it whole, so a
 * stale cause can neither appear over the new file nor erase
 * the diagnostic the new draft produced.
 */
export function decideDiagnosticPublish(
  issued: DraftStamp,
  current: DraftStamp,
): DiagnosticPublishDecision {
  return issued.draftId === current.draftId &&
    issued.revision === current.revision
    ? "publish"
    : "drop";
}

/**
 * May a verdict about the live draft itself publish? Used where
 * the diagnostic is generated *because* the draft moved (the
 * strict save's "document changed during save"): it publishes
 * while the same draft is still active, whatever its revision,
 * and drops once another draft has taken over.
 */
export function decideDraftDiagnosticPublish(
  issuedDraftId: number,
  currentDraftId: number,
): DiagnosticPublishDecision {
  return issuedDraftId === currentDraftId ? "publish" : "drop";
}

export type DeleteApplyDecision = "apply" | "drop-superseded";

/**
 * May a settling delete apply its effects (resetting the active
 * document when it deleted the active file, clearing the shared
 * diagnostic)? Only while its navigation intention is still the
 * latest. A superseded delete still removed its file and still
 * refreshes the catalog, but it must not reset a document that
 * was reopened/opened after it was issued nor clear that newer
 * intention's diagnostic (TASK-518 AC2).
 */
export function decideDeleteApply(
  issuedIntentId: number,
  currentIntentId: number,
): DeleteApplyDecision {
  return issuedIntentId === currentIntentId ? "apply" : "drop-superseded";
}

export type SaveWriteDecision = "write" | "skip-deleted";

/**
 * Save/delete ordering for the same draft (TASK-518 AC2). Save
 * and delete serialize through one mutation tail, so their
 * storage order is the call order; a save attempt that reaches
 * the head of the tail after its draft's file was deleted must
 * not write (that would recreate the removed file). The caller
 * tombstones the draft id when the delete reaches the tail
 * head (not when it is issued), so a save already ahead of the
 * delete in the queue still writes first and is then removed,
 * while a save queued behind the delete finds the tombstone;
 * draft ids are unique and monotonic, so the tombstone can
 * never collide with a later draft.
 */
export function decideSaveWriteAfterDelete(args: {
  draftId: number;
  deletedDraftIds: ReadonlySet<number>;
}): SaveWriteDecision {
  return args.deletedDraftIds.has(args.draftId) ? "skip-deleted" : "write";
}

export type OpenRequestDecision = "issue" | "keep-active" | "refuse-dirty";

/**
 * Classify an open request against the active draft (TASK-518
 * AC3). Policy: re-clicking the already-active file A while an
 * open of B is still in flight is an explicit "stay" — the
 * caller supersedes the pending intention (taking the next
 * intention number without issuing a read) and keeps A's draft
 * untouched, dirty or not. A forced request always issues
 * (explicit discard/reload path, including reload of the active
 * file). An unforced request for a different file over a dirty
 * draft is refused before any read.
 */
export function decideOpenRequest(args: {
  requestedId: string;
  activeId: string | null;
  dirty: boolean;
  force: boolean;
}): OpenRequestDecision {
  if (args.force) return "issue";
  if (args.requestedId === args.activeId) return "keep-active";
  if (args.dirty) return "refuse-dirty";
  return "issue";
}

export type SaveConflictDecision = "conflict" | "proceed";

/**
 * TASK-781: may a save overwrite storage? The caller re-reads
 * the stored text at write time and compares it against the
 * draft's last-saved text and the snapshot about to be written.
 * Storage still holding the last-saved text is the normal
 * case; storage already holding the snapshot (an external
 * writer landed the same text) loses nothing by the write.
 * Anything else moved underneath the draft: refuse, keep the
 * draft, and surface the conflict instead of clobbering.
 */
export function decideSaveConflict(args: {
  storedContent: string;
  lastSavedContent: string;
  snapshot: string;
}): SaveConflictDecision {
  if (args.storedContent === args.lastSavedContent) return "proceed";
  if (args.storedContent === args.snapshot) return "proceed";
  return "conflict";
}

/**
 * TASK-781: where code mode was left — the active file and its
 * cursor/selection offsets. Held above the editor (which
 * unmounts on every mode exit) so returning reopens the same
 * file at the same cursor; null until a file was ever active.
 */
export interface CodeEditorReturnSession {
  fileId: string;
  anchor: number;
  head: number;
}

export type SessionRestoreDecision = "restore" | "skip";

/**
 * TASK-781: may a fresh code-mode mount reopen the remembered
 * file? Only into an empty editor (no file active yet, no
 * navigation target for a different file in flight) — a
 * jump-to-source landing for another file keeps ownership of
 * the landing, exactly as before.
 */
export function decideSessionRestore(args: {
  sessionFileId: string | null;
  navigationFileId: string | null;
  activeFileId: string | null;
}): SessionRestoreDecision {
  if (args.sessionFileId === null) return "skip";
  if (args.activeFileId !== null) return "skip";
  if (
    args.navigationFileId !== null &&
    args.navigationFileId !== args.sessionFileId
  ) {
    return "skip";
  }
  return "restore";
}

/** Clamp remembered cursor offsets into a reopened document. */
export function clampSelectionOffsets(
  anchor: number,
  head: number,
  docLength: number,
): { anchor: number; head: number } {
  const clamp = (value: number): number =>
    Math.max(0, Math.min(value, docLength));
  return { anchor: clamp(anchor), head: clamp(head) };
}

export function saveAttemptKey(
  id: string,
  draftId: number,
  revision: number,
): string {
  return `${id}#${draftId}#${revision}`;
}

export type CreateAutoOpenDecision = "open" | "skip-superseded" | "skip-edited";

/**
 * Decide whether a finished creation may auto-open its file.
 * A later navigation intention supersedes silently (the file
 * stays in the catalog; focus and diagnostic are untouched).
 * An edit during the creation flight blocks the auto-open when
 * it must be preserved: always on the forced path (the discard
 * was confirmed against the issuance-time draft), and on the
 * unforced path whenever the draft is dirty now. An unforced
 * edit that returned the draft to its saved text loses nothing
 * by opening, so it proceeds.
 */
export function decideCreateAutoOpen(args: {
  issuedIntentId: number;
  currentIntentId: number;
  issuedDraftId: number;
  currentDraftId: number;
  issuedRevision: number;
  currentRevision: number;
  force: boolean;
  dirtyNow: boolean;
}): CreateAutoOpenDecision {
  if (args.issuedIntentId !== args.currentIntentId) {
    return "skip-superseded";
  }
  const edited =
    args.issuedDraftId !== args.currentDraftId ||
    args.issuedRevision !== args.currentRevision;
  if (edited && (args.force || args.dirtyNow)) return "skip-edited";
  return "open";
}

/**
 * Single-resolution gate for one deferred dialog intention.
 * The owner offers an intention, begins at most one save for
 * it, and claims its continuation at most once. Cancel settles
 * synchronously — including while a save is in flight — so the
 * save's later completion finds nothing to claim. Superseding
 * (offering a new intention) invalidates every claim for the
 * previous id. A failed save returns the same intention to
 * "pending" so the dialog can retry (TASK-469 contract).
 */
export class PendingIntentGate<I extends { intentId: number }> {
  private currentIntent: I | null = null;
  private phase: "pending" | "resolving" | "settled" = "settled";

  /** Offer a new intention, superseding any previous one. */
  open(intent: I): void {
    this.currentIntent = intent;
    this.phase = "pending";
  }

  get intent(): I | null {
    return this.currentIntent;
  }

  /** True while this intention's save is in flight. */
  get busy(): boolean {
    return this.currentIntent !== null && this.phase === "resolving";
  }

  /** Claim the save slot; null when already resolving/settled. */
  beginSave(): I | null {
    if (this.currentIntent === null || this.phase !== "pending") {
      return null;
    }
    this.phase = "resolving";
    return this.currentIntent;
  }

  /**
   * Re-arm after a failed save. Id-checked: a failure landing
   * after cancel/supersede must not resurrect that intention
   * nor disturb the live one.
   */
  failSave(intentId: number): void {
    if (
      this.currentIntent?.intentId === intentId &&
      this.phase === "resolving"
    ) {
      this.phase = "pending";
    }
  }

  /**
   * Claim the one continuation after a successful save. Null
   * when the intention was cancelled, superseded, settled, or
   * never began resolving.
   */
  claimSaveContinuation(intentId: number): I | null {
    if (
      this.currentIntent?.intentId !== intentId ||
      this.phase !== "resolving"
    ) {
      return null;
    }
    const claimed = this.currentIntent;
    this.phase = "settled";
    this.currentIntent = null;
    return claimed;
  }

  /**
   * Claim the discard continuation. Not available while a save
   * is resolving: that flight owns the resolution, and Cancel
   * remains the way to abandon it.
   */
  claimDiscard(): I | null {
    if (this.currentIntent === null || this.phase !== "pending") {
      return null;
    }
    const claimed = this.currentIntent;
    this.phase = "settled";
    this.currentIntent = null;
    return claimed;
  }

  /**
   * Cancel (button or Escape): settle immediately. An emitted
   * write keeps running in storage, but its continuation can
   * no longer be claimed.
   */
  cancel(): void {
    this.phase = "settled";
    this.currentIntent = null;
  }
}
