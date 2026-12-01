//! Big prints from 3D scans: clean the scan up, then cut it into pieces that each fit the
//! printer, with holes for pins (or magnets) where the pieces meet and a label on every
//! joining face saying which piece goes there.

use crate::mesh::{Aabb, Bvh, Mesh};
use glam::{DVec2, DVec3};
use std::collections::HashMap;

// ------------------------------------------------------------------ clean-up

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CleanOptions {
    pub remove_scraps: bool,
    pub fill_holes: bool,
    /// target triangle count (0 = keep all)
    pub target_tris: usize,
    /// round off a blocky, low-poly model: split its triangles, then smooth
    pub smooth: bool,
}

#[derive(Clone, Debug, Default)]
pub struct CleanReport {
    pub tris_before: usize,
    pub tris_after: usize,
    pub scraps_removed: usize,
    pub holes_filled: usize,
    /// overlapping pieces joined into one
    pub parts_joined: usize,
    /// smoothed (and how many triangles it had just before)
    pub smoothed: bool,
    pub closed: bool,
}

pub fn clean(m: &Mesh, o: &CleanOptions) -> (Mesh, CleanReport) {
    let mut rep = CleanReport { tris_before: m.tris.len(), ..Default::default() };
    let mut m = m.clone();
    m.weld(1e-5);
    drop_degenerate(&mut m);
    if o.remove_scraps {
        let (comp, n) = m.components();
        if n > 1 {
            let mut count = vec![0usize; n];
            let mut boxes = vec![Aabb::empty(); n];
            for (t, &c) in comp.iter().enumerate() {
                count[c as usize] += 1;
                for p in m.tri_points(t) {
                    boxes[c as usize].grow(p);
                }
            }
            let big = boxes.iter().map(|b| b.size().length()).fold(0.0, f64::max);
            let keep: Vec<bool> = (0..n).map(|c| boxes[c].size().length() >= big * 0.05 && count[c] >= 50).collect();
            rep.scraps_removed = keep.iter().filter(|k| !**k).count();
            let mut tris = vec![];
            let mut cols = vec![];
            for (t, &c) in comp.iter().enumerate() {
                if keep[c as usize] {
                    tris.push(m.tris[t]);
                    cols.push(m.colors[t]);
                }
            }
            m.tris = tris;
            m.colors = cols;
            m.compact();
        }
    }
    if o.fill_holes {
        rep.holes_filled = fill_holes(&mut m);
    }
    // models made of several overlapping pieces (a pit inside an avocado, a cap on a bottle)
    // are joined into one solid, so the inside of one isn't counted or printed twice
    {
        let (comp, n) = m.components();
        if n > 1 && n < 400 {
            let mut parts: Vec<Mesh> = (0..n).map(|_| Mesh::new()).collect();
            let mut maps: Vec<std::collections::HashMap<u32, u32>> = vec![Default::default(); n];
            for (t, &c) in comp.iter().enumerate() {
                let c = c as usize;
                let tri = m.tris[t];
                let mut nt = [0u32; 3];
                for k in 0..3 {
                    let v = tri[k];
                    let part = &mut parts[c];
                    nt[k] = *maps[c].entry(v).or_insert_with(|| part.add_vert(m.verts[v as usize]));
                }
                parts[c].add_tri(nt[0], nt[1], nt[2]);
                *parts[c].colors.last_mut().unwrap() = m.colors[t];
            }
            let closed: Vec<Mesh> = parts.iter().filter(|p| crate::tools::is_closed(p) && p.volume().abs() > 1e-9).cloned().map(|mut p| {
                if p.volume() < 0.0 {
                    crate::shapes::orient_outward(&mut p);
                }
                p
            }).collect();
            if closed.len() > 1 {
                let r = crate::csg::combine(&closed, &[]);
                if r.warnings.is_empty() && !r.mesh.tris.is_empty() {
                    // keep any open bits that couldn't take part as they were
                    let mut joined = r.mesh;
                    for p in parts.iter().filter(|p| !crate::tools::is_closed(p)) {
                        joined.append(p);
                    }
                    rep.parts_joined = closed.len();
                    m = joined;
                }
            }
        }
    }
    if o.smooth {
        let cap = if o.target_tris > 0 { o.target_tris } else { 400_000 };
        m = smooth(&m, cap);
        rep.smoothed = true;
    }
    if o.target_tris > 0 && m.tris.len() > o.target_tris {
        let before = m.clone();
        m = simplify(&m, o.target_tris);
        // keep a colour scan's colours
        crate::scancolor::transfer_colors(&before, &mut m);
    } else if m.colors.iter().any(|c| *c == crate::mesh::NO_COLOR) && m.colors.iter().any(|c| *c != crate::mesh::NO_COLOR) {
        // patches over holes take the colour round them
        let before = m.clone();
        crate::scancolor::transfer_colors(&before, &mut m);
    }
    crate::shapes::orient_outward(&mut m);
    rep.tris_after = m.tris.len();
    rep.closed = crate::tools::is_closed(&m);
    (m, rep)
}

/// Round off a blocky model: split every triangle into four until the triangles are small
/// (or there would be more than `cap`), then smooth. Each new triangle keeps its colour.
pub fn smooth(m: &Mesh, cap: usize) -> Mesh {
    let mut m = m.clone();
    let diag = m.bounds().size().length().max(1.0);
    loop {
        let n = m.tris.len().max(1);
        let edge: f64 = m.tris.iter().map(|t| m.verts[t[0] as usize].distance(m.verts[t[1] as usize])).sum::<f64>() / n as f64;
        if m.tris.len() * 4 > cap || edge < diag / 250.0 {
            break;
        }
        // smoothing after each split works like Loop subdivision: the old flat faces and
        // corners blend away instead of just being cut finer
        m = subdivide(&m);
        let pins = sharp_vertices(&m);
        let before = m.verts.clone();
        crate::shell::taubin_masked(&mut m, 3, Some(&pins));
        crate::shell::unfold(&mut m, Some(&before));
        crate::shell::restore_bad(&mut m, &before);
    }
    let pins = sharp_vertices(&m);
    let before = m.verts.clone();
    crate::shell::taubin_masked(&mut m, 4, Some(&pins));
    crate::shell::unfold(&mut m, Some(&before));
    crate::shell::restore_bad(&mut m, &before);
    m
}

/// Vertices on sharp, designed edges (the faces either side meet at more than 50°): kept
/// where they are when smoothing, so a box stays a box while a low-poly scan rounds off.
fn sharp_vertices(m: &Mesh) -> Vec<bool> {
    let normals: Vec<DVec3> = (0..m.tris.len()).map(|t| m.tri_normal_area(t).0).collect();
    let mut edge: HashMap<(u32, u32), usize> = HashMap::new();
    let mut pin = vec![false; m.verts.len()];
    let lim = 50f64.to_radians().cos();
    for (ti, t) in m.tris.iter().enumerate() {
        for k in 0..3 {
            let (a, b) = (t[k], t[(k + 1) % 3]);
            let key = if a < b { (a, b) } else { (b, a) };
            match edge.get(&key) {
                Some(&o) => {
                    if normals[o].dot(normals[ti]) < lim {
                        pin[a as usize] = true;
                        pin[b as usize] = true;
                    }
                }
                None => {
                    edge.insert(key, ti);
                }
            }
        }
    }
    pin
}

/// Split each triangle into four at its edge midpoints (shared edges share their midpoint).
fn subdivide(m: &Mesh) -> Mesh {
    let mut out = Mesh::new();
    for v in &m.verts {
        out.add_vert(*v);
    }
    let mut mid: HashMap<(u32, u32), u32> = HashMap::new();
    let mut get = |out: &mut Mesh, a: u32, b: u32| -> u32 {
        let k = if a < b { (a, b) } else { (b, a) };
        *mid.entry(k).or_insert_with(|| out.add_vert((m.verts[a as usize] + m.verts[b as usize]) * 0.5))
    };
    for (i, t) in m.tris.iter().enumerate() {
        let (a, b, c) = (t[0], t[1], t[2]);
        let ab = get(&mut out, a, b);
        let bc = get(&mut out, b, c);
        let ca = get(&mut out, c, a);
        for tri in [[a, ab, ca], [ab, b, bc], [ca, bc, c], [ab, bc, ca]] {
            out.add_tri(tri[0], tri[1], tri[2]);
            *out.colors.last_mut().unwrap() = m.colors[i];
        }
    }
    out
}

