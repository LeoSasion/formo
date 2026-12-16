// SPDX-License-Identifier: GPL-3.0-or-later
//! Offline host-side contract. Does not render or grant model, file or network
//! access. Each admitted binding owns a resource lease released on drop.
use formo_api::viewport::{
    ImageBuffer, ImageRegion, ImageResult, PixelMapping, Rect, RequestId, ViewCapture, ViewKey,
    ViewSnapshot, ViewState, VERSION,
};

/// Reacquire from the host before every operation. A plugin cannot supply
/// these values. A headless caller has no active viewport.
pub struct ActiveView<'a> {
    pub view: &'a ViewState,
    pub request: &'a RequestId,
    pub capture: bool,
    pub present: bool,
    pub max_dimension: u32,
    pub max_bytes: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImageRole {
    /// Registered only by the host's clean color pass. Excludes selection,
    /// helpers, tools, UI and previous results.
    CleanColor,
    Output,
}

/// Metadata returned by the host's handle lookup, never deserialized.
pub struct ImageLease<T> {
    pub key: ViewKey,
    pub request: RequestId,
    pub role: ImageRole,
    pub image: ImageBuffer,
    pub allocation_bytes: u64,
    pub resource: T,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reason {
    InvalidSnapshot,
    Stale,
    Permission,
    Resource,
    Mapping,
    Sequence,
    Unsupported,
    Interrupted,
    Closed,
}

impl ActiveView<'_> {
    fn check(&self, snapshot: &ViewSnapshot, role: ImageRole) -> Result<(), Reason> {
        if self.view != &snapshot.view || self.request != &snapshot.id {
            return Err(Reason::Stale);
        }
        let allowed = match role {
            ImageRole::CleanColor => self.capture,
            ImageRole::Output => self.present,
        };
        if !allowed {
            return Err(Reason::Permission);
        }
        Ok(())
    }

    fn check_image<T>(
        &self,
        role: ImageRole,
        lease: &ImageLease<T>,
        image: ImageBuffer,
        region: ImageRegion,
    ) -> Result<PixelMapping, Reason> {
        if &lease.request != self.request
            || lease.key != self.view.key
            || lease.role != role
            || lease.image != image
            || image.dimensions.iter().any(|v| *v > self.max_dimension)
            || lease.allocation_bytes > self.max_bytes
            || image
                .required_bytes()
                .is_none_or(|n| n > lease.allocation_bytes)
        {
            return Err(Reason::Resource);
        }
        region
            .mapping(self.view.camera.layout, &image)
            .ok_or(Reason::Mapping)
    }

    /// The capture is a complete frame, even if the current pane clips
    /// some of it. This grant does not allow sending the pixels elsewhere.
    pub fn capture<T>(
        &self,
        snapshot: &ViewSnapshot,
        lease: &ImageLease<T>,
        region: ImageRegion,
    ) -> Result<ViewCapture, Reason> {
        if !snapshot.valid() {
            return Err(Reason::InvalidSnapshot);
        }
        self.check(snapshot, ImageRole::CleanColor)?;
        if region.source != Rect::UNIT {
            return Err(Reason::Mapping);
        }
        self.check_image(ImageRole::CleanColor, lease, lease.image, region)?;
        Ok(ViewCapture {
            version: VERSION,
            id: snapshot.id.clone(),
            key: snapshot.view.key.clone(),
            image: lease.image,
            region,
        })
    }
}

pub struct PresentedImage<T> {
    pub result: ImageResult,
    pub mapping: PixelMapping,
    pub resource: T,
    bytes: u64,
}

/// One request for one producer and variant on one exact view. Replacing
/// a request requires a new binding. A retired binding never comes back.
pub struct ViewPresentation<T> {
    snapshot: ViewSnapshot,
    current: Option<PresentedImage<T>>,
    hidden: bool,
    closed: bool,
}

impl<T> ViewPresentation<T> {
    pub fn begin(snapshot: ViewSnapshot, active: &ActiveView<'_>) -> Result<Self, Reason> {
        if !snapshot.valid() {
            return Err(Reason::InvalidSnapshot);
        }
        active.check(&snapshot, ImageRole::Output)?;
        Ok(Self {
            snapshot,
            current: None,
            hidden: false,
            closed: false,
        })
    }

    fn check(&mut self, active: &ActiveView<'_>) -> Result<(), Reason> {
        if self.closed {
            return Err(Reason::Closed);
        }
        if let Err(e) = active.check(&self.snapshot, ImageRole::Output) {
            self.close();
            return Err(e);
        }
        Ok(())
    }

    pub fn receive(
        &mut self,
        active: &ActiveView<'_>,
        result: ImageResult,
        lease: ImageLease<T>,
    ) -> Result<(), Reason> {
        self.admit(active, result, lease, None)
    }

    pub(super) fn admit(
        &mut self,
        active: &ActiveView<'_>,
        result: ImageResult,
        lease: ImageLease<T>,
        stream: Option<(&formo_plugin_api::stream::Capabilities, u64)>,
    ) -> Result<(), Reason> {
        self.check(active)?;
        if result.version != VERSION
            || result.id != self.snapshot.id
            || result.key != self.snapshot.view.key
        {
            return Err(Reason::Stale);
        }
        if result.sequence == 0
            || stream.is_some_and(|(_, previous)| {
                result.sequence <= previous || result.sequence == u64::MAX
            })
            || !(0.0..=1.0).contains(&result.progress)
            || result.complete != (result.progress == 1.)
            || self.current.as_ref().is_some_and(|i| {
                i.result.complete
                    || result.sequence <= i.result.sequence
                    || result.progress < i.result.progress
            })
        {
            return Err(Reason::Sequence);
        }
        // A rejected duplicate must not affect or consume the current lease.
        // A stream swaps distinct buffers and budgets both during the swap.
        if let Some((caps, _)) = stream {
            if !caps.formats.contains(&result.image.format) {
                return Err(Reason::Unsupported);
            }
            if self.current.as_ref().is_some_and(|held| {
                held.result.image.handle == lease.image.handle
                    || lease.allocation_bytes > active.max_bytes.saturating_sub(held.bytes)
            }) {
                return Err(Reason::Resource);
            }
        }
        let mapping = active.check_image(ImageRole::Output, &lease, result.image, result.region)?;
        self.current = Some(PresentedImage {
            result,
            mapping,
            resource: lease.resource,
            bytes: lease.allocation_bytes,
        });
        Ok(())
    }

    pub fn visible(
        &mut self,
        active: &ActiveView<'_>,
    ) -> Result<Option<&PresentedImage<T>>, Reason> {
        self.check(active)?;
        if let Some(image) = &self.current {
            if image
                .result
                .image
                .dimensions
                .iter()
                .any(|&d| d > active.max_dimension)
                || image.bytes > active.max_bytes
            {
                self.close();
                return Err(Reason::Resource);
            }
        }
        Ok(self.current.as_ref().filter(|_| !self.hidden))
    }

    pub fn hide(&mut self) {
        self.hidden = true;
    }

    pub fn restore(&mut self, active: &ActiveView<'_>) -> Result<(), Reason> {
        self.check(active)?;
        self.hidden = false;
        Ok(())
    }

    pub fn close(&mut self) {
        self.closed = true;
        self.current = None;
    }
}
