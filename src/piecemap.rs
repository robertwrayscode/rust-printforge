//! The map pressed into each Big print piece next to its number, showing where it goes, and
//! the assembly order. Pieces sit in a grid: `cell = [i, j, k]` is left to right, front to
//! back, bottom to top. The map is a top view of the piece's level, front at the bottom.

use crate::mesh::Mesh;
use glam::{DVec2, DVec3};
use std::collections::HashMap;

/// Where every piece of a cut sits.
#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct Layout {
    pub dims: [usize; 3],
    /// piece number -> its cell
    pub cells: Vec<(usize, [usize; 3])>,
}

impl Layout {
    pub fn total(&self) -> usize {
        self.cells.len()
    }
    pub fn at(&self, c: [usize; 3]) -> Option<usize> {
        self.cells.iter().find(|(_, x)| *x == c).map(|(n, _)| *n)
    }
    pub fn cell_of(&self, n: usize) -> Option<[usize; 3]> {
        self.cells.iter().find(|(x, _)| *x == n).map(|(_, c)| *c)
    }
    /// The pieces this one joins, each with the side it's on.
    pub fn neighbours(&self, n: usize) -> Vec<(usize, &'static str)> {
        let Some(c) = self.cell_of(n) else { return vec![] };
        let mut out = vec![];
        let dirs: [(usize, i64, &str); 6] = [(0, -1, "left"), (0, 1, "right"), (1, -1, "front"), (1, 1, "back"), (2, -1, "below"), (2, 1, "above")];
        for (a, d, name) in dirs {
            let v = c[a] as i64 + d;
            if v < 0 || v as usize >= self.dims[a] {
                continue;
            }
            let mut o = c;
            o[a] = v as usize;
            if let Some(m) = self.at(o) {
                out.push((m, name));
            }
        }
        out
    }

    /// Glue order, bottom up: each step adds one piece to the ones already joined.
    pub fn steps(&self) -> Vec<String> {
        let mut order: Vec<(usize, [usize; 3])> = self.cells.clone();
        order.sort_by_key(|(n, c)| (c[2], c[1], c[0], *n));
        let mut placed: Vec<usize> = vec![];
        let mut out = vec![];
        for (n, _) in &order {
            let touching: Vec<(usize, &str)> = self.neighbours(*n).into_iter().filter(|(m, _)| placed.contains(m)).collect();
            if placed.is_empty() {
                out.push(format!("Start with piece {n}."));
            } else if touching.is_empty() {
                out.push(format!("Piece {n} starts a separate section — glue it on once its neighbours are in place."));
            } else {
                let list: Vec<String> = touching.iter().map(|(m, side)| format!("{m} ({})", flip(side))).collect();
                out.push(format!("Glue piece {n} to {}.", join_words(&list)));
            }
            placed.push(*n);
        }
        out
    }
}

/// "piece 7 is above 3" reads better as "glue 7 to 3 (below it)"
fn flip(side: &str) -> &'static str {
    match side {
        "left" => "on its left",
        "right" => "on its right",
        "front" => "in front",
        "back" => "behind",
        "below" => "below it",
        _ => "above it",
    }
}

