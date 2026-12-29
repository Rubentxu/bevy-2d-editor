//! Instance projection — maps Scene Asset documents to preview entities.
//!
//! Design decision D5: `root_local_ids` gate that returns only top-level
//! LocalIds (entities with no incoming Child relationships).

use std::collections::BTreeMap;

use serde::Serialize;

use crate::scene_asset::{
    RelationshipKind, SceneAssetDocument, SceneAssetLocalId, SceneAssetRelationship,
};

/// Why one Scene Instance (or one of its asset entities) was not projected.
///
/// TASK-435: before, every incomplete projection collapsed into a silent
/// `continue` — a missing asset reference, a failed resolution and a
/// missing stable identity were indistinguishable in the preview and no
/// diagnostic survived. The three causes are now kept distinct so the
/// preview diagnostics (see `preview_runtime::SpriteDiagnostics`) can
/// name the actual one.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum InstanceProjectionCause {
    /// The resolver returned `None` for the instance's asset reference:
    /// the source asset body is absent from the cache/store.
    MissingReference,
    /// The asset was found but `effective_values` rejected it. `detail`
    /// carries the underlying `OverrideError` message (e.g. an empty
    /// asset has no entities to project).
    InvalidResolution { detail: String },
    /// The asset resolved, but the persisted `id_map` has no StableId
    /// for this asset entity, so it cannot be placed in the preview.
    /// Sibling entities of the same instance keep projecting.
    MissingIdentity,
}

impl InstanceProjectionCause {
    /// Stable snake_case code distinguishing the cause in diagnostics.
    pub fn code(&self) -> &'static str {
        match self {
            InstanceProjectionCause::MissingReference => "missing_reference",
            InstanceProjectionCause::InvalidResolution { .. } => "invalid_resolution",
            InstanceProjectionCause::MissingIdentity => "missing_identity",
        }
    }

    /// Useful cause detail: the resolution error for
    /// `InvalidResolution`, empty for the other causes (their identity
    /// and asset reference already say what is missing).
    pub fn detail(&self) -> &str {
        match self {
            InstanceProjectionCause::InvalidResolution { detail } => detail,
            _ => "",
        }
    }
}

/// One incomplete-projection diagnostic, surfaced to JS probes/UI.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct InstanceProjectionDiagnostic {
    /// Stable identifier of the placed Scene Instance.
    pub instance_id: crate::document::StableId,
    /// Logical path of the source Scene Asset (`AssetReference::as_str`).
    pub asset_ref: String,
    /// Asset entity that could not be projected; `None` when the whole
    /// instance was skipped (missing reference / invalid resolution).
    pub local_id: Option<SceneAssetLocalId>,
    /// Why the projection is incomplete.
    pub cause: InstanceProjectionCause,
}

impl InstanceProjectionDiagnostic {
    /// Runtime-facing warning line for this diagnostic (the wording the
    /// frontend renders from `PreviewMetrics.warnings`).
    pub fn warning_message(&self) -> String {
        match &self.cause {
            InstanceProjectionCause::MissingReference => format!(
                "Scene Instance '{}' could not be projected: source asset '{}' is missing (missing_reference); instance skipped",
                self.instance_id.as_str(),
                self.asset_ref
            ),
            InstanceProjectionCause::InvalidResolution { detail } => format!(
                "Scene Instance '{}' could not be projected: source asset '{}' could not be resolved: {} (invalid_resolution); instance skipped",
                self.instance_id.as_str(),
                self.asset_ref,
                detail
            ),
            InstanceProjectionCause::MissingIdentity => format!(
                "Scene Instance '{}' asset entity '{}' could not be projected: no stable identity mapped for it (missing_identity); entity skipped",
                self.instance_id.as_str(),
                self.local_id
                    .as_ref()
                    .map(|l| l.as_str())
                    .unwrap_or_default()
            ),
        }
    }
}

/// A projected entity in the preview world, derived from a Scene Asset.
#[derive(Debug, Clone, PartialEq)]
pub struct PreviewEntity {
    /// The StableId assigned during instance placement.
    pub stable_id: crate::document::StableId,
    /// The SceneAssetLocalId from the source asset.
    pub local_id: SceneAssetLocalId,
    /// Component values from the asset entity.
    pub component_values: Vec<crate::document::ComponentInstance>,
}