fn drop_degenerate(m: &mut Mesh) {
    let keep: Vec<bool> = m.tris.iter().map(|t| t[0] != t[1] && t[1] != t[2] && t[0] != t[2]).collect();
    if keep.iter().all(|k| *k) {
        return;
    }
    let (mut tris, mut cols) = (vec![], vec![]);
    for (i, t) in m.tris.iter().enumerate() {
        if keep[i] {
            tris.push(*t);
            cols.push(m.colors[i]);
        }
    }
    m.tris = tris;
    m.colors = cols;
}

/// Close every open boundary loop with a fan of triangles. Returns how many holes were filled.
pub fn fill_holes(m: &mut Mesh) -> usize {
    // directed edges as they appear in triangles; a boundary edge has no reverse partner
    let mut edges: HashMap<(u32, u32), u32> = HashMap::new();
    for t in &m.tris {
        for k in 0..3 {
            *edges.entry((t[k], t[(k + 1) % 3])).or_insert(0) += 1;
        }
    }
    let mut next: HashMap<u32, Vec<u32>> = HashMap::new();
    for (&(a, b), _) in edges.iter() {
        if !edges.contains_key(&(b, a)) {
            next.entry(a).or_default().push(b);
        }
    }
    let mut filled = 0;
    let starts: Vec<u32> = next.keys().copied().collect();
    for s in starts {
        loop {
            let Some(first) = next.get_mut(&s).and_then(|v| v.pop()) else { break };
            let mut loop_pts = vec![s, first];
            let mut cur = first;
            let mut ok = false;
            for _ in 0..1_000_000 {
                if cur == s {
                    ok = true;
                    break;
                }
                let Some(n) = next.get_mut(&cur).and_then(|v| v.pop()) else { break };
                loop_pts.push(n);
                cur = n;
            }
            if !ok || loop_pts.len() < 4 {
                continue;
            }
            loop_pts.pop(); // last == s
            let c = loop_pts.iter().map(|&i| m.verts[i as usize]).sum::<DVec3>() / loop_pts.len() as f64;
            if loop_pts.len() == 3 {
                m.add_tri(loop_pts[1], loop_pts[0], loop_pts[2]);
            } else {
                let ci = m.add_vert(c);
                for i in 0..loop_pts.len() {
                    let (a, b) = (loop_pts[i], loop_pts[(i + 1) % loop_pts.len()]);
                    m.add_tri(b, a, ci);
                }
            }
            filled += 1;
        }
    }
    filled
}

/// Reduce the triangle count while keeping the shape (meshoptimizer's edge-collapse).
pub fn simplify(m: &Mesh, target: usize) -> Mesh {
    let pos: Vec<f32> = m.verts.iter().flat_map(|v| [v.x as f32, v.y as f32, v.z as f32]).collect();
    let idx: Vec<u32> = m.tris.iter().flat_map(|t| *t).collect();
    let bytes: Vec<u8> = pos.iter().flat_map(|f| f.to_le_bytes()).collect();
    let Ok(adapter) = meshopt::VertexDataAdapter::new(&bytes, 12, 0) else { return m.clone() };
    let out = meshopt::simplify(&idx, &adapter, target * 3, 0.02, meshopt::SimplifyOptions::None, None);
    if out.len() < 12 {
        return m.clone();
    }
    let mut r = Mesh::new();
    r.verts = m.verts.clone();
    for t in out.chunks(3) {
        if t[0] != t[1] && t[1] != t[2] && t[0] != t[2] {
            r.add_tri(t[0], t[1], t[2]);
        }
    }
    r.compact();
    r
}

/// Slice off the bottom `mm` so the part stands on a flat base (and sits at z = 0).
pub fn flat_base(m: &Mesh, mm: f64) -> Mesh {
    let b = m.bounds();
    let mut out = if mm > 0.01 {
        let lo = b.min - DVec3::splat(10.0);
        let hi = DVec3::new(b.max.x + 10.0, b.max.y + 10.0, b.min.z + mm);
        crate::parts::cut(m.clone(), vec![crate::parts::cube(lo, hi)])
    } else {
        m.clone()
    };
    let nb = out.bounds();
    out.translate(DVec3::new(0.0, 0.0, -nb.min.z));
    out
}

// ------------------------------------------------------------------ planning

/// Where to cut along each axis (world mm), sorted.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Plan {
    pub cuts: [Vec<f64>; 3],
}

/// The fewest evenly spaced cuts so every piece fits in `max` (the printer's usable volume).
pub fn auto_plan(b: &Aabb, max: DVec3) -> Plan {
    let mut p = Plan::default();
    for a in 0..3 {
        let len = b.max[a] - b.min[a];
        let n = ((len / max[a]).ceil() as usize).max(1);
        p.cuts[a] = (1..n).map(|k| b.min[a] + len * k as f64 / n as f64).collect();
    }
    p
}

pub fn evenly(b: &Aabb, axis: usize, pieces: usize) -> Vec<f64> {
    let len = b.max[axis] - b.min[axis];
    (1..pieces.max(1)).map(|k| b.min[axis] + len * k as f64 / pieces as f64).collect()
}

/// Size of the biggest cell in the plan (ignoring empty space around the part).
pub fn biggest_cell(b: &Aabb, p: &Plan) -> DVec3 {
    let mut out = DVec3::ZERO;
    for a in 0..3 {
        let mut edges = vec![b.min[a]];
        edges.extend(p.cuts[a].iter().copied());
        edges.push(b.max[a]);
        out[a] = edges.windows(2).map(|w| w[1] - w[0]).fold(0.0, f64::max);
    }
    out
}

// ------------------------------------------------------------------ cutting

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Joint {
    None,
    /// printed pins: diameter, length into each piece
    Pins { d: f64, depth: f64 },
    /// round magnets: diameter, thickness (one magnet in each piece)
    Magnets { d: f64, thick: f64 },
    /// a raised lip on one piece that sits in a groove in the other: lip width, height
    Lip { w: f64, h: f64 },
}

#[derive(Clone, Copy, Debug)]
pub struct CutOptions {
    pub joint: Joint,
    /// extra room around pins / magnets (radius)
    pub gap: f64,
    pub labels: bool,
    /// hollow the part to a skin this thick (mm) before cutting; pins and labels get
    /// solid pads inside the skin
    pub shell: Option<f64>,
    /// with a skin: make it thicker in a band along every cut so pins / magnets sit inside
    /// the wall itself (and there's more to glue)
    pub rims: bool,
    /// press a map into each piece showing where it goes
    pub maps: bool,
}

/// How thick the skin is made along the cuts (mm) and how far either side of a cut that
/// reaches, for a joint of radius `jr` going `jdepth` into each piece.
pub fn rim_size(skin: f64, jr: f64, jdepth: f64) -> (f64, f64) {
    // room for the pin plus a 2 mm band to place it in, so the pin search always finds spots
    let thick = if jr > 0.0 { skin.max(2.0 * jr + 7.0) } else { skin.max(8.0) };
    (thick, jdepth.max(4.0) + 4.0)
}

pub struct Piece {
    pub number: usize,
    /// its place in the grid: left to right, front to back, bottom to top
    pub cell: [usize; 3],
    pub mesh: Mesh,
}

