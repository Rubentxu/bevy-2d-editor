/**
 * LocalizationHudPanel (TASK-777) — dedicated full-window HUD
 * localization review over the shared StudioWindow route.
 *
 * Presentation only: every catalog decision runs in Rust through the
 * `localization_hud_*` bridge (`LocalizationService`): the key tree,
 * search, parallel-locale resolve comparisons with fallback
 * provenance, placeholder-gap issues, pseudolocalized HUD layout
 * (an estimate — see below), revision-guarded translation writes and
 * batch import/export. React captures intent (search text, selected
 * key/HUD screen, compared locales, interpolation params, edits) and
 * persists only that view state, so Volver + reopen restores the same
 * key and HUD screen (AC1).
 *
 * Measurement honesty (AC1): the Rust layout numbers are the model's
 * declared heuristic and are labelled "Estimación" everywhere. The
 * canvas `measureText` width beside them is computed with the real
 * loaded font and labelled "Medida real (canvas)". The two are shown
 * side by side and never conflated into a single number.
 */

import {
  useCallback,
  useEffect,
  useMemo,
  useState,
  type CSSProperties,
} from "react";
import { getBridgeFn } from "../services/EditorGateway";

interface HudLayoutView {
  lines: number;
  max_line_width: number;
  needed_height: number;
  overflow: boolean;
  measurement_kind: string;
}

interface PseudoPreviewView {
  text: string;
  pseudo_text: string;
  normal: HudLayoutView;
  pseudo: HudLayoutView;
  measurement_kind: string;
}

interface LocaleComparison {
  key: string;
  locale: string;
  ok: boolean;
  text: string | null;
  source: string | null;
  resolved_locale: string | null;
  plural_category: string | null;
  missing_variable: string | null;
  missing_count: boolean;
  error_code: string | null;
  error: string | null;
}

interface PlaceholderIssueView {
  key: string;
  locale: string;
  kind: string;
  names: string[];
}

interface WindowKeyRow {
  key: string;
  tree_path: string[];
  usage: string;
  locales_present: string[];
  texts: Record<string, string[]>;
  placeholders: Record<string, string[]>;
  issues: PlaceholderIssueView[];
}

interface LocalePseudoPreview {
  locale: string;
  ok: boolean;
  preview: PseudoPreviewView | null;
  missing_variable: string | null;
  error: string | null;
}

interface LocalizationWindowView {
  scope: string;
  default_locale: string;
  revision: number;
  locales: string[];
  locales_in_use: string[];
  keys: WindowKeyRow[];
  selected: {
    key: string;
    usage: string;
    comparisons: LocaleComparison[];
    issues: PlaceholderIssueView[];
    pseudo_previews: LocalePseudoPreview[];
  } | null;
}

interface BridgeResult {
  ok: boolean;
  error?: string | { code?: string; message?: string };
  view?: LocalizationWindowView;
  text?: string;
  revision?: number;
  outcome?: { touched: number; changed: boolean; revision: number };
}

const VIEW_STORAGE_KEY = "task777-localization-hud-view";

/** Seeded HUD screens of the Rust review catalog, in review order. */
const HUD_SCREENS: Array<{ id: string; label: string; key: string }> = [
  { id: "score", label: "Puntuación", key: "hud.score" },
  { id: "inventory", label: "Inventario", key: "hud.items" },
  { id: "lives", label: "Vidas", key: "hud.lives" },
  { id: "welcome", label: "Bienvenida", key: "hud.welcome" },
];

const PARAM_DEFAULTS: Record<string, string> = {
  score: "1200",
  count: "5",
  lives: "3",
  player: "Ada",
};

const FALLBACK_LABELS: Record<string, string> = {
  exact: "exacto",
  base_language: "base",
  default_locale: "por defecto",
  key: "clave",
};

function errorMessage(error: BridgeResult["error"]): string {
  if (typeof error === "string") return error;
  if (error && typeof error === "object") {
    return error.message ?? error.code ?? "localization bridge error";
  }
  return "localization bridge error";
}

function parseResult(raw: unknown): BridgeResult {
  if (typeof raw !== "string")
    return { ok: false, error: "unparsable bridge result" };
  try {
    const parsed = JSON.parse(raw) as BridgeResult;
    if (parsed && typeof parsed === "object") return parsed;
  } catch {
    // fall through to the typed error below
  }
  return { ok: false, error: "unparsable bridge result" };
}

