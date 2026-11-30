//! Hollowing big parts into a skin: a voxel distance field of the solid, and surfaces at a
//! chosen depth inside it (marching tetrahedra, so the result is always a closed surface,
//! even on messy scans where moving the surface inwards would tangle).

use crate::mesh::{Bvh, Mesh};
use glam::DVec3;
use std::collections::HashMap;

/// Distance (mm) from each voxel centre to the outside of the part; 0 outside.
pub struct Field {
    pub n: [usize; 3],
    pub origin: DVec3,
    pub h: f64,
    pub d: Vec<f32>,
}

impl Field {
    fn idx(&self, i: usize, j: usize, k: usize) -> usize {
        (k * self.n[1] + j) * self.n[0] + i
    }
    fn pos(&self, i: usize, j: usize, k: usize) -> DVec3 {
        self.origin + DVec3::new(i as f64 + 0.5, j as f64 + 0.5, k as f64 + 0.5) * self.h
    }
    pub fn max_depth(&self) -> f64 {
        self.d.iter().copied().fold(0.0f32, f32::max) as f64
    }
}

/// Voxel size that keeps the grid to roughly `budget` voxels, but no coarser than `finest`
/// allows for detail.
pub fn voxel_size(m: &Mesh, finest: f64, budget: f64) -> f64 {
    let s = m.bounds().size() + DVec3::splat(4.0);
    (s.x * s.y * s.z / budget).cbrt().max(finest)
}

pub fn distance_field(m: &Mesh, bvh: &Bvh, h: f64) -> Field {
    let b = m.bounds();
    let origin = b.min - DVec3::splat(2.0 * h);
    let size = b.size() + DVec3::splat(4.0 * h);
    let n = [(size.x / h).ceil() as usize, (size.y / h).ceil() as usize, (size.z / h).ceil() as usize];
    let total = n[0] * n[1] * n[2];
    const INF: f32 = 1e20;
    let mut f = vec![0f32; total];
    // inside/outside per voxel: one ray up each column, counting crossings
    let mut prev_col: Vec<bool> = vec![];
    for j in 0..n[1] {
        for i in 0..n[0] {
            // tiny offsets so rays don't run exactly along mesh edges
            let x = origin.x + (i as f64 + 0.5 + 0.0137) * h;
            let y = origin.y + (j as f64 + 0.5 + 0.0071) * h;
            let mut hits: Vec<f64> = vec![];
            let mut o = DVec3::new(x, y, origin.z - h);
            let mut skip = None;
            let mut travelled = 0.0;
            for _ in 0..512 {
                match bvh.raycast(m, o, DVec3::Z, skip) {
                    Some((t, tri)) => {
                        travelled += t;
                        hits.push(travelled);
                        o += DVec3::Z * (t + 1e-7);
                        travelled += 1e-7;
                        skip = Some(tri);
                    }
                    None => break,
                }
            }
            // drop near-duplicate hits (ray through a shared edge)
            hits.dedup_by(|a, b| (*a - *b).abs() < 1e-6);
            let col: Vec<bool> = if hits.len() % 2 == 1 {
                // couldn't tell: borrow the previous column
                if prev_col.len() == n[2] { prev_col.clone() } else { vec![false; n[2]] }
            } else {
                (0..n[2])
                    .map(|k| {
                        let z = origin.z + (k as f64 + 0.5) * h - (origin.z - h);
                        hits.iter().filter(|t| **t < z).count() % 2 == 1
                    })
                    .collect()
            };
            for k in 0..n[2] {
                if col[k] {
                    f[(k * n[1] + j) * n[0] + i] = INF;
                }
            }
            prev_col = col;
        }
    }
    // exact Euclidean distance transform (Felzenszwalb & Huttenlocher), one axis at a time
    let mut line = vec![0f32; *n.iter().max().unwrap()];
    let mut out = vec![0f32; line.len()];
    let mut v = vec![0usize; line.len()];
    let mut z = vec![0f32; line.len() + 1];
    for axis in 0..3 {
        let len = n[axis];
        let (a1, a2) = match axis {
            0 => (1, 2),
            1 => (0, 2),
            _ => (0, 1),
        };
        for p in 0..n[a1] {
            for q in 0..n[a2] {
                let at = |t: usize| -> usize {
                    let mut c = [0usize; 3];
                    c[axis] = t;
                    c[a1] = p;
                    c[a2] = q;
                    (c[2] * n[1] + c[1]) * n[0] + c[0]
                };
                for t in 0..len {
                    line[t] = f[at(t)];
                }
                dt1(&line[..len], &mut out[..len], &mut v, &mut z);
                for t in 0..len {
                    f[at(t)] = out[t];
                }
            }
        }
    }
    let d = f.iter().map(|s| if *s <= 0.0 { 0.0 } else { (s.sqrt() - 0.5).max(0.0) * h as f32 }).collect();
    Field { n, origin, h, d }
}

