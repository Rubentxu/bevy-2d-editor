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
import ConfirmDialog from "./ConfirmDialog";

export type StudioId = "rig" | "atlas" | "sprite" | "sound";

export const STUDIO_TITLES: Record<StudioId, string> = {
  rig: "Rigging & Animation Studio",
  atlas: "Atlas Studio",
  sprite: "Sprite Studio",
  sound: "Sonido Studio",
};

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
  useEffect(() => {
    const heading = headingRef.current;
    heading?.focus({ preventScroll: true });
    const raf = requestAnimationFrame(() => {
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
  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key !== "Escape") return;
      if (document.querySelector('[role="dialog"][aria-modal="true"]')) return;
      e.preventDefault();
      e.stopPropagation();
      requestExitRef.current();
    };
    window.addEventListener("keydown", onKeyDown, true);
    return () => window.removeEventListener("keydown", onKeyDown, true);
  }, []);

  return (
    <div
      data-testid="studio-window"
      data-studio={studio}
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
