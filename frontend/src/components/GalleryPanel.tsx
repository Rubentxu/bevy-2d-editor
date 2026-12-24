/**
 * GalleryPanel — TASK-373 visual consumption of the composition
 * gallery read lane (TASK-370 bridge over the pure gallery core).
 *
 * Lists the real shipped entries from `listGallery` (manifests
 * fetched by the gateway from `/gallery/...`, resolved in WASM
 * against their source packages) and, on selection, renders the
 * `describeGallery` verdict plus the `previewGallery` probe
 * against the live project store. Every bridge honesty note is
 * rendered verbatim per row (entry notes and preview notes are
 * never dropped or merged away): on the browser lane the full
 * `SceneDocument` validation, the `test_ref` existence probe
 * and the preview-artifact probes are NOT_RUN and say so.
 *
 * Instantiate is NOT offered: it needs a typed ChangeSet op
 * (editor-model + processor + inverse) that does not exist yet,
 * so the panel declares that limit in one honest line instead
 * of a button that promises what it cannot do.
 *
 * Failure honesty mirrors ProblemsTab/PlaygroundPanel: a failed
 * manifest fetch is a visible error with its cause (raw detail
 * in a collapsed expander) plus a retry — never a fake empty
 * listing. The empty state shows only after a successful load
 * that genuinely returned zero entries.
 */

import { useCallback, useEffect, useRef, useState } from "react";
import {
  getEditorGateway,
  type GalleryEntry,
  type GalleryKindName,
  type GalleryPreview,
  type GallerySummary,
} from "../services/EditorGateway";

const KIND_LABELS: Record<GalleryKindName, string> = {
  kit: "Kit",
  generator: "Generator",
  example_scene: "Example scene",
};

interface PanelError {
  message: string;
  detail: string | null;
}

function humanizeGalleryError(raw: string): PanelError {
  const detail = raw.trim() ? raw : null;
  const text = raw.toLowerCase();
  let message: string;
  if (/export not available|scene_gallery.*not available/.test(text)) {
    message =
      "The gallery bridge isn't available in this build yet. Rebuild the WASM package (npm run build:wasm in frontend/), reload the page, then try again.";
  } else if (
    /gallery (index|manifest) fetch failed|failed to fetch|networkerror|load failed/.test(
      text,
    )
  ) {
    message =
      "Couldn't load the gallery manifests from the dev server. Check that /gallery/index.json is being served, then try again.";
  } else if (/not found/.test(text)) {
    message =
      "That gallery entry wasn't found. The available entries are named in the technical details.";
  } else if (/invalid/.test(text)) {
    message =
      "The gallery data sent to the editor core wasn't valid. See the technical details, then try again.";
  } else {
    message =
      "The gallery couldn't be loaded. Try again; if it keeps failing, reload the page.";
  }
  return { message, detail };
}

function rawText(error: unknown): string {
  if (typeof error === "string") return error;
  try {
    return JSON.stringify(error) ?? String(error);
  } catch {
    return String(error);
  }
}

function parseSeed(text: string): number | undefined {
  const n = Number(text.trim());
  return Number.isInteger(n) && n >= 0 ? n : undefined;
}

/** Bridge honesty notes, verbatim and in order, inside a
 * collapsible expander that starts open so the limits are read,
 * not hidden. */
function NotesList({
  title,
  notes,
  testId,
}: {
  title: string;
  notes: string[];
  testId: string;
}) {
  if (notes.length === 0) return null;
  return (
    <details className="gallery-notes" data-testid={testId} open>
      <summary>
        {title} ({notes.length})
      </summary>
      <ul>
        {notes.map((note, i) => (
          <li key={i}>{note}</li>
        ))}
      </ul>
    </details>
  );
}

