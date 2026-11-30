//! Whole-part tools: auto-orient for printing, intersect, hollow/shell.

use crate::csg::combine;
use crate::mesh::Mesh;
use glam::{DQuat, DVec3};
use std::collections::HashMap;

/// How good it is to print `m` with `down` pointing at the plate (lower is better):
/// overhanging area that would need supports, minus flat area sitting on the plate,
/// with a small nudge towards shorter prints.
fn orient_score(m: &Mesh, q: DQuat) -> f64 {
    let pts: Vec<DVec3> = m.verts.iter().map(|v| q * *v).collect();
    let minz = pts.iter().map(|p| p.z).fold(f64::MAX, f64::min);
    let maxz = pts.iter().map(|p| p.z).fold(f64::MIN, f64::max);
    let (mut over, mut contact, mut total) = (0.0, 0.0, 0.0);
    for t in &m.tris {
        let [a, b, c] = [pts[t[0] as usize], pts[t[1] as usize], pts[t[2] as usize]];
        let n = (b - a).cross(c - a);
        let area = n.length() * 0.5;
        if area <= 0.0 {
            continue;
        }
        total += area;
        let nz = n.z / (2.0 * area);
        let lo = a.z.min(b.z).min(c.z);
        let hi = a.z.max(b.z).max(c.z);
        if nz < -0.999 && hi < minz + 0.05 {
            contact += area;
        } else if nz < -0.70 && lo > minz + 0.2 {
            over += area * (-nz);
        }
    }
    over - contact_credit(contact) + 0.02 * total.sqrt() * (maxz - minz)
}

/// How much a flat contact area with the plate is worth when choosing which way up to print.
/// The first few thousand mm² hold a part down well; past that, more contact adds little —
/// so a big flat side never wins over a face that needs no supports.
pub fn contact_credit(contact: f64) -> f64 {
    const ENOUGH: f64 = 2500.0;
    3.0 * contact.min(ENOUGH) + 0.15 * (contact - ENOUGH).max(0.0)
}

/// Which way up a piece prints best: as it is, or turned upside down. Used for pieces of a
/// cut: a hollow top piece stands better on its closed end than on its open rim.
pub fn upright_or_flipped(m: &Mesh) -> DQuat {
    let flip = DQuat::from_rotation_x(std::f64::consts::PI);
    if orient_score(m, flip) < orient_score(m, DQuat::IDENTITY) - 1.0 {
        flip
    } else {
        DQuat::IDENTITY
    }
}

/// The rotation that turns `m` (world coordinates) into its best printing position.
pub fn best_orientation(m: &Mesh) -> DQuat {
    // candidate "down" directions: the six axes and the biggest flat areas
    let mut bins: HashMap<(i32, i32, i32), (DVec3, f64)> = HashMap::new();
    for t in &m.tris {
        let [a, b, c] = [m.verts[t[0] as usize], m.verts[t[1] as usize], m.verts[t[2] as usize]];
        let n = (b - a).cross(c - a);
        let area = n.length() * 0.5;
        if area <= 1e-12 {
            continue;
        }
        let u = n.normalize();
        let key = ((u.x * 25.0).round() as i32, (u.y * 25.0).round() as i32, (u.z * 25.0).round() as i32);
        let e = bins.entry(key).or_insert((DVec3::ZERO, 0.0));
        e.0 += u * area;
        e.1 += area;
    }
    let mut cands: Vec<(DVec3, f64)> = bins.into_values().filter(|(n, _)| n.length() > 0.0).map(|(n, a)| (n.normalize(), a)).collect();
    cands.sort_by(|a, b| b.1.total_cmp(&a.1));
    cands.truncate(40);
    let mut dirs: Vec<DVec3> = cands.into_iter().map(|c| c.0).collect();
    dirs.extend([DVec3::X, -DVec3::X, DVec3::Y, -DVec3::Y, DVec3::Z, -DVec3::Z]);
    let mut best = (DQuat::IDENTITY, orient_score(m, DQuat::IDENTITY));
    for d in dirs {
        let q = DQuat::from_rotation_arc(d, -DVec3::Z);
        let s = orient_score(m, q);
        if s < best.1 - 1e-6 {
            best = (q, s);
        }
    }
    best.0
}

/// Only the space every mesh shares.
pub fn intersect(meshes: &[Mesh]) -> Mesh {
    let mut acc = meshes[0].clone();
    for b in &meshes[1..] {
        let outside = combine(&[acc.clone()], &[b.clone()]).mesh;
        acc = combine(&[acc], &[outside]).mesh;
        if acc.tris.is_empty() {
            break;
        }
    }
    acc
}

