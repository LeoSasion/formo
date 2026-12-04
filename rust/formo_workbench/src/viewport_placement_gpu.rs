//! Confirmed component placements relative to this pane's last geometry upload.
use super::*;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable, PartialEq)]
pub(super) struct Pose {
    pub id: u32,
    _padding: [u32; 3],
    matrix: [[f32; 4]; 4],
    normal: [[f32; 4]; 4],
}

pub(super) struct Placements {
    pub buffer: wgpu::Buffer,
    poses: Vec<Pose>,
    pub version: u64,
}

impl Placements {
    pub fn new(empty_storage: &wgpu::Buffer) -> Self {
        Self {
            buffer: empty_storage.clone(),
            poses: Vec::new(),
            version: 0,
        }
    }

    fn allocate(device: &wgpu::Device, count: usize) -> wgpu::Buffer {
        device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("FORMO confirmed component placements"),
            size: (std::mem::size_of::<Pose>() * count) as u64,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        })
    }

    pub fn count(&self) -> u32 {
        self.poses.len() as u32
    }

    pub fn matrix(&self, id: f32) -> Option<Mat4> {
        let index = self
            .poses
            .binary_search_by_key(&(id as u32), |pose| pose.id)
            .ok()?;
        Some(Mat4::from_cols_array_2d(&self.poses[index].matrix))
    }

    pub fn update(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        base: &Geometry,
        current: &Geometry,
        empty_storage: &wgpu::Buffer,
    ) -> bool {
        let mut poses = Vec::new();
        if !std::ptr::eq(base, current) {
            for (name, matrix) in &current.instance_placements {
                let Some(start) = base.instance_placements.get(name) else {
                    continue;
                };
                if matrix == start {
                    continue;
                }
                let Some(&id) = base.ids.get(name) else {
                    continue;
                };
                let delta = *matrix * start.inverse();
                let mut normal = delta.inverse().transpose().to_cols_array_2d();
                normal[3][3] = delta.determinant().signum();
                poses.push(Pose {
                    id: id as u32,
                    _padding: [0; 3],
                    matrix: delta.to_cols_array_2d(),
                    normal,
                });
            }
            poses.sort_unstable_by_key(|p| p.id);
        }
        let stride = std::mem::size_of::<Pose>();
        let rebound = self.poses.is_empty() != poses.is_empty()
            || self.buffer.size() < (poses.len() * stride) as u64;
        if rebound {
            self.buffer = if poses.is_empty() {
                empty_storage.clone()
            } else {
                Self::allocate(device, poses.len().next_power_of_two())
            };
        }
        for (i, pose) in poses.iter().enumerate() {
            if rebound || self.poses.get(i) != Some(pose) {
                queue.write_buffer(&self.buffer, (i * stride) as u64, bytemuck::bytes_of(pose));
                #[cfg(all(test, not(target_arch = "wasm32")))]
                super::viewport_perf::PLACEMENT_BYTES
                    .fetch_add(stride as u64, std::sync::atomic::Ordering::Relaxed);
            }
        }
        if self.poses != poses {
            self.version += 1;
        }
        self.poses = poses;
        rebound
    }
}