function bridgeCall(name: string, ...args: unknown[]): BridgeResult {
  const fn = getBridgeFn(name);
  if (typeof fn !== "function") {
    return { ok: false, error: `localization bridge unavailable (${name})` };
  }
  try {
    return parseResult(fn(...args));
  } catch (e) {
    return { ok: false, error: e instanceof Error ? e.message : String(e) };
  }
}

interface PersistedView {
  selectedKey: string;
  screenId: string;
  localeA: string;
  localeB: string;
  showPseudo: boolean;
}

function loadPersistedView(): PersistedView {
  const fallback: PersistedView = {
    selectedKey: "hud.items",
    screenId: "inventory",
    localeA: "en",
    localeB: "es",
    showPseudo: true,
  };
  try {
    const raw = sessionStorage.getItem(VIEW_STORAGE_KEY);
    if (!raw) return fallback;
    const parsed = JSON.parse(raw) as Partial<PersistedView>;
    return {
      selectedKey: parsed.selectedKey ?? fallback.selectedKey,
      screenId: parsed.screenId ?? fallback.screenId,
      localeA: parsed.localeA ?? fallback.localeA,
      localeB: parsed.localeB ?? fallback.localeB,
      showPseudo: parsed.showPseudo ?? fallback.showPseudo,
    };
  } catch {
    return fallback;
  }
}

/** Real font measurement (canvas), labelled as such — never merged
 * with the Rust estimate numbers. Returns null outside a browser. */
function measureReal(text: string): number | null {
  if (typeof document === "undefined") return null;
  const canvas = document.createElement("canvas");
  const ctx = canvas.getContext("2d");
  if (!ctx) return null;
  ctx.font = "16px Inter, sans-serif";
  return ctx.measureText(text).width;
}

const panelStyle: CSSProperties = {
  flex: 1,
  minWidth: 0,
  minHeight: 0,
  display: "flex",
  gap: 12,
  padding: 12,
  overflow: "auto",
};
const columnStyle: CSSProperties = {
  display: "flex",
  flexDirection: "column",
  gap: 8,
  minWidth: 0,
};
const cardStyle: CSSProperties = {
  border: "1px solid var(--color-border, #444)",
  borderRadius: 6,
  padding: 10,
  display: "flex",
  flexDirection: "column",
  gap: 6,
  minWidth: 0,
};

