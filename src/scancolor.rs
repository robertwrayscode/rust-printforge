//! Colour scans: read the colour a scanner saved (texture image, vertex colours or face
//! colours), sharpen the mesh where colours change, and boil the millions of scan colours
//! down to a few filaments.

use crate::mesh::{Aabb, Bvh, Mesh, NO_COLOR};
use glam::{DVec2, DVec3};

/// The colour a model came with, indexed like the mesh it was read with.
#[derive(Clone, Default)]
pub struct Source {
    /// per-vertex colour (0..1)
    pub vert_rgb: Option<Vec<[f32; 3]>>,
    /// per-triangle flat colour (0..1)
    pub tri_rgb: Vec<Option<[f32; 3]>>,
    /// per-triangle texture: (image index, uv at each corner)
    pub tri_uv: Vec<Option<(usize, [DVec2; 3])>>,
    pub images: Vec<image::RgbImage>,
}

impl Source {
    pub fn is_empty(&self) -> bool {
        self.vert_rgb.is_none() && self.tri_rgb.iter().all(|c| c.is_none()) && self.tri_uv.iter().all(|c| c.is_none())
    }
}

fn sample_img(img: &image::RgbImage, uv: DVec2) -> [f32; 3] {
    let (w, h) = (img.width() as f64, img.height() as f64);
    let u = uv.x.rem_euclid(1.0) * w - 0.5;
    let v = (1.0 - uv.y.rem_euclid(1.0)) * h - 0.5;
    let (x0, y0) = (u.floor(), v.floor());
    let (fx, fy) = ((u - x0) as f32, (v - y0) as f32);
    let px = |x: f64, y: f64| {
        let p = img.get_pixel((x.clamp(0.0, w - 1.0)) as u32, (y.clamp(0.0, h - 1.0)) as u32);
        [p[0] as f32 / 255.0, p[1] as f32 / 255.0, p[2] as f32 / 255.0]
    };
    let (a, b, c, d) = (px(x0, y0), px(x0 + 1.0, y0), px(x0, y0 + 1.0), px(x0 + 1.0, y0 + 1.0));
    let mut o = [0.0; 3];
    for k in 0..3 {
        o[k] = (a[k] * (1.0 - fx) + b[k] * fx) * (1.0 - fy) + (c[k] * (1.0 - fx) + d[k] * fx) * fy;
    }
    o
}

/// Looks colours up on the original mesh.
struct Sampler<'a> {
    m: &'a Mesh,
    bvh: Bvh,
    src: &'a Source,
    eps: f64,
}

impl<'a> Sampler<'a> {
    fn new(m: &'a Mesh, src: &'a Source) -> Self {
        let eps = (m.bounds().size().length() * 1e-5).max(1e-6);
        Sampler { m, bvh: Bvh::build(m), src, eps }
    }

    /// colour on triangle `t` at barycentric (a, b, c)
    fn at_tri(&self, t: usize, w: DVec3) -> [f32; 3] {
        if let Some(Some((img, uv))) = self.src.tri_uv.get(t) {
            if let Some(im) = self.src.images.get(*img) {
                return sample_img(im, uv[0] * w.x + uv[1] * w.y + uv[2] * w.z);
            }
        }
        if let Some(vc) = &self.src.vert_rgb {
            let tri = self.m.tris[t];
            let mut o = [0.0; 3];
            for k in 0..3 {
                o[k] = vc[tri[0] as usize][k] * w.x as f32 + vc[tri[1] as usize][k] * w.y as f32 + vc[tri[2] as usize][k] * w.z as f32;
            }
            return o;
        }
        self.src.tri_rgb.get(t).copied().flatten().unwrap_or([0.8, 0.8, 0.8])
    }

    /// the original triangle nearest `p`, with barycentric coordinates
    fn locate(&self, p: DVec3) -> Option<(usize, DVec3)> {
        let mut cand = vec![];
        let mut r = self.eps;
        for _ in 0..8 {
            cand.clear();
            self.bvh.query_box(&Aabb { min: p - DVec3::splat(r), max: p + DVec3::splat(r) }, &mut cand);
            if !cand.is_empty() {
                break;
            }
            r *= 10.0;
        }
        let mut best: Option<(usize, DVec3, f64)> = None;
        for &t in &cand {
            let [a, b, c] = self.m.tri_points(t as usize);
            let (q, w) = closest_on_tri(p, a, b, c);
            let d = q.distance_squared(p);
            if best.map(|x| d < x.2).unwrap_or(true) {
                best = Some((t as usize, w, d));
            }
        }
        best.map(|(t, w, _)| (t, w))
    }