pub struct CutResult {
    pub pieces: Vec<Piece>,
    /// where every piece sits, by number
    pub layout: crate::piecemap::Layout,
    /// how many pieces got the detailed map, the small one, or none (no room)
    pub maps: [usize; 3],
    /// plastic in all the pieces, and in the part if it were printed solid (mm³)
    pub volume: f64,
    pub solid_volume: f64,
    pub joints: usize,
    pub unlabelled: usize,
}

/// One flat face where two pieces meet.
struct Face {
    axis: usize,
    at: f64,
    /// (lower cell, upper cell) flattened indices
    lo: usize,
    hi: usize,
    /// the face's rectangle in the other two axes
    rect: (DVec2, DVec2),
}

fn other_axes(a: usize) -> (usize, usize) {
    match a {
        0 => (1, 2),
        1 => (0, 2),
        _ => (0, 1),
    }
}

fn axis_vec(a: usize) -> DVec3 {
    [DVec3::X, DVec3::Y, DVec3::Z][a]
}

fn cylinder_along(axis: usize, c: DVec3, r: f64, half: f64) -> Mesh {
    let mut cyl = crate::parts::cyl_z(0.0, 0.0, r, -half, half, 32);
    for p in &mut cyl.verts {
        let q = *p;
        *p = match axis {
            0 => DVec3::new(q.z, q.x, q.y),
            1 => DVec3::new(q.x, q.z, q.y),
            _ => q,
        } + c;
    }
    crate::shapes::orient_outward(&mut cyl);
    cyl
}

/// Spots on a face that are well inside the part, grouped into islands (separate areas
/// of material, like two legs). Each spot carries its distance to the surface.
fn face_spots(m: &Mesh, bvh: &Bvh, f: &Face, need: f64, depth: f64) -> Vec<Vec<(DVec3, f64)>> {
    let (u, v) = other_axes(f.axis);
    let n = axis_vec(f.axis);
    let (r0, r1) = f.rect;
    let span = (r1 - r0).max_element();
    let step = (span / 45.0).max(1.5);
    let nu = ((r1.x - r0.x) / step).floor() as usize + 1;
    let nv = ((r1.y - r0.y) / step).floor() as usize + 1;
    let mut grid: Vec<Option<f64>> = vec![None; nu * nv];
    let dir = (axis_vec(u) * 0.37 + axis_vec(v) * 0.61 + n * 0.11).normalize();
    for i in 0..nu {
        for j in 0..nv {
            let pu = r0.x + step * (i as f64 + 0.5);
            let pv = r0.y + step * (j as f64 + 0.5);
            // keep clear of the other cuts round the edge of this face
            if pu - r0.x < need || r1.x - pu < need || pv - r0.y < need || r1.y - pv < need {
                continue;
            }
            let mut p = DVec3::ZERO;
            p[f.axis] = f.at;
            p[u] = pu;
            p[v] = pv;
            let ok = [-0.9, 0.0, 0.9].iter().all(|&k| crate::split::inside(m, bvh, p + n * k * depth, dir));
            if !ok {
                continue;
            }
            let d = crate::split::dist_to_surface(m, bvh, p, need * 3.0 + 10.0);
            if d >= need {
                grid[i * nv + j] = Some(d);
            }
        }
    }
    // islands by grid adjacency
    let mut seen = vec![false; nu * nv];
    let mut islands = vec![];
    for s in 0..nu * nv {
        if seen[s] || grid[s].is_none() {
            continue;
        }
        let mut stack = vec![s];
        seen[s] = true;
        let mut isl = vec![];
        while let Some(k) = stack.pop() {
            let (i, j) = (k / nv, k % nv);
            let mut p = DVec3::ZERO;
            p[f.axis] = f.at;
            p[u] = r0.x + step * (i as f64 + 0.5);
            p[v] = r0.y + step * (j as f64 + 0.5);
            isl.push((p, grid[k].unwrap()));
            let mut nb = vec![];
            if i > 0 {
                nb.push(k - nv);
            }
            if i + 1 < nu {
                nb.push(k + nv);
            }
            if j > 0 {
                nb.push(k - 1);
            }
            if j + 1 < nv {
                nb.push(k + 1);
            }
            for q in nb {
                if !seen[q] && grid[q].is_some() {
                    seen[q] = true;
                    stack.push(q);
                }
            }
        }
        islands.push(isl);
    }
    islands
}

/// Up to two spots per island, as far apart as possible.
fn pick_pins(islands: &[Vec<(DVec3, f64)>]) -> Vec<DVec3> {
    let mut out = vec![];
    for isl in islands {
        if isl.is_empty() {
            continue;
        }
        if isl.len() < 4 {
            out.push(isl[isl.len() / 2].0);
            continue;
        }
        // farthest pair (sampled, so big islands stay quick)
        let stride = (isl.len() / 300).max(1);
        let pts: Vec<DVec3> = isl.iter().step_by(stride).map(|s| s.0).collect();
        let mut best = (0, 0, -1.0);
        for i in 0..pts.len() {
            for j in i + 1..pts.len() {
                let d = pts[i].distance_squared(pts[j]);
                if d > best.2 {
                    best = (i, j, d);
                }
            }
        }
        out.push(pts[best.0]);
        if best.2.sqrt() > 12.0 {
            out.push(pts[best.1]);
        }
    }
    out
}

/// Text cut `depth` into a face: `side` = +1 when the piece is on the +axis side of the face.
fn label_cutter(text: &str, at: DVec3, axis: usize, side: f64, h: f64, depth: f64) -> Mesh {
    // drawn and cleaned up like the maps, so no letter leaves a hair-thin sliver
    crate::piecemap::text_cutter(text, h, at, axis, side, depth)
}

