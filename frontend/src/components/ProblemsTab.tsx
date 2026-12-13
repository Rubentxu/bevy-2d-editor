import { useEffect, useMemo, useState } from "react";
import {
  getValidationIssues,
  type ValidationIssue,
} from "../services/validation-center";

const SEVERITIES: ValidationIssue["severity"][] = ["error", "warning", "info"];
const SEVERITY_LABELS: Record<ValidationIssue["severity"], string> = {
  error: "Errors",
  warning: "Warnings",
  info: "Info",
};
const SEVERITY_ICONS: Record<ValidationIssue["severity"], string> = {
  error: "⛔",
  warning: "⚠",
  info: "ℹ",
};

/** Parse a diagnostics bridge payload (JSON string or already-parsed). */
function parseDiagnosticList(raw: unknown): Record<string, unknown>[] {
  try {
    const parsed: unknown = typeof raw === "string" ? JSON.parse(raw) : raw;
    return Array.isArray(parsed)
      ? (parsed.filter((d) => typeof d === "object" && d !== null) as Record<
          string,
          unknown
        >[])
      : [];
  } catch {
    return [];
  }
}

async function fetchDiagnostics(
  name: string,
): Promise<Record<string, unknown>[] | null> {
  const bridgeFn = (window as unknown as Record<string, unknown>)[name];
  if (typeof bridgeFn !== "function") return null;
  try {
    const raw = await (bridgeFn as () => Promise<unknown> | unknown)();
    return parseDiagnosticList(raw);
  } catch {
    return null;
  }
}

/**
 * TASK-68: mirror the Sprite2D bridge diagnostics as Problems issues so
 * the magenta fallback, the unapplied material preset, and the degraded
 * texture profile are visible beyond the Inspector card. Applied texture
 * profiles are healthy state, not problems, and are skipped. Returns null
 * when a getter is unavailable so the caller keeps the last known list.
 */
async function fetchSpriteIssues(): Promise<ValidationIssue[] | null> {
  const [images, materials, textures] = await Promise.all([
    fetchDiagnostics("get_sprite_image_diagnostics"),
    fetchDiagnostics("get_sprite_material_diagnostics"),
    fetchDiagnostics("get_texture_profile_diagnostics"),
  ]);
  if (images === null || materials === null || textures === null) {
    return null;
  }
  const issues: ValidationIssue[] = [];
  for (const d of images) {
    const asset = String(d.asset ?? "");
    if (!asset) continue;
    issues.push({
      id: `sprite-image-${asset}`,
      severity: "error",
      category: "catalog",
      domain: "asset",
      code: "sprite_image_not_found",
      message: `Sprite image "${asset}" not found — showing magenta fallback. ${String(d.error ?? "")}`,
      affected_asset_id: asset,
      affected_component_type_id: "editor.Sprite2D",
      affected_field_path: "asset",
    });
  }
  for (const d of materials) {
    const entity = String(d.entity ?? "");
    const preset = String(d.preset ?? "");
    const entityId = entity.startsWith("entity ")
      ? entity.slice("entity ".length)
      : entity;
    issues.push({
      id: `sprite-material-${entity}-${preset}`,
      severity: "warning",
      category: "catalog",
      domain: "scene",
      code: "sprite_material_not_applied",
      message: `Material preset "${preset}" not applied: ${String(d.error ?? "")}`,
      affected_entity_id: entityId || undefined,
      affected_component_type_id: "editor.Sprite2D",
      affected_field_path: "material_preset",
    });
  }
  for (const d of textures) {
    if (d.applied === true) continue;
    const asset = String(d.asset ?? "");
    const profileName = String(d.profile ?? "");
    const reason = String(d.reason ?? "");
    if (!asset) continue;
    const detail =
      reason === "source_changed"
        ? "source changed since the profile was recorded — showing original with default sampling"
        : reason === "derived_missing"
          ? "derived asset missing — showing original with default sampling"
          : "showing original with default sampling";
    issues.push({
      id: `texture-profile-${asset}-${reason}`,
      severity: "warning",
      category: "catalog",
      domain: "asset",
      code: `texture_profile_${reason}`,
      message: `Texture profile ${profileName} not applied (${reason}): ${detail}.`,
      affected_asset_id: asset,
      affected_component_type_id: "editor.Sprite2D",
      affected_field_path: "asset",
    });
  }
  return issues;
}

export default function ProblemsTab() {
  const [baseIssues, setBaseIssues] = useState<ValidationIssue[]>([]);
  const [spriteIssues, setSpriteIssues] = useState<ValidationIssue[]>([]);
  const [loading, setLoading] = useState(true);

  useEffect(() => {
    let cancelled = false;
    void getValidationIssues()
      .then((nextIssues) => {
        if (!cancelled) setBaseIssues(nextIssues);
      })
      .catch((error) => {
        console.warn("[ProblemsTab] validation unavailable:", error);
      })
      .finally(() => {
        if (!cancelled) setLoading(false);
      });
    return () => {
      cancelled = true;
    };
  }, []);

  // TASK-68: keep the mirrored sprite diagnostics fresh so fixing the
  // cause clears them here too, without reopening the tab.
  useEffect(() => {
    let alive = true;
    const poll = async () => {
      const next = await fetchSpriteIssues();
      if (alive && next !== null) setSpriteIssues(next);
    };
    void poll();
    const id = window.setInterval(() => void poll(), 5000);
    return () => {
      alive = false;
      window.clearInterval(id);
    };
  }, []);

  const issues = useMemo(() => {
    const byId = new Map<string, ValidationIssue>();
    for (const issue of [...baseIssues, ...spriteIssues]) {
      byId.set(issue.id, issue);
    }
    return [...byId.values()];
  }, [baseIssues, spriteIssues]);

  const grouped = useMemo(
    () =>
      SEVERITIES.map((severity) => ({
        severity,
        issues: issues.filter((issue) => issue.severity === severity),
      })),
    [issues],
  );

  return (
    <section className="problems-tab" data-testid="bottom-tabpanel-problems">
      {loading ? (
        <p className="bottom-dock-empty">Loading validation issues…</p>
      ) : issues.length === 0 ? (
        <p className="bottom-dock-empty">No problems found.</p>
      ) : (
        grouped.map(({ severity, issues: severityIssues }) =>
          severityIssues.length > 0 ? (
            <section className="problems-group" key={severity}>
              <h3>
                {SEVERITY_ICONS[severity]} {SEVERITY_LABELS[severity]}
                <span className="bottom-dock-badge">
                  {severityIssues.length}
                </span>
              </h3>
              <ul>
                {severityIssues.map((issue) => (
                  <li key={issue.id}>
                    <code>{issue.code}</code>
                    <span>{issue.message}</span>
                  </li>
                ))}
              </ul>
            </section>
          ) : null,
        )
      )}
    </section>
  );
}