    fn at(&self, p: DVec3) -> [f32; 3] {
        self.locate(p).map(|(t, w)| self.at_tri(t, w)).unwrap_or([0.8, 0.8, 0.8])
    }
}

fn closest_on_tri(p: DVec3, a: DVec3, b: DVec3, c: DVec3) -> (DVec3, DVec3) {
    // Ericson, Real-Time Collision Detection 5.1.5
    let (ab, ac, ap) = (b - a, c - a, p - a);
    let (d1, d2) = (ab.dot(ap), ac.dot(ap));
    if d1 <= 0.0 && d2 <= 0.0 {
        return (a, DVec3::new(1.0, 0.0, 0.0));
    }
    let bp = p - b;
    let (d3, d4) = (ab.dot(bp), ac.dot(bp));
    if d3 >= 0.0 && d4 <= d3 {
        return (b, DVec3::new(0.0, 1.0, 0.0));
    }
    let vc = d1 * d4 - d3 * d2;
    if vc <= 0.0 && d1 >= 0.0 && d3 <= 0.0 {
        let v = d1 / (d1 - d3);
        return (a + ab * v, DVec3::new(1.0 - v, v, 0.0));
    }
    let cp = p - c;
    let (d5, d6) = (ab.dot(cp), ac.dot(cp));
    if d6 >= 0.0 && d5 <= d6 {
        return (c, DVec3::new(0.0, 0.0, 1.0));
    }
    let vb = d5 * d2 - d1 * d6;
    if vb <= 0.0 && d2 >= 0.0 && d6 <= 0.0 {
        let w = d2 / (d2 - d6);
        return (a + ac * w, DVec3::new(1.0 - w, 0.0, w));
    }
    let va = d3 * d6 - d5 * d4;
    if va <= 0.0 && (d4 - d3) >= 0.0 && (d5 - d6) >= 0.0 {
        let w = (d4 - d3) / ((d4 - d3) + (d5 - d6));
        return (b + (c - b) * w, DVec3::new(0.0, 1.0 - w, w));
    }
    let denom = 1.0 / (va + vb + vc);
    let (v, w) = (vb * denom, vc * denom);
    (a + ab * v + ac * w, DVec3::new(1.0 - v - w, v, w))
}

// ------------------------------------------------------------------ colour maths

/// sRGB (0..1) to CIE Lab, so distances match what eyes see.
pub fn lab(c: [f32; 3]) -> [f32; 3] {
    let lin = |v: f32| if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) };
    let (r, g, b) = (lin(c[0]), lin(c[1]), lin(c[2]));
    let x = (0.4124 * r + 0.3576 * g + 0.1805 * b) / 0.95047;
    let y = 0.2126 * r + 0.7152 * g + 0.0722 * b;
    let z = (0.0193 * r + 0.1192 * g + 0.9505 * b) / 1.08883;
    let f = |t: f32| if t > 0.008856 { t.cbrt() } else { 7.787 * t + 16.0 / 116.0 };
    let (fx, fy, fz) = (f(x), f(y), f(z));
    [116.0 * fy - 16.0, 500.0 * (fx - fy), 200.0 * (fy - fz)]
}

pub fn delta_e(a: [f32; 3], b: [f32; 3]) -> f32 {
    let (p, q) = (lab(a), lab(b));
    ((p[0] - q[0]).powi(2) + (p[1] - q[1]).powi(2) + (p[2] - q[2]).powi(2)).sqrt()
}

pub fn to_u8(c: [f32; 3]) -> [u8; 3] {
    [(c[0].clamp(0.0, 1.0) * 255.0).round() as u8, (c[1].clamp(0.0, 1.0) * 255.0).round() as u8, (c[2].clamp(0.0, 1.0) * 255.0).round() as u8]
}

pub fn from_u8(c: [u8; 3]) -> [f32; 3] {
    [c[0] as f32 / 255.0, c[1] as f32 / 255.0, c[2] as f32 / 255.0]
}

// ------------------------------------------------------------------ baking

