//! Hierarchical face-picking bounds in the original world-triangle order.

use super::{
    Bounds, Ray, Triangle, Vec3,
    picking::{PICK_BLOCK, pick_blocks},
};

// The first level bounds sixteen of the existing 32-triangle blocks. Every
// later level combines the same number of contiguous children. None of the
// bounds change primitive order or require another pass over triangles.
const FANOUT: usize = 16;
const MIN_HIERARCHY_BLOCKS: usize = 4 * FANOUT;

pub(super) enum FacePickIndex {
    Blocks(Vec<Bounds>),
    Hierarchy(FaceHierarchy),
}

impl FacePickIndex {
    pub(super) fn new(triangles: &[Triangle]) -> Self {
        let blocks = pick_blocks(triangles, |t| t.points);
        if blocks.len() < MIN_HIERARCHY_BLOCKS {
            return Self::Blocks(blocks);
        }
        let hierarchy = FaceHierarchy::new(blocks);
        if hierarchy.overlapping_parents() {
            Self::Blocks(hierarchy.levels.into_iter().next().unwrap())
        } else {
            Self::Hierarchy(hierarchy)
        }
    }

    pub(super) fn first_hit<'a>(
        &self,
        triangles: &'a [Triangle],
        ray: Ray,
    ) -> Option<(f32, &'a Triangle)> {
        self.first_hit_by(
            triangles,
            ray,
            |t, points| ray.face_distance(t, points, 0.),
            |_| false,
            |_, _| None,
        )
    }

    pub(super) fn first_hit_by<'a>(
        &self,
        triangles: &'a [Triangle],
        ray: Ray,
        intersect: impl Fn(&Triangle, [Vec3; 3]) -> Option<f32>,
        editable: impl Fn(&str) -> bool,
        scope_tie: impl Fn(&Triangle, &Triangle) -> Option<bool>,
    ) -> Option<(f32, &'a Triangle)> {
        let inverse = ray.direction.recip();
        let reaches = |bounds: &Bounds| bounds.intersects_ray(ray, inverse);
        let mut best = None;
        let consider = |triangle: &'a Triangle| {
            let Some(distance) = intersect(triangle, triangle.points.map(Vec3::from_array)) else {
                return;
            };
            if best.is_none_or(|(prior, other): (f32, &Triangle)| {
                // Intersections with differently triangulated copies of a plane
                // can differ by a few ulps. Break only coplanar ties, keeping
                // the true ray distance for snapping and all nearer occluders.
                if (distance - prior).abs() <= 1e-5
                    && let Some(prefer) = scope_tie(triangle, other)
                {
                    return prefer;
                }
                if (distance - prior).abs() <= 1e-5
                    && let (Some(a), Some(b)) = (triangle.object.as_deref(), other.object.as_deref())
                    && a != b
                {
                    let prefer = editable(a);
                    if prefer != editable(b) && coplanar(triangle, other) {
                        return prefer;
                    }
                }
                distance.total_cmp(&prior).is_lt()
            }) {
                best = Some((distance, triangle));
            }
        };
        self.visit(triangles, reaches, consider);
        best
    }

    /// Traverse the same ordered blocks for both ray and edge queries.
    pub(super) fn visit<'a>(
        &self,
        triangles: &'a [Triangle],
        reaches: impl Fn(&Bounds) -> bool,
        mut consider: impl FnMut(&'a Triangle),
    ) {
        match self {
            Self::Blocks(blocks) => triangles
                .chunks(PICK_BLOCK)
                .enumerate()
                .filter(|(i, _)| blocks.get(*i).is_none_or(&reaches))
                .flat_map(|(_, chunk)| chunk)
                .for_each(consider),
            Self::Hierarchy(hierarchy) => {
                hierarchy.visit(hierarchy.levels.len() - 1, 0, triangles, &reaches, &mut consider);
            }
        }
    }

    #[cfg(test)]
    pub(super) fn allocation_bytes(&self) -> usize {
        match self {
            Self::Blocks(blocks) => blocks.capacity() * std::mem::size_of::<Bounds>(),
            Self::Hierarchy(hierarchy) => {
                hierarchy.levels.capacity() * std::mem::size_of::<Vec<Bounds>>()
                    + hierarchy
                        .levels
                        .iter()
                        .map(|level| level.capacity() * std::mem::size_of::<Bounds>())
                        .sum::<usize>()
            }
        }
    }
}

fn coplanar(a: &Triangle, b: &Triangle) -> bool {
    let [p, q, r] = a.points.map(Vec3::from_array);
    let normal = (q - p).cross(r - p).normalize_or_zero();
    b.points.iter().all(|&v| normal.dot(Vec3::from_array(v) - p).abs() <= 1e-6)
}

pub(super) struct FaceHierarchy {
    // Level zero contains the ordinary face block bounds.
    levels: Vec<Vec<Bounds>>,
}

impl FaceHierarchy {
    fn new(blocks: Vec<Bounds>) -> Self {
        let mut levels = vec![blocks];
        while levels.last().unwrap().len() > 1 {
            let parents = levels
                .last()
                .unwrap()
                .chunks(FANOUT)
                .map(|children| {
                    children[1..].iter().fold(children[0], |acc, child| Bounds {
                        min: acc.min.min(child.min),
                        max: acc.max.max(child.max),
                    })
                })
                .collect();
            levels.push(parents);
        }
        Self { levels }
    }

    fn overlapping_parents(&self) -> bool {
        // Wide parents on every model axis cover the same rays. A small
        // deterministic sample keeps the flat scan for that ordering.
        const SAMPLE_COUNT: usize = 16;
        const WIDE_FRACTION: f32 = 0.8;
        let root = self.levels.last().unwrap()[0];
        let threshold = (root.max - root.min) * WIDE_FRACTION;
        let parents = &self.levels[1];
        let count = parents.len().min(SAMPLE_COUNT);
        let wide = (0..count)
            .map(|i| &parents[i * parents.len() / count])
            .filter(|item| (item.max - item.min).cmpge(threshold).all())
            .count();
        wide * 4 >= count * 3
    }

    fn visit<'a>(
        &self,
        level: usize,
        node: usize,
        triangles: &'a [Triangle],
        reaches: &impl Fn(&Bounds) -> bool,
        consider: &mut impl FnMut(&'a Triangle),
    ) {
        if !reaches(&self.levels[level][node]) {
            return;
        }
        if level == 0 {
            let start = node * PICK_BLOCK;
            let end = (start + PICK_BLOCK).min(triangles.len());
            for triangle in &triangles[start..end] {
                consider(triangle);
            }
        } else {
            let first = node * FANOUT;
            let end = (first + FANOUT).min(self.levels[level - 1].len());
            for child in first..end {
                self.visit(level - 1, child, triangles, reaches, consider);
            }
        }
    }
}

#[cfg(test)]
#[path = "viewport_face_pick_perf.rs"]
mod tests;