fn dt1(f: &[f32], d: &mut [f32], v: &mut [usize], z: &mut [f32]) {
    let n = f.len();
    let sect = |q: usize, p: usize| ((f[q] + (q * q) as f32) - (f[p] + (p * p) as f32)) / (2.0 * q as f32 - 2.0 * p as f32);
    let mut k = 0usize;
    v[0] = 0;
    z[0] = f32::NEG_INFINITY;
    z[1] = f32::INFINITY;
    for q in 1..n {
        let mut s = sect(q, v[k]);
        while s <= z[k] {
            k -= 1;
            s = sect(q, v[k]);
        }
        k += 1;
        v[k] = q;
        z[k] = s;
        z[k + 1] = f32::INFINITY;
    }
    k = 0;
    for q in 0..n {
        while z[k + 1] < q as f32 {
            k += 1;
        }
        let dq = q as f32 - v[k] as f32;
        d[q] = dq * dq + f[v[k]];
    }
}

/// The closed surface around everything at least `depth` mm inside the part, simplified to
/// about `target` triangles. Empty if nothing is that deep.
pub fn inner_solid(fl: &Field, depth: f64, target: usize) -> Mesh {
    let n = fl.n;
    let g = |i: usize, j: usize, k: usize| fl.d[fl.idx(i, j, k)] as f64 - depth;
    let mut m = Mesh::new();
    let mut edge_vert: HashMap<(usize, usize), u32> = HashMap::new();
    // cube corners and a consistent split into 6 tetrahedra round the main diagonal
    const C: [[usize; 3]; 8] = [[0, 0, 0], [1, 0, 0], [1, 1, 0], [0, 1, 0], [0, 0, 1], [1, 0, 1], [1, 1, 1], [0, 1, 1]];
    const T: [[usize; 4]; 6] = [[0, 6, 1, 2], [0, 6, 2, 3], [0, 6, 3, 7], [0, 6, 7, 4], [0, 6, 4, 5], [0, 6, 5, 1]];
    let gid = |i: usize, j: usize, k: usize| (k * n[1] + j) * n[0] + i;
    for k in 0..n[2] - 1 {
        for j in 0..n[1] - 1 {
            for i in 0..n[0] - 1 {
                let mut val = [0f64; 8];
                let mut any_in = false;
                let mut any_out = false;
                for c in 0..8 {
                    val[c] = g(i + C[c][0], j + C[c][1], k + C[c][2]);
                    if val[c].abs() < 1e-6 {
                        val[c] = 1e-6; // never exactly on the surface
                    }
                    if val[c] >= 0.0 {
                        any_in = true;
                    } else {
                        any_out = true;
                    }
                }
                if !(any_in && any_out) {
                    continue;
                }
                let ids: Vec<usize> = (0..8).map(|c| gid(i + C[c][0], j + C[c][1], k + C[c][2])).collect();
                let ps: Vec<DVec3> = (0..8).map(|c| fl.pos(i + C[c][0], j + C[c][1], k + C[c][2])).collect();
                for t in &T {
                    let inside: Vec<usize> = t.iter().copied().filter(|&c| val[c] >= 0.0).collect();
                    let outside: Vec<usize> = t.iter().copied().filter(|&c| val[c] < 0.0).collect();
                    if inside.is_empty() || outside.is_empty() {
                        continue;
                    }
                    let mut vert = |a: usize, b: usize, m: &mut Mesh| -> u32 {
                        let key = (ids[a].min(ids[b]), ids[a].max(ids[b]));
                        *edge_vert.entry(key).or_insert_with(|| {
                            let (va, vb) = (val[a], val[b]);
                            let s = (va / (va - vb)).clamp(0.0, 1.0);
                            m.add_vert(ps[a] + (ps[b] - ps[a]) * s)
                        })
                    };
                    let cin = inside.iter().map(|&c| ps[c]).sum::<DVec3>() / inside.len() as f64;
                    let cout = outside.iter().map(|&c| ps[c]).sum::<DVec3>() / outside.len() as f64;
                    let outward = cout - cin;
                    let emit = |a: u32, b: u32, c: u32, m: &mut Mesh| {
                        if a == b || b == c || a == c {
                            return;
                        }
                        let (pa, pb, pc) = (m.verts[a as usize], m.verts[b as usize], m.verts[c as usize]);
                        if (pb - pa).cross(pc - pa).dot(outward) >= 0.0 {
                            m.add_tri(a, b, c);
                        } else {
                            m.add_tri(a, c, b);
                        }
                    };
                    match (inside.len(), outside.len()) {
                        (1, 3) => {
                            let a = inside[0];
                            let (p, q, r) = (vert(a, outside[0], &mut m), vert(a, outside[1], &mut m), vert(a, outside[2], &mut m));
                            emit(p, q, r, &mut m);
                        }
                        (3, 1) => {
                            let a = outside[0];
                            let (p, q, r) = (vert(inside[0], a, &mut m), vert(inside[1], a, &mut m), vert(inside[2], a, &mut m));
                            emit(p, q, r, &mut m);
                        }
                        (2, 2) => {
                            let (a, b) = (inside[0], inside[1]);
                            let (c, d) = (outside[0], outside[1]);
                            let (p0, p1, p2, p3) = (vert(a, c, &mut m), vert(a, d, &mut m), vert(b, d, &mut m), vert(b, c, &mut m));
                            emit(p0, p1, p2, &mut m);
                            emit(p0, p2, p3, &mut m);
                        }
                        _ => {}
                    }
                }
            }
        }
    }
    if m.tris.is_empty() {
        return m;
    }
    // reduce the triangle count, but only keep a result that's still a clean closed surface
    let mut out = m.clone();
    if target > 0 && m.tris.len() > target {
        // the first clean result; one with no folds is better still, so look a little further
        let mut t = target;
        let mut first: Option<Mesh> = None;
        while t < m.tris.len() / 2 {
            let mut s = crate::bigprint::simplify(&m, t);
            drop_duplicate_faces(&mut s);
            if crate::tools::is_closed(&s) && manifold_edges(&s) {
                if fold_vertices(&s).is_empty() {
                    first = Some(s);
                    break;
                }
                if first.is_none() {
                    first = Some(s);
                } else {
                    break;
                }
            }
            t *= 2;
        }
        if let Some(s) = first {
            out = s;
        }
    }
    // the voxel grid leaves little terraces; smooth them out (Taubin, so it doesn't shrink)
    let before = out.verts.clone();
    taubin_masked(&mut out, 6, None);
    // where smoothing folded or crumpled the surface, put it back as it was
    unfold(&mut out, Some(&before));
    restore_bad(&mut out, &before);
    crate::shapes::orient_outward(&mut out);
    out
}

