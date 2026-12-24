// SPDX-License-Identifier: GPL-3.0-or-later
//! The three boundary curves own the point indices shared with the strips.
//! Only strict interior sites are new to the triangular patch.
use super::super::pair;
use super::*;

fn close(
    plan: &mut Plan,
    sections: [Vec<usize>; 3],
    origin: Vec3,
    vertex: bool,
    options: &BevelOptions,
    sources: &[usize],
) -> Result<()> {
    let n = sections[0].len() - 1;
    let [a, b, c] = &sections;
    if a[0] != b[0] || a[n] != c[0] || b[n] != c[n] {
        return Err(invalid());
    }
    let corners = [a[0], a[n], b[n]].map(|i| plan.p(i));
    let center =
        origin + ((corners[0] - origin) + (corners[1] - origin) + (corners[2] - origin)) * 0.5;
    if !vertex && options.cut {
        let mid = plan.point(center)?;
        for mut path in sections {
            path.push(mid);
            plan.add(path, sources)?;
        }
        return Ok(());
    }
    if n > 64 || n * n + plan.faces.len() > 8192 {
        return Err(limit());
    }
    let mut indices = Vec::new();
    let power = -0.5 * options.profile.log2();
    for i in 0..=n {
        for j in 0..=n - i {
            let k = n - i - j;
            let id = if i == 0 {
                a[j]
            } else if j == 0 {
                b[i]
            } else if k == 0 {
                c[i]
            } else {
                let weights = [k, j, i].map(|x| {
                    (std::f64::consts::FRAC_PI_2 * x as f64 / n as f64)
                        .sin()
                        .powi(2)
                });
                let sum = weights.iter().sum::<f64>();
                let mut p = if vertex { origin } else { center };
                for (w, v) in weights.into_iter().zip(corners) {
                    p = if vertex {
                        p + (v - origin) * (1. - (1. - w / sum).powf(power))
                    } else {
                        p + (v - center) * (w / sum).powf(power)
                    };
                }
                plan.point(p)?
            };
            indices.push(id);
        }
    }
    let seams =
        crate::bevel_grid::visit(n, |tri| plan.add(tri.map(|v| indices[v]).to_vec(), sources))?;
    if n > 1 {
        plan.soft
            .extend(seams.into_iter().map(|edge| pair(edge.map(|v| indices[v]))));
    }
    Ok(())
}

pub(super) fn vertex(
    plan: &mut Plan,
    g: &SurfaceGraph<'_>,
    v: usize,
    outline: &[[f64; 2]],
    o: &BevelOptions,
) -> Result<()> {
    let spokes = g.spokes(v);
    if !(2..=3).contains(&spokes.len()) {
        return Err(invalid());
    }
    let origin = plan.p(v);
    let mut faces = BTreeSet::new();
    for &edge in spokes {
        let endpoint = plan.point(origin + outgoing(g, edge, v) * o.size)?;
        plan.ends.insert((v, edge), endpoint);
        faces.extend(g.uses[edge].iter().map(|&i| g.corners.at(i).face));
    }
    let mut sections = Vec::new();
    for i in 0..spokes.len() {
        let a = spokes[i];
        for &b in &spokes[i + 1..] {
            let face = g.uses[a].iter().find_map(|&u| {
                let f = g.corners.at(u).face;
                g.uses[b]
                    .iter()
                    .any(|&index| g.corners.at(index).face == f)
                    .then_some(f)
            });
            let Some(f) = face else { continue };
            let p = plan.ends[&(v, a)];
            let q = plan.ends[&(v, b)];
            let (x, y) = (plan.p(p) - origin, plan.p(q) - origin);
            let mut path = vec![p];
            for &[u, w] in &outline[1..outline.len() - 1] {
                path.push(plan.point(origin + x * (1. - w) + y * (1. - u))?);
            }
            path.push(q);
            plan.cap(g, v, f, path.clone())?;
            sections.push(path);
        }
    }
    if sections.len() != faces.len() {
        return Err(invalid());
    }
    if sections.len() == 3 {
        close(
            plan,
            sections.try_into().map_err(|_| invalid())?,
            origin,
            true,
            o,
            &faces.into_iter().collect::<Vec<_>>(),
        )?;
    }
    Ok(())
}

pub(super) fn corner(
    plan: &mut Plan,
    g: &SurfaceGraph<'_>,
    v: usize,
    edges: [usize; 3],
    strips: &mut BTreeMap<usize, Strip>,
    o: &BevelOptions,
) -> Result<()> {
    if o.shape.is_some() {
        return Err(invalid());
    }
    let origin = plan.p(v);
    let mut tips = BTreeMap::new();
    let mut shifts = HashMap::new();
    for (i, &a) in edges.iter().enumerate() {
        let u = outgoing(g, a, v);
        for &b in &edges[i + 1..] {
            let w = outgoing(g, b, v);
            let f = strips[&a]
                .sides
                .into_iter()
                .find(|f| strips[&b].sides.contains(f))
                .ok_or_else(invalid)?;
            let offset = |s: &Strip| {
                if s.sides[0] == f {
                    s.offsets[0]
                } else {
                    *s.offsets.last().unwrap()
                }
            };
            let (p, q) = (offset(&strips[&a]), offset(&strips[&b]));
            let dot = u.dot(w);
            let den = 1. - dot * dot;
            if den < 1e-8 {
                return Err(invalid());
            }
            let t = ((q - p).dot(u) - dot * (q - p).dot(w)) / den;
            let vertex = origin + p + u * t;
            let r = (vertex - origin - q).dot(w);
            if !same(vertex, origin + q + w * r) {
                return Err(invalid());
            }
            for (edge, s) in [(a, t), (b, r)] {
                if s <= 0.0001
                    || shifts
                        .insert(edge, s)
                        .is_some_and(|old: f64| (s - old).abs() > 1e-8)
                {
                    return Err(invalid());
                }
            }
            let id = plan.point(vertex)?;
            if tips.insert(f, id).is_some() {
                return Err(invalid());
            }
            plan.face(v, f, id)?;
        }
    }
    let mut sections = BTreeMap::new();
    for edge in edges {
        let strip = strips.get_mut(&edge).unwrap();
        let pos = origin + outgoing(g, edge, v) * shifts[&edge];
        let [a, b] = strip.sides;
        let mut section = vec![tips[&a]];
        for &off in &strip.offsets[1..strip.offsets.len() - 1] {
            section.push(plan.point(pos + off)?);
        }
        section.push(tips[&b]);
        strip.ends[at_end(g, edge, v)] = section.clone();
        if b < a {
            section.reverse()
        }
        sections.insert(pair([a, b]), section);
    }
    close(
        plan,
        sections
            .into_values()
            .collect::<Vec<_>>()
            .try_into()
            .map_err(|_| invalid())?,
        origin,
        false,
        o,
        &tips.into_keys().collect::<Vec<_>>(),
    )
}
