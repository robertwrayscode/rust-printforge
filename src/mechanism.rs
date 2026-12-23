//! Ready-made mechanisms, put together from the kit parts (Crank wheel, Link bar, Pivot peg,
//! Push cap) so that they work first time: every pin lined up with its hole, every part at a
//! height where it clears the others, and the proportions checked so the wheel can go all the
//! way round.
//!
//! The AI helper asks for these by name ("a wheel that makes an arm wave") instead of placing
//! pins and holes one by one, which is easy to get subtly wrong.

use crate::extras::{crank_throw, CRANK_BOSS, LINK_T, PIN_PLAY, WHEEL_T};
use crate::scene::{Document, Kind, MeshCache, Object};
use crate::shapes::Shape;
use glam::{DVec2, DVec3};

/// What the lever does with the rod's push.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Lever {
    /// pinned at one end, pushed at the other: it rocks
    Rocker,
    /// pinned at one end, pushed in the middle: the far end swings twice as far (an arm, a wing, a leg)
    Arm,
    /// pinned in the middle, pushed at one end: the other end goes the opposite way
    Seesaw,
}

/// A wheel whose crank pin pushes a rod, which rocks a lever pinned to the same base.
#[derive(Clone, Debug)]
pub struct CrankLever {
    /// where the middle of the base goes on the plate
    pub at: DVec2,
    /// wheel diameter
    pub wheel: f64,
    /// how far the crank pin is from the middle of the wheel
    pub throw: f64,
    /// rod length, hole to hole
    pub rod: f64,
    /// lever length from its pivot to where the rod joins it
    pub lever: f64,
    pub style: Lever,
    /// pin diameter for every joint
    pub pin: f64,
    /// filament numbers: base, wheel, rod, lever, caps, joining peg
    pub colors: [u8; 6],
}

impl Default for CrankLever {
    fn default() -> Self {
        CrankLever { at: DVec2::ZERO, wheel: 40.0, throw: 12.0, rod: 40.0, lever: 40.0, style: Lever::Rocker, pin: 5.0, colors: [1, 2, 3, 4, 0, 5] }
    }
}

pub struct Built {
    pub base: u64,
    pub wheel: u64,
    pub rod: u64,
    pub lever: u64,
    /// the joining peg and the push caps
    pub small: Vec<u64>,
    /// how far the lever rocks, in degrees
    pub swing: f64,
    /// how far the lever's far end travels, in mm
    pub travel: f64,
    /// anything that was adjusted to make it work
    pub notes: Vec<String>,
}

fn seg_dist(p: DVec2, a: DVec2, b: DVec2) -> f64 {
    let ab = b - a;
    let t = if ab.length_squared() < 1e-12 { 0.0 } else { ((p - a).dot(ab) / ab.length_squared()).clamp(0.0, 1.0) };
    p.distance(a + ab * t)
}

/// Where the rod meets the lever, for the crank pin at `p`: the point `rod` from `p` and
/// `lever` from the pivot `o2`, on the side given by `side`.
fn joint(p: DVec2, o2: DVec2, rod: f64, lever: f64, side: f64) -> Option<DVec2> {
    let d = o2 - p;
    let l = d.length();
    if l > rod + lever || l < (rod - lever).abs() || l < 1e-9 {
        return None;
    }
    let a = (rod * rod - lever * lever + l * l) / (2.0 * l);
    let h = (rod * rod - a * a).max(0.0).sqrt();
    let u = d / l;
    Some(p + u * a + DVec2::new(-u.y, u.x) * h * side)
}

/// The ends of the lever bar (everything that sweeps round at the lever's height).
fn lever_ends(style: Lever, o2: DVec2, r: DVec2) -> (DVec2, DVec2) {
    match style {
        Lever::Rocker => (o2, r),
        Lever::Arm => (o2, o2 + (r - o2) * 2.0),
        Lever::Seesaw => (r, o2 - (r - o2)),
    }
}