/// Put back (from `before`) the vertices around any fold or place where the surface passes
/// through itself, widening the patch until it's clean.
pub(crate) fn restore_bad(m: &mut Mesh, before: &[DVec3]) {
    let mut nb: Vec<Vec<u32>> = vec![vec![]; m.verts.len()];
    for t in &m.tris {
        for k in 0..3 {
            let (a, c) = (t[k], t[(k + 1) % 3]);
            if !nb[a as usize].contains(&c) {
                nb[a as usize].push(c);
            }
            if !nb[c as usize].contains(&a) {
                nb[c as usize].push(a);
            }
        }
    }
    let mut ring = 1;
    for _ in 0..6 {
        let mut bad: Vec<u32> = fold_vertices(m);
        let bvh = crate::mesh::Bvh::build(m);
        for t in crate::check::self_intersections(m, &bvh) {
            bad.extend(m.tris[t as usize]);
        }
        if bad.is_empty() {
            return;
        }
        let mut mark = vec![false; m.verts.len()];
        let mut front: Vec<u32> = bad;
        for _ in 0..=ring {
            let mut next = vec![];
            for v in front {
                if !mark[v as usize] {
                    mark[v as usize] = true;
                    next.extend(nb[v as usize].iter().copied());
                }
            }
            front = next;
        }
        for (v, &k) in mark.iter().enumerate() {
            if k {
                m.verts[v] = before[v];
            }
        }
        ring += 1;
    }
}

