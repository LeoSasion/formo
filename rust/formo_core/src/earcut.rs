// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Marco Sumari Tellez and IngeTrazo contributors.
//! Shared 2D and projected-face triangulation. Mapbox Earcut (ISC),
//! without z-order hashing. Loop starts and ear order are observable
//! in texture seams, picking and cross-section fills.

struct Node {
    i: usize,
    x: f64,
    y: f64,
    prev: usize,
    next: usize,
    steiner: bool,
}

struct Ring {
    n: Vec<Node>,
}

impl Ring {
    fn node(&mut self, i: usize, x: f64, y: f64) -> usize {
        let k = self.n.len();
        self.n.push(Node { i, x, y, prev: k, next: k, steiner: false });
        k
    }
    fn insert(&mut self, i: usize, x: f64, y: f64, last: Option<usize>) -> usize {
        let k = self.node(i, x, y);
        if let Some(l) = last {
            let ln = self.n[l].next;
            self.n[k].next = ln;
            self.n[k].prev = l;
            self.n[ln].prev = k;
            self.n[l].next = k;
        }
        k
    }
    fn remove(&mut self, k: usize) {
        let (p, nx) = (self.n[k].prev, self.n[k].next);
        self.n[nx].prev = p;
        self.n[p].next = nx;
    }
    #[inline]
    fn area(&self, p: usize, q: usize, r: usize) -> f64 {
        let (p, q, r) = (&self.n[p], &self.n[q], &self.n[r]);
        (q.y - p.y) * (r.x - q.x) - (q.x - p.x) * (r.y - q.y)
    }
    #[inline]
    fn equals(&self, a: usize, b: usize) -> bool {
        self.n[a].x == self.n[b].x && self.n[a].y == self.n[b].y
    }
    fn build_ring(
        &mut self, pts: &[(f64, f64)], idxs: std::ops::Range<usize>, want_ccw: bool,
    ) -> Option<usize> {
        let mut s = 0.0f64;
        let ring = &pts[idxs.clone()];
        for (a, b) in ring.iter().zip(ring.iter().skip(1).chain(ring.first())) {
            s += (b.0 - a.0) * (a.1 + b.1);
        }
        let clockwise = s > 0.0;
        let mut last: Option<usize> = None;
        if clockwise != want_ccw {
            for i in idxs {
                last = Some(self.insert(i, pts[i].0, pts[i].1, last));
            }
        } else {
            for i in idxs.rev() {
                last = Some(self.insert(i, pts[i].0, pts[i].1, last));
            }
        }
        if let Some(l) = last {
            if self.equals(l, self.n[l].next) {
                self.remove(l);
                last = Some(self.n[l].next);
            }
        }
        last
    }
    fn filter_points(&mut self, start: usize, end: Option<usize>) -> usize {
        let mut end = end.unwrap_or(start);
        let mut p = start;
        loop {
            let mut again = false;
            let (pp, pn) = (self.n[p].prev, self.n[p].next);
            if !self.n[p].steiner && (self.equals(p, pn) || self.area(pp, p, pn) == 0.0) {
                self.remove(p);
                p = self.n[p].prev;
                end = p;
                if p == self.n[p].next {
                    break;
                }
                again = true;
            } else {
                p = pn;
            }
            if !again && p == end {
                break;
            }
        }
        end
    }
    fn is_ear(&self, ear: usize) -> bool {
        let (a, b, c) = (self.n[ear].prev, ear, self.n[ear].next);
        if self.area(a, b, c) >= 0.0 {
            return false;
        }
        let (ax, bx, cx) = (self.n[a].x, self.n[b].x, self.n[c].x);
        let (ay, by, cy) = (self.n[a].y, self.n[b].y, self.n[c].y);
        let x0 = py_min3(ax, bx, cx);
        let y0 = py_min3(ay, by, cy);
        let x1 = py_max3(ax, bx, cx);
        let y1 = py_max3(ay, by, cy);
        let mut p = self.n[c].next;
        while p != a {
            let (px, py) = (self.n[p].x, self.n[p].y);
            if x0 <= px && px <= x1 && y0 <= py && py <= y1
                && point_in_triangle(ax, ay, bx, by, cx, cy, px, py)
                && self.area(self.n[p].prev, p, self.n[p].next) >= 0.0
            {
                return false;
            }
            p = self.n[p].next;
        }
        true
    }
    fn earcut_linked(&mut self, ear: Option<usize>, tris: &mut Vec<[usize; 3]>, pass: u8) {
        let Some(mut ear) = ear else { return };
        let mut stop = ear;
        while self.n[ear].prev != self.n[ear].next {
            let prev = self.n[ear].prev;
            let nxt = self.n[ear].next;
            if self.is_ear(ear) {
                tris.push([self.n[prev].i, self.n[ear].i, self.n[nxt].i]);
                self.remove(ear);
                ear = self.n[nxt].next;
                stop = self.n[nxt].next;
                continue;
            }
            ear = nxt;
            if ear == stop {
                if pass == 0 {
                    let f = self.filter_points(ear, None);
                    self.earcut_linked(Some(f), tris, 1);
                } else if pass == 1 {
                    let f = self.filter_points(ear, None);
                    let e = self.cure_local_intersections(f, tris);
                    self.earcut_linked(Some(e), tris, 2);
                } else if pass == 2 {
                    self.split_earcut(ear, tris);
                }
                return;
            }
        }
    }
    fn cure_local_intersections(&mut self, start: usize, tris: &mut Vec<[usize; 3]>) -> usize {
        let mut start = start;
        let mut p = start;
        loop {
            let a = self.n[p].prev;
            let b = self.n[self.n[p].next].next;
            let pn = self.n[p].next;
            if !self.equals(a, b) && self.intersects(a, p, pn, b)
                && self.locally_inside(a, b) && self.locally_inside(b, a)
            {
                tris.push([self.n[a].i, self.n[p].i, self.n[b].i]);
                self.remove(p);
                let pn2 = self.n[p].next;
                self.remove(pn2);
                p = b;
                start = b;
            }
            p = self.n[p].next;
            if p == start {
                break;
            }
        }
        self.filter_points(p, None)
    }
    fn split_earcut(&mut self, start: usize, tris: &mut Vec<[usize; 3]>) {
        let mut a = start;
        loop {
            let mut b = self.n[self.n[a].next].next;
            while b != self.n[a].prev {
                if self.n[a].i != self.n[b].i && self.is_valid_diagonal(a, b) {
                    let c = self.split_polygon(a, b);
                    let an = self.n[a].next;
                    let a2 = self.filter_points(a, Some(an));
                    let cn = self.n[c].next;
                    let c2 = self.filter_points(c, Some(cn));
                    self.earcut_linked(Some(a2), tris, 0);
                    self.earcut_linked(Some(c2), tris, 0);
                    return;
                }
                b = self.n[b].next;
            }
            a = self.n[a].next;
            if a == start {
                break;
            }
        }
    }
    fn leftmost(&self, start: usize) -> usize {
        let mut p = start;
        let mut l = start;
        loop {
            let (px, py, lx, ly) = (self.n[p].x, self.n[p].y, self.n[l].x, self.n[l].y);
            if px < lx || (px == lx && py < ly) {
                l = p;
            }
            p = self.n[p].next;
            if p == start {
                break;
            }
        }
        l
    }
    fn find_hole_bridge(&self, hole: usize, outer: usize) -> Option<usize> {
        let mut p = outer;
        let (hx, hy) = (self.n[hole].x, self.n[hole].y);
        let mut qx = f64::NEG_INFINITY;
        let mut m: Option<usize> = None;
        loop {
            let pn = self.n[p].next;
            let (px, py, nx, ny) = (self.n[p].x, self.n[p].y, self.n[pn].x, self.n[pn].y);
            if hy <= py && hy >= ny && ny != py {
                let x = px + (hy - py) * (nx - px) / (ny - py);
                if hx >= x && x > qx {
                    qx = x;
                    m = Some(if px < nx { p } else { pn });
                    if x == hx {
                        return m;
                    }
                }
            }
            p = pn;
            if p == outer {
                break;
            }
        }
        let mut m = m?;
        let stop = m;
        let (mx, my) = (self.n[m].x, self.n[m].y);
        let mut tan_min = f64::INFINITY;
        let mut p = m;
        loop {
            let (px, py) = (self.n[p].x, self.n[p].y);
            if hx >= px && px >= mx && hx != px
                && point_in_triangle(
                    if hy < my { hx } else { qx }, hy, mx, my,
                    if hy < my { qx } else { hx }, hy, px, py)
            {
                let tan = (hy - py).abs() / (hx - px);
                if self.locally_inside(p, hole)
                    && (tan < tan_min
                        || (tan == tan_min
                            && (px > self.n[m].x
                                || (px == self.n[m].x && self.sector_contains(m, p)))))
                {
                    m = p;
                    tan_min = tan;
                }
            }
            p = self.n[p].next;
            if p == stop {
                break;
            }
        }
        Some(m)
    }
    fn sector_contains(&self, m: usize, p: usize) -> bool {
        self.area(self.n[m].prev, m, self.n[p].prev) < 0.0
            && self.area(self.n[p].next, m, self.n[m].next) < 0.0
    }
    fn locally_inside(&self, a: usize, b: usize) -> bool {
        let (ap, an) = (self.n[a].prev, self.n[a].next);
        if self.area(ap, a, an) < 0.0 {
            self.area(a, b, an) >= 0.0 && self.area(a, ap, b) >= 0.0
        } else {
            self.area(a, b, ap) < 0.0 || self.area(a, an, b) < 0.0
        }
    }
    fn middle_inside(&self, a: usize, b: usize) -> bool {
        let mut p = a;
        let mut inside = false;
        let px = (self.n[a].x + self.n[b].x) / 2.0;
        let py = (self.n[a].y + self.n[b].y) / 2.0;
        loop {
            let pn = self.n[p].next;
            let (x, y, nx, ny) = (self.n[p].x, self.n[p].y, self.n[pn].x, self.n[pn].y);
            if ((y > py) != (ny > py)) && ny != y && px < (nx - x) * (py - y) / (ny - y) + x {
                inside = !inside;
            }
            p = pn;
            if p == a {
                break;
            }
        }
        inside
    }
    fn is_valid_diagonal(&self, a: usize, b: usize) -> bool {
        let (an, ap, bn, bp) = (self.n[a].next, self.n[a].prev, self.n[b].next, self.n[b].prev);
        self.n[an].i != self.n[b].i
            && self.n[ap].i != self.n[b].i
            && !self.intersects_polygon(a, b)
            && ((self.locally_inside(a, b)
                && self.locally_inside(b, a)
                && self.middle_inside(a, b)
                && (self.area(ap, a, bp) != 0.0 || self.area(a, bp, b) != 0.0))
                || (self.equals(a, b)
                    && self.area(ap, a, an) > 0.0
                    && self.area(bp, b, bn) > 0.0))
    }
    fn on_segment(&self, p: usize, q: usize, r: usize) -> bool {
        let (p, q, r) = (&self.n[p], &self.n[q], &self.n[r]);
        py_max2(p.x, r.x) >= q.x && q.x >= py_min2(p.x, r.x)
            && py_max2(p.y, r.y) >= q.y && q.y >= py_min2(p.y, r.y)
    }
    fn intersects(&self, p1: usize, q1: usize, p2: usize, q2: usize) -> bool {
        let o1 = sign(self.area(p1, q1, p2));
        let o2 = sign(self.area(p1, q1, q2));
        let o3 = sign(self.area(p2, q2, p1));
        let o4 = sign(self.area(p2, q2, q1));
        if o1 != o2 && o3 != o4 {
            return true;
        }
        (o1 == 0 && self.on_segment(p1, p2, q1))
            || (o2 == 0 && self.on_segment(p1, q2, q1))
            || (o3 == 0 && self.on_segment(p2, p1, q2))
            || (o4 == 0 && self.on_segment(p2, q1, q2))
    }
    fn intersects_polygon(&self, a: usize, b: usize) -> bool {
        let mut p = a;
        let (ai, bi) = (self.n[a].i, self.n[b].i);
        loop {
            let pn = self.n[p].next;
            let (pi, pni) = (self.n[p].i, self.n[pn].i);
            if pi != ai && pni != ai && pi != bi && pni != bi && self.intersects(p, pn, a, b) {
                return true;
            }
            p = pn;
            if p == a {
                break;
            }
        }
        false
    }
    fn split_polygon(&mut self, a: usize, b: usize) -> usize {
        let (ai, ax, ay) = (self.n[a].i, self.n[a].x, self.n[a].y);
        let (bi, bx, by) = (self.n[b].i, self.n[b].x, self.n[b].y);
        let a2 = self.node(ai, ax, ay);
        let b2 = self.node(bi, bx, by);
        let an = self.n[a].next;
        let bp = self.n[b].prev;
        self.n[a].next = b;
        self.n[b].prev = a;
        self.n[a2].next = an;
        self.n[an].prev = a2;
        self.n[b2].next = a2;
        self.n[a2].prev = b2;
        self.n[bp].next = b2;
        self.n[b2].prev = bp;
        b2
    }
}