/// A mesh with one scan colour per triangle.
#[derive(Clone)]
pub struct Baked {
    pub mesh: Mesh,
    pub rgb: Vec<[f32; 3]>,
}

/// Give every triangle the scan's colour. With `sharpen`, triangles are split where the
/// colour changes so edges between colours stay crisp (up to `budget` triangles).
pub fn bake(m: &Mesh, src: &Source, sharpen: bool, budget: usize) -> Baked {
    let s = Sampler::new(m, src);
    let mut mesh = m.clone();
    if sharpen && mesh.tris.len() < budget {
        let diag = m.bounds().size().length();
        let min_edge = (diag / 1500.0).max(0.15);
        let want = |a: DVec3, b: DVec3| {
            let (ca, cb, cm) = (s.at(a), s.at(b), s.at((a + b) * 0.5));
            delta_e(ca, cb) > 12.0 || delta_e(ca, cm) > 12.0 || delta_e(cm, cb) > 12.0
        };
        mesh = mesh.subdivide_where(min_edge, budget, &want);
    }
    // average a few points inside each triangle so speckle in the scan doesn't decide it
    let rgb = (0..mesh.tris.len())
        .map(|t| {
            let [a, b, c] = mesh.tri_points(t);
            let pts = [(a + b + c) / 3.0, a * 0.6 + b * 0.2 + c * 0.2, a * 0.2 + b * 0.6 + c * 0.2, a * 0.2 + b * 0.2 + c * 0.6];
            let mut o = [0.0f32; 3];
            for p in pts {
                let c = s.at(p);
                for k in 0..3 {
                    o[k] += c[k] / 4.0;
                }
            }
            o
        })
        .collect();
    Baked { mesh, rgb }
}

// ------------------------------------------------------------------ filaments

/// A colour scan after import: the baked colours, the reduced palette, and which filament
/// each palette colour prints with.
#[derive(Clone)]
pub struct ScanColours {
    pub baked: Baked,
    pub palette: Palette,
    pub map: Vec<u8>,
}

impl ScanColours {
    /// Write the filament of every triangle into `mesh` (same triangles as the baked mesh).
    pub fn apply(&self, mesh: &mut Mesh) {
        for (t, a) in self.palette.assign.iter().enumerate() {
            if t < mesh.colors.len() {
                mesh.colors[t] = self.map.get(*a as usize).copied().unwrap_or(0);
            }
        }
    }
}

/// Pick a filament for each palette colour: one already loaded if it's close enough,
/// otherwise a new filament of that colour (up to 24 in total).
pub fn map_to_filaments(pal: &Palette, filaments: &mut Vec<crate::scene::Filament>) -> Vec<u8> {
    pal.colors
        .iter()
        .map(|c| {
            let cf = from_u8(*c);
            let best = filaments.iter().enumerate().map(|(i, f)| (i, delta_e(cf, from_u8(f.color)))).min_by(|a, b| a.1.total_cmp(&b.1));
            match best {
                Some((i, d)) if d < 12.0 || filaments.len() >= 24 => i as u8,
                _ => {
                    filaments.push(crate::scene::Filament { name: format!("Scan colour {}", filaments.len() + 1), color: *c, material: "PLA".into() });
                    (filaments.len() - 1) as u8
                }
            }
        })
        .collect()
}

/// Merge vertices at the same spot without dropping or reordering any triangle, so per-
/// triangle colour data still lines up. Vertex colours follow the first vertex at each spot.
fn weld_keeping_faces(m: &Mesh, src: &Source) -> (Mesh, Source) {
    let eps = (m.bounds().size().length() * 1e-7).max(1e-7);
    let inv = 1.0 / eps;
    let mut map: std::collections::HashMap<(i64, i64, i64), u32> = std::collections::HashMap::new();
    let mut remap = vec![0u32; m.verts.len()];
    let mut out = Mesh::new();
    let mut vc: Vec<[f32; 3]> = vec![];
    for (i, v) in m.verts.iter().enumerate() {
        let key = ((v.x * inv).round() as i64, (v.y * inv).round() as i64, (v.z * inv).round() as i64);
        let id = *map.entry(key).or_insert_with(|| {
            out.verts.push(*v);
            if let Some(c) = &src.vert_rgb {
                vc.push(c.get(i).copied().unwrap_or([0.8, 0.8, 0.8]));
            }
            (out.verts.len() - 1) as u32
        });
        remap[i] = id;
    }
    out.tris = m.tris.iter().map(|t| [remap[t[0] as usize], remap[t[1] as usize], remap[t[2] as usize]]).collect();
    out.colors = m.colors.clone();
    let mut s = src.clone();
    if s.vert_rgb.is_some() {
        s.vert_rgb = Some(vc);
    }
    (out, s)
}

