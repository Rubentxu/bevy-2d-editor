/**
 * WelcomeOverlay — first-visit onboarding modal (Phase E, Defold-inspired).
 *
 * TASK-360: this is the ONLY welcome surface. The former OnboardingBanner
 * strip (a second "Welcome" bar with its own dismissal flag) was removed;
 * its calls to action duplicated File-menu entries. The guided tour
 * (TutorialStepper) remains available from Help → Welcome Tour at any
 * time, whether or not this modal has been dismissed.
 *
 * Shown only on first visit (gated by OPFS flag `welcome-dismissed.json`,
 * mirrored to localStorage so the dismissal survives even where OPFS
 * writes are unavailable).
 * Five workflow cards covering the core editor loop (TASK-89 — updated
 * to the 2026 routes; the previous cards attributed the Project Asset
 * Browser to the left dock, which is false: the left dock holds the
 * Asset Navigator, and the browser lives in asset-authoring mode):
 *
 *   1. Import & Assign PNG (asset navigator → Sprite2D field)
 *   2. Build Levels (center canvas + Hierarchy panel)
 *   3. Animate: Clip + Marker (Inspector animation section)
 *   4. Export Rust with Warnings (File → Export Rust…)
 *   5. Play & Test (▶ Run)
 *
 * Controls (truthful about persistence):
 *   - "Skip — don't show again" / "×" / backdrop click → closes the
 *     overlay AND persists the dismissal, so it never reappears.
 *   - "Open <featured> example" (TASK-543) → closes the overlay for
 *     this session (no persisted dismissal, like the tour) and opens
 *     the bundled example through `onOpenSample` — the same guarded
 *     route the File menu uses (TASK-538), never a direct loader.
 *   - "Take the tour" → closes the overlay and invokes `onTakeTour`.
 *     It does not persist the dismissal: after the tour finishes the
 *     overlay reappears once with the tour button greyed out
 *     ("Tour already taken"), until the user skips it for good.
 */

import { useEffect, useRef, useState } from "react";
import { opfsLoadFile, opfsSaveFile } from "../opfs-bridge";
import { useDialogKeyboard } from "../hooks/useDialogKeyboard";
import {
  FEATURED_SAMPLE_ID,
  SAMPLES,
  type SampleId,
} from "../services/sampleLoader";

const FLAGS_PATH = "welcome-dismissed.json";
const WELCOME_DISMISSED_LS_KEY = "bevy-2d-editor:welcome-dismissed";

interface WelcomeState {
  dismissed: boolean;
  tourCompleted?: boolean;
}

function readWelcomeDismissedFromLocalStorage(): boolean {
  try {
    return (
      typeof localStorage !== "undefined" &&
      localStorage.getItem(WELCOME_DISMISSED_LS_KEY) === "1"
    );
  } catch {
    return false;
  }
}

/** Synchronous check — gates first render before any async work. */
async function isWelcomePermanentlyDismissedSync(): Promise<boolean> {
  if (readWelcomeDismissedFromLocalStorage()) return true;
  try {
    // Use sync navigator.storage API if available for immediate gate.
    if (
      typeof navigator !== "undefined" &&
      navigator.storage &&
      navigator.storage.getDirectory
    ) {
      const root = await navigator.storage.getDirectory();
      const dir = await root.getDirectoryHandle("bevy-2d-editor", {
        create: false,
      });
      const file = await dir.getFileHandle(FLAGS_PATH);
      const blob = await file.getFile();
      const text = await blob.text();
      const parsed = JSON.parse(text) as Partial<WelcomeState>;
      return parsed.dismissed === true;
    }
  } catch {
    // Not available or file not present — fall through to async check.
  }
  return false; // default: show welcome
}

async function isWelcomeDismissed(): Promise<boolean> {
  if (readWelcomeDismissedFromLocalStorage()) return true;
  try {
    const result = await opfsLoadFile(FLAGS_PATH);
    if (!result.ok || result.value === undefined) return false;
    const parsed = JSON.parse(result.value) as Partial<WelcomeState>;
    return parsed.dismissed === true;
  } catch {
    return false;
  }
}

