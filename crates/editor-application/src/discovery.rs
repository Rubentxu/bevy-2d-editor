//! Contextual discovery and composition plans as data
//! (TASK-249, proposal PG03).
//!
//! ## One discovery query over two projections
//!
//! Discovery previously had two disconnected halves: the
//! scene lenses of `editor_protocol::lenses` (TASK-181, pure
//! projections over a `SceneDocument`, MCP `lens.query`) and
//! the design lenses of [`crate::design_lens`] (TASK-232,
//! cross-registry composition views over GDD/kits/Lab/rig/
//! world). Neither duplicated the other's registry, and this
//! module keeps it that way: [`discover`] is a *query layer*
//! that runs both existing projections for one
//! selection/intention context and verifies every reference
//! it returns against the projection that produced it
//! (`resolve_item` for scene items, membership in the
//! borrowed registers / GDD verdicts for design refs,
//! `resolve_ref` for selection refs). It registers nothing:
//! lens descriptors stay in `editor_protocol::lenses`, design
//! lens definitions stay data in `crate::design_lens`, and
//! capabilities stay the TASK-171/TASK-187 inventory +
//! passports in `editor_protocol::inventory` — this module
//! only *reads* them. There is no parallel catalog.
//!
//! The query is selective and paginated like the existing
//! focused queries (`LensQuery` filters, offset/limit
//! clamped to 20/100): `name_contains` / `component_type`
//! narrow lens items, `surface` / `only_verified` /
//! `include_unavailable` narrow capabilities, and both
//! result halves page independently with totals and
//! `next_offset`. Every emitted reference carries
//! `resolves: true`, verified during the query — a reference
//! that no longer resolves (dangling GDD citation, stale
//! lens item) is excluded and counted in `notes`, never
//! returned as if it worked. When the query names a
//! selection/intention, entity-anchored scene items are
//! scoped to the selected entities: discovery answers
//! "what resolves around this context", not the whole
//! document. A stale selection fails the whole query with
//! the typed `SelectionError` (TASK-247), exactly like
//! `selection.resolve`.
//!
//! ## Composition plans are data
//!
//! A [`CompositionPlan`] names passport capability ids per
//! step, dependencies between steps, optional typed
//! [`SemanticRef`] targets and declared gaps.
//! [`validate_plan`] checks it against the derived
//! passports and the document and returns a
//! [`PlanReport`]: a step that needs a capability absent
//! from the inventory (or not implemented/authorized) is
//! reported blocked *naming that capability* — the plan
//! never invents operations to fill the hole. Validation
//! executes nothing and mutates nothing; there is
//! deliberately no apply path here (applying work remains
//! the ChangeSet surfaces' job, TASK-248). Declared gaps are
//! carried verbatim; derived blockers are verdicts, not
//! gaps.
//!
//! ## Surfaces and NOT_RUN
//!
//! The one core ([`discover`] / [`validate_plan`]) is
//! reached through `SceneService::discover_at` /
//! `SceneService::plan_at` (SDK), the `discovery-query` /
//! `discovery-plan` scene-CLI commands, and — through the
//! generic MCP dispatch over that same CLI core — the
//! `discovery.query` / `discovery.plan` MCP tools, so SDK
//! and MCP answers are identical by construction.
//! **NOT_RUN**: GUI/WebMCP surfaces (no browser bridge
//! handler is wired; the passports declare
//! `[Cli, Sdk, Mcp, CodeMode]` with that exception),
//! DSL authoring for plans (plans are JSON data), and plan
//! *execution* (validation only, above). Design sources
//! with no borrowed data in the store context (Lab
//! scenario, generated world, localization catalog) are
//! declared `NOT_RUN` in `notes` via the design-lens
//! evaluation itself, never silently dropped.

use std::collections::{BTreeSet, HashMap, HashSet};

use editor_model::SceneDocument;
use editor_model::ids::StableId;
use editor_model::scene_asset_catalog::SceneAssetCatalog;
use editor_model::semantic_selection::{
    ResolutionContext, ResolvedRef, Selection, SelectionError, SemanticIntent, SemanticRef,
    SemanticTarget, resolve_intent, resolve_ref, resolve_selection,
};
use editor_protocol::CapabilityEffect;
use editor_protocol::CapabilityPassport;
use editor_protocol::CapabilitySurface;
use editor_protocol::lenses::{
    DEFAULT_LENS_LIMIT, LensKind, LensQuery, MAX_LENS_LIMIT, query_lens, resolve_item,
};
use serde::{Deserialize, Serialize};

use crate::design_lens::{
    DesignLensContext, DesignLensDef, DesignRef, RefVerdict, builtin_lens, evaluate_lens,
};

/// One selective, paginated discovery query over both lens
/// systems plus the selection/intention context.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct DiscoveryQuery {
    /// Intention whose selection defines the context; wins
    /// over `selection` when both are present. Resolving it
    /// fails typed on a stale ref.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub intent: Option<SemanticIntent>,
    /// Bare selection defining the context, when no intent
    /// is given.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub selection: Option<Selection>,
    /// Scene lenses to project (TASK-181 kinds). Empty = no
    /// scene projection; items are dated in
    /// [`LensKind::ALL`] order regardless of request order.
    #[serde(default)]
    pub scene_lenses: Vec<LensKind>,
    /// Built-in design lens ids (`"design"`, `"rig"`,
    /// `"motion"`, `"assets"`, `"biome"`); an unknown id
    /// fails the query naming the available lenses.
    #[serde(default)]
    pub design_lenses: Vec<String>,
    /// Caller-supplied design lens definitions (pure data,
    /// TASK-232), evaluated after the built-ins.
    #[serde(default)]
    pub design_defs: Vec<DesignLensDef>,
    /// Case-insensitive substring filter (entity/clip/
    /// instance/capability names; design ref ids/summaries).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name_contains: Option<String>,
    /// Exact component type id scene entity items must
    /// carry (lens semantics).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub component_type: Option<String>,
    /// Capability context: only passports applicable to
    /// this surface are listed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub surface: Option<CapabilitySurface>,
    /// List only contract-verified capabilities.
    #[serde(default)]
    pub only_verified: bool,
    /// Also list capabilities that are not available
    /// (not implemented or not authorized), with their
    /// flags. Default: available only.
    #[serde(default)]
    pub include_unavailable: bool,
    /// Zero-based offset into both paged halves.
    #[serde(default)]
    pub offset: usize,
    /// Page size; `0` means [`DEFAULT_LENS_LIMIT`], clamped
    /// to [`MAX_LENS_LIMIT`].
    #[serde(default)]
    pub limit: usize,
}

impl DiscoveryQuery {
    /// Effective (clamped) page size, lens-style.
    pub fn effective_limit(&self) -> usize {
        if self.limit == 0 {
            DEFAULT_LENS_LIMIT
        } else {
            self.limit.min(MAX_LENS_LIMIT)
        }
    }

    /// The selection this query is about, if any (intent
    /// wins over bare selection).
    pub fn context_selection(&self) -> Option<&Selection> {
        if let Some(intent) = &self.intent {
            Some(&intent.selection)
        } else {
            self.selection.as_ref()
        }
    }
}

