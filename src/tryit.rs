//! Try it: see whether a design works before it's printed.
//!
//! The design is taken apart into its separate solid pieces (a print-in-place hinge is two,
//! a set of gears on a base is three…). Then, working only from the shapes:
//!
//! * pieces that sit so close they'd print stuck together are found,
//! * the joints between pieces are found (a pin in a hole, a ring in a groove, a ball in a
//!   cup) and each one is turned as far as it goes, and
//! * pieces that can slide or lift off are slid until they stop or come free.
//!
//! Moving one piece pushes the others it touches round their own joints, so a gear turns the
//! gear it meshes with. Nothing here knows about gravity, springs or how strong the plastic
//! is: it answers "can it move, how far, and what stops it".

use crate::mesh::{closest_on_tri, Aabb, Mesh};
use glam::{DMat3, DMat4, DVec3};
use rayon::prelude::*;
use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

/// Surfaces closer than this count as touching.
const TOUCH: f64 = 0.02;
/// How deep two pieces must cut into each other before it counts as a collision (mm).
const TOL: f64 = 0.01;
/// How far apart two pieces can be and still be looked at as a possible joint (mm).
const NEAR: f64 = 1.5;

// ------------------------------------------------------------------ triangle tree

struct Node {
    b: Aabb,
    left: u32,
    right: u32,
    first: u32,
    count: u32,
}

/// Bounding-box tree over a piece's triangles, for piece-against-piece tests.
pub struct Tree {
    nodes: Vec<Node>,
    /// triangle corners, in tree order
    tris: Vec<[DVec3; 3]>,
    /// tree slot → triangle number in the piece's mesh
    order: Vec<u32>,
}

impl Tree {
    pub fn build(m: &Mesh) -> Tree {
        let n = m.tris.len();
        let mut order: Vec<u32> = (0..n as u32).collect();
        let cents: Vec<DVec3> = (0..n).map(|t| m.tri_centroid(t)).collect();
        let tb: Vec<Aabb> = (0..n)
            .map(|t| {
                let mut b = Aabb::empty();
                for p in m.tri_points(t) {
                    b.grow(p);
                }
                b
            })
            .collect();
        let mut nodes = Vec::with_capacity(n / 2 + 1);
        fn rec(nodes: &mut Vec<Node>, order: &mut [u32], start: usize, cents: &[DVec3], tb: &[Aabb]) -> u32 {
            let mut b = Aabb::empty();
            let mut cb = Aabb::empty();
            for &t in order.iter() {
                b = b.union(&tb[t as usize]);
                cb.grow(cents[t as usize]);
            }
            let id = nodes.len() as u32;
            nodes.push(Node { b, left: 0, right: 0, first: start as u32, count: order.len() as u32 });
            if order.len() <= 4 {
                return id;
            }
            let s = cb.size();
            let axis = if s.x >= s.y && s.x >= s.z { 0 } else if s.y >= s.z { 1 } else { 2 };
            let mid = order.len() / 2;
            order.select_nth_unstable_by(mid, |a, b| cents[*a as usize][axis].total_cmp(&cents[*b as usize][axis]));
            let (l, r) = order.split_at_mut(mid);
            let li = rec(nodes, l, start, cents, tb);
            let ri = rec(nodes, r, start + mid, cents, tb);
            let nd = &mut nodes[id as usize];
            nd.left = li;
            nd.right = ri;
            nd.count = 0;
            id
        }
        if n > 0 {
            rec(&mut nodes, &mut order, 0, &cents, &tb);
        }
        let tris = order.iter().map(|&t| m.tri_points(t as usize)).collect();
        Tree { nodes, tris, order }
    }

    /// Distance from `p` to the surface, or `max` if it is further than that.
    pub fn dist(&self, p: DVec3, max: f64) -> f64 {
        self.closest(p, max).map(|c| c.distance(p)).unwrap_or(max)
    }

    /// The nearest point of the surface to `p`, if there is one within `max`.
    pub fn closest(&self, p: DVec3, max: f64) -> Option<DVec3> {
        let mut best = max;
        let mut at = None;
        if self.nodes.is_empty() {
            return None;
        }
        let mut stack = vec![0u32];
        while let Some(ni) = stack.pop() {
            let n = &self.nodes[ni as usize];
            let d = (n.b.min - p).max(p - n.b.max).max(DVec3::ZERO).length();
            if d >= best {
                continue;
            }
            if n.count > 0 {
                for t in &self.tris[n.first as usize..(n.first + n.count) as usize] {
                    let c = closest_on_tri(p, t[0], t[1], t[2]);
                    let d = c.distance(p);
                    if d < best {
                        best = d;
                        at = Some(c);
                    }
                }
            } else {
                stack.push(n.left);
                stack.push(n.right);
            }
        }
        at
    }
}

fn xform_box(b: &Aabb, m: &DMat4) -> Aabb {
    let mut o = Aabb::empty();
    for k in 0..8 {
        let p = DVec3::new(if k & 1 == 0 { b.min.x } else { b.max.x }, if k & 2 == 0 { b.min.y } else { b.max.y }, if k & 4 == 0 { b.min.z } else { b.max.z });
        o.grow(m.transform_point3(p));
    }
    o
}

fn box_gap(a: &Aabb, b: &Aabb) -> f64 {
    (a.min - b.max).max(b.min - a.max).max(DVec3::ZERO).length()
}

/// Walk every pair of triangles (one from each tree) whose boxes come within `margin`.
/// `rel` takes b's points into a's frame. `f(a slot, b slot, b triangle in a's frame)`
/// returns true to stop early; the walk then returns true.
fn walk(a: &Tree, b: &Tree, rel: &DMat4, margin: f64, f: &mut dyn FnMut(usize, usize, &[DVec3; 3]) -> bool) -> bool {
    if a.nodes.is_empty() || b.nodes.is_empty() {
        return false;
    }
    let ident = rel.abs_diff_eq(DMat4::IDENTITY, 1e-12);
    let mut bbox: Vec<Option<Aabb>> = vec![None; b.nodes.len()];
    let mut stack = vec![(0u32, 0u32)];
    while let Some((na, nb)) = stack.pop() {
        let an = &a.nodes[na as usize];
        let bn = &b.nodes[nb as usize];
        let bb = *bbox[nb as usize].get_or_insert_with(|| if ident { bn.b } else { xform_box(&bn.b, rel) });
        if box_gap(&an.b, &bb) > margin {
            continue;
        }
        if an.count > 0 && bn.count > 0 {
            for j in bn.first as usize..(bn.first + bn.count) as usize {
                let q = b.tris[j];
                let q = if ident { q } else { [rel.transform_point3(q[0]), rel.transform_point3(q[1]), rel.transform_point3(q[2])] };
                for i in an.first as usize..(an.first + an.count) as usize {
                    if f(i, j, &q) {
                        return true;
                    }
                }
            }
        } else if bn.count > 0 || (an.count == 0 && an.b.size().length_squared() >= bb.size().length_squared()) {
            stack.push((an.left, nb));
            stack.push((an.right, nb));
        } else {
            stack.push((na, bn.left));
            stack.push((na, bn.right));
        }
    }
    false
}

// ------------------------------------------------------------------ triangle tests

/// Do two triangles cut through each other by more than `tol`? Faces that only touch or
/// slide along each other don't count.
pub fn tri_hit(p: &[DVec3; 3], q: &[DVec3; 3], tol: f64) -> bool {
    let n2 = (q[1] - q[0]).cross(q[2] - q[0]);
    let l2 = n2.length();
    if l2 < 1e-14 {
        return false;
    }
    let n2 = n2 / l2;
    let dp = [n2.dot(p[0] - q[0]), n2.dot(p[1] - q[0]), n2.dot(p[2] - q[0])];
    if dp[0].max(dp[1]).max(dp[2]) <= tol || dp[0].min(dp[1]).min(dp[2]) >= -tol {
        return false;
    }
    let n1 = (p[1] - p[0]).cross(p[2] - p[0]);
    let l1 = n1.length();
    if l1 < 1e-14 {
        return false;
    }
    let n1 = n1 / l1;
    let dq = [n1.dot(q[0] - p[0]), n1.dot(q[1] - p[0]), n1.dot(q[2] - p[0])];
    if dq[0].max(dq[1]).max(dq[2]) <= tol || dq[0].min(dq[1]).min(dq[2]) >= -tol {
        return false;
    }
    let d = n1.cross(n2);
    let ld = d.length();
    if ld < 1e-9 {
        return false;
    }
    let d = d / ld;
    // where each triangle crosses the other's plane, measured along the line the planes share
    fn span(v: &[DVec3; 3], dist: &[f64; 3], d: DVec3) -> (f64, f64) {
        let s = [dist[0] >= 0.0, dist[1] >= 0.0, dist[2] >= 0.0];
        let lone = if s[0] == s[1] { 2 } else if s[0] == s[2] { 1 } else { 0 };
        let (b, c) = ((lone + 1) % 3, (lone + 2) % 3);
        let t = |i: usize, j: usize| {
            let (pi, pj) = (d.dot(v[i]), d.dot(v[j]));
            let den = dist[i] - dist[j];
            if den.abs() < 1e-14 { pi } else { pi + (pj - pi) * dist[i] / den }
        };
        let (t1, t2) = (t(lone, b), t(lone, c));
        (t1.min(t2), t1.max(t2))
    }
    let (a0, a1) = span(p, &dp, d);
    let (b0, b1) = span(q, &dq, d);
    a1.min(b1) - a0.max(b0) > tol
}

fn seg_seg(p1: DVec3, q1: DVec3, p2: DVec3, q2: DVec3) -> f64 {
    let (d1, d2, r) = (q1 - p1, q2 - p2, p1 - p2);
    let (a, e, f) = (d1.length_squared(), d2.length_squared(), d2.dot(r));
    let (s, t);
    if a <= 1e-18 && e <= 1e-18 {
        return r.length();
    }
    if a <= 1e-18 {
        s = 0.0;
        t = (f / e).clamp(0.0, 1.0);
    } else {
        let c = d1.dot(r);
        if e <= 1e-18 {
            t = 0.0;
            s = (-c / a).clamp(0.0, 1.0);
        } else {
            let b = d1.dot(d2);
            let den = a * e - b * b;
            let mut s0 = if den > 1e-18 { ((b * f - c * e) / den).clamp(0.0, 1.0) } else { 0.0 };
            let mut t0 = (b * s0 + f) / e;
            if t0 < 0.0 {
                t0 = 0.0;
                s0 = (-c / a).clamp(0.0, 1.0);
            } else if t0 > 1.0 {
                t0 = 1.0;
                s0 = ((b - c) / a).clamp(0.0, 1.0);
            }
            s = s0;
            t = t0;
        }
    }
    (p1 + d1 * s).distance(p2 + d2 * t)
}

/// Smallest distance between two triangles (0 if they cross).
pub fn tri_dist(p: &[DVec3; 3], q: &[DVec3; 3]) -> f64 {
    if tri_hit(p, q, 1e-9) {
        return 0.0;
    }
    let mut d = f64::INFINITY;
    for i in 0..3 {
        d = d.min(closest_on_tri(p[i], q[0], q[1], q[2]).distance(p[i]));
        d = d.min(closest_on_tri(q[i], p[0], p[1], p[2]).distance(q[i]));
        for j in 0..3 {
            d = d.min(seg_seg(p[i], p[(i + 1) % 3], q[j], q[(j + 1) % 3]));
        }
    }
    d
}

// ------------------------------------------------------------------ pieces

/// One separate solid body.
pub struct Piece {
    /// the object it belongs to
    pub object: u64,
    pub name: String,
    /// world space, where it sits in the design
    pub mesh: Mesh,
    pub bounds: Aabb,
    /// the object's own X, Y and Z directions (it may have been turned)
    pub axes: [DVec3; 3],
    pub volume: f64,
    tree: Tree,
}

