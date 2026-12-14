// SPDX-License-Identifier: GPL-3.0-or-later
//! Shift or tint decoded RGBA8 pixels without image-sized floating buffers.
use pyo3::exceptions::PyValueError;
use pyo3::prelude::*;
use pyo3::types::{PyBytes, PyBytesMethods};

// All reductions use binary64 in row order. Transparent pixels still
// receive color, but enter the average only if every pixel is invisible.
fn as_rgb(px: &[u8]) -> [f64; 3] {
    const LEVELS: [f64; 256] = {
        let mut v = [0.; 256];
        let mut i = 0;
        while i < v.len() {
            v[i] = i as f64 / 255.;
            i += 1;
        }
        v
    };
    [
        LEVELS[px[0] as usize],
        LEVELS[px[1] as usize],
        LEVELS[px[2] as usize],
    ]
}

// A turn wraps to its fractional part. Subtraction also wraps
// negative values the same way as NumPy's positive divisor.
fn turn(value: f64) -> f64 {
    // A normalized hue plus one shift or a channel offset only
    // crosses the unit interval once. Direct callers may supply
    // larger shifts, so retain the general rule for those values.
    if (0.0..1.0).contains(&value) {
        value
    } else if (-1.0..0.0).contains(&value) {
        value + 1.0
    } else if (1.0..2.0).contains(&value) {
        value - 1.0
    } else {
        value - value.floor()
    }
}

fn hls([r, g, b]: [f64; 3]) -> [f64; 3] {
    let high = r.max(g).max(b);
    let low = r.min(g).min(b);
    let l = (high + low) / 2.;
    let d = high - low;
    if d <= 1e-12 {
        return [0., l, 0.];
    }
    let denom = if l <= 0.5 {
        high + low
    } else {
        2.0 - high - low
    };
    let s = if denom > 1e-12 { d / denom } else { 0. };
    let rc = (high - r) / d;
    let gc = (high - g) / d;
    let bc = (high - b) / d;
    let h = if high == r {
        bc - gc
    } else if high == g {
        2. + rc - bc
    } else {
        4. + gc - rc
    };
    [turn(h / 6.), l, s]
}

fn image_hls(rgba: &[u8]) -> [f64; 3] {
    let visible = rgba.as_chunks::<4>().0.iter().any(|p| p[3] != 0);
    let mut sum = [0.; 3];
    let mut n = 0;
    for p in rgba.as_chunks::<4>().0.iter() {
        if p[3] == 0 && visible {
            continue;
        }
        let rgb = as_rgb(p);
        for i in 0..3 {
            sum[i] += rgb[i];
        }
        n += 1usize;
    }
    hls(sum.map(|x| x / n as f64))
}

fn encoded(lo: f64, hi: f64, h: f64) -> u8 {
    let h = turn(h);
    let value = if h < 1. / 6. {
        lo + (hi - lo) * h * 6.
    } else if h < 0.5 {
        hi
    } else if h < 2. / 3. {
        lo + (hi - lo) * (2. / 3. - h) * 6.
    } else {
        lo
    };
    (value * 255. + 0.5) as u8
}

fn paint(rgba: &[u8], out: &mut [u8], target: [f64; 3], tint: bool) {
    let old = image_hls(rgba);
    let delta = [target[0] - old[0], target[1] - old[1], target[2] - old[2]];
    // Only the independent writes may be split. The image average
    // remains serial to preserve the original order of additions.
    const BLOCK: usize = 4 * 8192;
    let block = |(rgba, out): (&[u8], &mut [u8])| {
        for (src, dst) in rgba
            .as_chunks::<4>()
            .0
            .iter()
            .zip(out.as_chunks_mut::<4>().0)
        {
            let [h, l, s] = hls(as_rgb(src));
            let h = if tint { target[0] } else { turn(h + delta[0]) };
            let s = (s + delta[2]).clamp(0., 1.);
            let l = (l + delta[1]).clamp(0., 1.);
            let hi = if l <= 0.5 {
                l * (1. + s)
            } else {
                l + s - l * s
            };
            let lo = 2. * l - hi;
            dst[0] = encoded(lo, hi, h + 1. / 3.);
            dst[1] = encoded(lo, hi, h);
            dst[2] = encoded(lo, hi, h - 1. / 3.);
            dst[3] = src[3];
        }
    };
    if rgba.len() > BLOCK * 2 {
        use rayon::prelude::*;
        rgba.par_chunks(BLOCK)
            .zip(out.par_chunks_mut(BLOCK))
            .for_each(block);
    } else {
        block((rgba, out));
    }
}