/// One reference returned by discovery. Every emitted ref
/// was verified against its source during the query
/// ([`Self::resolves`] is always `true` on output — refs
/// that fail verification are excluded and counted in the
/// result notes instead of being returned broken).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DiscoveredRef {
    /// Where the ref came from: `"selection"`, `"intent"`,
    /// `"scene:<lens-kind>"` or `"design:<lens-id>"`.
    pub source: String,
    /// Ref shape: semantic target kind (`entity`, `asset`,
    /// `bone`, `region`), scene lens item kind (`entity`,
    /// `clip`, `instance`, `capability`, `diagnostic`) or
    /// design scheme (`asset`, `rule`, `bone`, ...).
    pub kind: String,
    /// Navigable reference: `entities/<id>`,
    /// `animation_clips/<name>`, `instances/<id>`,
    /// `capabilities/<id>`, `assets/<id>`,
    /// `bones/<instance>/<bone>`, `region/<space>`, or a
    /// design target (`asset:characters/player`).
    pub ref_path: String,
    /// One-line human/agent summary from the source
    /// projection (entity name, logical path, lens detail).
    pub summary: String,
    /// Current-revision typed ref for targets the semantic
    /// contract can address (entity/asset/bone/region);
    /// `None` for clip/instance/capability/design refs,
    /// which resolve through their own registers. When
    /// present it re-resolves via `resolve_ref` by
    /// construction (verified during the query).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub semantic_ref: Option<SemanticRef>,
    /// Verified resolvable during this query.
    pub resolves: bool,
}

/// One available capability for the queried context: the
/// derived passport fields verbatim (TASK-187) — discovery
/// reads the inventory, it never re-declares it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CapabilityHit {
    /// Inventory/passport id (`selection.resolve`, ...).
    pub id: String,
    /// Contract source from the passport.
    pub contract: String,
    /// Side-effect class.
    pub effect: CapabilityEffect,
    /// Permission an authorizing surface must hold.
    pub required_permission: String,
    /// Applicable surfaces.
    pub surfaces: Vec<CapabilitySurface>,
    /// A working adapter backs the operation somewhere.
    pub implemented: bool,
    /// Implemented AND exposed on at least one surface.
    pub authorized: bool,
    /// Implemented AND exercised by a contract test.
    pub verified: bool,
}

impl From<&CapabilityPassport> for CapabilityHit {
    fn from(passport: &CapabilityPassport) -> Self {
        Self {
            id: passport.id.to_string(),
            contract: passport.contract.to_string(),
            effect: passport.effect,
            required_permission: passport.required_permission.to_string(),
            surfaces: passport.surfaces.to_vec(),
            implemented: passport.implemented,
            authorized: passport.authorized,
            verified: passport.verified,
        }
    }
}

/// Result of one [`discover`] call: a bounded page of
/// verified references plus a bounded page of available
/// capabilities, each with totals, plus honest notes.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DiscoveryResult {
    /// Source scene id.
    pub scene_id: String,
    /// Source scene name.
    pub scene_name: String,
    /// Target kinds present in the resolved context
    /// selection (empty when the query has no selection).
    pub context_target_kinds: Vec<String>,
    /// Total verified references before pagination.
    pub total_refs: usize,
    /// The requested page of references.
    pub refs: Vec<DiscoveredRef>,
    /// Offset of the next refs page, when more remain.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub next_offset: Option<usize>,
    /// Total matching capabilities before pagination.
    pub total_capabilities: usize,
    /// The requested page of capabilities.
    pub capabilities: Vec<CapabilityHit>,
    /// Offset of the next capabilities page, when more
    /// remain.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub capabilities_next_offset: Option<usize>,
    /// Limits and exclusions declared instead of hidden:
    /// sources without data (`NOT_RUN`), count of refs
    /// excluded because they no longer resolve.
    pub notes: Vec<String>,
}

/// Navigable path + one-line summary for a resolved target.
fn resolved_ref_path(resolved: &ResolvedRef) -> (String, String) {
    use editor_model::semantic_selection::ResolvedTarget;
    match &resolved.target {
        ResolvedTarget::Entity { entity, name } => {
            (format!("entities/{}", entity.as_str()), name.clone())
        }
        ResolvedTarget::Asset {
            asset,
            logical_path,
        } => (format!("assets/{}", asset.as_str()), logical_path.clone()),
        ResolvedTarget::Bone {
            instance,
            definition,
            bone,
        } => (
            format!("bones/{}/{}", instance.as_str(), bone.as_str()),
            format!(
                "bone {} of instance {} (definition {})",
                bone.as_str(),
                instance.as_str(),
                definition.as_str()
            ),
        ),
        ResolvedTarget::Region { space, bounds } => (
            format!("region/{space:?}"),
            format!("region {:?} {:?}..{:?}", space, bounds.min, bounds.max),
        ),
    }
}

/// Page one ordered list offset/limit-style (lens
/// precedent): returns (page, next_offset).
fn paginate<T: Clone>(items: &[T], offset: usize, limit: usize) -> (Vec<T>, Option<usize>) {
    let total = items.len();
    let start = offset.min(total);
    let end = start.saturating_add(limit).min(total);
    (
        items[start..end].to_vec(),
        if end < total { Some(end) } else { None },
    )
}

/// Re-verify one design ref against the very registers the
/// lens projected from (plus GDD verdicts for cited refs):
/// membership in the borrowed context, never trust in the
/// projection alone.
fn design_ref_resolves(ctx: &DesignLensContext<'_>, r: &DesignRef) -> bool {
    // GDD-cited targets resolve exactly when every citation
    // verdict is `Resolved` (dangling citations excluded).
    let gdd_resolved = ctx.gdd_index.is_some_and(|index| {
        let mut seen = false;
        for entry in &index.entries {
            if entry.target == r.target {
                seen = true;
                if entry.verdict != RefVerdict::Resolved {
                    return false;
                }
            }
        }
        seen
    });
    if gdd_resolved {
        return true;
    }
    match r.scheme.as_str() {
        "asset" => ctx.kits.iter().any(|kit| {
            kit.content
                .assets
                .iter()
                .any(|asset| asset.logical_path == r.id)
        }),
        "kit" => {
            ctx.kits.iter().any(|kit| kit.id == r.id)
                || ctx.generator_ids.iter().any(|id| id == &r.id)
        }
        "bone" => ctx
            .rig
            .and_then(|rig| rig.selected_pair())
            .is_some_and(|(def, _)| def.skeleton.bones.iter().any(|b| b.id.as_str() == r.id)),
        "clip" => {
            ctx.scene_clips.iter().any(|clip| clip.name == r.id)
                || ctx
                    .rig
                    .and_then(|rig| rig.selected_pair())
                    .is_some_and(|(_, inst)| inst.clips.iter().any(|clip| clip.name == r.id))
        }
        "rule" => {
            ctx.lab
                .is_some_and(|lab| lab.behaviors.iter().any(|b| b.entity() == r.id))
                || ctx
                    .kits
                    .iter()
                    .any(|kit| kit.content.recipes.iter().any(|recipe| recipe == &r.id))
        }
        "biome" => ctx.world.is_some_and(|world| {
            world
                .int_grid
                .values
                .values()
                .any(|cell| editor_model::world_studio::biome_identifier(cell.value) == r.id)
        }),
        "locale" => ctx.locales.is_some_and(|catalog| {
            catalog
                .locales_in_use()
                .iter()
                .any(|t| t.to_string() == r.id)
        }),
        // `scene:` and any other scheme resolve only via a
        // resolved GDD citation (handled above).
        _ => false,
    }
}