/// The lip on one face (to add to the lower piece) and the groove for it (to cut from the
/// upper one). The lip is the part's cross-section between `a` and `b` mm in from the
/// outside, `h` tall; the groove is `gap` bigger all round. None when there's no room.
#[allow(clippy::too_many_arguments)]
fn lip_for_face(m: &Mesh, bvh: &Bvh, f: &Face, a: f64, b: f64, h: f64, gap: f64, keep_out: &[(DVec3, f64)]) -> Option<(Mesh, Mesh)> {
    let (u, v) = other_axes(f.axis);
    let (r0, r1) = f.rect;
    // clip the face to the part
    let pb = m.bounds();
    let lo = DVec2::new(r0.x.max(pb.min[u]), r0.y.max(pb.min[v]));
    let hi = DVec2::new(r1.x.min(pb.max[u]), r1.y.min(pb.max[v]));
    if hi.x - lo.x < 2.0 * b || hi.y - lo.y < 2.0 * b {
        return None;
    }
    let pad = b + 3.0;
    let size = hi - lo + DVec2::splat(2.0 * pad);
    let cell = (size.x * size.y / 1.5e6).sqrt().max(0.3);
    let (nx, ny) = ((size.x / cell).ceil() as usize + 1, (size.y / cell).ceil() as usize + 1);
    let origin = lo - DVec2::splat(pad);
    let n = nx * ny;
    // how deep each spot is inside the part, at a few heights through the lip
    let depth_at = |z: f64| -> Vec<f64> {
        let mut mask = vec![false; n];
        let dir = axis_vec(u);
        for j in 0..ny {
            let mut o = DVec3::ZERO;
            o[u] = origin.x - 1.0;
            o[v] = origin.y + (j as f64 + 0.5) * cell + 0.0071 * cell;
            o[f.axis] = z + 0.0013;
            let start = o[u];
            let mut hits = vec![];
            let mut skip = None;
            for _ in 0..512 {
                match bvh.raycast(m, o, dir, skip) {
                    Some((t, tri)) => {
                        o += dir * (t + 1e-7);
                        hits.push(o[u] - start);
                        skip = Some(tri);
                    }
                    None => break,
                }
            }
            hits.dedup_by(|x, y| (*x - *y).abs() < 1e-6);
            if hits.len() % 2 == 1 {
                continue; // can't tell: leave the row out
            }
            for i in 0..nx {
                let x = origin.x + (i as f64 + 0.5) * cell - start;
                mask[j * nx + i] = hits.iter().filter(|t| **t < x).count() % 2 == 1;
            }
        }
        let mut fld = crate::makers::Field { nx, ny, origin, cell, v: vec![0.0; n] };
        fld.set_from_mask(&mask);
        fld.v.iter().map(|d| -d).collect()
    };
    let zs = [f.at + 0.2, f.at + h * 0.5, f.at + h + gap];
    let depths: Vec<Vec<f64>> = zs.iter().map(|z| depth_at(*z)).collect();
    let make = |da: f64, db: f64, inset: f64, clear: f64| -> Vec<bool> {
        (0..n)
            .map(|k| {
                let (i, j) = (k % nx, k / nx);
                let p = origin + DVec2::new((i as f64 + 0.5) * cell, (j as f64 + 0.5) * cell);
                if p.x < r0.x + inset || p.x > r1.x - inset || p.y < r0.y + inset || p.y > r1.y - inset {
                    return false;
                }
                if keep_out.iter().any(|(c, r)| DVec2::new(c[u], c[v]).distance(p) < r + clear) {
                    return false;
                }
                depths.iter().all(|d| d[k] >= da && d[k] <= db)
            })
            .collect()
    };
    let lip_mask = make(a, b, 0.6 + gap, 1.0 + gap);
    if lip_mask.iter().filter(|x| **x).count() as f64 * cell * cell < 20.0 {
        return None;
    }
    let groove_mask = make(a - gap, b + gap, 0.6, 1.0);
    let to_mesh = |mask: &[bool], z0: f64, z1: f64| -> Mesh {
        let mut fld = crate::makers::Field { nx, ny, origin, cell, v: vec![0.0; n] };
        fld.set_from_mask(mask);
        let groups = crate::shapes::nest_contours(fld.contours(0.0));
        let mut mm = crate::shapes::extrude(&groups, z0, z1);
        for p in &mut mm.verts {
            let q = *p;
            let mut r = DVec3::ZERO;
            r[u] = q.x;
            r[v] = q.y;
            r[f.axis] = q.z;
            *p = r;
        }
        crate::shapes::orient_outward(&mut mm);
        mm
    };
    let lip = to_mesh(&lip_mask, f.at - 0.3, f.at + h);
    let groove = to_mesh(&groove_mask, f.at - 0.5, f.at + h + gap);
    if lip.tris.is_empty() || groove.tris.is_empty() || !crate::tools::is_closed(&lip) {
        return None;
    }
    Some((lip, groove))
}

