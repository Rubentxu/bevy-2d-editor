/**
 * StudioWindow (TASK-758) — full-window host shared by every 2D studio.
 *
 * Establishes the single entry/return route consumed by the Rigging,
 * Atlas and Sprite studios: one window surface instead of a per-studio
 * panel floating over the scene editor, no extra EditorMode per studio,
 * and no domain state in TypeScript (each panel keeps talking to its
 * Rust bridge; this component only owns navigation state, focus and the
 * unapplied-draft guard).
 *
 * The window fills the viewport; AppShell hides the scene editor shell
 * while a studio is active, so the studio never overlays the scene
 * editor and the scene selection/camera survive the round trip.
 *
 * "Volver" leaves the studio. When the active panel reports an
 * unapplied draft change (a typed inspector value not yet applied),
 * leaving asks first via the shared ConfirmDialog; Cancel keeps the
 * session (panel mounted, drafts/selection intact) and restores focus.
 *
 * Keyboard: Escape requests the same leave (deferring to any topmost
 * modal dialog), and focus lands on the window heading on entry.
 */
import { useCallback, useEffect, useRef, useState } from "react";
import RigStudioPanel from "./RigStudioPanel";
import AtlasStudioPanel from "./AtlasStudioPanel";
import SpriteStudioPanel from "./SpriteStudioPanel";
import SoundStudioPanel from "./SoundStudioPanel";
import PhysicsStudioPanel from "./PhysicsStudioPanel";
import IlluminationStudioPanel from "./IlluminationStudioPanel";
import LocalizationHudPanel from "./LocalizationHudPanel";
import ScreenFlowPanel from "./ScreenFlowPanel";
import ConfirmDialog from "./ConfirmDialog";
import { studioCost } from "../services/studio-cost";
import { getTypedBridgeCallCount } from "../services/bridge-call";

export type StudioId =
  | "rig"
  | "atlas"
  | "sprite"
  | "sound"
  | "physics"
  | "illumination"
  | "localization"
  | "screenflow";

export const STUDIO_TITLES: Record<StudioId, string> = {
  rig: "Rigging & Animation Studio",
  atlas: "Atlas Studio",
  sprite: "Sprite Studio",
  sound: "Sonido Studio",
  physics: "Colisiones Studio",
  illumination: "Iluminación Studio",
  localization: "Localización HUD",
  screenflow: "Menú y pausa Studio",
};

/**
 * TASK-759 (AC1/AC2): requirement shown when a Scene destination
 * is invoked while a full-window studio covers the scene shell.
 * Single wording owner, shared by the palette projection
 * (`useAppCommandPalette` / `CommandPalette` via AppShell) and the
 * `__executeCommand` seam gate.
 */
export function studioBackgroundReason(studio: StudioId): string {
  return `Close ${STUDIO_TITLES[studio]} (Volver) to use Scene destinations`;
}

interface Props {
  studio: StudioId;
  onClose: () => void;
}