/// Edges where the surface folds back on itself: the two triangles on it face (nearly)
/// opposite ways, leaving a paper-thin fin that can't print and confuses the print check.
pub(crate) fn fold_vertices(m: &Mesh) -> Vec<u32> {
    let normals: Vec<DVec3> = (0..m.tris.len()).map(|t| m.tri_normal_area(t).0).collect();
    let mut edge: HashMap<(u32, u32), u32> = HashMap::new();
    let mut out = vec![];
    for (ti, t) in m.tris.iter().enumerate() {
        for k in 0..3 {
            let (a, b) = (t[k], t[(k + 1) % 3]);
            let key = if a < b { (a, b) } else { (b, a) };
            if let Some(&o) = edge.get(&key) {
                if normals[o as usize].dot(normals[ti]) < -0.5 {
                    out.extend([a, b]);
                    let ot = m.tris[o as usize];
                    out.extend(ot.iter().copied());
                    out.extend(t.iter().copied());
                }
            } else {
                edge.insert(key, ti as u32);
            }
        }
    }
    out.sort_unstable();
    out.dedup();
    out
}

/// Take the folds out of a surface: put the vertices around each fold back where they were
/// before smoothing (when that's known), otherwise relax them towards their neighbours.
pub(crate) fn unfold(m: &mut Mesh, before: Option<&[DVec3]>) {
    let mut nb: Vec<Vec<u32>> = vec![];
    for round in 0..12 {
        let bad = fold_vertices(m);
        if bad.is_empty() {
            return;
        }
        match before {
            Some(b) if round < 4 && b.len() == m.verts.len() => {
                for &v in &bad {
                    m.verts[v as usize] = b[v as usize];
                }
            }
            _ => {
                if nb.is_empty() {
                    nb = vec![vec![]; m.verts.len()];
                    for t in &m.tris {
                        for k in 0..3 {
                            let (a, c) = (t[k], t[(k + 1) % 3]);
                            if !nb[a as usize].contains(&c) {
                                nb[a as usize].push(c);
                            }
                            if !nb[c as usize].contains(&a) {
                                nb[c as usize].push(a);
                            }
                        }
                    }
                }
                let old = m.verts.clone();
                for &v in &bad {
                    let n = &nb[v as usize];
                    if !n.is_empty() {
                        m.verts[v as usize] = n.iter().map(|&j| old[j as usize]).sum::<DVec3>() / n.len() as f64;
                    }
                }
            }
        }
    }
}

/// The part as a skin `t` mm thick: everything deeper than that is taken out. Parts
/// thinner than two skins stay solid.
pub fn shell(m: &Mesh, t: f64) -> Result<Mesh, String> {
    let bvh = Bvh::build(m);
    let h = voxel_size(m, (t / 3.0).max(0.5), 2.5e7);
    let f = distance_field(m, &bvh, h);
    if f.max_depth() < t + h {
        return Ok(m.clone());
    }
    let inner = inner_solid(&f, t, 150_000);
    if inner.tris.is_empty() {
        return Ok(m.clone());
    }
    let r = crate::csg::combine(&[m.clone()], &[inner]);
    if r.mesh.tris.is_empty() {
        return Err("Couldn't make the skin. Try Tidy up first, or a thicker skin.".into());
    }
    Ok(r.mesh)
}

/// Taubin smoothing that leaves the `pinned` vertices where they are.
pub(crate) fn taubin_masked(m: &mut Mesh, rounds: usize, pinned: Option<&[bool]>) {
    let n = m.verts.len();
    let mut nb: Vec<Vec<u32>> = vec![vec![]; n];
    for t in &m.tris {
        for k in 0..3 {
            let (a, b) = (t[k], t[(k + 1) % 3]);
            if !nb[a as usize].contains(&b) {
                nb[a as usize].push(b);
            }
            if !nb[b as usize].contains(&a) {
                nb[b as usize].push(a);
            }
        }
    }
    for r in 0..rounds * 2 {
        let f = if r % 2 == 0 { 0.5 } else { -0.53 };
        let old = m.verts.clone();
        for i in 0..n {
            if nb[i].is_empty() || pinned.map(|p| p[i]).unwrap_or(false) {
                continue;
            }
            let avg = nb[i].iter().map(|&j| old[j as usize]).sum::<DVec3>() / nb[i].len() as f64;
            m.verts[i] = old[i] + (avg - old[i]) * f;
        }
    }
}

