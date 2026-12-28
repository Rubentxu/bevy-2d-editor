import { useSyncExternalStore } from "react";
import {
  DIAGNOSTICS_CAPABILITY,
  getDiagnosticsObservation,
  subscribeDiagnostics,
  type DiagnosticsCapability,
  type DiagnosticsObservation,
  type SpriteDiagnosticsObservations,
} from "../services/diagnostics-observation";

/**
 * React binding for one shared diagnostics capability (TASK-721). The
 * subscription attaches the shared store's event listener/fallback timer
 * on mount and removes it on unmount; all mounted consumers read the same
 * observation object (stable identity while unchanged).
 */
export function useDiagnosticList(
  capability: DiagnosticsCapability,
): DiagnosticsObservation {
  return useSyncExternalStore(
    (listener) => subscribeDiagnostics(capability, listener),
    () => getDiagnosticsObservation(capability),
    () => getDiagnosticsObservation(capability),
  );
}

/** The three sprite-diagnostic observations shared by card surfaces. */
export function useSpriteDiagnostics(): SpriteDiagnosticsObservations {
  const images = useDiagnosticList(DIAGNOSTICS_CAPABILITY.images);
  const materials = useDiagnosticList(DIAGNOSTICS_CAPABILITY.materials);
  const textures = useDiagnosticList(DIAGNOSTICS_CAPABILITY.textures);
  return { images, materials, textures };
}
