// SPDX-License-Identifier: GPL-3.0-or-later
//! A rigid placement maps local column vectors into the parent frame.
//! Keep exact signed axes compact in existing replies and files.
use schemars::JsonSchema;
use serde::{Deserialize, Serialize, Serializer};
use std::hash::{Hash, Hasher};

/// Right-handed sketch plane. The normal points along the positive extrusion
/// direction. Project x_hint onto the plane to orient the first dimension.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct WorkPlane {
    pub normal: [f64; 3],
    /// Without a hint project world X, or world Y if the projected X is
    /// shorter than 0.1. A supplied hint must not be parallel to the normal.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub x_hint: Option<[f64; 3]>,
}

/// Orthogonal basis, stored by rows. Placement columns may include scale. A negative determinant includes a reflection.
/// Translation is separate and is always expressed in metres.
#[derive(Clone, Copy, Debug, Deserialize, JsonSchema)]
#[serde(transparent)]
pub struct Frame(pub [[f64; 3]; 3]);

impl Frame {
    /// Return integer rows only for exact axis placements. Never snap a
    /// nearly aligned direction to an axis.
    pub fn signed(self) -> Option<[[i8; 3]; 3]> {
        let mut used = [false; 3];
        let mut rows = [[0; 3]; 3];
        for (src, row) in self.0.into_iter().zip(&mut rows) {
            let j = src.iter().position(|&v| v != 0.)?;
            if used[j] || src[j].abs() != 1. || src[j + 1..].iter().any(|&v| v != 0.) {
                return None;
            }
            used[j] = true;
            row[j] = src[j] as i8;
        }
        Some(rows)
    }

    /// Apply just the direction matrix, omitting the placement origin.
    pub fn apply(self, [x, y, z]: [f64; 3]) -> [f64; 3] {
        self.0.map(|[a, b, c]| a * x + b * y + c * z)
    }

    pub fn transposed(self) -> Self {
        Self(std::array::from_fn(|j| self.0.map(|r| r[j])))
    }

    /// World direction and travel for one metre along a local unit axis.
    pub fn axis_travel(self, local: [f64; 3]) -> ([f64; 3], f64) {
        let world = self.apply(local);
        let length = world[0].hypot(world[1]).hypot(world[2]);
        if (length - 1.).abs() <= 128. * f64::EPSILON || length == 0. {
            (world, 1.)
        } else {
            (world.map(|v| v / length), length)
        }
    }

    /// Invert an orthogonal basis, including non-uniform placement scale.
    /// Keep historical rigid transforms bit-for-bit within unit roundoff.
    pub fn inverse_axes(self) -> Self {
        let mut inverse = self.transposed();
        for axis in &mut inverse.0 {
            let norm = axis.iter().map(|v| v * v).sum::<f64>();
            if (norm - 1.).abs() > 128. * f64::EPSILON {
                *axis = axis.map(|v| v / norm);
            }
        }
        inverse
    }

    // A cache key must distinguish nearby directions and agree on ±0.
    fn bits(&self) -> [[u64; 3]; 3] {
        self.0
            .map(|r| r.map(|v| if v == 0. { 0 } else { v.to_bits() }))
    }
}

impl PartialEq for Frame {
    fn eq(&self, other: &Self) -> bool {
        self.bits() == other.bits()
    }
}
impl Eq for Frame {}
impl Hash for Frame {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.bits().hash(state)
    }
}

impl From<[[i8; 3]; 3]> for Frame {
    fn from(rows: [[i8; 3]; 3]) -> Self {
        Self(rows.map(|row| row.map(f64::from)))
    }
}

impl Serialize for Frame {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self.signed() {
            Some(rows) => rows.serialize(serializer),
            None => self.0.serialize(serializer),
        }
    }
}
