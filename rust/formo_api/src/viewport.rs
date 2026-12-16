// SPDX-License-Identifier: GPL-3.0-or-later
//! Versioned display data. No image bytes, local paths, GPU objects, URLs,
//! credentials or grants travel with a snapshot or a result.
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

pub const VERSION: u32 = 1;

/// Origin at top left, x right, y down. Lower edges inclusive, upper exclusive.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Rect {
    pub origin: [f64; 2],
    pub size: [f64; 2],
}

impl Rect {
    pub const UNIT: Self = Self {
        origin: [0., 0.],
        size: [1., 1.],
    };

    pub fn valid(self) -> bool {
        (0..2).all(|i| {
            self.origin[i].is_finite()
                && (self.origin[i] + self.size[i]).is_finite()
                && self.origin[i] + self.size[i] > self.origin[i]
        })
    }

    pub fn contains(self, point: [f64; 2]) -> bool {
        (0..2).all(|i| point[i] >= self.origin[i] && point[i] < self.origin[i] + self.size[i])
    }

    pub fn encloses(self, other: Self) -> bool {
        self.valid()
            && other.valid()
            && (0..2).all(|i| {
                other.origin[i] >= self.origin[i]
                    && other.origin[i] + other.size[i] <= self.origin[i] + self.size[i]
            })
    }

    pub fn intersection(self, other: Self) -> Option<Self> {
        if !self.valid() || !other.valid() {
            return None;
        }
        let origin = std::array::from_fn(|i| self.origin[i].max(other.origin[i]));
        let size = std::array::from_fn(|i| {
            (self.origin[i] + self.size[i]).min(other.origin[i] + other.size[i]) - origin[i]
        });
        let rect = Self { origin, size };
        rect.valid().then_some(rect)
    }

    pub fn at(self, normalized: [f64; 2]) -> [f64; 2] {
        std::array::from_fn(|i| self.origin[i] + normalized[i] * self.size[i])
    }

    pub fn uv(self, point: [f64; 2]) -> [f64; 2] {
        std::array::from_fn(|i| (point[i] - self.origin[i]) / self.size[i])
    }
}

/// Actual logical rectangles from a presented frame. The projection can
/// extend beyond the pane when matching a photograph.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Layout {
    pub window_origin: [f64; 2],
    pub pixels_per_point: f64,
    pub pane: Rect,
    pub projection: Rect,
    pub frame: Rect,
    pub clip: Rect,
}

impl Layout {
    pub fn physical(self, logical: [f64; 2]) -> [f64; 2] {
        std::array::from_fn(|i| (logical[i] - self.window_origin[i]) * self.pixels_per_point)
    }

    pub fn physical_rect(self, rect: Rect) -> Rect {
        Rect {
            origin: self.physical(rect.origin),
            size: rect.size.map(|d| d * self.pixels_per_point),
        }
    }

    pub fn visible(self) -> Option<Rect> {
        if !(self.pixels_per_point.is_finite()
            && self.pixels_per_point > 0.
            && self.projection.encloses(self.frame))
        {
            return None;
        }
        self.physical_rect(self.frame)
            .intersection(self.physical_rect(self.pane))?
            .intersection(self.physical_rect(self.clip))
    }

