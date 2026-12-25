import { callBridge } from "./bridge-call";
/**
 * Code-export service — wraps the `export_code` WASM binding.
 *
 * The binding returns a JSON string (`{ source, warnings }`); this service
 * is the single conversion point that parses it into the typed
 * {@link ExportResult} the modal consumes. (Previously the binding used
 * `serde_wasm_bindgen::to_value`, which arrives in JS as a `Map` with no
 * `.source` property, so the modal always rendered an empty textarea —
 * TASK-76.)
 */

export interface ExportWarning {
  entity_stable_id: string | null;
  component_type_id: string | null;
  message: string;
}

export interface ExportResult {
  source: string;
  warnings: ExportWarning[];
}

function normalizeWarning(raw: unknown): ExportWarning {
  const w = (raw ?? {}) as Partial<ExportWarning>;
  return {
    entity_stable_id: w.entity_stable_id ?? null,
    component_type_id: w.component_type_id ?? null,
    message:
      typeof w.message === "string" ? w.message : String(w.message ?? ""),
  };
}

export async function exportToRust(sceneJson: string): Promise<ExportResult> {
  const raw = await callBridge("export_code", sceneJson);
  const parsed: ExportResult =
    typeof raw === "string"
      ? (JSON.parse(raw) as ExportResult)
      : (raw as unknown as ExportResult);
  if (typeof parsed?.source !== "string") {
    throw new Error(
      "export_code returned an unexpected shape (missing source)",
    );
  }
  return {
    source: parsed.source,
    warnings: Array.isArray(parsed.warnings)
      ? parsed.warnings.map(normalizeWarning)
      : [],
  };
}
