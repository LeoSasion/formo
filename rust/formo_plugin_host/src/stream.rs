// SPDX-License-Identifier: GPL-3.0-or-later
//! Offline continuous viewport session. The workbench supplies the only
//! authoritative frame. There is no renderer or transport in this module.
use crate::presentation::{ActiveView, ImageLease, PresentedImage, Reason, ViewPresentation};
use formo_api::viewport::{
    PixelFormat, Projection, RequestId, SceneVersions, ViewSnapshot, ViewState,
};
pub use formo_plugin_api::stream::{
    Capabilities, Exchange, FramePlan, Quality, ScenePart, SceneSync, StreamFrame, VERSION,
};
use std::sync::{
    atomic::{AtomicBool, AtomicU64, Ordering},
    Arc, Weak,
};

/// The host must obtain these values from current grants and the drawn
/// viewport, never by deserializing a guest message.
pub struct Current<'a> {
    pub view: &'a ViewState,
    pub producer: &'a str,
    pub variant: u64,
    /// Host-owned generation of the scoped scene and presentation grant.
    /// Rotate on permission changes, including a narrower read scope.
    pub grant: u64,
    pub read_scene: bool,
    pub present: bool,
    pub max_dimension: u32,
    /// Aggregate limit for the displayed and incoming lease.
    pub max_bytes: u64,
    pub quality: Quality,
}

/// Authority for one complete revision interval, including indirect effects.
/// No proof, unknown dependencies or journal gaps require a scoped snapshot.
pub struct VerifiedChanges<'a> {
    pub grant: u64,
    pub from: &'a str,
    pub to: &'a str,
    pub affected: &'a [ScenePart],
}

struct Baseline {
    revision: String,
    versions: SceneVersions,
}
impl Baseline {
    fn changes(
        &self,
        view: &ViewState,
        proof: Option<&VerifiedChanges<'_>>,
        deltas: bool,
    ) -> SceneSync {
        let mut affected = Vec::new();
        let same_revision = self.revision == view.key.revision;
        if same_revision && self.versions == view.scene {
            return SceneSync::Reuse;
        }
        if !deltas {
            return SceneSync::Snapshot;
        }
        if !same_revision {
            let Some(proof) = proof.filter(|p| {
                p.from == self.revision && p.to == view.key.revision && p.affected.len() <= 10
            }) else {
                return SceneSync::Snapshot;
            };
            for &part in proof.affected {
                if !affected.contains(&part) {
                    affected.push(part);
                }
            }
        }
        let (a, b) = (self.versions, view.scene);
        for (changed, part) in [
            (a.visibility != b.visibility, ScenePart::Visibility),
            (a.section != b.section, ScenePart::Section),
            (a.environment != b.environment, ScenePart::Environment),
            (a.sunlight != b.sunlight, ScenePart::Sunlight),
            (a.appearance != b.appearance, ScenePart::Appearance),
        ] {
            if changed && !affected.contains(&part) {
                affected.push(part);
            }
        }
        SceneSync::Delta {
            from_revision: self.revision.clone(),
            previous: self.versions,
            affected,
        }
    }
}

/// Exercised host interfaces only. No backend is implied by this declaration.
pub fn offline_capabilities(max_dimension: u32, max_bytes: u64) -> Capabilities {
    Capabilities {
        version: VERSION,
        projections: vec![
            Projection::Perspective,
            Projection::Orthographic,
            Projection::TwoPoint,
        ],
        formats: vec![
            PixelFormat::Rgb8,
            PixelFormat::Rgba8,
            PixelFormat::Rgba16Float,
        ],
        exchange: vec![Exchange::Handle],
        max_dimension,
        max_bytes,
        adaptive: true,
        scene_deltas: true,
    }
}

fn unique<T: PartialEq>(values: &[T], limit: usize) -> bool {
    (1..=limit).contains(&values.len())
        && values
            .iter()
            .enumerate()
            .all(|(i, v)| !values[..i].contains(v))
}

fn next_id() -> Result<u64, Reason> {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    NEXT.try_update(Ordering::Relaxed, Ordering::Relaxed, |id| id.checked_add(1))
        .map_err(|_| Reason::Closed)
}