impl Piece {
    fn new(object: u64, name: String, mesh: Mesh, axes: [DVec3; 3]) -> Piece {
        let tree = Tree::build(&mesh);
        Piece { object, name, bounds: mesh.bounds(), volume: mesh.volume().abs(), mesh, axes, tree }
    }
}

/// Do two pieces cut into each other with these placements? `out` collects the triangles
/// (a's, b's) that do; without it the test stops at the first one.
fn hit(a: &Piece, ta: &DMat4, b: &Piece, tb: &DMat4, out: Option<&mut Vec<(u32, u32)>>) -> bool {
    let rel = ta.inverse() * *tb;
    match out {
        None => walk(&a.tree, &b.tree, &rel, 0.0, &mut |i, _, q| tri_hit(&a.tree.tris[i], q, TOL)),
        Some(v) => {
            walk(&a.tree, &b.tree, &rel, 0.0, &mut |i, j, q| {
                if v.len() < 400 && tri_hit(&a.tree.tris[i], q, TOL) {
                    v.push((a.tree.order[i], b.tree.order[j]));
                }
                false
            });
            !v.is_empty()
        }
    }
}

/// Smallest gap between two pieces where they sit (up to `cap`), and the triangles of each
/// that are closer than `mark` (the spots to show).
fn gap(a: &Piece, b: &Piece, cap: f64, mark: f64) -> (f64, Vec<u32>, Vec<u32>) {
    let mut best = f64::INFINITY;
    let (mut ta, mut tb): (HashSet<u32>, HashSet<u32>) = Default::default();
    walk(&a.tree, &b.tree, &DMat4::IDENTITY, cap, &mut |i, j, q| {
        let d = tri_dist(&a.tree.tris[i], q);
        if d < cap {
            best = best.min(d);
            if d < mark && ta.len() < 3000 {
                ta.insert(a.tree.order[i]);
                tb.insert(b.tree.order[j]);
            }
        }
        false
    });
    let sorted = |s: HashSet<u32>| {
        let mut v: Vec<u32> = s.into_iter().collect();
        v.sort_unstable();
        v
    };
    (best, sorted(ta), sorted(tb))
}

fn sub_mesh(m: &Mesh, ids: &[u32], want: u32) -> Mesh {
    let mut out = Mesh::new();
    let mut map = vec![u32::MAX; m.verts.len()];
    for (t, tri) in m.tris.iter().enumerate() {
        if ids[t] != want {
            continue;
        }
        let mut nt = [0u32; 3];
        for k in 0..3 {
            let v = tri[k] as usize;
            if map[v] == u32::MAX {
                map[v] = out.verts.len() as u32;
                out.verts.push(m.verts[v]);
            }
            nt[k] = map[v];
        }
        out.tris.push(nt);
        out.colors.push(m.colors.get(t).copied().unwrap_or(0));
    }
    out
}

/// Split a mesh into its separate solid bodies. Hollows go with the body they're inside,
/// and bodies that touch or overlap count as one (they print as one).
pub fn bodies(mesh: &Mesh) -> Vec<Mesh> {
    let mut m = mesh.clone();
    m.weld(1e-6);
    let (ids, n) = m.components();
    if n <= 1 {
        return vec![m];
    }
    let parts: Vec<Mesh> = (0..n as u32).map(|c| sub_mesh(&m, &ids, c)).collect();
    let vols: Vec<f64> = parts.iter().map(|p| p.volume()).collect();
    let bounds: Vec<Aabb> = parts.iter().map(|p| p.bounds()).collect();
    let mut parent: Vec<usize> = (0..n).collect();
    fn find(p: &mut [usize], mut x: usize) -> usize {
        while p[x] != x {
            p[x] = p[p[x]];
            x = p[x];
        }
        x
    }
    let inside_box = |i: usize, o: usize| bounds[i].min.cmpge(bounds[o].min - 1e-6).all() && bounds[i].max.cmple(bounds[o].max + 1e-6).all();
    // a hollow (inside-out shell) belongs to the smallest body around it
    for i in 0..n {
        if vols[i] >= 0.0 || parts[i].verts.is_empty() {
            continue;
        }
        let p = parts[i].verts[0];
        let host = (0..n)
            .filter(|&o| o != i && vols[o] > 0.0 && inside_box(i, o) && crate::check::point_inside(&parts[o], p))
            .min_by(|&a, &b| vols[a].total_cmp(&vols[b]));
        if let Some(h) = host {
            let (a, b) = (find(&mut parent, i), find(&mut parent, h));
            parent[a] = b;
        }
    }
    // bodies that touch or run into each other are one piece
    let trees: Vec<Tree> = parts.iter().map(Tree::build).collect();
    for i in 0..n {
        for o in i + 1..n {
            if box_gap(&bounds[i], &bounds[o]) > TOUCH || find(&mut parent, i) == find(&mut parent, o) {
                continue;
            }
            let touching = walk(&trees[i], &trees[o], &DMat4::IDENTITY, TOUCH, &mut |a, _, q| tri_dist(&trees[i].tris[a], q) <= TOUCH);
            let buried = || {
                (vols[i] > 0.0 && vols[o] > 0.0)
                    && ((inside_box(i, o) && crate::check::point_inside(&parts[o], parts[i].verts[0])) || (inside_box(o, i) && crate::check::point_inside(&parts[i], parts[o].verts[0])))
            };
            if touching || buried() {
                let (a, b) = (find(&mut parent, i), find(&mut parent, o));
                parent[a] = b;
            }
        }
    }
    let mut out: Vec<(usize, Mesh)> = vec![];
    for (i, part) in parts.iter().enumerate() {
        let r = find(&mut parent, i);
        match out.iter_mut().find(|(k, _)| *k == r) {
            Some((_, m)) => m.append(part),
            None => out.push((r, part.clone())),
        }
    }
    let mut out: Vec<Mesh> = out.into_iter().map(|(_, m)| m).collect();
    out.sort_by(|a, b| b.volume().abs().total_cmp(&a.volume().abs()));
    out
}

// ------------------------------------------------------------------ joints and motion

/// One way a piece can move.
#[derive(Clone, Copy, Debug)]
pub enum Joint {
    /// turns about a line through `pivot` along `axis`; measured in degrees
    Turn { pivot: DVec3, axis: DVec3 },
    /// slides along `dir`; measured in mm
    Slide { dir: DVec3 },
}

impl Joint {
    pub fn at(&self, q: f64) -> DMat4 {
        match *self {
            Joint::Turn { pivot, axis } => DMat4::from_translation(pivot) * DMat4::from_axis_angle(axis, q.to_radians()) * DMat4::from_translation(-pivot),
            Joint::Slide { dir } => DMat4::from_translation(dir * q),
        }
    }
    pub fn is_turn(&self) -> bool {
        matches!(self, Joint::Turn { .. })
    }
}

/// What a piece ran into at the end of its travel.
#[derive(Clone, Debug)]
pub struct Stop {
    /// the piece in the way
    pub piece: usize,
    /// the moving piece that touched it
    pub mover: usize,
    /// triangles of `piece` at the touching spot
    pub tris: Vec<u32>,
}

/// Where everything that moved is, at one point along a motion.
#[derive(Clone, Debug)]
pub struct Frame {
    pub q: f64,
    pub poses: Vec<(usize, DMat4)>,
}

/// A moving part: what moves, how, how far, and what stops it.
#[derive(Clone, Debug)]
pub struct Motion {
    /// the piece that is moved (the one to click)
    pub piece: usize,
    /// the piece it turns on (turning joints only)
    pub partner: Option<usize>,
    pub joint: Joint,
    /// travel either side of where it sits now: `lo` ≤ 0 ≤ `hi` (degrees or mm)
    pub lo: f64,
    pub hi: f64,
    /// turns all the way round
    pub full: bool,
    /// sliding: it comes right off at this end
    pub free_lo: bool,
    pub free_hi: bool,
    pub stop_lo: Option<Stop>,
    pub stop_hi: Option<Stop>,
    /// a linkage that can reach no further at this end (nothing is in the way: the rods are
    /// simply at full stretch)
    pub lock_lo: bool,
    pub lock_hi: bool,
    /// every step of the travel, lowest first
    pub frames: Vec<Frame>,
    /// pieces fixed to the moving one that go with it
    pub carried: Vec<usize>,
    /// other pieces it pushes round as it goes
    pub driven: Vec<usize>,
}

impl Motion {
    /// The frame nearest to `q`.
    pub fn frame(&self, q: f64) -> Option<&Frame> {
        self.frames.iter().min_by(|a, b| (a.q - q).abs().total_cmp(&(b.q - q).abs()))
    }

    /// How many turns another piece makes (minus = the other way) while this one goes all the
    /// way round. None for a piece that doesn't keep turning, like a rod or a rocking lever.
    pub fn turns_of(&self, piece: usize) -> Option<f64> {
        let Joint::Turn { axis, .. } = self.joint else { return None };
        if !self.full {
            return None;
        }
        let u = axis.any_orthonormal_vector();
        let w = axis.cross(u);
        let (mut turned, mut last, mut back) = (0.0f64, 0.0f64, 0.0f64);
        let mut pts: Vec<(f64, f64)> = vec![];
        for f in &self.frames {
            let Some((_, pose)) = f.poses.iter().find(|p| p.0 == piece) else { continue };
            let d = pose.transform_vector3(u);
            if d.dot(axis).abs() > 0.05 {
                return None; // turns about some other line
            }
            let a = d.dot(w).atan2(d.dot(u)).to_degrees();
            let step = (a - last + 540.0).rem_euclid(360.0) - 180.0;
            last = a;
            if turned.abs() > 1.0 && step * turned < 0.0 {
                back += step.abs();
            }
            turned += step;
            // leave out the start, where the play between the teeth is being taken up
            if f.q >= 60.0 {
                pts.push((f.q, turned));
            }
        }
        if back > 1.0 || turned.abs() < 1.0 || pts.len() < 10 {
            return None;
        }
        // the slope of a straight line through the points
        let n = pts.len() as f64;
        let (mx, my) = (pts.iter().map(|p| p.0).sum::<f64>() / n, pts.iter().map(|p| p.1).sum::<f64>() / n);
        let slope = pts.iter().map(|p| (p.0 - mx) * (p.1 - my)).sum::<f64>() / pts.iter().map(|p| (p.0 - mx).powi(2)).sum::<f64>();
        Some(slope)
    }
}

/// Two pieces that are closer than they should be.
#[derive(Clone, Debug)]
pub struct Close {
    pub a: usize,
    pub b: usize,
    /// mm between them at the closest spot (0 = they run into each other)
    pub gap: f64,
    pub overlap: bool,
    /// both are part of the same object, so they print together in one go
    pub same_object: bool,
    pub tris_a: Vec<u32>,
    pub tris_b: Vec<u32>,
}

pub struct Report {
    pub pieces: Vec<Piece>,
    pub close: Vec<Close>,
    pub motions: Vec<Motion>,
    /// pieces that aren't held by anything (they just sit on the plate)
    pub loose: Vec<usize>,
    /// the gaps used: closer than `stuck` prints stuck together, closer than `tight` may be stiff
    pub stuck_gap: f64,
    pub tight_gap: f64,
    /// too much to work through (shown to the user)
    pub skipped: Option<String>,
}

pub struct Input {
    /// (object id, name, world mesh, the object's own axes)
    pub objects: Vec<(u64, String, Mesh, [DVec3; 3])>,
    pub stuck_gap: f64,
    pub tight_gap: f64,
}