/// Bake, reduce to `k` colours and match filaments, ready to put in the scene.
pub fn import(mesh: &Mesh, src: &Source, k: usize, filaments: &mut Vec<crate::scene::Filament>) -> (Mesh, ScanColours) {
    let n = mesh.tris.len();
    let sharpen = n < 500_000;
    let budget = (n * 4).clamp(200_000, 1_500_000);
    // models from games and museums split their vertices along texture seams; join them so
    // the surface is one closed piece (needed for sharpening, cutting and printing)
    let (wm, wsrc) = weld_keeping_faces(mesh, src);
    let mut baked = bake(&wm, &wsrc, sharpen, budget);
    let keep: Vec<usize> = (0..baked.mesh.tris.len()).filter(|&t| { let tr = baked.mesh.tris[t]; tr[0] != tr[1] && tr[1] != tr[2] && tr[0] != tr[2] }).collect();
    if keep.len() < baked.mesh.tris.len() {
        baked.mesh.tris = keep.iter().map(|&t| baked.mesh.tris[t]).collect();
        baked.mesh.colors = keep.iter().map(|&t| baked.mesh.colors[t]).collect();
        baked.rgb = keep.iter().map(|&t| baked.rgb[t]).collect();
        baked.mesh.compact();
    }
    let palette = reduce(&baked, k);
    let map = map_to_filaments(&palette, filaments);
    let sc = ScanColours { baked, palette, map };
    let mut out = sc.baked.mesh.clone();
    sc.apply(&mut out);
    (out, sc)
}

// ------------------------------------------------------------------ reducing colours

/// A handful of colours standing in for all the scan's colours.
#[derive(Clone, Debug)]
pub struct Palette {
    pub colors: Vec<[u8; 3]>,
    /// share of the surface each colour covers (0..1)
    pub share: Vec<f64>,
    /// which palette colour each triangle got
    pub assign: Vec<u8>,
}