/// Held by the host-side worker until the last delivery. Dropping the
/// ticket releases its slot. Only the immutable plan goes to the plugin.
pub struct FrameTask {
    plan: FramePlan,
    stop: Arc<AtomicBool>,
}
impl FrameTask {
    pub fn plan(&self) -> &FramePlan {
        &self.plan
    }
    pub fn cancelled(&self) -> bool {
        self.stop.load(Ordering::Acquire)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    Active,
    Paused,
    Closed,
}

struct Binding<T> {
    request: RequestId,
    presentation: ViewPresentation<T>,
    complete: bool,
}

/// At most one live ticket, one latest desired view and one presented image.
/// A slow cancelled producer cannot grow a queue or block input processing.
pub struct ViewStream<T> {
    id: u64,
    producer: String,
    variant: u64,
    grant: u64,
    caps: Capabilities,
    view: ViewState,
    quality: Quality,
    last_sequence: u64,
    baseline: Option<Baseline>,
    binding: Option<Binding<T>>,
    worker: Weak<AtomicBool>,
    status: Status,
}

impl<T> ViewStream<T> {
    pub fn begin(offer: &Capabilities, active: &Current<'_>) -> Result<Self, Reason> {
        if offer.version != VERSION
            || !unique(&offer.exchange, 4)
            || !offer.exchange.contains(&Exchange::Handle)
            || !unique(&offer.formats, 3)
            || !unique(&offer.projections, 3)
            || offer.max_dimension == 0
            || offer.max_bytes == 0
        {
            return Err(Reason::Unsupported);
        }
        if !formo_api::valid_plugin_name(active.producer) {
            return Err(Reason::InvalidSnapshot);
        }
        let mut caps = offer.clone();
        caps.exchange = vec![Exchange::Handle];
        caps.max_bytes = caps.max_bytes.min(active.max_bytes);
        caps.max_dimension = caps.max_dimension.min(active.max_dimension);
        let mut stream = Self {
            id: next_id()?,
            producer: active.producer.into(),
            variant: active.variant,
            grant: active.grant,
            caps,
            view: active.view.clone(),
            quality: active.quality,
            last_sequence: 0,
            baseline: None,
            binding: None,
            worker: Weak::new(),
            status: Status::Active,
        };
        stream.sync(active)?;
        Ok(stream)
    }

    pub fn id(&self) -> u64 {
        self.id
    }
    pub fn status(&self) -> Status {
        self.status
    }
    pub fn capabilities(&self) -> &Capabilities {
        &self.caps
    }

    fn retire(&mut self) {
        if let Some(stop) = self.worker.upgrade() {
            stop.store(true, Ordering::Release);
        }
        self.binding = None;
    }
    pub fn pause(&mut self) {
        if self.status == Status::Active {
            self.retire();
            self.baseline = None;
            self.status = Status::Paused;
        }
    }
    pub fn resume(&mut self, active: &Current<'_>) -> Result<(), Reason> {
        self.sync(active)?;
        if self.status == Status::Paused {
            self.status = Status::Active;
        }
        Ok(())
    }
    pub fn close(&mut self) {
        self.retire();
        self.baseline = None;
        self.status = Status::Closed;
    }
    /// Drop previously acknowledged scene state on cache eviction or a gap.
    pub fn invalidate_scene(&mut self) {
        self.retire();
        self.baseline = None;
    }

    fn validate(&self, active: &Current<'_>) -> Result<(), Reason> {
        if self.status == Status::Closed {
            return Err(Reason::Closed);
        }
        if !active.read_scene || !active.present || active.grant == 0 || self.grant != active.grant
        {
            return Err(Reason::Permission);
        }
        let prev = &self.view.key;
        let key = &active.view.key;
        if key.session != prev.session
            || key.document != prev.document
            || key.viewport != prev.viewport
            || active.producer != self.producer
            || active.variant != self.variant
        {
            return Err(Reason::Stale);
        }
        if !key.valid()
            || !active.view.camera.valid()
            || key.view_version < prev.view_version
            || (key.view_version == prev.view_version && active.view.camera != self.view.camera)
        {
            return Err(Reason::InvalidSnapshot);
        }
        if !self.caps.projections.contains(&active.view.camera.kind) {
            return Err(Reason::Unsupported);
        }
        if active.max_dimension == 0 || active.max_bytes == 0 {
            return Err(Reason::Resource);
        }
        Ok(())
    }