impl Input {
    /// Everything visible and solid on the plate (or just `only`, if given).
    pub fn from_doc(doc: &crate::scene::Document, cache: &mut crate::scene::MeshCache, only: &[u64]) -> Input {
        let mut objects = vec![];
        for o in &doc.objects {
            if !o.visible || o.hole || (!only.is_empty() && !only.contains(&o.id)) {
                continue;
            }
            let r = o.rotation();
            let mut m = cache.world_mesh(o);
            m.fill_unset_color(o.color);
            objects.push((o.id, o.name.clone(), m, [r * DVec3::X, r * DVec3::Y, r * DVec3::Z]));
        }
        let stuck_gap = crate::settings::fit_gap().unwrap_or(0.2).clamp(0.1, 0.4);
        Input { objects, stuck_gap, tight_gap: crate::parts::pip_gap().max(stuck_gap) }
    }
}

/// Shared with the screen while the work runs on another thread.
#[derive(Default)]
pub struct Progress {
    pub percent: AtomicU32,
    pub cancel: AtomicBool,
}

struct Edge {
    a: usize,
    b: usize,
    pivot: DVec3,
    axis: DVec3,
    /// how much of the way round the bearing surface goes (0..1)
    cover: f64,
    /// a push fit: too tight to turn, the two stay together
    fixed: bool,
}

fn eigenvectors(m: DMat3) -> [DVec3; 3] {
    // Jacobi rotations on a symmetric 3×3
    let mut a = [[m.x_axis.x, m.y_axis.x, m.z_axis.x], [m.x_axis.y, m.y_axis.y, m.z_axis.y], [m.x_axis.z, m.y_axis.z, m.z_axis.z]];
    let mut v = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
    for _ in 0..24 {
        let (mut p, mut q, mut big) = (0, 1, 0.0f64);
        for i in 0..3 {
            for j in i + 1..3 {
                if a[i][j].abs() > big {
                    big = a[i][j].abs();
                    p = i;
                    q = j;
                }
            }
        }
        if big < 1e-12 {
            break;
        }
        let th = 0.5 * (2.0 * a[p][q]).atan2(a[q][q] - a[p][p]);
        let (c, s) = (th.cos(), th.sin());
        for k in 0..3 {
            let (akp, akq) = (a[k][p], a[k][q]);
            a[k][p] = c * akp - s * akq;
            a[k][q] = s * akp + c * akq;
        }
        for k in 0..3 {
            let (apk, aqk) = (a[p][k], a[q][k]);
            a[p][k] = c * apk - s * aqk;
            a[q][k] = s * apk + c * aqk;
        }
        for k in 0..3 {
            let (vkp, vkq) = (v[k][p], v[k][q]);
            v[k][p] = c * vkp - s * vkq;
            v[k][q] = s * vkp + c * vkq;
        }
    }
    [0, 1, 2].map(|i| DVec3::new(v[0][i], v[1][i], v[2][i]).normalize_or_zero())
}

/// Look for a pin-in-hole style bearing between `p` and `q`: surfaces of `p` close to `q`
/// that wrap round a common line. Returns (pivot, axis, cover, clearance) candidates, best
/// first; clearance is the room between the two round the line.
fn bearings(p: &Piece, q: &Piece) -> Vec<(DVec3, DVec3, f64, f64)> {
    // triangles of p that are near q: (centre, normal, area)
    let near_box = Aabb { min: q.bounds.min - DVec3::splat(NEAR), max: q.bounds.max + DVec3::splat(NEAR) };
    let mut near: Vec<(DVec3, DVec3, f64)> = vec![];
    for t in 0..p.mesh.tris.len() {
        let c = p.mesh.tri_centroid(t);
        if c.cmplt(near_box.min).any() || c.cmpgt(near_box.max).any() {
            continue;
        }
        if let Some(at) = q.tree.closest(c, NEAR) {
            let (n, a) = p.mesh.tri_normal_area(t);
            // only faces that look straight across a gap at the other piece: a pin's side
            // facing its hole, not a cap's rim that happens to hover over a flat face
            let d = at - c;
            let facing = d.length() < 1e-6 || d.normalize().dot(n).abs() > 0.7;
            if a > 1e-9 && facing {
                near.push((c, n, a));
            }
        }
    }
    if near.len() < 8 {
        return vec![];
    }
    let mut cov = DMat3::ZERO;
    for (_, n, a) in &near {
        cov += DMat3::from_cols(*n * n.x, *n * n.y, *n * n.z) * *a;
    }
    let mut dirs: Vec<DVec3> = vec![];
    for d in p.axes.into_iter().chain([DVec3::X, DVec3::Y, DVec3::Z]).chain(eigenvectors(cov)) {
        if d.length_squared() > 0.5 && !dirs.iter().any(|e| e.dot(d).abs() > 0.9995) {
            dirs.push(d.normalize());
        }
    }
    let mut out = vec![];
    for a in dirs {
        // on anything round about this line (a pin, a hole, a cone, a groove) the surface
        // normal points straight at the line. Flat faces square to the line say nothing.
        let rad: Vec<(DVec3, DVec3, f64, bool)> = near
            .iter()
            .filter(|(_, n, _)| n.dot(a).abs() < 0.95)
            .map(|(c, n, w)| {
                let nr = (*n - a * n.dot(a)).normalize();
                (*c, a.cross(nr), *w, n.dot(a).abs() < 0.3)
            })
            .collect();
        if rad.len() < 8 {
            continue;
        }
        let total: f64 = rad.iter().map(|r| r.2).sum();
        let mean = rad.iter().fold(DVec3::ZERO, |s, r| s + r.0 * r.2) / total;
        // the point every surface normal passes nearest to; far-off surfaces count for less
        let mut c = mean;
        let mut ok = true;
        for round in 0..8 {
            let mut m = DMat3::from_cols(a * a.x, a * a.y, a * a.z) * total;
            let mut r = a * a.dot(mean) * total;
            for (p0, t, w, _) in &rad {
                let res = t.dot(c - *p0);
                let w = if round == 0 { *w } else { *w / (1.0 + (res / 0.15).powi(2)) };
                m += DMat3::from_cols(*t * t.x, *t * t.y, *t * t.z) * w;
                r += *t * t.dot(*p0) * w;
            }
            if m.determinant().abs() < 1e-12 {
                ok = false;
                break;
            }
            c = m.inverse() * r;
        }
        if !ok {
            continue;
        }
        // how far round the line do the well-fitting surfaces go?
        let (e1, e2) = a.any_orthonormal_pair();
        let mut bins = [false; 36];
        let mut clear = NEAR;
        for (p0, t, _, square) in &rad {
            let v = *p0 - c;
            let v = v - a * v.dot(a);
            let r = v.length();
            if r < 1e-6 || t.dot(v).abs() > 0.12 * r + 0.05 {
                continue;
            }
            if *square {
                clear = clear.min(q.tree.dist(*p0, NEAR));
            }
            let ang = v.dot(e2).atan2(v.dot(e1)).to_degrees().rem_euclid(360.0);
            bins[((ang / 10.0) as usize).min(35)] = true;
        }
        let cover = bins.iter().filter(|b| **b).count() as f64 / 36.0;
        if cover >= 0.55 {
            out.push((c, a, cover, clear));
        }
    }
    out.sort_by(|x, y| y.2.total_cmp(&x.2));
    out
}

fn moved_bounds(p: &Piece, pose: &DMat4) -> Aabb {
    if pose.abs_diff_eq(DMat4::IDENTITY, 1e-12) { p.bounds } else { xform_box(&p.bounds, pose) }
}

/// Do two joints turn about the same line?
fn same_line(p1: DVec3, a1: DVec3, p2: DVec3, a2: DVec3) -> bool {
    a1.dot(a2).abs() > 0.999 && (p2 - p1).cross(a1).length() < 0.5
}

/// The pieces as they are part-way through a motion.
struct Sim<'a> {
    pieces: &'a [Piece],
    edges: &'a [Edge],
    /// per piece: directions it can slide, and whether it can go both ways from where it sits
    slides: &'a [Vec<(DVec3, bool)>],
    /// pairs that already run into each other where they sit: never tested
    ignore: &'a HashSet<(usize, usize)>,
    /// pairs pushed tightly together (a cap on a pin): they move as one
    fixed: &'a [(usize, usize)],
    poses: Vec<DMat4>,
    /// which moving group each piece is in (the group's leading piece), if it has moved
    group: Vec<Option<usize>>,
    /// per leading piece: its joint and how far along it is
    lead: Vec<Option<(Joint, f64)>>,
    /// which way each piece went the last time it was pushed
    pref: Vec<f64>,
    last_block: Option<(usize, usize)>,
}

impl<'a> Sim<'a> {
    fn new(pieces: &'a [Piece], edges: &'a [Edge], slides: &'a [Vec<(DVec3, bool)>], ignore: &'a HashSet<(usize, usize)>, fixed: &'a [(usize, usize)]) -> Self {
        let n = pieces.len();
        Sim { pieces, edges, slides, ignore, fixed, poses: vec![DMat4::IDENTITY; n], group: vec![None; n], lead: vec![None; n], pref: vec![1.0; n], last_block: None }
    }

    fn hits(&self, i: usize, j: usize) -> bool {
        if i == j || self.ignore.contains(&(i.min(j), i.max(j))) {
            return false;
        }
        let (bi, bj) = (moved_bounds(&self.pieces[i], &self.poses[i]), moved_bounds(&self.pieces[j], &self.poses[j]));
        if box_gap(&bi, &bj) > 0.0 {
            return false;
        }
        hit(&self.pieces[i], &self.poses[i], &self.pieces[j], &self.poses[j], None)
    }

    /// Everything joined to `i` once the joint between `i` and `across` is taken out
    /// (`i` itself first). None if the two are still joined some other way round.
    fn side(&self, i: usize, across: usize) -> Option<Vec<usize>> {
        let mut seen = vec![i];
        let mut k = 0;
        while k < seen.len() {
            let x = seen[k];
            k += 1;
            let joints = self.edges.iter().map(|e| (e.a, e.b, true));
            let stuck = self.fixed.iter().map(|f| (f.0, f.1, false));
            for (a, b, joint) in joints.chain(stuck) {
                let y = if a == x { b } else if b == x { a } else { continue };
                if joint && ((x == i && y == across) || (x == across && y == i)) {
                    continue;
                }
                if y == across {
                    return None;
                }
                if !seen.contains(&y) {
                    seen.push(y);
                }
            }
        }
        Some(seen)
    }

    /// The pieces that go round with `i` as it turns on a joint. Anything `i` only carries on
    /// the very same line (a sleeve round a rod, one clock hand round the other's) is free to
    /// stay where it is while `i` turns inside it.
    fn turning_with(&self, i: usize, pivot: DVec3, axis: DVec3) -> Vec<usize> {
        let mut seen = vec![i];
        let mut k = 0;
        while k < seen.len() {
            let x = seen[k];
            k += 1;
            let joints = self.edges.iter().filter(|e| !same_line(e.pivot, e.axis, pivot, axis)).map(|e| (e.a, e.b));
            for (a, b) in joints.chain(self.fixed.iter().copied()) {
                let y = if a == x { b } else if b == x { a } else { continue };
                if !seen.contains(&y) {
                    seen.push(y);
                }
            }
        }
        seen
    }

    fn place(&mut self, lead: usize, members: &[usize], joint: Joint, q: f64) {
        let pose = joint.at(q);
        for &m in members {
            self.poses[m] = pose;
            self.group[m] = Some(lead);
        }
        self.lead[lead] = Some((joint, q));
    }

    fn members(&self, lead: usize) -> Vec<usize> {
        (0..self.pieces.len()).filter(|&k| self.group[k] == Some(lead)).collect()
    }