/// k-means in Lab space, weighted by triangle area; the same input always gives the same answer.
pub fn reduce(b: &Baked, k: usize) -> Palette {
    let want = k.clamp(1, 16);
    // find more colours than asked for, then merge the least important pairs, so a small but
    // very different colour (an eye) outlives a slightly different shade of a big one
    let k = (want * 2).clamp(want, 16).max(10.min(16));
    let n = b.rgb.len();
    let labs: Vec<[f32; 3]> = b.rgb.iter().map(|c| lab(*c)).collect();
    let area: Vec<f64> = (0..n).map(|t| b.mesh.tri_normal_area(t).1.max(1e-9)).collect();
    // a few thousand samples is plenty to place the centres
    let stride = (n / 20000).max(1);
    let idx: Vec<usize> = (0..n).step_by(stride).collect();
    let d2 = |a: &[f32; 3], b: &[f32; 3]| (a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2);
    // k-means++ seeding, deterministic: always take the farthest point (area-weighted)
    let mut centres: Vec<[f32; 3]> = vec![];
    let mean = {
        let mut m = [0.0f64; 3];
        let mut w = 0.0;
        for &i in &idx {
            for c in 0..3 {
                m[c] += labs[i][c] as f64 * area[i];
            }
            w += area[i];
        }
        [(m[0] / w) as f32, (m[1] / w) as f32, (m[2] / w) as f32]
    };
    // start from the most common-looking colour: the sample nearest the mean
    let first = idx.iter().min_by(|a, b| d2(&labs[**a], &mean).total_cmp(&d2(&labs[**b], &mean))).copied().unwrap_or(0);
    centres.push(labs[first]);
    let mut dist: Vec<f32> = idx.iter().map(|&i| d2(&labs[i], &centres[0])).collect();
    while centres.len() < k {
        let (bi, _) = idx.iter().enumerate().map(|(j, &i)| (j, dist[j] as f64 * area[i].sqrt())).fold((0, -1.0), |a, b| if b.1 > a.1 { b } else { a });
        let c = labs[idx[bi]];
        if dist[bi] < 1.0 {
            break; // fewer distinct colours than asked for
        }
        centres.push(c);
        for (j, &i) in idx.iter().enumerate() {
            dist[j] = dist[j].min(d2(&labs[i], &c));
        }
    }
    for _ in 0..25 {
        let mut sum = vec![[0.0f64; 3]; centres.len()];
        let mut w = vec![0.0f64; centres.len()];
        for &i in &idx {
            let c = (0..centres.len()).min_by(|a, b| d2(&labs[i], &centres[*a]).total_cmp(&d2(&labs[i], &centres[*b]))).unwrap();
            for q in 0..3 {
                sum[c][q] += labs[i][q] as f64 * area[i];
            }
            w[c] += area[i];
        }
        let mut moved = 0.0f32;
        for c in 0..centres.len() {
            if w[c] > 0.0 {
                let nc = [(sum[c][0] / w[c]) as f32, (sum[c][1] / w[c]) as f32, (sum[c][2] / w[c]) as f32];
                moved = moved.max(d2(&nc, &centres[c]));
                centres[c] = nc;
            }
        }
        if moved < 0.01 {
            break;
        }
    }
    // final assignment of every triangle, and each centre's average real colour
    let mut assign = vec![0u8; n];
    let mut rgb_sum = vec![[0.0f64; 3]; centres.len()];
    let mut share = vec![0.0f64; centres.len()];
    for t in 0..n {
        let c = (0..centres.len()).min_by(|a, b| d2(&labs[t], &centres[*a]).total_cmp(&d2(&labs[t], &centres[*b]))).unwrap();
        assign[t] = c as u8;
        for q in 0..3 {
            rgb_sum[c][q] += b.rgb[t][q] as f64 * area[t];
        }
        share[c] += area[t];
    }
    // fold tiny clusters (blends along colour edges, specks) into their nearest neighbour
    loop {
        let total: f64 = share.iter().sum::<f64>().max(1e-12);
        let live: Vec<usize> = (0..centres.len()).filter(|c| share[*c] > 0.0).collect();
        if live.len() <= 1 {
            break;
        }
        // small AND close to another colour: a blend or a speck. Small but different
        // colours (eyes, a logo) are kept.
        // also: a smallish colour lying between two others is the blend along their edge
        let between = |c: usize| -> bool {
            live.iter().any(|&a| {
                live.iter().any(|&b| {
                    if a == c || b == c || a >= b {
                        return false;
                    }
                    // blends are mixes of the two colours as stored (sRGB), so test there
                    let avg = |k: usize| -> [f32; 3] { let w = share[k].max(1e-12); [(rgb_sum[k][0] / w) as f32, (rgb_sum[k][1] / w) as f32, (rgb_sum[k][2] / w) as f32] };
                    let (pa, pb, pc) = (avg(a), avg(b), avg(c));
                    let ab = [pb[0] - pa[0], pb[1] - pa[1], pb[2] - pa[2]];
                    let ac = [pc[0] - pa[0], pc[1] - pa[1], pc[2] - pa[2]];
                    let l2 = ab[0] * ab[0] + ab[1] * ab[1] + ab[2] * ab[2];
                    if l2 < 0.01 {
                        return false;
                    }
                    let t = ((ab[0] * ac[0] + ab[1] * ac[1] + ab[2] * ac[2]) / l2).clamp(0.0, 1.0);
                    let q = [pa[0] + ab[0] * t, pa[1] + ab[1] * t, pa[2] + ab[2] * t];
                    t > 0.1 && t < 0.9 && d2(&q, &pc) < 0.06 * 0.06 && share[c] < share[a].min(share[b])
                })
            })
        };
        let candidates: Vec<usize> = live
            .iter()
            .copied()
            .filter(|&c| {
                let f = share[c] / total;
                (f < 0.02 && live.iter().any(|&o| o != c && d2(&centres[c], &centres[o]) < 28.0 * 28.0)) || (f < 0.12 && between(c))
            })
            .collect();
        let Some(&small) = candidates.iter().min_by(|a, b| share[**a].total_cmp(&share[**b])) else { break };
        let into = *live.iter().filter(|c| **c != small).min_by(|a, b| d2(&centres[small], &centres[**a]).total_cmp(&d2(&centres[small], &centres[**b]))).unwrap();
        for q in 0..3 {
            rgb_sum[into][q] += rgb_sum[small][q];
            rgb_sum[small][q] = 0.0;
        }
        share[into] += share[small];
        share[small] = 0.0;
        for a in assign.iter_mut() {
            if *a as usize == small {
                *a = into as u8;
            }
        }
    }
    // merge down to the number asked for: the pair that's closest, weighted by how little
    // surface the smaller one covers
    loop {
        let live: Vec<usize> = (0..centres.len()).filter(|c| share[*c] > 0.0).collect();
        if live.len() <= want {
            break;
        }
        let total: f64 = share.iter().sum::<f64>().max(1e-12);
        let mut best = (0, 0, f64::MAX);
        for (i, &a) in live.iter().enumerate() {
            for &b2 in &live[i + 1..] {
                let cost = d2(&centres[a], &centres[b2]) as f64 * (share[a].min(share[b2]) / total).sqrt();
                if cost < best.2 {
                    best = (a, b2, cost);
                }
            }
        }
        let (a, b2, _) = best;
        let (keep_c, gone) = if share[a] >= share[b2] { (a, b2) } else { (b2, a) };
        let (wa, wb) = (share[keep_c], share[gone]);
        for q in 0..3 {
            centres[keep_c][q] = ((centres[keep_c][q] as f64 * wa + centres[gone][q] as f64 * wb) / (wa + wb)) as f32;
            rgb_sum[keep_c][q] += rgb_sum[gone][q];
            rgb_sum[gone][q] = 0.0;
        }
        share[keep_c] += share[gone];
        share[gone] = 0.0;
        for x in assign.iter_mut() {
            if *x as usize == gone {
                *x = keep_c as u8;
            }
        }
    }
    // drop the emptied clusters
    let keep: Vec<usize> = (0..centres.len()).filter(|c| share[*c] > 0.0).collect();
    let mut pack = vec![0u8; centres.len()];
    for (n, &c) in keep.iter().enumerate() {
        pack[c] = n as u8;
    }
    for a in assign.iter_mut() {
        *a = pack[*a as usize];
    }
    let rgb_sum: Vec<[f64; 3]> = keep.iter().map(|&c| rgb_sum[c]).collect();
    let share: Vec<f64> = keep.iter().map(|&c| share[c]).collect();
    let total: f64 = share.iter().sum::<f64>().max(1e-12);
    let mut colors: Vec<[u8; 3]> = (0..share.len()).map(|c| if share[c] > 0.0 { to_u8([(rgb_sum[c][0] / share[c]) as f32, (rgb_sum[c][1] / share[c]) as f32, (rgb_sum[c][2] / share[c]) as f32]) } else { [200, 200, 200] }).collect();
    let mut share: Vec<f64> = share.iter().map(|s| s / total).collect();
    // biggest first
    let mut order: Vec<usize> = (0..colors.len()).collect();
    order.sort_by(|a, b| share[*b].total_cmp(&share[*a]));
    let mut remap = vec![0u8; colors.len()];
    for (new, &old) in order.iter().enumerate() {
        remap[old] = new as u8;
    }
    colors = order.iter().map(|&o| colors[o]).collect();
    share = order.iter().map(|&o| share[o]).collect();
    for a in &mut assign {
        *a = remap[*a as usize];
    }
    Palette { colors, share, assign }
}