/// Append `candidate` unless its path is already present:
/// the first source (selection before lenses) owns the
/// attribution.
fn push_discovered_ref(
    seen_paths: &mut HashSet<String>,
    refs: &mut Vec<DiscoveredRef>,
    candidate: DiscoveredRef,
) {
    // One entry per navigable path: the first source
    // (selection before lenses) owns the attribution.
    if seen_paths.insert(candidate.ref_path.clone()) {
        refs.push(candidate);
    }
}

/// Phase 1 of [`discover`]: resolve the selection/intent
/// context (typed failure on stale refs) and collect its
/// verified references, target kinds and scoped entities.
fn discover_context_refs(
    doc: &SceneDocument,
    resolution_ctx: &ResolutionContext<'_>,
    query: &DiscoveryQuery,
    seen_paths: &mut HashSet<String>,
    refs: &mut Vec<DiscoveredRef>,
    notes: &mut Vec<String>,
) -> Result<(Vec<String>, HashSet<String>), SelectionError> {
    let mut context_target_kinds: Vec<String> = Vec::new();
    let mut scoped_entities: HashSet<String> = HashSet::new();
    if let Some(selection) = query.context_selection() {
        let resolved = match &query.intent {
            Some(intent) => resolve_intent(doc, resolution_ctx, intent)?,
            None => resolve_selection(doc, resolution_ctx, selection)?,
        };
        let source = if query.intent.is_some() {
            "intent"
        } else {
            "selection"
        };
        for (r, resolved_ref) in selection.refs.iter().zip(&resolved) {
            // Re-verify: the stamped ref we hand back must
            // resolve right now, not merely have resolved
            // in the batch above.
            let verified = resolve_ref(doc, resolution_ctx, r).is_ok();
            if !verified {
                continue;
            }
            let (ref_path, summary) = resolved_ref_path(resolved_ref);
            if let SemanticTarget::Entity { entity } = &r.target {
                scoped_entities.insert(entity.as_str().to_string());
            }
            let kind = r.target.kind().to_string();
            if !context_target_kinds.contains(&kind) {
                context_target_kinds.push(kind);
            }
            push_discovered_ref(seen_paths, refs,
                DiscoveredRef {
                    source: source.to_string(),
                    kind: resolved_ref.kind().to_string(),
                    ref_path,
                    summary,
                    semantic_ref: Some(r.clone()),
                    resolves: true,
                },
            );
        }
        if !scoped_entities.is_empty() {
            notes.push(
                "scene items anchored to entities are scoped to the \
                 selected entities (contextual discovery)"
                    .to_string(),
            );
        }
    }
    Ok((context_target_kinds, scoped_entities))
}

/// Phase 2 of [`discover`]: project the requested scene
/// lenses page by page and keep the items that still
/// resolve (context-scoped). Returns the excluded count.
fn discover_scene_refs(
    doc: &SceneDocument,
    resolution_ctx: &ResolutionContext<'_>,
    query: &DiscoveryQuery,
    scoped_entities: &HashSet<String>,
    seen_paths: &mut HashSet<String>,
    refs: &mut Vec<DiscoveredRef>,
    notes: &mut Vec<String>,
) -> usize {
    let mut excluded = 0usize;
    for kind in LensKind::ALL {
        if !query.scene_lenses.contains(&kind) {
            continue;
        }
        let mut offset = 0usize;
        let mut first_page = true;
        loop {
            let lens_query = LensQuery {
                name_contains: query.name_contains.clone(),
                component_type: query.component_type.clone(),
                offset,
                limit: MAX_LENS_LIMIT,
            };
            let page = query_lens(doc, kind, &lens_query);
            if first_page {
                notes.extend(page.notes.iter().cloned());
                first_page = false;
            }
            for item in &page.items {
                if !resolve_item(doc, item) {
                    excluded += 1;
                    continue;
                }
                // Contextual scoping: entity-anchored items
                // outside the selection are not this
                // context's references.
                let is_entity_item = item.ref_path.starts_with("entities/");
                if is_entity_item
                    && !scoped_entities.is_empty()
                    && let Some(entity_id) = &item.entity_id
                    && !scoped_entities.contains(entity_id)
                {
                    continue;
                }
                let semantic_ref = match item.entity_id.as_deref() {
                    Some(entity_id) if is_entity_item => {
                        let r = SemanticRef::for_entity(doc, StableId::new(entity_id));
                        resolve_ref(doc, resolution_ctx, &r).ok().map(|_| r)
                    }
                    _ => None,
                };
                let summary = item
                    .entity_name
                    .clone()
                    .unwrap_or_else(|| item.ref_path.clone());
                push_discovered_ref(seen_paths, refs,
                    DiscoveredRef {
                        source: format!("scene:{}", kind.as_str()),
                        kind: item.kind.clone(),
                        ref_path: item.ref_path.clone(),
                        summary,
                        semantic_ref,
                        resolves: true,
                    },
                );
            }
            match page.next_offset {
                Some(next) => offset = next,
                None => break,
            }
        }
    }
    excluded
}

/// Phase 3 of [`discover`]: evaluate the requested design
/// lenses (built-ins first) and keep the refs that still
/// resolve. Returns the excluded count.
fn discover_design_refs(
    design_ctx: &DesignLensContext<'_>,
    query: &DiscoveryQuery,
    seen_paths: &mut HashSet<String>,
    refs: &mut Vec<DiscoveredRef>,
    notes: &mut Vec<String>,
) -> Result<usize, SelectionError> {
    let mut excluded = 0usize;
    let mut defs: Vec<DesignLensDef> = Vec::new();
    for id in &query.design_lenses {
        match builtin_lens(id) {
            Some(def) => defs.push(def),
            None => {
                return Err(SelectionError::Invalid(format!(
                    "unknown design lens '{id}'; available: design, rig, motion, assets, biome"
                )));
            }
        }
    }
    defs.extend(query.design_defs.iter().cloned());
    for def in &defs {
        let (design_refs, lens_notes) =
            evaluate_lens(def, design_ctx).map_err(|e| SelectionError::Invalid(e.to_string()))?;
        notes.extend(lens_notes);
        let needle = query.name_contains.as_ref().map(|n| n.to_lowercase());
        for design_ref in design_refs {
            if let Some(needle) = &needle {
                if !design_ref.id.to_lowercase().contains(needle)
                    && !design_ref.summary.to_lowercase().contains(needle)
                {
                    continue;
                }
            }
            if !design_ref_resolves(design_ctx, &design_ref) {
                excluded += 1;
                continue;
            }
            push_discovered_ref(seen_paths, refs,
                DiscoveredRef {
                    source: format!("design:{}", def.id),
                    kind: design_ref.scheme.clone(),
                    ref_path: design_ref.target.clone(),
                    summary: design_ref.summary.clone(),
                    semantic_ref: None,
                    resolves: true,
                },
            );
        }
    }
    Ok(excluded)
}