    /// After group `lead` has moved: push whatever it now runs into out of the way (round
    /// that piece's own joint), and so on down the line. Err = something won't budge.
    fn settle(&mut self, lead: usize, depth: usize) -> Result<(), (usize, usize)> {
        let mine = self.members(lead);
        for j in 0..self.pieces.len() {
            if self.group[j] == Some(lead) {
                continue;
            }
            let Some(&m) = mine.iter().find(|&&m| self.hits(m, j)) else { continue };
            if depth >= 5 {
                return Err((j, m));
            }
            let saved = (self.poses.clone(), self.group.clone(), self.lead.clone());
            // ways j could give: carry on along the joint it's already moving on, or start
            // turning on a joint to a piece that's standing still, or slide
            let mut ways: Vec<(usize, Vec<usize>, Joint, f64)> = vec![];
            match self.group[j] {
                Some(l) if l == j || self.lead[l].is_some() => {
                    if let Some((jt, q)) = self.lead[l] {
                        // a group already on the move can only keep going as a whole
                        ways.push((l, self.members(l), jt, q));
                    }
                }
                _ => {
                    for e in self.edges {
                        let other = if e.a == j { e.b } else if e.b == j { e.a } else { continue };
                        if self.group[other].is_some() {
                            continue;
                        }
                        if let Some(side) = self.side(j, other).map(|_| self.turning_with(j, e.pivot, e.axis)) {
                            if side.iter().all(|&s| self.group[s].is_none()) {
                                ways.push((j, side, Joint::Turn { pivot: e.pivot, axis: e.axis }, 0.0));
                            }
                        }
                    }
                    // a slider in a track can be pushed along it; a lid resting on a box can't
                    if ways.is_empty() && !self.edges.iter().any(|e| e.a == j || e.b == j) && !self.fixed.iter().any(|f| f.0 == j || f.1 == j) {
                        for (d, both) in &self.slides[j] {
                            if *both {
                                ways.push((j, vec![j], Joint::Slide { dir: *d }, 0.0));
                            }
                        }
                    }
                }
            }
            // a group that is the one doing the pushing can't also be pushed
            ways.retain(|w| w.0 != lead);
            let mut done = false;
            'ways: for (l, side, jt, q0) in ways {
                let mags: &[f64] = if jt.is_turn() { &[0.1, 0.2, 0.35, 0.5, 0.75, 1.0, 1.5, 2.0, 3.0, 4.0, 6.0, 9.0] } else { &[0.02, 0.05, 0.1, 0.2, 0.35, 0.5, 0.75, 1.0, 1.5, 2.5] };
                for &mag in mags {
                    for s in [self.pref[l], -self.pref[l]] {
                        self.place(l, &side, jt, q0 + s * mag);
                        if mine.iter().any(|&m| side.iter().any(|&k| self.hits(m, k))) {
                            continue;
                        }
                        if self.settle(l, depth + 1).is_ok() {
                            self.pref[l] = s;
                            done = true;
                            break 'ways;
                        }
                        self.poses = saved.0.clone();
                        self.group = saved.1.clone();
                        self.lead = saved.2.clone();
                    }
                }
                self.poses = saved.0.clone();
                self.group = saved.1.clone();
                self.lead = saved.2.clone();
            }
            if !done {
                return Err((j, m));
            }
        }
        Ok(())
    }

    /// Try to put the driven group at `q`. On failure nothing changes.
    fn step(&mut self, lead: usize, members: &[usize], joint: Joint, q: f64) -> bool {
        let saved = (self.poses.clone(), self.group.clone(), self.lead.clone());
        self.place(lead, members, joint, q);
        match self.settle(lead, 0) {
            Ok(()) => true,
            Err(b) => {
                self.poses = saved.0;
                self.group = saved.1;
                self.lead = saved.2;
                self.last_block = Some(b);
                false
            }
        }
    }

    fn frame(&self, q: f64) -> Frame {
        Frame { q, poses: (0..self.pieces.len()).filter(|&k| self.group[k].is_some()).map(|k| (k, self.poses[k])).collect() }
    }
}

struct Sweep {
    reach: f64,
    frames: Vec<Frame>,
    stop: Option<Stop>,
    free: bool,
}

/// Move a group one way along its joint until it stops, comes free, or reaches `max`.
#[allow(clippy::too_many_arguments)]
fn sweep(pieces: &[Piece], edges: &[Edge], slides: &[Vec<(DVec3, bool)>], ignore: &HashSet<(usize, usize)>, fixed: &[(usize, usize)], lead: usize, members: &[usize], joint: Joint, sign: f64, max: f64, step: f64, cancel: &AtomicBool) -> Sweep {
    let mut sim = Sim::new(pieces, edges, slides, ignore, fixed);
    let mut q = 0.0f64;
    let mut frames = vec![];
    let mut stop = None;
    let mut free = false;
    let fine = step / 16.0;
    while q.abs() < max - 1e-9 && !cancel.load(Ordering::Relaxed) {
        let mut st = step.min(max - q.abs());
        let mut went = false;
        while st >= fine {
            if sim.step(lead, members, joint, q + sign * st) {
                q += sign * st;
                frames.push(sim.frame(q));
                went = true;
                break;
            }
            st /= 2.0;
        }
        if !went {
            if let Some((blocker, mover)) = sim.last_block {
                // where it touches: nudge the mover on a little and see which faces it meets
                let mut pairs = vec![];
                let on = if sim.group[mover] == Some(lead) { joint.at(q + sign * step) } else { sim.poses[mover] };
                hit(&pieces[blocker], &sim.poses[blocker], &pieces[mover], &on, Some(&mut pairs));
                let mut tris: Vec<u32> = pairs.into_iter().map(|p| p.0).collect();
                tris.sort_unstable();
                tris.dedup();
                stop = Some(Stop { piece: blocker, mover, tris });
            }
            break;
        }
        if !joint.is_turn() {
            // clear of everything? then it has come off
            let clear = members.iter().all(|&m| {
                let bm = moved_bounds(&pieces[m], &sim.poses[m]);
                (0..pieces.len()).filter(|k| !members.contains(k)).all(|k| box_gap(&bm, &moved_bounds(&pieces[k], &sim.poses[k])) > 0.5)
            });
            if clear {
                free = true;
                break;
            }
        }
    }
    Sweep { reach: q.abs(), frames, stop, free }
}

// ------------------------------------------------------------------ linkages
//
// Joints that close a ring: a wheel turns a rod, the rod rocks a lever, and the lever is
// pinned back to the same body as the wheel. No piece of a ring can move by itself, so the
// whole ring is solved together: one joint is turned a step, and the other joints' angles
// are found that keep every pin in its hole.

/// Solve the small dense system `a·x = b` (Gaussian elimination, partial pivoting).
fn solve_dense(mut a: Vec<Vec<f64>>, mut b: Vec<f64>) -> Option<Vec<f64>> {
    let n = b.len();
    for c in 0..n {
        let p = (c..n).max_by(|&i, &j| a[i][c].abs().total_cmp(&a[j][c].abs()))?;
        if a[p][c].abs() < 1e-14 {
            return None;
        }
        a.swap(c, p);
        b.swap(c, p);
        for r in c + 1..n {
            let f = a[r][c] / a[c][c];
            if f != 0.0 {
                for k in c..n {
                    a[r][k] -= f * a[c][k];
                }
                b[r] -= f * b[c];
            }
        }
    }
    let mut x = vec![0.0; n];
    for c in (0..n).rev() {
        let s: f64 = (c + 1..n).map(|k| a[c][k] * x[k]).sum();
        x[c] = (b[c] - s) / a[c][c];
    }
    Some(x)
}

struct Linkage {
    /// rigid groups of pieces; body 0 is the one held still
    bodies: Vec<Vec<usize>>,
    /// bodies 1.. in the order they hang off body 0: (body, the body it hangs from, joint, which unknown angle; None = the driven joint)
    tree: Vec<(usize, usize, Joint, Option<usize>)>,
    /// joints that close a ring: (body, body, pivot, axis)
    closing: Vec<(usize, usize, DVec3, DVec3)>,
    unknowns: usize,
    /// the body on the driven joint
    driver: usize,
}

impl Linkage {
    /// Build from joints between bodies, hanging everything off body 0 with `drive` (an index
    /// into `joints`, which must touch body 0) as the joint that is turned.
    fn new(bodies: Vec<Vec<usize>>, joints: &[(usize, usize, DVec3, DVec3)], drive: usize) -> Option<Linkage> {
        let nb = bodies.len();
        let mut hung = vec![false; nb];
        hung[0] = true;
        let mut tree = vec![];
        let mut used = vec![false; joints.len()];
        let mut unknowns = 0;
        let (da, db, dp, dx) = joints[drive];
        let driver = if da == 0 { db } else { da };
        if (da != 0 && db != 0) || driver == 0 {
            return None;
        }
        tree.push((driver, 0, Joint::Turn { pivot: dp, axis: dx }, None));
        hung[driver] = true;
        used[drive] = true;
        let mut grew = true;
        while grew {
            grew = false;
            for (k, &(a, b, pivot, axis)) in joints.iter().enumerate() {
                if used[k] || hung[a] == hung[b] {
                    continue;
                }
                let (child, parent) = if hung[a] { (b, a) } else { (a, b) };
                tree.push((child, parent, Joint::Turn { pivot, axis }, Some(unknowns)));
                unknowns += 1;
                hung[child] = true;
                used[k] = true;
                grew = true;
            }
        }
        if hung.iter().any(|h| !h) {
            return None;
        }
        // every other joint between two bodies not already joined directly closes a ring
        let direct = |a: usize, b: usize| tree.iter().any(|t| (t.0 == a && t.1 == b) || (t.0 == b && t.1 == a));
        let closing: Vec<_> = joints.iter().enumerate().filter(|(k, j)| !used[*k] && !direct(j.0, j.1)).map(|(_, j)| *j).collect();
        Some(Linkage { bodies, tree, closing, unknowns, driver })
    }

    /// Where each body is with the driven joint at `q` and the other joints at `th` (degrees).
    fn poses(&self, q: f64, th: &[f64]) -> Vec<DMat4> {
        let mut out = vec![DMat4::IDENTITY; self.bodies.len()];
        for (child, parent, joint, var) in &self.tree {
            out[*child] = out[*parent] * joint.at(var.map(|v| th[v]).unwrap_or(q));
        }
        out
    }

    /// How far each ring-closing pin is from its hole (mm), and how far out of line (scaled to mm).
    fn miss(&self, poses: &[DMat4]) -> Vec<f64> {
        let mut r = Vec::with_capacity(self.closing.len() * 6);
        for (a, b, pivot, axis) in &self.closing {
            let d = poses[*a].transform_point3(*pivot) - poses[*b].transform_point3(*pivot);
            let t = (poses[*a].transform_vector3(*axis) - poses[*b].transform_vector3(*axis)) * 10.0;
            r.extend([d.x, d.y, d.z, t.x, t.y, t.z]);
        }
        r
    }

