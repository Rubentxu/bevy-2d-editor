/**
 * TutorialStepper — guided walkthrough for first-time users
 * (`tutorial-walkthrough` cycle, v0.110.6).
 *
 * 5 steps that mirror the 5 cards on WelcomeOverlay (TASK-89 — 2026
 * routes; the previous step 1 falsely placed the Project Asset Browser
 * in the left dock and step 4 focused a `properties-panel` test id that
 * exists nowhere):
 *   1. Import & Assign PNG → Asset Navigator import button (left dock)
 *   2. Build Levels        → Scene canvas + Hierarchy panel
 *   3. Animate: Clip + Marker → Inspector animation section
 *   4. Export Rust with Warnings → File → Export Rust…
 *   5. Play & Test         → Play button (menu bar)
 *
 * Each step focuses the relevant region via existing test bridges
 * (window.__setEditorMode, programmatic DOM focus) and shows a brief
 * caption explaining what the user is looking at.
 *
 * Mounting:
 *   <AppShell> mounts this when `tourOpen === true`. The tour is
 *   started by WelcomeOverlay's "Take the tour" CTA, which sets
 *   `tourOpen=true` via the AppShell callback.
 *
 * A11y:
 *   - role="region" + aria-label on the container.
 *   - aria-live="polite" on the step counter so screen readers
 *     announce "Step N of 5: ..." on advance.
 *   - Native <button> for Next/Skip/Finish (focusable, Enter/Space).
 *
 * Bridge contract:
 *   window.__loadSampleProject(id: string) → Promise<{ok: boolean}>
 *   Mounted/unmounted with the stepper. On step 1 the bridge calls
 *   `services/sampleLoader.mountSample("platformer-minimal")` (the
 *   registry also accepts `"demo-plataformas"`, TASK-148), which
 *   fetches the canonical example files from the Vite dev-server,
 *   writes them to OPFS, rehydrates the engine mirror, then invokes
 *   `window.load_project()`.
 */

import { useEffect, useState } from "react";
import { getBridgeFn } from "../services/EditorGateway";
import { useDialogKeyboard } from "../hooks/useDialogKeyboard";
import { markTourCompleted } from "../services/tour";
import { mountSample, type SampleId } from "../services/sampleLoader";

export interface TutorialStep {
  readonly id: number;
  readonly title: string;
  readonly caption: string;
  readonly focusTestId?: string;
  readonly modeSwitch?: "asset-authoring" | "logic" | "scene";
}

export const TUTORIAL_STEPS: readonly TutorialStep[] = [
  {
    id: 1,
    title: "Import & Assign PNG",
    caption:
      "Use “Import image…” in the asset navigator (left dock) to import a PNG into resources/. Then select a sprite entity and assign the image from its Sprite2D asset field in the Inspector.",
    focusTestId: "import-image-btn",
  },
  {
    id: 2,
    title: "Build Levels",
    caption:
      "Place entities on the canvas and tune their transforms. The Hierarchy panel shows the entity tree of the open scene; each instance can override its base values. Prefer to explore before building? Open a bundled example — from the welcome screen, the empty Hierarchy, or File → Open … Example — and navigate a complete scene.",
    focusTestId: "hierarchy-panel",
  },
  {
    id: 3,
    title: "Animate: Clip + Marker",
    caption:
      "Select a sprite entity and open the Inspector's animation section: create or bind an animation clip, then add timed markers (name + milliseconds) that gameplay logic can trigger on.",
    focusTestId: "animation-clip-section",
  },
  {
    id: 4,
    title: "Export Rust with Warnings",
    caption:
      "File → Export Rust… generates Rust source for the project. Review the warnings list before using the code — each warning offers a navigate action to the entity it concerns.",
  },
  {
    id: 5,
    title: "Play & Test",
    caption:
      "Hit ▶ Run to launch the WASM preview. Tweak assets while in play mode; reload to reset. Iterate as fast as you can think.",
    focusTestId: "play-btn",
  },
];

interface Props {
  /** Whether the tour is open. */
  open: boolean;
  /** Called when the user clicks Skip or Finish. */
  onClose: () => void;
}