/// Phase 4 of [`discover`]: capability hits for the query
/// context, from the derived passports only.
fn discover_capability_hits(
    query: &DiscoveryQuery,
    passports: &[CapabilityPassport],
) -> Vec<CapabilityHit> {
    let hits: Vec<CapabilityHit> = passports
        .iter()
        .filter(|p| {
            query
                .surface
                .is_none_or(|surface| p.surfaces.contains(&surface))
                && (!query.only_verified || p.verified)
                && (query.include_unavailable || (p.implemented && p.authorized))
        })
        .map(CapabilityHit::from)
        .collect();
    hits
}

/// Run one discovery query: resolve the selection/intent
/// context (typed failure on stale refs, TASK-247), project
/// the requested scene lenses and design lenses, verify
/// every reference against its source, and list the
/// capabilities available for the queried surface context.
/// Pure over borrowed inputs — mutates nothing, registers
/// nothing. `passports` is the derived inventory view
/// (`editor_protocol::passports()` via the service layer);
/// taking it as a slice keeps the core honest about its
/// only capability source.
pub fn discover(
    doc: &SceneDocument,
    catalog: Option<&SceneAssetCatalog>,
    design_ctx: &DesignLensContext<'_>,
    query: &DiscoveryQuery,
    passports: &[CapabilityPassport],
) -> Result<DiscoveryResult, SelectionError> {
    let resolution_ctx = ResolutionContext { catalog };
    let mut notes: Vec<String> = Vec::new();
    let mut refs: Vec<DiscoveredRef> = Vec::new();
    let mut seen_paths: HashSet<String> = HashSet::new();

    // Context: the selection/intent resolves all-or-nothing
    // (a stale ref fails the query typed, like
    // `selection.resolve`); its entity targets scope the
    // scene projections below.
    let (context_target_kinds, scoped_entities) = discover_context_refs(
        doc,
        &resolution_ctx,
        query,
        &mut seen_paths,
        &mut refs,
        &mut notes,
    )?;

    // Scene projections (TASK-181): full result sets walked
    // page by page, then verified item by item.
    let mut excluded = discover_scene_refs(
        doc,
        &resolution_ctx,
        query,
        &scoped_entities,
        &mut seen_paths,
        &mut refs,
        &mut notes,
    );

    // Design projections (TASK-232): built-in ids first,
    // then caller-supplied definitions; refs re-verified
    // against the borrowed registers.
    excluded += discover_design_refs(
        design_ctx,
        query,
        &mut seen_paths,
        &mut refs,
        &mut notes,
    )?;
    if excluded > 0 {
        notes.push(format!(
            "{excluded} projected reference(s) excluded because they \
             no longer resolve against their source"
        ));
    }

    // Capabilities for the context: derived passports only,
    // filtered by the query's surface/verification/availability
    // selectors — no parallel catalog, no invented relevance.
    let hits = discover_capability_hits(query, passports);

    let limit = query.effective_limit();
    let (refs_page, next_offset) = paginate(&refs, query.offset, limit);
    let (caps_page, caps_next) = paginate(&hits, query.offset, limit);
    Ok(DiscoveryResult {
        scene_id: doc.scene_id.clone(),
        scene_name: doc.name.clone(),
        context_target_kinds,
        total_refs: refs.len(),
        refs: refs_page,
        next_offset,
        total_capabilities: hits.len(),
        capabilities: caps_page,
        capabilities_next_offset: caps_next,
        notes,
    })
}

// ─────────────────────────────────────────────────────────────────────────────
// Composition plan as data (validation only — never executed here)
// ─────────────────────────────────────────────────────────────────────────────

/// One step of a composition plan: a passport capability
/// reference, the steps it depends on, and an optional
/// typed target. Pure data — carrying a step executes
/// nothing.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PlanStep {
    /// Step identity (unique within the plan; dependencies
    /// name steps by this id).
    pub id: String,
    /// Inventory capability id from the derived passports
    /// (`selection.resolve`, `rig.get`, ...). An id absent
    /// from the inventory blocks the step by name — it is
    /// never replaced by an invented operation.
    pub capability: String,
    /// Step ids that must be ready before this step.
    #[serde(default)]
    pub depends_on: Vec<String>,
    /// Typed target the step would act on, when it has one.
    /// Validated by resolution; never applied here.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target: Option<SemanticRef>,
    /// Free-form author note carried verbatim.
    #[serde(default)]
    pub note: String,
}

/// A composition plan as data: steps, dependencies and
/// declared gaps. Validating a plan ([`validate_plan`])
/// executes nothing; applying the work it describes stays
/// with the ChangeSet surfaces.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CompositionPlan {
    /// Plan identity.
    pub id: String,
    /// Intention this plan serves, when any (context only;
    /// step targets carry their own refs).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub intent: Option<SemanticIntent>,
    /// Ordered steps (order is presentation; readiness
    /// follows `depends_on`).
    #[serde(default)]
    pub steps: Vec<PlanStep>,
    /// Gaps declared by the author (capabilities or data
    /// known to be missing, things intentionally left
    /// out). Carried verbatim into the report; distinct
    /// from derived blockers, which are verdicts.
    #[serde(default)]
    pub gaps: Vec<String>,
}

/// Readiness verdict for one plan step.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum StepStatus {
    /// Capability exists, is implemented and authorized,
    /// target (when present) resolves, dependencies ready.
    Ready,
    /// The named capability is absent from the inventory.
    /// The plan reports the block by name; it invents no
    /// substitute operation.
    BlockedUnknownCapability {
        /// Capability id the step asked for.
        capability: String,
    },
    /// The capability exists in the inventory but is not
    /// implemented/authorized, so it cannot be executed.
    BlockedUnavailable {
        /// Capability id.
        capability: String,
        /// Passport `implemented` flag.
        implemented: bool,
        /// Passport `verified` flag.
        verified: bool,
    },
    /// A dependency step is itself blocked (or cyclic).
    BlockedDependency {
        /// First blocked dependency step id.
        blocked_step: String,
    },
    /// A dependency names a step that does not exist.
    BlockedUnknownDependency {
        /// The missing step id.
        missing_step: String,
    },
    /// The step's typed target does not resolve (stale
    /// revision, unknown identity, catalog required, ...).
    BlockedTarget {
        /// Stable `SelectionError` code.
        code: String,
        /// Human-readable message.
        message: String,
    },
    /// Two steps share this id; dependencies on it would be
    /// ambiguous, so every step with the id is blocked.
    BlockedDuplicateId {
        /// The duplicated id.
        id: String,
    },
    /// The step sits on (or downstream of) a dependency
    /// cycle and can never become ready.
    BlockedCycle,
    /// Structurally malformed step (empty id/capability).
    InvalidInput {
        /// What is malformed.
        reason: String,
    },
}

/// Per-step validation outcome.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StepVerdict {
    /// Step id.
    pub step_id: String,
    /// Capability id the step named.
    pub capability: String,
    /// Readiness verdict.
    pub status: StepStatus,
    /// Human-readable detail (names the capability, the
    /// blocked dependency, or the unverified warning).
    pub detail: String,
}