    /// Find the other joints' angles for the driven joint at `q`, starting from `th`.
    /// Returns the worst miss left over (mm): small means every pin is in its hole.
    fn solve(&self, q: f64, th: &mut [f64]) -> f64 {
        let worst = |r: &[f64]| r.iter().fold(0.0f64, |m, v| m.max(v.abs()));
        let n = self.unknowns;
        let mut r = self.miss(&self.poses(q, th));
        if n == 0 {
            return worst(&r);
        }
        for _ in 0..40 {
            if worst(&r) < 1e-7 {
                break;
            }
            // how the miss changes with each angle
            let h = 0.01;
            let mut jac = vec![vec![0.0; n]; r.len()];
            for v in 0..n {
                th[v] += h;
                let r2 = self.miss(&self.poses(q, th));
                th[v] -= h;
                for (row, (a, b)) in r2.iter().zip(&r).enumerate() {
                    jac[row][v] = (a - b) / h;
                }
            }
            let mut ata = vec![vec![0.0; n]; n];
            let mut atr = vec![0.0; n];
            for (row, j) in jac.iter().enumerate() {
                for a in 0..n {
                    atr[a] -= j[a] * r[row];
                    for b in 0..n {
                        ata[a][b] += j[a] * j[b];
                    }
                }
            }
            // a little damping: joints the ring doesn't pin down just stay as they are
            let damp = 1e-7 * (0..n).map(|k| ata[k][k]).sum::<f64>().max(1e-9);
            for (k, row) in ata.iter_mut().enumerate() {
                row[k] += damp;
            }
            let Some(step) = solve_dense(ata, atr) else { break };
            let big = step.iter().fold(0.0f64, |m, v| m.max(v.abs()));
            let scale = if big > 15.0 { 15.0 / big } else { 1.0 };
            // take the step, backing off if it makes things worse
            let before = worst(&r);
            let mut k = scale;
            let mut moved = false;
            for _ in 0..6 {
                let trial: Vec<f64> = th.iter().zip(&step).map(|(t, s)| t + s * k).collect();
                let r2 = self.miss(&self.poses(q, &trial));
                if worst(&r2) < before {
                    th.copy_from_slice(&trial);
                    r = r2;
                    moved = true;
                    break;
                }
                k *= 0.5;
            }
            if !moved || big * k < 1e-9 {
                break;
            }
        }
        worst(&r)
    }
}

struct LinkSweep {
    reach: f64,
    frames: Vec<Frame>,
    stop: Option<Stop>,
    locked: bool,
}

/// Turn a linkage's driven joint one way until something is in the way, the rods are at full
/// stretch, or it has gone all the way round.
fn link_sweep(pieces: &[Piece], ignore: &HashSet<(usize, usize)>, link: &Linkage, sign: f64, max: f64, step: f64, cancel: &AtomicBool) -> LinkSweep {
    let body_of = |i: usize| link.bodies.iter().position(|b| b.contains(&i));
    let moving: Vec<usize> = link.bodies.iter().skip(1).flatten().copied().collect();
    let place = |poses: &[DMat4]| -> Vec<DMat4> {
        let mut all = vec![DMat4::IDENTITY; pieces.len()];
        for (b, members) in link.bodies.iter().enumerate() {
            for &m in members {
                all[m] = poses[b];
            }
        }
        all
    };
    // the first pair of pieces that cut into each other, if any: (the one in the way, the mover)
    let clash = |all: &[DMat4]| -> Option<(usize, usize)> {
        for &m in &moving {
            let bm = moved_bounds(&pieces[m], &all[m]);
            for j in 0..pieces.len() {
                if j == m || body_of(j) == body_of(m) || ignore.contains(&(m.min(j), m.max(j))) || (moving.contains(&j) && j < m) {
                    continue;
                }
                if box_gap(&bm, &moved_bounds(&pieces[j], &all[j])) <= 0.0 && hit(&pieces[m], &all[m], &pieces[j], &all[j], None) {
                    return Some((j, m));
                }
            }
        }
        None
    };
    let mut th = vec![0.0; link.unknowns];
    let mut q = 0.0f64;
    let mut frames = vec![];
    let (mut stop, mut locked) = (None, false);
    let fine = step / 16.0;
    while q.abs() < max - 1e-9 && !cancel.load(Ordering::Relaxed) {
        let mut st = step.min(max - q.abs());
        let mut went = false;
        let mut why: Option<Option<(usize, usize, Vec<DMat4>)>> = None;
        while st >= fine {
            let mut trial = th.clone();
            let miss = link.solve(q + sign * st, &mut trial);
            if miss > 0.08 {
                why = Some(None);
            } else {
                let all = place(&link.poses(q + sign * st, &trial));
                match clash(&all) {
                    Some((j, m)) => why = Some(Some((j, m, all))),
                    None => {
                        q += sign * st;
                        th = trial;
                        frames.push(Frame { q, poses: moving.iter().map(|&m| (m, all[m])).collect() });
                        went = true;
                        break;
                    }
                }
            }
            st /= 2.0;
        }
        if !went {
            match why {
                Some(Some((blocker, mover, all))) => {
                    let mut pairs = vec![];
                    hit(&pieces[blocker], &all[blocker], &pieces[mover], &all[mover], Some(&mut pairs));
                    let mut tris: Vec<u32> = pairs.into_iter().map(|p| p.0).collect();
                    tris.sort_unstable();
                    tris.dedup();
                    stop = Some(Stop { piece: blocker, mover, tris });
                }
                _ => locked = true,
            }
            break;
        }
    }
    LinkSweep { reach: q.abs(), frames, stop, locked }
}

