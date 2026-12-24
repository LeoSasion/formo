// SPDX-License-Identifier: GPL-3.0-or-later
//! Native viewport equivalents of core/sun.py and views/viewport/_support.py.
//! Saved settings stay independent of the current site, camera and screen.
use formo_api::{SceneShadow, SceneStyle};

pub struct FogDisplay {
    pub start: f32,
    pub end: f32,
    pub color: [f32; 3],
    pub background: [f32; 3],
    pub sky: [f32; 3],
    pub horizon: Option<[f32; 3]>,
    pub ground: [f32; 3],
}

impl FogDisplay {
    /// Absolute axial depths in metres. Only the last tenth of the logarithmic
    /// depth range lets the distant sky reappear. Keep the foreground distinct.
    pub fn from_style(style: &SceneStyle) -> Self {
        let fog = style.fog;
        let end = fog.distance + fog.thickness;
        let color = if fog.use_background {
            style.background
        } else {
            fog.color
        };
        let strength = if fog.enabled {
            let fraction = (end.min(40000.) / 0.01).ln_1p() / (40000_f64 / 0.01).ln_1p();
            let t = ((fraction - 0.9) / 0.1).clamp(0., 1.);
            1. - t * t * (3. - 2. * t)
        } else {
            0.
        };
        let tint = |base: [f32; 3], factor: f64| {
            std::array::from_fn(|i| {
                let x = f64::from(base[i]);
                (x + (f64::from(color[i]) - x) * factor) as f32
            })
        };
        Self {
            start: fog.distance as f32,
            end: end as f32,
            color,
            background: tint(style.background, strength),
            sky: tint(style.sky_color, strength),
            horizon: if strength == 0. {
                style.horizon_color
            } else {
                Some(tint(style.horizon_color.unwrap_or([1.; 3]), strength))
            },
            ground: tint(style.ground_color, 0.15 * strength),
        }
    }
}