    /// Projection and clipping are separate. A marker can be projected
    /// outside the current clip, but cannot be presented there.
    pub fn project_clip(self, [x, y, z, w]: [f64; 4]) -> Option<[f64; 2]> {
        if ![x, y, z, w].into_iter().all(f64::is_finite) || w <= 0. || !(0.0..=w).contains(&z) {
            return None;
        }
        let p = self.physical(self.projection.at([(x / w + 1.) * 0.5, (1. - y / w) * 0.5]));
        p.into_iter().all(f64::is_finite).then_some(p)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Projection {
    Perspective,
    Orthographic,
    TwoPoint,
}

/// Column-major matrices, homogeneous column vectors, metres, depth [0, w].
/// The exact combined matrix is the one used by the originating host.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CameraFrame {
    pub kind: Projection,
    pub view: [f32; 16],
    pub projection: [f32; 16],
    pub world_to_clip: [f32; 16],
    pub near_m: f32,
    pub far_m: f32,
    pub fov_y_radians: f32,
    pub lens_shift: [f32; 2],
    pub pan_shift: [f32; 2],
    pub sensor_mm: Option<[f32; 2]>,
    pub layout: Layout,
}

impl CameraFrame {
    pub fn valid(&self) -> bool {
        self.layout.visible().is_some()
            && [self.near_m, self.far_m, self.fov_y_radians]
                .into_iter()
                .all(f32::is_finite)
            && self.near_m > 0.
            && self.far_m > self.near_m
            && self.fov_y_radians > 0.
            && self.fov_y_radians < std::f32::consts::PI
            && self
                .lens_shift
                .into_iter()
                .chain(self.pan_shift)
                .all(f32::is_finite)
            && self
                .sensor_mm
                .is_none_or(|v| v.iter().all(|x| x.is_finite() && *x > 0.))
            && [&self.view, &self.projection, &self.world_to_clip]
                .iter()
                .all(|m| {
                    m.iter().all(|v| v.is_finite())
                        && m.as_chunks::<4>()
                            .0
                            .iter()
                            .all(|c| c.iter().any(|v| *v != 0.))
                })
    }

    pub fn project(&self, world: [f32; 3]) -> Option<[f64; 2]> {
        let m = &self.world_to_clip;
        let clip = std::array::from_fn(|i| {
            f64::from(m[i] * world[0] + m[4 + i] * world[1] + m[8 + i] * world[2] + m[12 + i])
        });
        self.layout.project_clip(clip)
    }
}

/// Opaque identity, never a session credential or a pane index.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ViewKey {
    pub document: String,
    pub session: u64,
    pub viewport: u64,
    pub revision: String,
    pub view_version: u64,
}

impl ViewKey {
    pub fn valid(&self) -> bool {
        self.session != 0
            && self.viewport != 0
            && self.view_version != 0
            && [&self.document, &self.revision]
                .into_iter()
                .all(|s| !s.is_empty() && s.len() <= 256)
    }
}