pub fn run(input: Input, progress: &Progress) -> Report {
    let cancel = &progress.cancel;
    // ----- pieces
    let mut pieces: Vec<Piece> = vec![];
    for (id, name, mesh, axes) in input.objects {
        let mut parts = bodies(&mesh);
        let n = parts.len();
        // number them along the object's longest side, so "piece 3" is the third along
        let size = mesh.bounds().size();
        let along = if size.x >= size.y && size.x >= size.z { 0 } else if size.y >= size.z { 1 } else { 2 };
        parts.sort_by(|a, b| a.bounds().center()[along].total_cmp(&b.bounds().center()[along]));
        for (k, m) in parts.into_iter().enumerate() {
            let nm = if n > 1 { format!("{name} (piece {} of {n})", k + 1) } else { name.clone() };
            pieces.push(Piece::new(id, nm, m, axes));
        }
    }
    progress.percent.store(10, Ordering::Relaxed);
    let n = pieces.len();
    let mut report = Report { pieces: vec![], close: vec![], motions: vec![], loose: vec![], stuck_gap: input.stuck_gap, tight_gap: input.tight_gap, skipped: None };
    let tri_total: usize = pieces.iter().map(|p| p.mesh.tris.len()).sum();
    if n > 150 || tri_total > 3_000_000 {
        report.skipped = Some(format!("This design has {n} separate pieces, which is too many to try in one go. Select just the parts that move and try again."));
        report.pieces = pieces;
        return report;
    }

    // ----- how close is everything to everything else?
    let pairs: Vec<(usize, usize)> = (0..n).flat_map(|i| (i + 1..n).map(move |j| (i, j))).filter(|&(i, j)| box_gap(&pieces[i].bounds, &pieces[j].bounds) <= NEAR).collect();
    let cap = input.tight_gap.max(TOUCH * 2.0);
    let found: Vec<(Option<Close>, bool)> = pairs
        .par_iter()
        .map(|&(i, j)| {
            if cancel.load(Ordering::Relaxed) {
                return (None, false);
            }
            let (a, b) = (&pieces[i], &pieces[j]);
            let mut cut = vec![];
            let overlap = hit(a, &DMat4::IDENTITY, b, &DMat4::IDENTITY, Some(&mut cut));
            let same = a.object == b.object;
            if overlap {
                let mut ta: Vec<u32> = cut.iter().map(|p| p.0).collect();
                let mut tb: Vec<u32> = cut.iter().map(|p| p.1).collect();
                ta.sort_unstable();
                ta.dedup();
                tb.sort_unstable();
                tb.dedup();
                return (Some(Close { a: i, b: j, gap: 0.0, overlap: true, same_object: same, tris_a: ta, tris_b: tb }), true);
            }
            if !same {
                // resting against each other?
                let touching = walk(&a.tree, &b.tree, &DMat4::IDENTITY, TOUCH, &mut |x, _, q| tri_dist(&a.tree.tris[x], q) <= TOUCH);
                return (None, touching);
            }
            // separate objects sitting close is how things fit together (meshing teeth, a
            // lid on a box); only the pieces of one object, printed in one go, must keep apart.
            // A hair under the recommended gap is fine; well under it is worth a warning.
            let limit = input.stuck_gap.max(input.tight_gap * 0.85);
            let (g, ta, tb) = gap(a, b, cap, limit - 0.005);
            if g < limit - 0.005 {
                return (Some(Close { a: i, b: j, gap: g, overlap: false, same_object: same, tris_a: ta, tris_b: tb }), false);
            }
            (None, false)
        })
        .collect();
    let touching: Vec<(usize, usize)> = pairs.iter().zip(&found).filter(|(_, f)| f.1).map(|(p, _)| *p).collect();
    report.close = found.into_iter().filter_map(|f| f.0).collect();
    report.close.sort_by(|x, y| x.gap.total_cmp(&y.gap));
    let ignore: HashSet<(usize, usize)> = report.close.iter().filter(|c| c.overlap).map(|c| (c.a, c.b)).collect();
    progress.percent.store(25, Ordering::Relaxed);

    // ----- joints: bearings between neighbours that really do turn
    let ordered: Vec<(usize, usize)> = pairs.iter().flat_map(|&(i, j)| [(i, j), (j, i)]).collect();
    let cands: Vec<Vec<Edge>> = ordered
        .par_iter()
        .map(|&(i, j)| {
            if cancel.load(Ordering::Relaxed) || ignore.contains(&(i.min(j), i.max(j))) {
                return vec![];
            }
            let (p, q) = (&pieces[i], &pieces[j]);
            let mut out = vec![];
            for (pivot, axis, cover, clear) in bearings(p, q) {
                let jt = Joint::Turn { pivot, axis };
                let snug = p.object != q.object && clear < 0.75 * input.stuck_gap;
                let turns = |sign: f64| (1..=3).all(|k| !hit(p, &jt.at(sign * k as f64), q, &DMat4::IDENTITY, None));
                // separate parts pushed on this tightly (a cap on a pin, or a clock hand on its flat
                // sides) don't turn: they stay together
                if snug || turns(1.0) || turns(-1.0) {
                    out.push(Edge { a: i, b: j, pivot, axis, cover, fixed: snug });
                }
            }
            out
        })
        .collect();
    let mut edges: Vec<Edge> = vec![];
    let mut fixed: Vec<(usize, usize)> = vec![];
    for e in cands.into_iter().flatten() {
        if e.fixed {
            let k = (e.a.min(e.b), e.a.max(e.b));
            if !fixed.contains(&k) {
                fixed.push(k);
            }
            continue;
        }
        let same = edges.iter_mut().find(|o| {
            (o.a.min(o.b), o.a.max(o.b)) == (e.a.min(e.b), e.a.max(e.b)) && o.axis.dot(e.axis).abs() > 0.99 && (e.pivot - o.pivot).cross(o.axis).length() < 1.0
        });
        match same {
            Some(o) => {
                if e.cover > o.cover {
                    *o = e;
                }
            }
            None => edges.push(e),
        }
    }
    edges.retain(|e| !fixed.contains(&(e.a.min(e.b), e.a.max(e.b))));
    progress.percent.store(40, Ordering::Relaxed);

    // ----- slides: which way can each piece go without anything stopping it at once?
    let slide_dirs: Vec<Vec<(DVec3, bool, bool)>> = (0..n)
        .into_par_iter()
        .map(|i| {
            let p = &pieces[i];
            let others: Vec<usize> = (0..n).filter(|&j| j != i && !ignore.contains(&(i.min(j), i.max(j))) && box_gap(&p.bounds, &pieces[j].bounds) <= NEAR).collect();
            if others.is_empty() {
                return vec![];
            }
            let free = |d: DVec3| (1..=3).all(|k| {
                let t = DMat4::from_translation(d * (0.25 * k as f64));
                others.iter().all(|&j| !hit(p, &t, &pieces[j], &DMat4::IDENTITY, None))
            });
            p.axes.iter().map(|&a| (a, free(a), free(-a))).collect()
        })
        .collect();
    let mut slides: Vec<Vec<(DVec3, bool)>> = vec![vec![]; n];
    for i in 0..n {
        let has_neighbour = !slide_dirs[i].is_empty();
        let open = slide_dirs[i].iter().map(|d| d.1 as usize + d.2 as usize).sum::<usize>();
        let jointed = edges.iter().any(|e| e.a == i || e.b == i) || fixed.iter().any(|f| f.0 == i || f.1 == i);
        let rests = touching.iter().any(|t| t.0 == i || t.1 == i);
        if !jointed && (!has_neighbour || open >= 5) {
            // nothing holds it: it just sits there
            if n > 1 && !rests {
                report.loose.push(i);
            }
            continue;
        }
        if fixed.iter().any(|f| f.0 == i || f.1 == i) {
            continue; // pushed on tight: it doesn't slide off by itself
        }
        // the biggest piece of a cluster is the body: the others slide on it, not it on them
        let body = (0..n).all(|j| j == i || box_gap(&pieces[i].bounds, &pieces[j].bounds) > NEAR || pieces[j].volume <= pieces[i].volume);
        if open >= 5 || body {
            continue;
        }
        for (d, plus, minus) in &slide_dirs[i] {
            if *plus || *minus {
                slides[i].push((*d, *plus && *minus));
            }
        }
    }
    progress.percent.store(50, Ordering::Relaxed);

    // ----- what to move for each joint: the lighter side turns, the heavier side is held
    struct Job {
        lead: usize,
        partner: Option<usize>,
        members: Vec<usize>,
        joint: Joint,
    }
    let mut jobs: Vec<Job> = vec![];
    let mut ring_edges: Vec<usize> = vec![];
    // per linkage: its bodies (held one first), the joints between them, and the joints on
    // the held body that could be the one that's turned
    let mut links: Vec<(Vec<Vec<usize>>, Vec<(usize, usize, DVec3, DVec3)>, Vec<usize>)> = vec![];
    {
        let sim = Sim::new(&pieces, &edges, &slides, &ignore, &fixed);
        // a side weighs what it is plus whatever it stands on or leans against, so a peg
        // standing on a big body counts as part of the body and the wheel on it is what turns
        let weight = |s: &[usize], other: &[usize]| {
            let mut all: Vec<usize> = s.to_vec();
            let mut k = 0;
            while k < all.len() {
                let x = all[k];
                k += 1;
                for t in &touching {
                    let y = if t.0 == x { t.1 } else if t.1 == x { t.0 } else { continue };
                    if !all.contains(&y) && !other.contains(&y) {
                        all.push(y);
                    }
                }
            }
            all.iter().map(|&k| pieces[k].volume).sum::<f64>()
        };
        for (k, e) in edges.iter().enumerate() {
            let (sa, sb) = (sim.side(e.a, e.b), sim.side(e.b, e.a));
            let (lead, partner, members) = match (sa, sb) {
                (Some(sa), Some(sb)) => {
                    if weight(&sa, &sb) <= weight(&sb, &sa) { (e.a, e.b, sa) } else { (e.b, e.a, sb) }
                }
                // joined round the back as well: part of a linkage, worked out as a whole below
                _ => {
                    ring_edges.push(k);
                    continue;
                }
            };
            let members: Vec<usize> = sim.turning_with(lead, e.pivot, e.axis).into_iter().filter(|m| members.contains(m)).collect();
            jobs.push(Job { lead, partner: Some(partner), members, joint: Joint::Turn { pivot: e.pivot, axis: e.axis } });
        }
        // ----- linkages: group the ring joints, weld on whatever hangs off each piece
        let mut cls: Vec<usize> = (0..n).collect();
        fn top(c: &mut [usize], mut x: usize) -> usize {
            while c[x] != x {
                c[x] = c[c[x]];
                x = c[x];
            }
            x
        }
        // rigid bodies: pieces pushed tight together, and anything hanging on by a joint that
        // isn't part of a ring, move as one for this
        for (a, b) in fixed.iter().copied().chain(edges.iter().enumerate().filter(|(k, _)| !ring_edges.contains(k)).map(|(_, e)| (e.a, e.b))) {
            let (x, y) = (top(&mut cls, a), top(&mut cls, b));
            cls[x] = y;
        }
        let mut ring: Vec<usize> = (0..n).collect();
        for &k in &ring_edges {
            let (x, y) = (top(&mut ring, top(&mut cls, edges[k].a)), top(&mut ring, top(&mut cls, edges[k].b)));
            ring[x] = y;
        }
        let mut groups: Vec<usize> = ring_edges.iter().map(|&k| top(&mut ring, top(&mut cls, edges[k].a))).collect();
        groups.sort_unstable();
        groups.dedup();
        for g in groups {
            // the bodies of this linkage, heaviest (with what it stands on) first: that one is held
            let mut roots: Vec<usize> = (0..n).map(|i| top(&mut cls, i)).filter(|&r| top(&mut ring, r) == g).collect();
            roots.sort_unstable();
            roots.dedup();
            let mut bodies: Vec<Vec<usize>> = roots.iter().map(|&r| (0..n).filter(|&i| top(&mut cls, i) == r).collect()).collect();
            if bodies.len() < 3 {
                continue;
            }
            let everyone: Vec<usize> = bodies.iter().flatten().copied().collect();
            let heft = |b: &Vec<usize>| {
                let rest: Vec<usize> = everyone.iter().copied().filter(|i| !b.contains(i)).collect();
                weight(b, &rest)
            };
            bodies.sort_by(|a, b| heft(b).total_cmp(&heft(a)));
            let body_of = |i: usize| bodies.iter().position(|b| b.contains(&i)).unwrap();
            let joints: Vec<(usize, usize, DVec3, DVec3)> = ring_edges.iter().map(|&k| &edges[k]).filter(|e| everyone.contains(&e.a)).map(|e| (body_of(e.a), body_of(e.b), e.pivot, e.axis)).filter(|j| j.0 != j.1).collect();
            // rings that only meet at the held body are separate mechanisms (the front and
            // back wheels of a toy each work their own leg): split them apart
            let nb = bodies.len();
            let mut part: Vec<usize> = (0..nb).collect();
            for j in &joints {
                if j.0 != 0 && j.1 != 0 {
                    let (x, y) = (top(&mut part, j.0), top(&mut part, j.1));
                    part[x] = y;
                }
            }
            let mut parts: Vec<usize> = (1..nb).map(|b| top(&mut part, b)).collect();
            parts.sort_unstable();
            parts.dedup();
            for pr in parts {
                // this mechanism's bodies, renumbered with the held body first
                let keep: Vec<usize> = std::iter::once(0).chain((1..nb).filter(|&b| top(&mut part, b) == pr)).collect();
                if keep.len() < 3 {
                    continue;
                }
                let renum = |b: usize| keep.iter().position(|k| *k == b);
                let sub_joints: Vec<(usize, usize, DVec3, DVec3)> = joints.iter().filter_map(|j| Some((renum(j.0)?, renum(j.1)?, j.2, j.3))).collect();
                let drives: Vec<usize> = (0..sub_joints.len()).filter(|&k| sub_joints[k].0 == 0 || sub_joints[k].1 == 0).collect();
                links.push((keep.iter().map(|&b| bodies[b].clone()).collect(), sub_joints, drives));
            }
        }
        for (i, dirs) in slides.iter().enumerate() {
            for (d, _) in dirs {
                jobs.push(Job { lead: i, partner: None, members: vec![i], joint: Joint::Slide { dir: *d } });
            }
        }
    }
    let done = AtomicU32::new(0);
    let total = jobs.len().max(1) as u32;
    let mut motions: Vec<Motion> = jobs
        .par_iter()
        .filter_map(|job| {
            let turn = job.joint.is_turn();
            let step = match job.joint {
                Joint::Turn { pivot, axis } => {
                    // about 0.6 mm of travel at the part's furthest point per step
                    let far = job.members.iter().map(|&m| {
                        let b = &pieces[m].bounds;
                        (0..8).map(|k| {
                            let p = DVec3::new(if k & 1 == 0 { b.min.x } else { b.max.x }, if k & 2 == 0 { b.min.y } else { b.max.y }, if k & 4 == 0 { b.min.z } else { b.max.z });
                            (p - pivot).cross(axis).length()
                        }).fold(0.0, f64::max)
                    }).fold(1.0, f64::max);
                    (0.6 / far).to_degrees().clamp(0.25, 2.0)
                }
                Joint::Slide { .. } => 0.25,
            };
            let max = if turn { 360.0 } else { 400.0 };
            let up = sweep(&pieces, &edges, &slides, &ignore, &fixed, job.lead, &job.members, job.joint, 1.0, max, step, cancel);
            let full = turn && up.reach >= 360.0 - 1e-6;
            let down = if full {
                Sweep { reach: 0.0, frames: vec![], stop: None, free: false }
            } else {
                sweep(&pieces, &edges, &slides, &ignore, &fixed, job.lead, &job.members, job.joint, -1.0, if turn { 360.0 - up.reach } else { max }, step, cancel)
            };
            let k = done.fetch_add(1, Ordering::Relaxed) + 1;
            progress.percent.store(50 + 50 * k / total, Ordering::Relaxed);
            let range = up.reach + down.reach;
            if (turn && range < 3.0) || (!turn && !up.free && !down.free && up.reach.max(down.reach) < 2.0) {
                return None; // only the slack in the joint
            }
            let mut frames: Vec<Frame> = down.frames.into_iter().rev().collect();
            frames.push(Frame { q: 0.0, poses: vec![] });
            frames.extend(up.frames);
            let mut driven: Vec<usize> = frames.iter().flat_map(|f| f.poses.iter().map(|p| p.0)).filter(|k| !job.members.contains(k)).collect();
            driven.sort_unstable();
            driven.dedup();
            Some(Motion {
                piece: job.lead,
                partner: job.partner,
                joint: job.joint,
                lo: -down.reach,
                hi: up.reach,
                full,
                free_lo: down.free,
                free_hi: up.free,
                stop_lo: down.stop,
                stop_hi: up.stop,
                lock_lo: false,
                lock_hi: false,
                frames,
                carried: job.members.iter().copied().filter(|&m| m != job.lead).collect(),
                driven,
            })
        })
        .collect();
    // ----- linkages: try each joint on the held body as the one that's turned; keep the one
    // that goes furthest (the crank), since the others are the same motion seen from elsewhere
    for (bodies, joints, drives) in &links {
        let far = bodies.iter().skip(1).flatten().map(|&m| pieces[m].bounds.size().length()).fold(1.0, f64::max);
        let all_far = bodies.iter().flatten().fold(Aabb::empty(), |b, &m| b.union(&pieces[m].bounds)).size().length().max(far);
        let step = (0.6 / all_far).to_degrees().clamp(0.25, 2.0);
        let tried: Vec<Motion> = drives
            .par_iter()
            .filter_map(|&d| {
                let link = Linkage::new(bodies.clone(), joints, d)?;
                let up = link_sweep(&pieces, &ignore, &link, 1.0, 360.0, step, cancel);
                let full = up.reach >= 360.0 - 1e-6;
                let down = if full { LinkSweep { reach: 0.0, frames: vec![], stop: None, locked: false } } else { link_sweep(&pieces, &ignore, &link, -1.0, 360.0 - up.reach, step, cancel) };
                if up.reach + down.reach < 3.0 {
                    return None;
                }
                let mut frames: Vec<Frame> = down.frames.into_iter().rev().collect();
                frames.push(Frame { q: 0.0, poses: vec![] });
                frames.extend(up.frames);
                let big = |b: &Vec<usize>| b.iter().copied().max_by(|x, y| pieces[*x].volume.total_cmp(&pieces[*y].volume)).unwrap();
                let lead = big(&link.bodies[link.driver]);
                let (_, _, pivot, axis) = joints[d];
                // the other pieces that really do move as it turns
                let moves = |m: usize| frames.iter().any(|f| f.poses.iter().any(|p| p.0 == m && !p.1.abs_diff_eq(DMat4::IDENTITY, 1e-6)));
                let driven: Vec<usize> = link.bodies.iter().enumerate().filter(|(b, _)| *b != 0 && *b != link.driver).flat_map(|(_, m)| m.iter().copied()).filter(|&m| moves(m)).collect();
                Some(Motion {
                    piece: lead,
                    partner: Some(big(&link.bodies[0])),
                    joint: Joint::Turn { pivot, axis },
                    lo: -down.reach,
                    hi: up.reach,
                    full,
                    free_lo: false,
                    free_hi: false,
                    stop_lo: down.stop,
                    stop_hi: up.stop,
                    lock_lo: down.locked,
                    lock_hi: up.locked && !full,
                    frames,
                    carried: link.bodies[link.driver].iter().copied().filter(|&m| m != lead).collect(),
                    driven,
                })
            })
            .collect();
        if let Some(best) = tried.into_iter().max_by(|a, b| (a.full, a.hi - a.lo).partial_cmp(&(b.full, b.hi - b.lo)).unwrap()) {
            motions.push(best);
        }
    }
    // a joint made to turn one way still rocks a little the other ways, through its slack:
    // between any two pieces keep the main swing, and others only if they are real swings too
    let best = |m: &Motion, all: &[Motion]| {
        all.iter().filter(|o| o.joint.is_turn() && o.partner.is_some() && (o.piece.min(o.partner.unwrap()), o.piece.max(o.partner.unwrap())) == (m.piece.min(m.partner.unwrap()), m.piece.max(m.partner.unwrap()))).map(|o| o.hi - o.lo).fold(0.0, f64::max)
    };
    let keep: Vec<bool> = motions.iter().map(|m| !m.joint.is_turn() || m.partner.is_none() || m.full || m.hi - m.lo >= (0.3 * best(m, &motions)).max(15.0)).collect();
    let mut k = keep.iter();
    motions.retain(|_| *k.next().unwrap());
    // everything going round together with nothing moving past anything else isn't a moving
    // part: that's just the whole thing being turned
    motions.retain(|m| m.driven.is_empty() || 1 + m.carried.len() + m.driven.len() < pieces.len() || !m.driven.iter().all(|&d| m.turns_of(d).is_some_and(|t| (t - 1.0).abs() < 0.02)));
    motions.sort_by_key(|m| (m.piece, !m.joint.is_turn()));
    report.motions = motions;
    report.pieces = pieces;
    progress.percent.store(100, Ordering::Relaxed);
    report
}

