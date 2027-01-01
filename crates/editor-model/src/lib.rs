//! `editor_model` — pure data model crate for the Bevy 2D Editor.
//!
//! Zero Bevy / zero WASM dependencies. Contains only serde-serializable types
//! that represent editor-owned domain state.

#![deny(missing_docs)]

pub mod adapter;
pub mod animation_clip;
pub mod atlas;
pub mod asset_focus;
pub mod asset_operation_log;
pub mod auto_layer;
pub mod bounded_history;
pub mod causality;
pub mod command;
pub mod component;
pub mod composition;
pub mod document;
pub mod entity_template;
pub mod error_code;
pub mod extension;
pub mod external_source;
pub mod gameplay_lab;
pub mod gallery_journal;
pub mod geometry;
pub mod graph_kernel;
pub mod hierarchy;
pub mod ids;
pub mod importer;
pub mod int_grid;
pub mod limits;
pub mod logic_activation;
pub mod logic_catalog;
pub mod logic_graph;
pub mod logic_operation_log;
pub mod logic_registry;
pub mod logic_validation;
pub mod localization;
pub mod migration;
pub mod operation_log;
pub mod pending_change_set;
pub mod physics;
pub mod plan_diagnostic;
pub mod ports;
pub mod principal;
pub mod project_metadata;
pub mod provenance;
pub mod rebuild_cause;
pub mod recipes;
pub mod remix;
pub mod audio_synth;
pub mod bone_clip;
pub mod character_blueprint;
pub mod rig;
pub mod rig_ik;
pub mod rig_motion;
pub mod rig_contract;
pub mod rig_studio;
pub mod rig_templates;
pub mod revision;
pub mod runtime;
pub mod runtime_delta;
pub mod scene_asset;
pub mod scene_asset_catalog;
pub mod scene_focus;
pub mod scene_instance;
pub mod schema;
pub mod screen_flow;
pub mod semantic_canvas;
pub mod sketch_interpretation;
pub mod semantic_selection;
pub mod session;
pub mod session_port;
pub mod skinning;
pub mod slots;
pub mod sprite;
pub mod sprite_illuminator;
pub mod sprite_diagnostics;
pub mod sprite_material;
pub mod texture_profile;
pub mod texture_set;
pub mod tile_layer;
pub mod tileset;
pub mod time;
pub mod transaction;
pub mod transition_hooks;
pub mod validation;
pub mod world;
pub mod world_command;
pub mod world_studio;

mod det_math;