export default function LocalizationHudPanel() {
  const [persisted] = useState<PersistedView>(loadPersistedView);
  const [selectedKey, setSelectedKey] = useState(persisted.selectedKey);
  const [screenId, setScreenId] = useState(persisted.screenId);
  const [localeA, setLocaleA] = useState(persisted.localeA);
  const [localeB, setLocaleB] = useState(persisted.localeB);
  const [showPseudo, setShowPseudo] = useState(persisted.showPseudo);
  const [search, setSearch] = useState("");
  const [params, setParams] = useState<Record<string, string>>({
    ...PARAM_DEFAULTS,
  });
  const [view, setView] = useState<LocalizationWindowView | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [status, setStatus] = useState<string | null>(null);
  const [drafts, setDrafts] = useState<Record<string, string>>({});
  const [batchText, setBatchText] = useState("");
  const [refreshTick, setRefreshTick] = useState(0);

  // Volver unmounts this panel (StudioWindow route); the view state
  // survives in sessionStorage so reopening restores key + screen.
  useEffect(() => {
    try {
      sessionStorage.setItem(
        VIEW_STORAGE_KEY,
        JSON.stringify({ selectedKey, screenId, localeA, localeB, showPseudo }),
      );
    } catch {
      // storage unavailable: the window still works, just unpersisted
    }
  }, [selectedKey, screenId, localeA, localeB, showPseudo]);

  const refetch = useCallback(() => setRefreshTick((t) => t + 1), []);

  useEffect(() => {
    // A blanked param field means "no value supplied" (the review
    // gesture that exposes a lost variable), so empty strings are
    // omitted instead of interpolating an empty value.
    const sentParams = Object.fromEntries(
      Object.entries(params).filter(([, value]) => value !== ""),
    );
    const res = bridgeCall(
      "localization_hud_get",
      search,
      localeA,
      localeB,
      selectedKey,
      sentParams.count ?? "",
      JSON.stringify(sentParams),
    );
    if (res.ok && res.view) {
      setView(res.view);
      setError(null);
    } else {
      setError(errorMessage(res.error));
    }
  }, [search, localeA, localeB, selectedKey, params, refreshTick]);

  const selectedRow = useMemo(
    () => view?.keys.find((r) => r.key === selectedKey) ?? null,
    [view, selectedKey],
  );
  const selected = view?.selected ?? null;

  // Seed each locale's edit draft from the stored simple text when the
  // selected key changes (plural locales stay read-only, see below).
  useEffect(() => {
    if (!selectedRow) return;
    setDrafts((prev) => {
      const next = { ...prev };
      for (const locale of Object.keys(selectedRow.texts)) {
        const texts = selectedRow.texts[locale] ?? [];
        const draftKey = `${selectedRow.key}:${locale}`;
        if (texts.length === 1 && next[draftKey] === undefined) {
          next[draftKey] = texts[0];
        }
      }
      return next;
    });
  }, [selectedRow]);

  const placeholderNames = useMemo(() => {
    const names = new Set<string>();
    if (selectedRow) {
      for (const list of Object.values(selectedRow.placeholders)) {
        for (const name of list) names.add(name);
      }
    }
    return [...names].sort();
  }, [selectedRow]);

  const groups = useMemo(() => {
    const byGroup = new Map<string, WindowKeyRow[]>();
    for (const row of view?.keys ?? []) {
      const group = row.tree_path[0] ?? row.key;
      const list = byGroup.get(group) ?? [];
      list.push(row);
      byGroup.set(group, list);
    }
    return [...byGroup.entries()];
  }, [view]);

  const selectKey = (key: string) => {
    setSelectedKey(key);
    const screen = HUD_SCREENS.find((s) => s.key === key);
    if (screen) setScreenId(screen.id);
  };

  const selectScreen = (id: string) => {
    setScreenId(id);
    const screen = HUD_SCREENS.find((s) => s.id === id);
    if (screen) setSelectedKey(screen.key);
  };

  const applyEdit = (locale: string) => {
    if (!view) return;
    const draftKey = `${selectedKey}:${locale}`;
    const res = bridgeCall(
      "localization_hud_set_translation",
      selectedKey,
      locale,
      drafts[draftKey] ?? "",
      view.revision,
    );
    if (res.ok) {
      setStatus(
        `Traducción aplicada para ${selectedKey} (${locale}). Revisión ${res.revision}.`,
      );
      setError(null);
      refetch();
    } else {
      setError(
        `${errorMessage(res.error)} — la traducción guardada no se ha sobrescrito (revisión actual ${res.revision ?? view.revision}).`,
      );
    }
  };

  const exportBatch = (locale: string) => {
    const res = bridgeCall("localization_hud_export", locale, "po");
    if (res.ok && typeof res.text === "string") {
      setBatchText(res.text);
      setStatus(
        `Lote ${locale} (PO) exportado en la revisión ${res.revision}.`,
      );
      setError(null);
    } else {
      setError(errorMessage(res.error));
    }
  };

  const importBatch = () => {
    if (!view) return;
    const res = bridgeCall(
      "localization_hud_import",
      batchText,
      "po",
      view.revision,
    );
    if (res.ok && res.outcome) {
      setStatus(
        res.outcome.changed
          ? `Lote importado: contenido actualizado (revisión ${res.outcome.revision}).`
          : `Reimportación sin cambios: contenido conservado (revisión ${res.outcome.revision}).`,
      );
      setError(null);
      refetch();
    } else {
      setError(
        `${errorMessage(res.error)} — el lote no se ha aplicado; el contenido guardado queda intacto.`,
      );
    }
  };

  const localeOptions = ["en", "es", "es-MX"];

  return (
    <div data-testid="localization-hud-panel" style={panelStyle}>
      {/* ── Left: HUD screen, search and key tree ─────────────────── */}
      <div style={{ ...columnStyle, width: 280, flexShrink: 0 }}>
        <label style={{ display: "flex", flexDirection: "column", gap: 2 }}>
          Pantalla HUD
          <select
            data-testid="loc-screen-select"
            value={screenId}
            onChange={(e) => selectScreen(e.target.value)}
          >
            {HUD_SCREENS.map((s) => (
              <option key={s.id} value={s.id}>
                {s.label} ({s.key})
              </option>
            ))}
          </select>
        </label>
        <label style={{ display: "flex", flexDirection: "column", gap: 2 }}>
          Buscar clave o texto
          <input
            data-testid="loc-search"
            type="search"
            value={search}
            placeholder="hud. / puntuación…"
            onChange={(e) => setSearch(e.target.value)}
          />
        </label>
        <div data-testid="loc-key-tree" style={cardStyle}>
          {groups.length === 0 && (
            <span data-testid="loc-key-tree-empty">
              Sin claves para la búsqueda.
            </span>
          )}
          {groups.map(([group, rows]) => (
            <div
              key={group}
              style={{ display: "flex", flexDirection: "column", gap: 2 }}
            >
              <strong>{group}</strong>
              {rows.map((row) => (
                <button
                  key={row.key}
                  type="button"
                  data-testid={`loc-key-${row.key}`}
                  aria-current={row.key === selectedKey ? "true" : undefined}
                  onClick={() => selectKey(row.key)}
                  style={{
                    textAlign: "left",
                    fontWeight: row.key === selectedKey ? 700 : 400,
                  }}
                >
                  {row.tree_path.join(" › ")}
                  {row.issues.length > 0 ? " · revisa variables" : ""}
                </button>
              ))}
            </div>
          ))}
        </div>
        {view && (
          <span
            data-testid="loc-revision"
            style={{ fontSize: 12, opacity: 0.85 }}
          >
            Catálogo {view.scope} · revisión {view.revision} · idiomas:{" "}
            {view.locales_in_use.join(", ")}
          </span>
        )}
      </div>

      {/* ── Middle: selected key in parallel languages ────────────── */}
      <div style={{ ...columnStyle, flex: 1, minWidth: 320 }}>
        <div style={{ display: "flex", gap: 8, alignItems: "end" }}>
          <label style={{ display: "flex", flexDirection: "column", gap: 2 }}>
            Idioma A
            <select
              data-testid="loc-locale-a"
              value={localeA}
              onChange={(e) => setLocaleA(e.target.value)}
            >
              {localeOptions.map((l) => (
                <option key={l} value={l}>
                  {l}
                </option>
              ))}
            </select>
          </label>
          <label style={{ display: "flex", flexDirection: "column", gap: 2 }}>
            Idioma B
            <select
              data-testid="loc-locale-b"
              value={localeB}
              onChange={(e) => setLocaleB(e.target.value)}
            >
              {localeOptions.map((l) => (
                <option key={l} value={l}>
                  {l}
                </option>
              ))}
            </select>
          </label>
          <label style={{ display: "flex", gap: 4, alignItems: "center" }}>
            <input
              data-testid="loc-show-pseudo"
              type="checkbox"
              checked={showPseudo}
              onChange={(e) => setShowPseudo(e.target.checked)}
            />
            Vista pseudo-localizada
          </label>
        </div>

        <div data-testid="loc-selected" style={cardStyle}>
          <strong data-testid="loc-selected-key">
            {selected?.key ?? selectedKey}
          </strong>
          {selected?.usage && <span>{selected.usage}</span>}
          {selected &&
            selected.comparisons.map((c) => (
              <div
                key={c.locale}
                data-testid={`loc-compare-${c.locale}`}
                style={cardStyle}
              >
                <span>
                  <strong>{c.locale}</strong>
                  {c.source
                    ? ` · fuente: ${FALLBACK_LABELS[c.source] ?? c.source}${
                        c.resolved_locale && c.resolved_locale !== c.locale
                          ? ` (${c.resolved_locale})`
                          : ""
                      }`
                    : ""}
                  {c.plural_category ? ` · plural: ${c.plural_category}` : ""}
                </span>
                {c.ok ? (
                  <span data-testid={`loc-compare-text-${c.locale}`}>
                    {c.text}
                  </span>
                ) : (
                  <span
                    data-testid={`loc-compare-error-${c.locale}`}
                    role="alert"
                  >
                    {c.error}
                  </span>
                )}
                {selectedRow &&
                  (selectedRow.texts[c.locale]?.length ?? 0) === 1 && (
                    <label
                      style={{
                        display: "flex",
                        flexDirection: "column",
                        gap: 2,
                      }}
                    >
                      Editar ({c.locale})
                      <input
                        data-testid={`loc-edit-${c.locale}`}
                        type="text"
                        value={drafts[`${selectedKey}:${c.locale}`] ?? ""}
                        onChange={(e) =>
                          setDrafts((prev) => ({
                            ...prev,
                            [`${selectedKey}:${c.locale}`]: e.target.value,
                          }))
                        }
                      />
                    </label>
                  )}
                {selectedRow &&
                  (selectedRow.texts[c.locale]?.length ?? 0) > 1 && (
                    <span>Mensaje plural: se edita vía lote PO/XLIFF.</span>
                  )}
                {selectedRow &&
                  (selectedRow.texts[c.locale]?.length ?? 0) === 1 && (
                    <button
                      type="button"
                      data-testid={`loc-apply-${c.locale}`}
                      onClick={() => applyEdit(c.locale)}
                    >
                      Aplicar traducción ({c.locale})
                    </button>
                  )}
              </div>
            ))}
          {selected && selected.issues.length > 0 && (
            <div
              data-testid="loc-issues"
              role="alert"
              style={{ display: "flex", flexDirection: "column", gap: 2 }}
            >
              {selected.issues.map((issue, i) => (
                <span key={`${issue.key}-${issue.locale}-${issue.kind}-${i}`}>
                  Variable perdida: {issue.key} · {issue.locale} · {issue.kind}{" "}
                  · {issue.names.map((n) => `{${n}}`).join(", ")}
                </span>
              ))}
            </div>
          )}
        </div>

        {placeholderNames.length > 0 && (
          <div style={{ ...cardStyle, flexDirection: "row", flexWrap: "wrap" }}>
            {placeholderNames.map((name) => (
              <label
                key={name}
                style={{ display: "flex", flexDirection: "column", gap: 2 }}
              >
                {`{${name}}`}
                <input
                  data-testid={`loc-param-${name}`}
                  type="text"
                  value={params[name] ?? ""}
                  onChange={(e) =>
                    setParams((prev) => ({ ...prev, [name]: e.target.value }))
                  }
                />
              </label>
            ))}
          </div>
        )}

        <div style={cardStyle}>
          <strong>Lote PO (importar / exportar)</strong>
          <textarea
            data-testid="loc-batch-text"
            value={batchText}
            onChange={(e) => setBatchText(e.target.value)}
            rows={6}
            style={{ width: "100%" }}
          />
          <div style={{ display: "flex", gap: 8 }}>
            <button
              type="button"
              data-testid="loc-export-batch"
              onClick={() => exportBatch(localeB)}
            >
              Exportar {localeB} (PO)
            </button>
            <button
              type="button"
              data-testid="loc-import-batch"
              onClick={importBatch}
            >
              Reimportar lote (PO)
            </button>
          </div>
        </div>
      </div>

      {/* ── Right: pseudolocalized HUD preview + measurements ─────── */}
      <div style={{ ...columnStyle, width: 300, flexShrink: 0 }}>
        {showPseudo &&
          selected &&
          selected.pseudo_previews.map((entry) => {
            const preview = entry.preview;
            const realWidth = preview ? measureReal(preview.pseudo_text) : null;
            return (
              <div
                key={entry.locale}
                data-testid={`loc-pseudo-${entry.locale}`}
                style={cardStyle}
              >
                <strong>HUD pseudo-localizado · {entry.locale}</strong>
                {preview ? (
                  <>
                    <div
                      data-testid={`loc-pseudo-text-${entry.locale}`}
                      style={{
                        width: 220,
                        minHeight: 40,
                        border: "1px dashed var(--color-border, #666)",
                        padding: 4,
                        overflow: "hidden",
                      }}
                    >
                      {preview.pseudo_text}
                    </div>
                    <span data-testid={`loc-pseudo-overflow-${entry.locale}`}>
                      Estimación Rust (heurística, no medida real):{" "}
                      {preview.pseudo.overflow ? "desborda" : "cabe"} ·{" "}
                      {preview.pseudo.lines} líneas · ancho máx.{" "}
                      {preview.pseudo.max_line_width.toFixed(1)} ·{" "}
                      {preview.pseudo.measurement_kind}
                    </span>
                    <span data-testid={`loc-real-measure-${entry.locale}`}>
                      Medida real (canvas, fuente cargada):{" "}
                      {realWidth === null
                        ? "no disponible"
                        : `${realWidth.toFixed(1)} px`}
                    </span>
                    <span>
                      Texto real: {preview.text} (
                      {preview.normal.overflow ? "desborda" : "cabe"},
                      estimación)
                    </span>
                  </>
                ) : (
                  <span role="alert">
                    Sin vista pseudo para {selected.key} ({entry.locale}):{" "}
                    {entry.error}
                  </span>
                )}
              </div>
            );
          })}
        {!showPseudo && (
          <span data-testid="loc-pseudo-hidden">
            Vista pseudo-localizada desactivada.
          </span>
        )}
      </div>

      {error && (
        <span
          data-testid="loc-error"
          role="alert"
          style={{ position: "fixed", left: 12, bottom: 12, maxWidth: 520 }}
        >
          {error}
        </span>
      )}
      {status && !error && (
        <span
          data-testid="loc-status"
          style={{ position: "fixed", left: 12, bottom: 12, maxWidth: 520 }}
        >
          {status}
        </span>
      )}
    </div>
  );
}