export default function TutorialStepper({ open, onClose }: Props) {
  const [stepIndex, setStepIndex] = useState(0);

  // Mount: install the __loadSampleProject bridge; unmount: remove it.
  useEffect(() => {
    type Loader = (id: string) => Promise<{ ok: boolean; error?: string }>;
    const w = window as unknown as { __loadSampleProject?: Loader };
    w.__loadSampleProject = async (id: string) => {
      if (id !== "platformer-minimal" && id !== "demo-plataformas") {
        return { ok: false, error: `Unknown sample id: ${id}` };
      }
      const mountResult = await mountSample(id as SampleId);
      if (!mountResult.ok) {
        return { ok: false, error: mountResult.errors.join("; ") };
      }
      try {
        await getBridgeFn("load_project")?.();
      } catch (e) {
        return {
          ok: false,
          error: `engine reload failed: ${
            e instanceof Error ? e.message : String(e)
          }`,
        };
      }
      return { ok: true };
    };
    return () => {
      delete w.__loadSampleProject;
    };
  }, []);

  // When the tour opens: reset to step 1 and trigger sample load.
  useEffect(() => {
    if (!open) return;
    setStepIndex(0);
    const loader = (
      window as unknown as {
        __loadSampleProject?: (id: string) => Promise<{ ok: boolean }>;
      }
    ).__loadSampleProject;
    if (typeof loader === "function") {
      void loader("platformer-minimal");
    }
  }, [open]);

  // When the step changes: focus the relevant region via existing bridges.
  useEffect(() => {
    if (!open) return;
    const step = TUTORIAL_STEPS[stepIndex];
    if (!step) return;
    if (step.modeSwitch) {
      const bridge = (
        window as unknown as {
          __setEditorMode?: (m: string) => void;
        }
      ).__setEditorMode;
      if (typeof bridge === "function") {
        bridge(step.modeSwitch);
      }
    }
    if (step.focusTestId) {
      // Focus the target element after a small delay so the DOM has
      // caught up (mode switches re-render the panel tree).
      const t = window.setTimeout(() => {
        const el = document.querySelector<HTMLElement>(
          `[data-testid="${step.focusTestId}"]`,
        );
        if (el) el.focus();
      }, 80);
      return () => window.clearTimeout(t);
    }
    return undefined;
  }, [open, stepIndex]);

  // TASK-360: the tour is a separate surface from the welcome modal.
  // Starting it (from WelcomeOverlay or Help → Welcome Tour) closes the
  // modal first, so no mutual-exclusion gate is needed here.
  if (!open) return null;

  const step = TUTORIAL_STEPS[stepIndex];
  if (!step) return null;
  const totalSteps = TUTORIAL_STEPS.length;
  const isLast = stepIndex === totalSteps - 1;

  const handleNext = () => {
    if (stepIndex < totalSteps - 1) {
      setStepIndex(stepIndex + 1);
    }
  };

  const handleFinish = async () => {
    // Persist "tour completed" so the WelcomeOverlay's "Take the tour"
    // button greys out for subsequent sessions. Best-effort: if OPFS
    // or localStorage are both unavailable the user will simply take
    // the tour again next time, which is harmless.
    await markTourCompleted();
    onClose();
  };

  return (
    <TourStepperContent
      step={step}
      totalSteps={totalSteps}
      isLast={isLast}
      onNext={handleNext}
      onFinish={handleFinish}
      onClose={onClose}
    />
  );
}

/**
 * TASK-544: the visible stepper, mounted only while the tour is open
 * so `useDialogKeyboard` captures the opener at tour-open time (the
 * outer component stays mounted for the whole session). Escape
 * closes the tour through the shared dialog contract — same
 * semantics as Skip — and restores focus to that opener.
 */
function TourStepperContent({
  step,
  totalSteps,
  isLast,
  onNext,
  onFinish,
  onClose,
}: {
  step: TutorialStep;
  totalSteps: number;
  isLast: boolean;
  onNext: () => void;
  onFinish: () => void;
  onClose: () => void;
}) {
  const { ref: tourRef, onKeyDown: handleKeyDown } =
    useDialogKeyboard(onClose);

  return (
    <section
      ref={tourRef}
      onKeyDown={handleKeyDown}
      className="tour-stepper"
      role="region"
      aria-label="Tutorial walkthrough"
      data-testid="tour-stepper"
    >
      <header className="tour-stepper-header">
        <p
          className="tour-stepper-counter"
          aria-live="polite"
          data-testid="tour-step-counter"
        >
          Step {step.id} of {totalSteps}: {step.title}
        </p>
        <p className="tour-stepper-caption" data-testid="tour-step-caption">
          {step.caption}
        </p>
      </header>
      <footer className="tour-stepper-actions">
        {!isLast && (
          <button
            type="button"
            className="primary"
            onClick={onNext}
            data-testid="tour-next-btn"
            aria-label={`Advance to step ${step.id + 1}`}
          >
            Next →
          </button>
        )}
        {isLast && (
          <button
            type="button"
            className="primary"
            onClick={onFinish}
            data-testid="tour-finish-btn"
            aria-label="Finish the tour"
          >
            Finish
          </button>
        )}
        <button
          type="button"
          className="ghost"
          onClick={onClose}
          data-testid="tour-skip-btn"
          aria-label="Skip the tour"
        >
          Skip
        </button>
      </footer>
    </section>
  );
}
