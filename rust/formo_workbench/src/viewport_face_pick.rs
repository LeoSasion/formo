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
        let inverse = ray.direction.recip();
        match self {
            Self::Blocks(blocks) => triangles
                .chunks(PICK_BLOCK)
                .enumerate()
                .filter(|(i, _)| {
                    blocks
                        .get(*i)
                        .is_none_or(|bounds| bounds.intersects_ray(ray, inverse))
                })
                .flat_map(|(_, chunk)| chunk)
                .filter_map(|triangle| {
                    ray.triangle(triangle.points.map(Vec3::from_array))
                        .map(|distance| (distance, triangle))
                })
                .min_by(|a, b| a.0.total_cmp(&b.0)),
            Self::Hierarchy(hierarchy) => hierarchy.first_hit(triangles, ray, inverse),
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

    fn first_hit<'a>(
        &self,
        triangles: &'a [Triangle],
        ray: Ray,
        inverse: Vec3,
    ) -> Option<(f32, &'a Triangle)> {
        let mut best = None;
        self.visit(self.levels.len() - 1, 0, triangles, ray, inverse, &mut best);
        best
    }

    fn visit<'a>(
        &self,
        level: usize,
        node: usize,
        triangles: &'a [Triangle],
        ray: Ray,
        inverse: Vec3,
        best: &mut Option<(f32, &'a Triangle)>,
    ) {
        if !self.levels[level][node].intersects_ray(ray, inverse) {
            return;
        }
        if level == 0 {
            let start = node * PICK_BLOCK;
            let end = (start + PICK_BLOCK).min(triangles.len());
            for triangle in &triangles[start..end] {
                if let Some(distance) = ray.triangle(triangle.points.map(Vec3::from_array))
                    && best.is_none_or(|(prior, _)| distance.total_cmp(&prior).is_lt())
                {
                    // Children and triangles are visited in original wire
                    // order. Keep the first primitive at an equal distance.
                    *best = Some((distance, triangle));
                }
            }
        } else {
            let first = node * FANOUT;
            let end = (first + FANOUT).min(self.levels[level - 1].len());
            for child in first..end {
                self.visit(level - 1, child, triangles, ray, inverse, best);
            }
        }
    }
}

#[cfg(test)]
#[path = "viewport_face_pick_perf.rs"]
mod tests;
