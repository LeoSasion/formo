// SPDX-License-Identifier: GPL-3.0-or-later
//! Sparse, definition-local properties. Only names cross the resource boundary.
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// Projection in local metres. No file, asset path or external reference.
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TextureMap {
    pub sw: f64,
    pub sh: f64,
    pub rot: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub uvw: Option<[f64; 8]>,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct EdgeAttributes {
    pub edge: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub layer: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub material: Option<String>,
    /// Additional host data prevents lossless replacement.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub protected: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FaceAttributes {
    pub face: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub layer: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub material: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub back_material: Option<String>,
    /// Explicitly use front paint on both sides instead of a separate back stamp.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub double_sided: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub hidden: bool,
    /// Additional host data prevents lossless replacement.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub protected: bool,
    /// Edit via PositionTexture only. Mapping is independent of the face's winding.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub texture: Option<TextureMap>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub back_texture: Option<TextureMap>,
}

impl FaceAttributes {
    /// Effective front and back names including a placement's default paint.
    pub fn paints<'a>(&'a self, owner: Option<&'a String>) -> [Option<&'a String>; 2] {
        let front = self.material.as_ref().or(owner);
        let rear = if self.double_sided {
            front
        } else if self.material.is_none() {
            self.back_material.as_ref().or(owner)
        } else {
            self.back_material.as_ref()
        };
        [front, rear]
    }
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MeshAttributes {
    /// One row per decorated edge, strictly increasing by original edge index.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub edges: Vec<EdgeAttributes>,
    /// One row per decorated face, strictly increasing by original face index.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub faces: Vec<FaceAttributes>,
}

impl MeshAttributes {
    pub fn is_empty(&self) -> bool {
        self.edges.is_empty() && self.faces.is_empty()
    }
}

/// A compact projection of one definition at the returned instance handles.
/// Flag arrays and attribute rows use the same local indices as read_meshes.
#[derive(Clone, Debug, Default, PartialEq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MeshProperties {
    pub edge_count: usize,
    pub face_count: usize,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub soft: Vec<usize>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub hidden: Vec<usize>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub curved: Vec<usize>,
    pub attributes: MeshAttributes,
}