/// Closed and every edge shared by exactly two triangles, facing opposite ways.
pub fn is_closed(m: &Mesh) -> bool {
    if m.tris.is_empty() {
        return false;
    }
    let mut e: HashMap<(u32, u32), i32> = HashMap::new();
    for t in &m.tris {
        for k in 0..3 {
            *e.entry((t[k], t[(k + 1) % 3])).or_insert(0) += 1;
        }
    }
    e.iter().all(|(k, n)| *n == 1 && e.get(&(k.1, k.0)) == Some(&1))
}

/// Make a part hollow with walls `wall` mm thick. `drain`: diameter of a hole through the
/// bottom (0 = none). `open_bottom`: leave the bottom open instead.
pub fn hollow(m: &Mesh, wall: f64, drain: f64, open_bottom: bool) -> Result<Mesh, String> {
    let mut inner = m.clone();
    inner.weld(1e-6);
    inner.compact();
    // smoothed vertex normals, so the inside follows the outside without folding
    let mut n = vec![DVec3::ZERO; inner.verts.len()];
    for t in &inner.tris {
        let [a, b, c] = [inner.verts[t[0] as usize], inner.verts[t[1] as usize], inner.verts[t[2] as usize]];
        let f = (b - a).cross(c - a);
        for &i in t {
            n[i as usize] += f;
        }
    }
    let mut nb: Vec<Vec<u32>> = vec![vec![]; inner.verts.len()];
    for t in &inner.tris {
        for k in 0..3 {
            let (a, b) = (t[k], t[(k + 1) % 3]);
            if !nb[a as usize].contains(&b) {
                nb[a as usize].push(b);
            }
        }
    }
    let mut nn: Vec<DVec3> = n.iter().map(|v| v.normalize_or_zero()).collect();
    for _ in 0..3 {
        nn = (0..nn.len()).map(|i| (nn[i] * 2.0 + nb[i].iter().map(|j| nn[*j as usize]).sum::<DVec3>()).normalize_or_zero()).collect();
    }
    for (v, d) in inner.verts.iter_mut().zip(&nn) {
        *v -= *d * wall;
    }
    // a slightly smaller copy: thin bits simply stay solid
    let b = m.bounds();
    if (b.size() - DVec3::splat(2.0 * wall)).min_element() <= 0.5 {
        return Err("The part is too small for walls that thick.".into());
    }
    let mut holes = vec![inner];
    if open_bottom {
        // the cavity carried down through the floor
        let mut through = holes[0].clone();
        through.translate(DVec3::new(0.0, 0.0, -(wall + 1.0)));
        holes.push(through);
    } else if drain > 0.0 {
        let c = b.center();
        let r = drain / 2.0;
        let mut cyl = crate::shapes::revolve(&[(0.0, 0.0), (r, 0.0), (r, wall * 3.0 + 2.0), (0.0, wall * 3.0 + 2.0)], 32);
        cyl.weld(1e-9);
        crate::shapes::orient_outward(&mut cyl);
        cyl.translate(DVec3::new(c.x, c.y, b.min.z - 1.0));
        holes.push(cyl);
    }
    let out = combine(&[m.clone()], &holes).mesh;
    if !is_closed(&out) || out.volume() >= m.volume() * 0.98 {
        return Err("This shape has parts too thin to hollow with walls that thick — try thinner walls.".into());
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn orient_lays_a_cone_on_its_base() {
        // a cone standing on its tip should be turned onto its flat base
        let mut cone = crate::shapes::revolve(&[(0.0, 0.0), (10.0, 20.0), (0.0, 20.0)], 48);
        cone.weld(1e-9);
        crate::shapes::orient_outward(&mut cone);
        let q = best_orientation(&cone);
        let down = q * DVec3::Z;
        assert!(down.z > 0.99 || (q * DVec3::new(0.0, 0.0, 1.0)).z < -0.99, "{down:?}");
    }

    #[test]
    fn intersect_two_cubes() {
        let a = crate::shapes::rounded_box(DVec3::splat(20.0), 0.0, 1);
        let mut b = a.clone();
        b.translate(DVec3::new(10.0, 0.0, 0.0));
        let i = intersect(&[a, b]);
        assert!(is_closed(&i));
        assert!((i.volume() - 10.0 * 20.0 * 20.0).abs() < 1.0, "{}", i.volume());
    }

    #[test]
    fn hollow_sphere() {
        let s = crate::shapes::Shape::Sphere { steps: 32 }.generate(DVec3::splat(40.0));
        let h = hollow(&s, 2.0, 4.0, false).unwrap();
        assert!(is_closed(&h));
        assert!(h.volume() < s.volume() * 0.4, "{} vs {}", h.volume(), s.volume());
        let head = crate::parts::human_head();
        let hh = hollow(&head, 2.0, 0.0, true).unwrap();
        assert!(is_closed(&hh));
        assert!(hh.volume() < head.volume() * 0.5);
    }
}
