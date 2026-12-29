/**
 * AssetDefinitionWindow (TASK-782) — full-window, read-only view of a
 * resource definition opened from a Scene Instance or from the scene
 * library, without leaving the scene.
 *
 * The window owns navigation/presentation only: the status and the
 * allowed actions come from the Rust definition read-model
 * (`scene_asset_definition_wasm` → `SceneAssetDefinitionView`), which never
 * mutates the focused asset slot nor the scene. The header distinguishes
 * the three concepts the roadmap asks for: role (from the catalog entry),
 * definition (logical path / version / asset id / entity count) and the
 * instance override (instance id + override count, or "sin instancia"
 * when opened from the library).
 *
 * When the resource is unavailable (missing asset, incompatible role or
 * missing body) the scene stays untouched and the window explains why and
 * which actions the domain allows (reassign the instance, remove it, or
 * browse composable resources).
 *
 * Keyboard: Escape returns to the scene (deferring to any topmost modal
 * dialog) and focus lands on the window heading on entry.
 */
import { useCallback, useEffect, useRef, useState } from "react";
import {
  getSceneAssetDefinition,
  type SceneAssetCatalogEntry,
  type SceneAssetDefinitionView,
  type SceneInstance,
} from "../services/scene-assets";

interface Props {
  /** Resource reference (logical path or asset id) of the definition. */
  assetRef: string;
  /** Instance the definition was opened from, when any (override owner). */
  instance?: SceneInstance | null;
  /** Catalog entries offered when the allowed action is reassign. */
  assetEntries?: SceneAssetCatalogEntry[];
  onClose: () => void;
  onReassign?: (instanceId: string, newAssetId: string) => Promise<void>;
  onRemoveInstance?: (instanceId: string) => Promise<void>;
  onBrowseResources?: () => void;
}

function overrideCount(instance: SceneInstance): number {
  return (
    (instance.component_overrides?.length ?? 0) +
    (instance.orphaned_component_overrides?.length ?? 0)
  );
}

function blockedTitle(status: SceneAssetDefinitionView["status"]): string {
  switch (status) {
    case "missing_asset":
      return "Recurso ausente";
    case "incompatible_role":
      return "Rol incompatible";
    case "missing_body":
      return "Definición no disponible";
    default:
      return "Recurso no disponible";
  }
}

function blockedMessage(view: SceneAssetDefinitionView): string {
  switch (view.status) {
    case "missing_asset":
      return `El recurso «${view.logical_path}» no está en el catálogo del proyecto. La escena se mantiene sin cambios.`;
    case "incompatible_role":
      return `El rol «${view.role ?? "desconocido"}» no se puede colocar como instancia en la escena. La escena se mantiene sin cambios.`;
    case "missing_body":
      return `El cuerpo del recurso «${view.logical_path}» no está disponible. La escena se mantiene sin cambios.`;
    default:
      return "La definición no está disponible. La escena se mantiene sin cambios.";
  }
}