/// Returns all root LocalIds from a SceneAssetDocument.
///
/// A root is an entity with NO incoming Child relationships
/// from any other entity in the asset.
///
/// Design decision D5 gate:
///
/// - empty asset → 0 roots
/// - single entity with no children → 1 root
/// - multiple entities with clear hierarchy → count of top-level entities
///
/// # Arguments
///
/// * `asset` - The SceneAssetDocument to extract roots from
///
/// # Returns
///
/// Vec of SceneAssetLocalId representing root entities
pub fn root_local_ids(asset: &SceneAssetDocument) -> Vec<SceneAssetLocalId> {
    use editor_model::graph_kernel::{Graph, SceneAssetDialect, roots};

    let dialect = SceneAssetDialect::new(asset);
    roots(&dialect)
        .into_iter()
        .filter_map(|idx| dialect.node(idx).map(|e| e.local_id.clone()))
        .collect()
}

/// Project all Scene Instances in a document into preview entities.
///
/// For each instance in `doc.instances`, this function:
/// 1. Resolves the asset reference via the provided closure
/// 2. Runs `effective_values` to compute the resolved component values
/// 3. Maps each resolved entity to its StableId via the persisted `id_map`
///
/// The returned `PreviewEntity` values carry the `stable_id` from the id_map,
/// NOT from `effective_values`' throwaway mint — this is the design D3 decision.
///
/// # Arguments
///
/// * `doc` - The SceneDocument containing instances to project
/// * `resolve` - Closure that resolves an AssetReference to a SceneAssetDocument
///
/// # Returns
///
/// Vec of PreviewEntity, one per instance entity. Empty Vec if no instances.
///
/// Incomplete projections (missing reference, invalid resolution,
/// missing identity) are skipped exactly as before — valid entities
/// still project and the visual fallback is unchanged — but their
/// causes are discarded. Callers that surface diagnostics should use
/// [`project_instances_with_diagnostics`] instead (TASK-435).
pub fn project_instances(
    doc: &crate::document::SceneDocument,
    resolve: &dyn Fn(&crate::scene_asset::AssetReference) -> Option<SceneAssetDocument>,
) -> Vec<PreviewEntity> {
    project_instances_with_diagnostics(doc, resolve).0
}

