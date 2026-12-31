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
 * Instantiate (TASK-375): example-scene entries propose a typed
 * `CreateGallerySceneFile` ChangeSet (gateway
 * `proposeGalleryInstantiate`) that the Workbench approves — the
 * panel never applies anything itself. TASK-376 pins that action
 * at the top of the detail so it is visible without scrolling the
 * dock. Kit/generator entries
 * declare their limit in place instead of a button: installing
 * them registers C09 packages in the extension/generator
 * registries, which a document ChangeSet cannot invert safely,
 * so they stay on the native gallery-instantiate path.
 *
 * TASK-785 character generation is the distinct second step
 * for `gen.character.*` entries: preview EXECUTES the Rust
 * blueprint generator (pure, writes nothing) and shows the
 * executed facts plus the exact high-level recipe; Generate
 * forwards that recipe unchanged into the rig bridge, which
 * stamps kit/version/seed/inputs/fingerprint on the new
 * editable instance and offers Open in Rigging. Installing
 * the kit package remains native-only, above.
 *
 * TASK-808 provenance: the generated result names its full
 * chain (instance, definition, kit+version, template, seed,
 * inputs, fingerprint) beside the source gallery entry when
 * the recipe recorded one. Opening that source reuses the
 * read-only select path (describe + preview, writes
 * nothing) and never replaces instance overrides; viewing
 * provenance never regenerates. The domain read-model and
 * its receipt/artifact contrast live in
 * `editor_model::provenance` (native-tested); the browser
 * leg shows the stamped origin chain.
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
  type CharacterInstantiationResult,
  type GalleryEntry,
  type GalleryKindName,
  type GalleryManifest,
  type GalleryPreview,
  type GalleryPreviewRequest,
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
      "Couldn't load the gallery manifests from the bundle server. Check that /gallery/index.json is being served, then try again.";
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

/** TASK-785: character generator entries generate (never merely
 * install) from the panel — identity is the source kit id. */
function isCharacterManifest(manifest: GalleryManifest): boolean {
  return (
    manifest.kind === "generator" &&
    manifest.source.expected_id.startsWith("gen.character.")
  );
}

function schemaDefault(schema: unknown, key: string): string | null {
  if (typeof schema !== "object" || schema === null) return null;
  const properties = (schema as { properties?: unknown }).properties;
  if (typeof properties !== "object" || properties === null) return null;
  const field = (properties as Record<string, unknown>)[key] as
    { default?: unknown } | undefined;
  const value = field?.default;
  return typeof value === "number" ? String(value) : null;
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
  /** TASK-785: open the generated character in Rigging. Wired by
   * AppShell to the shared full-window studio route. */
  onOpenRigging?: () => void;
}

type ListPhase = "loading" | "ready" | "error";
type DetailPhase = "idle" | "loading" | "ready" | "error";
type PreviewPhase = "idle" | "loading" | "ready" | "error";
type InstantiatePhase = "idle" | "proposing" | "proposed" | "error";
type CharacterPhase = "idle" | "generating" | "generated" | "error";

