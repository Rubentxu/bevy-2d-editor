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
use editor_model::logic_graph::LogicNodeRole;
use editor_model::logic_registry::{DestinationSupport, LogicDestination, node_type_support};
use editor_model::scene_asset_catalog::SceneAssetCatalog;
use editor_model::semantic_selection::{
    ResolutionContext, ResolvedRef, Selection, SelectionError, SemanticIntent, SemanticRef,
    SemanticTarget, document_revision, resolve_intent, resolve_ref, resolve_selection,
};
use editor_protocol::CapabilityEffect;
use editor_protocol::CapabilityPassport;
use editor_protocol::CapabilitySurface;
use editor_protocol::EvidenceStatus;
use editor_protocol::inventory::{
    CapabilityAbsence, CapabilityConsultationRequest, ConsultedCapability, capability_family,
    consult_capabilities, passport_by_id,
};
use editor_protocol::lenses::{
    DEFAULT_LENS_LIMIT, LensKind, LensQuery, MAX_LENS_LIMIT, query_lens, resolve_item,
};
use editor_protocol::passport_mcp_not_applicable;
use serde::{Deserialize, Serialize};

use crate::design_lens::{
    DesignLensContext, DesignLensDef, DesignRef, RefVerdict, builtin_lens, evaluate_lens,
};
use crate::gallery::{GalleryEntry, GalleryPreview};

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
    /// Operation axis (TASK-826): exact passport id
    /// (`component.set_field`) or family (`entity`) to
    /// consult; `None` consults every operation. An unknown
    /// operation offers nothing (typed operation-mismatch
    /// exclusions in the absence note), never a broadening.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub operation: Option<String>,
    /// Permission axis (TASK-826): permissions the consulted
    /// session holds. When supplied, capabilities whose
    /// `required_permission` is absent are filtered out
    /// before any context is delivered (listed flagged only
    /// with `include_unavailable`); when absent (`None`), the
    /// axis is not supplied — legacy callers keep the
    /// pre-TASK-826 listing with `permission_granted: false`
    /// on every hit. The exposing surface's dispatch gate
    /// remains the only grant authority; this filter only
    /// stops context delivery for operations the session
    /// already knows it may not use.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub granted_permissions: Option<Vec<String>>,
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
/// reads the inventory, it never re-declares it. TASK-714
/// completes the projection: `family`, `evidence` and
/// `exception` are carried too, so the hit is the whole
/// passport plus its derived family, never a second schema
/// that can drift from the inventory's.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CapabilityHit {
    /// Inventory/passport id (`selection.resolve`, ...).
    pub id: String,
    /// Capability family derived from the id spelling
    /// (`editor_protocol::inventory::capability_family`):
    /// the segment before the first `.`.
    pub family: String,
    /// Contract source from the passport.
    pub contract: String,
    /// Side-effect class.
    pub effect: CapabilityEffect,
    /// Permission an authorizing surface must hold.
    pub required_permission: String,
    /// Applicable surfaces.
    pub surfaces: Vec<CapabilitySurface>,
    /// Unified status from the passport (TASK-290).
    pub evidence: EvidenceStatus,
    /// Declared context exception from the passport, when the
    /// operation has no applicable adapter on some surface.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exception: Option<String>,
    /// A working adapter backs the operation somewhere.
    pub implemented: bool,
    /// Implemented AND exposed on at least one surface.
    pub authorized: bool,
    /// Implemented AND exercised by a contract test.
    pub verified: bool,
    /// TASK-826: whether the consulted session's supplied
    /// granted set holds `required_permission`. Always
    /// `false` when the query supplied no permission axis.
    #[serde(default)]
    pub permission_granted: bool,
}

impl From<&CapabilityPassport> for CapabilityHit {
    fn from(passport: &CapabilityPassport) -> Self {
        Self {
            family: capability_family(passport.id).to_string(),
            id: passport.id.to_string(),
            contract: passport.contract.to_string(),
            effect: passport.effect,
            required_permission: passport.required_permission.to_string(),
            surfaces: passport.surfaces.to_vec(),
            evidence: passport.evidence,
            exception: passport.exception.map(str::to_string),
            implemented: passport.implemented,
            authorized: passport.authorized,
            verified: passport.verified,
            permission_granted: false,
        }
    }
}

impl CapabilityHit {
    /// Hit for one consulted passport (TASK-826): the passport
    /// verbatim plus the consulted session's permission verdict.
    fn from_consulted(consulted: &ConsultedCapability<'_>) -> Self {
        Self {
            permission_granted: consulted.permission_granted,
            ..Self::from(consulted.passport)
        }
    }
}

