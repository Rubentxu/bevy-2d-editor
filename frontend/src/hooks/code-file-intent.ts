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

export type OpenApplyDecision =
  | "apply"
  | "drop-superseded"
  | "drop-edited";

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
export function saveAttemptKey(
  id: string,
  draftId: number,
  revision: number,
): string {
  return `${id}#${draftId}#${revision}`;
}

export type CreateAutoOpenDecision =
  | "open"
  | "skip-superseded"
  | "skip-edited";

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