async function setWelcomeDismissed(value: boolean): Promise<void> {
  // localStorage mirror first: synchronous, and it keeps the dismissal
  // truthful across reloads even where the OPFS write below is
  // unavailable (some test runners / private contexts).
  try {
    if (typeof localStorage !== "undefined") {
      if (value) {
        localStorage.setItem(WELCOME_DISMISSED_LS_KEY, "1");
      } else {
        localStorage.removeItem(WELCOME_DISMISSED_LS_KEY);
      }
    }
  } catch {
    // Storage unavailable — fall through to OPFS.
  }
  try {
    await opfsSaveFile(FLAGS_PATH, JSON.stringify({ dismissed: value }));
  } catch {
    // OPFS unavailable in some test runners — localStorage already set.
  }
}

/** Synchronous reader for the `.bevy/tour-flags.json` flag written by
 * `services/tour.ts`. Mirrors the OPFS-first pattern of the welcome
 * dismissal reader so the first render of the overlay can grey out
 * the "Take the tour" button when needed. */
async function readTourCompletedSync(): Promise<boolean> {
  try {
    if (
      typeof navigator !== "undefined" &&
      navigator.storage &&
      navigator.storage.getDirectory
    ) {
      const root = await navigator.storage.getDirectory();
      const dir = await root.getDirectoryHandle("bevy-2d-editor", {
        create: false,
      });
      // TOUR_FLAGS_PATH is a nested OPFS path (".bevy/tour-flags.json")
      // — the parent directory `.bevy` and the leaf file must each be
      // looked up independently, mirroring how services/tour.ts writes
      // them via opfsSaveFile.
      const nested = await dir.getDirectoryHandle(".bevy", { create: false });
      const file = await nested.getFileHandle("tour-flags.json");
      const blob = await file.getFile();
      const text = await blob.text();
      const parsed = JSON.parse(text) as {
        completed?: boolean;
      };
      return parsed.completed === true;
    }
  } catch {
    // Fall through.
  }
  // localStorage fallback (matches services/tour.ts write).
  if (typeof localStorage !== "undefined") {
    return localStorage.getItem("bevy-2d-editor:tour-completed") === "1";
  }
  return false;
}

// TASK-89: `slug` preserves the historical card test ids
// (welcome-card-inspect-assets, …) so existing suites keep addressing
// the same cards while titles/bodies describe the real 2026 routes.
const WORKFLOW_CARDS: {
  icon: string;
  title: string;
  body: string;
  slug: string;
}[] = [
  {
    icon: "🖼️",
    title: "Import & Assign PNG",
    slug: "inspect-assets",
    body: "Use “Import image…” in the asset navigator (left dock) to add a PNG to resources/, then assign it from a Sprite2D asset field in the Inspector.",
  },
  {
    icon: "🎨",
    title: "Build Levels",
    slug: "build-levels",
    body: "Place entities on the canvas and tune their transforms; the Hierarchy panel lists the entity tree of the open scene.",
  },
  {
    icon: "🎞️",
    title: "Animate: Clip + Marker",
    slug: "compose-logic",
    body: "Select a sprite entity and, in the Inspector's animation section, bind a clip and add timed markers that gameplay logic can react to.",
  },
  {
    icon: "🔌",
    title: "Export Rust with Warnings",
    slug: "wire-components",
    body: "File → Export Rust… generates Rust source for the project. Review the warnings list first — each warning can navigate to the entity it concerns.",
  },
  {
    icon: "▶",
    title: "Play & Test",
    slug: "play-&-test",
    body: "Hit ▶ Run to launch the WASM preview and iterate on tweaks in real time.",
  },
];

interface Props {
  onTakeTour?: () => void;
  onSkip?: () => void;
  /**
   * TASK-543: open a bundled example through the guarded sample
   * route (`handleOpenSample`, TASK-538). Absent = no example CTA
   * (standalone renders).
   */
  onOpenSample?: (id: SampleId) => void;
}

