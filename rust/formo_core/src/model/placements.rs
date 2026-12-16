// SPDX-License-Identifier: GPL-3.0-or-later
//! Placement inputs stay compact until the common creation step needs an origin.
use super::{fail, geometry::Point, Creation, Result};
use formo_api::{Failure, PlacementGrid, MAX_CREATED};

pub(super) enum Positions {
    Explicit(Vec<Point>),
    Grid {
        grid: PlacementGrid,
        strides: [usize; 3],
        count: usize,
    },
}

impl Positions {
    pub fn new(origins: Option<Vec<Point>>, grid: Option<PlacementGrid>) -> Result<Self> {
        let grid = match (origins, grid) {
            (Some(rows), None) => return Ok(Self::Explicit(rows)),
            (None, Some(grid)) => grid,
            _ => return fail("placement", "Supply either origins or a grid."),
        };
        let mut strides = [1; 3];
        let mut count = 1_usize;
        for (axis, stride) in strides.iter_mut().enumerate() {
            let n = grid.counts[axis] as usize;
            if n == 0 || (n > 1 && grid.spacing[axis] == 0.) {
                return fail(
                    "grid",
                    "Use positive counts and nonzero spacing along each repeated axis.",
                );
            }
            *stride = count;
            count = count
                .checked_mul(n)
                .filter(|&size| size <= MAX_CREATED)
                .ok_or_else(|| Failure::new("limit", "Create at most 8192 groups per batch."))?;
        }
        Ok(Self::Grid {
            grid,
            strides,
            count,
        })
    }

    pub fn len(&self) -> usize {
        match self {
            Self::Explicit(rows) => rows.len(),
            Self::Grid { count, .. } => *count,
        }
    }

    pub fn origin(&self, i: usize) -> Point {
        match self {
            Self::Explicit(rows) => rows[i],
            Self::Grid { grid, strides, .. } => std::array::from_fn(|axis| {
                let index = i / strides[axis] % grid.counts[axis] as usize;
                grid.origin[axis] + index as f64 * grid.spacing[axis]
            }),
        }
    }

    /// A grid promises distinct neighbours. Check the actual stored
    /// coordinates, including at large world offsets. Explicit placements
    /// may coincide deliberately.
    pub fn check_spacing(&self, series: &[Creation], parent: Point) -> Result<()> {
        if let Self::Grid { grid, strides, .. } = self {
            let i = series.len() - 1;
            let at = |j: usize| series[j].object.translation.expect("placed instance");
            let current = at(i);
            for (axis, &stride) in strides.iter().enumerate() {
                if !(i / stride).is_multiple_of(grid.counts[axis] as usize)
                    && (current[axis] + parent[axis]) as f32
                        == (at(i - stride)[axis] + parent[axis]) as f32
                {
                    return fail(
                        "precision",
                        "Neighbouring placements coincide at model precision.",
                    );
                }
            }
        }
        Ok(())
    }
}