/// Result of validating one plan: per-step verdicts, the
/// blockers named in prose, and the author's declared gaps
/// carried verbatim. `ready == true` only when every step
/// is ready.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PlanReport {
    /// Plan id.
    pub plan_id: String,
    /// Whether every step is ready.
    pub ready: bool,
    /// Verdict per step, in plan order.
    pub steps: Vec<StepVerdict>,
    /// One prose line per non-ready step, naming the
    /// capability/step that blocks it.
    pub blockers: Vec<String>,
    /// The plan's declared gaps, verbatim.
    pub declared_gaps: Vec<String>,
    /// Limits of validation (execution is NOT_RUN here).
    pub notes: Vec<String>,
}

/// Intrinsic verdicts for [`validate_plan`]: shape,
/// capability availability and target resolution per
/// step, before dependencies propagate.
fn plan_intrinsic_verdicts(
    plan: &CompositionPlan,
    by_capability: &HashMap<&str, &CapabilityPassport>,
    id_counts: &HashMap<&str, usize>,
    doc: &SceneDocument,
    ctx: &ResolutionContext<'_>,
) -> (Vec<Option<StepVerdict>>, Vec<bool>) {
    let mut verdicts: Vec<Option<StepVerdict>> = Vec::with_capacity(plan.steps.len());
    let mut awaiting: Vec<bool> = Vec::with_capacity(plan.steps.len());
    for step in &plan.steps {
        let verdict = if step.id.trim().is_empty() {
            StepVerdict {
                step_id: step.id.clone(),
                capability: step.capability.clone(),
                status: StepStatus::InvalidInput {
                    reason: "step id must be non-empty".to_string(),
                },
                detail: "step id must be non-empty".to_string(),
            }
        } else if step.capability.trim().is_empty() {
            StepVerdict {
                step_id: step.id.clone(),
                capability: step.capability.clone(),
                status: StepStatus::InvalidInput {
                    reason: format!("step '{}' names no capability", step.id),
                },
                detail: format!("step '{}' names no capability", step.id),
            }
        } else if id_counts[step.id.as_str()] > 1 {
            StepVerdict {
                step_id: step.id.clone(),
                capability: step.capability.clone(),
                status: StepStatus::BlockedDuplicateId {
                    id: step.id.clone(),
                },
                detail: format!("step id '{}' is duplicated in the plan", step.id),
            }
        } else {
            None.or_else(|| match by_capability.get(step.capability.as_str()) {
                None => Some(StepVerdict {
                    step_id: step.id.clone(),
                    capability: step.capability.clone(),
                    status: StepStatus::BlockedUnknownCapability {
                        capability: step.capability.clone(),
                    },
                    detail: format!(
                        "capability '{}' is not in the capability inventory; \
                         no operation is invented for it",
                        step.capability
                    ),
                }),
                Some(passport) if !passport.implemented || !passport.authorized => {
                    Some(StepVerdict {
                        step_id: step.id.clone(),
                        capability: step.capability.clone(),
                        status: StepStatus::BlockedUnavailable {
                            capability: step.capability.clone(),
                            implemented: passport.implemented,
                            verified: passport.verified,
                        },
                        detail: format!(
                            "capability '{}' is declared but not available \
                             (implemented={}, authorized={}, verified={})",
                            step.capability,
                            passport.implemented,
                            passport.authorized,
                            passport.verified
                        ),
                    })
                }
                Some(_) => match &step.target {
                    Some(target) => match resolve_ref(doc, ctx, target) {
                        Ok(_) => None,
                        Err(error) => Some(StepVerdict {
                            step_id: step.id.clone(),
                            capability: step.capability.clone(),
                            status: StepStatus::BlockedTarget {
                                code: error.code().to_string(),
                                message: error.message(),
                            },
                            detail: format!(
                                "step '{}' target does not resolve: {} ({})",
                                step.id,
                                error.code(),
                                error.message()
                            ),
                        }),
                    },
                    None => None,
                },
            })
            .unwrap_or(StepVerdict {
                step_id: step.id.clone(),
                capability: step.capability.clone(),
                status: StepStatus::Ready,
                detail: match by_capability.get(step.capability.as_str()) {
                    Some(passport) if !passport.verified => format!(
                        "capability '{}' is available but not contract-verified",
                        step.capability
                    ),
                    _ => format!("capability '{}' is available", step.capability),
                },
            })
        };
        awaiting.push(matches!(verdict.status, StepStatus::Ready));
        verdicts.push(Some(verdict));
    }
    (verdicts, awaiting)
}

/// Dependency propagation for [`validate_plan`]: awaiting
/// steps settle ready/blocked to a fixpoint; steps still
/// awaiting afterwards sit on a cycle.
fn plan_propagate_dependencies(
    plan: &CompositionPlan,
    id_counts: &HashMap<&str, usize>,
    known_ids: &BTreeSet<&str>,
    verdicts: &mut Vec<Option<StepVerdict>>,
    awaiting: &mut Vec<bool>,
) {
    let index_of: std::collections::HashMap<&str, usize> = plan
        .steps
        .iter()
        .enumerate()
        .filter(|(_, s)| id_counts[s.id.as_str()] == 1)
        .map(|(index, s)| (s.id.as_str(), index))
        .collect();
    loop {
        let mut progressed = false;
        for (index, step) in plan.steps.iter().enumerate() {
            if !awaiting[index] {
                continue;
            }
            let mut settled: Option<StepVerdict> = None;
            let mut all_ready = true;
            for dep in &step.depends_on {
                if !known_ids.contains(dep.as_str()) {
                    settled = Some(StepVerdict {
                        step_id: step.id.clone(),
                        capability: step.capability.clone(),
                        status: StepStatus::BlockedUnknownDependency {
                            missing_step: dep.clone(),
                        },
                        detail: format!("step '{}' depends on unknown step '{dep}'", step.id),
                    });
                    break;
                }
                match index_of.get(dep.as_str()) {
                    // Duplicated id: its steps are blocked, so
                    // dependents inherit the block by name.
                    None => {
                        settled = Some(StepVerdict {
                            step_id: step.id.clone(),
                            capability: step.capability.clone(),
                            status: StepStatus::BlockedDependency {
                                blocked_step: dep.clone(),
                            },
                            detail: format!(
                                "step '{}' is blocked by dependency '{dep}' \
                                 (duplicated step id)",
                                step.id
                            ),
                        });
                        break;
                    }
                    Some(&dep_index) => {
                        if awaiting[dep_index] {
                            all_ready = false;
                            continue;
                        }
                        if matches!(
                            verdicts[dep_index].as_ref().map(|v| &v.status),
                            Some(StepStatus::Ready)
                        ) {
                            continue;
                        }
                        settled = Some(StepVerdict {
                            step_id: step.id.clone(),
                            capability: step.capability.clone(),
                            status: StepStatus::BlockedDependency {
                                blocked_step: dep.clone(),
                            },
                            detail: format!("step '{}' is blocked by dependency '{dep}'", step.id),
                        });
                        break;
                    }
                }
            }
            if settled.is_none() && all_ready {
                awaiting[index] = false; // settled ready (placeholder stands)
                progressed = true;
            } else if let Some(verdict) = settled {
                verdicts[index] = Some(verdict);
                awaiting[index] = false;
                progressed = true;
            }
        }
        if !progressed {
            break;
        }
    }
    for (index, step) in plan.steps.iter().enumerate() {
        if awaiting[index] {
            verdicts[index] = Some(StepVerdict {
                step_id: step.id.clone(),
                capability: step.capability.clone(),
                status: StepStatus::BlockedCycle,
                detail: format!(
                    "step '{}' cannot become ready: dependency cycle (or a \
                     dependency chain leading into one)",
                    step.id
                ),
            });
            awaiting[index] = false;
        }
    }
}