/// One tightly packed, immutable RGBA8 image. Keep codec and image metadata
/// at the host boundary. The newly allocated result isn't published until
/// every channel has been written, so the color pass can release the GIL.
#[pyfunction]
pub(crate) fn tint_rgba<'py>(
    py: Python<'py>,
    pixels: &Bound<'py, PyBytes>,
    target_hls: [f64; 3],
    tint: bool,
) -> PyResult<Bound<'py, PyBytes>> {
    let rgba = pixels.as_bytes();
    if rgba.is_empty() || !rgba.len().is_multiple_of(4) {
        return Err(PyValueError::new_err("expected complete RGBA pixels"));
    }
    PyBytes::new_with(py, rgba.len(), |out| {
        py.detach(|| paint(rgba, out, target_hls, tint));
        Ok(())
    })
}

#[test]
fn visibility_and_tint() {
    let pixels = [0, 0, 255, 0, 255, 0, 0, 1];
    assert_eq!(image_hls(&pixels), [0., 0.5, 1.]);
    assert_eq!(
        image_hls(&[0, 0, 255, 0, 255, 0, 0, 0]),
        hls([0.5, 0., 0.5])
    );
    let mut out = [0; 8];
    paint(&pixels, &mut out, [1. / 3., 0.5, 1.], true);
    assert_eq!(out, [0, 255, 0, 0, 0, 255, 0, 1]);
    paint(&pixels, &mut out, [1. / 3., 0.5, 1.], false);
    assert_eq!(out, [255, 0, 0, 0, 0, 255, 0, 1]);
}

/// Exact integer sums for a small RGBA8 image. Ignore invisible colors
/// in the SKP average, but count their alpha towards cutout detection.
fn sample(pixels: &[u8]) -> PyResult<(bool, u64, u64, u64, u64)> {
    let (rows, extra) = pixels.as_chunks::<4>();
    if rows.is_empty() || !extra.is_empty() {
        return Err(PyValueError::new_err("expected one or more RGBA pixels"));
    }
    let (mut cutout, mut sr, mut sg, mut sb, mut sa) = (false, 0, 0, 0, 0);
    for &[r, g, b, a] in rows {
        cutout |= a < 32;
        let weight = u64::from(a);
        sr += u64::from(r) * weight;
        sg += u64::from(g) * weight;
        sb += u64::from(b) * weight;
        sa += weight;
    }
    Ok((cutout, sr, sg, sb, sa))
}

#[pyfunction]
pub(crate) fn texture_sample(pixels: &Bound<'_, PyBytes>) -> PyResult<(bool, u64, u64, u64, u64)> {
    sample(pixels.as_bytes())
}

#[test]
fn alpha_threshold_and_wide_channels() {
    assert_eq!(sample(&[255, 127, 10, 0]).ok(), Some((true, 0, 0, 0, 0)));
    assert_eq!(
        sample(&[255, 1, 0, 32]).ok(),
        Some((false, 8160, 32, 0, 32))
    );
    assert_eq!(
        sample(&[255, 1, 0, 32, 0, 1, 0, 31]).ok(),
        Some((true, 8160, 63, 0, 63))
    );
    let sums = sample(&vec![255; 4 * 66_052]).ok();
    assert_eq!(
        sums,
        Some((
            false,
            4_295_031_300,
            4_295_031_300,
            4_295_031_300,
            16_843_260
        ))
    );
}

/// Only alpha is needed when detecting transparent cutouts on import.
#[pyfunction]
pub(crate) fn texture_cutout(alpha: &Bound<'_, PyBytes>) -> bool {
    alpha.as_bytes().iter().any(|&v| v < 32)
}
