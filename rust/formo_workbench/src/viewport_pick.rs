use super::*;

// Preserve wire order and hit-test tie breaks while skipping contiguous
// ranges of primitives that cannot reach the cursor.
pub(super) const PICK_BLOCK: usize = 32;
pub(super) fn pick_blocks<T, const N: usize>(
    items: &[T],
    points: impl Fn(&T) -> [[f32; 3]; N],
) -> Vec<Bounds> {
    if items.len() <= PICK_BLOCK {
        return Vec::new();
    }
    items
        .chunks(PICK_BLOCK)
        .map(|block| {
            edit::bounds_of(block.iter().flat_map(&points).map(Vec3::from_array))
                .unwrap_or_default()
        })
        .collect()
}

impl CursorProjection {
    pub(super) fn pick_planes(self) -> [Vec4; 4] {
        // Normalized device coordinates increase upwards on the screen.
        let offset = self.pointer - self.rect.center();
        let x = 2.0 * offset.x / self.rect.width();
        let y = -2.0 * offset.y / self.rect.height();
        let radius = ENDPOINT_PICK_RADIUS.max(EDGE_PICK_RADIUS) + 1.0;
        let dx = 2.0 * radius / self.rect.width();
        let dy = 2.0 * radius / self.rect.height();
        let world = self.frame.transform.transpose();
        [
            Vec4::new(1., 0., 0., dx - x),
            Vec4::new(-1., 0., 0., dx + x),
            Vec4::new(0., 1., 0., dy - y),
            Vec4::new(0., -1., 0., dy + y),
        ]
        .map(|plane| world * plane)
    }
}

impl Bounds {
    pub(super) fn intersects_ray(self, ray: Ray, inverse: Vec3) -> bool {
        let padding = 8.0
            * f32::EPSILON
            * (self.min.abs().max(self.max.abs()) + ray.origin.abs() + Vec3::ONE);
        let min = self.min - padding;
        let max = self.max + padding;
        let parallel = ray.direction.cmpeq(Vec3::ZERO);
        if (parallel & (ray.origin.cmplt(min) | ray.origin.cmpgt(max))).any() {
            return false;
        }
        let a = (min - ray.origin) * inverse;
        let b = (max - ray.origin) * inverse;
        let near = Vec3::select(parallel, Vec3::splat(f32::NEG_INFINITY), a.min(b));
        let far = Vec3::select(parallel, Vec3::splat(f32::INFINITY), a.max(b));
        near.max_element().max(0.) <= far.min_element().min(ray.limit)
    }

    pub(super) fn reaches_cursor(self, planes: &[Vec4; 4]) -> bool {
        planes.iter().all(|plane| {
            let normal = plane.truncate();
            let far = Vec3::select(normal.cmpge(Vec3::ZERO), self.max, self.min);
            let error = 8.0 * f32::EPSILON * (normal.abs().dot(far.abs()) + plane.w.abs() + 1.0);
            normal.dot(far) + plane.w >= -error
        })
    }
}