// ------------------------------------------------------------------ plain words

fn way(dir: DVec3) -> &'static str {
    let a = dir.abs();
    if a.z >= a.x && a.z >= a.y {
        if dir.z > 0.0 { "up" } else { "down" }
    } else if a.x >= a.y {
        if dir.x > 0.0 { "to the right" } else { "to the left" }
    } else if dir.y > 0.0 {
        "towards the back"
    } else {
        "towards the front"
    }
}

fn names(r: &Report, ids: &[usize]) -> String {
    let v: Vec<&str> = ids.iter().map(|&i| r.pieces[i].name.as_str()).collect();
    match v.len() {
        0 => String::new(),
        1 => v[0].to_string(),
        _ => format!("{} and {}", v[..v.len() - 1].join(", "), v[v.len() - 1]),
    }
}

impl Report {
    /// A short name for a motion, for lists.
    pub fn motion_title(&self, m: &Motion) -> String {
        let p = &self.pieces[m.piece].name;
        match m.joint {
            Joint::Turn { .. } if m.full => format!("{p} — spins"),
            Joint::Turn { .. } => format!("{p} — swings {:.0}°", m.hi - m.lo),
            Joint::Slide { dir } => {
                let d = if m.hi >= -m.lo { dir } else { -dir };
                if m.free_hi || m.free_lo { format!("{p} — comes off {}", way(d)) } else { format!("{p} — slides {:.1} mm", m.hi - m.lo) }
            }
        }
    }

    /// What happens when this part is moved, in a sentence or two.
    pub fn motion_text(&self, m: &Motion) -> String {
        let stop = |s: &Option<Stop>| s.as_ref().map(|s| self.pieces[s.piece].name.clone());
        let mut t = match m.joint {
            Joint::Turn { .. } if m.full => "Turns all the way round without catching on anything.".to_string(),
            Joint::Turn { .. } => {
                let mut t = format!("Swings {:.0}° in all ({:.0}° one way, {:.0}° the other).", m.hi - m.lo, m.hi, -m.lo);
                match (stop(&m.stop_hi), stop(&m.stop_lo)) {
                    (Some(a), Some(b)) if a == b => t += &format!(" It stops against {a} both ways."),
                    (Some(a), Some(b)) => t += &format!(" It stops against {a} one way and {b} the other."),
                    (Some(a), None) | (None, Some(a)) => t += &format!(" It stops against {a}."),
                    _ => {}
                }
                if m.lock_hi || m.lock_lo {
                    t += if m.lock_hi && m.lock_lo { " Both ways it stops because the rods are at full stretch: nothing is in the way, the linkage just can't reach any further." } else { " One way it stops because the rods are at full stretch: nothing is in the way, the linkage just can't reach any further." };
                }
                t
            }
            Joint::Slide { dir } => {
                let mut parts = vec![];
                for (reach, free, st, d) in [(m.hi, m.free_hi, &m.stop_hi, dir), (-m.lo, m.free_lo, &m.stop_lo, -dir)] {
                    if free {
                        parts.push(format!("Comes right off {} (clear after {:.0} mm).", way(d), reach));
                    } else if reach >= 0.5 {
                        match stop(st) {
                            Some(s) => parts.push(format!("Slides {:.1} mm {}, then stops against {s}.", reach, way(d))),
                            None => parts.push(format!("Slides {:.1} mm {}.", reach, way(d))),
                        }
                    }
                }
                parts.join(" ")
            }
        };
        if !m.carried.is_empty() {
            t += &format!(" {} {} with it.", names(self, &m.carried), if m.carried.len() == 1 { "goes" } else { "go" });
        }
        if !m.driven.is_empty() {
            t += &format!(" It moves {} as it goes.", names(self, &m.driven));
            // gears: how far each one gets round for one turn of this one
            let shares: Vec<String> = m.driven.iter().filter(|&&d| self.pieces[d].name != "Push cap").filter_map(|&d| {
                let s = m.turns_of(d)?;
                let way = if s > 0.0 { "the same way" } else { "the other way" };
                let much = if s.abs() < 0.97 { format!("1/{} of a turn", crate::gears::plain((10.0 / s.abs()).round() / 10.0)) } else { format!("{} turns", crate::gears::plain((10.0 * s.abs()).round() / 10.0)) };
                Some(format!("{} goes about {much} {way}", self.pieces[d].name))
            }).collect();
            if !shares.is_empty() {
                t += &format!(" For each full turn, {}.", shares.join("; "));
            }
        }
        t
    }

    /// What's wrong with two pieces being this close, in a sentence.
    pub fn close_text(&self, c: &Close) -> String {
        let (a, b) = (&self.pieces[c.a].name, &self.pieces[c.b].name);
        if c.overlap {
            format!("{a} and {b} run into each other: they take up the same space, so they can't be put together like this.")
        } else if c.gap < self.stuck_gap {
            format!("{a} and {b} are only {:.2} mm apart. They will most likely print stuck together (leave at least {:.2} mm).", c.gap, self.tight_gap)
        } else {
            format!("{a} and {b} are {:.2} mm apart. That may print stiff and need working loose ({:.2} mm is safer).", c.gap, self.tight_gap)
        }
    }