impl CrankLever {
    /// Work out where the lever's pivot goes so the wheel turns all the way round and
    /// nothing gets in anything else's way. Returns (pivot, which side the lever is on,
    /// lever swing in degrees, every point the mechanism reaches) with the wheel's centre at
    /// the origin and the crank pin starting out along +X.
    fn layout(&self, wheel: f64) -> Result<(DVec2, f64, f64, Vec<DVec2>), String> {
        let (a, b, c) = (self.throw, self.rod, self.lever);
        if a + 2.0 > b.min(c) {
            return Err(format!("the crank's throw ({a:.0} mm) must be well under both the rod ({b:.0} mm) and the lever ({c:.0} mm), or the wheel can't get all the way round"));
        }
        let half_w = self.pin / 2.0 + crate::parts::pip_gap() + 2.7; // half a link bar's width
        let cap = self.pin / 2.0 + 2.5;
        let post = self.pin / 2.0 + 3.0;
        let r0 = DVec2::new(a + b, 0.0);
        // try the lever square to the rod first, then lean it either way
        let mut tries: Vec<f64> = vec![90.0];
        for k in 1..=12 {
            tries.push(90.0 - 5.0 * k as f64);
            tries.push(90.0 + 5.0 * k as f64);
        }
        'angle: for phi in tries {
            let o2 = r0 + DVec2::from_angle(phi.to_radians()) * c;
            let d = o2.length();
            // the wheel must be able to go right round (crank shortest, and it + longest < the other two)
            if !(a + d < b + c - 1.0 && a + b < c + d - 1.0 && a + c < b + d - 1.0) {
                continue;
            }
            if d < wheel / 2.0 + post + 1.5 {
                continue; // the lever's post would be inside the wheel
            }
            let side = {
                let u = (o2 - DVec2::new(a, 0.0)).normalize();
                if DVec2::new(-u.y, u.x).dot(r0 - DVec2::new(a, 0.0)) >= 0.0 { 1.0 } else { -1.0 }
            };
            let mut reach = vec![];
            let (mut lo, mut hi) = (f64::MAX, f64::MIN);
            let mut last = None;
            for step in 0..=72 {
                let p = DVec2::from_angle((step as f64 * 5.0).to_radians()) * a;
                let Some(r) = joint(p, o2, b, c, side) else { continue 'angle };
                let (e0, e1) = lever_ends(self.style, o2, r);
                // the lever passes at the height of the cap on the crank pin
                if seg_dist(p, e0, e1) < cap + half_w + 1.0 {
                    continue 'angle;
                }
                // the rod passes at the height of the lever's post
                if seg_dist(o2, p, r) < post + half_w + 1.0 {
                    continue 'angle;
                }
                // keep counting the lever's angle the same way round as it moves
                let mut ang = (r - o2).to_angle().to_degrees();
                if let Some(prev) = last {
                    while ang - prev > 180.0 {
                        ang -= 360.0;
                    }
                    while ang - prev < -180.0 {
                        ang += 360.0;
                    }
                }
                last = Some(ang);
                lo = lo.min(ang);
                hi = hi.max(ang);
                reach.extend([p, r, e0, e1]);
            }
            reach.push(o2);
            return Ok((o2, side, hi - lo, reach));
        }
        Err(format!("couldn't find room for a {c:.0} mm lever with a {b:.0} mm rod and a {a:.0} mm throw. Try a longer rod or lever, or a smaller throw"))
    }

