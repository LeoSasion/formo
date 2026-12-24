// SPDX-License-Identifier: GPL-3.0-or-later
//! Unit-square sections also used by the profile editor. Sharp points
//! terminate the tangent of an interpolated run.
use super::{invalid, Result};
use formo_api::{BevelOptions, BevelPreset, BevelShape};
type Control = (f64, f64, bool);
const CORNICE: &[Control] = &[
    (1.0, 0.0, false),
    (1.0, 0.125, false),
    (0.92, 0.16, true),
    (0.875, 0.25, false),
    (0.8, 0.25, false),
    (0.733, 0.433, true),
    (0.582, 0.522, true),
    (0.4, 0.6, true),
    (0.289, 0.727, true),
    (0.25, 0.925, false),
    (0.175, 0.925, false),
    (0.175, 1.0, false),
    (0.0, 1.0, false),
];
const CROWN: &[Control] = &[
    (1.0, 0.0, false),
    (1.0, 0.25, false),
    (0.75, 0.25, false),
    (0.75, 0.325, false),
    (0.925, 0.4, true),
    (0.975, 0.5, true),
    (0.94, 0.65, true),
    (0.85, 0.75, true),
    (0.75, 0.875, true),
    (0.7, 1.0, false),
    (0.0, 1.0, false),
];

fn sample(controls: &[Control], segments: usize) -> Result<Vec<[f64; 2]>> {
    let n = controls.len();
    if !(2..=64).contains(&n)
        || controls
            .iter()
            .any(|&(x, y, _)| !(0.0..=1.).contains(&x) || !(0.0..=1.).contains(&y))
        || (controls[0].0, controls[0].1) != (1., 0.)
        || (controls[n - 1].0, controls[n - 1].1) != (0., 1.)
    {
        return Err(invalid());
    }
    let lengths = controls
        .windows(2)
        .map(|w| {
            let [(x, y, a), (u, v, b)] = [w[0], w[1]];
            if a || b {
                (x - u).hypot(y - v)
            } else {
                0.
            }
        })
        .collect::<Vec<_>>();
    let total = lengths.iter().sum::<f64>();
    let count = segments.saturating_sub(lengths.iter().filter(|&&x| x == 0.).count());
    let mut points = vec![[1., 0.]];
    let p = |i: usize| [controls[i].0, controls[i].1];
    for (i, &length) in lengths.iter().enumerate() {
        let k = if length == 0. {
            1
        } else {
            ((count as f64 * length / total).round_ties_even() as usize).max(1)
        };
        let a = p(if controls[i].2 {
            i.saturating_sub(1)
        } else {
            i
        });
        let b = p(i);
        let c = p(i + 1);
        let d = p(if controls[i + 1].2 {
            (i + 2).min(n - 1)
        } else {
            i + 1
        });
        for j in 1..k {
            let t = j as f64 / k as f64;
            points.push(std::array::from_fn(|s| {
                let [a, b, c, d] = [a[s], b[s], c[s], d[s]];
                b + 0.5
                    * t
                    * (c - a + t * (2. * a - 5. * b + 4. * c - d + t * (-a + 3. * b - 3. * c + d)))
            }));
        }
        points.push(c);
    }
    Ok(points)
}

pub(super) fn outline(o: &BevelOptions) -> Result<Vec<[f64; 2]>> {
    let n = o.segments;
    if !o.size.is_finite()
        || o.size <= 0.0001
        || !(1..=64).contains(&n)
        || !(0. < o.profile && o.profile < 1.)
    {
        return Err(invalid());
    }
    use BevelPreset::*;
    match o.shape.as_ref() {
        Some(BevelShape::Controls(c)) => sample(c, n),
        Some(BevelShape::Preset(Cornice)) => sample(CORNICE, n),
        Some(BevelShape::Preset(Crown)) => sample(CROWN, n),
        Some(BevelShape::Preset(Steps)) => {
            let k = n.div_ceil(2);
            let mut points = vec![[1., 0.]];
            for i in 0..k {
                let x = (k - i - 1) as f64 / k as f64;
                points.push([x, i as f64 / k as f64]);
                points.push([x, (i + 1) as f64 / k as f64]);
            }
            Ok(points)
        }
        shape => {
            let supports = shape.is_some();
            let count = if supports {
                n.saturating_sub(2).max(1)
            } else if o.profile == 0.25 {
                1
            } else {
                n
            };
            let mut points = vec![[1., 0.]];
            if supports {
                points.push([1., 0.5]);
            }
            let e = -o.profile.log2();
            for k in 1..count {
                let (s, c) = (std::f64::consts::FRAC_PI_2 * k as f64 / count as f64).sin_cos();
                points.push(if supports {
                    [0.5 + 0.5 * c, 0.5 + 0.5 * s]
                } else {
                    [c.powf(e), s.powf(e)]
                });
            }
            if supports {
                points.push([0.5, 1.]);
            }
            points.push([0., 1.]);
            Ok(points)
        }
    }
}
