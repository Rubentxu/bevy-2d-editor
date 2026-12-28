//! Scene Asset Document — editor-owned durable authoring types per ADR-0005.
//!
//! PR2 refactoring: this module is now a thin re-export wrapper.
//! All pure types live in `editor_model::scene_asset`.
//!
//! TASK-687 (R25-17): canonical ids are re-exported here under their
//! canonical names (`SceneAssetLocalId`, `LayerId` from
//! `editor_model::ids`). The historical `LocalId` name is kept only as a
//! deprecated alias for `SceneAssetLocalId` during the transition: bare
//! `LocalId` now denotes the entity-local id (`editor_model::ids::LocalId`,
//! re-exported as `document::LocalId`), so new code must name the asset-local
//! id `SceneAssetLocalId` to avoid confusing the two.

// Canonical ids: the asset-local entity id and the level-layer id.
pub use editor_model::ids::{LayerId, SceneAssetLocalId};

/// Deprecated alias kept during the transition (since 0.87.0).
#[deprecated(
    since = "0.87.0",
    note = "Use SceneAssetLocalId (editor_model::ids::SceneAssetLocalId) instead: bare LocalId is the entity-local id"
)]
pub type LocalId = editor_model::ids::SceneAssetLocalId;

pub use editor_model::scene_asset::{
    AssetReference, ExposedProperty, LevelLayer, RelationshipKind, RoleWarning, SceneAssetDocument,
    SceneAssetEntity, SceneAssetMetadata, SceneAssetRelationship, SceneAssetRole, validate_role,
};

// SceneInstanceLayerKind is not in editor_model (editor_model uses inline enum in LevelLayer).
// Keep the local definition for backward compatibility.
pub use editor_model::scene_asset::SceneInstanceLayerKind;

// SceneInstanceLayer and TileLayerId are in editor_model but with different structures.
// Provide local definitions as aliases for the editor-bevy-specific variants.
pub use editor_model::scene_asset::SceneInstanceLayer;

#[cfg(test)]
mod tests {
    use super::*;
    use std::any::TypeId;

    /// Old consumer: the deprecated `scene_asset::LocalId` route still
    /// compiles and is interchangeable with the canonical name.
    #[test]
    #[allow(deprecated)]
    fn deprecated_local_id_alias_is_scene_asset_local_id() {
        let old: LocalId = SceneAssetLocalId::new("root");
        let new: SceneAssetLocalId = LocalId::new("root");
        assert_eq!(old, new);
        assert_eq!(TypeId::of::<LocalId>(), TypeId::of::<SceneAssetLocalId>());
        assert_eq!(
            TypeId::of::<SceneAssetLocalId>(),
            TypeId::of::<editor_model::ids::SceneAssetLocalId>()
        );
    }

    /// Old and new consumers: `scene_asset::LayerId` is the canonical
    /// `editor_model::ids::LayerId`, so both routes name the same type.
    #[test]
    fn layer_id_route_is_canonical() {
        let via_route: LayerId = editor_model::ids::LayerId::new("lyr_1");
        let via_canonical: editor_model::ids::LayerId = LayerId::new("lyr_1");
        assert_eq!(via_route, via_canonical);
        assert_eq!(
            TypeId::of::<LayerId>(),
            TypeId::of::<editor_model::ids::LayerId>()
        );
    }

    /// The asset-local id must not be confused with the entity-local id:
    /// they are distinct types demanding distinct values at compile time.
    #[test]
    fn scene_asset_local_id_is_not_entity_local_id() {
        assert_ne!(
            TypeId::of::<SceneAssetLocalId>(),
            TypeId::of::<editor_model::ids::LocalId>()
        );
        assert_ne!(
            TypeId::of::<SceneAssetLocalId>(),
            TypeId::of::<crate::document::LocalId>()
        );

        fn takes_asset_id(_: SceneAssetLocalId) {}
        fn takes_entity_id(_: editor_model::ids::LocalId) {}
        takes_asset_id(SceneAssetLocalId::new("root"));
        takes_entity_id(editor_model::ids::LocalId::new("root"));
        // takes_asset_id(editor_model::ids::LocalId::new("root")); // would not compile
        // takes_entity_id(SceneAssetLocalId::new("root")); // would not compile
    }
}