export default function WelcomeOverlay({
  onTakeTour,
  onSkip,
  onOpenSample,
}: Props) {
  const [hydrated, setHydrated] = useState(false);
  // Local dismissed state — set to true when user clicks Skip or Take the tour
  // so the overlay closes immediately without waiting for parent re-render.
  const [dismissed, setDismissed] = useState(false);
  // Permanent dismissal — initialized synchronously from the localStorage
  // mirror so the very first render is already gated (no flash before the
  // async OPFS check in the effect below settles).
  const [permanentDismissal, setPermanentDismissal] = useState(() =>
    readWelcomeDismissedFromLocalStorage(),
  );
  // Tutorial walkthrough completed — when true, the "Take the tour"
  // button is rendered in a disabled "Tour already taken" state.
  const [tourCompleted, setTourCompleted] = useState(false);
  // Synchronous URL-driven skip — the useEffect path also reads it, but the
  // synchronous guard below ensures the very first render returns null
  // when the URL explicitly opts out, so tests and smoke cohorts that
  // navigate to `?skip-welcome=1` do not see the overlay blocking
  // pointer events during the OPFS hydration window.
  const [urlSkip] = useState(() =>
    typeof window !== "undefined" &&
    new URLSearchParams(window.location.search).get("skip-welcome") === "1"
      ? true
      : false,
  );

  useEffect(() => {
    let cancelled = false;
    // Gate first render with a synchronous OPFS check when available.
    // Compute skip synchronously at top level to avoid nested .then() race.
    const skip =
      typeof window !== "undefined" &&
      new URLSearchParams(window.location.search).get("skip-welcome") === "1";

    isWelcomePermanentlyDismissedSync().then((permanently) => {
      if (cancelled) return;
      setPermanentDismissal(permanently);
      if (permanently || skip) {
        // User previously skipped for good — skip the async load.
        // Also skip when URL explicitly opts out (skip-welcome=1).
        setHydrated(true);
        return;
      }
      // First visit (or no prior choice): fall through to async OPFS check.
      Promise.all([isWelcomeDismissed(), readTourCompletedSync()]).then(
        ([wasDismissed, hasTourCompleted]) => {
          if (cancelled) return;
          if (wasDismissed) setPermanentDismissal(true);
          setTourCompleted(hasTourCompleted);
          setHydrated(true);
        },
      );
    });
    return () => {
      cancelled = true;
    };
  }, []);

  // TASK-551: managed initial focus (the TASK-42 dialog pattern):
  // the close button is the first focusable control and shares
  // Skip's semantics, so keyboard/AT users land inside the modal
  // instead of on <body> behind it. Fires only on the
  // hidden→visible transition (hydration settle), never while the
  // user is already interacting with the overlay.
  const closeBtnRef = useRef<HTMLButtonElement>(null);
  useEffect(() => {
    if (hydrated && !permanentDismissal && !dismissed && !urlSkip) {
      closeBtnRef.current?.focus({ preventScroll: true });
    }
  }, [hydrated, permanentDismissal, dismissed, urlSkip]);

  // TASK-360: Skip (button, ×, or backdrop click) always persists the
  // dismissal — the control says "don't show again" and means it. The
  // tour stays reachable from Help → Welcome Tour.
  // TASK-544: Escape closes via the shared dialog keyboard contract
  // (same close semantics as ×/backdrop: persist dismissal), with
  // focus restored to the opener on unmount.
  const handleSkip = async () => {
    await setWelcomeDismissed(true);
    setPermanentDismissal(true);
    setDismissed(true);
    onSkip?.();
  };

  // Take the tour deliberately does NOT persist the dismissal: after the
  // tour finishes, a reload shows this overlay once more with the tour
  // button in its greyed "Tour already taken" state, until Skip closes
  // it for good.
  const handleTakeTour = () => {
    setDismissed(true);
    onTakeTour?.();
  };

  // TASK-543: same session-close semantics as the tour — the overlay
  // leaves the screen so the loaded example (or its TASK-538 dirty
  // guard dialog, z-index above this backdrop) is never hidden
  // behind it, but the persisted dismissal is left to Skip. The
  // sample itself is opened ONLY through `onOpenSample`, i.e.
  // `handleOpenSample` with its Guardar/Descartar/Cancelar guard.
  const handleOpenExample = () => {
    setDismissed(true);
    onOpenSample?.(FEATURED_SAMPLE_ID);
  };

  const { ref: overlayRef, onKeyDown: handleKeyDown } =
    useDialogKeyboard(handleSkip);

  // Gate on hydrated so the overlay never flashes before the async OPFS
  // hydration settles; on permanentDismissal for a persisted Skip; on
  // dismissed for a user-initiated Skip/TakeTour this session; and on
  // urlSkip so `?skip-welcome=1` keeps pointer events unblocked from the
  // very first paint, not only after the useEffect settles.
  if (!hydrated || permanentDismissal || dismissed || urlSkip) return null;

  return (
    <div
      ref={overlayRef}
      className="welcome-overlay-backdrop"
      data-testid="welcome-overlay"
      role="dialog"
      aria-modal="true"
      aria-label="Welcome to Bevy 2D Editor"
      onKeyDown={handleKeyDown}
      onClick={(e) => {
        if (e.target === e.currentTarget) handleSkip();
      }}
    >
      <div className="welcome-overlay">
        <header className="welcome-overlay-header">
          <div>
            <h2>Welcome to Bevy 2D Editor</h2>
            <p>
              Take a quick look at the workflow — you can always reopen this
              tour from the Help menu.
            </p>
          </div>
          <button
            ref={closeBtnRef}
            type="button"
            className="welcome-overlay-close"
            onClick={handleSkip}
            data-testid="welcome-close-btn"
            aria-label="Close welcome and don't show again"
          >
            ×
          </button>
        </header>

        <section className="welcome-overlay-cards" aria-label="Workflow steps">
          {WORKFLOW_CARDS.map((card) => (
            <article
              key={card.title}
              className="welcome-overlay-card"
              data-testid={`welcome-card-${card.slug}`}
            >
              <span className="welcome-overlay-card-icon" aria-hidden="true">
                {card.icon}
              </span>
              <span className="welcome-overlay-card-title">{card.title}</span>
              <span className="welcome-overlay-card-body">{card.body}</span>
            </article>
          ))}
        </section>

        <footer className="welcome-overlay-actions">
          <span
            className="welcome-overlay-actions-left"
            data-testid="welcome-dismiss-hint"
          >
            Skip closes this welcome for good — Help → Welcome Tour reopens the
            tour anytime.
          </span>
          <div className="welcome-overlay-actions-right">
            {onOpenSample && (
              <button
                type="button"
                className="welcome-overlay-button welcome-overlay-button-example"
                onClick={handleOpenExample}
                data-testid="welcome-open-example-btn"
              >
                Open {SAMPLES[FEATURED_SAMPLE_ID].label} example
              </button>
            )}
            <button
              type="button"
              className="welcome-overlay-button ghost"
              onClick={handleSkip}
              data-testid="welcome-skip-btn"
            >
              Skip — don't show again
            </button>
            <button
              type="button"
              className={
                tourCompleted
                  ? "welcome-overlay-button primary welcome-overlay-button--completed"
                  : "welcome-overlay-button primary"
              }
              onClick={tourCompleted ? undefined : handleTakeTour}
              disabled={tourCompleted}
              title={tourCompleted ? "Tour already taken" : undefined}
              aria-disabled={tourCompleted}
              data-tour-completed={tourCompleted ? "true" : "false"}
              data-testid="welcome-tour-btn"
            >
              {tourCompleted ? "✓ Tour already taken" : "Take the tour"}
            </button>
          </div>
        </footer>
      </div>
    </div>
  );
}