// Re-export all public types at the root for ergonomic use.
pub use animation_clip::{
    ANIMATION_CLIPS_KEY, AnimationClip, AnimationMarker, AtlasRect, ClipLoadDiagnostic,
    ClipTransport, MAX_FRAME_TICKS, MIN_FRAME_TICKS, TICKS_PER_SECOND, ms_to_ticks, ticks_to_ms,
};
pub use asset_focus::{AssetApplyOutcome, AssetFocus, AssetFocusError};
pub use asset_operation_log::{
    AssetApplyCommandFn, AssetCommand, AssetCommandError, AssetLogEntry, AssetOperationLog,
    ResyncReport, apply_with_user_schemas,
};
pub use atlas::{
    ATLAS_GEOMETRY_ASSET_ID, ATLAS_PLAN_DERIVATIVE_ID, ATLAS_PLAN_VERSION, ATLAS_RECIPE_ID,
    ATLAS_RECIPE_KIND, ATLAS_RECIPE_VERSION, ATLAS_SOURCES_ASSET_ID, ATLAS_STUDIO_KEY,
    SPRITE_STUDIO_REFERENCE, AtlasDerivativeChain, AtlasError, AtlasOriginStatus, AtlasPlan,
    AtlasRecipeExecutor, AtlasSheet, AtlasSource, AtlasSourceProvenance, AtlasSourceUpsert,
    AtlasStudioState, CLIP_DERIVATIVE_ID, CLIP_GEOMETRY_RECIPE_ID, CLIP_GEOMETRY_RECIPE_VERSION,
    ClipGeometryExecutor, MaxRectsHeuristic, PackAlgorithm, PackOptions, PackedFrame,
    RIG_DERIVATIVE_ID, RIG_GEOMETRY_RECIPE_ID, RIG_GEOMETRY_RECIPE_VERSION, RigGeometryExecutor,
    RotationPolicy, SourceFacetsChanged, SourceGeometry, atlas_plan_override_compatible,
    atlas_recipe_definition, atlas_uv_rect, clip_geometry_recipe_definition, derive_uv,
    geometry_fingerprint, geometry_manifest_bytes, normalize_by_bounds, pack_atlas,
    plan_fingerprint, register_atlas_derivative_chain, rig_geometry_recipe_definition,
    select_sprite_frame_source, source_geometry, sprite_frame_source_id, update_atlas_sources,
    uv_for_local_point,
};
pub use auto_layer::{
    AutoLayer, AutoLayerId, Pattern3x3, PatternCell, is_auto_layer_stale, regenerate,
};
pub use bounded_history::HistoryView;
pub use component::ComponentInstance;
pub use composition::{
    AtlasPoint, AtlasSpace, CompositionApplyFn, CompositionCommand, CompositionError,
    CompositionLog, CompositionLogEntry, CompositionProcessorApply, CompositionRegistry,
    ElapsedMs, FramePlacement, FramePoint, FrameSpace, ImagePoint, ImageSpace, LengthUnit,
    LocalPoint, LocalSpace, Pivot, Placement, QuarterTurn, RigAttachment, RigPoint, RigSpace,
    Size, SpaceKind, SpaceMarker, SpacePoint, TypedRef, WorldPoint, WorldSpace,
};
pub use document::{Anchor, Color, Entity, SceneDocument, Vec2};
pub use error_code::ErrorCode;
pub use geometry::{
    Affine2D, Bounds, ColliderPolygon, CornerRadii, FillRule, FlatSubpath, GeometryError,
    MeshGeometry, Path2D, PathCommand, Silhouette, StrokeCap, StrokeJoin, StrokeOptions, Winding,
    contour_contains_point, contours_self_intersect, normalize_winding, signed_area, stroke_polyline,
    winding_of,
};
pub use extension::{
    Capability, CapabilityDescriptor, ExtensionError, ExtensionHandle, ExtensionId,
    ExtensionManifest, ExtensionSummary, Permission, PermissionArea, PermissionScope, SemVer,
};
pub use ids::{
    AssetId, DocumentId, DocumentPath, EntityId, LayerId, LocalId, SceneAssetLocalId, StableId,
};
pub use int_grid::{
    IntGridCell, IntGridCoord, IntGridLayer, IntGridLayerId, IntGridMap, IntGridSchemaKind,
};
pub use logic_catalog::{LogicGraphCatalog, LogicGraphCatalogError};
pub use logic_graph::{
    LogicEdge, LogicGraphAsset, LogicGraphCatalogEntry, LogicInstance, LogicNode, LogicNodeRole,
    NodeId, NodeTypeId, PortId, count_logic_bindings, editor_logic_binding_component,
    find_dangling_edge_nodes, find_duplicate_node_id,
};
pub use logic_operation_log::{
    BindError, BindingId, BindingRecord, LogicCommand, LogicCommandError, LogicLogEntry,
    LogicOperation, LogicOperationLog,
};
pub use logic_registry::{
    LogicNodeRegistry, NodeDescriptor, NodeEvaluator, ParamSpec, PortSpec, PortValueType,
};
pub use localization::{
    EntryContext, FallbackSource, HudBox, HudPreview, LOCALIZATION_FORMAT_VERSION, LocaleTag,
    LocalizationCatalog, LocalizationEntry, LocalizationError, LocalizationFormat, Message,
    PlaceholderIssue, PlaceholderIssueKind, PlaceholderReport, PluralCategory, PseudoOptions,
    ResolvedMessage, ReviewStatus, Scope as LocalizationScope, SearchHit, Segment,
    char_width_units, extract_placeholders, interpolate, measure_text, plural_category,
    preview_hud, pseudolocalize, tokenize_message, validate_entry_key, validate_message_text,
};
pub use logic_validation::{LogicValidationIssue, LogicValidationIssueCode, validate_logic_graph};
pub use pending_change_set::{
    AppliedChangeSet, ChangeSetDiff, ChangeSetHistoryReceipt, ChangeSetPreview, ComponentDiff,
    ComponentDiffKind, ComponentFieldDiff, PendingChangeSet, PendingChangeSetSummary,
    ProposalError, ProposalScope, apply_change_set, diff_documents, preview_change_set,
};
pub use plan_diagnostic::{PlanDiagnostic, PlanDiagnosticKind, PlanDiagnosticSeverity};
pub use gallery_journal::GalleryRollbackFailure;
pub use gameplay_lab::{
    LAB_ALGORITHM_VERSION, LAB_RECIPE_ID, LAB_TICK_DT_SECS, LabBehaviorSpec, LabError,
    LabPublishOutcome, LabRecipeState, LabScenario, ProjectileParams,
};
pub use physics::{
    AlphaImage, AuthoredCollider, BakedContactProbe, BakeOptions, CollisionFilter, ColliderRole,
    ColliderSource, CompatibilityVerdict, Contact, ContactDestination, ContactKind, LAYER_ALL,
    LAYER_ENEMY, LAYER_HITBOX, LAYER_HURTBOX, LAYER_PICKUP, LAYER_PLAYER, LAYER_SENSOR,
    LAYER_WORLD, PHYSICS_STUDIO_FORMAT_VERSION, PHYSICS_STUDIO_KEY, PhysicsError,
    PhysicsMaterial, PhysicsStudioState, TapeTickReport, TraceOptions, assess_contact_destination,
    bake_source, capsule_polygon, circle_polygon, contact_between, contact_kind,
    convex_decompose, convex_decompose_polygon, find_contacts, is_convex, polygons_overlap,
    run_baked_contact_tape, simplify_polyline, simplify_silhouette, trace_alpha,
};
pub use ports::{ProjectStore, StoreEntry, StoreError};
pub use principal::{Principal, PrincipalParseError};
pub use remix::{
    AppearanceSubstitution, CharacterRemixOutcome, CharacterRemixSpec, LICENSE_EXTENSION_KEY,
    OverrideResolution, REMIX_PROVENANCE_KEY, RemixError, RemixImpact, RemixKind, RemixProvenance,
    SceneRemixOutcome, SceneRemixSpec, assess_remix_impact, declared_license_of, fingerprint_json,
    remix_character, remix_provenance_of, remix_scene_asset, resolve_remix_override_conflict,
    set_declared_license,
};
pub use recipes::{
    DerivativeBinding, DerivativeId, DerivativeRecord, EffectiveDerivative, HumanOverride,
    OverrideCompatibility, Provenance, PublishOutcome, PublishedDerivative, RecipeContext,
    RecipeDefinition, RecipeError, RecipeExecutor, RecipeId, RecipeRegistry, RegenerateReport,
    compute_recipe_fingerprint,
};
pub use audio_synth::{
    AUDIO_GENERATOR_ID, AUDIO_NATIVE_ENTRY, AudioMarker, AudioMarkerPoint, AudioMetadata,
    AudioPreset, AudioSynthError, AudioSynthParams, DEFAULT_PEAK_CEILING, GeneratedSound,
    ImportedSound, LoopPoints, LoopSpec, MAX_DURATION_MS, MAX_FREQUENCY_HZ, MAX_MARKERS,
    MAX_MASTER_VOLUME, MAX_SAMPLE_RATE_HZ, MIN_DURATION_MS, MIN_FREQUENCY_HZ, MIN_SAMPLE_RATE_HZ,
    Waveform, encode_wav_pcm16_mono, import_wav_pcm16_mono, render_audio,
};
pub use bone_clip::{
    BoneClip, BoneClipError, BoneMask, BoneTrack, ClipChannel, ClipEvent, ClipEventCursor,
    ClipEventKind, ClipLayer, ClipMarker, Easing, FiredClipEvent, LayerMode, LoopMode,
    RetargetError, RetargetMissingBone, RotationKey, ScaleKey, TranslationKey, bake_composition,
    blend_poses, compose_layers, sample_transition,
};
pub use rig::{
    Bone, BoneLocalTransform, BoneOverride, BoneRoleKind, Pose, RigError, SKELETON_FORMAT_VERSION,
    Side, Skeleton, evaluate_fk, evaluate_fk_with_root,
};
pub use rig_motion::{
    ClimbParams, CrouchParams, DEFAULT_CONTACT_TOLERANCE, FlyParams, FootContact, GaitParams,
    IdleParams, JumpParams, LimitViolation, LookAtResult, MotionError, MotionGenerator,
    SecondaryParams, SecondarySim, SwimParams, SlitherParams, Terrain, ThrowParams,
    THROW_RELEASE_FRACTION, foot_contacts, look_at_pose, pose_limit_violations, reach_pose,
    resolve_joint_limits,
};
pub use character_blueprint::{
    ACCESSORY_RASTER_ATTACHMENT_ID, ACCESSORY_RASTER_TEXTURE_ID, ACCESSORY_SLOT_ID,
    BLUEPRINT_SKIN_A_ID, BLUEPRINT_SKIN_B_ID, CHARACTER_GENERATOR_ID, CHARACTER_NATIVE_ENTRY,
    CREATURE_GENERATOR_ID, CREATURE_NATIVE_ENTRY,
    CharacterBlueprintError, CharacterBlueprintOutcome, CharacterBlueprintParams,
    CharacterBlueprintReport, CharacterInstantiation, CharacterOrigin, CharacterRecipe,
    HEAD_ORNAMENT_SLOT_ID, HEADWEAR_SLOT_ID,
    BlueprintColliderBinding, PALETTE_COUNT, RasterPlaceholderContract, RasterUvContract,
    TORSO_GARMENT_SLOT_ID, add_blueprint_variant, apply_blueprint_to_document, blueprint_colliders,
    generate_character_blueprint, instantiate_character_from_recipe, palette_at,
    raster_placeholder_contract, raster_texture_for_attachment, substitute_slot_attachment,
};
pub use rig_contract::{
    RigDelta, RigOp, RigOutcome, RigResponseMode, RigContractError, current_rig_revision,
    rig_revision,
};
pub use rig_studio::{
    RIG_STUDIO_FORMAT_VERSION, RIG_STUDIO_KEY, RIG_STUDIO_LEGACY_FORMAT_VERSION, RigDefinition,
    RigInstance, RigStudioError, RigStudioState,
};
pub use rig_templates::{
    DEFAULT_SKIN_ID as RIG_TEMPLATE_DEFAULT_SKIN_ID, MirrorAxis, RigTemplateBundle,
    RigTemplateError, RigTemplateKind, RigTemplateParams, check_mirror_symmetry,
    generate_rig_template, joint_limit_for, validate_params,
};
pub use revision::{
    revision_of_bytes, revision_of_json, revision_of_json_value, try_revision_of_json,
    try_revision_of_json_value,
};
pub use rig_ik::{
    BendDirection, Constraint as RigConstraint, DEFAULT_IK_TOLERANCE, IkError, IkGoal, IkResult,
    IkStatus, JointLimit, RigSolution, TransformChannels, apply_constraints, solve_rig,
    solve_two_bone_ik, solve_two_bone_ik_with_root, validate_constraints,
};
pub use skinning::{
    AUTO_WEIGHT_EPSILON, AUTO_WEIGHT_FALLBACK_BONE_LENGTH, BoneWeight, MAX_INFLUENCES_PER_VERTEX,
    SKINNING_FORMAT_VERSION, SkinningApplyFn, SkinningCommand, SkinningError, SkinningLog,
    SkinningLogEntry, SkinningProcessorApply, SkinningRegistry, SkinnedMesh, VertexWeights,
    WEIGHT_SUM_TOLERANCE, apply_skinning_command, auto_weights, deform_mesh,
    deform_mesh_with_root, skin_matrices, skin_matrices_with_root,
};
pub use slots::{
    Attachment, AttachmentKind, ResolvedSlot, SLOT_SKIN_FORMAT_VERSION, Skin, SkinEntry, Slot,
    SlotError, SlotEvaluation, SlotRig, evaluate_slots, evaluate_slots_with_root,
    rig_attachment_affine,
};
pub use scene_asset::{
    AssetReference, ExposedProperty, LevelLayer, RelationshipKind, RoleWarning,
    SceneAssetDefinitionAction, SceneAssetDefinitionStatus, SceneAssetDefinitionView,
    SceneAssetDocument, SceneAssetEntity, SceneAssetRelationship, SceneAssetRole,
    SceneInstanceLayer, SceneInstanceLayerKind, scene_asset_definition_view,
};
pub use scene_asset_catalog::{
    CatalogError, CatalogWarning, SceneAssetCatalog, SceneAssetCatalogEntry, mint_asset_id,
    normalize_logical_path,
};
pub use scene_focus::{ApplyOutcome, SceneFocus, SceneFocusError};
pub use provenance::{
    EffectiveAttribution, KitInstallation, MissingDependency, OpenSourceTarget,
    ProvenanceConflict, ProvenanceReceiptSummary, ProvenanceSubjectKind, ReusableProvenance,
    provenance_from_derivative, provenance_from_rig_instance, provenance_from_scene_instance,
};
pub use scene_instance::{
    ComponentOverride, ComponentOverrideStatus, SceneInstance,
    component_override_status_after_field_rename, mint_instance_id,
};
pub use schema::{
    ApplyBackPolicy, ApplyBackScope, ComponentSchema, ComponentTypeId, Constraint, FieldDef,
    FieldType, SchemaError, SchemaKind, SourceLocation, is_builtin_type,
};
pub use semantic_canvas::{
    BoneHit, CanvasError, EntityHit, IkCanvasProposal, MIN_PICK_PX, PLAIN_HALF_EXTENT,
    SPRITE_HALF_EXTENT, ScreenPoint, SemanticTrajectory, ViewportTransform, entities_in_region,
    entity_world_position, ik_goal_change_set, pick_at, pick_bone_at, pick_entity_at, pick_ref_at,
    region_bounds_from_world, region_from_screen_drag, region_selection, stroke_to_world_points,
    trajectory_change_set,
};
pub use sketch_interpretation::{
    DEFAULT_PLATFORM_THICKNESS, DEFAULT_POSE_MATCH_TOLERANCE, DEFAULT_REVIEW_UNCERTAINTY,
    NoSketchImageProvider, SKETCH_FORMAT_VERSION, SketchCandidate, SketchElement,
    SketchElementKind, SketchError, SketchHint, SketchIkTarget, SketchImage,
    SketchImageProvider, SketchInput, SketchOptions, SketchPlatform, SketchStroke,
    interpret_sketch, interpret_sketch_image,
};
pub use semantic_selection::{
    Annotation, NewAnnotation, ObservedRevision, ResolutionContext, ResolvedRef, ResolvedTarget,
    Selection, SelectionError, SemanticIntent, SemanticRef, SemanticTarget, catalog_revision,
    document_revision, resolve_intent, resolve_ref, resolve_selection, validate_new_annotation,
};
pub use session::{
    AppliedChangeMeta, AssetSessionState, ChangeSetSummary, HistoryScope, LogicSessionState,
    PreviewInspectorState, SceneSessionState, SourceFilesCache, WorldSessionState,
};
pub use sprite_diagnostics::{
    SpriteImageDiagnostic, SpriteMaterialDiagnostic, TextureProfileDiagnostic,
};
pub use texture_profile::{
    ProfileEvaluation, SamplerFilter, TEXTURE_PROFILE_VERSION, TextureProfileKind,
    TextureProfileMetadata, compute_fingerprint, evaluate_texture_profile,
};
pub use texture_set::{
    BitmapMask, BitmapPlacement, BitmapSetPlan, ExpandedFrame, MapHash, MapKind, NineSlice,
    NineSlicePiece, NineSliceRect, SplitCell, SplitRect, SplitSpec, TEXTURE_SET_PLAN_VERSION,
    TextureSet, TextureSetConfig, TextureSetError, TextureSetLimits, TextureSetPlan,
    TextureSetSource, VariantSpec, nine_slice_uv_rects, pack_texture_set,
    pack_texture_set_bitmap, scaled_source, split_sources, split_variant_id, variant_id,
};
pub use tile_layer::TileLayer;
pub use tileset::{
    AsepriteFrame, AsepriteMetadata, AsepriteSlice, AsepriteTag, TileCoord, TileGrid, TileRef,
    TilesetAsset, TilesetId, TilesetManager, TilesetMetadata,
};
pub use time::{Clock, Timestamp};
pub use transaction::{
    Applier, ApprovalPolicy, ChangeOrigin, ChangeSet, DiffSummary, EffectsSummary, ResourceKind,
    ResourceRef, TransactionKernel, UnknownResourceKindError, ValidationReport,
};
pub use transaction::{ApplyReceipt, KernelError};
pub use transition_hooks::{
    ActorBehaviorState, CampaignRule, CompareOp, EvalContext, FiredHook, HookBinding,
    HookRuntime, HookRuntimeError, LifecyclePoint, ParamValue, ScreenNode, ScreenTopology,
    TransitionDocument, TransitionEdge, TransitionEditor, TransitionError, TransitionPoint,
    TypedCondition,
};
// §6 new types
pub use causality::{CausalityEdge, CausalityEdgeKind};
pub use logic_activation::{
    LOGIC_ACTIVATION_RING_CAP, LogicActivationEvent, LogicActivationRing, ring_push,
};
pub use rebuild_cause::RebuildCause;
// v0.90 PR1: EditorSessionPort trait + RuntimeDelta
pub use limits::{
    MAX_CANDIDATE_BYTES, MAX_DOCUMENT_BYTES, MAX_PROGRAM_BYTES, MAX_REPLAY_BYTES, ONE_MIB_BYTES,
    RECENT_CHANGE_SETS_CAP,
};
pub use runtime_delta::{RUNTIME_DELTA_BUFFER_CAP, RuntimeDelta};
pub use session_port::{
    AssetSessionPort, EditorSessionPort, LogicSessionPort, PendingChangeSetsSessionPort,
    RuntimeSessionPort, SceneSessionPort,
};
pub use sprite_illuminator::{
    BevelMode, BevelSelection, BrushKind, BrushStroke, EmissiveLayer, ExportedMap, GeneratedMaps,
    GradientMethod, HeightField, HeightSource, ILLUMINATION_Y_AXIS_NOTE,
    ILLUMINATOR_FORMAT_VERSION, IlluminatorApplyFn, IlluminatorCommand, IlluminatorDocument,
    IlluminatorError, IlluminatorLog, IlluminatorLogEntry, IlluminatorProcessorApply, MapSpace,
    NormalConvention, NormalParams, PixelMask, RectSelection, RgbaMap, TestLight, apply_bevel,
    apply_brush, apply_illuminator_command, brush_falloff, emissive_layer_to_map,
    encode_normal_map, erase_emissive, generate_illuminated_maps, height_from_rgba8,
    height_gradient, height_to_normals, height_to_normal_map, height_to_relief_map, linear_to_srgb,
    linear_to_srgb_u8, paint_emissive, require_destination_material, shade_maps, srgb_to_linear,
    srgb_u8_to_linear,
};
pub use sprite_material::{
    DISSOLVE_NOISE_SCALE, DISSOLVE_SHADER_RESOURCE, FLASH_SHADER_RESOURCE,
    MATERIAL_DESTINATION_PLAYER, MATERIAL_DESTINATION_SCENE, ParsedSpriteMaterial,
    SpriteMaterialPreset, SpriteMaterialSpec, ensure_sprite_material_fields,
};
pub use sprite::{
    BatchTransform, BrushShape, BrushSpec, PixelSelection, RgbPixel, RgbaPixel, SelectionCombine,
    SPRITE_FORMAT_VERSION, SPRITE_STUDIO_KEY, SpriteDocument, SpriteError, SpriteFrame,
    SpriteHistoryEntry, SpriteLayer, SpriteOp, SpriteSession, SpriteSheet, SpriteSlice,
    SpriteStudioState, SpriteTag, Symmetry, apply_op, batch_transform_op, composite_over,
    default_frame_duration_ms, onion_composite, trim_rgba,
};