// Python's min/max keep the FIRST of equal values and compare with `<`/`>`.
#[inline]
fn py_min2(a: f64, b: f64) -> f64 {
    if b < a { b } else { a }
}
#[inline]
fn py_max2(a: f64, b: f64) -> f64 {
    if b > a { b } else { a }
}
#[inline]
fn py_min3(a: f64, b: f64, c: f64) -> f64 {
    py_min2(py_min2(a, b), c)
}
#[inline]
fn py_max3(a: f64, b: f64, c: f64) -> f64 {
    py_max2(py_max2(a, b), c)
}

#[inline]
fn sign(x: f64) -> i8 {
    (x > 0.0) as i8 - (x < 0.0) as i8
}

#[inline]
#[allow(clippy::too_many_arguments)]
fn point_in_triangle(ax: f64, ay: f64, bx: f64, by: f64, cx: f64, cy: f64, px: f64, py: f64) -> bool {
    (cx - px) * (ay - py) - (ax - px) * (cy - py) >= 0.0
        && (ax - px) * (by - py) - (bx - px) * (ay - py) >= 0.0
        && (bx - px) * (cy - py) - (cx - px) * (by - py) >= 0.0
}

/// `core.triangulate.earcut`.
pub fn earcut(pts: &[(f64, f64)], holes: &[usize]) -> Vec<[usize; 3]> {
    // A bridge duplicates two endpoints. Degenerate recovery can still grow.
    let mut r = Ring { n: Vec::with_capacity(pts.len() + holes.len() * 2) };
    let outer_len = if holes.is_empty() { pts.len() } else { holes[0] };
    let mut tris = Vec::with_capacity((pts.len() + 2 * holes.len()).saturating_sub(2));
    let Some(mut outer) = r.build_ring(pts, 0..outer_len, true) else { return tris };
    if r.n[outer].next == r.n[outer].prev {
        return tris;
    }
    if !holes.is_empty() {
        let mut queue = Vec::with_capacity(holes.len());
        for k in 0..holes.len() {
            let start = holes[k];
            let end = if k + 1 < holes.len() { holes[k + 1] } else { pts.len() };
            let Some(h) = r.build_ring(pts, start..end, false) else { continue };
            if h == r.n[h].next {
                r.n[h].steiner = true;
            }
            queue.push(r.leftmost(h));
        }
        queue.sort_by(|&a, &b| {
            (r.n[a].x, r.n[a].y)
                .partial_cmp(&(r.n[b].x, r.n[b].y))
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        for hole in queue {
            if let Some(bridge) = r.find_hole_bridge(hole, outer) {
                let br = r.split_polygon(bridge, hole);
                let brn = r.n[br].next;
                r.filter_points(br, Some(brn));
                let bn = r.n[bridge].next;
                outer = r.filter_points(bridge, Some(bn));
            }
        }
    }
    r.earcut_linked(Some(outer), &mut tris, 0);
    tris
}