export default function AssetDefinitionWindow({
  assetRef,
  instance = null,
  assetEntries = [],
  onClose,
  onReassign,
  onRemoveInstance,
  onBrowseResources,
}: Props) {
  const [view, setView] = useState<SceneAssetDefinitionView | null>(null);
  const [loadError, setLoadError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [reassignAssetId, setReassignAssetId] = useState<string>("");
  const headingRef = useRef<HTMLHeadingElement>(null);

  useEffect(() => {
    let cancelled = false;
    setView(null);
    setLoadError(null);
    void getSceneAssetDefinition(assetRef)
      .then((next) => {
        if (!cancelled) setView(next);
      })
      .catch((e) => {
        if (!cancelled) {
          setLoadError(e instanceof Error ? e.message : String(e));
        }
      });
    return () => {
      cancelled = true;
    };
  }, [assetRef]);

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

  const requestExit = useCallback(() => {
    if (busy) return;
    onClose();
  }, [busy, onClose]);
  const requestExitRef = useRef(requestExit);
  requestExitRef.current = requestExit;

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

  const composableEntries = assetEntries.filter(
    (entry) => entry.role !== "logic",
  );
  const selectedReassignId =
    reassignAssetId || (composableEntries[0]?.asset_id ?? "");

  const handleReassign = useCallback(async () => {
    if (!instance || !onReassign || !selectedReassignId) return;
    setBusy(true);
    try {
      await onReassign(instance.instance_id, selectedReassignId);
    } catch (e) {
      setLoadError(e instanceof Error ? e.message : String(e));
    } finally {
      setBusy(false);
    }
  }, [instance, onReassign, selectedReassignId]);

  const handleRemove = useCallback(async () => {
    if (!instance || !onRemoveInstance) return;
    setBusy(true);
    try {
      await onRemoveInstance(instance.instance_id);
    } catch (e) {
      setLoadError(e instanceof Error ? e.message : String(e));
      setBusy(false);
    }
  }, [instance, onRemoveInstance]);

  const role = view?.role ?? null;
  const definitionPath = view?.logical_path ?? assetRef;
  const overrideText = instance
    ? `${instance.instance_id} · ${overrideCount(instance)} override(s)`
    : "sin instancia";

  return (
    <div
      data-testid="asset-definition-window"
      role="region"
      aria-label="Definición de recurso"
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
        data-testid="asset-definition-header"
        style={{
          display: "flex",
          alignItems: "center",
          gap: 12,
          flexWrap: "wrap",
          flexShrink: 0,
          padding: "8px 14px",
          borderBottom: "1px solid var(--color-border, #444)",
          background: "var(--color-surface, #1e1e24)",
        }}
      >
        <button
          type="button"
          data-testid="asset-definition-back"
          onClick={requestExit}
          title="Volver a Escena"
          style={{ fontWeight: 600 }}
        >
          Volver a Escena
        </button>
        <h1
          ref={headingRef}
          tabIndex={-1}
          data-testid="asset-definition-title"
          style={{ margin: 0, fontSize: 16, outline: "none" }}
        >
          Definición de recurso
        </h1>
        <span
          data-testid="definition-header-role"
          style={{ fontSize: 12, opacity: 0.9 }}
        >
          Rol:{" "}
          <strong data-testid="definition-role-value">
            {role ?? "desconocido"}
          </strong>
        </span>
        <span
          data-testid="definition-header-definition"
          style={{ fontSize: 12, opacity: 0.9 }}
        >
          Definición:{" "}
          <strong data-testid="definition-path-value">{definitionPath}</strong>
          {view?.version != null && (
            <span data-testid="definition-version-value">
              {" "}
              · v{view.version}
            </span>
          )}
          {view?.asset_id && (
            <span data-testid="definition-asset-id-value">
              {" "}
              · {view.asset_id}
            </span>
          )}
          <span data-testid="definition-entity-count-value">
            {" "}
            · {view?.entity_count ?? 0} entidad(es)
          </span>
        </span>
        <span
          data-testid="definition-header-override"
          style={{ fontSize: 12, opacity: 0.9 }}
        >
          Override:{" "}
          <strong data-testid="definition-override-value">
            {overrideText}
          </strong>
        </span>
      </header>
      <div
        data-testid="asset-definition-body"
        style={{
          flex: 1,
          minWidth: 0,
          minHeight: 0,
          overflow: "auto",
          padding: "12px 16px",
        }}
      >
        {loadError && (
          <div data-testid="definition-error" role="alert">
            No se pudo leer la definición: {loadError}
          </div>
        )}
        {!view && !loadError && (
          <div data-testid="definition-loading">Cargando definición…</div>
        )}
        {view && view.status === "available" && (
          <div data-testid="definition-status" data-status={view.status}>
            <h2>Entidades de la definición</h2>
            {(view.definition?.entities ?? []).length === 0 ? (
              <p data-testid="definition-empty">
                La definición no tiene entidades.
              </p>
            ) : (
              <ul data-testid="definition-entity-list">
                {(view.definition?.entities ?? []).map((entity) => (
                  <li
                    key={entity.local_id}
                    data-testid={`definition-entity-${entity.local_id}`}
                  >
                    <span
                      data-testid={`definition-entity-name-${entity.local_id}`}
                    >
                      {entity.name}
                    </span>{" "}
                    <span
                      data-testid={`definition-entity-path-${entity.local_id}`}
                    >
                      ({entity.local_id} · {entity.local_path})
                    </span>
                    <span
                      data-testid={`definition-entity-components-${entity.local_id}`}
                    >
                      {" "}
                      —{" "}
                      {(entity.components ?? [])
                        .map((c) => c.type_id)
                        .join(", ") || "sin componentes"}
                    </span>
                  </li>
                ))}
              </ul>
            )}
            {instance &&
              (instance.component_overrides?.length ?? 0) +
                (instance.orphaned_component_overrides?.length ?? 0) >
                0 && (
                <div data-testid="definition-instance-overrides">
                  <h2>Overrides de la instancia</h2>
                  <ul>
                    {[
                      ...(instance.component_overrides ?? []),
                      ...(instance.orphaned_component_overrides ?? []),
                    ].map((patch, idx) => (
                      <li key={idx} data-testid={`definition-override-${idx}`}>
                        {patch.component_type_id}.{patch.field_path.join(".")} ={" "}
                        {JSON.stringify(patch.value)} ({patch.status})
                      </li>
                    ))}
                  </ul>
                </div>
              )}
          </div>
        )}
        {view && view.status !== "available" && (
          <div
            data-testid="definition-blocked"
            data-status={view.status}
            data-allowed-actions={view.allowed_actions.join(",")}
            role="alert"
          >
            <h2 data-testid="definition-blocked-title">
              {blockedTitle(view.status)}
            </h2>
            <p data-testid="definition-blocked-message">
              {blockedMessage(view)}
            </p>
            {view.reason && (
              <p data-testid="definition-blocked-reason">{view.reason}</p>
            )}
            <div
              data-testid="definition-allowed-actions"
              style={{
                display: "flex",
                gap: 8,
                flexWrap: "wrap",
                marginTop: 8,
              }}
            >
              {view.allowed_actions.includes("browse_resources") &&
                onBrowseResources && (
                  <button
                    type="button"
                    data-testid="definition-action-browse"
                    onClick={onBrowseResources}
                  >
                    Elegir otro recurso
                  </button>
                )}
              {view.allowed_actions.includes("remove_instance") &&
                instance &&
                onRemoveInstance && (
                  <button
                    type="button"
                    data-testid="definition-action-remove"
                    disabled={busy}
                    onClick={() => void handleRemove()}
                  >
                    Quitar instancia
                  </button>
                )}
              {view.allowed_actions.includes("reassign_asset") &&
                instance &&
                onReassign &&
                composableEntries.length > 0 && (
                  <>
                    <select
                      data-testid="definition-reassign-select"
                      aria-label="Reasignar recurso"
                      value={selectedReassignId}
                      onChange={(e) => setReassignAssetId(e.target.value)}
                      disabled={busy}
                    >
                      {composableEntries.map((entry) => (
                        <option key={entry.asset_id} value={entry.asset_id}>
                          {entry.logical_path} ({entry.role})
                        </option>
                      ))}
                    </select>
                    <button
                      type="button"
                      data-testid="definition-action-reassign"
                      disabled={busy || !selectedReassignId}
                      onClick={() => void handleReassign()}
                    >
                      Reasignar
                    </button>
                  </>
                )}
            </div>
          </div>
        )}
      </div>
    </div>
  );
}