/// The matching capability hits assembled by family
/// (TASK-714): families in first-appearance (inventory)
/// order, hits in inventory order within each family. Pure
/// assembly over the flat hit list — the same hits, grouped;
/// pagination still applies to the flat list.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CapabilityFamily {
    /// Family name (`scene`, `selection`, ...), derived from
    /// the hit ids by `capability_family`.
    pub family: String,
    /// Hits of this family, in inventory order.
    pub hits: Vec<CapabilityHit>,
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
    /// Document revision the context was resolved against
    /// (TASK-826): the revision a client cites as
    /// `expected_revision` when it edits from this context.
    /// A stale selection fails the whole query before this
    /// revision is delivered, so context never arrives
    /// pre-expired.
    pub revision: String,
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
    /// The same matching hits assembled by family over the
    /// full (pre-pagination) match set, in inventory order
    /// (TASK-714). Empty when no capability matches.
    #[serde(default)]
    pub capability_families: Vec<CapabilityFamily>,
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
            push_discovered_ref(
                seen_paths,
                refs,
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
                push_discovered_ref(
                    seen_paths,
                    refs,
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
            push_discovered_ref(
                seen_paths,
                refs,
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
/// context, from the derived passports only, through the
/// inventory's own pre-context consultation
/// (`consult_capabilities`, TASK-826): operation, destination
/// (surface) and granted-permission axes filter BEFORE any
/// hit is delivered, with every exclusion named by its typed
/// cause. This phase adds only the query's verified selector
/// on top, preserving inventory order throughout. The
/// selection axis runs earlier: selection resolution above
/// fails typed on stale refs, so no context — capabilities
/// included — is delivered for a stale selection.
fn discover_capability_hits(
    query: &DiscoveryQuery,
    passports: &[CapabilityPassport],
) -> (Vec<CapabilityHit>, Vec<(&'static str, CapabilityAbsence)>) {
    let granted: Option<Vec<&str>> = query
        .granted_permissions
        .as_ref()
        .map(|permissions| permissions.iter().map(String::as_str).collect());
    let consultation = consult_capabilities(
        passports,
        &CapabilityConsultationRequest {
            operation: query.operation.as_deref(),
            surface: query.surface,
            granted_permissions: granted.as_deref(),
            include_unavailable: query.include_unavailable,
        },
    );
    let hits = consultation
        .offered
        .iter()
        .filter(|consulted| !query.only_verified || consulted.passport.verified)
        .map(CapabilityHit::from_consulted)
        .collect();
    (hits, consultation.excluded)
}

/// Assemble flat hits into families (TASK-714): first
/// appearance of the family in the hit list fixes the family
/// order; hits keep their relative (inventory) order inside
/// each family. Pure grouping — no hit is added, dropped or
/// reordered relative to its family siblings.
fn assemble_capability_families(hits: &[CapabilityHit]) -> Vec<CapabilityFamily> {
    let mut families: Vec<CapabilityFamily> = Vec::new();
    for hit in hits {
        match families
            .iter_mut()
            .find(|family| family.family == hit.family)
        {
            Some(family) => family.hits.push(hit.clone()),
            None => families.push(CapabilityFamily {
                family: hit.family.clone(),
                hits: vec![hit.clone()],
            }),
        }
    }
    families
}

/// Absence note for the capability projection (TASK-714 AC2,
/// TASK-826): counts, per typed absence cause, the passports
/// the consultation left out — so an absent capability is
/// explained, never silently dropped. Operation-mismatch
/// exclusions are the caller's own requested filter, not an
/// absence, and are not counted here. Only emitted when
/// something was actually excluded and unavailable
/// capabilities were not requested (when they are, every
/// absence is listed as a hit with its flags).
fn capability_absence_note(
    query: &DiscoveryQuery,
    excluded: &[(&'static str, CapabilityAbsence)],
    offered: usize,
) -> Option<String> {
    if query.include_unavailable {
        return None;
    }
    let mut counts: Vec<(CapabilityAbsence, usize)> = Vec::new();
    for (_, absence) in excluded {
        if *absence == CapabilityAbsence::OperationMismatch {
            continue;
        }
        match counts.iter_mut().find(|(cause, _)| cause == absence) {
            Some((_, count)) => *count += 1,
            None => counts.push((*absence, 1)),
        }
    }
    if counts.is_empty() {
        return None;
    }
    counts.sort_by_key(|(cause, _)| {
        CapabilityAbsence::ALL
            .iter()
            .position(|candidate| candidate == cause)
            .unwrap_or(usize::MAX)
    });
    let causes: Vec<String> = counts
        .iter()
        .map(|(cause, count)| format!("{}={count}", cause.wire_name()))
        .collect();
    let scope = match query.surface {
        Some(surface) => format!("for surface {surface:?}"),
        None => "in this projection".to_string(),
    };
    Some(format!(
        "capability projection {scope}: {offered} offered; absent: {} \
         (request include_unavailable to list them with their flags)",
        causes.join(", ")
    ))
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
    excluded += discover_design_refs(design_ctx, query, &mut seen_paths, &mut refs, &mut notes)?;
    if excluded > 0 {
        notes.push(format!(
            "{excluded} projected reference(s) excluded because they \
             no longer resolve against their source"
        ));
    }

    // Capabilities for the context: derived passports only,
    // through the pre-context consultation (operation /
    // destination / permission axes, TASK-826) plus the
    // query's verification selector — no parallel catalog, no
    // invented relevance. The selection axis already ran
    // above: a stale selection failed the whole query typed,
    // so no capability context is delivered for it. The
    // exclusions are declared by typed absence cause
    // (TASK-714), and the match set is assembled by family
    // over the full pre-pagination hits.
    let (hits, excluded) = discover_capability_hits(query, passports);
    if let Some(note) = capability_absence_note(query, &excluded, hits.len()) {
        notes.push(note);
    }
    let capability_families = assemble_capability_families(&hits);

    let limit = query.effective_limit();
    let (refs_page, next_offset) = paginate(&refs, query.offset, limit);
    let (caps_page, caps_next) = paginate(&hits, query.offset, limit);
    Ok(DiscoveryResult {
        scene_id: doc.scene_id.clone(),
        scene_name: doc.name.clone(),
        revision: document_revision(doc),
        context_target_kinds,
        total_refs: refs.len(),
        refs: refs_page,
        next_offset,
        total_capabilities: hits.len(),
        capabilities: caps_page,
        capabilities_next_offset: caps_next,
        capability_families,
        notes,
    })
}

// ─────────────────────────────────────────────────────────────────────────────
// Piece discovery: available / prepared / tested (TASK-594, AF-01 R22)
// ─────────────────────────────────────────────────────────────────────────────
//
// One intention query per piece — a logic node type, an inventory
// capability, or a gallery entry — answering three separate
// questions, each with its source cited in the answer:
//
// - *available*: the piece exists in its catalog/executor — a
//   seeded node evaluator (TASK-593 table), a declared inventory
//   passport, or a resolved gallery manifest presenting a live
//   source package.
// - *prepared*: it is loaded/registered for the named destination
//   or surface — the node's output is applied (or returned to the
//   caller) there, the passport exposes the operation on that
//   surface, or a `gallery.preview` against this project is
//   `ready`. A gap (an actuator whose output no applier consumes
//   in that destination, a sensor with no live producer there, an
//   MCP-excepted passport, an uninstalled kit dependency) is
//   reported as not-prepared with the cause named — never as
//   available-and-therefore-ready.
// - *tested*: current evidence is linked to the prepared verdict
//   — the TASK-593 registry guard for nodes, passport
//   `evidence=pass` for capabilities, the entry's committed test
//   reference (verified to exist at resolution) for gallery
//   entries. Inventory presence alone is never evidence.
//
// Nothing here is a second truth table: every verdict derives
// from the TASK-593 pure-data mirror
// (`editor_model::logic_registry::builtin_node_support`), the
// derived passports (`editor_protocol::passports`), or the
// resolved gallery entries plus a preview the caller ran — the
// same sources [`discover`] and the gallery service already
// read. The query executes nothing and registers nothing; it
// names what is missing (kit, permission, host, revision,
// evidence) instead of inventing operations to fill the hole.
// Appearing in the inventory never grants a permission: the
// passport's `required_permission` is reported, and the
// exposing surface's gate remains the only grantor.
//
// Two name disciplines (TASK-594 AC4): `runtime.inspect` is the
// real method name of the persistent SDK transport
// (`editor-sdk-server`), whose inventory passport is
// `editor-sdk.runtime-session` — the query resolves the method
// name to that passport and reports its true destination (SDK
// surface only; the passport's MCP/CodeMode exception is cited
// everywhere else). `session.inspect` names no dispatched
// operation anywhere, so it comes back unknown: the inventory
// is never completed by invention.
//
// ## LEGO composition levels are not identity spaces (TASK-665)
//
// The LEGO words — primitive → operation → capability →
// recipe → blueprint → kit → project → artifact → receipt —
// name composition heights and roles. [`PieceKind`] below is
// *not* that ladder: it enumerates the three identity spaces
// a [`PieceQuery`] can name, each resolved in its own register
// (`LogicNode` in the TASK-593 executor table, `Capability`
// in the derived passports, `GalleryEntry` in the resolved
// gallery manifests). Adding variants for the LEGO levels
// would corrupt queries: the same spelling resolves
// differently per register, and each axis (available /
// prepared / tested) derives from a different source per
// kind. The correspondence, with the real type behind each
// word — or its declared absence:
//
// - **primitive** — no single `Primitive` type. In discovery
//   it is the built-in logic node: a seeded sensor /
//   controller / actuator evaluator row in
//   `editor_model::logic_registry::builtin_node_support`
//   (`NodeTypeSupport`, TASK-593), queried as
//   `PieceKind::LogicNode`. Geometry/kernel "primitives"
//   elsewhere are different namespaces, never merged here.
// - **operation** — no operation enum in discovery: a
//   dispatched operation is named by
//   `editor_protocol::CapabilityEntry.operation` within its
//   `api` (its `contract` is the real dispatch entry point),
//   and a plan step references it through the capability id
//   ([`PlanStep::capability`]). `editor_model::LogicOperation`
//   is the logic-graph binding lifecycle, a different
//   namespace that must not be conflated with dispatch.
// - **capability** — `editor_protocol::CapabilityPassport`,
//   derived from a `CapabilityEntry` (`passports()` /
//   `passport_for`); queried as `PieceKind::Capability`. Not
//   to be confused with a kit's declared
//   `CapabilityDescriptor`s (`KitManifest::capabilities`),
//   which are package declarations, not inventory passports.
// - **recipe** — no `PieceKind`. Two real shapes: the typed
//   pure function `editor_model::recipes::RecipeDefinition`
//   (`RecipeId`, bound by `DerivativeBinding`, publishing a
//   fingerprinted `PublishedDerivative`), and by-name string
//   references: `KitContent::recipes` (e.g.
//   `platformer_jump`, reused — not defined — by the kit)
//   and `GalleryRecipeRef::ids` in a gallery manifest.
// - **blueprint** — no generic blueprint type or kind. The
//   real materialization is the procedural character
//   blueprint: `editor_model::character_blueprint::CharacterBlueprintParams`
//   → `generate_character_blueprint` →
//   `CharacterBlueprintOutcome` (a `RigStudioState`), run as
//   the C09 native generators `gen.character.biped` /
//   `gen.character.creature` (`GeneratorManifest` /
//   `NativeGenerator` in `crate::extension::generator`). A
//   gallery generator entry may *present* one; the blueprint
//   itself stays unqueryable as a piece.
// - **kit** — `crate::extension::kit::KitManifest` (`kit.json`
//   package, e.g. `kit.platformer`), installed through C09
//   into the extension registry and persisted in the project
//   store. The piece queried is never the kit id: it is the
//   gallery entry presenting the kit (`PieceKind::GalleryEntry`;
//   `gallery.platformer-kit` →
//   `source.expected_id == "kit.platformer"`), because
//   preparation (preview against a project) and evidence
//   (the entry's committed test) attach to the presentation.
// - **project** — no `Project` piece type: it is the query
//   context, a `ProjectStore` root
//   (`editor_model::ports::ProjectStore`) opened via
//   `SceneService::open_project`. Gallery preparation is
//   judged against that project (installed kits and
//   dependencies), never in the abstract.
// - **artifact** — a produced output, never a piece:
//   `PublishedDerivative::content` (recipes),
//   `GeneratedCandidate::bytes` (generators),
//   `SandboxArtifact` (bytes plus receipt), referenced
//   between composition steps by `TypedArtifactRef`
//   (TASK-265). Gallery `preview.artifacts` are declared
//   paths, not artifacts.
// - **receipt** — execution evidence about a run, never the
//   piece itself: `ArtifactReceipt` (sandbox generator
//   provenance), `ApplyReceipt` (kernel transaction),
//   `HistoryReceipt` (operation log) — and, outside the
//   product types, pipeline receipts
//   (`target/pipeline-receipts/*.json`). The `tested` axis
//   cites such evidence (passport `verified`, the entry's
//   committed test); a receipt accredits nothing about a
//   different piece or revision.
//
// Worked example (executable in this module's tests): the
// shipped `gallery.platformer-kit` entry resolves against
// `kits/platformer/kit.json`, previews ready against
// built-in availability, and answers available / prepared /
// tested as three separately sourced verdicts; the same
// entry with its test-file probe declared NOT_RUN — or a
// passport with `verified=false` — stays available (and
// prepared) yet untested. Query the kit through its gallery
// entry; do not widen `PieceKind`.

/// What kind of piece a [`PieceQuery`] names (TASK-594).
/// An identity space, not a LEGO composition level: recipe,
/// blueprint, kit, project, artifact and receipt heights are
/// deliberately absent — see the module correspondence
/// (TASK-665) and query a kit through its gallery entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PieceKind {
    /// A built-in logic-graph node type (`sensor.*`,
    /// `controller.*`, `actuator.*`).
    LogicNode,
    /// An inventory capability id (or the SDK method name
    /// `runtime.inspect`, resolved to its passport).
    Capability,
    /// A gallery entry id (`gallery.platformer-kit`, ...).
    GalleryEntry,
}

/// One intention: is this piece available, prepared for the
/// named destination/surface, and backed by linked evidence?
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PieceQuery {
    /// Piece identity in its kind's namespace.
    pub piece: String,
    /// Which namespace [`Self::piece`] names.
    pub kind: PieceKind,
    /// Logic destination token for node pieces: a
    /// `LogicDestination::as_str` spelling (`preview`,
    /// `headless`, `window`, `export`). Unknown or absent tokens
    /// are reported as blockers, never defaulted — preparation
    /// is only claimed per named destination.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub destination: Option<String>,
    /// Surface the piece must be prepared for (capabilities and
    /// gallery entries). `None` asks for preparation on any
    /// surface the passport/entry declares.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub surface: Option<CapabilitySurface>,
}

/// The short committed test a piece cites as its evidence.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PieceTestRef {
    /// Root-relative test file (gallery entries) or guard test
    /// file (logic nodes).
    pub file: String,
    /// Test name inside the file, for navigation.
    pub name: String,
    /// Exact command that runs the short test.
    pub command: String,
}

/// Answer of [`discover_piece`]: the three axes, each with its
/// source, plus the blocking causes named instead of hidden.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PieceStatus {
    /// Piece id as queried.
    pub piece: String,
    /// Namespace the piece was queried in.
    pub kind: PieceKind,
    /// Canonical id actually resolved (differs from [`Self::piece`]
    /// only for the `runtime.inspect` method-name alias).
    pub resolved_id: String,
    /// Whether the underlying operation itself executed and
    /// answered (gallery pieces with a caller-run preview).
    /// `ok` is *not* readiness: a preview can execute
    /// successfully (`operation_ok = true`) while `ready` stays
    /// false (TASK-594 AC1). `None` where this pure query ran no
    /// operation.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub operation_ok: Option<bool>,
    /// Exists in its catalog/executor (seeded evaluator,
    /// declared passport, resolved gallery entry).
    pub available: bool,
    /// Loaded/registered for the named destination/surface
    /// (or any declared surface when none was named).
    pub prepared: bool,
    /// Current evidence linked to the prepared verdict.
    /// `false` whenever not prepared, and never upgraded by
    /// inventory presence alone.
    pub tested: bool,
    /// Source proving (or denying) availability.
    pub available_source: String,
    /// Source proving (or denying, with cause) preparation.
    pub prepared_source: String,
    /// Source of the linked evidence (or why none is claimed).
    pub tested_source: String,
    /// Permission an authorizing surface must hold
    /// (capabilities only). Reported, never granted: inventory
    /// presence does not attribute permissions (TASK-594 AC2).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub required_permission: Option<String>,
    /// Parameter schema, source-wins (gallery entries; the
    /// same precedence `gallery.preview` validates with).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parameters_schema: Option<serde_json::Value>,
    /// Runnable example for the piece, verbatim (gallery
    /// entries' `example`; historical key `sdk_example`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub example: Option<String>,
    /// Short committed test citing the piece's evidence.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub short_test: Option<PieceTestRef>,
    /// Blocking causes, classified by what is missing (kit,
    /// permission, host, revision, evidence). Empty exactly
    /// when the piece is prepared for the named context.
    pub blockers: Vec<String>,
    /// Limits and lane declarations carried instead of hidden.
    pub notes: Vec<String>,
}

/// Short role token for source citations.
fn piece_role_token(role: LogicNodeRole) -> &'static str {
    match role {
        LogicNodeRole::Sensor => "sensor",
        LogicNodeRole::Controller => "controller",
        LogicNodeRole::Actuator => "actuator",
    }
}

/// Resolve a destination token through the enum's own
/// inventory — valid spellings are derived, never re-listed.
fn piece_destination_of(token: &str) -> Option<LogicDestination> {
    LogicDestination::ALL
        .iter()
        .copied()
        .find(|destination| destination.as_str() == token)
}

/// All-negative answer for a piece its namespace does not
/// contain: unknown is reported as unknown, with the reason.
fn unknown_piece(query: &PieceQuery, available_source: String, blocker: String) -> PieceStatus {
    PieceStatus {
        piece: query.piece.clone(),
        kind: query.kind,
        resolved_id: query.piece.clone(),
        operation_ok: None,
        available: false,
        prepared: false,
        tested: false,
        available_source,
        prepared_source: "not prepared: the piece is not available, so no destination or surface \
             can be prepared for it"
            .to_string(),
        tested_source: "no linked evidence: an absent piece has no execution evidence to cite"
            .to_string(),
        required_permission: None,
        parameters_schema: None,
        example: None,
        short_test: None,
        blockers: vec![blocker],
        notes: Vec::new(),
    }
}

/// Node piece: availability and per-destination preparation
/// derive from the TASK-593 table; evidence is its registry
/// guard test.
fn piece_status_node(query: &PieceQuery) -> PieceStatus {
    let piece = query.piece.clone();
    let Some(support) = node_type_support(&piece) else {
        return unknown_piece(
            query,
            "editor_model::logic_registry::node_type_support (TASK-593): no entry".to_string(),
            format!(
                "evidence: node type '{piece}' has no seeded executor in \
                 builtin_node_support (TASK-593); executing it is never invented"
            ),
        );
    };
    let role = piece_role_token(support.role);
    let available_source = format!(
        "builtin_node_support (TASK-593): '{piece}' is a seeded {role} executor \
         (mirror of editor_bevy::logic_evaluator::seed_builtin_evaluators), \
         not merely an authoring descriptor"
    );
    let mut blockers: Vec<String> = Vec::new();
    let (prepared, prepared_source) = match query.destination.as_deref() {
        None => {
            blockers.push(
                "host: no destination named; a node is prepared only per \
                 destination (preview|headless|window|export)"
                    .to_string(),
            );
            (
                false,
                "destination not named: preparation is per-destination and is \
                 never defaulted"
                    .to_string(),
            )
        }
        Some(token) => match piece_destination_of(token) {
            None => {
                let valid: Vec<&str> = LogicDestination::ALL
                    .iter()
                    .map(|destination| destination.as_str())
                    .collect();
                blockers.push(format!(
                    "host: unknown destination token '{token}'; valid tokens: {}",
                    valid.join("|")
                ));
                (
                    false,
                    format!("destination '{token}' names no LogicDestination"),
                )
            }
            Some(destination) => match support.support(destination) {
                DestinationSupport::Works => (
                    true,
                    format!(
                        "builtin_node_support '{piece}' in {} = Works (live inputs; \
                         actuator output applied by the destination or returned \
                         to the headless caller)",
                        destination.as_str()
                    ),
                ),
                DestinationSupport::EvaluatesNotApplied => {
                    blockers.push(format!(
                        "host: node '{piece}' evaluates in '{}' but its actuator \
                         output has no applier there (evaluates-not-applied, \
                         TASK-593); inside '{}' it is not prepared — appearing \
                         available there would be a lie by omission",
                        destination.as_str(),
                        destination.as_str()
                    ));
                    (
                        false,
                        format!(
                            "builtin_node_support '{piece}' in {} = EvaluatesNotApplied",
                            destination.as_str()
                        ),
                    )
                }
                DestinationSupport::EvaluatesInert => {
                    blockers.push(format!(
                        "host: node '{piece}' runs on an inert sensor input in \
                         '{}' (no live producer outside the editor preview, \
                         TASK-593); it can never fire there",
                        destination.as_str()
                    ));
                    (
                        false,
                        format!(
                            "builtin_node_support '{piece}' in {} = EvaluatesInert",
                            destination.as_str()
                        ),
                    )
                }
            },
        },
    };
    let tested = prepared;
    let tested_source = if tested {
        format!(
            "linked guard: crates/editor-application/tests/logic_destination_support.rs \
             probes the real global registry and authoring descriptors against \
             builtin_node_support (TASK-593), so the '{}' cell cannot drift \
             silently; destination appliers keep their own suites",
            query.destination.as_deref().unwrap_or_default()
        )
    } else {
        "no evidence proves this piece works for the named destination: the \
         linked guard proves the TASK-593 table, and the table proves \
         non-application or inertness there"
            .to_string()
    };
    PieceStatus {
        piece: piece.clone(),
        kind: query.kind,
        resolved_id: piece,
        operation_ok: None,
        available: true,
        prepared,
        tested,
        available_source,
        prepared_source,
        tested_source,
        required_permission: None,
        parameters_schema: None,
        example: None,
        short_test: Some(PieceTestRef {
            file: "crates/editor-application/tests/logic_destination_support.rs".to_string(),
            name: "logic_destination_support".to_string(),
            command: "bld rust cargo test -p editor-application --test logic_destination_support"
                .to_string(),
        }),
        blockers,
        notes: vec![
            "parameter ports (NodeDescriptor) are seeded with the executor in \
             editor-bevy; the pure-data TASK-593 table carries support, not \
             the parameter sheet, and this query does not invent it"
                .to_string(),
        ],
    }
}

/// Capability piece: every axis derives from the one derived
/// passport; the permission is reported, never granted.
fn piece_status_capability(query: &PieceQuery, passports: &[CapabilityPassport]) -> PieceStatus {
    // TASK-594 AC4: `runtime.inspect` is the dispatch method name
    // of the persistent SDK transport (editor-sdk-server); the
    // inventory passport backing it is editor-sdk.runtime-session.
    // This is the single documented alias; every other id must
    // exist verbatim in the inventory.
    let (canonical, alias_note): (&str, Option<String>) = if query.piece == "runtime.inspect" {
        (
            "editor-sdk.runtime-session",
            Some(
                "method name 'runtime.inspect' dispatched by the persistent SDK \
                 transport (editor-sdk-server); its inventory passport is \
                 'editor-sdk.runtime-session'"
                    .to_string(),
            ),
        )
    } else {
        (query.piece.as_str(), None)
    };
    let Some(passport) = passport_by_id(passports, canonical) else {
        return unknown_piece(
            query,
            "editor_protocol::passports (derived inventory): no entry".to_string(),
            format!(
                "evidence: capability '{}' is not in the capability inventory; \
                 no operation is invented for it",
                query.piece
            ),
        );
    };
    let surfaces_text: Vec<String> = passport
        .surfaces
        .iter()
        .map(|surface| format!("{surface:?}"))
        .collect();
    let surfaces_text = surfaces_text.join(", ");
    let available_source = format!(
        "inventory passport '{}' (contract '{}', evidence {})",
        passport.id,
        passport.contract,
        passport.evidence.wire_name()
    );
    let mut notes: Vec<String> = Vec::new();
    if let Some(note) = alias_note {
        notes.push(note);
    }
    notes.push(format!(
        "permission: appearing in the inventory does not grant '{}'; the \
         exposing surface's gate must hold required_permission '{}' \
         (derivable from the passport, attributable by nothing here)",
        passport.id, passport.required_permission
    ));
    notes.push(format!("contract: {}", passport.contract));
    let mut blockers: Vec<String> = Vec::new();
    let base_prepared =
        passport.implemented && passport.authorized && passport.evidence != EvidenceStatus::UiOnly;
    let (prepared, prepared_source) = if !passport.implemented {
        blockers.push(format!(
            "host: capability '{}' is declared but not implemented (no working \
             adapter on any surface)",
            passport.id
        ));
        (
            false,
            format!(
                "passport '{}': implemented=false; declared only",
                passport.id
            ),
        )
    } else if passport.evidence == EvidenceStatus::UiOnly {
        blockers.push(format!(
            "host: capability '{}' is ui-only (frontend widget layer; no \
             protocol operation backs it)",
            passport.id
        ));
        (
            false,
            "passport evidence=ui-only: no protocol surface can be prepared".to_string(),
        )
    } else {
        let exception_tail = passport
            .exception
            .map(|exception| format!("; declared exception: {exception}"))
            .unwrap_or_default();
        match query.surface {
            Some(surface)
                if passport.surfaces.contains(&surface)
                    && !(passport_mcp_not_applicable(passport)
                        && matches!(
                            surface,
                            CapabilitySurface::Mcp | CapabilitySurface::CodeMode
                        )) =>
            {
                (
                    base_prepared,
                    format!(
                        "exposed on surface {surface:?} (passport surfaces [{}])",
                        surfaces_text
                    ),
                )
            }
            Some(surface) => {
                blockers.push(format!(
                    "host: capability '{}' is not prepared on surface {:?} \
                     (passport surfaces [{}]){}",
                    passport.id, surface, surfaces_text, exception_tail
                ));
                (
                    false,
                    format!(
                        "passport '{}' does not expose surface {:?}",
                        passport.id, surface
                    ),
                )
            }
            None => (
                base_prepared,
                format!(
                    "implemented and exposed on at least one surface [{}]",
                    surfaces_text
                ),
            ),
        }
    };
    if !prepared && blockers.is_empty() {
        blockers.push(format!(
            "host: capability '{}' has no applicable surface adapter \
             (passport surfaces [{}])",
            passport.id, surfaces_text
        ));
    }
    let tested = prepared && passport.verified;
    let tested_source = if tested {
        format!(
            "passport evidence=pass: verified by the adapter crate's contract \
             gate (contract '{}')",
            passport.contract
        )
    } else if !passport.verified {
        format!(
            "evidence: passport verified=false (evidence={}); inventory \
             presence is not execution evidence",
            passport.evidence.wire_name()
        )
    } else {
        "evidence: not prepared for the named surface, so no working \
         evidence can be claimed for it there"
            .to_string()
    };
    PieceStatus {
        piece: query.piece.clone(),
        kind: query.kind,
        resolved_id: passport.id.to_string(),
        operation_ok: None,
        available: true,
        prepared,
        tested,
        available_source,
        prepared_source,
        tested_source,
        required_permission: Some(passport.required_permission.to_string()),
        parameters_schema: None,
        example: None,
        short_test: None,
        blockers,
        notes,
    }
}

/// Gallery piece: availability from resolution, preparation
/// from the caller's preview (`ok` vs `ready` kept distinct),
/// evidence from the entry's committed test reference.
fn piece_status_gallery(
    query: &PieceQuery,
    entries: &[GalleryEntry],
    preview: Option<&GalleryPreview>,
) -> PieceStatus {
    let Some(entry) = entries.iter().find(|e| e.manifest.id == query.piece) else {
        return unknown_piece(
            query,
            "resolved gallery entries (gallery::resolve_entry): no entry".to_string(),
            format!(
                "kit: gallery entry '{}' is not among the resolved entries; \
                 no entry is invented",
                query.piece
            ),
        );
    };
    let manifest = &entry.manifest;
    let available_source = format!(
        "gallery manifest '{}' v{} presents {} '{}' from '{}'",
        manifest.id,
        manifest.version,
        manifest.kind.as_str(),
        manifest.source.expected_id,
        manifest.source.path
    );
    let mut notes: Vec<String> = Vec::new();
    if let Some(source_version) = &entry.source_version {
        notes.push(format!(
            "revision: entry v{} observes source package v{}",
            manifest.version, source_version
        ));
    }
    let parameters_schema = entry
        .source_parameters_schema
        .as_ref()
        .unwrap_or(&manifest.parameters_schema)
        .clone();
    if entry.source_parameters_schema.is_some() {
        notes.push(
            "parameters: the source package schema wins over the manifest copy \
             (the same precedence gallery.preview validates with)"
                .to_string(),
        );
    }
    notes.extend(entry.notes.iter().cloned());
    let operation_ok = preview
        .filter(|candidate| candidate.entry_id == manifest.id)
        .map(|_| true);
    let mut blockers: Vec<String> = Vec::new();
    let (prepared, prepared_source) = if !entry.resolves {
        blockers.push(format!(
            "revision: entry '{}' does not resolve against its source: {}",
            manifest.id,
            entry.notes.join("; ")
        ));
        (false, "entry resolves=false at resolution time".to_string())
    } else if query.surface == Some(CapabilitySurface::Gui) {
        blockers.push(
            "host: on the GUI lane gallery preparation is read/describe/preview \
             plus scene-entry ChangeSet proposals (TASK-370/375); kit and \
             generator installation stays native (CLI/SDK/MCP) — parameters, \
             example and short test remain obtainable here"
                .to_string(),
        );
        (
            false,
            "GUI-lane limit declared by the gallery bridge".to_string(),
        )
    } else {
        match preview {
            None => {
                blockers.push(
                    "host: the entry resolves, but no gallery.preview was run \
                     against this project; installation readiness is NOT_RUN \
                     in this query"
                        .to_string(),
                );
                (
                    false,
                    "no preview run against this project (NOT_RUN here)".to_string(),
                )
            }
            Some(candidate) if candidate.entry_id != manifest.id => {
                blockers.push(format!(
                    "host: the preview supplied describes entry '{}', not '{}'",
                    candidate.entry_id, manifest.id
                ));
                (false, "preview/entry mismatch".to_string())
            }
            Some(candidate) => {
                if candidate.ready {
                    (
                        true,
                        "gallery.preview ready=true against this project \
                         (blockers empty; instantiate re-validates before writing)"
                            .to_string(),
                    )
                } else {
                    // Verbatim preview blockers: they already name the
                    // missing kit/dependency, conflict or drift.
                    blockers.extend(candidate.blockers.iter().cloned());
                    (
                        false,
                        "gallery.preview executed (ok) but ready=false: \
                         instantiation would be refused with these blockers"
                            .to_string(),
                    )
                }
            }
        }
    };
    let test_probe_skipped = entry
        .notes
        .iter()
        .any(|note| note.contains("test_ref existence was not probed"));
    let tested = prepared && !test_probe_skipped;
    let tested_source = if test_probe_skipped {
        format!(
            "evidence: test_ref existence was not probed on this lane \
             (declared NOT_RUN in the entry notes); the committed test '{}' \
             ({}) is cited, not proven to exist here",
            manifest.test_ref.name, manifest.test_ref.command
        )
    } else if prepared {
        format!(
            "committed test '{}' in '{}' ({}), verified to exist at \
             resolution on the native lane (resolve_entry probe)",
            manifest.test_ref.name, manifest.test_ref.file, manifest.test_ref.command
        )
    } else {
        "evidence: not prepared (see blockers); a cited test_ref alone \
         proves nothing about readiness here"
            .to_string()
    };
    PieceStatus {
        piece: query.piece.clone(),
        kind: query.kind,
        resolved_id: manifest.id.clone(),
        operation_ok,
        available: true,
        prepared,
        tested,
        available_source,
        prepared_source,
        tested_source,
        required_permission: None,
        parameters_schema: Some(parameters_schema),
        example: (!manifest.example.trim().is_empty()).then(|| manifest.example.clone()),
        short_test: Some(PieceTestRef {
            file: manifest.test_ref.file.clone(),
            name: manifest.test_ref.name.clone(),
            command: manifest.test_ref.command.clone(),
        }),
        blockers,
        notes,
    }
}

/// Answer available / prepared / tested for one piece, deriving
/// every axis from its existing source (TASK-594): nodes from
/// the TASK-593 executor table, capabilities from the derived
/// passports in `passports`, gallery entries from the resolved
/// `gallery_entries` plus the caller's `gallery_preview` (the
/// preview the service ran against the project; `None` declares
/// readiness NOT_RUN here). Pure: executes nothing, registers
/// nothing, invents nothing — a piece absent from its namespace
/// comes back unavailable with the cause named, and a gap in
/// preparation or evidence is reported as such, never upgraded
/// by catalog presence.
pub fn discover_piece(
    query: &PieceQuery,
    passports: &[CapabilityPassport],
    gallery_entries: &[GalleryEntry],
    gallery_preview: Option<&GalleryPreview>,
) -> PieceStatus {
    match query.kind {
        PieceKind::LogicNode => piece_status_node(query),
        PieceKind::Capability => piece_status_capability(query, passports),
        PieceKind::GalleryEntry => piece_status_gallery(query, gallery_entries, gallery_preview),
    }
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
    use crate::gallery::{
        GalleryEntry, GalleryKind, GalleryManifest, GalleryPreview, GalleryPreviewSpec,
        GalleryRecipeRef, GallerySource, GalleryTestRef,
    };
    use editor_model::ComponentInstance;
    use editor_model::document::Entity;
    use editor_model::ids::LocalId;
    use editor_model::semantic_selection::Selection;
    use editor_protocol::{
        CapabilityEffect, CapabilityEntry, CapabilityStatus, CapabilitySurface, EvidenceStatus,
        passport_for,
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

    /// Five-entry synthetic derived set for the TASK-714
    /// golden (AC3): two hits on Mcp in one family, one
    /// MCP-not-applicable absence, one not-on-surface absence
    /// and one declared-not-implemented absence.
    /// Built through `passport_for` over literal entries — the
    /// same derivation the real inventory uses, never a second
    /// passport schema.
    fn synthetic_passports() -> Vec<CapabilityPassport> {
        use CapabilitySurface::{Cli, CodeMode, Gui, Mcp, Sdk, WebMcp};
        let entry = |id: &'static str,
                     api: &'static str,
                     contract: &'static str,
                     effect: CapabilityEffect,
                     surfaces: &'static [CapabilitySurface]| CapabilityEntry {
            id,
            api,
            operation: id,
            status: CapabilityStatus::Available,
            adapter: "editor-application",
            contract,
            effect,
            surfaces,
            ui_only_surfaces: &[],
        };
        let declared =
            |id: &'static str,
             api: &'static str,
             contract: &'static str,
             effect: CapabilityEffect,
             surfaces: &'static [CapabilitySurface]| CapabilityEntry {
                id,
                api,
                operation: id,
                status: CapabilityStatus::NotImplemented,
                adapter: "none",
                contract,
                effect,
                surfaces,
                ui_only_surfaces: &[],
            };
        vec![
            passport_for(&entry(
                "scene.create",
                "editor-cli",
                "editor-scene-cli create",
                CapabilityEffect::ExternalWrite,
                &[Cli, Sdk, Mcp, CodeMode],
            )),
            passport_for(&entry(
                "scene.get",
                "editor-cli",
                "editor-scene-cli get",
                CapabilityEffect::Read,
                &[Gui, Cli, Sdk, Mcp, WebMcp, CodeMode],
            )),
            passport_for(&entry(
                "selection.resolve",
                "editor-cli",
                "editor-scene-cli selection-resolve",
                CapabilityEffect::Read,
                &[Cli, Sdk],
            )),
            passport_for(&entry(
                "edit.delete",
                "frontend-workspace",
                "frontend delete",
                CapabilityEffect::Write,
                &[Gui],
            )),
            passport_for(&declared(
                "future.thing",
                "editor-cli",
                "editor-scene-cli future-thing",
                CapabilityEffect::Read,
                &[Cli, Mcp],
            )),
        ]
    }

    /// TASK-714 AC3 golden: the exact discovery output for
    /// the synthetic five-passport set on Mcp — flat hits,
    /// family assembly, and the typed absence note. Any
    /// schema or ordering drift fails here.
    #[test]
    fn discovery_golden_on_synthetic_passports() {
        let query = DiscoveryQuery {
            surface: Some(CapabilitySurface::Mcp),
            ..DiscoveryQuery::default()
        };
        let result = discover(
            &doc(),
            None,
            &empty_design_ctx(),
            &query,
            &synthetic_passports(),
        )
        .expect("synthetic discovery");
        let rendered = serde_json::to_string_pretty(&result).expect("result serializes");
        let golden = r##"{
  "scene_id": "main",
  "scene_name": "main",
  "revision": "b15c0b2e1605a1167815fabde97dbbc5c14311886014253164f1a74dbd75edac",
  "context_target_kinds": [],
  "total_refs": 0,
  "refs": [],
  "total_capabilities": 2,
  "capabilities": [
    {
      "id": "scene.create",
      "family": "scene",
      "contract": "editor-scene-cli create",
      "effect": "external-write",
      "required_permission": "project.external-write",
      "surfaces": [
        "cli",
        "sdk",
        "mcp",
        "code-mode"
      ],
      "evidence": "pass",
      "implemented": true,
      "authorized": true,
      "verified": true,
      "permission_granted": false
    },
    {
      "id": "scene.get",
      "family": "scene",
      "contract": "editor-scene-cli get",
      "effect": "read",
      "required_permission": "project.read",
      "surfaces": [
        "gui",
        "cli",
        "sdk",
        "mcp",
        "web-mcp",
        "code-mode"
      ],
      "evidence": "pass",
      "implemented": true,
      "authorized": true,
      "verified": true,
      "permission_granted": false
    }
  ],
  "capability_families": [
    {
      "family": "scene",
      "hits": [
        {
          "id": "scene.create",
          "family": "scene",
          "contract": "editor-scene-cli create",
          "effect": "external-write",
          "required_permission": "project.external-write",
          "surfaces": [
            "cli",
            "sdk",
            "mcp",
            "code-mode"
          ],
          "evidence": "pass",
          "implemented": true,
          "authorized": true,
          "verified": true,
          "permission_granted": false
        },
        {
          "id": "scene.get",
          "family": "scene",
          "contract": "editor-scene-cli get",
          "effect": "read",
          "required_permission": "project.read",
          "surfaces": [
            "gui",
            "cli",
            "sdk",
            "mcp",
            "web-mcp",
            "code-mode"
          ],
          "evidence": "pass",
          "implemented": true,
          "authorized": true,
          "verified": true,
          "permission_granted": false
        }
      ]
    }
  ],
  "notes": [
    "capability projection for surface Mcp: 2 offered; absent: not-implemented=1, mcp-not-applicable=1, not-on-surface=1 (request include_unavailable to list them with their flags)"
  ]
}"##;
        assert_eq!(rendered, golden, "discovery golden drifted");
    }

    /// TASK-714 AC1/AC2 over the real inventory: family
    /// assembly preserves inventory order, hits carry the
    /// passport verbatim (evidence/exception included), and
    /// the absence note explains every exclusion by cause.
    #[test]
    fn capability_families_assemble_real_inventory_in_order() {
        let derived = passports();
        let query = DiscoveryQuery {
            surface: Some(CapabilitySurface::Cli),
            limit: 100,
            ..DiscoveryQuery::default()
        };
        let first =
            discover(&doc(), None, &empty_design_ctx(), &query, &derived).expect("CLI discovery");
        assert_eq!(
            first
                .capability_families
                .iter()
                .map(|f| f.hits.len())
                .sum::<usize>(),
            first.total_capabilities,
            "families must assemble the full match set"
        );
        // Family order = first appearance in the flat page walk.
        let mut flat_ids: Vec<String> = Vec::new();
        let mut offset = 0usize;
        loop {
            let mut page_query = query.clone();
            page_query.offset = offset;
            let page = discover(&doc(), None, &empty_design_ctx(), &page_query, &derived)
                .expect("CLI discovery page");
            flat_ids.extend(page.capabilities.iter().map(|hit| hit.id.clone()));
            match page.capabilities_next_offset {
                Some(next) => offset = next,
                None => break,
            }
        }
        let mut expected_families: Vec<String> = Vec::new();
        for id in &flat_ids {
            let family = capability_family(id).to_string();
            if !expected_families.contains(&family) {
                expected_families.push(family);
            }
        }
        let actual_families: Vec<&str> = first
            .capability_families
            .iter()
            .map(|family| family.family.as_str())
            .collect();
        assert_eq!(
            actual_families, expected_families,
            "family order must follow first appearance"
        );
        // Within each family, hits follow inventory order and
        // carry family/evidence/exception verbatim.
        let inventory_position: HashMap<&str, usize> = derived
            .iter()
            .enumerate()
            .map(|(index, passport)| (passport.id, index))
            .collect();
        for family in &first.capability_families {
            let mut last = None;
            for hit in &family.hits {
                assert_eq!(hit.family, family.family, "{} family field", hit.id);
                assert_eq!(
                    hit.family,
                    capability_family(&hit.id),
                    "{} family derivation",
                    hit.id
                );
                let passport = passport_by_id(&derived, &hit.id).expect("hit in inventory");
                assert_eq!(
                    hit.evidence, passport.evidence,
                    "{} evidence verbatim",
                    hit.id
                );
                assert_eq!(
                    hit.exception.as_deref(),
                    passport.exception,
                    "{} exception verbatim",
                    hit.id
                );
                let position = inventory_position[hit.id.as_str()];
                assert!(
                    last.is_none_or(|previous| previous < position),
                    "{} hits must keep inventory order inside {}",
                    hit.id,
                    family.family
                );
                last = Some(position);
            }
        }
        // The Cli absence note explains the ui-only/frontend
        // exclusions instead of dropping them silently.
        assert!(
            first.notes.iter().any(
                |note| note.contains("capability projection for surface Cli")
                    && note.contains("absent:")
            ),
            "absence note must declare exclusions by cause: {:?}",
            first.notes
        );
        // With include_unavailable the absences are listed as
        // hits instead, and no absence note is emitted.
        let mut all_query = query.clone();
        all_query.include_unavailable = true;
        let all = discover(&doc(), None, &empty_design_ctx(), &all_query, &derived)
            .expect("include-unavailable discovery");
        assert_eq!(all.total_capabilities, first.total_capabilities);
        assert!(
            !all.notes
                .iter()
                .any(|note| note.contains("capability projection")),
            "listed absences need no absence note: {:?}",
            all.notes
        );
        // Synthetic contrast (AC2): a declared-but-not-implemented
        // passport on the queried surface is absent by default
        // and listed, flagged implemented=false, only when
        // unavailable capabilities are requested.
        let synthetic_all = discover(
            &doc(),
            None,
            &empty_design_ctx(),
            &DiscoveryQuery {
                surface: Some(CapabilitySurface::Mcp),
                include_unavailable: true,
                ..DiscoveryQuery::default()
            },
            &synthetic_passports(),
        )
        .expect("synthetic include-unavailable discovery");
        let declared_hit = synthetic_all
            .capabilities
            .iter()
            .find(|hit| hit.id == "future.thing")
            .expect("not-implemented capability listed on request");
        assert!(!declared_hit.implemented && !declared_hit.authorized);
        assert_eq!(declared_hit.evidence, EvidenceStatus::NotImplemented);
        assert!(
            !synthetic_all
                .notes
                .iter()
                .any(|note| note.contains("capability projection")),
            "no absence note when absences are listed: {:?}",
            synthetic_all.notes
        );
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

    /// TASK-826 AC4: the consultation filters by operation and
    /// granted permission before context delivery, and the
    /// result carries the document revision the context was
    /// resolved against. Without the write grant the requested
    /// operation is not offered (the absence note names the
    /// permission cause); with it, the hit reads
    /// `permission_granted`. No image/trace payload rides the
    /// consultation result — media loads on demand only.
    #[test]
    fn consultation_filters_operation_permission_and_carries_revision() {
        let doc = doc();
        let selection = Selection::single(SemanticRef::for_entity(&doc, StableId::new("hero")));
        let base = DiscoveryQuery {
            selection: Some(selection),
            surface: Some(CapabilitySurface::Cli),
            operation: Some("component.set_field".to_string()),
            granted_permissions: Some(vec!["project.read".to_string()]),
            ..DiscoveryQuery::default()
        };
        let denied = discover(&doc, None, &empty_design_ctx(), &base, &passports())
            .expect("read-only consultation");
        assert_eq!(denied.total_capabilities, 0, "write op must not be offered");
        assert!(
            denied
                .notes
                .iter()
                .any(|note| note.contains("permission-not-granted=")),
            "absence note must name the permission cause: {:?}",
            denied.notes
        );
        assert_eq!(denied.revision, document_revision(&doc));
        let rendered = serde_json::to_string(&denied).expect("result serializes");
        assert!(
            !rendered.contains("image") && !rendered.contains("trace"),
            "consultation context carries no media payload: {rendered}"
        );

        let mut granted_query = base.clone();
        granted_query.granted_permissions = Some(vec![
            "project.read".to_string(),
            "project.external-write".to_string(),
        ]);
        let allowed = discover(
            &doc,
            None,
            &empty_design_ctx(),
            &granted_query,
            &passports(),
        )
        .expect("granted consultation");
        assert_eq!(allowed.total_capabilities, 1);
        assert_eq!(allowed.capabilities[0].id, "component.set_field");
        assert!(allowed.capabilities[0].permission_granted);
        assert_eq!(allowed.revision, document_revision(&doc));
    }

    /// TASK-826 AC4 (selection axis): a stale selection fails
    /// the query typed BEFORE any capability context is
    /// delivered — even when the operation/permission axes
    /// would have offered the operation.
    #[test]
    fn stale_selection_never_delivers_consulted_context() {
        let mut doc = doc();
        let selection = Selection::single(SemanticRef::for_entity(&doc, StableId::new("hero")));
        doc.entities[0].name = "Moved".to_string();
        let query = DiscoveryQuery {
            selection: Some(selection),
            surface: Some(CapabilitySurface::Cli),
            operation: Some("component.set_field".to_string()),
            granted_permissions: Some(vec![
                "project.read".to_string(),
                "project.external-write".to_string(),
            ]),
            ..DiscoveryQuery::default()
        };
        let err = discover(&doc, None, &empty_design_ctx(), &query, &passports())
            .expect_err("stale selection must fail before consultation");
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
        let report = validate_plan(&plan, &passport_set, &doc, &ResolutionContext::default());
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
            report.blockers.iter().any(|b| b.contains(unavailable.id)),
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

    // ── TASK-594 piece discovery ─────────────────────────────────────

    fn node_query(piece: &str, destination: Option<&str>) -> PieceQuery {
        PieceQuery {
            piece: piece.to_string(),
            kind: PieceKind::LogicNode,
            destination: destination.map(str::to_string),
            surface: None,
        }
    }

    fn capability_query(piece: &str, surface: Option<CapabilitySurface>) -> PieceQuery {
        PieceQuery {
            piece: piece.to_string(),
            kind: PieceKind::Capability,
            destination: None,
            surface,
        }
    }

    fn gallery_query(piece: &str, surface: Option<CapabilitySurface>) -> PieceQuery {
        PieceQuery {
            piece: piece.to_string(),
            kind: PieceKind::GalleryEntry,
            destination: None,
            surface,
        }
    }

    fn fabricated_entry(resolves: bool, notes: Vec<String>) -> GalleryEntry {
        GalleryEntry {
            manifest: GalleryManifest {
                format_version: 1,
                id: "gallery.fabricated".to_string(),
                title: "Fabricated".to_string(),
                description: String::new(),
                kind: GalleryKind::Generator,
                version: "1.0.0".to_string(),
                license: None,
                source: GallerySource {
                    path: "kits/generators/fabricated".to_string(),
                    expected_id: "gen.fabricated".to_string(),
                },
                parameters_schema: json!({ "type": "object", "properties": {} }),
                dependencies: Vec::new(),
                recipe: GalleryRecipeRef {
                    kind: "generator".to_string(),
                    ids: vec!["gen.fabricated".to_string()],
                },
                preview: GalleryPreviewSpec {
                    summary: "fabricated".to_string(),
                    artifacts: Vec::new(),
                },
                test_ref: GalleryTestRef {
                    file: "crates/editor-application/tests/gallery.rs".to_string(),
                    name: "fabricated gallery entry".to_string(),
                    command: "bld rust cargo test -p editor-application --test gallery".to_string(),
                },
                example: "editor-scene-cli gallery-preview --id gallery.fabricated".to_string(),
                default_target_path: None,
                tags: Vec::new(),
            },
            resolves,
            source_version: Some("1.0.0".to_string()),
            source_parameters_schema: None,
            source_dependencies: Vec::new(),
            derived_facts: Vec::new(),
            notes,
        }
    }

    fn fabricated_preview(ready: bool, blockers: Vec<String>) -> GalleryPreview {
        GalleryPreview {
            entry_id: "gallery.fabricated".to_string(),
            ready,
            blockers,
            planned_effects: Vec::new(),
            effective_parameters: json!({}),
            seed: Some(42),
            target_path: None,
            character_preview: None,
            notes: Vec::new(),
        }
    }

    #[test]
    fn piece_health_gap_is_available_not_prepared_not_tested() {
        // TASK-593 inheritance: actuator.modify_health evaluates
        // everywhere but only headless applies/returns its output.
        let preview = discover_piece(
            &node_query("actuator.modify_health", Some("preview")),
            &[],
            &[],
            None,
        );
        assert!(preview.available, "{preview:?}");
        assert!(!preview.prepared, "{preview:?}");
        assert!(!preview.tested, "{preview:?}");
        assert!(
            preview
                .blockers
                .iter()
                .any(|b| b.contains("no applier") && b.contains("preview")),
            "cause must name the missing applier: {:?}",
            preview.blockers
        );
        assert!(preview.tested_source.contains("no evidence proves"));

        let headless = discover_piece(
            &node_query("actuator.modify_health", Some("headless")),
            &[],
            &[],
            None,
        );
        assert!(headless.available && headless.prepared && headless.tested);
        assert!(headless.blockers.is_empty());
        assert!(headless.tested_source.contains("logic_destination_support"));
        assert_eq!(
            headless.short_test.as_ref().map(|t| t.file.as_str()),
            Some("crates/editor-application/tests/logic_destination_support.rs")
        );
    }

    #[test]
    fn piece_inert_sensor_and_destination_discipline() {
        let window = discover_piece(
            &node_query("sensor.collision", Some("window")),
            &[],
            &[],
            None,
        );
        assert!(window.available && !window.prepared && !window.tested);
        assert!(
            window.blockers.iter().any(|b| b.contains("inert sensor")),
            "{:?}",
            window.blockers
        );

        let no_destination = discover_piece(&node_query("sensor.always", None), &[], &[], None);
        assert!(no_destination.available && !no_destination.prepared);
        assert!(
            no_destination
                .blockers
                .iter()
                .any(|b| b.contains("no destination named")),
            "{:?}",
            no_destination.blockers
        );

        let bogus_token =
            discover_piece(&node_query("sensor.always", Some("orbit")), &[], &[], None);
        assert!(!bogus_token.prepared);
        assert!(
            bogus_token
                .blockers
                .iter()
                .any(|b| b.contains("unknown destination token 'orbit'")),
            "{:?}",
            bogus_token.blockers
        );

        let unknown = discover_piece(
            &node_query("controller.not", Some("preview")),
            &[],
            &[],
            None,
        );
        assert!(!unknown.available && !unknown.prepared && !unknown.tested);
        assert!(
            unknown.blockers[0].contains("no seeded executor"),
            "{:?}",
            unknown.blockers
        );
    }

    #[test]
    fn piece_capability_permission_is_reported_never_granted() {
        let passports = passports();
        let status = discover_piece(
            &capability_query("gallery.instantiate", Some(CapabilitySurface::Cli)),
            &passports,
            &[],
            None,
        );
        assert!(
            status.available && status.prepared && status.tested,
            "{status:?}"
        );
        assert_eq!(status.required_permission.as_deref(), Some("project.write"));
        assert!(
            status.notes.iter().any(|n| n.contains("does not grant")
                && n.contains("required_permission 'project.write'")),
            "inventory presence must not attribute the permission: {:?}",
            status.notes
        );
        let wire = serde_json::to_string(&status).expect("status serializes");
        assert!(!wire.contains("\"granted\":true"), "{wire}");
    }

    #[test]
    fn piece_runtime_inspect_announced_only_on_its_true_surface() {
        let passports = passports();
        let sdk = discover_piece(
            &capability_query("runtime.inspect", Some(CapabilitySurface::Sdk)),
            &passports,
            &[],
            None,
        );
        assert_eq!(sdk.resolved_id, "editor-sdk.runtime-session");
        assert!(sdk.available && sdk.prepared && sdk.tested, "{sdk:?}");
        assert!(sdk.notes.iter().any(|n| n.contains("editor-sdk-server")));

        let mcp = discover_piece(
            &capability_query("runtime.inspect", Some(CapabilitySurface::Mcp)),
            &passports,
            &[],
            None,
        );
        assert!(mcp.available && !mcp.prepared && !mcp.tested, "{mcp:?}");
        assert!(
            mcp.blockers
                .iter()
                .any(|b| b.contains("not prepared on surface")),
            "{:?}",
            mcp.blockers
        );

        // AC4 negative: session.inspect names no dispatched
        // operation; completing the inventory must not invent it.
        let invented = discover_piece(
            &capability_query("session.inspect", Some(CapabilitySurface::Sdk)),
            &passports,
            &[],
            None,
        );
        assert!(!invented.available && !invented.prepared && !invented.tested);
        assert!(
            invented.blockers[0].contains("not in the capability inventory"),
            "{:?}",
            invented.blockers
        );
    }

    #[test]
    fn piece_capability_unimplemented_and_ui_only_are_not_prepared() {
        let declared = passport_for(&CapabilityEntry {
            id: "entity.duplicate",
            api: "editor-cli",
            operation: "entity.duplicate",
            status: CapabilityStatus::NotImplemented,
            adapter: "none",
            contract: "editor-scene-cli subcommand",
            effect: CapabilityEffect::Write,
            surfaces: &[CapabilitySurface::Cli],
            ui_only_surfaces: &[],
        });
        let ui_only = passport_for(&CapabilityEntry {
            id: "frontend.only-widget",
            api: "frontend",
            operation: "only-widget",
            status: CapabilityStatus::UiOnly,
            adapter: "frontend",
            contract: "frontend catalog",
            effect: CapabilityEffect::Write,
            surfaces: &[CapabilitySurface::Gui],
            ui_only_surfaces: &[CapabilitySurface::Gui],
        });
        let set = vec![declared, ui_only];

        let declared_status = discover_piece(
            &capability_query("entity.duplicate", Some(CapabilitySurface::Cli)),
            &set,
            &[],
            None,
        );
        assert!(declared_status.available, "declared in the catalog");
        assert!(!declared_status.prepared && !declared_status.tested);
        assert!(
            declared_status.blockers[0].contains("not implemented"),
            "{:?}",
            declared_status.blockers
        );

        let ui_status = discover_piece(
            &capability_query("frontend.only-widget", Some(CapabilitySurface::Gui)),
            &set,
            &[],
            None,
        );
        assert!(!ui_status.prepared && !ui_status.tested, "{ui_status:?}");
        assert!(
            ui_status.blockers[0].contains("ui-only"),
            "{:?}",
            ui_status.blockers
        );
    }

    #[test]
    fn piece_gallery_ok_distinct_from_ready() {
        let entry = fabricated_entry(true, Vec::new());
        let blocked_preview = fabricated_preview(
            false,
            vec!["dependency 'kit.x' is not installed".to_string()],
        );
        let blocked = discover_piece(
            &gallery_query("gallery.fabricated", None),
            &[],
            std::slice::from_ref(&entry),
            Some(&blocked_preview),
        );
        // AC1: the preview operation executed (ok) yet nothing
        // is ready — the two axes must not collapse.
        assert_eq!(blocked.operation_ok, Some(true));
        assert!(blocked.available && !blocked.prepared && !blocked.tested);
        assert!(
            blocked.blockers.iter().any(|b| b.contains("kit.x")),
            "{:?}",
            blocked.blockers
        );
        assert!(blocked.parameters_schema.is_some());
        assert!(blocked.example.is_some());
        assert_eq!(
            blocked.short_test.as_ref().map(|t| t.command.as_str()),
            Some("bld rust cargo test -p editor-application --test gallery")
        );

        let ready_preview = fabricated_preview(true, Vec::new());
        let ready = discover_piece(
            &gallery_query("gallery.fabricated", None),
            &[],
            std::slice::from_ref(&entry),
            Some(&ready_preview),
        );
        assert_eq!(ready.operation_ok, Some(true));
        assert!(
            ready.available && ready.prepared && ready.tested,
            "{ready:?}"
        );
        assert!(
            ready
                .tested_source
                .contains("verified to exist at resolution")
        );
    }

    #[test]
    fn piece_gallery_gaps_are_named_not_prepared() {
        // No preview run: readiness is NOT_RUN here.
        let entry = fabricated_entry(true, Vec::new());
        let no_preview = discover_piece(
            &gallery_query("gallery.fabricated", None),
            &[],
            std::slice::from_ref(&entry),
            None,
        );
        assert!(no_preview.available && !no_preview.prepared && !no_preview.tested);
        assert_eq!(no_preview.operation_ok, None);
        assert!(
            no_preview.blockers.iter().any(|b| b.contains("NOT_RUN")),
            "{:?}",
            no_preview.blockers
        );

        // Unresolved entry: revision cause, even with a ready preview.
        let broken = fabricated_entry(
            false,
            vec!["source kit 'kits/x/kit.json' does not resolve: missing".to_string()],
        );
        let ready_preview = fabricated_preview(true, Vec::new());
        let broken_status = discover_piece(
            &gallery_query("gallery.fabricated", None),
            &[],
            std::slice::from_ref(&broken),
            Some(&ready_preview),
        );
        assert!(!broken_status.prepared && !broken_status.tested);
        assert!(
            broken_status
                .blockers
                .iter()
                .any(|b| b.contains("does not resolve")),
            "{:?}",
            broken_status.blockers
        );

        // Bytes-lane entry whose test-file probe was skipped:
        // prepared may hold, tested must not (probe declared NOT_RUN).
        let unprobed = fabricated_entry(
            true,
            vec!["test_ref existence was not probed on this path (NOT_RUN): 'x'".to_string()],
        );
        let unprobed_status = discover_piece(
            &gallery_query("gallery.fabricated", None),
            &[],
            std::slice::from_ref(&unprobed),
            Some(&ready_preview),
        );
        assert!(unprobed_status.prepared && !unprobed_status.tested);
        assert!(unprobed_status.tested_source.contains("NOT_RUN"));

        // GUI surface: fields stay obtainable, preparation does not.
        let gui = discover_piece(
            &gallery_query("gallery.fabricated", Some(CapabilitySurface::Gui)),
            &[],
            std::slice::from_ref(&entry),
            Some(&ready_preview),
        );
        assert!(gui.available && !gui.prepared && !gui.tested);
        assert!(gui.parameters_schema.is_some() && gui.example.is_some());
        assert!(gui.short_test.is_some());

        // Unknown entry: all-negative with the kit cause named.
        let unknown = discover_piece(
            &gallery_query("gallery.bogus", None),
            &[],
            std::slice::from_ref(&entry),
            None,
        );
        assert!(!unknown.available && !unknown.prepared && !unknown.tested);
        assert!(unknown.blockers[0].contains("not among the resolved entries"));
    }

    // ── TASK-665 LEGO levels vs identity spaces ────────────────────

    /// The shipped platformer-kit entry, resolved for real:
    /// parses `gallery/platformer-kit.gallery.json` and runs
    /// `resolve_entry` against `kits/platformer/kit.json`
    /// (identity/version, reused recipes, test-file probe).
    #[cfg(not(target_arch = "wasm32"))]
    fn shipped_platformer_kit_entry() -> GalleryEntry {
        use crate::gallery::resolve_entry;
        use std::path::Path;
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let manifest_bytes = std::fs::read(root.join("gallery/platformer-kit.gallery.json"))
            .expect("shipped platformer-kit manifest");
        let manifest: GalleryManifest =
            serde_json::from_slice(&manifest_bytes).expect("manifest parses");
        assert_eq!(manifest.id, "gallery.platformer-kit");
        assert_eq!(manifest.source.expected_id, "kit.platformer");
        resolve_entry(&root, &manifest)
    }

    /// Real preview of the shipped kit entry: candidate kit
    /// parsed from `kits/platformer/kit.json`, availability from
    /// the built-in extension registry (the same source
    /// `available_versions` reads), nothing installed yet.
    #[cfg(not(target_arch = "wasm32"))]
    fn shipped_platformer_kit_preview(entry: &GalleryEntry) -> GalleryPreview {
        use crate::extension::ExtensionRegistry;
        use crate::extension::kit::parse_kit_manifest;
        use crate::gallery::{GalleryPreviewRequest, preview_gallery_entry};
        use editor_model::ports::ExtensionRegistryPort;
        use std::path::Path;
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let kit_bytes =
            std::fs::read(root.join("kits/platformer/kit.json")).expect("shipped kit.json");
        let candidate = parse_kit_manifest(&kit_bytes).expect("kit manifest parses");
        assert_eq!(candidate.id, "kit.platformer");
        let available: BTreeMap<String, String> = ExtensionRegistry::with_builtins()
            .list()
            .into_iter()
            .map(|summary| (summary.id, summary.version))
            .collect();
        preview_gallery_entry(
            entry,
            &GalleryPreviewRequest::default(),
            &[],
            &[],
            Some(&candidate),
            &available,
            false,
        )
    }

    #[test]
    #[cfg(not(target_arch = "wasm32"))]
    fn platformer_kit_example_separates_available_prepared_tested() {
        // TASK-665 AC1: the example resolves the shipped kit
        // entry and shows availability, preparation and
        // evidence as three separately sourced verdicts —
        // querying the kit through its gallery entry, without
        // any new PieceKind for "kit" or "recipe".
        let entry = shipped_platformer_kit_entry();
        assert!(
            entry.resolves,
            "shipped entry must resolve: {:?}",
            entry.notes
        );
        assert_eq!(entry.source_version.as_deref(), Some("1.0.0"));
        assert_eq!(
            entry.manifest.recipe.ids,
            vec![
                "platformer_jump".to_string(),
                "proximity_trigger".to_string()
            ],
            "recipes stay by-name references on the entry, not pieces"
        );
        let preview = shipped_platformer_kit_preview(&entry);
        assert!(preview.ready, "blockers: {:?}", preview.blockers);

        let query = gallery_query("gallery.platformer-kit", None);
        let ready = discover_piece(&query, &[], std::slice::from_ref(&entry), Some(&preview));
        assert_eq!(ready.resolved_id, "gallery.platformer-kit");
        assert_eq!(ready.operation_ok, Some(true));
        assert!(ready.available, "{ready:?}");
        assert!(ready.prepared, "{ready:?}");
        assert!(ready.tested, "{ready:?}");
        assert!(
            ready
                .available_source
                .contains("gallery manifest 'gallery.platformer-kit'"),
            "{}",
            ready.available_source
        );
        assert!(
            ready.prepared_source.contains("ready=true"),
            "{}",
            ready.prepared_source
        );
        assert!(
            ready.tested_source.contains("committed test"),
            "{}",
            ready.tested_source
        );
        assert_ne!(ready.available_source, ready.prepared_source);
        assert_ne!(ready.prepared_source, ready.tested_source);
        assert!(ready.blockers.is_empty(), "{:?}", ready.blockers);
        assert!(
            ready.parameters_schema.is_some()
                && ready.example.is_some()
                && ready.short_test.is_some(),
            "{ready:?}"
        );

        // Same resolved entry, no preview run against a project:
        // availability survives, preparation is NOT_RUN here.
        let unpreviewed = discover_piece(&query, &[], std::slice::from_ref(&entry), None);
        assert!(
            unpreviewed.available && !unpreviewed.prepared && !unpreviewed.tested,
            "{unpreviewed:?}"
        );
        assert_eq!(unpreviewed.operation_ok, None);
        assert!(
            unpreviewed.blockers.iter().any(|b| b.contains("NOT_RUN")),
            "{:?}",
            unpreviewed.blockers
        );
    }

    #[test]
    #[cfg(not(target_arch = "wasm32"))]
    fn piece_without_evidence_stays_unaccredited_in_catalog() {
        // TASK-665 AC2 (gallery half): the shipped entry still
        // resolves and the same preview is ready, but with the
        // test-file probe declared NOT_RUN the piece stays
        // available and prepared — and is never tested.
        let mut entry = shipped_platformer_kit_entry();
        assert!(entry.resolves, "{:?}", entry.notes);
        let preview = shipped_platformer_kit_preview(&entry);
        assert!(preview.ready, "{:?}", preview.blockers);
        entry.notes.push(
            "test_ref existence was not probed on this lane (NOT_RUN): \
             'gallery.platformer-kit'"
                .to_string(),
        );
        let status = discover_piece(
            &gallery_query("gallery.platformer-kit", None),
            &[],
            std::slice::from_ref(&entry),
            Some(&preview),
        );
        assert!(status.available && status.prepared, "{status:?}");
        assert!(
            !status.tested,
            "catalog + ready must not accredit without evidence: {status:?}"
        );
        assert!(
            status.tested_source.contains("NOT_RUN"),
            "{}",
            status.tested_source
        );

        // TASK-665 AC2 (capability half): a passport present in
        // the catalog, implemented and authorized for the
        // surface, with verified flipped off the evidence axis
        // — available and prepared, never tested.
        let mut passport = passports()
            .into_iter()
            .find(|p| p.id == "gallery.preview")
            .expect("gallery.preview passport in catalog");
        passport.verified = false;
        passport.evidence = EvidenceStatus::Available;
        let status = discover_piece(
            &capability_query("gallery.preview", Some(CapabilitySurface::Cli)),
            std::slice::from_ref(&passport),
            &[],
            None,
        );
        assert!(status.available && status.prepared, "{status:?}");
        assert!(
            !status.tested,
            "inventory presence is not execution evidence: {status:?}"
        );
        assert!(
            status.tested_source.contains("verified=false"),
            "{}",
            status.tested_source
        );
    }
}
