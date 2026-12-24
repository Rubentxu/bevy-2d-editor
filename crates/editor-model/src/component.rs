//! Component types for the editor model.

use crate::schema::ComponentTypeId;
use serde::{Deserialize, Serialize};

/// A component instance attaching typed values to an entity.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ComponentInstance {
    /// Fully-qualified type identifier (e.g. "editor.Transform2D").
    pub type_id: ComponentTypeId,
    /// Serialized field values as JSON.
    #[serde(default)]
    pub values: serde_json::Value,
}
