/**
 * TASK-540: pure commit-time validation for Inspector fields.
 *
 * The numeric editors keep the raw text the user typed as the draft
 * and validate it only when the field commits (blur / Enter). These
 * helpers are the single source of truth for that validation so the
 * DOM behaviour in ComponentEditor and the headless matrix proof
 * (fieldValidation.test.ts) exercise exactly the same rules:
 *
 * - Non-numeric or empty drafts never reach the document. The caller
 *   keeps the previously committed value and shows an inline message
 *   (TASK-540 AC2). Note the classic trap this guards: `Number("")`
 *   is 0, which is how typing "abc" (letters cannot be held by a
 *   number input, so its value reads "") used to silently commit 0.
 * - Color channels clamp to the [0, 1] range the inputs already
 *   declare via min/max attributes (AC1: out-of-range clamps).
 * - A Vec2 `scale` axis must be > 0 (domain rule: a zero or negative
 *   scale collapses/flips the entity and was silently accepted);
 *   any other Vec2 field (e.g. `translation`) has no range limit.
 *   No other limits are invented.
 * - An entity name that is empty after trimming is invalid (AC3);
 *   the caller reverts to the current name with an inline message.
 */

export type DraftNumberProblem = "empty" | "non-numeric";

/** Parse a raw numeric draft; null when empty or not a finite number. */
export function parseDraftNumber(raw: string): number | null {
  const trimmed = raw.trim();
  if (trimmed === "") return null;
  const value = Number(trimmed);
  return Number.isFinite(value) ? value : null;
}

/** Classify a raw numeric draft: null when it parses, else why not. */
export function draftNumberProblem(raw: string): DraftNumberProblem | null {
  if (raw.trim() === "") return "empty";
  return Number.isFinite(Number(raw.trim())) ? null : "non-numeric";
}

/** Declared color-channel range (mirrors the inputs' min/max). */
export const COLOR_CHANNEL_MIN = 0;
export const COLOR_CHANNEL_MAX = 1;

export function clampColorChannel(value: number): number {
  return Math.min(COLOR_CHANNEL_MAX, Math.max(COLOR_CHANNEL_MIN, value));
}

/** Domain rule for a `scale` axis: strictly positive and finite. */
export function isValidScaleAxis(value: number): boolean {
  return Number.isFinite(value) && value > 0;
}

/** An entity name is invalid when nothing but whitespace was entered. */
export function isEmptyEntityName(name: string): boolean {
  return name.trim() === "";
}
