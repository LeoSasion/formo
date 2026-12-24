// SPDX-License-Identifier: GPL-3.0-or-later
//! Shared horizontal station interpolation for desktop and PyO3 profiles.
pub(crate) fn along((x, y): (f64, f64), (u, v): (f64, f64), seg: f64, offset: f64) -> (f64, f64) {
    let t = if seg > 1e-12 { offset / seg } else { 0. };
    (x + (u - x) * t, y + (v - y) * t)
}

pub(crate) fn interpolate(
    nodes: &[(f64, f64)],
    lengths: &[f64],
    stations: &[f64],
) -> Result<Vec<(f64, f64)>, &'static str> {
    if lengths.len() != nodes.len().saturating_sub(1) {
        return Err("expected two coordinates per node and one length per segment");
    }
    if lengths.iter().any(|&d| d < 0.0) {
        return Err("invalid negative segment length");
    }
    let (Some(&first), Some(&last)) = (nodes.first(), nodes.last()) else {
        return Ok(vec![(0., 0.); stations.len()]);
    };
    let mut result = Vec::with_capacity(stations.len());
    let (mut index, mut acc) = (0, 0.);
    for &s in stations {
        if s <= 0. {
            result.push(first);
            continue;
        }
        if s.is_nan() {
            result.push(last);
            continue;
        }
        // When queries go back to a prior segment, include the shared endpoint
        // on its left, exactly as a fresh scan from the first node would do.
        if s <= acc || f64::is_nan(acc) {
            index = 0;
            acc = 0.;
        }
        let mut point = last;
        while index < lengths.len() {
            let seg = lengths[index];
            let end = acc + seg;
            if end >= s {
                point = along(nodes[index], nodes[index + 1], seg, s - acc);
                break;
            }
            index += 1;
            acc = end;
        }
        result.push(point);
    }
    Ok(result)
}

#[cfg(test)]
mod station_tests {
    use super::interpolate;
    const POINTS: [(f64, f64); 3] = [(0., 0.), (1., 0.), (3., 0.)];
    #[test]
    fn nonfinite_and_unordered_queries_preserve_first_hit() {
        let got = interpolate(&POINTS, &[1., f64::NAN], &[2., f64::NAN, 0.5, 2., 0.25]).unwrap();
        assert_eq!(got, [(3., 0.), (3., 0.), (0.5, 0.), (3., 0.), (0.25, 0.)]);
        let got = interpolate(
            &POINTS,
            &[1., f64::INFINITY],
            &[2., f64::INFINITY, 1., f64::NEG_INFINITY],
        )
        .unwrap();
        assert_eq!(got[0], (1., 0.));
        assert!(got[1].0.is_nan() && got[1].1.is_nan());
        assert_eq!(got[2..], [(1., 0.), (0., 0.)]);
    }
    #[test]
    fn backtracking_to_a_tiny_segment_uses_its_start() {
        let got = interpolate(&POINTS, &[1e-12, 1.], &[0.5, 1e-12, 3., 1e-12]).unwrap();
        assert_eq!(got[1], POINTS[0]);
        assert_eq!(got[2], POINTS[2]);
        assert_eq!(got[3], POINTS[0]);
        assert!(interpolate(&[], &[-1.], &[]).is_err());
        assert!(interpolate(&POINTS, &[0., -1.], &[]).is_err());
    }
}
