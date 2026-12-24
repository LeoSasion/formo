// SPDX-License-Identifier: GPL-3.0-or-later
//! WGS84 in the scene's fixed UTM zone. Keep the original binary64 series
//! until the caller subtracts the anchor and converts to local float32.
#[cfg(not(feature = "python"))]
mod math {
    pub fn sin(x: f64) -> f64 {
        x.sin()
    }
    pub fn cos(x: f64) -> f64 {
        x.cos()
    }
    pub fn tan(x: f64) -> f64 {
        x.tan()
    }
    pub fn scalar_pow(x: f64, y: f64) -> f64 {
        x.powf(y)
    }
}
#[cfg(feature = "python")]
use crate::{cos, scalar_pow, sin, tan};
#[cfg(not(feature = "python"))]
use math::{cos, scalar_pow, sin, tan};
#[cfg(feature = "python")]
use pyo3::{exceptions::PyOverflowError, prelude::*, types::PyFloat};

const A: f64 = 6378137.;
const F: f64 = 1. / 298.257223563;
const E2: f64 = F * (2. - F);
const EP2: f64 = E2 / (1. - E2);
const K0: f64 = 0.9996;
const FALSE_EASTING: f64 = 500000.;

fn meridian_coefficients() -> [f64; 4] {
    static SERIES: std::sync::OnceLock<[f64; 4]> = std::sync::OnceLock::new();
    *SERIES.get_or_init(|| {
        let e4 = scalar_pow(E2, 2.);
        let e6 = scalar_pow(E2, 3.);
        [
            1. - E2 / 4. - 3. * e4 / 64. - 5. * e6 / 256.,
            3. * E2 / 8. + 3. * e4 / 32. + 45. * e6 / 1024.,
            15. * e4 / 256. + 45. * e6 / 1024.,
            35. * e6 / 3072.,
        ]
    })
}

/// UTM in the document's frozen meridian. Preserve evaluation order.
fn project_local(latr: f64, lonr: f64, central: f64) -> Result<(f64, f64), (f64, i32)> {
    let n = A / (1. - E2 * scalar_pow(sin(latr), 2.)).sqrt();
    let tangent = tan(latr);
    let cosine = cos(latr);
    let t = scalar_pow(tangent, 2.);
    let c = EP2 * scalar_pow(cosine, 2.);
    let a = cosine * (lonr - central);
    let [m0, m2, m4, m6] = meridian_coefficients();
    let m = A * (m0 * latr - m2 * sin(2. * latr) + m4 * sin(4. * latr) - m6 * sin(6. * latr));
    let t2 = scalar_pow(t, 2.);
    let term = |k: i32| {
        let value = scalar_pow(a, k as f64);
        if a.is_finite() && value.is_infinite() {
            Err((a, k))
        } else {
            Ok(value)
        }
    };
    let east = K0
        * n
        * (a + (1. - t + c) * term(3)? / 6.
            + (5. - 18. * t + t2 + 72. * c - 58. * EP2) * term(5)? / 120.)
        + FALSE_EASTING;
    let north = K0
        * (m + n
            * tangent
            * (term(2)? / 2.
                + (5. - t + 9. * c + 4. * scalar_pow(c, 2.)) * term(4)? / 24.
                + (61. - 58. * t + t2 + 600. * c - 330. * EP2) * term(6)? / 720.));
    Ok((east, north))
}

/// The public datum converts the angles to radians before subtraction.
/// Delegate exceptional operations so the interpreter supplies its usual
/// platform-specific error, including the errno for a finite power overflow.
#[cfg(feature = "python")]
#[pyfunction]
pub(crate) fn utm_project(
    py: Python<'_>,
    latr: f64,
    lonr: f64,
    central: f64,
) -> PyResult<(f64, f64)> {
    let angle = latr * 6.;
    if angle.is_infinite() {
        py.import("math")?.getattr("sin")?.call1((angle,))?;
    }
    match project_local(latr, lonr, central) {
        Ok(pair) => Ok(pair),
        Err((base, exp)) => {
            PyFloat::new(py, base).pow(exp, py.None())?;
            Err(PyOverflowError::new_err("UTM power out of range"))
        }
    }
}

fn inverse_constants() -> [f64; 5] {
    let divisor = A * meridian_coefficients()[0];
    let radius = (1. - E2).sqrt();
    let e1 = (1. - radius) / (1. + radius);
    let square = scalar_pow(e1, 2.);
    let cube = scalar_pow(e1, 3.);
    let fourth = scalar_pow(e1, 4.);
    [
        divisor,
        3. * e1 / 2. - 27. * cube / 32.,
        21. * square / 16. - 55. * fourth / 32.,
        151. * cube / 96.,
        1097. * fourth / 512.,
    ]
}