/// Cut the part into the pieces of `plan`. `progress(done, total)` is called as pieces finish.
pub fn cut(m: &Mesh, plan: &Plan, o: &CutOptions, progress: &dyn Fn(usize, usize)) -> Result<CutResult, String> {
    let b = m.bounds();
    let edges: Vec<Vec<f64>> = (0..3)
        .map(|a| {
            let mut e = vec![b.min[a] - 1.0];
            e.extend(plan.cuts[a].iter().copied().filter(|c| *c > b.min[a] + 0.5 && *c < b.max[a] - 0.5));
            e.push(b.max[a] + 1.0);
            e
        })
        .collect();
    let dims = [edges[0].len() - 1, edges[1].len() - 1, edges[2].len() - 1];
    let cell = |i: usize, j: usize, k: usize| (k * dims[1] + j) * dims[0] + i;
    let cell_box = |i: usize, j: usize, k: usize| Aabb { min: DVec3::new(edges[0][i], edges[1][j], edges[2][k]), max: DVec3::new(edges[0][i + 1], edges[1][j + 1], edges[2][k + 1]) };
    let ncell = dims[0] * dims[1] * dims[2];
    let bvh = Bvh::build(m);

    // which cells have any material (cheap test on triangle boxes)
    let mut has = vec![false; ncell];
    let mut tb = vec![];
    for i in 0..dims[0] {
        for j in 0..dims[1] {
            for k in 0..dims[2] {
                tb.clear();
                bvh.query_box(&cell_box(i, j, k), &mut tb);
                has[cell(i, j, k)] = !tb.is_empty();
            }
        }
    }

    // the faces between neighbouring cells
    let mut faces = vec![];
    for a in 0..3 {
        let (u, v) = other_axes(a);
        for i in 0..dims[0] {
            for j in 0..dims[1] {
                for k in 0..dims[2] {
                    let idx = [i, j, k];
                    if idx[a] + 1 >= dims[a] {
                        continue;
                    }
                    let mut up = idx;
                    up[a] += 1;
                    let (c0, c1) = (cell(i, j, k), cell(up[0], up[1], up[2]));
                    if !has[c0] || !has[c1] {
                        continue;
                    }
                    let bx = cell_box(i, j, k);
                    faces.push(Face { axis: a, at: bx.max[a], lo: c0, hi: c1, rect: (DVec2::new(bx.min[u], bx.min[v]), DVec2::new(bx.max[u], bx.max[v])) });
                }
            }
        }
    }

    // number the pieces bottom to top, then front to back, left to right
    let mut number = vec![0usize; ncell];
    let mut nxt = 1;
    for k in 0..dims[2] {
        for j in 0..dims[1] {
            for i in 0..dims[0] {
                if has[cell(i, j, k)] {
                    number[cell(i, j, k)] = nxt;
                    nxt += 1;
                }
            }
        }
    }

    // joints and labels on each face
    let (jr, jdepth) = match o.joint {
        Joint::None => (0.0, 0.0),
        Joint::Pins { d, depth } => (d / 2.0 + o.gap, depth + 0.5),
        Joint::Magnets { d, thick } => (d / 2.0 + o.gap, thick + 0.3),
        Joint::Lip { h, .. } => (0.0, h + o.gap),
    };
    // spots on each face a lip must keep clear of (pins, numbers): (face, centre, radius)
    let mut keep_out: Vec<(usize, DVec3, f64)> = vec![];
    let mut holes: Vec<Vec<Mesh>> = vec![vec![]; ncell];
    let mut joints = 0;
    let mut unlabelled = 0;
    // solid pads (shell mode) that pins and labels sit in
    let mut pads: Vec<Vec<Mesh>> = vec![vec![]; ncell];
    for (fi, f) in faces.iter().enumerate() {
        match o.shell {
            None => {
                let need = if jr > 0.0 { jr + 2.0 } else { 4.0 };
                let islands = face_spots(m, &bvh, f, need, jdepth.max(1.0));
                let pins = if jr > 0.0 { pick_pins(&islands) } else { vec![] };
                for p in &pins {
                    let cyl = cylinder_along(f.axis, *p, jr, jdepth);
                    holes[f.lo].push(cyl.clone());
                    holes[f.hi].push(cyl);
                    joints += 1;
                    keep_out.push((fi, *p, jr + 1.0));
                }
                if o.labels {
                    for (cellid, side, other) in [(f.lo, -1.0, f.hi), (f.hi, 1.0, f.lo)] {
                        let text = format!("{}-{}", number[cellid], number[other]);
                        let mut placed = false;
                        for h in [7.0, 5.0, 3.5] {
                            let half_w = h * 0.36 * text.len() as f64 + 1.0;
                            let spot = islands
                                .iter()
                                .flatten()
                                .filter(|(p, d)| *d >= half_w.max(h * 0.6) + 0.5 && pins.iter().all(|q| q.distance(*p) >= jr + half_w + 1.0))
                                .max_by(|a, b| a.1.total_cmp(&b.1));
                            if let Some((p, _)) = spot {
                                keep_out.push((fi, *p, half_w + 0.5));
                                let c = label_cutter(&text, *p, f.axis, side, h, 0.6);
                                if !c.tris.is_empty() {
                                    holes[cellid].push(c);
                                    placed = true;
                                    break;
                                }
                            }
                        }
                        if !placed {
                            unlabelled += 1;
                        }
                    }
                }
            }
            Some(t) => {
                // pads sit just inside the skin so they join it: their centre is between
                // pad_r and pad_r + t from the outside
                let pad_r = (jr + 2.4).max(4.0);
                let pad_half = jdepth.max(1.0) + 2.5;
                let islands = face_spots(m, &bvh, f, 4.0, pad_half);
                let near = |lo: f64, hi: f64| -> Vec<Vec<(DVec3, f64)>> { islands.iter().map(|isl| isl.iter().copied().filter(|(_, d)| *d >= lo && *d <= hi).collect::<Vec<_>>()).filter(|v| !v.is_empty()).collect() };
                // a pad must stay inside the part along its whole length, not just at the cut
                let axis_v = axis_vec(f.axis);
                let fits = |p: DVec3, r: f64, half: f64| -> bool { [-1.0, -0.5, 0.5, 1.0].iter().all(|k| crate::split::dist_to_surface(m, &bvh, p + axis_v * (k * half), r + 5.0) >= r + 0.3) };
                // choose pins first, then check them (checking every spot is slow); a spot that
                // doesn't fit is dropped with its neighbours and the choice made again
                let (rim_t, _) = rim_size(t, jr, jdepth);
                let mut pin_spots = if o.rims { near(jr + 2.0, rim_t - jr - 1.5) } else { near(pad_r + 0.5, pad_r + t - 0.5) };
                let (chk_r, chk_half) = if o.rims { (jr + 1.2, jdepth) } else { (pad_r, pad_half) };
                let mut pins: Vec<DVec3> = vec![];
                if jr > 0.0 {
                    for _ in 0..8 {
                        let cand = pick_pins(&pin_spots);
                        let bad: Vec<DVec3> = cand.iter().copied().filter(|p| !fits(*p, chk_r, chk_half)).collect();
                        if bad.is_empty() {
                            pins = cand;
                            break;
                        }
                        for isl in pin_spots.iter_mut() {
                            isl.retain(|(q, _)| bad.iter().all(|b| b.distance(*q) > 8.0));
                        }
                        pin_spots.retain(|v| !v.is_empty());
                        pins = cand.into_iter().filter(|p| !bad.contains(p)).collect();
                    }
                }
                for p in &pins {
                    keep_out.push((fi, *p, if o.rims { jr + 1.0 } else { pad_r }));
                    if !o.rims {
                        let pad = cylinder_along(f.axis, *p, pad_r, pad_half);
                        pads[f.lo].push(pad.clone());
                        pads[f.hi].push(pad);
                    }
                    let cyl = cylinder_along(f.axis, *p, jr, jdepth);
                    holes[f.lo].push(cyl.clone());
                    holes[f.hi].push(cyl);
                    joints += 1;
                }
                if o.labels {
                    // one tab per face carries both pieces' numbers (one on each side)
                    let h = 5.0;
                    let longest = format!("{}-{}", number[f.lo].max(number[f.hi]), number[f.lo].min(number[f.hi])).len();
                    let (hw, hh) = (h * 0.36 * longest as f64 + 2.5, h * 0.5 + 2.5);
                    let reach = (hw * hw + hh * hh).sqrt();
                    let cands = near(reach + 0.5, reach + t - 0.5);
                    let mut order: Vec<(DVec3, f64)> = cands.iter().flatten().copied().filter(|(p, _)| pins.iter().all(|q| q.distance(*p) >= pad_r + reach + 1.0)).collect();
                    order.sort_by(|a, b| a.1.total_cmp(&b.1));
                    let spot = order.iter().take(25).find(|(p, _)| fits(*p, reach, hh)).copied();
                    let spot = spot.as_ref();
                    match spot {
                        Some((p, _)) => {
                            keep_out.push((fi, *p, reach + 0.5));
                            // sloped underneath both ways, so it prints without supports
                            let tab = crate::piecemap::roof_tab(*p, f.axis, hw, hh, &[-1.0, 1.0]);
                            pads[f.lo].push(tab.clone());
                            pads[f.hi].push(tab);
                            for (cellid, side, other) in [(f.lo, -1.0, f.hi), (f.hi, 1.0, f.lo)] {
                                let c = label_cutter(&format!("{}-{}", number[cellid], number[other]), *p, f.axis, side, h, 0.6);
                                if !c.tris.is_empty() {
                                    holes[cellid].push(c);
                                } else {
                                    unlabelled += 1;
                                }
                            }
                        }
                        None => unlabelled += 2,
                    }
                }
            }
        }
    }
    // the map of where each piece goes, pressed into one of its cut faces (on a tab inside
    // the skin when hollow); the detailed one where there's room, else the small one
    let layout = crate::piecemap::Layout { dims, cells: (0..ncell).filter(|&c| has[c]).map(|c| (number[c], [c % dims[0], (c / dims[0]) % dims[1], c / (dims[0] * dims[1])])).collect() };
    let mut map_count = [0usize; 3];
    if o.maps && layout.total() > 1 {
        let mut outlines: HashMap<usize, Vec<Vec<DVec2>>> = HashMap::new();
        let lo2 = DVec2::new(b.min.x, b.min.y);
        let hi2 = DVec2::new(b.max.x, b.max.y);
        for c in (0..ncell).filter(|&c| has[c]) {
            let k = c / (dims[0] * dims[1]);
            let ol = outlines
                .entry(k)
                .or_insert_with(|| {
                    let z = (edges[2][k].max(b.min.z) + edges[2][k + 1].min(b.max.z)) / 2.0;
                    crate::piecemap::level_outline(m, &bvh, z, lo2, hi2)
                })
                .clone();
            let mut done = false;
            for (si, style) in [crate::piecemap::Style::Detailed, crate::piecemap::Style::Compact].into_iter().enumerate() {
                let Some(map) = crate::piecemap::map(&layout, number[c], style, Some(&ol)) else { break };
                let (mw, mh) = (map.size.x / 2.0, map.size.y / 2.0);
                for (fi, f) in faces.iter().enumerate().filter(|(_, f)| f.lo == c || f.hi == c) {
                    let into = if f.lo == c { -1.0 } else { 1.0 };
                    let clear = |p: &DVec3, r: f64| keep_out.iter().filter(|k| k.0 == fi).all(|k| k.1.distance(*p) >= k.2 + r);
                    let spot = match o.shell {
                        None => {
                            let r = (mw * mw + mh * mh).sqrt() + 1.0;
                            face_spots(m, &bvh, f, r, 1.0).into_iter().flatten().filter(|(p, _)| clear(p, r)).max_by(|a, b| a.1.total_cmp(&b.1)).map(|(p, _)| (p, r))
                        }
                        Some(t) => {
                            let (hw, hh) = (mw + 1.5, mh + 1.5);
                            let r = (hw * hw + hh * hh).sqrt();
                            let depth = hw.min(hh) + 1.5;
                            let n = axis_vec(f.axis) * into;
                            let mut cands: Vec<(DVec3, f64)> = face_spots(m, &bvh, f, r + 0.5, 1.0).into_iter().flatten().filter(|(p, d)| *d <= r + t - 0.5 && clear(p, r)).collect();
                            cands.sort_by(|a, b| a.1.total_cmp(&b.1));
                            cands
                                .into_iter()
                                .take(30)
                                .find(|(p, _)| [0.0, 0.5, 1.0].iter().all(|k| crate::split::dist_to_surface(m, &bvh, *p + n * (k * depth), r + 5.0) >= r + 0.3))
                                .map(|(p, _)| (p, r))
                        }
                    };
                    if let Some((p, r)) = spot {
                        if o.shell.is_some() {
                            pads[c].push(crate::piecemap::roof_tab(p, f.axis, mw + 1.5, mh + 1.5, &[into]));
                        }
                        holes[c].extend(crate::piecemap::map_cutters(&map, p, f.axis, into, 0.5));
                        keep_out.push((fi, p, r));
                        map_count[si] += 1;
                        done = true;
                        break;
                    }
                }
                if done {
                    break;
                }
            }
            if !done {
                map_count[2] += 1;
            }
        }
    }
    // lips: a band just inside the outside of each joining face, standing up from the lower
    // piece into a matching groove in the upper one
    let mut lips: Vec<Vec<Mesh>> = vec![vec![]; ncell];
    if let Joint::Lip { w, h } = o.joint {
        let wall = match o.shell {
            None => f64::INFINITY,
            Some(t) => {
                if o.rims {
                    rim_size(t, jr, jdepth).0
                } else {
                    t
                }
            }
        };
        let a = 1.2 + o.gap;
        let lw = w.min(wall - a - o.gap - 1.0);
        if lw >= 1.2 {
            for (fi, f) in faces.iter().enumerate() {
                let ko: Vec<(DVec3, f64)> = keep_out.iter().filter(|k| k.0 == fi).map(|k| (k.1, k.2)).collect();
                if let Some((lip, groove)) = lip_for_face(m, &bvh, f, a, a + lw, h, o.gap, &ko) {
                    lips[f.lo].push(lip);
                    holes[f.hi].push(groove);
                    joints += 1;
                }
            }
        }
    }
    // hollow it and add the pads (trimmed so they never poke out of the part)
    // hollow it; the pads (trimmed so they never poke out of the part) are added piece by
    // piece in the same step as the cutting, which the CSG copes with better than one big union
    let solids: Vec<Mesh> = match o.shell {
        None => vec![m.clone()],
        Some(t) => {
            let sh = if o.rims {
                let (rim_t, rim_half) = rim_size(t, jr, jdepth);
                let mut planes = vec![];
                for a in 0..3 {
                    for &c in &edges[a][1..edges[a].len() - 1] {
                        planes.push((a, c));
                    }
                }
                crate::shell::shell_with_rims(m, t, rim_t, rim_half, &planes)?
            } else {
                crate::shell::shell(m, t)?
            };
            // each pad was checked to sit inside the part along its whole length, so they go
            // in as they are (trimming them against a big scan trips up the CSG). Joining them
            // to the skin once is much quicker than once per piece.
            let mut all: Vec<Mesh> = vec![sh.clone()];
            let mut seen = std::collections::HashSet::new();
            for cell_pads in &pads {
                for p in cell_pads {
                    let key = format!("{:.3?}", p.bounds().center());
                    if seen.insert(key) {
                        all.push(p.clone());
                    }
                }
            }
            if all.len() > 1 {
                // pads together first (small and quick), then one join with the big skin
                let padu = crate::csg::combine(&all[1..], &[]);
                let joined = if padu.warnings.is_empty() { crate::csg::combine(&[all[0].clone(), padu.mesh], &[]) } else { crate::csg::combine(&all, &[]) };
                if joined.warnings.is_empty() && !joined.mesh.tris.is_empty() {
                    for v in pads.iter_mut() {
                        v.clear();
                    }
                    vec![joined.mesh]
                } else {
                    vec![sh]
                }
            } else {
                vec![sh]
            }
        }
    };

    let coloured = m.colors.iter().any(|c| *c != crate::mesh::NO_COLOR);
    // cut each piece out
    let big = Aabb { min: b.min - DVec3::splat(20.0), max: b.max + DVec3::splat(20.0) };
    let total = has.iter().filter(|h| **h).count();
    let mut pieces = vec![];
    for k in 0..dims[2] {
        for j in 0..dims[1] {
            for i in 0..dims[0] {
                let c = cell(i, j, k);
                if !has[c] {
                    continue;
                }
                let bx = cell_box(i, j, k);
                // six slabs covering everything outside this cell
                let mut cutters = vec![];
                for a in 0..3 {
                    let mut lo_max = big.max;
                    lo_max[a] = bx.min[a];
                    if bx.min[a] > big.min[a] {
                        cutters.push(crate::parts::cube(big.min, lo_max));
                    }
                    let mut hi_min = big.min;
                    hi_min[a] = bx.max[a];
                    if bx.max[a] < big.max[a] {
                        cutters.push(crate::parts::cube(hi_min, big.max));
                    }
                }
                cutters.extend(holes[c].iter().cloned());
                let mut sol = solids.clone();
                sol.extend(pads[c].iter().cloned());
                let mut piece = crate::csg::combine(&sol, &cutters).mesh;
                if !lips[c].is_empty() && !piece.tris.is_empty() {
                    let mut with = vec![piece.clone()];
                    with.extend(lips[c].iter().cloned());
                    let r = crate::csg::combine(&with, &[]);
                    if r.warnings.is_empty() && !r.mesh.tris.is_empty() {
                        piece = r.mesh;
                    }
                }
                if coloured {
                    // new faces (inside of the skin, cut faces, pads) take the colour of the
                    // outside nearest them, so a colour scan adds no extra colour changes
                    crate::scancolor::fill_unset_from(m, &mut piece);
                }
                if piece.tris.len() >= 4 && piece.volume() > 1.0 {
                    pieces.push(Piece { number: number[c], cell: [c % dims[0], (c / dims[0]) % dims[1], c / (dims[0] * dims[1])], mesh: piece });
                }
                progress(pieces.len(), total);
            }
        }
    }
    if pieces.is_empty() {
        return Err("Cutting failed — the scan may not be a closed solid. Try Clean up first.".into());
    }
    let volume = pieces.iter().map(|p| p.mesh.volume()).sum();
    Ok(CutResult { pieces, layout, maps: map_count, volume, solid_volume: m.volume(), joints, unlabelled })
}