    /// The whole result as lines of text (for the command line and for copying out).
    pub fn lines(&self) -> Vec<String> {
        let mut out = vec![];
        if let Some(s) = &self.skipped {
            out.push(s.clone());
            return out;
        }
        out.push(format!("{} separate piece{}", self.pieces.len(), if self.pieces.len() == 1 { "" } else { "s" }));
        for c in &self.close {
            out.push(format!("[problem] {}", self.close_text(c)));
        }
        for m in &self.motions {
            out.push(format!("[moves] {}: {}", self.motion_title(m), self.motion_text(m)));
        }
        let still: Vec<usize> = (0..self.pieces.len()).filter(|i| !self.loose.contains(i) && !self.motions.iter().any(|m| m.piece == *i || m.carried.contains(i) || m.driven.contains(i))).collect();
        if !self.loose.is_empty() {
            out.push(format!("[loose] Not held by anything: {}", names(self, &self.loose)));
        }
        if self.pieces.len() > 1 && !still.is_empty() && !self.motions.is_empty() {
            out.push(format!("[still] Doesn't move: {}", names(self, &still)));
        }
        if self.motions.is_empty() {
            out.push("No moving parts found.".into());
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parts;

    const AXES: [DVec3; 3] = [DVec3::X, DVec3::Y, DVec3::Z];

    fn try_one(name: &str, m: Mesh) -> Report {
        run(Input { objects: vec![(1, name.into(), m, AXES)], stuck_gap: 0.2, tight_gap: 0.3 }, &Progress::default())
    }

    fn moved(mut m: Mesh, d: DVec3) -> Mesh {
        m.translate(d);
        m
    }

    #[test]
    fn triangles_that_only_touch_do_not_hit() {
        let a = [DVec3::new(0.0, 0.0, 0.0), DVec3::new(2.0, 0.0, 0.0), DVec3::new(0.0, 2.0, 0.0)];
        // lying flat on a
        let b = [DVec3::new(0.5, 0.5, 0.0), DVec3::new(1.5, 0.5, 0.0), DVec3::new(0.5, 1.5, 0.0)];
        assert!(!tri_hit(&a, &b, TOL));
        // standing on a, not through it
        let c = [DVec3::new(0.5, 0.5, 0.0), DVec3::new(1.0, 0.5, 0.0), DVec3::new(0.5, 0.5, 1.0)];
        assert!(!tri_hit(&a, &c, TOL));
        // poking through a
        let d = [DVec3::new(0.5, 0.5, -1.0), DVec3::new(1.0, 0.5, -1.0), DVec3::new(0.5, 0.5, 1.0)];
        assert!(tri_hit(&a, &d, TOL));
        assert_eq!(tri_dist(&a, &d), 0.0);
        let e = [DVec3::new(0.5, 0.5, 0.3), DVec3::new(1.5, 0.5, 0.3), DVec3::new(0.5, 1.5, 0.7)];
        assert!((tri_dist(&a, &e) - 0.3).abs() < 1e-9);
    }

    #[test]
    fn hinge_swings_and_stops() {
        let r = try_one("Hinge", parts::hinge(DVec3::new(40.0, 30.0, 8.0), 5, 0.3));
        assert_eq!(r.pieces.len(), 2);
        assert!(r.close.is_empty(), "{:?}", r.lines());
        let m: Vec<&Motion> = r.motions.iter().filter(|m| m.joint.is_turn()).collect();
        assert_eq!(m.len(), 1, "{:?}", r.lines());
        let Joint::Turn { pivot, axis } = m[0].joint else { unreachable!() };
        assert!(axis.dot(DVec3::X).abs() > 0.999, "the pin runs along X");
        assert!(pivot.y.abs() < 0.05 && (pivot.z - 4.0).abs() < 0.05, "pivot {pivot:?}");
        assert!(!m[0].full);
        assert!(m[0].hi - m[0].lo > 150.0, "a hinge should fold a long way: {:?}", r.lines());
        assert!(m[0].stop_hi.is_some() || m[0].stop_lo.is_some());
    }

    #[test]
    fn hinge_with_too_small_a_gap_is_caught() {
        let mut m = parts::hinge(DVec3::new(40.0, 30.0, 8.0), 5, 0.3);
        // squeeze the two leaves towards each other along the pin
        let (ids, n) = { let mut w = m.clone(); w.weld(1e-6); m = w; m.components() };
        assert_eq!(n, 2);
        let verts: HashSet<u32> = m.tris.iter().zip(&ids).filter(|(_, c)| **c == 1).flat_map(|(t, _)| t.iter().copied()).collect();
        for v in verts {
            m.verts[v as usize].x += 0.22;
        }
        let r = try_one("Hinge", m);
        assert_eq!(r.pieces.len(), 2);
        assert!(r.close.iter().any(|c| c.same_object && c.gap < 0.2 && !c.overlap), "{:?}", r.lines());
    }

    #[test]
    fn spinner_rings_spin() {
        let r = try_one("Spinner", parts::spinner(3, 50.0, 8.0, 0.3));
        assert_eq!(r.pieces.len(), 3);
        let spins = r.motions.iter().filter(|m| m.full).count();
        assert_eq!(spins, 2, "two joints between three rings: {:?}", r.lines());
        assert!(r.motions.iter().all(|m| !matches!(m.joint, Joint::Slide { .. })), "the ridges keep the rings in: {:?}", r.lines());
    }

    #[test]
    fn chain_links_swing_both_ways() {
        let r = try_one("Chain", parts::flexi_chain(4, 12.0, 14.0, 8.0, 0.3, false));
        assert_eq!(r.pieces.len(), 4);
        let turns: Vec<&Motion> = r.motions.iter().filter(|m| m.joint.is_turn()).collect();
        assert_eq!(turns.len(), 3, "{:?}", r.lines());
        for m in turns {
            assert!(!m.full && m.hi > 10.0 && m.lo < -10.0, "{:?}", r.lines());
        }
    }

    fn cyl(x: f64, y: f64, r: f64, z0: f64, z1: f64) -> Mesh {
        let mut m = crate::shapes::revolve_loop(&[(0.0, z0), (r, z0), (r, z1), (0.0, z1)], 48);
        m.weld(1e-9);
        crate::shapes::orient_outward(&mut m);
        moved(m, DVec3::new(x, y, 0.0))
    }

    #[test]
    fn one_gear_turns_the_other() {
        // two posts 32 mm apart, a 12-tooth and a 20-tooth gear (module 2) on them
        let centre = 2.0 * (12.0 + 20.0) / 2.0 + 0.15;
        let mut base = crate::shapes::Shape::Box { radius: 0.0, steps: 1 }.generate(DVec3::new(80.0, 50.0, 3.0));
        base.append(&cyl(-centre / 2.0, 0.0, 3.0, 2.9, 12.0));
        base.append(&cyl(centre / 2.0, 0.0, 3.0, 2.9, 12.0));
        let g1 = moved(parts::gear(DVec3::new(28.0, 28.0, 8.0), 12, 6.6), DVec3::new(-centre / 2.0, 0.0, 3.2));
        // half a tooth round so the teeth sit in the gaps
        let mut g2 = parts::gear(DVec3::new(44.0, 44.0, 8.0), 20, 6.6);
        let half = DMat4::from_rotation_z((180.0f64 / 20.0).to_radians());
        for v in &mut g2.verts {
            *v = half.transform_point3(*v);
        }
        let g2 = moved(g2, DVec3::new(centre / 2.0, 0.0, 3.2));
        let r = run(
            Input { objects: vec![(1, "Base".into(), base, AXES), (2, "Small gear".into(), g1, AXES), (3, "Big gear".into(), g2, AXES)], stuck_gap: 0.2, tight_gap: 0.3 },
            &Progress::default(),
        );
        assert_eq!(r.pieces.len(), 3, "{:?}", r.lines());
        let small = r.pieces.iter().position(|p| p.name == "Small gear").unwrap();
        let big = r.pieces.iter().position(|p| p.name == "Big gear").unwrap();
        let m = r.motions.iter().find(|m| m.piece == small && m.joint.is_turn()).unwrap_or_else(|| panic!("{:?}", r.lines()));
        assert!(m.full, "{:?}", r.lines());
        assert_eq!(m.driven, vec![big], "{:?}", r.lines());
        // after a full turn of the 12-tooth gear the 20-tooth one has gone 12/20 of a turn, the other way
        let last = m.frames.last().unwrap();
        let pose = last.poses.iter().find(|p| p.0 == big).unwrap().1;
        let c = DVec3::new(centre / 2.0, 0.0, 0.0);
        let v = pose.transform_point3(c + DVec3::X) - c;
        let ang = v.y.atan2(v.x).to_degrees().rem_euclid(360.0);
        let want = (-360.0f64 * 12.0 / 20.0).rem_euclid(360.0);
        assert!((ang - want).abs() < 6.0, "big gear at {ang:.1}°, expected about {want:.1}°");
    }

    fn library(name: &str) -> Report {
        let s = crate::shapes::LIBRARY.iter().find(|i| i.name == name).unwrap_or_else(|| panic!("no part called {name}"));
        let sh = (s.shape)();
        let size = sh.natural_size().unwrap_or(DVec3::from(s.default_size));
        try_one(name, sh.generate(size))
    }

    #[test]
    fn the_moving_parts_in_the_library_all_move() {
        // none of RoboForge's own print-in-place parts should be flagged as stuck
        for name in ["Hinge", "Spinning rings", "Gyroscope spinner", "Flexi snake", "Flexi chain", "Side-to-side", "Up & down", "Dragon joint", "Ball joint", "Slide bolt latch"] {
            let r = library(name);
            assert!(r.close.is_empty(), "{name}: {:?}", r.lines());
            assert!(!r.motions.is_empty(), "{name}: {:?}", r.lines());
        }
        let r = library("Gyroscope spinner");
        assert_eq!(r.motions.iter().filter(|m| m.full).count(), 3, "three rings inside the outer one each spin: {:?}", r.lines());
        let r = library("Slide bolt latch");
        assert!(r.motions.iter().any(|m| matches!(m.joint, Joint::Slide { dir } if dir.x.abs() > 0.99) && m.hi - m.lo > 10.0), "{:?}", r.lines());
        assert_eq!(library("Dragon joint").motions.len(), 2);
        assert!(library("Ball joint").motions.len() >= 2);
        // printed apart, to be put together afterwards: nothing to try yet
        for name in ["Gear pair", "Fit test", "Dovetail"] {
            let r = library(name);
            assert!(r.motions.is_empty() && r.close.is_empty(), "{name}: {:?}", r.lines());
        }
    }

    #[test]
    fn crank_and_rod_from_the_kit() {
        // the "Crank and rod" template: wheel on a peg, rod on the crank pin, a cap on each
        let doc = crate::templates::build(5);
        let mut cache = crate::scene::MeshCache::default();
        let mut input = Input::from_doc(&doc, &mut cache, &[]);
        (input.stuck_gap, input.tight_gap) = (0.2, 0.3);
        let r = run(input, &Progress::default());
        assert_eq!(r.pieces.len(), 5, "{:?}", r.lines());
        assert!(r.close.is_empty(), "nothing overlaps: {:?}", r.lines());
        let at = |n: &str| r.pieces.iter().position(|p| p.name == n).unwrap();
        let (wheel, rod) = (at("Crank wheel"), at("Link bar"));
        assert_eq!(r.motions.len(), 2, "the wheel and the rod move; the caps and base don't: {:?}", r.lines());
        let w = r.motions.iter().find(|m| m.piece == wheel).unwrap_or_else(|| panic!("{:?}", r.lines()));
        assert!(w.full && w.carried.contains(&rod) && w.carried.len() == 2, "rod and its cap ride on the wheel: {:?}", r.lines());
        let l = r.motions.iter().find(|m| m.piece == rod).unwrap_or_else(|| panic!("{:?}", r.lines()));
        assert!(l.full && l.joint.is_turn(), "{:?}", r.lines());
        assert!(r.loose.is_empty(), "{:?}", r.lines());
    }

    #[test]
    fn wheel_rocks_a_lever_through_a_rod() {
        // the "Crank and lever" template: crank 12, rod 40, lever 40, pivots 65.6 apart
        let doc = crate::templates::build(6);
        let mut cache = crate::scene::MeshCache::default();
        let mut input = Input::from_doc(&doc, &mut cache, &[]);
        (input.stuck_gap, input.tight_gap) = (0.2, 0.3);
        let r = run(input, &Progress::default());
        assert!(r.close.is_empty(), "nothing overlaps: {:?}", r.lines());
        let at = |n: &str| r.pieces.iter().position(|p| p.name == n).unwrap_or_else(|| panic!("no {n}: {:?}", r.lines()));
        let (wheel, rod, lever) = (at("Crank wheel"), at("Rod"), at("Lever"));
        let m = r.motions.iter().find(|m| m.piece == wheel).unwrap_or_else(|| panic!("{:?}", r.lines()));
        assert!(m.full, "the wheel goes all the way round: {:?}", r.lines());
        assert!(m.driven.contains(&rod) && m.driven.contains(&lever), "{:?}", r.lines());
        assert_eq!(r.motions.len(), 1, "one linkage, one motion: {:?}", r.lines());
        // the lever rocks through the angle the geometry says: about 39.7°
        let angles: Vec<f64> = m.frames.iter().filter_map(|f| f.poses.iter().find(|p| p.0 == lever)).map(|p| {
            let v = p.1.transform_vector3(DVec3::Y);
            v.x.atan2(v.y).to_degrees()
        }).collect();
        let swing = angles.iter().cloned().fold(f64::MIN, f64::max) - angles.iter().cloned().fold(f64::MAX, f64::min);
        assert!((swing - 39.7).abs() < 1.5, "lever swings {swing:.1}°");
        // and every pin stays in its hole all the way round: the rod's far end stays 40 mm from the lever's pivot
        let o2 = DVec3::new(-30.0 + 12.0 + 40.0, -20.0 + 40.0, 0.0);
        let rod_end = DVec3::new(-30.0 + 12.0 + 40.0, -20.0, 0.0);
        for f in &m.frames {
            if let Some(p) = f.poses.iter().find(|p| p.0 == rod) {
                let e = p.1.transform_point3(rod_end);
                let d = ((e.x - o2.x).powi(2) + (e.y - o2.y).powi(2)).sqrt();
                assert!((d - 40.0).abs() < 0.15, "rod end {d:.2} mm from the lever pivot at {:.0}°", f.q);
            }
        }
    }

    #[test]
    fn lid_lifts_off_a_box() {
        let size = DVec3::new(40.0, 30.0, 20.0);
        let b = parts::container(size, 2.0, 2.0, 0.0);
        // the lid is made lip-up for printing: turn it over and drop its lip into the box
        let mut l = parts::lid(DVec3::new(40.0, 30.0, 6.0), 2.0, 3.0, 0.25, 0.0);
        for v in &mut l.verts {
            *v = DVec3::new(v.x, -v.y, -v.z);
        }
        let lb = l.bounds();
        let l = moved(l, DVec3::new(0.0, 0.0, 17.0 - lb.min.z));
        let r = run(Input { objects: vec![(1, "Box".into(), b, AXES), (2, "Lid".into(), l, AXES)], stuck_gap: 0.2, tight_gap: 0.3 }, &Progress::default());
        assert_eq!(r.pieces.len(), 2, "{:?}", r.lines());
        assert!(r.close.iter().all(|c| !c.overlap), "{:?}", r.lines());
        let lid = r.pieces.iter().position(|p| p.name == "Lid").unwrap();
        let m: Vec<&Motion> = r.motions.iter().filter(|m| m.piece == lid).collect();
        assert_eq!(m.len(), 1, "{:?}", r.lines());
        assert!(matches!(m[0].joint, Joint::Slide { dir } if dir.z.abs() > 0.99), "{:?}", r.lines());
        assert!(m[0].free_hi && m[0].lo.abs() < 0.3, "lifts off, doesn't push down: {:?}", r.lines());
        assert!(r.loose.is_empty());
    }
}