    /// Call for every drawn viewport, including while a producer is busy.
    /// View changes immediately retire pixels, without waiting for a worker.
    pub fn sync(&mut self, active: &Current<'_>) -> Result<(), Reason> {
        if let Err(reason) = self.validate(active) {
            self.close();
            return Err(reason);
        }
        let quality = if self.caps.adaptive {
            active.quality
        } else {
            Quality::Progressive
        };
        if &self.view != active.view || self.quality != quality {
            self.retire();
            if self.view.key.view_version != active.view.key.view_version {
                self.last_sequence = 0;
            }
            self.view = active.view.clone();
            self.quality = quality;
        } else if let Some(binding) = self.binding.as_mut() {
            if !binding.complete && self.worker.upgrade().is_none() {
                // A worker exited without finishing. Do not silently restart
                // a crashed producer on every UI frame.
                self.pause();
                return Err(Reason::Interrupted);
            }
            let gate = gate(active, &binding.request, &self.caps);
            if let Err(reason) = binding.presentation.visible(&gate) {
                self.close();
                return Err(reason);
            }
        }
        Ok(())
    }

    /// Drain the latest pending view. There is never a FIFO of past cameras.
    /// Keep the returned ticket alive during the last delivery.
    pub fn take_latest(
        &mut self,
        active: &Current<'_>,
        proof: Option<&VerifiedChanges<'_>>,
    ) -> Result<Option<FrameTask>, Reason> {
        self.sync(active)?;
        if self.status == Status::Paused
            || self.binding.is_some()
            || self.worker.upgrade().is_some()
        {
            return Ok(None);
        }
        let request = RequestId {
            snapshot: next_id()?,
            request: next_id()?,
            producer: self.producer.clone(),
            variant: self.variant,
        };
        let snapshot = ViewSnapshot {
            version: formo_api::viewport::VERSION,
            id: request.clone(),
            view: self.view.clone(),
        };
        let presentation =
            ViewPresentation::begin(snapshot.clone(), &gate(active, &request, &self.caps))?;
        let scene = self.baseline.as_ref().map_or(SceneSync::Snapshot, |old| {
            old.changes(
                active.view,
                proof.filter(|p| p.grant == self.grant),
                self.caps.scene_deltas,
            )
        });
        let plan = FramePlan {
            version: VERSION,
            stream: self.id,
            snapshot,
            quality: self.quality,
            first_sequence: self.last_sequence.checked_add(1).ok_or(Reason::Sequence)?,
            scene,
        };
        let stop = Arc::new(AtomicBool::new(false));
        self.worker = Arc::downgrade(&stop);
        self.binding = Some(Binding {
            request,
            presentation,
            complete: false,
        });
        Ok(Some(FrameTask { plan, stop }))
    }

    /// Verify current grants, stream, exact request, ordering and mapping.
    /// Only a successful first delivery acknowledges a synchronized scene.
    pub fn receive(
        &mut self,
        active: &Current<'_>,
        frame: StreamFrame,
        lease: ImageLease<T>,
    ) -> Result<(), Reason> {
        self.sync(active)?;
        if self.status != Status::Active || frame.version != VERSION || frame.stream != self.id {
            return Err(Reason::Stale);
        }
        let binding = self.binding.as_mut().ok_or(Reason::Stale)?;
        let gate = gate(active, &binding.request, &self.caps);
        let sequence = frame.image.sequence;
        let complete = frame.image.complete;
        binding.presentation.admit(
            &gate,
            frame.image,
            lease,
            Some((&self.caps, self.last_sequence)),
        )?;
        self.last_sequence = sequence;
        binding.complete = complete;
        self.baseline = Some(Baseline {
            revision: self.view.key.revision.clone(),
            versions: self.view.scene,
        });
        Ok(())
    }

    /// None means display the ordinary editable model for this pane.
    pub fn visible(&mut self, active: &Current<'_>) -> Result<Option<&PresentedImage<T>>, Reason> {
        self.sync(active)?;
        let Some(binding) = self.binding.as_mut() else {
            return Ok(None);
        };
        binding
            .presentation
            .visible(&gate(active, &binding.request, &self.caps))
    }
}

impl<T> Drop for ViewStream<T> {
    fn drop(&mut self) {
        self.close()
    }
}

fn gate<'a>(active: &Current<'a>, request: &'a RequestId, caps: &Capabilities) -> ActiveView<'a> {
    ActiveView {
        view: active.view,
        request,
        capture: false,
        present: active.present,
        max_dimension: active.max_dimension.min(caps.max_dimension),
        max_bytes: active.max_bytes.min(caps.max_bytes),
    }
}