// ------------------------------------------------------------------ plates

/// Pack footprints (w, d) onto plates of size `bed`, biggest first, each into the first
/// plate with room (shelves left to right, front to back). Returns (plate, x, y) of each
/// footprint's min corner, relative to the plate's centre.
pub fn pack(sizes: &[DVec2], bed: DVec2, gap: f64) -> Vec<(usize, f64, f64)> {
    struct Shelf {
        y: f64,
        h: f64,
        x: f64,
    }
    let mut order: Vec<usize> = (0..sizes.len()).collect();
    order.sort_by(|a, b| (sizes[*b].y * sizes[*b].x).total_cmp(&(sizes[*a].y * sizes[*a].x)));
    let mut plates: Vec<Vec<Shelf>> = vec![];
    let mut out = vec![(0, 0.0, 0.0); sizes.len()];
    for i in order {
        let s = sizes[i];
        let mut placed = None;
        'find: for (pi, shelves) in plates.iter_mut().enumerate() {
            for sh in shelves.iter_mut() {
                if s.y <= sh.h + 1e-9 && sh.x + s.x <= bed.x + 1e-9 {
                    placed = Some((pi, sh.x, sh.y));
                    sh.x += s.x + gap;
                    break 'find;
                }
            }
            let top = shelves.last().map(|l| l.y + l.h + gap).unwrap_or(0.0);
            if top + s.y <= bed.y + 1e-9 {
                shelves.push(Shelf { y: top, h: s.y, x: s.x + gap });
                placed = Some((pi, 0.0, top));
                break;
            }
        }
        let (pi, x, y) = placed.unwrap_or_else(|| {
            plates.push(vec![Shelf { y: 0.0, h: s.y, x: s.x + gap }]);
            (plates.len() - 1, 0.0, 0.0)
        });
        out[i] = (pi, x - bed.x / 2.0, y - bed.y / 2.0);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tall_box() -> Mesh {
        // 120 x 80 x 500 block: two cuts up the height on a 300 mm printer -> 2 pieces
        crate::parts::cube(DVec3::new(-60.0, -40.0, 0.0), DVec3::new(60.0, 40.0, 500.0))
    }

    #[test]
    fn plan_and_cut_a_tall_block_with_pins_and_labels() {
        let m = tall_box();
        let plan = auto_plan(&m.bounds(), DVec3::new(290.0, 300.0, 300.0));
        assert_eq!(plan.cuts[2].len(), 1);
        assert!(plan.cuts[0].is_empty() && plan.cuts[1].is_empty());
        let r = cut(&m, &plan, &CutOptions { joint: Joint::Pins { d: 6.0, depth: 8.0 }, gap: 0.15, labels: true, shell: None, rims: false, maps: false }, &|_, _| {}).unwrap();
        assert_eq!(r.pieces.len(), 2);
        assert_eq!(r.joints, 2);
        assert_eq!(r.unlabelled, 0);
        let v: f64 = r.pieces.iter().map(|p| p.mesh.volume()).sum();
        let full = 120.0 * 80.0 * 500.0;
        assert!(v < full && v > full * 0.99, "{v}");
        for p in &r.pieces {
            assert!(crate::tools::is_closed(&p.mesh), "piece {} not closed", p.number);
            assert!(p.mesh.bounds().size().z <= 300.0);
        }
    }

    #[test]
    fn hollow_pieces_keep_pins_in_pads() {
        // a 300 mm ball cut in two: a 4 mm skin with solid pads for the pins
        let s = crate::shapes::Shape::Sphere { steps: 96 }.generate(DVec3::splat(300.0));
        let plan = Plan { cuts: [vec![], vec![], vec![150.0]] };
        let solid = cut(&s, &plan, &CutOptions { joint: Joint::Pins { d: 6.0, depth: 8.0 }, gap: 0.15, labels: true, shell: None, rims: false, maps: false }, &|_, _| {}).unwrap();
        let hollow = cut(&s, &plan, &CutOptions { joint: Joint::Pins { d: 6.0, depth: 8.0 }, gap: 0.15, labels: true, shell: Some(4.0), rims: false, maps: false }, &|_, _| {}).unwrap();
        assert_eq!(hollow.pieces.len(), 2);
        assert!(hollow.joints >= 2, "{}", hollow.joints);
        assert_eq!(hollow.unlabelled, 0);
        let vs: f64 = solid.pieces.iter().map(|p| p.mesh.volume()).sum();
        let vh: f64 = hollow.pieces.iter().map(|p| p.mesh.volume()).sum();
        assert!(vh < vs * 0.2, "hollow {vh} vs solid {vs}");
        for p in &hollow.pieces {
            assert!(crate::tools::is_closed(&p.mesh));
        }
    }

    #[test]
    fn two_legs_get_their_own_pins() {
        let mut m = crate::parts::cube(DVec3::new(-60.0, -20.0, 0.0), DVec3::new(-20.0, 20.0, 400.0));
        m.append(&crate::parts::cube(DVec3::new(20.0, -20.0, 0.0), DVec3::new(60.0, 20.0, 400.0)));
        let plan = Plan { cuts: [vec![], vec![], vec![200.0]] };
        let r = cut(&m, &plan, &CutOptions { joint: Joint::Magnets { d: 6.0, thick: 3.0 }, gap: 0.1, labels: true, shell: None, rims: false, maps: false }, &|_, _| {}).unwrap();
        assert_eq!(r.pieces.len(), 2);
        assert!(r.joints >= 2, "{}", r.joints);
    }

    #[test]
    fn smoothing_rounds_off_a_blocky_ball() {
        // a 20-sided ball, 100 mm across
        let s = crate::shapes::Shape::Sphere { steps: 6 }.generate(DVec3::splat(100.0));
        let (c, rep) = clean(&s, &CleanOptions { remove_scraps: true, fill_holes: true, target_tris: 0, smooth: true });
        assert!(rep.smoothed && rep.closed);
        assert!(c.tris.len() > s.tris.len() * 16, "{} -> {}", s.tris.len(), c.tris.len());
        // corners pulled in: every point lies closer to a sphere than before
        let ctr = c.bounds().center();
        let r: Vec<f64> = c.verts.iter().map(|p| p.distance(ctr)).collect();
        let mean = r.iter().sum::<f64>() / r.len() as f64;
        let spread = r.iter().map(|x| (x - mean).abs()).fold(0.0, f64::max) / mean;
        let ctr0 = s.bounds().center();
        let r0: Vec<f64> = s.tris.iter().map(|t| ((s.verts[t[0] as usize] + s.verts[t[1] as usize] + s.verts[t[2] as usize]) / 3.0).distance(ctr0)).chain(s.verts.iter().map(|p| p.distance(ctr0))).collect();
        let mean0 = r0.iter().sum::<f64>() / r0.len() as f64;
        let spread0 = r0.iter().map(|x| (x - mean0).abs()).fold(0.0, f64::max) / mean0;
        assert!(spread < spread0 * 0.5, "{spread} vs {spread0}");
        assert!((c.volume() - s.volume()).abs() / s.volume() < 0.08, "{} vs {}", c.volume(), s.volume());
    }

    #[test]
    fn smoothing_keeps_sharp_edges() {
        let b = crate::shapes::Shape::Box { radius: 0.0, steps: 1 }.generate(DVec3::new(100.0, 40.0, 160.0));
        let (c, _) = clean(&b, &CleanOptions { remove_scraps: true, fill_holes: true, target_tris: 0, smooth: true });
        let (bb, cb) = (b.bounds(), c.bounds());
        assert!((bb.size() - cb.size()).length() < 0.01, "{:?} vs {:?}", bb.size(), cb.size());
        assert!((c.volume() - b.volume()).abs() / b.volume() < 0.001, "{} vs {}", c.volume(), b.volume());
    }

    #[test]
    fn lips_fit_their_grooves() {
        let m = tall_box();
        let plan = Plan { cuts: [vec![], vec![], vec![250.0]] };
        let o = CutOptions { joint: Joint::Lip { w: 3.0, h: 4.0 }, gap: 0.15, labels: true, shell: None, rims: false, maps: false };
        let r = cut(&m, &plan, &o, &|_, _| {}).unwrap();
        assert_eq!(r.pieces.len(), 2);
        assert_eq!(r.joints, 1);
        let lower = r.pieces.iter().find(|p| p.number == 1).unwrap();
        let upper = r.pieces.iter().find(|p| p.number == 2).unwrap();
        for p in &r.pieces {
            assert!(crate::tools::is_closed(&p.mesh), "piece {} not closed", p.number);
        }
        // the lip stands 4 mm above the cut, and the upper piece has lost a bit more than it
        assert!((lower.mesh.bounds().max.z - 254.0).abs() < 0.05, "{}", lower.mesh.bounds().max.z);
        let gained = lower.mesh.volume() - 120.0 * 80.0 * 250.0;
        let lost = 120.0 * 80.0 * 250.0 - upper.mesh.volume();
        // a 3 mm wide band round a 120 x 80 face, 4 mm tall: about 4,600 mm³
        assert!(gained > 3500.0 && gained < 5500.0, "{gained}");
        assert!(lost > gained, "{lost} vs {gained}");
        // the lip stays inside the part's outline
        let lb = lower.mesh.bounds();
        assert!(lb.min.x >= -60.0 - 1e-6 && lb.max.x <= 60.0 + 1e-6);
    }

    #[test]
    fn hollow_pieces_get_lips_in_the_thick_wall() {
        let s = crate::shapes::Shape::Sphere { steps: 96 }.generate(DVec3::splat(300.0));
        let plan = Plan { cuts: [vec![], vec![], vec![150.0]] };
        let o = CutOptions { joint: Joint::Lip { w: 3.0, h: 4.0 }, gap: 0.15, labels: true, shell: Some(4.0), rims: true, maps: false };
        let r = cut(&s, &plan, &o, &|_, _| {}).unwrap();
        assert_eq!(r.pieces.len(), 2);
        assert_eq!(r.joints, 1);
        for p in &r.pieces {
            assert!(crate::tools::is_closed(&p.mesh), "piece {} not closed", p.number);
        }
        let lower = r.pieces.iter().find(|p| p.number == 1).unwrap();
        assert!(lower.mesh.bounds().max.z > 153.5, "{}", lower.mesh.bounds().max.z);
    }

    #[test]
    fn holes_get_filled() {
        let mut m = crate::parts::cube(DVec3::ZERO, DVec3::splat(20.0));
        // knock out two triangles to make a hole
        m.tris.truncate(m.tris.len() - 2);
        m.colors.truncate(m.tris.len());
        let (c, rep) = clean(&m, &CleanOptions { remove_scraps: true, fill_holes: true, target_tris: 0, smooth: false });
        assert_eq!(rep.holes_filled, 1);
        assert!(rep.closed && crate::tools::is_closed(&c));
    }

    #[test]
    fn simplify_keeps_a_sphere_round() {
        let s = crate::shapes::Shape::Sphere { steps: 96 }.generate(DVec3::splat(100.0));
        let t = simplify(&s, 2000);
        assert!(t.tris.len() <= 2100 && t.tris.len() > 1000, "{}", t.tris.len());
        assert!((t.volume() - s.volume()).abs() / s.volume() < 0.03);
    }

    #[test]
    fn packing_spills_onto_new_plates() {
        let sizes = vec![DVec2::new(200.0, 200.0); 3];
        let p = pack(&sizes, DVec2::new(305.0, 320.0), 8.0);
        let plates: std::collections::HashSet<usize> = p.iter().map(|x| x.0).collect();
        assert_eq!(plates.len(), 3);
        // small pins fill the gaps on the first plate instead of making new plates
        let mut sizes = vec![DVec2::new(250.0, 250.0); 2];
        sizes.extend(vec![DVec2::new(6.0, 6.0); 20]);
        let p = pack(&sizes, DVec2::new(305.0, 320.0), 6.0);
        assert_eq!(p.iter().map(|x| x.0).max().unwrap(), 1);
        for (i, s) in sizes.iter().enumerate() {
            let (_, x, y) = p[i];
            assert!(x + s.x <= 152.5 + 1e-6 && y + s.y <= 160.0 + 1e-6);
        }
    }
}