/// Project Scene Instances like [`project_instances`], additionally
/// returning one [`InstanceProjectionDiagnostic`] per incomplete
/// projection: a missing asset reference, an invalid resolution
/// (carrying the `OverrideError` detail), or an asset entity with no
/// mapped stable identity.
///
/// Valid entities are preserved under every cause: a missing identity
/// skips only that asset entity, and broken instances never block
/// sibling instances from projecting.
pub fn project_instances_with_diagnostics(
    doc: &crate::document::SceneDocument,
    resolve: &dyn Fn(&crate::scene_asset::AssetReference) -> Option<SceneAssetDocument>,
) -> (Vec<PreviewEntity>, Vec<InstanceProjectionDiagnostic>) {
    use crate::scene_instance_overrides::effective_values;

    let mut results = Vec::new();
    let mut diagnostics = Vec::new();

    for instance in doc.instances.values() {
        // Resolve the asset
        let asset = match resolve(&instance.asset_ref) {
            Some(a) => a,
            None => {
                diagnostics.push(InstanceProjectionDiagnostic {
                    instance_id: instance.instance_id.clone(),
                    asset_ref: instance.asset_ref.as_str().to_string(),
                    local_id: None,
                    cause: InstanceProjectionCause::MissingReference,
                });
                continue;
            }
        };

        // Run effective_values with a throwaway mint (we use id_map StableIds instead)
        let mut throwaway_counter = 0u32;
        let mut throwaway_mint = || {
            throwaway_counter += 1;
            crate::document::StableId::new(format!("throwaway_{}", throwaway_counter))
        };

        let resolved = match effective_values(&asset, instance, &mut throwaway_mint) {
            Ok(r) => r,
            Err(e) => {
                diagnostics.push(InstanceProjectionDiagnostic {
                    instance_id: instance.instance_id.clone(),
                    asset_ref: instance.asset_ref.as_str().to_string(),
                    local_id: None,
                    cause: InstanceProjectionCause::InvalidResolution {
                        detail: e.to_string(),
                    },
                });
                continue;
            }
        };

        // Map each resolved entity to its StableId via the persisted id_map
        for (local_id, resolved_entity) in resolved.entities {
            // Get the StableId from the persisted id_map
            let stable_id = match instance.id_map.get(&local_id) {
                Some(sid) => sid.clone(),
                None => {
                    diagnostics.push(InstanceProjectionDiagnostic {
                        instance_id: instance.instance_id.clone(),
                        asset_ref: instance.asset_ref.as_str().to_string(),
                        local_id: Some(local_id.clone()),
                        cause: InstanceProjectionCause::MissingIdentity,
                    });
                    continue;
                }
            };

            results.push(PreviewEntity {
                stable_id,
                local_id: local_id.clone(),
                component_values: resolved_entity
                    .components
                    .into_iter()
                    .map(|c| crate::document::ComponentInstance {
                        type_id: c.type_id,
                        values: c.values,
                    })
                    .collect(),
            });
        }
    }

    (results, diagnostics)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scene_asset::{SceneAssetEntity, SceneAssetRole};

    fn make_asset(
        entities: Vec<SceneAssetEntity>,
        relationships: Vec<SceneAssetRelationship>,
    ) -> SceneAssetDocument {
        SceneAssetDocument {
            layers: vec![],
            asset_id: "test-asset".to_string(),
            logical_path: "assets/test.bsn".to_string(),
            role: SceneAssetRole::Actor,
            version: 1,
            entities,
            relationships,
            exposed_properties: vec![],
            metadata: Default::default(),
            extension_data: BTreeMap::new(),
        }
    }

    #[test]
    fn root_local_ids_empty_asset_returns_empty() {
        let asset = make_asset(vec![], vec![]);
        let roots = root_local_ids(&asset);
        assert!(roots.is_empty(), "Empty asset should have 0 roots");
    }

    #[test]
    fn root_local_ids_single_entity_returns_that_entity() {
        let entity = SceneAssetEntity {
            local_id: SceneAssetLocalId::new("root".to_string()),
            local_path: "root".to_string(),
            name: "Single Entity".to_string(),
            components: vec![],
            extension_data: BTreeMap::new(),
        };
        let asset = make_asset(vec![entity], vec![]);
        let roots = root_local_ids(&asset);
        assert_eq!(roots.len(), 1, "Single entity should have 1 root");
        assert_eq!(roots[0].as_str(), "root");
    }

    #[test]
    fn root_local_ids_multi_entity_hierarchy_returns_only_toplevel() {
        // root -> child (root has outgoing Child to child, child has incoming)
        let root = SceneAssetEntity {
            local_id: SceneAssetLocalId::new("root".to_string()),
            local_path: "root".to_string(),
            name: "Root".to_string(),
            components: vec![],
            extension_data: BTreeMap::new(),
        };
        let child = SceneAssetEntity {
            local_id: SceneAssetLocalId::new("child".to_string()),
            local_path: "root/child".to_string(),
            name: "Child".to_string(),
            components: vec![],
            extension_data: BTreeMap::new(),
        };
        let relationships = vec![SceneAssetRelationship {
            from_local_id: SceneAssetLocalId::new("root".to_string()),
            to_local_id: SceneAssetLocalId::new("child".to_string()),
            kind: RelationshipKind::Child,
            field_path: None,
        }];
        let asset = make_asset(vec![root, child], relationships);

        let roots = root_local_ids(&asset);
        assert_eq!(roots.len(), 1, "Hierarchy should have 1 root");
        assert_eq!(roots[0].as_str(), "root");
    }

    #[test]
    fn root_local_ids_two_roots_no_relationships() {
        // Two unrelated entities - both are roots
        let entity1 = SceneAssetEntity {
            local_id: SceneAssetLocalId::new("entity1".to_string()),
            local_path: "entity1".to_string(),
            name: "Entity 1".to_string(),
            components: vec![],
            extension_data: BTreeMap::new(),
        };
        let entity2 = SceneAssetEntity {
            local_id: SceneAssetLocalId::new("entity2".to_string()),
            local_path: "entity2".to_string(),
            name: "Entity 2".to_string(),
            components: vec![],
            extension_data: BTreeMap::new(),
        };
        let asset = make_asset(vec![entity1, entity2], vec![]);

        let roots = root_local_ids(&asset);
        assert_eq!(
            roots.len(),
            2,
            "Two unrelated entities should both be roots"
        );
    }

    #[test]
    fn root_local_ids_deep_hierarchy_only_top_level_returned() {
        // root -> child1 -> grandchild (only root is a root)
        let root = SceneAssetEntity {
            local_id: SceneAssetLocalId::new("root".to_string()),
            local_path: "root".to_string(),
            name: "Root".to_string(),
            components: vec![],
            extension_data: BTreeMap::new(),
        };
        let child1 = SceneAssetEntity {
            local_id: SceneAssetLocalId::new("child1".to_string()),
            local_path: "root/child1".to_string(),
            name: "Child1".to_string(),
            components: vec![],
            extension_data: BTreeMap::new(),
        };
        let grandchild = SceneAssetEntity {
            local_id: SceneAssetLocalId::new("grandchild".to_string()),
            local_path: "root/child1/grandchild".to_string(),
            name: "Grandchild".to_string(),
            components: vec![],
            extension_data: BTreeMap::new(),
        };
        let relationships = vec![
            SceneAssetRelationship {
                from_local_id: SceneAssetLocalId::new("root".to_string()),
                to_local_id: SceneAssetLocalId::new("child1".to_string()),
                kind: RelationshipKind::Child,
                field_path: None,
            },
            SceneAssetRelationship {
                from_local_id: SceneAssetLocalId::new("child1".to_string()),
                to_local_id: SceneAssetLocalId::new("grandchild".to_string()),
                kind: RelationshipKind::Child,
                field_path: None,
            },
        ];
        let asset = make_asset(vec![root, child1, grandchild], relationships);

        let roots = root_local_ids(&asset);
        assert_eq!(roots.len(), 1, "Deep hierarchy should have only 1 root");
        assert_eq!(roots[0].as_str(), "root");
    }

    #[test]
    fn root_local_ids_multiple_roots_with_relationships() {
        // Two separate trees - each has its own root
        let root1 = SceneAssetEntity {
            local_id: SceneAssetLocalId::new("root1".to_string()),
            local_path: "root1".to_string(),
            name: "Root1".to_string(),
            components: vec![],
            extension_data: BTreeMap::new(),
        };
        let child1 = SceneAssetEntity {
            local_id: SceneAssetLocalId::new("child1".to_string()),
            local_path: "root1/child1".to_string(),
            name: "Child1".to_string(),
            components: vec![],
            extension_data: BTreeMap::new(),
        };
        let root2 = SceneAssetEntity {
            local_id: SceneAssetLocalId::new("root2".to_string()),
            local_path: "root2".to_string(),
            name: "Root2".to_string(),
            components: vec![],
            extension_data: BTreeMap::new(),
        };
        let relationships = vec![SceneAssetRelationship {
            from_local_id: SceneAssetLocalId::new("root1".to_string()),
            to_local_id: SceneAssetLocalId::new("child1".to_string()),
            kind: RelationshipKind::Child,
            field_path: None,
        }];
        let asset = make_asset(vec![root1, child1, root2], relationships);

        let roots = root_local_ids(&asset);
        assert_eq!(roots.len(), 2, "Two separate trees should have 2 roots");
        assert!(roots.iter().any(|r| r.as_str() == "root1"));
        assert!(roots.iter().any(|r| r.as_str() == "root2"));
    }

    // ── TASK-435: incomplete projections keep their cause ─────────────

    fn asset_entity(local_id: &str) -> SceneAssetEntity {
        SceneAssetEntity {
            local_id: SceneAssetLocalId::new(local_id.to_string()),
            local_path: local_id.to_string(),
            name: local_id.to_string(),
            components: vec![],
            extension_data: BTreeMap::new(),
        }
    }

    fn make_instance(
        instance_id: &str,
        asset_ref: &str,
        id_map: &[(&str, &str)],
    ) -> editor_model::scene_instance::SceneInstance {
        editor_model::scene_instance::SceneInstance {
            instance_id: crate::document::StableId::new(instance_id.to_string()),
            asset_ref: crate::scene_asset::AssetReference::new(asset_ref.to_string()),
            asset_version_seen: 1,
            id_map: id_map
                .iter()
                .map(|(local, stable)| {
                    (
                        SceneAssetLocalId::new(local.to_string()),
                        crate::document::StableId::new(stable.to_string()),
                    )
                })
                .collect(),
            instance_components: vec![],
            component_overrides: vec![],
            orphaned_component_overrides: vec![],
        }
    }

    fn make_doc(
        instances: Vec<editor_model::scene_instance::SceneInstance>,
    ) -> crate::document::SceneDocument {
        crate::document::SceneDocument {
            version: "0.1".to_string(),
            scene_id: "scene_task435".to_string(),
            name: "TASK-435".to_string(),
            entities: vec![],
            instances: instances
                .into_iter()
                .map(|i| (i.instance_id.clone(), i))
                .collect(),
            extension_data: Default::default(),
        }
    }

    fn resolver_for(
        assets: BTreeMap<String, SceneAssetDocument>,
    ) -> impl Fn(&crate::scene_asset::AssetReference) -> Option<SceneAssetDocument> {
        move |asset_ref| assets.get(asset_ref.as_str()).cloned()
    }

    #[test]
    fn missing_reference_is_distinguished_and_valid_instance_still_projects() {
        let mut assets = BTreeMap::new();
        assets.insert(
            "assets/good".to_string(),
            make_asset(vec![asset_entity("root")], vec![]),
        );
        let doc = make_doc(vec![
            make_instance("inst_good", "assets/good", &[("root", "stable_good_root")]),
            make_instance(
                "inst_missing",
                "assets/ghost",
                &[("root", "stable_ghost_root")],
            ),
        ]);

        let (projected, diagnostics) =
            project_instances_with_diagnostics(&doc, &resolver_for(assets));

        assert_eq!(projected.len(), 1, "valid sibling instance still projects");
        assert_eq!(projected[0].stable_id.as_str(), "stable_good_root");
        assert_eq!(diagnostics.len(), 1);
        let d = &diagnostics[0];
        assert_eq!(d.instance_id.as_str(), "inst_missing");
        assert_eq!(d.asset_ref, "assets/ghost");
        assert_eq!(d.local_id, None);
        assert_eq!(d.cause, InstanceProjectionCause::MissingReference);
        assert_eq!(d.cause.code(), "missing_reference");
        assert!(d.warning_message().contains("missing_reference"));
        assert!(d.warning_message().contains("assets/ghost"));

        // The legacy entry point keeps the old visual behaviour.
        let mut assets = BTreeMap::new();
        assets.insert(
            "assets/good".to_string(),
            make_asset(vec![asset_entity("root")], vec![]),
        );
        let legacy = project_instances(&doc, &resolver_for(assets));
        assert_eq!(legacy, projected);
    }

    #[test]
    fn invalid_resolution_carries_the_underlying_cause() {
        let mut assets = BTreeMap::new();
        assets.insert("assets/empty".to_string(), make_asset(vec![], vec![]));
        let doc = make_doc(vec![make_instance(
            "inst_empty",
            "assets/empty",
            &[("root", "stable_root")],
        )]);

        let (projected, diagnostics) =
            project_instances_with_diagnostics(&doc, &resolver_for(assets));

        assert!(projected.is_empty());
        assert_eq!(diagnostics.len(), 1);
        let d = &diagnostics[0];
        assert_eq!(d.instance_id.as_str(), "inst_empty");
        assert_eq!(d.asset_ref, "assets/empty");
        assert_eq!(d.local_id, None);
        assert_eq!(
            d.cause,
            InstanceProjectionCause::InvalidResolution {
                detail: "empty asset: no entities".to_string()
            }
        );
        assert_eq!(d.cause.code(), "invalid_resolution");
        assert_eq!(d.cause.detail(), "empty asset: no entities");
        assert!(d.warning_message().contains("invalid_resolution"));
        assert!(d.warning_message().contains("empty asset: no entities"));
    }

    #[test]
    fn missing_identity_skips_only_the_unmapped_entity() {
        let mut assets = BTreeMap::new();
        assets.insert(
            "assets/pair".to_string(),
            make_asset(vec![asset_entity("root"), asset_entity("child")], vec![]),
        );
        let doc = make_doc(vec![make_instance(
            "inst_pair",
            "assets/pair",
            &[("root", "stable_root")],
        )]);

        let (projected, diagnostics) =
            project_instances_with_diagnostics(&doc, &resolver_for(assets));

        assert_eq!(projected.len(), 1, "mapped entity is preserved");
        assert_eq!(projected[0].local_id.as_str(), "root");
        assert_eq!(projected[0].stable_id.as_str(), "stable_root");
        assert_eq!(diagnostics.len(), 1);
        let d = &diagnostics[0];
        assert_eq!(d.instance_id.as_str(), "inst_pair");
        assert_eq!(d.asset_ref, "assets/pair");
        assert_eq!(
            d.local_id,
            Some(SceneAssetLocalId::new("child".to_string()))
        );
        assert_eq!(d.cause, InstanceProjectionCause::MissingIdentity);
        assert_eq!(d.cause.code(), "missing_identity");
        assert!(d.warning_message().contains("missing_identity"));
        assert!(d.warning_message().contains("'child'"));
    }

    #[test]
    fn complete_projection_produces_no_diagnostics() {
        let mut assets = BTreeMap::new();
        assets.insert(
            "assets/good".to_string(),
            make_asset(vec![asset_entity("root")], vec![]),
        );
        let doc = make_doc(vec![make_instance(
            "inst_good",
            "assets/good",
            &[("root", "stable_root")],
        )]);

        let (projected, diagnostics) =
            project_instances_with_diagnostics(&doc, &resolver_for(assets));

        assert_eq!(projected.len(), 1);
        assert!(diagnostics.is_empty(), "complete projection stays silent");
    }
}