/// Assemble the [`PlanReport`] from settled verdicts.
fn plan_report_from_verdicts(
    plan: &CompositionPlan,
    verdicts: Vec<Option<StepVerdict>>,
) -> PlanReport {
    let steps: Vec<StepVerdict> = verdicts.into_iter().map(Option::unwrap).collect();
    let blockers: Vec<String> = steps
        .iter()
        .filter(|verdict| !matches!(verdict.status, StepStatus::Ready))
        .map(|verdict| format!("step '{}' blocked: {}", verdict.step_id, verdict.detail))
        .collect();
    PlanReport {
        plan_id: plan.id.clone(),
        ready: blockers.is_empty(),
        steps,
        blockers,
        declared_gaps: plan.gaps.clone(),
        notes: vec![
            "a composition plan is data: validation executes nothing and \
             mutates nothing (NOT_RUN: plan execution — apply work through \
             the ChangeSet surfaces)"
                .to_string(),
        ],
    }
}

/// Validate a composition plan against the derived
/// passports and the document. Pure: executes nothing,
/// mutates nothing, invents nothing — a capability the
/// inventory does not have (or has only as not-implemented)
/// blocks its step by name, and dependents inherit the
/// block through their dependency verdicts.
pub fn validate_plan(
    plan: &CompositionPlan,
    passports: &[CapabilityPassport],
    doc: &SceneDocument,
    ctx: &ResolutionContext<'_>,
) -> PlanReport {
    use std::collections::HashMap;
    let by_capability: HashMap<&str, &CapabilityPassport> =
        passports.iter().map(|p| (p.id, p)).collect();
    let mut id_counts: HashMap<&str, usize> = HashMap::new();
    for step in &plan.steps {
        *id_counts.entry(step.id.as_str()).or_default() += 1;
    }
    let known_ids: BTreeSet<&str> = plan.steps.iter().map(|s| s.id.as_str()).collect();

    // Intrinsic verdicts first (shape, capability, target).
    // An intrinsically-ready verdict is a placeholder:
    // `awaiting[i]` stays true until its dependencies have
    // all settled ready (or blocked it).
    let (mut verdicts, mut awaiting) =
        plan_intrinsic_verdicts(plan, &by_capability, &id_counts, doc, ctx);

    // Dependency propagation to a fixpoint. Awaiting steps
    // settle when a dependency is blocked (they inherit the
    // block, naming it) or when every dependency is settled
    // ready. Steps still awaiting at the fixpoint sit on —
    // or downstream of — a cycle.
    plan_propagate_dependencies(plan, &id_counts, &known_ids, &mut verdicts, &mut awaiting);

    plan_report_from_verdicts(plan, verdicts)
}

// ─────────────────────────────────────────────────────────────────────────────
// Service layer (SDK core; CLI/MCP funnel through it — TASK-249)
// ─────────────────────────────────────────────────────────────────────────────

#[cfg(not(target_arch = "wasm32"))]
use crate::scene_service::SceneService;
#[cfg(not(target_arch = "wasm32"))]
use crate::selection_service::SelectionStoreError;

#[cfg(not(target_arch = "wasm32"))]
impl SceneService {
    /// Run a discovery query against the scene stored at
    /// `path` (TASK-249 SDK surface): reads the scene and
    /// the project catalog, builds the borrowed design
    /// context from the project's own registers (installed
    /// kits/generators, derived GDD index, the document's
    /// rig/clips), and runs the one [`discover`] core — the
    /// same core the CLI and MCP surfaces execute. Read-
    /// only: nothing is written. Register reads that fail
    /// degrade to declared `NOT_RUN` notes (that source is
    /// skipped), never to invented data; Lab/world/locale
    /// sources have no store-backed context in this path
    /// and are declared `NOT_RUN` by the lens evaluation.
    pub fn discover_at(
        &self,
        path: &str,
        query: &DiscoveryQuery,
    ) -> Result<DiscoveryResult, SelectionStoreError> {
        use crate::design_lens::{
            DesignLensContext, GddIndex, RefUniverse, rebuild_index_from_store,
        };
        use crate::extension::generator::read_installed_generators;
        use crate::extension::kit::read_installed_kits;
        use crate::ports::project_store::ProjectStore;

        let (_, doc) = self.read_scene(path)?;
        let catalog = self.load_catalog()?;
        let store: &dyn ProjectStore = self.store().as_ref();
        let mut build_notes: Vec<String> = Vec::new();

        let kits = match read_installed_kits(store) {
            Ok(kits) => kits,
            Err(error) => {
                build_notes.push(format!("installed kits NOT_RUN: {error}"));
                Vec::new()
            }
        };
        let generator_ids: Vec<String> = match read_installed_generators(store) {
            Ok(records) => records
                .into_iter()
                .map(|record| record.manifest.id)
                .collect(),
            Err(error) => {
                build_notes.push(format!("installed generators NOT_RUN: {error}"));
                Vec::new()
            }
        };
        let scene_ids: Vec<String> = match store.list("scenes/") {
            Ok(entries) => entries
                .iter()
                .filter_map(|entry| {
                    let file = entry.path.rsplit('/').next()?;
                    let stem = file
                        .strip_suffix(".scene.json")
                        .unwrap_or_else(|| file.rsplit_once('.').map_or(file, |(head, _)| head));
                    (!stem.is_empty()).then(|| stem.to_string())
                })
                .collect(),
            Err(_) => Vec::new(),
        };
        let universe = RefUniverse::new()
            .with_kits(&kits)
            .with_generators(&generator_ids)
            .with_scenes(&scene_ids);
        let gdd_index: Option<GddIndex> = match rebuild_index_from_store(store, &universe) {
            Ok(index) => Some(index),
            Err(crate::design_lens::DesignLensError::GddNotFound(_)) => {
                build_notes.push(
                    "gdd source NOT_RUN: no linked design document in this project".to_string(),
                );
                None
            }
            Err(error) => {
                build_notes.push(format!("gdd source NOT_RUN: {error}"));
                None
            }
        };

        let rig_state = doc.rig_studio();
        let scene_clips = doc.animation_clips();
        let design_ctx = DesignLensContext {
            gdd_index: gdd_index.as_ref(),
            lab: None,
            rig: rig_state.as_ref(),
            scene_clips: &scene_clips,
            kits: &kits,
            generator_ids: &generator_ids,
            world: None,
            locales: None,
        };
        let passports = editor_protocol::passports();
        let mut result = discover(&doc, catalog.as_ref(), &design_ctx, query, &passports)?;
        let mut notes = build_notes;
        notes.append(&mut result.notes);
        result.notes = notes;
        Ok(result)
    }