#[cfg(test)]
mod lip_regressions {
    use super::*;

    /// An outline with long straight runs (as marching squares gives on a staircase) used to
    /// be triangulated wrongly, so the lip passed through itself and broke the pieces.
    #[test]
    fn lips_on_a_jagged_outline_are_clean() {
        // a wavy-sided slab, cut across the middle
        let mut m = crate::shapes::Shape::Box { radius: 0.0, steps: 1 }.generate(DVec3::new(140.0, 90.0, 120.0));
        for v in &mut m.verts {
            v.x += (v.y * 0.21).sin() * 4.0;
        }
        let plan = Plan { cuts: [vec![], vec![], vec![60.0]] };
        let o = CutOptions { joint: Joint::Lip { w: 3.0, h: 4.0 }, gap: 0.15, labels: true, shell: None, rims: false, maps: false };
        let r = cut(&m, &plan, &o, &|_, _| {}).unwrap();
        assert_eq!(r.joints, 1);
        for p in &r.pieces {
            assert!(crate::tools::is_closed(&p.mesh), "piece {} not closed", p.number);
            let bvh = Bvh::build(&p.mesh);
            assert!(crate::check::self_intersections(&p.mesh, &bvh).is_empty(), "piece {} passes through itself", p.number);
        }
    }

    /// With the default settings (4 mm skin, 6 mm pins, thick walls at the joins) the pins
    /// must fit inside the thick wall: it used to come out just too thin and get none.
    #[test]
    fn default_hollow_settings_get_pins() {
        let m = crate::shapes::Shape::Box { radius: 0.0, steps: 1 }.generate(DVec3::new(257.0, 99.0, 400.0));
        let plan = Plan { cuts: [vec![], vec![], vec![200.0]] };
        let o = CutOptions { joint: Joint::Pins { d: 6.0, depth: 8.0 }, gap: 0.15, labels: true, shell: Some(4.0), rims: true, maps: false };
        let r = cut(&m, &plan, &o, &|_, _| {}).unwrap();
        assert!(r.joints >= 2, "{} pins", r.joints);
        // and the inside corners of the skin come out clean: no paper-thin folds
        for p in &r.pieces {
            let inp = crate::check::CheckInput { objects: vec![(1, "p".into(), p.mesh.clone())], loose_holes: vec![], hidden: vec![], csg_warnings: vec![], filament_names: vec!["a".into()], filament_materials: vec![], printer: crate::scene::Printer::default(), overhang_deg: 45.0 };
            let rr = crate::check::run(&inp);
            assert!(!rr.issues.iter().any(|i| i.title == "Walls too thin to print"), "piece {} has thin walls", p.number);
        }
    }