// Project metadata (moved from editor-bevy/persistence for ADR-0046 S1)
pub use project_metadata::ProjectMetadata;

// v0.93 PR1: External source provenance (ADR-0041) + Importer protocol (ADR-0040 step 3)
pub use external_source::{
    ConflictPolicy, ExternalSource, ExternalSourceKind, OwnershipRule, ProvenanceDiff,
    SourceMapping,
};
// Graph kernel (ADR-0053): pure-Rust dialect-agnostic substrate.
pub use graph_kernel::{
    ChangeSetDialect, EdgeIndex, Graph, GraphKernelError, GraphMut, GraphMutStrictness,
    LogicGraphDialect, LogicGraphDialectMut, NodeIndex, SceneAssetDialect, WorldGraphDialect,
    ancestors, descendants, has_cycle, leaves, reachable_from, roots, topological_sort,
    topological_sort_subset,
};
// Shared scene-hierarchy reparent walk (TASK-683).
pub use hierarchy::{HierarchyIndex, ReparentError, check_reparent};
// Query builder (GRAPH-010).
pub use graph_kernel::query::{PredicateId, PredicateTable, Query, QueryState, SetOpKind};
pub use importer::{
    BuildChangeSetOutput, Importer, ImporterDescriptor, ImporterError, ImporterHandle,
    ImporterInput, ImporterVersion, ImporterVersionRange, ParseOutput, ResourceDraft,
};
pub use world::{
    EntranceRef, LayoutPolicy, LinkDirection, StreamingPolicy, WorldCatalogEntry, WorldDocument,
    WorldId, WorldLevelRef, WorldLink, WorldLinkKind,
};
pub use world_studio::{
    BIOME_DIRT, BIOME_EMPTY, BIOME_GRASS, BIOME_SAND, BIOME_STONE, BIOME_WATER, BIOMES,
    CellOverride, GeneratedWorld, ImportedAutoRule, LSystemParams, PlacementSource, Portal,
    PortalTransition, PrefabPlacement, SplineCarve, WORLD_GENERATOR_VERSION, WORLD_RECIPE_ID,
    WORLD_RECIPE_KIND, WORLD_STUDIO_FORMAT_VERSION, WORLD_STUDIO_KEY, WorldGenParams,
    WorldManifest, WorldRecipeExecutor, WorldStudioError, WorldStudioState, apply_overrides,
    apply_portal_transition, biome_from_identifier, biome_identifier, derive_wang_tiles,
    export_ldtk, export_tiled, generate, import_ldtk, import_tiled, is_solid_biome,
    lsystem_endpoints, lsystem_expand, poisson_disc, regenerate_from_state, solid_components,
    terrain_colliders, wang_mask, wang_tile_index, world_recipe_definition,
};

// H2.5 Block A — runtime coordination types
pub use runtime::{
    ActuatorBus, ActuatorIntent, ActuatorIntentError, ActuatorOutput, HotReloadRequest, LinearBus,
    PlayModeRequest, PortValue, SignalId, Trigger,
};
