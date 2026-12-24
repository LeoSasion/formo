// SPDX-License-Identifier: GPL-3.0-or-later
//! Camera timing and interpolation for the standalone workbench and the Python adapter.
#[cfg(feature = "python")]
use crate::{cos, exp, log};
#[cfg(not(feature = "python"))]
fn cos(x: f64) -> f64 {
    x.cos()
}
#[cfg(not(feature = "python"))]
fn log(x: f64) -> f64 {
    x.ln()
}
#[cfg(not(feature = "python"))]
fn exp(x: f64) -> f64 {
    x.exp()
}

#[derive(Debug, PartialEq)]
pub enum TimelineError {
    Invalid,
    TooLong,
    NotANumber,
    Overflow,
    Domain,
    Range,
}

type Step = (i64, i64, f64);

/// Python floors a quotient reconstructed from the remainder. For example
/// 1.0 // 0.1 is nine even though 1.0 / 0.1 rounds to ten.
pub(crate) fn legs(t: f64, length: f64) -> Result<f64, TimelineError> {
    let quotient = (t - (t % length)) / length;
    if quotient.is_nan() {
        return Err(TimelineError::NotANumber);
    }
    if quotient.is_infinite() {
        return Err(TimelineError::Overflow);
    }
    let floor = quotient.floor();
    Ok(if quotient - floor > 0.5 {
        floor + 1.
    } else {
        floor
    })
}

/// A finite video starts at the first saved pose and holds its lens
/// until arrival at the next. Its last pose is requested exactly once.
pub(crate) fn frame_step(
    i: usize,
    count: usize,
    n: i64,
    transition: f64,
    pause: f64,
    fps: i64,
) -> Result<Step, TimelineError> {
    if i == count - 1 {
        return Ok((if i == 0 { 0 } else { n - 1 }, -1, 0.));
    }
    let t = i as f64 / fps as f64;
    if n == 1 || t < pause {
        return Ok((0, -1, 0.));
    }
    // The workbench visits a finite list starting at pose zero.
    // run.at() also supports unbounded live clocks and looping.
    let duration = transition.max(0.);
    let length = duration + pause;
    if length <= 0. {
        return Ok((1, -1, 0.));
    }
    let t = t - pause;
    let k = legs(t, length)?;
    if k as i64 >= n - 1 {
        return Ok((n - 1, -1, 0.));
    }
    let elapsed = t - k * length;
    if elapsed >= duration {
        return Ok((k as i64 + 1, -1, 0.));
    }
    Ok((k as i64, k as i64 + 1, elapsed))
}

// Exact scalar operations shared between camera frames.
use std::f64::consts::{PI, TAU};

pub(crate) fn camera_ease(angle: f64) -> f64 {
    0.5 - 0.5 * cos(angle)
}

pub(crate) fn camera_turn(delta: f64) -> Result<f64, TimelineError> {
    if delta.is_infinite() {
        return Err(TimelineError::Domain);
    }
    let d = delta % TAU;
    Ok(if d > PI {
        d - TAU
    } else if d <= -PI {
        d + TAU
    } else {
        d
    })
}

pub(crate) fn glide_weight(transition: f64, elapsed: f64) -> f64 {
    if transition <= 0. || elapsed >= transition {
        return 1.;
    }
    let u = elapsed / transition;
    camera_ease(PI * if u.is_nan() { 1. } else { u.clamp(0., 1.) })
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Orbit {
    pub xyz: [f64; 3],
    pub distance: f64,
    pub yaw: f64,
    pub pitch: f64,
    pub fov: f64,
    pub perspective: bool,
    pub two_point: bool,
}

impl Orbit {
    pub(crate) fn between(self, b: Self, u: f64) -> Result<Self, TimelineError> {
        let lerp = |x: f64, y: f64| x + (y - x) * u;
        let xyz = std::array::from_fn(|i| lerp(self.xyz[i], b.xyz[i]));
        let distance = |x: f64| log(x.max(1e-9));
        let zoom = exp(lerp(distance(self.distance), distance(b.distance)));
        if zoom.is_infinite() {
            return Err(TimelineError::Range);
        }
        Ok(Self {
            xyz,
            distance: zoom,
            yaw: self.yaw + camera_turn(b.yaw - self.yaw)? * u,
            pitch: lerp(self.pitch, b.pitch),
            fov: lerp(self.fov, b.fov),
            perspective: self.perspective || b.perspective,
            two_point: self.two_point && b.two_point,
        })
    }
}
/// The lens owner is the last scene reached. For a direct tab jump the
/// destination lens is used from the first nonzero sample, as in camera_frames.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Playback {
    Jump,
    Preview,
    Loop,
}

#[derive(Clone, Copy, Debug)]
pub struct Sample {
    pub owner: usize,
    pub orbit: Orbit,
}