function ErrorBox({
  error,
  testId,
  detailTestId,
  retryTestId,
  onRetry,
  retrying,
}: {
  error: PanelError;
  testId: string;
  detailTestId: string;
  retryTestId: string;
  onRetry: () => void;
  retrying: boolean;
}) {
  return (
    <div className="gallery-error" role="alert" data-testid={testId}>
      <p>{error.message}</p>
      {error.detail && (
        <details data-testid={detailTestId}>
          <summary>Technical details for diagnostics</summary>
          <pre>{error.detail}</pre>
        </details>
      )}
      <button
        type="button"
        data-testid={retryTestId}
        disabled={retrying}
        onClick={onRetry}
      >
        {retrying ? "Retrying…" : "Retry"}
      </button>
    </div>
  );
}

interface Props {
  /** TASK-341-style live badge source: the loaded entry total. */
  onEntriesLoaded?: (total: number) => void;
}

type ListPhase = "loading" | "ready" | "error";
type DetailPhase = "idle" | "loading" | "ready" | "error";
type PreviewPhase = "idle" | "loading" | "ready" | "error";

export default function GalleryPanel({ onEntriesLoaded }: Props) {
  const [listPhase, setListPhase] = useState<ListPhase>("loading");
  const [entries, setEntries] = useState<GallerySummary[]>([]);
  const [listNotes, setListNotes] = useState<string[]>([]);
  const [listError, setListError] = useState<PanelError | null>(null);
  const [retryingList, setRetryingList] = useState(false);

  const [selectedId, setSelectedId] = useState<string | null>(null);
  const [detail, setDetail] = useState<GalleryEntry | null>(null);
  const [detailPhase, setDetailPhase] = useState<DetailPhase>("idle");
  const [detailError, setDetailError] = useState<PanelError | null>(null);
  const [preview, setPreview] = useState<GalleryPreview | null>(null);
  const [previewPhase, setPreviewPhase] = useState<PreviewPhase>("idle");
  const [previewError, setPreviewError] = useState<PanelError | null>(null);
  const [seedText, setSeedText] = useState("42");

  const selectSeqRef = useRef(0);
  const previewSeqRef = useRef(0);
  const seedTextRef = useRef(seedText);
  useEffect(() => {
    seedTextRef.current = seedText;
  }, [seedText]);

  const loadList = useCallback(async () => {
    setListPhase("loading");
    setListError(null);
    try {
      const result = await getEditorGateway().listGallery();
      if (result.ok) {
        setEntries(result.value.entries);
        setListNotes(result.value.notes);
        setListPhase("ready");
        onEntriesLoaded?.(result.value.total);
      } else {
        setListPhase("error");
        setListError(humanizeGalleryError(result.error));
        onEntriesLoaded?.(0);
      }
    } catch (e) {
      setListPhase("error");
      setListError(humanizeGalleryError(rawText(e)));
      onEntriesLoaded?.(0);
    }
  }, [onEntriesLoaded]);

  useEffect(() => {
    void loadList();
  }, [loadList]);

  const retryList = useCallback(async () => {
    setRetryingList(true);
    try {
      await loadList();
    } finally {
      setRetryingList(false);
    }
  }, [loadList]);

  const previewRequestFor = useCallback((kind: GalleryKindName) => {
    return kind === "generator" ? { seed: parseSeed(seedTextRef.current) } : {};
  }, []);

  const runPreview = useCallback(
    async (id: string, kind: GalleryKindName, seq: number) => {
      setPreviewPhase("loading");
      setPreviewError(null);
      try {
        const result = await getEditorGateway().previewGallery(
          id,
          previewRequestFor(kind),
        );
        if (seq !== previewSeqRef.current) return;
        if (result.ok) {
          setPreview(result.value);
          setPreviewPhase("ready");
        } else {
          setPreview(null);
          setPreviewPhase("error");
          setPreviewError(humanizeGalleryError(result.error));
        }
      } catch (e) {
        if (seq !== previewSeqRef.current) return;
        setPreview(null);
        setPreviewPhase("error");
        setPreviewError(humanizeGalleryError(rawText(e)));
      }
    },
    [previewRequestFor],
  );

  const selectEntry = useCallback(
    async (summary: GallerySummary) => {
      const seq = ++selectSeqRef.current;
      ++previewSeqRef.current;
      setSelectedId(summary.id);
      setDetail(null);
      setDetailError(null);
      setPreview(null);
      setPreviewError(null);
      setDetailPhase("loading");
      setPreviewPhase("idle");
      try {
        const result = await getEditorGateway().describeGallery(summary.id);
        if (seq !== selectSeqRef.current) return;
        if (result.ok) {
          setDetail(result.value);
          setDetailPhase("ready");
        } else {
          setDetailPhase("error");
          setDetailError(humanizeGalleryError(result.error));
        }
      } catch (e) {
        if (seq !== selectSeqRef.current) return;
        setDetailPhase("error");
        setDetailError(humanizeGalleryError(rawText(e)));
      }
      const previewSeq = previewSeqRef.current;
      void runPreview(summary.id, summary.kind, previewSeq);
    },
    [runPreview],
  );

  const repreview = useCallback(() => {
    if (!selectedId || !detail) return;
    const seq = ++previewSeqRef.current;
    void runPreview(selectedId, detail.manifest.kind, seq);
  }, [selectedId, detail, runPreview]);

  const retryDetail = useCallback(() => {
    const summary = entries.find((e) => e.id === selectedId);
    if (summary) void selectEntry(summary);
  }, [entries, selectedId, selectEntry]);

  const manifest = detail?.manifest ?? null;
  const isGenerator = manifest?.kind === "generator";
  const schema = detail
    ? (detail.source_parameters_schema ?? detail.manifest.parameters_schema)
    : null;

  return (
    <section
      className="gallery-panel"
      data-testid="gallery-panel"
      aria-label="Composition gallery"
    >
      <header className="gallery-header">
        <div>
          <h2>Gallery</h2>
          <p className="gallery-subtitle">
            Shipped compositions discovered from the /gallery manifests and
            verified against their source packages by the editor core.
          </p>
        </div>
        <button
          type="button"
          data-testid="gallery-refresh"
          disabled={listPhase === "loading"}
          onClick={() => void retryList()}
        >
          Refresh
        </button>
      </header>

      <p
        className="gallery-instantiate-note"
        data-testid="gallery-instantiate-note"
      >
        Instantiate from the gallery arrives with the ChangeSet op; for now,
        browse and preview.
      </p>

      {listPhase === "loading" && (
        <p className="gallery-loading" data-testid="gallery-loading">
          Loading gallery…
        </p>
      )}

      {listPhase === "error" && listError && (
        <ErrorBox
          error={listError}
          testId="gallery-error"
          detailTestId="gallery-error-detail"
          retryTestId="gallery-retry"
          onRetry={() => void retryList()}
          retrying={retryingList}
        />
      )}

      {listPhase === "ready" && (
        <div className="gallery-body">
          <div className="gallery-list-col">
            {entries.length === 0 ? (
              <p className="gallery-empty" data-testid="gallery-empty">
                No gallery entries found.
              </p>
            ) : (
              <ul className="gallery-list" data-testid="gallery-list">
                {entries.map((entry) => (
                  <li key={entry.id}>
                    <button
                      type="button"
                      className={`gallery-entry${selectedId === entry.id ? " selected" : ""}`}
                      data-testid={`gallery-entry-${entry.id}`}
                      data-entry-id={entry.id}
                      aria-pressed={selectedId === entry.id}
                      onClick={() => void selectEntry(entry)}
                    >
                      <span className="gallery-entry-title">{entry.title}</span>
                      <span className="gallery-entry-id">{entry.id}</span>
                      <span className="gallery-entry-meta">
                        {KIND_LABELS[entry.kind]} · v{entry.version}
                        {entry.license ? ` · ${entry.license}` : ""}
                      </span>
                      <span
                        className={
                          entry.resolves
                            ? "gallery-resolves"
                            : "gallery-not-resolves"
                        }
                      >
                        {entry.resolves ? "Resolves" : "Does not resolve"}
                      </span>
                    </button>
                  </li>
                ))}
              </ul>
            )}
            <NotesList
              title="Listing notes"
              notes={listNotes}
              testId="gallery-list-notes"
            />
          </div>

          <div className="gallery-detail-col">
            {detailPhase === "idle" && (
              <p className="gallery-hint" data-testid="gallery-detail-hint">
                Choose an entry to see its preview.
              </p>
            )}

            {detailPhase === "loading" && (
              <p data-testid="gallery-detail-loading">Loading entry…</p>
            )}

            {detailPhase === "error" && detailError && (
              <ErrorBox
                error={detailError}
                testId="gallery-detail-error"
                detailTestId="gallery-detail-error-detail"
                retryTestId="gallery-detail-retry"
                onRetry={retryDetail}
                retrying={false}
              />
            )}

            {detailPhase === "ready" && detail && manifest && (
              <article className="gallery-detail" data-testid="gallery-detail">
                <h3 data-testid="gallery-detail-title">{manifest.title}</h3>
                <p
                  className="gallery-detail-id"
                  data-testid="gallery-detail-id"
                >
                  {manifest.id}
                </p>
                <p
                  className="gallery-detail-meta"
                  data-testid="gallery-detail-meta"
                >
                  {KIND_LABELS[manifest.kind]} · v{manifest.version}
                  {manifest.license ? ` · ${manifest.license}` : ""}
                </p>
                <p data-testid="gallery-detail-description">
                  {manifest.description}
                </p>
                <p data-testid="gallery-detail-resolves">
                  {detail.resolves
                    ? "Resolves against its source."
                    : "Does not resolve against its source — see the bridge notes below."}
                </p>

                {detail.derived_facts.length > 0 && (
                  <section>
                    <h4>Derived facts</h4>
                    <ul data-testid="gallery-derived-facts">
                      {detail.derived_facts.map((fact, i) => (
                        <li key={i}>{fact}</li>
                      ))}
                    </ul>
                  </section>
                )}

                <section>
                  <h4>Preview summary</h4>
                  <p data-testid="gallery-preview-summary">
                    {manifest.preview.summary}
                  </p>
                  {manifest.preview.artifacts.length > 0 && (
                    <ul data-testid="gallery-artifacts">
                      {manifest.preview.artifacts.map((artifact) => (
                        <li key={artifact}>{artifact}</li>
                      ))}
                    </ul>
                  )}
                </section>

                <section>
                  <h4>Recipe, source and dependencies</h4>
                  <p data-testid="gallery-recipe">
                    {manifest.recipe.kind}: {manifest.recipe.ids.join(", ")}
                  </p>
                  <p data-testid="gallery-source">
                    Source: {manifest.source.path} (expected{" "}
                    {manifest.source.expected_id}
                    {detail.source_version
                      ? `, observed v${detail.source_version}`
                      : ""}
                    )
                  </p>
                  {manifest.tags.length > 0 && (
                    <p data-testid="gallery-tags">
                      Tags: {manifest.tags.join(", ")}
                    </p>
                  )}
                  <div data-testid="gallery-dependencies">
                    {manifest.dependencies.length > 0 ? (
                      <p>
                        Declared in manifest:{" "}
                        {manifest.dependencies
                          .map(
                            (d) =>
                              `${d.id}${d.min_version ? ` (>= ${d.min_version})` : ""}`,
                          )
                          .join(", ")}
                      </p>
                    ) : (
                      <p>Declared in manifest: none</p>
                    )}
                    {detail.source_dependencies.length > 0 ? (
                      <p>
                        Declared in source package:{" "}
                        {detail.source_dependencies
                          .map(
                            (d) =>
                              `${d.id}${d.min_version ? ` (>= ${d.min_version})` : ""}`,
                          )
                          .join(", ")}
                      </p>
                    ) : (
                      <p>Declared in source package: none</p>
                    )}
                  </div>
                </section>

                <section data-testid="gallery-test-ref">
                  <h4>Test reference</h4>
                  <p>{manifest.test_ref.name}</p>
                  <p>
                    File: <code>{manifest.test_ref.file}</code>
                  </p>
                  <pre>{manifest.test_ref.command}</pre>
                </section>

                <section data-testid="gallery-sdk-example">
                  <h4>SDK example</h4>
                  <code>{manifest.sdk_example}</code>
                </section>

                <section data-testid="gallery-schema">
                  <h4>Parameters schema</h4>
                  {schema !== null && schema !== undefined ? (
                    <details>
                      <summary>Show schema JSON</summary>
                      <pre>{JSON.stringify(schema, null, 2)}</pre>
                    </details>
                  ) : (
                    <p>No parameter schema.</p>
                  )}
                </section>

                <NotesList
                  title="Bridge notes (honesty limits for this entry)"
                  notes={detail.notes}
                  testId="gallery-notes"
                />

                <section
                  className="gallery-preview-box"
                  data-testid="gallery-preview-section"
                >
                  <h4>Instantiate preview</h4>
                  {isGenerator && (
                    <label className="gallery-seed-label">
                      Seed{" "}
                      <input
                        aria-label="Seed"
                        data-testid="gallery-seed-input"
                        value={seedText}
                        onChange={(e) => setSeedText(e.target.value)}
                      />
                    </label>
                  )}
                  <button
                    type="button"
                    data-testid="gallery-repreview"
                    disabled={previewPhase === "loading"}
                    onClick={repreview}
                  >
                    Re-run preview
                  </button>
                  {previewPhase === "loading" && (
                    <p data-testid="gallery-preview-loading">
                      Probing the project store…
                    </p>
                  )}
                  {previewPhase === "error" && previewError && (
                    <ErrorBox
                      error={previewError}
                      testId="gallery-preview-error"
                      detailTestId="gallery-preview-error-detail"
                      retryTestId="gallery-preview-retry"
                      onRetry={repreview}
                      retrying={false}
                    />
                  )}
                  {previewPhase === "ready" && preview && (
                    <div data-testid="gallery-preview">
                      <p data-testid="gallery-preview-ready">
                        {preview.ready
                          ? "Ready to instantiate (preview writes nothing)."
                          : "Not ready — blockers below."}
                      </p>
                      {preview.blockers.length > 0 && (
                        <ul data-testid="gallery-preview-blockers">
                          {preview.blockers.map((blocker, i) => (
                            <li key={i}>{blocker}</li>
                          ))}
                        </ul>
                      )}
                      {preview.planned_effects.length > 0 && (
                        <ul data-testid="gallery-preview-effects">
                          {preview.planned_effects.map((effect, i) => (
                            <li key={i}>{effect}</li>
                          ))}
                        </ul>
                      )}
                      <p data-testid="gallery-preview-params">
                        Effective parameters:{" "}
                        <code>
                          {JSON.stringify(preview.effective_parameters)}
                        </code>
                      </p>
                      {preview.seed !== undefined && (
                        <p data-testid="gallery-preview-seed">
                          Seed: {preview.seed}
                        </p>
                      )}
                      {preview.target_path && (
                        <p data-testid="gallery-preview-target">
                          Target: {preview.target_path}
                        </p>
                      )}
                      <NotesList
                        title="Preview notes"
                        notes={preview.notes}
                        testId="gallery-preview-notes"
                      />
                    </div>
                  )}
                </section>
              </article>
            )}
          </div>
        </div>
      )}
    </section>
  );
}