/// Give `dst`'s uncoloured triangles the colour of the nearest triangle of `src`.
pub fn fill_unset_from(src: &Mesh, dst: &mut Mesh) {
    if !dst.colors.iter().any(|c| *c == NO_COLOR) || src.colors.iter().all(|c| *c == NO_COLOR) {
        return;
    }
    let mut tmp = dst.clone();
    transfer_colors(src, &mut tmp);
    for (t, c) in dst.colors.iter_mut().enumerate() {
        if *c == NO_COLOR {
            *c = tmp.colors[t];
        }
    }
}

/// Copy per-triangle colours from `src` onto `dst` by nearest surface (after the mesh was
/// simplified, cut or patched).
pub fn transfer_colors(src: &Mesh, dst: &mut Mesh) {
    if src.colors.iter().all(|c| *c == NO_COLOR) {
        return;
    }
    let bvh = Bvh::build(src);
    let eps = (src.bounds().size().length() * 1e-4).max(1e-4);
    let mut cand = vec![];
    for t in 0..dst.tris.len() {
        let p = dst.tri_centroid(t);
        let mut r = eps;
        let mut best: Option<(u32, f64)> = None;
        for _ in 0..10 {
            cand.clear();
            bvh.query_box(&Aabb { min: p - DVec3::splat(r), max: p + DVec3::splat(r) }, &mut cand);
            for &c in &cand {
                let [a, b, cc] = src.tri_points(c as usize);
                let d = closest_on_tri(p, a, b, cc).0.distance_squared(p);
                if best.map(|x| d < x.1).unwrap_or(true) {
                    best = Some((c, d));
                }
            }
            if best.is_some() {
                break;
            }
            r *= 4.0;
        }
        if let Some((c, _)) = best {
            dst.colors[t] = src.colors[c as usize];
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn two_tone_plane() -> (Mesh, Source) {
        // a 100 x 100 square made of two big triangles; left half red, right half blue
        let mut m = Mesh::new();
        let a = m.add_vert(DVec3::new(0.0, 0.0, 0.0));
        let b = m.add_vert(DVec3::new(100.0, 0.0, 0.0));
        let c = m.add_vert(DVec3::new(100.0, 100.0, 0.0));
        let d = m.add_vert(DVec3::new(0.0, 100.0, 0.0));
        m.add_tri(a, b, c);
        m.add_tri(a, c, d);
        let img = image::RgbImage::from_fn(64, 64, |x, _| if x < 32 { image::Rgb([220, 30, 30]) } else { image::Rgb([30, 60, 220]) });
        let uv = |p: DVec3| DVec2::new(p.x / 100.0, p.y / 100.0);
        let tri_uv = (0..2).map(|t| Some((0, { let [p, q, r] = m.tri_points(t); [uv(p), uv(q), uv(r)] }))).collect();
        (m.clone(), Source { vert_rgb: None, tri_rgb: vec![None; 2], tri_uv, images: vec![img] })
    }

    #[test]
    fn texture_is_sampled_and_edges_sharpened() {
        let (m, src) = two_tone_plane();
        let plain = bake(&m, &src, false, 100_000);
        assert_eq!(plain.mesh.tris.len(), 2);
        let sharp = bake(&m, &src, true, 100_000);
        assert!(sharp.mesh.tris.len() > 50, "{}", sharp.mesh.tris.len());
        let pal = reduce(&sharp, 2);
        assert_eq!(pal.colors.len(), 2);
        // one reddish, one bluish, sharing the surface about evenly
        assert!(pal.colors.iter().any(|c| c[0] > 150 && c[2] < 100));
        assert!(pal.colors.iter().any(|c| c[2] > 150 && c[0] < 100));
        assert!((pal.share[0] - 0.5).abs() < 0.15, "{:?}", pal.share);
        // triangles left of x = 45 are red, right of 55 are blue
        let red = pal.colors.iter().position(|c| c[0] > 150).unwrap() as u8;
        for t in 0..sharp.mesh.tris.len() {
            let x = sharp.mesh.tri_centroid(t).x;
            if x < 45.0 {
                assert_eq!(pal.assign[t], red);
            } else if x > 55.0 {
                assert_ne!(pal.assign[t], red);
            }
        }
    }

    #[test]
    fn asking_for_more_colours_than_exist_gives_fewer() {
        let (m, src) = two_tone_plane();
        let b = bake(&m, &src, true, 100_000);
        let pal = reduce(&b, 6);
        assert!(pal.colors.len() <= 4, "{:?}", pal.colors);
    }

    #[test]
    fn colours_survive_simplifying() {
        let mut s = crate::shapes::Shape::Sphere { steps: 64 }.generate(DVec3::splat(100.0));
        for t in 0..s.tris.len() {
            s.colors[t] = if s.tri_centroid(t).z > 0.0 { 1 } else { 2 };
        }
        let mut d = crate::bigprint::simplify(&s, 1500);
        d.colors = vec![NO_COLOR; d.tris.len()];
        transfer_colors(&s, &mut d);
        for t in 0..d.tris.len() {
            let z = d.tri_centroid(t).z;
            if z > 5.0 {
                assert_eq!(d.colors[t], 1);
            } else if z < -5.0 {
                assert_eq!(d.colors[t], 2);
            }
        }
    }
}