    /// Validate a composition plan against the scene
    /// stored at `path` and the derived passports
    /// (TASK-249 SDK surface). The plan is data: validation
    /// executes nothing, writes nothing, and invents no
    /// operations — a step needing an absent capability
    /// comes back blocked by name in the report.
    pub fn plan_at(
        &self,
        path: &str,
        plan: &CompositionPlan,
    ) -> Result<PlanReport, SelectionStoreError> {
        let (_, doc) = self.read_scene(path)?;
        let catalog = self.load_catalog()?;
        let passports = editor_protocol::passports();
        Ok(validate_plan(
            plan,
            &passports,
            &doc,
            &ResolutionContext {
                catalog: catalog.as_ref(),
            },
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::design_lens::{GddDocument, GddIndex, RefUniverse};
    use editor_model::ComponentInstance;
    use editor_model::document::Entity;
    use editor_model::ids::LocalId;
    use editor_model::semantic_selection::Selection;
    use editor_protocol::{
        CapabilityEffect, CapabilityEntry, CapabilityStatus, CapabilitySurface, passport_for,
    };
    use serde_json::json;
    use std::collections::BTreeMap;

    fn sprite_entity(id: &str, name: &str) -> Entity {
        Entity {
            id: StableId::new(id),
            local_id: LocalId::new(id),
            name: name.to_string(),
            parent: None,
            components: vec![ComponentInstance {
                type_id: editor_model::schema::ComponentTypeId::new("editor.Sprite2D"),
                values: json!({ "clip": "walk" }),
            }],
            extension_data: BTreeMap::new(),
        }
    }

    fn doc() -> SceneDocument {
        let mut doc = SceneDocument::default();
        doc.scene_id = "main".to_string();
        doc.name = "main".to_string();
        doc.entities.push(sprite_entity("hero", "Hero"));
        doc.entities.push(sprite_entity("npc", "Npc"));
        doc
    }

    fn passports() -> Vec<CapabilityPassport> {
        editor_protocol::passports()
    }

    fn empty_design_ctx() -> DesignLensContext<'static> {
        DesignLensContext::default()
    }

    fn walk_ref_pages(
        doc: &SceneDocument,
        catalog: Option<&SceneAssetCatalog>,
        design_ctx: &DesignLensContext<'_>,
        base: &DiscoveryQuery,
    ) -> Vec<DiscoveredRef> {
        let mut out = Vec::new();
        let mut offset = 0usize;
        loop {
            let mut query = base.clone();
            query.offset = offset;
            query.limit = 1;
            let page =
                discover(doc, catalog, design_ctx, &query, &passports()).expect("discovery page");
            out.extend(page.refs.iter().cloned());
            match page.next_offset {
                Some(next) => offset = next,
                None => break,
            }
        }
        out
    }

    #[test]
    fn paginated_query_returns_resolvable_refs_and_available_capabilities() {
        let doc = doc();
        let selection = Selection::single(SemanticRef::for_entity(&doc, StableId::new("hero")));
        let query = DiscoveryQuery {
            selection: Some(selection),
            scene_lenses: vec![LensKind::Visual, LensKind::Delivery],
            surface: Some(CapabilitySurface::Cli),
            limit: 100,
            ..DiscoveryQuery::default()
        };
        let result =
            discover(&doc, None, &empty_design_ctx(), &query, &passports()).expect("discovery");
        assert_eq!(result.context_target_kinds, vec!["entity"]);
        assert!(!result.refs.is_empty());
        for r in &result.refs {
            assert!(r.resolves, "every emitted ref must resolve: {r:?}");
            if let Some(semantic_ref) = &r.semantic_ref {
                resolve_ref(&doc, &ResolutionContext::default(), semantic_ref)
                    .expect("semantic ref really resolves");
            }
        }
        // Delivery items resolve against the inventory.
        assert!(
            result
                .refs
                .iter()
                .any(|r| r.ref_path.starts_with("capabilities/")),
            "delivery projection present: {:?}",
            result.refs.iter().map(|r| &r.ref_path).collect::<Vec<_>>()
        );
        // Available + verified capabilities for the CLI context.
        // TASK-271 corrected the passports: `selection.resolve`
        // is Cli/Sdk only (editor-mcp-server wires no handler for
        // it), so it must be listed here and must not be offered
        // on Mcp (checked below).
        let hit = result
            .capabilities
            .iter()
            .find(|hit| hit.id == "selection.resolve")
            .expect("CLI-available selection.resolve listed");
        assert!(hit.implemented && hit.authorized && hit.verified);
        assert!(hit.surfaces.contains(&CapabilitySurface::Cli));
        for hit in &result.capabilities {
            assert!(
                hit.surfaces.contains(&CapabilitySurface::Cli),
                "hit {} offered for Cli without that surface: {:?}",
                hit.id,
                hit.surfaces
            );
            assert!(hit.implemented && hit.authorized);
        }
        // MCP context (TASK-271): discovery itself is served on
        // Mcp, `selection.*` is not. Walk the capability pages
        // for real instead of trusting a single page.
        let mut mcp_query = query.clone();
        mcp_query.surface = Some(CapabilitySurface::Mcp);
        let mut mcp_hits: Vec<CapabilityHit> = Vec::new();
        let mut mcp_offset = 0usize;
        loop {
            mcp_query.offset = mcp_offset;
            let page = discover(&doc, None, &empty_design_ctx(), &mcp_query, &passports())
                .expect("MCP discovery");
            mcp_hits.extend(page.capabilities.iter().cloned());
            match page.capabilities_next_offset {
                Some(next) => mcp_offset = next,
                None => break,
            }
        }
        assert!(
            !mcp_hits.iter().any(|hit| hit.id == "selection.resolve"),
            "MCP must not offer selection.resolve (no handler wired): {:?}",
            mcp_hits.iter().map(|hit| &hit.id).collect::<Vec<_>>()
        );
        let mcp_hit = mcp_hits
            .iter()
            .find(|hit| hit.id == "discovery.query")
            .expect("MCP-available discovery.query listed");
        assert!(mcp_hit.implemented && mcp_hit.authorized && mcp_hit.verified);
        assert!(mcp_hit.surfaces.contains(&CapabilitySurface::Mcp));
        // Paging partitions the refs: no overlap, no gaps.
        let walked = walk_ref_pages(&doc, None, &empty_design_ctx(), &query);
        assert_eq!(walked.len(), result.total_refs);
        let paths: BTreeSet<&str> = walked.iter().map(|r| r.ref_path.as_str()).collect();
        assert_eq!(paths.len(), walked.len(), "pages must not overlap");
    }

    #[test]
    fn selection_scopes_scene_entity_items_to_context() {
        let doc = doc();
        let selection = Selection::single(SemanticRef::for_entity(&doc, StableId::new("hero")));
        let query = DiscoveryQuery {
            selection: Some(selection),
            scene_lenses: vec![LensKind::Visual],
            ..DiscoveryQuery::default()
        };
        let result =
            discover(&doc, None, &empty_design_ctx(), &query, &passports()).expect("discovery");
        let paths: Vec<&str> = result.refs.iter().map(|r| r.ref_path.as_str()).collect();
        assert!(paths.contains(&"entities/hero"), "{paths:?}");
        assert!(
            !paths.contains(&"entities/npc"),
            "unselected entity must be scoped out: {paths:?}"
        );
    }

    #[test]
    fn stale_selection_fails_query_typed() {
        let mut doc = doc();
        let selection = Selection::single(SemanticRef::for_entity(&doc, StableId::new("hero")));
        doc.entities[0].name = "Moved".to_string();
        let query = DiscoveryQuery {
            selection: Some(selection),
            ..DiscoveryQuery::default()
        };
        let err = discover(&doc, None, &empty_design_ctx(), &query, &passports())
            .expect_err("stale context must fail");
        assert_eq!(err.code().as_str(), "revision_conflict");
    }

    #[test]
    fn dangling_gdd_citation_is_excluded_and_declared() {
        let gdd =
            GddDocument::parse("# Design\n- [missing](asset:missing/path)\n- [here](scene:main)\n");
        let universe = RefUniverse::new().with_scenes(&["main".to_string()]);
        let index = GddIndex::build(&gdd, &universe);
        let ctx = DesignLensContext {
            gdd_index: Some(&index),
            ..DesignLensContext::default()
        };
        let query = DiscoveryQuery {
            design_lenses: vec!["design".to_string()],
            ..DiscoveryQuery::default()
        };
        let result = discover(&doc(), None, &ctx, &query, &passports())
            .expect("discovery over GDD citations");
        let paths: Vec<&str> = result.refs.iter().map(|r| r.ref_path.as_str()).collect();
        assert!(paths.contains(&"scene:main"), "{paths:?}");
        assert!(
            !paths.contains(&"asset:missing/path"),
            "dangling citation must not be returned: {paths:?}"
        );
        assert!(
            result.notes.iter().any(|note| note.contains("excluded")),
            "exclusion declared in notes: {:?}",
            result.notes
        );
    }

    fn step(id: &str, capability: &str, depends_on: &[&str]) -> PlanStep {
        PlanStep {
            id: id.to_string(),
            capability: capability.to_string(),
            depends_on: depends_on.iter().map(|d| d.to_string()).collect(),
            target: None,
            note: String::new(),
        }
    }

    #[test]
    fn plan_names_missing_capability_and_blocks_dependents() {
        let doc = doc();
        let plan = CompositionPlan {
            id: "hero-plan".to_string(),
            intent: None,
            steps: vec![
                step("resolve-it", "bogus.capability", &[]),
                step("use-it", "selection.resolve", &["resolve-it"]),
            ],
            gaps: vec!["cape physics deferred".to_string()],
        };
        let report = validate_plan(&plan, &passports(), &doc, &ResolutionContext::default());
        assert!(!report.ready);
        assert_eq!(report.declared_gaps, vec!["cape physics deferred"]);
        match &report.steps[0].status {
            StepStatus::BlockedUnknownCapability { capability } => {
                assert_eq!(capability, "bogus.capability");
            }
            other => panic!("expected unknown-capability block, got {other:?}"),
        }
        assert!(
            report.steps[0].detail.contains("bogus.capability"),
            "block names the missing capability: {}",
            report.steps[0].detail
        );
        match &report.steps[1].status {
            StepStatus::BlockedDependency { blocked_step } => {
                assert_eq!(blocked_step, "resolve-it");
            }
            other => panic!("expected dependency block, got {other:?}"),
        }
        assert!(report.blockers.len() == 2);
    }

    // TASK-321: the canonical inventory declares no not-implemented
    // entry any more — TASK-277 deleted the dead `*Api` trait rows
    // (no production adapter; the dispatch entry points are the sole
    // contract), so picking `!implemented` from `passports()` finds
    // nothing. The block-by-name guarantee is re-exercised against
    // the real derivation instead: a synthetic `not-implemented`
    // entry (the declared `entity.duplicate` gap: no dispatch
    // equivalent, no inventory row) run through `passport_for` and
    // appended to the canonical passport set, mirroring the
    // synthetic negative cases of the TASK-187 gate.
    #[test]
    fn plan_blocks_unavailable_capability_by_name() {
        let doc = doc();
        let unavailable = passport_for(&CapabilityEntry {
            id: "entity.duplicate",
            api: "editor-cli",
            operation: "entity.duplicate",
            status: CapabilityStatus::NotImplemented,
            adapter: "none",
            contract: "editor-scene-cli subcommand",
            effect: CapabilityEffect::Write,
            surfaces: &[
                CapabilitySurface::Gui,
                CapabilitySurface::Cli,
                CapabilitySurface::Sdk,
                CapabilitySurface::Mcp,
                CapabilitySurface::CodeMode,
            ],
            ui_only_surfaces: &[],
        });
        assert!(!unavailable.implemented);
        assert!(!unavailable.authorized);
        assert!(!unavailable.verified);
        assert!(
            unavailable.exception.is_some(),
            "not-implemented passport must carry a justified exception"
        );
        let mut passport_set = passports();
        passport_set.push(unavailable.clone());
        let plan = CompositionPlan {
            id: "unavailable-plan".to_string(),
            intent: None,
            steps: vec![step("only", unavailable.id, &[])],
            gaps: Vec::new(),
        };
        let report =
            validate_plan(&plan, &passport_set, &doc, &ResolutionContext::default());
        assert!(!report.ready);
        match &report.steps[0].status {
            StepStatus::BlockedUnavailable {
                capability,
                implemented,
                verified,
            } => {
                assert_eq!(capability, unavailable.id);
                assert!(!implemented);
                assert!(!verified);
            }
            other => panic!("expected unavailable block, got {other:?}"),
        }
        assert!(
            report.steps[0].detail.contains(unavailable.id),
            "block detail must name the capability: {}",
            report.steps[0].detail
        );
        assert!(
            report
                .blockers
                .iter()
                .any(|b| b.contains(unavailable.id)),
            "blockers must name the capability: {:?}",
            report.blockers
        );
    }

    #[test]
    fn plan_ready_when_capabilities_and_target_resolve() {
        let doc = doc();
        let target = SemanticRef::for_entity(&doc, StableId::new("hero"));
        let plan = CompositionPlan {
            id: "ready-plan".to_string(),
            intent: None,
            steps: vec![
                PlanStep {
                    target: Some(target),
                    ..step("resolve-it", "selection.resolve", &[])
                },
                step("annotate-it", "selection.annotate", &["resolve-it"]),
            ],
            gaps: Vec::new(),
        };
        let report = validate_plan(&plan, &passports(), &doc, &ResolutionContext::default());
        assert!(report.ready, "blockers: {:?}", report.blockers);
        assert!(report.blockers.is_empty());
    }

    #[test]
    fn plan_dependency_cycle_blocks_by_name() {
        let doc = doc();
        let plan = CompositionPlan {
            id: "cycle-plan".to_string(),
            intent: None,
            steps: vec![
                step("a", "selection.resolve", &["b"]),
                step("b", "selection.resolve", &["a"]),
            ],
            gaps: Vec::new(),
        };
        let report = validate_plan(&plan, &passports(), &doc, &ResolutionContext::default());
        assert!(!report.ready);
        for verdict in &report.steps {
            assert!(
                matches!(verdict.status, StepStatus::BlockedCycle),
                "step {} must be cycle-blocked: {:?}",
                verdict.step_id,
                verdict.status
            );
        }
    }
}
