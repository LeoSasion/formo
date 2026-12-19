// SPDX-License-Identifier: GPL-3.0-or-later
//! Common part of two ordered lists of disjoint intervals. The Python
//! edit bridge keeps strictly positive spans. Graph queries keep points too.
pub(crate) fn common<'a, T: Copy + 'a>(
    mut a: &'a [[T; 2]],
    mut b: &'a [[T; 2]],
    key: impl Fn(T) -> f64 + 'a,
) -> impl Iterator<Item = [T; 2]> + 'a {
    std::iter::from_fn(move || {
        while let (Some(&[x, u]), Some(&[y, v])) = (a.first(), b.first()) {
            // Preserve the first value at ties, including signed zero.
            let lo = if key(y) > key(x) { y } else { x };
            let hi = if key(v) < key(u) { v } else { u };
            if key(u) < key(v) {
                a = &a[1..];
            } else {
                b = &b[1..];
            }
            if key(hi) >= key(lo) {
                return Some([lo, hi]);
            }
        }
        None
    })
}