/// Remove faces that appear twice (both copies when they face opposite ways).
fn drop_duplicate_faces(m: &mut Mesh) {
    let mut seen: HashMap<[u32; 3], usize> = HashMap::new();
    for t in &m.tris {
        let mut k = *t;
        k.sort();
        *seen.entry(k).or_insert(0) += 1;
    }
    if seen.values().all(|c| *c == 1) {
        return;
    }
    let keep: Vec<usize> = (0..m.tris.len())
        .filter(|&i| {
            let mut k = m.tris[i];
            k.sort();
            seen[&k] == 1
        })
        .collect();
    m.tris = keep.iter().map(|&i| m.tris[i]).collect();
    m.colors = keep.iter().map(|&i| m.colors[i]).collect();
    m.compact();
}

/// Every edge has exactly two faces.
fn manifold_edges(m: &Mesh) -> bool {
    let mut e: HashMap<(u32, u32), u8> = HashMap::new();
    for t in &m.tris {
        for k in 0..3 {
            let (a, b) = (t[k], t[(k + 1) % 3]);
            let c = e.entry((a.min(b), a.max(b))).or_insert(0);
            *c += 1;
            if *c > 2 {
                return false;
            }
        }
    }
    e.values().all(|c| *c == 2)
}

/// A skin `t` thick, but `rim_t` thick within `rim_half` of each cut plane (axis, position),
/// so joints can sit inside the wall.
pub fn shell_with_rims(m: &Mesh, t: f64, rim_t: f64, rim_half: f64, planes: &[(usize, f64)]) -> Result<Mesh, String> {
    if planes.is_empty() || rim_t <= t {
        return shell(m, t);
    }
    let bvh = Bvh::build(m);
    let h = voxel_size(m, (t / 3.0).max(0.5), 2.5e7);
    let f = distance_field(m, &bvh, h);
    if f.max_depth() < t + h {
        return Ok(m.clone());
    }
    let thin = inner_solid(&f, t, 150_000);
    if thin.tris.is_empty() {
        return Ok(m.clone());
    }
    let thick = inner_solid(&f, rim_t, 150_000);
    let b = m.bounds();
    let (lo, hi) = (b.min - DVec3::splat(10.0), b.max + DVec3::splat(10.0));
    let slab = |grow: f64| -> Vec<Mesh> {
        planes
            .iter()
            .map(|&(a, at)| {
                let (mut l, mut u) = (lo, hi);
                l[a] = at - rim_half - grow;
                u[a] = at + rim_half + grow;
                crate::parts::cube(l, u)
            })
            .collect()
    };
    let slabs = slab(0.0);
    // the hollow is the deep inside, minus the part of the cut bands that isn't deep enough
    // for the thick rim: thin − (band − thick). Only differences, which the CSG handles best.
    let band = crate::csg::combine(&slabs, &[]).mesh;
    let shallow = if thick.tris.is_empty() { band } else { crate::csg::combine(&[band], &[thick]).mesh };
    match crate::csg::minus_difference(m, &thin, &[shallow]) {
        Ok(r) if !r.tris.is_empty() => Ok(r),
        _ => shell(m, t),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn distance_field_of_a_box_and_its_inner_surface() {
        let m = crate::parts::cube(DVec3::ZERO, DVec3::new(60.0, 40.0, 30.0));
        let bvh = Bvh::build(&m);
        let f = distance_field(&m, &bvh, 1.0);
        // deepest point is the middle of the thinnest direction: 15 mm
        assert!((f.max_depth() - 15.0).abs() < 1.5, "{}", f.max_depth());
        let inner = inner_solid(&f, 4.0, 0);
        assert!(crate::tools::is_closed(&inner));
        let b = inner.bounds();
        // about 4 mm in from every side
        assert!((b.min.x - 4.0).abs() < 1.2 && (b.max.z - 26.0).abs() < 1.2, "{:?}", b);
        let v = inner.volume();
        let want = 52.0 * 32.0 * 22.0;
        assert!((v - want).abs() / want < 0.1, "{v} vs {want}");
    }

    #[test]
    fn thin_parts_have_no_inside() {
        let m = crate::parts::cube(DVec3::ZERO, DVec3::new(60.0, 60.0, 6.0));
        let bvh = Bvh::build(&m);
        let f = distance_field(&m, &bvh, 1.0);
        assert!(inner_solid(&f, 4.0, 0).tris.is_empty());
    }
}