/// Render-affecting dependencies can change independently of model history.
/// Detailed scene data requires its own read grant.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SceneVersions {
    pub visibility: u64,
    pub section: u64,
    pub environment: u64,
    pub sunlight: u64,
    pub appearance: u64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ViewState {
    pub key: ViewKey,
    pub scene: SceneVersions,
    pub camera: CameraFrame,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RequestId {
    pub snapshot: u64,
    pub request: u64,
    pub producer: String,
    pub variant: u64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ViewSnapshot {
    pub version: u32,
    pub id: RequestId,
    pub view: ViewState,
}

impl ViewSnapshot {
    pub fn valid(&self) -> bool {
        self.version == VERSION
            && self.id.snapshot != 0
            && self.id.request != 0
            && super::valid_plugin_name(&self.id.producer)
            && self.view.key.valid()
            && self.view.camera.valid()
    }
}

/// A slot may be recycled only with a new generation.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ImageHandle {
    pub slot: u64,
    pub generation: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum PixelFormat {
    Rgb8,
    Rgba8,
    Rgba16Float,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ColorSpace {
    Srgb,
    LinearSrgb,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Alpha {
    Opaque,
    Straight,
    Premultiplied,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ImageBuffer {
    pub handle: ImageHandle,
    pub dimensions: [u32; 2],
    pub stride_bytes: u64,
    pub format: PixelFormat,
    pub color_space: ColorSpace,
    pub alpha: Alpha,
}

impl ImageBuffer {
    pub fn required_bytes(&self) -> Option<u64> {
        let [w, h] = self.dimensions;
        if w == 0 || h == 0 || self.handle.slot == 0 || self.handle.generation == 0 {
            return None;
        }
        let bpp = match self.format {
            PixelFormat::Rgb8 if self.alpha == Alpha::Opaque => 3,
            PixelFormat::Rgb8 => return None,
            PixelFormat::Rgba8 => 4,
            PixelFormat::Rgba16Float
                if self.color_space == ColorSpace::LinearSrgb
                    && self.stride_bytes.is_multiple_of(2) =>
            {
                8
            }
            PixelFormat::Rgba16Float => return None,
        };
        if self.stride_bytes < u64::from(w) * bpp {
            return None;
        }
        self.stride_bytes.checked_mul(u64::from(h))
    }
}

/// Content in image pixels and its corresponding normalized source crop.
/// A partial result never implicitly fills the entire frame.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ImageRegion {
    pub origin: [u32; 2],
    pub size: [u32; 2],
    pub source: Rect,
}

impl ImageRegion {
    pub fn mapping(&self, layout: Layout, image: &ImageBuffer) -> Option<PixelMapping> {
        image.required_bytes()?;
        if !Rect::UNIT.encloses(self.source)
            || (0..2).any(|i| {
                self.size[i] == 0
                    || self.size[i] > image.dimensions[i]
                    || self.origin[i] > image.dimensions[i] - self.size[i]
            })
        {
            return None;
        }
        let frame = layout.physical_rect(layout.frame);
        let window = Rect {
            origin: frame.at(self.source.origin),
            size: std::array::from_fn(|i| frame.size[i] * self.source.size[i]),
        };
        let image = Rect {
            origin: self.origin.map(f64::from),
            size: self.size.map(f64::from),
        };
        let visible = window.intersection(layout.visible()?)?;
        let [w, h] = window.size;
        let [iw, ih] = image.size;
        // Both image dimensions must be achievable at a common scale,
        // with no more than half a source pixel of quantization per axis.
        let difference = (iw * h - ih * w).abs();
        if !difference.is_finite() || difference > 0.5 * (w + h) {
            return None;
        }
        Some(PixelMapping {
            window,
            image,
            visible,
        })
    }
}

/// Map unclipped coordinates. Check visible before display. A scissor
/// must never recenter a partial frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PixelMapping {
    pub window: Rect,
    pub image: Rect,
    pub visible: Rect,
}
impl PixelMapping {
    /// Quantize once, at the destination. Rounding an intermediate texel
    /// when upscaling can introduce more than half a display pixel of error.
    pub fn window_pixel(self, image: [f64; 2]) -> Option<[u32; 2]> {
        if !self.image.contains(image) {
            return None;
        }
        let point = self.to_window(image);
        if !self.visible.contains(point)
            || point
                .iter()
                .any(|v| *v < 0. || v.floor() > f64::from(u32::MAX))
        {
            return None;
        }
        let pixel = point.map(|v| v.floor() as u32);
        self.visible
            .contains(pixel.map(|n| f64::from(n) + 0.5))
            .then_some(pixel)
    }

    /// Maximum per-axis error, in physical window pixels, if an upstream
    /// producer has already rounded a feature to the nearest source texel.
    pub fn source_half_pixel(self) -> [f64; 2] {
        std::array::from_fn(|i| 0.5 * self.window.size[i] / self.image.size[i])
    }

    pub fn to_image(self, window: [f64; 2]) -> [f64; 2] {
        self.image.at(self.window.uv(window))
    }
    pub fn to_window(self, image: [f64; 2]) -> [f64; 2] {
        self.window.at(self.image.uv(image))
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ViewCapture {
    pub version: u32,
    pub id: RequestId,
    pub key: ViewKey,
    pub image: ImageBuffer,
    pub region: ImageRegion,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ImageResult {
    pub version: u32,
    pub id: RequestId,
    pub key: ViewKey,
    pub sequence: u64,
    pub progress: f32,
    pub complete: bool,
    pub image: ImageBuffer,
    pub region: ImageRegion,
}