export default function GalleryPanel({
  onEntriesLoaded,
  onOpenRigging,
}: Props) {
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
  const [sizeText, setSizeText] = useState("180");
  const [segmentsText, setSegmentsText] = useState("2");
  const [characterPhase, setCharacterPhase] = useState<CharacterPhase>("idle");
  const [generatedCharacter, setGeneratedCharacter] =
    useState<CharacterInstantiationResult | null>(null);
  const [characterError, setCharacterError] = useState<PanelError | null>(null);
  const [instantiatePhase, setInstantiatePhase] =
    useState<InstantiatePhase>("idle");
  const [proposedId, setProposedId] = useState<string | null>(null);
  const [instantiateError, setInstantiateError] = useState<PanelError | null>(
    null,
  );

  const selectSeqRef = useRef(0);
  const previewSeqRef = useRef(0);
  const seedTextRef = useRef(seedText);
  useEffect(() => {
    seedTextRef.current = seedText;
  }, [seedText]);
  const sizeTextRef = useRef(sizeText);
  useEffect(() => {
    sizeTextRef.current = sizeText;
  }, [sizeText]);
  const segmentsTextRef = useRef(segmentsText);
  useEffect(() => {
    segmentsTextRef.current = segmentsText;
  }, [segmentsText]);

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

  // TASK-785: character previews carry template parameters
  // (size/segments drafts) alongside the mandatory seed; other
  // generator previews keep the seed-only request.
  const previewRequestFor = useCallback(
    (kind: GalleryKindName, character: boolean): GalleryPreviewRequest => {
      if (kind !== "generator") return {};
      const request: GalleryPreviewRequest = {
        seed: parseSeed(seedTextRef.current),
      };
      if (character) {
        const size = Number(sizeTextRef.current.trim());
        const segments = Number(segmentsTextRef.current.trim());
        const params: Record<string, number> = {};
        if (Number.isFinite(size) && size > 0) params.size = Math.trunc(size);
        if (Number.isInteger(segments) && segments > 0) {
          params.segments = segments;
        }
        if (Object.keys(params).length > 0) request.params = params;
      }
      return request;
    },
    [],
  );

  const runPreview = useCallback(
    async (id: string, request: GalleryPreviewRequest, seq: number) => {
      setPreviewPhase("loading");
      setPreviewError(null);
      setCharacterPhase("idle");
      setGeneratedCharacter(null);
      setCharacterError(null);
      try {
        const result = await getEditorGateway().previewGallery(id, request);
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
    [],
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
      setInstantiatePhase("idle");
      setProposedId(null);
      setInstantiateError(null);
      setCharacterPhase("idle");
      setGeneratedCharacter(null);
      setCharacterError(null);
      setDetailPhase("loading");
      setPreviewPhase("idle");
      let character = false;
      try {
        const result = await getEditorGateway().describeGallery(summary.id);
        if (seq !== selectSeqRef.current) return;
        if (result.ok) {
          setDetail(result.value);
          setDetailPhase("ready");
          character = isCharacterManifest(result.value.manifest);
          if (character) {
            const schema =
              result.value.source_parameters_schema ??
              result.value.manifest.parameters_schema;
            const sizeDefault = schemaDefault(schema, "size");
            if (sizeDefault !== null) {
              setSizeText(sizeDefault);
              sizeTextRef.current = sizeDefault;
            }
            const segmentsDefault = schemaDefault(schema, "segments");
            if (segmentsDefault !== null) {
              setSegmentsText(segmentsDefault);
              segmentsTextRef.current = segmentsDefault;
            }
          }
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
      void runPreview(
        summary.id,
        previewRequestFor(summary.kind, character),
        previewSeq,
      );
    },
    [runPreview, previewRequestFor],
  );

  const repreview = useCallback(() => {
    if (!selectedId || !detail) return;
    const seq = ++previewSeqRef.current;
    void runPreview(
      selectedId,
      previewRequestFor(
        detail.manifest.kind,
        isCharacterManifest(detail.manifest),
      ),
      seq,
    );
  }, [selectedId, detail, runPreview, previewRequestFor]);

  // TASK-375: propose (never apply) the instantiation ChangeSet.
  // The Workbench owns approval; on success the panel names the
  // proposed id so the user can find it there.
  const proposeInstantiate = useCallback(async () => {
    if (!selectedId) return;
    setInstantiatePhase("proposing");
    setInstantiateError(null);
    try {
      const result =
        await getEditorGateway().proposeGalleryInstantiate(selectedId);
      if (result.ok) {
        setProposedId(result.value);
        setInstantiatePhase("proposed");
      } else {
        setInstantiatePhase("error");
        setInstantiateError(humanizeGalleryError(result.error));
      }
    } catch (e) {
      setInstantiatePhase("error");
      setInstantiateError(humanizeGalleryError(rawText(e)));
    }
  }, [selectedId]);

  // TASK-785: generate (apply) the previewed character recipe
  // into the active document's rig through the rig bridge. The
  // recipe is forwarded exactly as Rust preview built it; the
  // bridge stamps the origin and commits undoably. Success
  // names the new instance and its origin here, with Rigging
  // one click away.
  const generateCharacter = useCallback(async () => {
    const facts = preview?.character_preview;
    if (!facts) return;
    setCharacterPhase("generating");
    setCharacterError(null);
    try {
      const result = await getEditorGateway().instantiateCharacterRecipe(
        facts.recipe,
      );
      if (result.ok) {
        setGeneratedCharacter(result.value);
        setCharacterPhase("generated");
      } else {
        setCharacterPhase("error");
        setCharacterError(humanizeGalleryError(result.error));
      }
    } catch (e) {
      setCharacterPhase("error");
      setCharacterError(humanizeGalleryError(rawText(e)));
    }
  }, [preview]);

  const retryDetail = useCallback(() => {
    const summary = entries.find((e) => e.id === selectedId);
    if (summary) void selectEntry(summary);
  }, [entries, selectedId, selectEntry]);

  const manifest = detail?.manifest ?? null;
  const isGenerator = manifest?.kind === "generator";
  // TASK-808: gallery source of the generated instance's
  // provenance chain, resolved by identity against the loaded
  // entries. Opening it reuses the read-only select path
  // (describe + preview writes nothing); a recorded entry that
  // is not loaded is named, never invented.
  const provenanceSourceEntry =
    generatedCharacter?.origin.gallery_entry_id != null
      ? (entries.find(
          (e) => e.id === generatedCharacter.origin.gallery_entry_id,
        ) ?? null)
      : null;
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
        Example-scene entries can be proposed as a ChangeSet from the preview
        below and approved in the Workbench. Kit and generator entries install
        C09 packages, so they stay on the native gallery-instantiate path.
        Character generator entries can also generate an editable rig instance
        from their recipe below (TASK-785) without installing.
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
                {/* TASK-376: the instantiate affordance is the first
                    block of the detail — for example-scene entries the
                    bar sticks to the top of the dock scroller, so the
                    primary action stays visible without scrolling the
                    long preview (TASK-375 gating and the single
                    propose handler unchanged; the inferior copy in the
                    preview section is gone, not duplicated). */}
                <div
                  className={`gallery-instantiate-box${manifest.kind === "example_scene" ? " gallery-instantiate-box--sticky" : ""}`}
                  data-testid="gallery-instantiate-section"
                >
                  {manifest.kind === "example_scene" ? (
                    <>
                      <button
                        type="button"
                        className="cw-btn cw-btn--primary gallery-instantiate-btn"
                        data-testid="gallery-instantiate"
                        disabled={
                          previewPhase !== "ready" ||
                          !preview?.ready ||
                          instantiatePhase === "proposing" ||
                          instantiatePhase === "proposed"
                        }
                        onClick={() => void proposeInstantiate()}
                      >
                        {instantiatePhase === "proposing"
                          ? "Proposing…"
                          : "Propose instantiation"}
                      </button>
                      <p data-testid="gallery-instantiate-hint">
                        Instantiating writes this scene to{" "}
                        <code>
                          {preview?.target_path ??
                            manifest.default_target_path ??
                            "(no target)"}
                        </code>{" "}
                        as a proposed ChangeSet. Nothing is written until you
                        approve it in the Workbench, and undoing the approval
                        deletes exactly that created file.
                      </p>
                      {instantiatePhase === "proposed" && proposedId && (
                        <p data-testid="gallery-instantiate-proposed">
                          Proposed ChangeSet <code>{proposedId}</code> — approve
                          or reject it in the Workbench tab.
                        </p>
                      )}
                      {instantiatePhase === "error" && instantiateError && (
                        <ErrorBox
                          error={instantiateError}
                          testId="gallery-instantiate-error"
                          detailTestId="gallery-instantiate-error-detail"
                          retryTestId="gallery-instantiate-retry"
                          onRetry={() => void proposeInstantiate()}
                          retrying={false}
                        />
                      )}
                    </>
                  ) : (
                    <p data-testid="gallery-instantiate-unsupported">
                      {manifest.kind === "kit"
                        ? "This entry installs a C09 kit package (extension registry registration plus conflict checks). A document ChangeSet cannot safely undo that registration, so instantiation stays on the native gallery-instantiate CLI/SDK — the panel offers no button it cannot honour."
                        : isCharacterManifest(manifest)
                          ? "Installing this C09 generator package stays on the native gallery-instantiate CLI/SDK. Generating a character from its recipe (preview below) is the separate TASK-785 step: it writes an editable, origin-stamped rig instance into the open document."
                          : "This entry installs a C09 generator package (extension and generator registries, permission grants, native dispatch entry). A document ChangeSet cannot safely undo that registration, so instantiation stays on the native gallery-instantiate CLI/SDK — the panel offers no button it cannot honour."}
                    </p>
                  )}
                </div>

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

                <section data-testid="gallery-example">
                  <h4>Example command</h4>
                  <code>{manifest.example}</code>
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
                  {isCharacterManifest(manifest) && (
                    <>
                      <p data-testid="gallery-character-template">
                        Template:{" "}
                        {preview?.character_preview?.template ??
                          (manifest.source.expected_id === "gen.character.biped"
                            ? "biped"
                            : "quadruped")}
                      </p>
                      <label className="gallery-seed-label">
                        Size{" "}
                        <input
                          aria-label="Character size"
                          data-testid="gallery-character-size"
                          value={sizeText}
                          onChange={(e) => setSizeText(e.target.value)}
                        />
                      </label>{" "}
                      <label className="gallery-seed-label">
                        Segments{" "}
                        <input
                          aria-label="Character segments"
                          data-testid="gallery-character-segments"
                          value={segmentsText}
                          onChange={(e) => setSegmentsText(e.target.value)}
                        />
                      </label>
                    </>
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
                  {previewPhase === "ready" && preview?.character_preview && (
                    <div data-testid="gallery-character-preview">
                      <h4>Character blueprint (executed)</h4>
                      <p data-testid="gallery-character-facts">
                        {preview.character_preview.bones} bones ·{" "}
                        {preview.character_preview.slots} slots · skins{" "}
                        {preview.character_preview.skins.join(", ")} · clips{" "}
                        {preview.character_preview.clips.join(", ")} ·{" "}
                        {preview.character_preview.colliders} colliders ·
                        palette {preview.character_preview.palette_index}
                      </p>
                      <p data-testid="gallery-character-fingerprint">
                        Output fingerprint:{" "}
                        <code>
                          {preview.character_preview.output_fingerprint}
                        </code>
                      </p>
                      <p data-testid="gallery-character-recipe">
                        Recipe: {preview.character_preview.recipe.kit_id} v
                        {preview.character_preview.recipe.kit_version} ·{" "}
                        {preview.character_preview.recipe.template} · seed{" "}
                        {preview.character_preview.recipe.seed} · size{" "}
                        {preview.character_preview.recipe.rig_params.size} ·
                        segments{" "}
                        {preview.character_preview.recipe.rig_params.segments}
                      </p>
                      <button
                        type="button"
                        className="cw-btn cw-btn--primary"
                        data-testid="gallery-generate-character"
                        disabled={
                          characterPhase === "generating" ||
                          characterPhase === "generated"
                        }
                        onClick={() => void generateCharacter()}
                      >
                        {characterPhase === "generating"
                          ? "Generating…"
                          : "Generate character"}
                      </button>
                      {characterPhase === "generated" && generatedCharacter && (
                        <div data-testid="gallery-character-generated">
                          <p>
                            Generated instance{" "}
                            <code>{generatedCharacter.instance_id}</code> from{" "}
                            {generatedCharacter.origin.kit_id} v
                            {generatedCharacter.origin.kit_version} · seed{" "}
                            {generatedCharacter.origin.seed} · fingerprint{" "}
                            <code>
                              {generatedCharacter.origin.output_fingerprint}
                            </code>
                          </p>
                          <div data-testid="gallery-character-provenance">
                            <h4>Provenance</h4>
                            <p data-testid="gallery-provenance-chain">
                              Instance{" "}
                              <code>{generatedCharacter.instance_id}</code> ·
                              definition{" "}
                              <code>{generatedCharacter.definition_id}</code>{" "}
                              · kit {generatedCharacter.origin.kit_id} v
                              {generatedCharacter.origin.kit_version} ·{" "}
                              {generatedCharacter.origin.template} · seed{" "}
                              {generatedCharacter.origin.seed} · size{" "}
                              {generatedCharacter.origin.size} · segments{" "}
                              {generatedCharacter.origin.segments} ·
                              fingerprint{" "}
                              <code>
                                {
                                  generatedCharacter.origin
                                    .output_fingerprint
                                }
                              </code>
                            </p>
                            {generatedCharacter.origin.gallery_entry_id ? (
                              provenanceSourceEntry ? (
                                <button
                                  type="button"
                                  className="cw-btn cw-btn--secondary"
                                  data-testid="gallery-provenance-open-source"
                                  onClick={() =>
                                    void selectEntry(provenanceSourceEntry)
                                  }
                                >
                                  Open source entry (
                                  {
                                    generatedCharacter.origin
                                      .gallery_entry_id
                                  }
                                  )
                                </button>
                              ) : (
                                <p
                                  data-testid="gallery-provenance-source-missing"
                                >
                                  Gallery source{" "}
                                  {
                                    generatedCharacter.origin
                                      .gallery_entry_id
                                  }{" "}
                                  is not in the loaded gallery list — nothing
                                  was changed.
                                </p>
                              )
                            ) : (
                              <p data-testid="gallery-provenance-no-source">
                                No gallery source recorded for this recipe —
                                provenance is recipe-only (kit{" "}
                                {generatedCharacter.origin.kit_id} v
                                {generatedCharacter.origin.kit_version}).
                              </p>
                            )}
                            <p data-testid="gallery-provenance-note">
                              Viewing provenance never regenerates or
                              writes. Opening the source does not replace
                              instance overrides, and manual edits in
                              Rigging stay yours — they are not attributed
                              to the generator.
                            </p>
                          </div>
                          {onOpenRigging ? (
                            <button
                              type="button"
                              className="cw-btn cw-btn--primary"
                              data-testid="gallery-open-rigging"
                              onClick={onOpenRigging}
                            >
                              Open in Rigging
                            </button>
                          ) : (
                            <p>
                              Open Rigging from the Tools menu to edit the
                              generated instance.
                            </p>
                          )}
                        </div>
                      )}
                      {characterPhase === "error" && characterError && (
                        <ErrorBox
                          error={characterError}
                          testId="gallery-character-error"
                          detailTestId="gallery-character-error-detail"
                          retryTestId="gallery-character-retry"
                          onRetry={() => void generateCharacter()}
                          retrying={false}
                        />
                      )}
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