    /// A tall hollow box cut in two: the top piece should be flipped onto its closed end, and
    /// neither piece should be laid on its side (that puts a whole wall over nothing).
    #[test]
    fn hollow_box_pieces_print_closed_end_down() {
        let m = crate::shapes::Shape::Box { radius: 0.0, steps: 1 }.generate(DVec3::new(257.0, 99.0, 400.0));
        let plan = Plan { cuts: [vec![], vec![], vec![200.0]] };
        let o = CutOptions { joint: Joint::Pins { d: 5.0, depth: 6.0 }, gap: 0.15, labels: true, shell: Some(6.0), rims: true, maps: false };
        let r = cut(&m, &plan, &o, &|_, _| {}).unwrap();
        assert_eq!(r.pieces.len(), 2);
        for p in &r.pieces {
            let q = crate::tools::upright_or_flipped(&p.mesh);
            let flipped = q != glam::DQuat::IDENTITY;
            // piece 1 is the bottom (closed end already down), piece 2 the top
            assert_eq!(flipped, p.number == 2, "piece {}", p.number);
            let pm = p.mesh.transformed(&glam::DMat4::from_quat(q));
            let best = crate::tools::best_orientation(&pm);
            let after = pm.transformed(&glam::DMat4::from_quat(best)).bounds();
            assert!(after.size().z > 150.0, "piece {} laid down: {:?}", p.number, after.size());
        }
    }
}

#[cfg(test)]
mod map_tests {
    use super::*;

    fn check_errors(m: &Mesh) -> Vec<String> {
        let inp = crate::check::CheckInput { objects: vec![(1, "p".into(), m.clone())], loose_holes: vec![], hidden: vec![], csg_warnings: vec![], filament_names: vec!["a".into()], filament_materials: vec![], printer: crate::scene::Printer::default(), overhang_deg: 45.0 };
        crate::check::run(&inp).issues.iter().filter(|i| i.severity == crate::check::Severity::Error && !["Too tall", "Floating above the build plate", "Below the build plate", "Outside the print area"].contains(&i.title.as_str())).map(|i| i.title.clone()).collect()
    }

    #[test]
    fn pieces_get_maps() {
        let m = crate::shapes::Shape::Box { radius: 0.0, steps: 1 }.generate(DVec3::new(400.0, 120.0, 400.0));
        let plan = Plan { cuts: [vec![0.0], vec![], vec![200.0]] };
        for shell in [None, Some(6.0)] {
            let o = CutOptions { joint: Joint::Pins { d: 5.0, depth: 6.0 }, gap: 0.15, labels: true, shell, rims: shell.is_some(), maps: true };
            let r = cut(&m, &plan, &o, &|_, _| {}).unwrap();
            assert_eq!(r.pieces.len(), 4, "shell {shell:?}");
            assert_eq!(r.maps[0], 4, "shell {shell:?}: maps {:?}", r.maps);
            assert_eq!(r.layout.total(), 4);
            for p in &r.pieces {
                assert!(crate::tools::is_closed(&p.mesh), "shell {shell:?}: piece {} not closed", p.number);
                let errs = check_errors(&p.mesh);
                assert!(errs.is_empty(), "shell {shell:?}: piece {}: {errs:?}", p.number);
            }
        }
    }
}