    /// Add the mechanism to the document, put together the way it works.
    pub fn build(&self, doc: &mut Document, cache: &mut MeshCache) -> Result<Built, String> {
        let mut notes = vec![];
        let mut s = self.clone();
        s.pin = s.pin.clamp(3.0, 8.0);
        s.rod = s.rod.clamp(14.0, 150.0);
        s.lever = s.lever.clamp(14.0, if s.style == Lever::Rocker { 150.0 } else { 75.0 });
        s.wheel = s.wheel.clamp(24.0, 90.0);
        let throw = crank_throw(s.wheel, s.throw, s.pin);
        if (throw - s.throw).abs() > 0.05 {
            notes.push(format!("throw set to {throw:.1} mm so the crank pin fits on the wheel"));
        }
        s.throw = throw;
        if (s.rod - self.rod).abs() > 0.05 || (s.lever - self.lever).abs() > 0.05 {
            notes.push(format!("rod {:.0} mm and lever {:.0} mm (the sizes the link bars come in)", s.rod, s.lever));
        }
        let (o2, _side, swing, reach) = s.layout(s.wheel)?;
        let pin = s.pin;
        let z = |h: f64| DVec3::new(0.0, 0.0, h);
        let at = |p: DVec2, h: f64| DVec3::new(p.x, p.y, h);

        // the base: big enough for everything the mechanism reaches, plus the wheel
        let half_w = pin / 2.0 + crate::parts::pip_gap() + 2.7;
        let (mut lo, mut hi) = (DVec2::splat(-s.wheel / 2.0), DVec2::splat(s.wheel / 2.0));
        for p in &reach {
            lo = lo.min(*p - DVec2::splat(half_w));
            hi = hi.max(*p + DVec2::splat(half_w));
        }
        let (lo, hi) = (lo - DVec2::splat(4.0), hi + DVec2::splat(4.0));
        let size = hi - lo;
        if size.x > 290.0 || size.y > 310.0 {
            return Err("that mechanism would be bigger than the build plate: use shorter bars".into());
        }
        // move everything so the base's middle lands on `at`
        let shift = s.at - (lo + hi) / 2.0;
        let (o1, o2) = (shift, o2 + shift);
        let p0 = o1 + DVec2::new(throw, 0.0);
        let r0 = o1 + DVec2::new(throw + s.rod, 0.0);

        // heights: wheel on its peg, rod on the raised crank pin, lever above the rod
        let top = 3.99; // just into the base's top face
        let wheel_z = top + 2.0 + 0.3;
        let rod_z = wheel_z + WHEEL_T + CRANK_BOSS + 0.3;
        let lever_z = rod_z + LINK_T + 0.3;
        let foot2 = lever_z - 0.3 - 2.0; // the lever's peg stands on a post this high
        let join = 2.0 * LINK_T + 0.3; // the joining peg holds the rod and the lever

        let extra = |key: &str, p: Vec<f64>| Shape::Extra { key: key.into(), p, text: String::new() };
        let put = |doc: &mut Document, name: &str, shape: Shape, size: Option<DVec3>, pos: DVec3, color: u8| -> u64 {
            let size = size.or(shape.natural_size()).unwrap_or(DVec3::splat(20.0));
            let id = doc.alloc_id();
            let mut o = Object::new(id, name, Kind::Shape(shape), size);
            o.pos = pos;
            o.color = color.min(doc.filaments.len().saturating_sub(1) as u8);
            doc.objects.push(o);
            id
        };
        let [c_base, c_wheel, c_rod, c_lever, c_cap, c_join] = s.colors;
        let mid = s.at;
        let b = put(doc, "Base", Shape::Box { radius: 0.0, steps: 1 }, Some(DVec3::new(size.x, size.y, 4.0)), at(mid, 0.0), c_base);
        let p1 = put(doc, "Pivot peg", extra("pivot_peg", vec![pin, WHEEL_T]), None, at(o1, top), c_base);
        let post = put(doc, "Post", Shape::Cylinder { sides: 48, bevel: 0.0 }, Some(DVec3::new(pin + 6.0, pin + 6.0, foot2 - top + 0.01)), at(o2, top), c_base);
        let p2 = put(doc, "Pivot peg", extra("pivot_peg", vec![pin, LINK_T]), None, at(o2, foot2), c_base);
        let base = doc.group(&[b, p1, post, p2], cache).ok_or("couldn't join the base and its pegs")?;
        if let Some(o) = doc.find_mut(base) {
            o.name = "Base with pegs".into();
        }
        let wheel = put(doc, "Crank wheel", extra("crank_wheel", vec![s.wheel, throw, pin]), None, at(o1, wheel_z), c_wheel);
        let mut small = vec![put(doc, "Push cap", extra("push_cap", vec![pin]), None, at(o1, top + 1.99 + WHEEL_T + PIN_PLAY), c_cap)];
        let rod = put(doc, "Rod", extra("link_bar", vec![s.rod, 2.0, pin]), None, at((p0 + r0) / 2.0, rod_z), c_rod);
        small.push(put(doc, "Push cap", extra("push_cap", vec![pin]), None, at(p0, rod_z - 0.31 + LINK_T + PIN_PLAY), c_cap));
        // the lever: a link bar turned to point from its pivot to the joint
        let (holes, centre) = match s.style {
            Lever::Rocker => (2.0, (o2 + r0) / 2.0),
            Lever::Arm => (3.0, r0),
            Lever::Seesaw => (3.0, o2),
        };
        let dir = if s.style == Lever::Seesaw { o2 - r0 } else { r0 - o2 };
        let lever = put(doc, "Lever", extra("link_bar", vec![s.lever, holes, pin]), None, at(centre, lever_z), c_lever);
        if let Some(o) = doc.find_mut(lever) {
            o.rot.z = (dir.to_angle().to_degrees() * 1000.0).round() / 1000.0;
        }
        small.push(put(doc, "Joining peg", extra("pivot_peg", vec![pin, join]), None, at(r0, rod_z - 0.3 - 2.0), c_join));
        small.push(put(doc, "Push cap", extra("push_cap", vec![pin]), None, at(r0, rod_z - 0.31 + join + PIN_PLAY), c_cap));
        small.push(put(doc, "Push cap", extra("push_cap", vec![pin]), None, at(o2, foot2 + 1.99 + LINK_T + PIN_PLAY) + z(0.0), c_cap));
        let arm = match s.style {
            Lever::Rocker => s.lever,
            Lever::Arm => 2.0 * s.lever,
            Lever::Seesaw => s.lever,
        };
        Ok(Built { base, wheel, rod, lever, small, swing, travel: arm * swing.to_radians(), notes })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tryit::{run, Input, Progress};

    /// Build it, then let Try it turn the wheel: it must go all the way round with nothing
    /// in the way, taking the rod and lever with it.
    fn works(spec: CrankLever) -> (Built, f64) {
        let mut doc = Document::default();
        let mut cache = MeshCache::default();
        let built = spec.build(&mut doc, &mut cache).unwrap_or_else(|e| panic!("{spec:?}: {e}"));
        let mut input = Input::from_doc(&doc, &mut cache, &[]);
        (input.stuck_gap, input.tight_gap) = (0.2, 0.3);
        let r = run(input, &Progress::default());
        assert!(r.close.is_empty(), "{spec:?}: {:?}", r.lines());
        let at = |n: &str| r.pieces.iter().position(|p| p.name == n).unwrap();
        let m = r.motions.iter().find(|m| m.piece == at("Crank wheel")).unwrap_or_else(|| panic!("{spec:?}: {:?}", r.lines()));
        assert!(m.full, "{spec:?}: {:?}", r.lines());
        assert!(m.driven.contains(&at("Rod")) && m.driven.contains(&at("Lever")), "{spec:?}: {:?}", r.lines());
        let lever = at("Lever");
        let angles: Vec<f64> = m.frames.iter().filter_map(|f| f.poses.iter().find(|p| p.0 == lever)).map(|p| {
            let v = p.1.transform_vector3(DVec3::X);
            v.y.atan2(v.x).to_degrees()
        }).collect();
        let swing = angles.iter().cloned().fold(f64::MIN, f64::max) - angles.iter().cloned().fold(f64::MAX, f64::min);
        (built, swing)
    }

    #[test]
    fn every_style_turns_all_the_way_round() {
        for style in [Lever::Rocker, Lever::Arm, Lever::Seesaw] {
            let (built, swing) = works(CrankLever { style, ..Default::default() });
            assert!((swing - built.swing).abs() < 2.0, "{style:?}: Try it saw {swing:.1}°, the layout promised {:.1}°", built.swing);
            assert!(built.swing > 20.0);
        }
    }

    #[test]
    fn other_sizes_work_too() {
        works(CrankLever { throw: 10.0, rod: 60.0, lever: 30.0, wheel: 36.0, at: DVec2::new(40.0, -30.0), ..Default::default() });
        works(CrankLever { throw: 16.0, rod: 50.0, lever: 55.0, wheel: 50.0, style: Lever::Arm, ..Default::default() });
        works(CrankLever { throw: 9.0, rod: 30.0, lever: 20.0, wheel: 30.0, pin: 4.0, style: Lever::Seesaw, ..Default::default() });
    }

    #[test]
    fn impossible_proportions_are_refused_with_a_reason() {
        let mut doc = Document::default();
        let mut cache = MeshCache::default();
        let e = CrankLever { throw: 30.0, rod: 25.0, lever: 20.0, wheel: 80.0, ..Default::default() }.build(&mut doc, &mut cache).err().expect("refused");
        assert!(e.contains("throw"), "{e}");
        assert!(doc.objects.is_empty(), "nothing half-built is left behind");
    }
}
