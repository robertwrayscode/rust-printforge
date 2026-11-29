//! A rough preview of where the slicer will put supports: columns dropped from the
//! overhanging faces down to the plate or to the part below. It's a guide, not the real
//! supports — Bambu Studio builds those when it slices.

use crate::mesh::{Bvh, Mesh};
use glam::DVec3;
use std::collections::HashMap;

/// One support column: from `top` (on the overhang) straight down to `bottom`.
/// `on_part` is true when it lands on the model rather than the plate (leaves a mark there).
#[derive(Clone, Copy, Debug)]
pub struct Column {
    pub top: DVec3,
    pub bottom: DVec3,
    pub on_part: bool,
}

const SPACING: f64 = 4.0;

/// `cos_lim`: faces whose normal points down more steeply than this need support.
pub fn columns(parts: &[(&Mesh, &Bvh)], cos_lim: f64) -> Vec<Column> {
    let mut picked: HashMap<(i64, i64, i64), DVec3> = HashMap::new();
    for (m, _) in parts {
        let minz = m.bounds().min.z.max(0.0);
        for t in 0..m.tris.len() {
            let (n, area) = m.tri_normal_area(t);
            if n.z >= -cos_lim || area < 1e-6 {
                continue;
            }
            let [a, b, c] = m.tri_points(t);
            if a.z.min(b.z).min(c.z) <= minz + 0.1 {
                continue;
            }
            let mut samples = vec![(a + b + c) / 3.0];
            // grid points inside the triangle (seen from above), so big faces get several columns
            let (x0, x1) = (a.x.min(b.x).min(c.x), a.x.max(b.x).max(c.x));
            let (y0, y1) = (a.y.min(b.y).min(c.y), a.y.max(b.y).max(c.y));
            let mut gx = (x0 / SPACING).ceil() * SPACING;
            while gx <= x1 {
                let mut gy = (y0 / SPACING).ceil() * SPACING;
                while gy <= y1 {
                    if let Some(p) = on_tri_xy(a, b, c, gx, gy) {
                        samples.push(p);
                    }
                    gy += SPACING;
                }
                gx += SPACING;
            }
            for p in samples {
                let key = ((p.x / SPACING).floor() as i64, (p.y / SPACING).floor() as i64, (p.z / 3.0).floor() as i64);
                picked.entry(key).or_insert(p);
            }
        }
    }
    let mut out = Vec::with_capacity(picked.len());
    for (_, top) in picked {
        let o = top - DVec3::Z * 0.25;
        let mut best = top.z + 0.01; // distance down to the plate (a hit on the plate level still counts)
        let mut inside = false;
        for (m, bvh) in parts {
            if let Some((t, tri)) = bvh.raycast(m, o, -DVec3::Z, None) {
                if t + 0.25 < best {
                    best = t + 0.25;
                    // the first face below points down: we're inside another solid part
                    inside = m.tri_normal_area(tri as usize).0.z < 0.0;
                }
            }
        }
        if best < 0.6 || inside {
            continue; // something is right underneath already
        }
        let bottom = DVec3::new(top.x, top.y, (top.z - best).max(0.0));
        out.push(Column { top, bottom, on_part: bottom.z > 0.1 });
    }
    out.sort_by(|a, b| (a.top.x, a.top.y, a.top.z).partial_cmp(&(b.top.x, b.top.y, b.top.z)).unwrap());
    out
}

fn on_tri_xy(a: DVec3, b: DVec3, c: DVec3, x: f64, y: f64) -> Option<DVec3> {
    let d = (b.y - c.y) * (a.x - c.x) + (c.x - b.x) * (a.y - c.y);
    if d.abs() < 1e-12 {
        return None;
    }
    let l1 = ((b.y - c.y) * (x - c.x) + (c.x - b.x) * (y - c.y)) / d;
    let l2 = ((c.y - a.y) * (x - c.x) + (a.x - c.x) * (y - c.y)) / d;
    let l3 = 1.0 - l1 - l2;
    if l1 < 0.0 || l2 < 0.0 || l3 < 0.0 {
        return None;
    }
    Some(DVec3::new(x, y, l1 * a.z + l2 * b.z + l3 * c.z))
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::DVec2;

    fn slab(w: f64, z0: f64, z1: f64) -> Mesh {
        let h = w / 2.0;
        let sq = vec![DVec2::new(-h, -h), DVec2::new(h, -h), DVec2::new(h, h), DVec2::new(-h, h)];
        crate::shapes::extrude(&[vec![sq]], z0, z1)
    }

    #[test]
    fn t_shape_gets_columns_under_the_arms_only() {
        // a mushroom: stem 10x10x20, cap 40x40x5 on top
        let mut m = slab(10.0, 0.0, 20.0);
        let cap = slab(40.0, 20.0, 25.0);
        m.append(&cap);
        let bvh = Bvh::build(&m);
        let cols = columns(&[(&m, &bvh)], (45f64).to_radians().cos());
        assert!(cols.len() > 20, "{}", cols.len());
        for c in &cols {
            assert!((c.top.z - 20.0).abs() < 0.01);
            assert!(c.bottom.z.abs() < 0.01);
            assert!(c.top.x.abs() > 4.9 || c.top.y.abs() > 4.9, "column inside the stem at {:?}", c.top);
        }
        // a plain box needs none
        let b = slab(20.0, 0.0, 20.0);
        let bb = Bvh::build(&b);
        assert!(columns(&[(&b, &bb)], (45f64).to_radians().cos()).is_empty());
    }
}