/// Direction from the model to the sun. East, north and up are rotated
/// clockwise by model north. Missing site uses the original Arequipa datum.
/// These are the existing FORMO viewport equations, not a solar study.
pub fn shadow_direction(
    sh: &SceneShadow,
    year: u16,
    site: Option<[f64; 2]>,
    north_deg: f64,
) -> Option<[f32; 3]> {
    let [latitude, longitude] = site.unwrap_or([-16.409, -71.537]);
    if !sh.enabled
        || !sh.supported()
        || sh.day > SceneShadow::days_in_month(sh.month, year)
        || !(-90.0..=90.0).contains(&latitude)
        || !(-180.0..=180.0).contains(&longitude)
        || !north_deg.is_finite()
    {
        return None;
    }
    let offset = sh
        .utc_offset
        .map(f64::from)
        .unwrap_or_else(|| (longitude / 15.).round_ties_even());
    // Signed UTC minutes deliberately carry the zone across day/year boundaries.
    let minutes = (f64::from(sh.hour) - offset) * 60. + f64::from(sh.minute);
    let mut year = f64::from(year);
    let mut month = f64::from(sh.month);
    if month <= 2. {
        year -= 1.;
        month += 12.;
    }
    let century = (year / 100.).floor();
    let jd = (365.25 * (year + 4716.)).floor()
        + (30.6001 * (month + 1.)).floor()
        + f64::from(sh.day)
        + minutes / 1440.
        + 2.
        - century
        + (century / 4.).floor()
        - 1524.5;
    let t = (jd - 2451545.) / 36525.;
    let l0 = (280.46646 + t * (36000.76983 + 0.0003032 * t)).rem_euclid(360.);
    let m = (357.52911 + t * (35999.05029 - 0.0001537 * t)).to_radians();
    let e = 0.016708634 - t * (0.000042037 + 0.0000001267 * t);
    let center = m.sin() * (1.914602 - t * (0.004817 + 0.000014 * t))
        + (2. * m).sin() * (0.019993 - 0.000101 * t)
        + (3. * m).sin() * 0.000289;
    let omega = (125.04 - 1934.136 * t).to_radians();
    let longitude_app = (l0 + center - 0.00569 - 0.00478 * omega.sin()).to_radians();
    let obliquity = (23.
        + (26. + (21.448 - t * (46.815 + t * (0.00059 - t * 0.001813))) / 60.) / 60.
        + 0.00256 * omega.cos())
    .to_radians();
    let declination = (obliquity.sin() * longitude_app.sin()).asin();
    let y = (obliquity / 2.).tan().powi(2);
    let l = l0.to_radians();
    let equation = 4.
        * (y * (2. * l).sin() - 2. * e * m.sin() + 4. * e * y * m.sin() * (2. * l).cos()
            - 0.5 * y * y * (4. * l).sin()
            - 1.25 * e * e * (2. * m).sin())
        .to_degrees();
    let hour_angle =
        ((minutes + equation + 4. * longitude).rem_euclid(1440.) / 4. - 180.).to_radians();
    let (sl, cl) = latitude.to_radians().sin_cos();
    let (sd, cd) = declination.sin_cos();
    let (sh, ch) = hour_angle.sin_cos();
    let up = (sl * sd + cl * cd * ch).clamp(-1., 1.);
    if up <= 0. {
        return None;
    }
    // Resolve horizontal components directly. Match Qt's south fallback
    // where the solar azimuth is undefined at the pole or zenith.
    let horizontal = (1. - up * up).sqrt();
    let (east, north) = if (cl * horizontal).abs() < 1e-12 {
        (0., -horizontal)
    } else {
        (-cd * sh, cl * sd - sl * cd * ch)
    };
    let (s, c) = north_deg.to_radians().sin_cos();
    Some([
        (east * c + north * s) as f32,
        (north * c - east * s) as f32,
        up as f32,
    ])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn viewport_sun_matches_legacy_local_times_and_model_north() {
        // core/sun.py ShadowSettings.when_utc, sun_direction and turn_sun_to_model.
        for (year, site, north, month, day, hour, minute, utc_offset, expected) in [
            (
                2026,
                None,
                0.,
                12,
                2,
                9,
                30,
                None,
                [0.48303020, -0.13594018, 0.86498676],
            ),
            (
                2026,
                Some([0., 3.]),
                90.,
                12,
                2,
                9,
                30,
                None,
                [-0.37426132, -0.48923745, 0.78776594],
            ),
            (
                2026,
                Some([65., 0.]),
                0.,
                6,
                21,
                15,
                30,
                Some(2),
                [-0.34429997, -0.60266114, 0.71990074],
            ),
            (
                2026,
                Some([-42., 178.]),
                180.,
                1,
                1,
                6,
                45,
                Some(14),
                [-0.85591108, 0.51701152, 0.01073772],
            ),
            (
                2028,
                Some([47., -112.]),
                -45.,
                2,
                29,
                16,
                0,
                Some(-7),
                [-0.14352046, -0.92936792, 0.34011342],
            ),
            (
                2026,
                Some([52., -180.]),
                0.,
                12,
                31,
                13,
                0,
                Some(-12),
                [-0.22561705, -0.94394361, 0.24097178],
            ),
            (
                2026,
                Some([90., 0.]),
                0.,
                6,
                21,
                12,
                0,
                Some(0),
                [0., -0.91749067, 0.39775731],
            ),
        ] {
            let settings = SceneShadow {
                enabled: true,
                month,
                day,
                hour,
                minute,
                utc_offset,
                ..Default::default()
            };
            let vector = shadow_direction(&settings, year, site, north).unwrap();
            for (a, b) in vector.into_iter().zip(expected) {
                assert!((a - b).abs() < 1e-6, "{vector:?}");
            }
        }
        let mut settings = SceneShadow::default();
        assert_eq!(shadow_direction(&settings, 2026, None, 0.), None);
        settings.enabled = true;
        settings.hour = 0;
        assert_eq!(shadow_direction(&settings, 2026, None, 0.), None);
        settings.hour = 12;
        settings.month = 2;
        settings.day = 29;
        assert_eq!(shadow_direction(&settings, 2026, None, 0.), None);
    }

    #[test]
    fn fog_retains_meter_depth_background_and_foreground() {
        let mut s = SceneStyle::default();
        s.fog.enabled = true;
        s.fog.distance = 8.;
        s.fog.thickness = 14.;
        let f = FogDisplay::from_style(&s);
        assert_eq!([f.start, f.end], [8., 22.]);
        assert_eq!(f.sky, s.fog.color);
        assert_eq!(f.horizon, Some(s.fog.color));
        assert_eq!(f.background, s.fog.color);
        assert!((f.ground[0] - (s.ground_color[0] * 0.85 + s.fog.color[0] * 0.15)).abs() < 1e-6);
        s.fog.use_background = true;
        s.fog.distance = 40000.;
        s.fog.thickness = 0.01;
        let clear = FogDisplay::from_style(&s);
        assert!(clear.end > clear.start);
        assert_eq!(clear.color, s.background);
        assert_eq!(clear.sky, s.sky_color);
        assert_eq!(clear.horizon, None);
        assert_eq!(clear.ground, s.ground_color);
    }
}
