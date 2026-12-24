// SPDX-License-Identifier: GPL-3.0-or-later
//! Shared connectivity of a triangular corner patch. The caller supplies
//! the boundary samples and determines winding in its original graph.
pub(crate) fn visit<E>(
    n: usize,
    mut push: impl FnMut([usize; 3]) -> Result<(), E>,
) -> Result<Vec<[usize; 2]>, E> {
    let mut seams = Vec::with_capacity(3 * n * (n + 1) / 2);
    let mut start = 0;
    for i in 0..=n {
        let width = n + 1 - i;
        for j in 0..width {
            let a = start + j;
            if j + 1 < width {
                push([a, a + width, a + 1])?;
                if j + 2 < width {
                    push([a + width, a + width + 1, a + 1])?;
                }
                seams.extend([[a, a + width], [a, a + 1]]);
            }
            if i > 0 {
                seams.push([a, a - width]);
            }
        }
        start += width;
    }
    Ok(seams)
}