export default function StudioWindow({ studio, onClose }: Props) {
  const title = STUDIO_TITLES[studio];
  const [draftDirty, setDraftDirty] = useState(false);
  const [confirmOpen, setConfirmOpen] = useState(false);
  const headingRef = useRef<HTMLHeadingElement>(null);

  const requestExit = useCallback(() => {
    if (draftDirty) {
      setConfirmOpen(true);
      return;
    }
    onClose();
  }, [draftDirty, onClose]);
  const requestExitRef = useRef(requestExit);
  requestExitRef.current = requestExit;

  // Focus lands on the named window heading on entry, so keyboard and
  // screen-reader users know which studio opened instead of landing on
  // <body> when the invoking menu item unmounts (TASK-551 pattern).
  // TASK-790: studio-open cost sample. Mount timestamp → first frame
  // (the rAF below) is the observable open cost; typed-lane bridge
  // calls between mount and unmount attribute bridge work to this
  // studio session. The ledger entry exists only while the studio is
  // mounted, so "no studio work remains after close" is the counted
  // residual (Diagnóstico in the Runtime Preview inspector).
  const mountAtRef = useRef<number | null>(null);
  const openMsRef = useRef<number | null>(null);
  const bridgeAtMountRef = useRef(0);
  useEffect(() => {
    mountAtRef.current = performance.now();
    bridgeAtMountRef.current = getTypedBridgeCallCount();
    const untrack = studioCost.ledger.track(`studio:${studio}`, () => {});
    return () => {
      untrack();
      studioCost.recordStudioOpen({
        studio,
        openMs: openMsRef.current ?? 0,
        bridgeCallsDuringOpen:
          getTypedBridgeCallCount() - bridgeAtMountRef.current,
      });
    };
  }, [studio]);

  useEffect(() => {
    const heading = headingRef.current;
    heading?.focus({ preventScroll: true });
    const raf = requestAnimationFrame(() => {
      if (mountAtRef.current !== null && openMsRef.current === null) {
        openMsRef.current = performance.now() - mountAtRef.current;
      }
      if (
        heading?.isConnected &&
        !document.querySelector('[role="dialog"][aria-modal="true"]') &&
        (document.activeElement === document.body ||
          !heading.contains(document.activeElement))
      ) {
        heading.focus({ preventScroll: true });
      }
    });
    return () => cancelAnimationFrame(raf);
  }, []);

  // Escape requests the same guarded leave. Registered in the capture
  // phase at window level so the scene's background Escape handler
  // (selection clear) does not run behind the full-window studio; when
  // a modal dialog is mounted (the dirty-leave confirm), propagation is
  // left alone so the dialog's own Escape contract owns the key.
  //
  // TASK-759 (AC2): the same capture choke point also keeps Scene
  // chords from dispatching into the background scene while the
  // studio covers it (the shell is display:none but its window
  // listeners — useKeyboardShortcuts, App Ctrl+1-4/Ctrl+A — stay
  // live). Advertised global chords (Ctrl+S/P/N/E/O, Ctrl+Shift+A)
  // are swallowed even from studio inputs, mirroring the background
  // hook running them before its typing guard; typing-local chords
  // (Ctrl+Z/Y text undo, Ctrl+A text select, Delete/Backspace and
  // bare keys from an input) pass so studio fields keep editing.
  // Ctrl+K (palette explains unavailable destinations) and `?`
  // (cheat-sheet dialog renders above the studio) pass; in Rigging,
  // Ctrl+Shift+G routes through the guarded leave instead of the
  // background toggle that would discard a dirty draft silently.
  const studioRef = useRef(studio);
  studioRef.current = studio;
  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        if (document.querySelector('[role="dialog"][aria-modal="true"]'))
          return;
        e.preventDefault();
        e.stopPropagation();
        requestExitRef.current();
        return;
      }
      const modKey = e.ctrlKey || e.metaKey;
      const key = e.key.toLowerCase();
      if (modKey && !e.altKey && !e.shiftKey && key === "k") return;
      if (e.key === "?") return;
      if (
        modKey &&
        !e.altKey &&
        e.shiftKey &&
        key === "g" &&
        studioRef.current === "rig"
      ) {
        e.preventDefault();
        e.stopPropagation();
        requestExitRef.current();
        return;
      }
      const target = e.target as HTMLElement | null;
      const typing =
        target?.closest?.('input,textarea,select,[contenteditable="true"]') !=
        null;
      const swallow = () => {
        e.preventDefault();
        e.stopPropagation();
      };
      if (modKey && !e.altKey) {
        // Advertised global chords: swallow from anywhere.
        if (
          key === "s" ||
          key === "p" ||
          key === "n" ||
          key === "e" ||
          key === "o" ||
          (e.shiftKey && key === "a") ||
          (e.shiftKey && key === "g") ||
          ["1", "2", "3", "4"].includes(key)
        ) {
          swallow();
          return;
        }
        // Typing-local modifier chords: pass inside studio fields.
        if (
          !typing &&
          (key === "z" || key === "y" || (!e.shiftKey && key === "a"))
        ) {
          swallow();
          return;
        }
        return;
      }
      if (e.altKey || typing) return;
      if (
        e.key === "Delete" ||
        e.key === "Backspace" ||
        (!e.shiftKey && (key === "n" || key === "f")) ||
        e.key === "F2" ||
        e.key === "F6" ||
        e.key === "F7" ||
        e.key === "F8" ||
        e.key === "F9" ||
        e.key === "F10"
      ) {
        swallow();
      }
    };
    window.addEventListener("keydown", onKeyDown, true);
    return () => window.removeEventListener("keydown", onKeyDown, true);
  }, []);

  return (
    <div
      data-testid="studio-window"
      data-studio={studio}
      data-layout-scope={studio}
      role="region"
      aria-label={title}
      style={{
        position: "fixed",
        inset: 0,
        zIndex: 1200,
        display: "flex",
        flexDirection: "column",
        minWidth: 0,
        minHeight: 0,
        background: "var(--color-bg, #15151b)",
        color: "var(--color-ink, #eee)",
      }}
    >
      <header
        data-testid="studio-window-header"
        style={{
          display: "flex",
          alignItems: "center",
          gap: 12,
          flexShrink: 0,
          padding: "8px 14px",
          borderBottom: "1px solid var(--color-border, #444)",
          background: "var(--color-surface, #1e1e24)",
        }}
      >
        <button
          type="button"
          data-testid="studio-back"
          onClick={requestExit}
          title="Volver a Escena"
          style={{ fontWeight: 600 }}
        >
          Volver
        </button>
        <h1
          ref={headingRef}
          tabIndex={-1}
          data-testid="studio-title"
          style={{ margin: 0, fontSize: 16, outline: "none" }}
        >
          {title}
        </h1>
        {draftDirty && (
          <span
            data-testid="studio-draft-dirty"
            style={{ marginLeft: "auto", fontSize: 12, opacity: 0.8 }}
          >
            Cambios sin aplicar
          </span>
        )}
      </header>
      <div
        data-testid="studio-body"
        style={{
          flex: 1,
          minWidth: 0,
          minHeight: 0,
          display: "flex",
          overflow: "hidden",
        }}
      >
        {studio === "rig" && (
          <RigStudioPanel
            onClose={requestExit}
            onDraftDirtyChange={setDraftDirty}
          />
        )}
        {studio === "atlas" && <AtlasStudioPanel onClose={requestExit} />}
        {studio === "sprite" && <SpriteStudioPanel onClose={requestExit} />}
        {studio === "sound" && <SoundStudioPanel onClose={requestExit} />}
        {studio === "physics" && <PhysicsStudioPanel onClose={requestExit} />}
        {studio === "illumination" && (
          <IlluminationStudioPanel
            onClose={requestExit}
            onDraftDirtyChange={setDraftDirty}
          />
        )}
        {studio === "localization" && <LocalizationHudPanel />}
        {studio === "screenflow" && <ScreenFlowPanel onClose={requestExit} />}
      </div>
      {confirmOpen && (
        <ConfirmDialog
          title="Cambios sin aplicar"
          message="Hay cambios en el inspector que aún no se han aplicado. ¿Volver a Escena y descartarlos?"
          confirmLabel="Descartar y volver"
          cancelLabel="Cancelar"
          danger
          onConfirm={() => {
            setConfirmOpen(false);
            setDraftDirty(false);
            onClose();
          }}
          onCancel={() => setConfirmOpen(false)}
        />
      )}
    </div>
  );
}