fn footpoint_factors(phi1: f64) -> [f64; 7] {
    let cosine = cos(phi1);
    let tangent = tan(phi1);
    let c = EP2 * scalar_pow(cosine, 2.);
    let t = scalar_pow(tangent, 2.);
    let h = 1. - E2 * scalar_pow(sin(phi1), 2.);
    let n = A / h.sqrt();
    let r = A * (1. - E2) / scalar_pow(h, 1.5);
    let t2 = scalar_pow(t, 2.);
    let c2 = scalar_pow(c, 2.);
    [
        n * K0,
        n * tangent / r,
        5. + 3. * t + 10. * c - 4. * c2 - 9. * EP2,
        61. + 90. * t + 298. * c + 45. * t2 - 252. * EP2 - 3. * c2,
        1. + 2. * t + c,
        5. - 2. * c + 28. * t - 3. * c2 + 8. * EP2 + 24. * t2,
        cosine,
    ]
}

#[cfg(feature = "python")]
#[pyfunction]
pub(crate) fn utm_constants() -> [f64; 7] {
    let [divisor, p2, p4, p6, p8] = inverse_constants();
    [K0, FALSE_EASTING, divisor, p2, p4, p6, p8]
}

/// Numerically common part of the inverse projection. Keep the factors
/// grouped exactly as in the original series. The datum combines them
/// with easting and northing in the source coordinate type.
#[cfg(feature = "python")]
type Factors = (f64, f64, f64, f64, f64, f64, f64);

#[cfg(feature = "python")]
#[pyfunction]
pub(crate) fn utm_factors(py: Python<'_>, phi1: f64) -> PyResult<Factors> {
    if phi1.is_infinite() {
        py.import("math")?.getattr("cos")?.call1((phi1,))?;
    }
    Ok(footpoint_factors(phi1).into())
}

fn meridian(zone: u8) -> f64 {
    (zone as f64 * 6. - 183.).to_radians()
}

pub(crate) fn forward([lat, lon]: [f64; 2], zone: u8) -> Option<[f64; 2]> {
    let central = meridian(zone);
    if !(-80. ..=84.).contains(&lat)
        || !(-180. ..=180.).contains(&lon)
        || (lon - central.to_degrees()).abs() > 6.
    {
        return None;
    }
    let (e, n) = project_local(lat.to_radians(), lon.to_radians(), central).ok()?;
    Some([e, if lat < 0. { n + 1e7 } else { n }])
}

pub(crate) fn inverse([east, north]: [f64; 2], zone: u8, northern: bool) -> Option<[f64; 2]> {
    let [divisor, p2, p4, p6, p8] = inverse_constants();
    let mu = (if northern { north } else { north - 1e7 }) / K0 / divisor;
    let phi = mu + p2 * sin(2. * mu) + p4 * sin(4. * mu) + p6 * sin(6. * mu) + p8 * sin(8. * mu);
    let [scale, slope, b4, b6, b3, b5, cosine] = footpoint_factors(phi);
    let d = (east - FALSE_EASTING) / scale;
    let lat = phi - slope * (d.powi(2) / 2. - b4 * d.powi(4) / 24. + b6 * d.powi(6) / 720.);
    let lon = meridian(zone) + (d - b3 * d.powi(3) / 6. + b5 * d.powi(5) / 120.) / cosine;
    let ll = [lat.to_degrees(), lon.to_degrees()];
    let [e, n] = forward(ll, zone)?;
    ((e - east).hypot(n - north) < 0.01).then_some(ll)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inverse_at_equator() {
        let [scale, slope, _, _, third, _, cosine] = footpoint_factors(0.);
        assert_eq!(scale, A * K0);
        assert_eq!(slope, 0.);
        assert_eq!(third, 1. + EP2);
        assert_eq!(cosine, 1.);
        let [s, n, b4, b6, b3, b5, c] = footpoint_factors(0.4);
        assert_eq!(footpoint_factors(-0.4), [s, -n, b4, b6, b3, b5, c]);
    }

    #[test]
    fn central_meridian_and_equator() {
        let central = 1.4;
        assert_eq!(project_local(0., central, central), Ok((FALSE_EASTING, 0.)));
        let Ok((east, north)) = project_local(-0.5, central, central) else {
            panic!()
        };
        assert_eq!(east, FALSE_EASTING);
        assert!(north < 0.); // False northing is added after the original latitude comparison.
    }

    #[test]
    fn distinguish_overflow_in_power_from_later_products() {
        let large = 2f64.powi(170);
        let Ok((east, north)) = project_local(0., large, 0.) else {
            panic!()
        };
        assert!(east.is_finite() && north.is_nan());
        assert_eq!(project_local(0., large * 2., 0.), Err((large * 2., 6)));
        let Ok((east, north)) = project_local(0., f64::MAX, -f64::MAX) else {
            panic!()
        };
        assert!(east.is_infinite() && north.is_nan());
    }
}
