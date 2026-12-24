// SPDX-License-Identifier: GPL-3.0-or-later
//! Decode named paints, position records and layers that the native writer
//! can reproduce. A front paint is flat in FM, edge and back paints nested.
use super::{unsupported, Block, Point, Reader, Result, DEFAULT_LAYER};
use formo_api::{EdgeAttributes, FaceAttributes, MeshAttributes};
use serde::Deserialize;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Paint {
    mat: String,
    color: Point,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Back {
    Mirror(bool),
    Paint(Paint),
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Face {
    layer: Option<String>,
    mat: Option<String>,
    color: Option<Point>,
    back: Option<Back>,
    front_uv: Option<[f64; 8]>,
    back_uv: Option<[f64; 8]>,
    #[serde(default)]
    hidden: bool,
}

impl Reader<'_> {
    fn paint_name(&self, paint: Paint) -> Result<String> {
        if self.palette.get(&paint.mat) != Some(&paint.color) {
            return Err(unsupported());
        }
        Ok(paint.mat)
    }

    fn layer_name(&self, name: String) -> Result<String> {
        if name == DEFAULT_LAYER || !self.layers.contains(name.as_str()) {
            return Err(unsupported());
        }
        Ok(name)
    }

    fn face_attributes(&self, bytes: &[u8]) -> Result<FaceAttributes> {
        let face: Face = serde_json::from_slice(bytes).map_err(|_| unsupported())?;
        let material = match (face.mat, face.color) {
            (Some(mat), Some(color)) => Some(self.paint_name(Paint { mat, color })?),
            (None, None) => None,
            _ => return Err(unsupported()),
        };
        let (back_material, double_sided) = match face.back {
            None => (None, false),
            Some(Back::Mirror(true)) => (None, true),
            Some(Back::Mirror(false)) => return Err(unsupported()),
            Some(Back::Paint(paint)) => (Some(self.paint_name(paint)?), false),
        };
        let mapping = |uv: Option<[f64; 8]>, name: Option<&str>| {
            uv.map(|uv| {
                if double_sided || name.and_then(|n| self.texture_source?.get(n)).is_none() {
                    return Err(unsupported());
                }
                Ok(super::super::textures::map(uv))
            })
            .transpose()
        };
        Ok(FaceAttributes {
            texture: mapping(face.front_uv, material.as_deref())?,
            back_texture: mapping(face.back_uv, back_material.as_deref())?,
            layer: face.layer.map(|name| self.layer_name(name)).transpose()?,
            material,
            back_material,
            double_sided,
            hidden: face.hidden,
            ..Default::default()
        })
    }

    pub(super) fn attributes(&self, block: &Block) -> Result<MeshAttributes> {
        let mut attrs = MeshAttributes::default();
        let layers = block
            .layer_names
            .iter()
            .map(|bytes| self.layer_name(serde_json::from_slice(bytes).map_err(|_| unsupported())?))
            .collect::<Result<Vec<_>>>()?;
        let mut paints = block.edge_materials.iter().peekable();
        for (edge, &index) in block.layers.iter().enumerate() {
            let paint = paints.next_if(|p| p.edge == edge);
            if index < 0 && paint.is_none() {
                continue;
            }
            let material = match paint {
                Some(paint) => {
                    let bytes = &self.source[paint.material.clone()];
                    let stamp = serde_json::from_slice(bytes).map_err(|_| unsupported())?;
                    Some(self.paint_name(stamp)?)
                }
                None => None,
            };
            attrs.edges.push(EdgeAttributes {
                edge,
                layer: layers.get(index as usize).cloned(),
                material,
                ..Default::default()
            });
        }
        // The block parser interns repeated face records, so decode each once.
        let table = block
            .attrs
            .iter()
            .map(|b| self.face_attributes(b))
            .collect::<Result<Vec<_>>>()?;
        for (face, &index) in block.face_attr.iter().enumerate() {
            if index >= 0 {
                attrs.faces.push(FaceAttributes {
                    face,
                    ..table[index as usize].clone()
                });
            }
        }
        super::super::attributes::check_mapped(&attrs, block.flags.len(), block.counts.len())
            .map_err(|_| unsupported())?;
        Ok(attrs)
    }
}