fn join_words(v: &[String]) -> String {
    match v.len() {
        0 => String::new(),
        1 => v[0].clone(),
        _ => format!("{} and {}", v[..v.len() - 1].join(", "), v[v.len() - 1]),
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Style {
    /// numbered grid, header and footer lines (about 36 x 44 mm)
    Detailed,
    /// small grid with this piece filled in, and its number (about 20 x 24 mm)
    Compact,
}

/// A map ready to press into a piece: shapes in mm, centred on the origin, each a set of
/// outlines (outer, holes) that don't overlap within one shape.
pub struct Map {
    pub shapes: Vec<Vec<Vec<DVec2>>>,
    /// text: made bolder so thin strokes still print
    pub text: Vec<Vec<Vec<DVec2>>>,
    /// the faint outline of the part, kept clear of the numbers
    pub faint: Vec<Vec<Vec<DVec2>>>,
    pub size: DVec2,
}

fn text(t: &str, h: f64, at: DVec2) -> Vec<Vec<DVec2>> {
    let mut c = crate::extras::text_outlines(t, h, 0.0);
    let (mut mn, mut mx) = (DVec2::splat(f64::MAX), DVec2::splat(f64::MIN));
    for p in c.iter().flatten() {
        mn = mn.min(*p);
        mx = mx.max(*p);
    }
    let mid = (mn + mx) * 0.5;
    for p in c.iter_mut().flatten() {
        *p += at - mid;
    }
    c
}

fn text_width(t: &str, h: f64) -> f64 {
    let c = crate::extras::text_outlines(t, h, 0.0);
    let (mut mn, mut mx) = (f64::MAX, f64::MIN);
    for p in c.iter().flatten() {
        mn = mn.min(p.x);
        mx = mx.max(p.x);
    }
    (mx - mn).max(0.0)
}

fn rect(lo: DVec2, hi: DVec2) -> Vec<DVec2> {
    vec![lo, DVec2::new(hi.x, lo.y), hi, DVec2::new(lo.x, hi.y)]
}

/// The map for piece `n`. `outline`, when given, is the part's shape on this piece's level
/// as outlines in the same top-view units as the grid (0..1 across the whole grid).
pub fn map(layout: &Layout, n: usize, style: Style, outline: Option<&[Vec<DVec2>]>) -> Option<Map> {
    let c = layout.cell_of(n)?;
    let [nx, ny, nz] = layout.dims;
    // which cells to show: all of them, or a 3 x 3 window round this piece on big grids
    let maxn = if style == Style::Detailed { 5 } else { 6 };
    let win = |len: usize, at: usize| -> (usize, usize) {
        if len <= maxn {
            (0, len)
        } else {
            let s = at.saturating_sub(1).min(len - 3);
            (s, s + 3)
        }
    };
    let (x0, x1) = win(nx, c[0]);
    let (y0, y1) = win(ny, c[1]);
    let (wx, wy) = (x1 - x0, y1 - y0);
    let windowed = wx < nx || wy < ny;
    let mut shapes: Vec<Vec<Vec<DVec2>>> = vec![];
    let mut texts: Vec<Vec<Vec<DVec2>>> = vec![];
    let mut faint: Vec<Vec<Vec<DVec2>>> = vec![];
    let line = if style == Style::Detailed { 0.7 } else { 0.6 };
    let grid_w = if style == Style::Detailed { 30.0 } else { 16.0 };
    let cs = (grid_w / wx.max(wy) as f64).min(if style == Style::Detailed { 10.0 } else { 6.0 });
    let gw = DVec2::new(cs * wx as f64, cs * wy as f64);
    let th = 3.4;
    let lh = th + 1.5;
    // the lines under the grid
    let mut lines: Vec<String> = vec![];
    if style == Style::Detailed {
        if nz > 1 {
            let up = layout.at([c[0], c[1], c[2] + 1]);
            let down = if c[2] > 0 { layout.at([c[0], c[1], c[2] - 1]) } else { None };
            let mut l = format!("LEVEL {}/{nz}", c[2] + 1);
            if let Some(u) = up {
                l += &format!("  UP {u}");
            }
            if let Some(d) = down {
                l += &format!("  DOWN {d}");
            }
            lines.push(l);
        }
        let joins: Vec<String> = layout.neighbours(n).iter().map(|(m, _)| m.to_string()).collect();
        if !joins.is_empty() {
            lines.push(format!("JOINS {}", joins.join(" ")));
        }
    }
    let width = gw.x.max(if style == Style::Detailed { 34.0 } else { 18.0 });
    let height = lh + gw.y + 1.0 + lh * (1 + lines.len()) as f64;
    let top = height / 2.0;
    // grid: origin at its lower left
    let g0 = DVec2::new(-gw.x / 2.0, top - lh - gw.y);
    let mut number_boxes: Vec<(DVec2, DVec2)> = vec![];
    for j in y0..y1 {
        for i in x0..x1 {
            let Some(m) = layout.at([i, j, c[2]]) else { continue };
            let lo = g0 + DVec2::new((i - x0) as f64 * cs, (j - y0) as f64 * cs);
            let hi = lo + DVec2::splat(cs);
            let mid = (lo + hi) * 0.5;
            if m == n {
                // this piece: a filled square (its number is in the heading; numbers left
                // standing in a pocket would be too thin to print)
                shapes.push(vec![rect(lo + DVec2::splat(0.3), hi - DVec2::splat(0.3))]);
            } else {
                shapes.push(vec![rect(lo + DVec2::splat(0.3), hi - DVec2::splat(0.3)), rect(lo + DVec2::splat(0.3 + line), hi - DVec2::splat(0.3 + line))]);
                if style == Style::Detailed {
                    let h = (cs * 0.4).min(3.2);
                    let t = m.to_string();
                    let tw = text_width(&t, h);
                    number_boxes.push((mid - DVec2::new(tw / 2.0 + 0.8, h / 2.0 + 0.8), mid + DVec2::new(tw / 2.0 + 0.8, h / 2.0 + 0.8)));
                    texts.push(text(&t, h, mid));
                }
            }
        }
    }
    // the part's outline, faint, behind the grid (only on the detailed map of the whole grid)
    if let (Some(ol), false, Style::Detailed) = (outline, windowed, style) {
        for o in ol {
            let pts: Vec<DVec2> = o.iter().map(|p| g0 + DVec2::new(p.x * gw.x, p.y * gw.y)).collect();
            let pts = crate::makers::simplify_closed(&pts, 0.35);
            if pts.len() >= 3 {
                // short bars, so only the bits crossing a number are left out
                for k in 0..pts.len() {
                    let (a, b) = (pts[k], pts[(k + 1) % pts.len()]);
                    let steps = ((a.distance(b) / 1.5).ceil() as usize).max(1);
                    for q in 0..steps {
                        let p0 = a.lerp(b, q as f64 / steps as f64);
                        let p1 = a.lerp(b, (q + 1) as f64 / steps as f64);
                        if let Some(bb) = bar(p0, p1, 0.5) {
                            faint.push(vec![bb]);
                        }
                    }
                }
            }
        }
    }
    let fit = |t: &str, h0: f64| -> f64 {
        let mut h = h0;
        while text_width(t, h) > width - 1.0 && h > 2.8 {
            h -= 0.1;
        }
        h
    };
    // heading
    let head = match style {
        Style::Detailed => format!("PIECE {n} OF {}", layout.total()),
        Style::Compact => format!("{n} OF {}", layout.total()),
    };
    texts.push(text(&head, fit(&head, th), DVec2::new(0.0, top - lh / 2.0)));
    // front arrow (the map is a top view, front at the bottom)
    let fy = g0.y - 1.0 - lh / 2.0;
    let h1 = th;
    let w1 = text_width("FRONT", h1);
    let ax = -(w1 + h1 * 1.4) / 2.0 + h1 * 0.5;
    shapes.push(vec![vec![DVec2::new(ax - h1 * 0.5, fy + h1 * 0.3), DVec2::new(ax + h1 * 0.5, fy + h1 * 0.3), DVec2::new(ax, fy - h1 * 0.4)]]);
    texts.push(text("FRONT", h1, DVec2::new(ax + h1 * 0.9 + w1 / 2.0, fy)));
    for (k, l) in lines.iter().enumerate() {
        texts.push(text(l, fit(l, th), DVec2::new(0.0, fy - lh * (k + 1) as f64)));
    }
    let _ = number_boxes.len();
    let faint = clip_faint(faint, &number_boxes);
    Some(Map { shapes, text: texts, faint, size: DVec2::new(width + 2.0, height + 1.0) })
}

/// Leave out the bits of the faint outline that would run through a number.
fn clip_faint(bars: Vec<Vec<Vec<DVec2>>>, boxes: &[(DVec2, DVec2)]) -> Vec<Vec<Vec<DVec2>>> {
    bars.into_iter()
        .filter(|b| {
            let pts = b.iter().flatten();
            let (mut lo, mut hi) = (DVec2::splat(f64::MAX), DVec2::splat(f64::MIN));
            for p in pts {
                lo = lo.min(*p);
                hi = hi.max(*p);
            }
            !boxes.iter().any(|(a, c)| lo.x < c.x && hi.x > a.x && lo.y < c.y && hi.y > a.y)
        })
        .collect()
}

/// A bar `w` wide from `a` to `b` (reaching a little past both ends so bars join up).
fn bar(a: DVec2, b: DVec2, w: f64) -> Option<Vec<DVec2>> {
    let d = b - a;
    let len = d.length();
    if len < 1e-6 {
        return None;
    }
    let t = d / len * (w / 2.0);
    let n = DVec2::new(-t.y, t.x);
    Some(vec![a - t - n, b + t - n, b + t + n, a - t + n])
}

/// The cutter that presses `map` into a face: `at` is its centre on the face, the face is
/// across `axis`, `into` is +1 or -1 along the axis (into the material).
///
/// The shapes are drawn into one picture first and any gap narrower than the nozzle closed
/// up, so no hair-thin strip of plastic is left standing between two lines.
pub fn map_cutters(map: &Map, at: DVec3, axis: usize, into: f64, depth: f64) -> Vec<Mesh> {
    let mut shapes = map.shapes.clone();
    shapes.extend(map.faint.iter().cloned());
    press_cutters(&shapes, &map.text, map.size, at, axis, into, depth)
}

/// Text pressed into a face, cleaned up the same way as a map.
pub fn text_cutter(t: &str, h: f64, at: DVec3, axis: usize, into: f64, depth: f64) -> Mesh {
    let s = text(t, h, DVec2::ZERO);
    if s.is_empty() {
        return Mesh::new();
    }
    let size = DVec2::new(text_width(t, h) + 2.0, h * 1.6 + 2.0);
    press_cutters(&[], &[s], size, at, axis, into, depth).into_iter().next().unwrap_or_default()
}

/// Fill shapes into a pixel mask (even-odd), a row at a time.
fn fill(mask: &mut [bool], shapes: &[Vec<Vec<DVec2>>], origin: DVec2, cell: f64, nx: usize, ny: usize) {
    for shape in shapes {
        // even-odd fill, a row at a time
        for j in 0..ny {
            let y = origin.y + (j as f64 + 0.5) * cell;
            let mut xs: Vec<f64> = vec![];
            for c in shape {
                for k in 0..c.len() {
                    let (p, q) = (c[k], c[(k + 1) % c.len()]);
                    if (p.y > y) != (q.y > y) {
                        xs.push(p.x + (y - p.y) / (q.y - p.y) * (q.x - p.x));
                    }
                }
            }
            xs.sort_by(|a, b| a.total_cmp(b));
            for pair in xs.chunks(2) {
                if pair.len() < 2 {
                    continue;
                }
                let i0 = (((pair[0] - origin.x) / cell) - 0.5).ceil().max(0.0) as usize;
                let i1 = (((pair[1] - origin.x) / cell) - 0.5).floor().min(nx as f64 - 1.0);
                if i1 < 0.0 {
                    continue;
                }
                for i in i0..=(i1 as usize) {
                    mask[j * nx + i] = true;
                }
            }
        }
    }
}

fn press_cutters(shapes: &[Vec<Vec<DVec2>>], text: &[Vec<Vec<DVec2>>], size: DVec2, at: DVec3, axis: usize, into: f64, depth: f64) -> Vec<Mesh> {
    let cell = 0.08;
    let half = size / 2.0 + DVec2::splat(1.0);
    let origin = -half;
    let (nx, ny) = (((half.x * 2.0) / cell).ceil() as usize + 1, ((half.y * 2.0) / cell).ceil() as usize + 1);
    let mut f = crate::makers::Field { nx, ny, origin, cell, v: vec![0.0; nx * ny] };
    // text a little bolder, so thin strokes (the 1s) are wide enough to print
    let mut tmask = vec![false; nx * ny];
    fill(&mut tmask, text, origin, cell, nx, ny);
    f.set_from_mask(&tmask);
    let mut mask: Vec<bool> = f.v.iter().map(|d| *d < 0.1).collect();
    fill(&mut mask, shapes, origin, cell, nx, ny);
    // close gaps under 0.45 mm: grow by 0.225, then shrink back
    let r = 0.225;
    f.set_from_mask(&mask);
    let grown: Vec<bool> = f.v.iter().map(|d| *d < r).collect();
    f.set_from_mask(&grown);
    let shrunk: Vec<bool> = f.v.iter().map(|d| *d < -r).collect();
    f.set_from_mask(&shrunk);
    // the outlines step along the pixels: straighten them so no little tooth is left standing
    let outlines: Vec<Vec<DVec2>> = f.contours(0.0).into_iter().map(|c| crate::makers::simplify_closed(&c, 0.12)).filter(|c| c.len() >= 3 && crate::makers::area(c).abs() > 0.05).collect();
    let groups = crate::shapes::nest_contours(outlines);
    let m = crate::shapes::extrude(&groups, -0.5, depth);
    if m.tris.is_empty() {
        return vec![];
    }
    vec![place(m, at, axis, into)]
}

/// Put a mesh drawn in XY (Z into the material) onto a face, reading the right way round
/// when you look at the face from outside.
fn place(mut m: Mesh, at: DVec3, axis: usize, into: f64) -> Mesh {
    let ax = |a: usize| {
        let mut v = DVec3::ZERO;
        v[a] = 1.0;
        v
    };
    let n = ax(axis) * into;
    let (ua, va) = match axis {
        0 => (1, 2),
        1 => (0, 2),
        _ => (0, 1),
    };
    let mut u = ax(ua);
    let w = ax(va);
    if u.cross(w).dot(-n) < 0.0 {
        u = -u;
    }
    for p in &mut m.verts {
        let q = *p;
        *p = at + u * q.x + w * q.y + n * q.z;
    }
    crate::shapes::orient_outward(&mut m);
    m
}

/// A tab with a hipped roof underneath, so it prints without supports: its flat face is on
/// the cut (at `at`, across `axis`) and it reaches `into` the piece. `sides` are the
/// directions it reaches (one for a map on one piece, both for a number tab shared by two).
pub fn roof_tab(at: DVec3, axis: usize, hw: f64, hh: f64, sides: &[f64]) -> Mesh {
    let ax = |a: usize| {
        let mut v = DVec3::ZERO;
        v[a] = 1.0;
        v
    };
    let (ua, va) = match axis {
        0 => (1, 2),
        1 => (0, 2),
        _ => (0, 1),
    };
    let (u, w, n) = (ax(ua), ax(va), ax(axis));
    let mut m = Mesh::new();
    let c = [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)];
    let rect = |off: f64, m: &mut Mesh| -> Vec<u32> { c.iter().map(|(a, b)| m.add_vert(at + u * (a * hw) + w * (b * hh) + n * off)).collect() };
    let d = hw.min(hh);
    let ridge = |off: f64, m: &mut Mesh| -> (u32, u32) {
        let tip = at + n * off;
        if hw >= hh {
            (m.add_vert(tip - u * (hw - hh)), m.add_vert(tip + u * (hw - hh)))
        } else {
            (m.add_vert(tip - w * (hh - hw)), m.add_vert(tip + w * (hh - hw)))
        }
    };
    // a hipped roof from rectangle r up to its ridge
    let roof = |r: &[u32], (a, b): (u32, u32), m: &mut Mesh| {
        if hw >= hh {
            m.add_tri(r[0], r[1], b);
            m.add_tri(r[0], b, a);
            m.add_tri(r[2], r[3], a);
            m.add_tri(r[2], a, b);
            m.add_tri(r[1], r[2], b);
            m.add_tri(r[3], r[0], a);
        } else {
            m.add_tri(r[1], r[2], b);
            m.add_tri(r[1], b, a);
            m.add_tri(r[3], r[0], a);
            m.add_tri(r[3], a, b);
            m.add_tri(r[0], r[1], a);
            m.add_tri(r[2], r[3], b);
        }
    };
    let quad = |a: u32, b: u32, c: u32, d: u32, m: &mut Mesh| {
        m.add_tri(a, b, c);
        m.add_tri(a, c, d);
    };
    if sides.len() > 1 {
        // a number tab shared by two pieces: roofs both ways from the cut
        let r = rect(0.0, &mut m);
        for &s in sides {
            let rg = ridge(s * d, &mut m);
            roof(&r, rg, &mut m);
        }
    } else {
        // on one piece: starts a hair short of the cut (nothing reaches the neighbour), goes
        // straight down 1.5 mm so its edge isn't a knife-edge, then slopes in
        let s = sides[0];
        let top = rect(s * 0.02, &mut m);
        let mid = rect(s * 1.5, &mut m);
        let rg = ridge(s * (1.5 + d), &mut m);
        quad(top[0], top[1], top[2], top[3], &mut m);
        for k in 0..4 {
            let k2 = (k + 1) % 4;
            quad(top[k], top[k2], mid[k2], mid[k], &mut m);
        }
        roof(&mid, rg, &mut m);
    }
    // the tab is convex: turn every face to point away from its middle
    let centre = m.verts.iter().sum::<DVec3>() / m.verts.len() as f64;
    for t in m.tris.iter_mut() {
        let [a, b, c] = [m.verts[t[0] as usize], m.verts[t[1] as usize], m.verts[t[2] as usize]];
        if (b - a).cross(c - a).dot((a + b + c) / 3.0 - centre) < 0.0 {
            t.swap(1, 2);
        }
    }
    m
}

/// The part's outline on one level, scaled so the whole grid is 0..1 each way.
pub fn level_outline(m: &Mesh, bvh: &crate::mesh::Bvh, z: f64, lo: DVec2, hi: DVec2) -> Vec<Vec<DVec2>> {
    let size = hi - lo;
    let cell = (size.max_element() / 120.0).max(0.5);
    let pad = 2.0 * cell;
    let (nx, ny) = (((size.x + 2.0 * pad) / cell).ceil() as usize + 1, ((size.y + 2.0 * pad) / cell).ceil() as usize + 1);
    let origin = lo - DVec2::splat(pad);
    let mut mask = vec![false; nx * ny];
    let dir = DVec3::X;
    for j in 0..ny {
        let y = origin.y + (j as f64 + 0.5) * cell + 0.0071 * cell;
        let mut o = DVec3::new(origin.x - 1.0, y, z + 0.0013);
        let start = o.x;
        let mut hits = vec![];
        let mut skip = None;
        for _ in 0..512 {
            match bvh.raycast(m, o, dir, skip) {
                Some((t, tri)) => {
                    o += dir * (t + 1e-7);
                    hits.push(o.x - start);
                    skip = Some(tri);
                }
                None => break,
            }
        }
        hits.dedup_by(|a, b| (*a - *b).abs() < 1e-6);
        if hits.len() % 2 == 1 {
            continue;
        }
        for i in 0..nx {
            let x = origin.x + (i as f64 + 0.5) * cell - start;
            mask[j * nx + i] = hits.iter().filter(|t| **t < x).count() % 2 == 1;
        }
    }
    let mut f = crate::makers::Field { nx, ny, origin, cell, v: vec![0.0; nx * ny] };
    f.set_from_mask(&mask);
    f.contours(0.0)
        .into_iter()
        .filter(|c| c.len() >= 3 && crate::makers::area(c).abs() > size.x * size.y * 0.002)
        .map(|c| c.into_iter().map(|p| DVec2::new((p.x - lo.x) / size.x, (p.y - lo.y) / size.y)).collect())
        .collect()
}

/// Numbers of the pieces in a layout, by cell, for tests and the window.
pub fn by_cell(l: &Layout) -> HashMap<[usize; 3], usize> {
    l.cells.iter().map(|(n, c)| (*c, *n)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn layout() -> Layout {
        // 2 x 2 x 2 with every cell used
        let mut cells = vec![];
        let mut n = 1;
        for k in 0..2 {
            for j in 0..2 {
                for i in 0..2 {
                    cells.push((n, [i, j, k]));
                    n += 1;
                }
            }
        }
        Layout { dims: [2, 2, 2], cells }
    }

    #[test]
    fn neighbours_and_steps() {
        let l = layout();
        let nb = l.neighbours(1);
        assert_eq!(nb, vec![(2, "right"), (3, "back"), (5, "above")]);
        let s = l.steps();
        assert_eq!(s.len(), 8);
        assert_eq!(s[0], "Start with piece 1.");
        assert!(s[7].contains("piece 8") && s[7].contains('7') && s[7].contains('6') && s[7].contains('4'), "{}", s[7]);
    }

    #[test]
    fn maps_build_closed_cutters() {
        let l = layout();
        for style in [Style::Detailed, Style::Compact] {
            let m = map(&l, 6, style, Some(&[vec![DVec2::new(0.1, 0.1), DVec2::new(0.9, 0.1), DVec2::new(0.9, 0.9), DVec2::new(0.1, 0.9)]])).unwrap();
            assert!(m.size.x < 40.0 && m.size.y < 50.0, "{:?}", m.size);
            let cs = map_cutters(&m, DVec3::new(0.0, 0.0, 100.0), 2, -1.0, 0.5);
            assert_eq!(cs.len(), 1);
            for c in &cs {
                assert!(crate::tools::is_closed(c), "{style:?}");
                assert!(c.bounds().max.z <= 100.5 + 1e-9 && c.bounds().min.z >= 99.5 - 1e-9);
            }
        }
    }

    #[test]
    fn roof_tabs_are_closed_and_need_no_support() {
        for sides in [vec![1.0], vec![-1.0, 1.0]] {
            let t = roof_tab(DVec3::new(0.0, 0.0, 50.0), 2, 12.0, 6.0, &sides);
            assert!(crate::tools::is_closed(&t));
            assert!(t.volume() > 0.0);
            // every face slopes at 45 degrees or steeper
            for i in 0..t.tris.len() {
                let (n, a) = t.tri_normal_area(i);
                if a > 1e-6 && n.z < -0.01 {
                    assert!(n.z >= -0.75 || (sides.len() == 1 && (n.z + 1.0).abs() < 1e-9 && t.tri_centroid(i).z <= 50.03), "face {i} normal {n:?}");
                }
            }
        }
    }

    #[test]
    #[ignore]
    fn dump_map_png() {
        let l = Layout { dims: [3, 2, 2], cells: { let mut c = vec![]; let mut n = 1; for k in 0..2 { for j in 0..2 { for i in 0..3 { c.push((n, [i, j, k])); n += 1; } } } c } };
        let ol = vec![vec![DVec2::new(0.05, 0.1), DVec2::new(0.95, 0.2), DVec2::new(0.8, 0.9), DVec2::new(0.2, 0.85)]];
        for (name, style) in [("detailed", Style::Detailed), ("compact", Style::Compact)] {
            let m = map(&l, 8, style, Some(&ol)).unwrap();
            let px = 0.08;
            let w = (m.size.x / px) as u32 + 1;
            let h = (m.size.y / px) as u32 + 1;
            let cut = &map_cutters(&m, DVec3::ZERO, 2, -1.0, 0.5)[0];
            let mut img = image::GrayImage::from_pixel(w, h, image::Luma([235]));
            // fill each pressed-in area by testing pixel centres against the cutter's floor triangles
            for t in 0..cut.tris.len() {
                let (n, _) = cut.tri_normal_area(t);
                if n.z.abs() < 0.9 { continue; }
                let [a, b, c] = cut.tri_points(t);
                if a.z.abs() > 0.6 || (a.z - b.z).abs() > 1e-6 { continue; }
                if a.z > 0.0 { continue; }
                let lo = a.min(b).min(c); let hi = a.max(b).max(c);
                let x0 = ((lo.x + m.size.x / 2.0) / px).floor().max(0.0) as u32; let x1 = ((hi.x + m.size.x / 2.0) / px).ceil().min(w as f64 - 1.0) as u32;
                let y0 = ((lo.y + m.size.y / 2.0) / px).floor().max(0.0) as u32; let y1 = ((hi.y + m.size.y / 2.0) / px).ceil().min(h as f64 - 1.0) as u32;
                for yy in y0..=y1 { for xx in x0..=x1 {
                    let p = DVec2::new(xx as f64 * px - m.size.x / 2.0, yy as f64 * px - m.size.y / 2.0);
                    let (a2, b2, c2) = (a.truncate(), b.truncate(), c.truncate());
                    let s1 = (b2 - a2).perp_dot(p - a2); let s2 = (c2 - b2).perp_dot(p - b2); let s3 = (a2 - c2).perp_dot(p - c2);
                    if (s1 >= 0.0 && s2 >= 0.0 && s3 >= 0.0) || (s1 <= 0.0 && s2 <= 0.0 && s3 <= 0.0) { img.put_pixel(xx, h - 1 - yy, image::Luma([40])); }
                } }
            }
            img.save(format!("/tmp/vid/map_{name}.png")).unwrap();
            eprintln!("{name}: {:?}", m.size);
        }
    }
}