pub fn frames(
    poses: &[Orbit],
    settings: formo_api::SceneAnimation,
    mode: Playback,
    fps: u32,
) -> Result<Vec<Sample>, TimelineError> {
    use Playback::*;
    if !settings.supported()
        || !matches!(fps, 24 | 25 | 30 | 60)
        || poses.is_empty()
        || poses.len() > 256
        || (mode == Jump && poses.len() != 2)
        || poses.iter().any(|o| !o.valid())
    {
        return Err(TimelineError::Invalid);
    }
    let transition = if settings.enabled {
        settings.transition
    } else {
        0.
    };
    let pause = if mode == Jump { 0. } else { settings.pause };
    let repeat = mode == Loop && poses.len() > 1;
    let n = poses.len() + usize::from(repeat);
    let duration =
        pause + ((n - 1) as f64) * (transition + pause) - if repeat { pause } else { 0. };
    let count = (duration * f64::from(fps)).round_ties_even() as usize + 1;
    if count > 36_000 {
        return Err(TimelineError::TooLong);
    }
    let mut out = Vec::with_capacity(count);
    for i in 0..count {
        let (owner, from, dest, t) = sample_step(
            i,
            count,
            n as i64,
            transition,
            pause,
            fps.into(),
            mode == Jump,
        )?;
        let a = poses[from % poses.len()];
        let orbit = if dest < 0 {
            a
        } else {
            let b = poses[dest as usize % poses.len()];
            let u = glide_weight(transition, t);
            if u >= 1. {
                b
            } else if u > 0. {
                a.between(b, u)?
            } else {
                a
            }
        };
        if !orbit.valid() {
            return Err(TimelineError::Invalid);
        }
        out.push(Sample {
            owner: owner % poses.len(),
            orbit,
        });
    }
    Ok(out)
}

pub(crate) fn sample_step(
    i: usize,
    count: usize,
    n: i64,
    transition: f64,
    pause: f64,
    fps: i64,
    direct: bool,
) -> Result<(usize, usize, i64, f64), TimelineError> {
    if direct {
        let t = if i + 1 < count {
            i as f64 / fps as f64
        } else {
            transition
        };
        Ok((usize::from(t != 0.), 0, 1, t))
    } else {
        let (from, to, t) = frame_step(i, count, n, transition, pause, fps)?;
        Ok((from as usize, from as usize, to, t))
    }
}

impl Orbit {
    fn valid(&self) -> bool {
        self.xyz.into_iter().all(f64::is_finite)
            && self.distance.is_finite()
            && self.distance > 0.
            && self.yaw.is_finite()
            && self.pitch.is_finite()
            && self.fov.is_finite()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use formo_api::SceneAnimation;
    #[test]
    fn camera_timeline_sample_owners_short_arc_zoom_and_loop() {
        let a = Orbit {
            xyz: [0.; 3],
            distance: 4.,
            yaw: 350f64.to_radians(),
            pitch: 0.2,
            fov: 30.,
            perspective: false,
            two_point: false,
        };
        let b = Orbit {
            xyz: [6.; 3],
            distance: 16.,
            yaw: 10f64.to_radians(),
            pitch: 0.4,
            fov: 60.,
            perspective: true,
            two_point: true,
        };
        let settings = SceneAnimation::default();
        let preview = frames(&[a, b], settings, Playback::Preview, 30).unwrap();
        assert_eq!(preview.len(), 121);
        assert_eq!(preview[30].orbit, a);
        assert_eq!(preview[89].owner, 0);
        let mid = preview[60].orbit;
        assert!((mid.yaw - TAU).abs() < 1e-10);
        assert!((mid.distance - 8.).abs() < 1e-10);
        assert!((mid.xyz[0] - 3.).abs() < 1e-10);
        assert!(mid.perspective && !mid.two_point);
        assert_eq!(preview[90].owner, 1);
        assert_eq!(preview[120].orbit, b);
        let jump = frames(&[a, b], settings, Playback::Jump, 30).unwrap();
        assert_eq!(jump.len(), 61);
        assert_eq!(jump[0].owner, 0);
        assert_eq!(jump[1].owner, 1);
        assert_eq!(jump[60].orbit, b);
        let timeline = frames(&[a, b], settings, Playback::Loop, 30).unwrap();
        assert_eq!(timeline.len(), 181);
        assert_eq!(timeline[179].owner, 1);
        assert_eq!(timeline[180].owner, 0);
        assert_eq!(timeline[180].orbit, a);
        let off = SceneAnimation {
            enabled: false,
            ..settings
        };
        let cuts = frames(&[a, b], off, Playback::Preview, 30).unwrap();
        assert_eq!(cuts[29].orbit, a);
        assert_eq!(cuts[30].orbit, b);
        assert_eq!(
            frames(&[a, b], off, Playback::Jump, 30).unwrap()[0].orbit,
            b
        );
        assert_eq!(
            frames(
                &[a, b],
                SceneAnimation { pause: 0., ..off },
                Playback::Preview,
                30
            )
            .unwrap()
            .len(),
            1
        );
        assert_eq!(
            frames(&[a; 256], settings, Playback::Loop, 60).unwrap_err(),
            TimelineError::TooLong
        );
    }

    #[test]
    fn camera_timeline_fractional_arrival_matches_legacy() {
        assert_eq!(frame_step(60, 100, 15, 0.1, 0., 60).unwrap().0, 9);
        assert_eq!(frame_step(4, 10, 3, 0., 1., 2).unwrap(), (2, -1, 0.));
        assert_eq!(frame_step(0, 1, 12, 0., 0., 30).unwrap(), (0, -1, 0.));
    }
}
