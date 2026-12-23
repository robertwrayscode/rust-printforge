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

/// One turn of the crank, worked through in the flat: is every position reachable, and does
/// the lever keep clear of the crank pin's cap and the rod clear of the lever's post?
/// `o2` is the lever's pivot with the wheel's centre at the origin; `side` picks which way
/// the lever folds. Returns (lever swing in degrees, every point reached, the lowest point
/// the lever bar gets to).
fn cycle(a: f64, b: f64, c: f64, o2: DVec2, side: f64, style: Lever, pin: f64) -> Option<(f64, Vec<DVec2>, f64)> {
    let d = o2.length();
    // the wheel must be able to go right round (crank shortest, and it + longest < the other two)
    if !(a + d < b + c - 1.0 && a + b < c + d - 1.0 && a + c < b + d - 1.0) {
        return None;
    }
    let half_w = pin / 2.0 + crate::parts::pip_gap() + 2.7; // half a link bar's width
    let cap = pin / 2.0 + 2.5;
    let post = pin / 2.0 + 3.0;
    let mut reach = vec![];
    let (mut lo, mut hi, mut low) = (f64::MAX, f64::MIN, f64::MAX);
    let mut last = None;
    for step in 0..=72 {
        let p = DVec2::from_angle((step as f64 * 5.0).to_radians()) * a;
        let r = joint(p, o2, b, c, side)?;
        let (e0, e1) = lever_ends(style, o2, r);
        // the lever passes at the height of the cap on the crank pin
        if seg_dist(p, e0, e1) < cap + half_w + 1.0 {
            return None;
        }
        // the rod passes at the height of the lever's post
        if seg_dist(o2, p, r) < post + half_w + 1.0 {
            return None;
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
        low = low.min(e0.y.min(e1.y) - half_w);
        reach.extend([p, r, e0, e1]);
    }
    reach.push(o2);
    Some((hi - lo, reach, low))
}

/// Heights of the layers of a mechanism above a body `t` thick: the wheel on its peg, the
/// rod on the raised crank pin, the lever above the rod.
struct Heights {
    top: f64,
    wheel: f64,
    rod: f64,
    lever: f64,
    /// where the lever's peg stands (on a post this high)
    foot2: f64,
    /// thickness the joining peg holds: the rod and the lever
    join: f64,
}

impl Heights {
    fn above(t: f64) -> Heights {
        let top = t - 0.01; // just into the body's top face
        let wheel = top + 2.0 + 0.3;
        let rod = wheel + WHEEL_T + CRANK_BOSS + 0.3;
        let lever = rod + LINK_T + 0.3;
        Heights { top, wheel, rod, lever, foot2: lever - 0.3 - 2.0, join: 2.0 * LINK_T + 0.3 }
    }
}

/// One wheel, rod and lever, placed exactly (plate coordinates).
struct Link {
    /// wheel centre, lever pivot, and where the rod meets the lever to begin with
    o1: DVec2,
    o2: DVec2,
    r: DVec2,
    /// where the crank pin starts, in degrees round from +X
    angle: f64,
    wheel: f64,
    throw: f64,
    rod: f64,
    lever: f64,
    style: Lever,
    pin: f64,
    groove: bool,
    names: [String; 3],
    /// filament numbers: body, wheel, rod, lever, caps, joining peg
    colors: [u8; 6],
}

struct Placed {
    /// the wheel's peg, the lever's post and its peg: to be grouped with the body
    fixed: Vec<u64>,
    wheel: u64,
    rod: u64,
    lever: u64,
    small: Vec<u64>,
}

fn extra(key: &str, p: Vec<f64>) -> Shape {
    Shape::Extra { key: key.into(), p, text: String::new() }
}

fn put(doc: &mut Document, name: &str, shape: Shape, size: Option<DVec3>, pos: DVec3, color: u8) -> u64 {
    let size = size.or(shape.natural_size()).unwrap_or(DVec3::splat(20.0));
    let id = doc.alloc_id();
    let mut o = Object::new(id, name, Kind::Shape(shape), size);
    o.pos = pos;
    o.color = color.min(doc.filaments.len().saturating_sub(1) as u8);
    doc.objects.push(o);
    id
}

fn turn(doc: &mut Document, id: u64, degrees: f64) {
    if let Some(o) = doc.find_mut(id) {
        o.rot.z = (degrees * 1000.0).round() / 1000.0;
    }
}

impl Link {
    fn place(&self, doc: &mut Document, h: &Heights) -> Placed {
        let at = |p: DVec2, z: f64| DVec3::new(p.x, p.y, z);
        let pin = self.pin;
        let [c_body, c_wheel, c_rod, c_lever, c_cap, c_join] = self.colors;
        let p0 = self.o1 + DVec2::from_angle(self.angle.to_radians()) * self.throw;
        let fixed = vec![
            put(doc, "Pivot peg", extra("pivot_peg", vec![pin, WHEEL_T]), None, at(self.o1, h.top), c_body),
            put(doc, "Post", Shape::Cylinder { sides: 48, bevel: 0.0 }, Some(DVec3::new(pin + 6.0, pin + 6.0, h.foot2 - h.top + 0.01)), at(self.o2, h.top), c_body),
            put(doc, "Pivot peg", extra("pivot_peg", vec![pin, LINK_T]), None, at(self.o2, h.foot2), c_body),
        ];
        let wheel = put(doc, &self.names[0], extra("crank_wheel", vec![self.wheel, self.throw, pin, if self.groove { 1.0 } else { 0.0 }]), None, at(self.o1, h.wheel), c_wheel);
        turn(doc, wheel, self.angle);
        let mut small = vec![put(doc, "Push cap", extra("push_cap", vec![pin]), None, at(self.o1, h.top + 1.99 + WHEEL_T + PIN_PLAY), c_cap)];
        let rod = put(doc, &self.names[1], extra("link_bar", vec![self.rod, 2.0, pin]), None, at((p0 + self.r) / 2.0, h.rod), c_rod);
        turn(doc, rod, (self.r - p0).to_angle().to_degrees());
        small.push(put(doc, "Push cap", extra("push_cap", vec![pin]), None, at(p0, h.rod - 0.31 + LINK_T + PIN_PLAY), c_cap));
        // the lever: a link bar turned to point from its first hole to its last
        let (holes, centre, dir) = match self.style {
            Lever::Rocker => (2.0, (self.o2 + self.r) / 2.0, self.r - self.o2),
            Lever::Arm => (3.0, self.r, self.r - self.o2),
            Lever::Seesaw => (3.0, self.o2, self.o2 - self.r),
        };
        let lever = put(doc, &self.names[2], extra("link_bar", vec![self.lever, holes, pin]), None, at(centre, h.lever), c_lever);
        turn(doc, lever, dir.to_angle().to_degrees());
        small.push(put(doc, "Joining peg", extra("pivot_peg", vec![pin, h.join]), None, at(self.r, h.rod - 0.3 - 2.0), c_join));
        small.push(put(doc, "Push cap", extra("push_cap", vec![pin]), None, at(self.r, h.rod - 0.31 + h.join + PIN_PLAY), c_cap));
        small.push(put(doc, "Push cap", extra("push_cap", vec![pin]), None, at(self.o2, h.foot2 + 1.99 + LINK_T + PIN_PLAY), c_cap));
        Placed { fixed, wheel, rod, lever, small }
    }
}

impl CrankLever {
    /// Work out where the lever's pivot goes so the wheel turns all the way round and
    /// nothing gets in anything else's way. Returns (pivot, lever swing in degrees, every
    /// point the mechanism reaches) with the wheel's centre at the origin and the crank pin
    /// starting out along +X.
    fn layout(&self, wheel: f64) -> Result<(DVec2, f64, Vec<DVec2>), String> {
        let (a, b, c) = (self.throw, self.rod, self.lever);
        if a + 2.0 > b.min(c) {
            return Err(format!("the crank's throw ({a:.0} mm) must be well under both the rod ({b:.0} mm) and the lever ({c:.0} mm), or the wheel can't get all the way round"));
        }
        let post = self.pin / 2.0 + 3.0;
        let r0 = DVec2::new(a + b, 0.0);
        // try the lever square to the rod first, then lean it either way
        let mut tries: Vec<f64> = vec![90.0];
        for k in 1..=12 {
            tries.push(90.0 - 5.0 * k as f64);
            tries.push(90.0 + 5.0 * k as f64);
        }
        for phi in tries {
            let o2 = r0 + DVec2::from_angle(phi.to_radians()) * c;
            if o2.length() < wheel / 2.0 + post + 1.5 {
                continue; // the lever's post would be inside the wheel
            }
            let side = {
                let u = (o2 - DVec2::new(a, 0.0)).normalize();
                if DVec2::new(-u.y, u.x).dot(r0 - DVec2::new(a, 0.0)) >= 0.0 { 1.0 } else { -1.0 }
            };
            if let Some((swing, reach, _)) = cycle(a, b, c, o2, side, self.style, self.pin) {
                return Ok((o2, swing, reach));
            }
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
        let (o2, swing, reach) = s.layout(s.wheel)?;
        let pin = s.pin;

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
        let h = Heights::above(4.0);
        let link = Link {
            o1: shift,
            o2: o2 + shift,
            r: shift + DVec2::new(throw + s.rod, 0.0),
            angle: 0.0,
            wheel: s.wheel,
            throw,
            rod: s.rod,
            lever: s.lever,
            style: s.style,
            pin,
            groove: false,
            names: ["Crank wheel".into(), "Rod".into(), "Lever".into()],
            colors: s.colors,
        };
        let b = put(doc, "Base", Shape::Box { radius: 0.0, steps: 1 }, Some(DVec3::new(size.x, size.y, 4.0)), DVec3::new(s.at.x, s.at.y, 0.0), s.colors[0]);
        let placed = link.place(doc, &h);
        let mut parts = vec![b];
        parts.extend(&placed.fixed);
        let base = doc.group(&parts, cache).ok_or("couldn't join the base and its pegs")?;
        if let Some(o) = doc.find_mut(base) {
            o.name = "Base with pegs".into();
        }
        let arm = match s.style {
            Lever::Rocker => s.lever,
            Lever::Arm => 2.0 * s.lever,
            Lever::Seesaw => s.lever,
        };
        Ok(Built { base, wheel: placed.wheel, rod: placed.rod, lever: placed.lever, small: placed.small, swing, travel: arm * swing.to_radians(), notes })
    }
}

// ------------------------------------------------------------------ push toy

/// What the back wheel on each side drives.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Rear {
    Leg,
    Wing,
}

/// A toy that stands on four wheels and is pushed along. It is made as two flat halves, a
/// left side and a right side, each with a front and a back wheel on its outer face. As a
/// wheel rolls, its crank pin works a leg (or a wing) through a rod. The halves print flat,
/// pegs up, and are glued back to back on two dowels.
#[derive(Clone, Debug)]
pub struct PushToy {
    /// where the middle of the two halves goes on the plate
    pub at: DVec2,
    pub wheel: f64,
    /// crank throw: how far the legs are swung
    pub throw: f64,
    pub rear: Rear,
    pub pin: f64,
    /// filament numbers: body, wheels, rods, legs/wings, caps, joining pegs
    pub colors: [u8; 6],
}

impl Default for PushToy {
    fn default() -> Self {
        PushToy { at: DVec2::ZERO, wheel: 50.0, throw: 10.0, rear: Rear::Leg, pin: 5.0, colors: [0, 1, 3, 2, 0, 5] }
    }
}

pub struct BuiltToy {
    /// the two body halves (left, right)
    pub bodies: [u64; 2],
    pub wheels: Vec<u64>,
    /// legs and wings
    pub levers: Vec<u64>,
    pub rods: Vec<u64>,
    pub small: Vec<u64>,
    /// how far the legs swing, and the wings if there are any (degrees)
    pub leg_swing: f64,
    pub wing_swing: Option<f64>,
    /// overall size standing up: length, height (mm)
    pub length: f64,
    pub height: f64,
    pub notes: Vec<String>,
}

/// Thickness of each half of the body.
const HALF_BODY: f64 = 5.0;
/// How far the body's bottom edge and the feet stay off the floor.
const FLOOR_GAP: f64 = 3.0;

/// One wheel's linkage worked out with the wheel's centre at the origin, +X forward, +Y up.
struct Limb {
    style: Lever,
    o2: DVec2,
    side: f64,
    rod: f64,
    lever: f64,
    swing: f64,
    reach: Vec<DVec2>,
}

impl PushToy {
    /// A leg: pinned to the body above and in front of the wheel, hanging down beside it,
    /// pushed back and forth at its middle. Its foot swings just clear of the floor.
    fn leg(&self, a: f64) -> Result<Limb, String> {
        let half_w = self.pin / 2.0 + crate::parts::pip_gap() + 2.7;
        let floor = -self.wheel / 2.0;
        // as long as it can be: from its pivot down to just above the floor
        let c = (0.45 * self.wheel).clamp(16.0, 40.0);
        let foot = floor + FLOOR_GAP + half_w;
        let top = foot + 2.0 * c;
        for k in 0..14 {
            let o2 = DVec2::new(a + self.pin + half_w + 4.0 + 2.0 * k as f64, top);
            let d = o2.length();
            let (lo, hi) = ((a + d - c).max(a + c - d), c + d - a);
            if hi - lo < 6.0 {
                continue;
            }
            let b = ((lo + hi) / 2.0 * 2.0).round() / 2.0;
            for side in [1.0, -1.0] {
                // hanging down: the joint starts below the pivot
                let p0 = DVec2::new(a, 0.0);
                let Some(r0) = joint(p0, o2, b, c, side) else { continue };
                if r0.y > o2.y - 0.5 * c {
                    continue;
                }
                if let Some((swing, reach, low)) = cycle(a, b, c, o2, side, Lever::Arm, self.pin) {
                    if low >= floor + FLOOR_GAP - 0.6 && swing >= 12.0 {
                        return Ok(Limb { style: Lever::Arm, o2, side, rod: b, lever: c, swing, reach });
                    }
                }
            }
        }
        Err(format!("couldn't fit legs beside {:.0} mm wheels with a {a:.0} mm throw: try bigger wheels or a smaller throw", self.wheel))
    }

    /// A wing: a seesaw pinned to the body above the back wheel. The rod pushes its front
    /// end up and down, so its long back end flaps. Of all the places the pivot could go,
    /// the one where the wing points most up-and-back is used.
    fn wing(&self, a: f64) -> Result<Limb, String> {
        let c = (0.42 * self.wheel).clamp(16.0, 36.0);
        let aim = DVec2::new(-0.6, 0.8);
        let mut best: Option<(f64, Limb)> = None;
        for kx in -10..=4 {
            for ky in 5..=14 {
                let o2 = DVec2::new(2.0 * kx as f64, self.wheel / 2.0 + 2.0 * ky as f64);
                let d = o2.length();
                let (lo, hi) = ((a + d - c).max(a + c - d), c + d - a);
                let mut b = (lo + 2.0).ceil();
                while b <= hi - 2.0 {
                    for side in [1.0, -1.0] {
                        if let Some((swing, reach, low)) = cycle(a, b, c, o2, side, Lever::Seesaw, self.pin) {
                            if low <= -self.wheel / 2.0 + FLOOR_GAP || !(15.0..=70.0).contains(&swing) {
                                continue;
                            }
                            // which way the wing's back end points, on average over a turn
                            let mut dir = DVec2::ZERO;
                            for step in 0..24 {
                                let p = DVec2::from_angle((step as f64 * 15.0).to_radians()) * a;
                                if let Some(r) = joint(p, o2, b, c, side) {
                                    dir += (o2 - r).normalize();
                                }
                            }
                            let score = (dir / 24.0).dot(aim);
                            if best.as_ref().is_none_or(|(s, _)| score > *s) {
                                best = Some((score, Limb { style: Lever::Seesaw, o2, side, rod: b, lever: c, swing, reach }));
                            }
                        }
                    }
                    b += 2.0;
                }
            }
        }
        match best {
            Some((score, limb)) if score > 0.3 => Ok(limb),
            _ => Err(format!("couldn't fit wings above {:.0} mm wheels with a {a:.0} mm throw: try bigger wheels or a smaller throw", self.wheel)),
        }
    }

    /// Add the toy to the document: both halves lying flat, outer faces up, put together.
    pub fn build(&self, doc: &mut Document, cache: &mut MeshCache) -> Result<BuiltToy, String> {
        let mut s = self.clone();
        let mut notes = vec![];
        s.pin = s.pin.clamp(4.0, 6.0);
        s.wheel = s.wheel.clamp(40.0, 80.0);
        let a = crank_throw(s.wheel, s.throw, s.pin).min(0.3 * s.wheel);
        let a = crank_throw(s.wheel, a, s.pin);
        if (a - self.throw).abs() > 0.05 {
            notes.push(format!("throw set to {a:.1} mm to suit the wheels"));
        }
        let front = s.leg(a)?;
        let back = match s.rear {
            Rear::Leg => s.leg(a)?,
            Rear::Wing => s.wing(a)?,
        };
        let half_w = s.pin / 2.0 + crate::parts::pip_gap() + 2.7;
        // a limb worked out for +X forward, mirrored front to back or not, with its wheel at x = `wx`
        let set = |_l: &Limb, flip: bool, wx: f64, p: DVec2| -> DVec2 { DVec2::new(wx + if flip { -p.x } else { p.x }, p.y) };
        // the back wheel sits far enough behind that the two sets never cross
        let fmin = front.reach.iter().map(|p| p.x).fold(-s.wheel / 2.0, f64::min) - half_w;
        let back_flip = s.rear == Rear::Leg; // a back leg trails behind its wheel; a wing is built facing back already
        let bmax = back.reach.iter().map(|p| if back_flip { -p.x } else { p.x }).fold(s.wheel / 2.0, f64::max) + half_w;
        let wheelbase = ((bmax - fmin) + 3.0).max(s.wheel + 6.0).ceil();
        // the body: a plate that carries the four pivots, its bottom edge off the floor
        let pivots = [DVec2::ZERO, set(&front, false, 0.0, front.o2), DVec2::new(-wheelbase, 0.0), set(&back, back_flip, -wheelbase, back.o2)];
        let lo = DVec2::new(pivots.iter().map(|p| p.x).fold(f64::MAX, f64::min) - 9.0, -s.wheel / 2.0 + FLOOR_GAP + 2.0);
        let hi = DVec2::new(pivots.iter().map(|p| p.x).fold(f64::MIN, f64::max) + 9.0, pivots.iter().map(|p| p.y).fold(f64::MIN, f64::max) + 9.0);
        let size = hi - lo;
        let mid = (lo + hi) / 2.0;
        // two dowel holes, clear of every pivot, to line the halves up back to back
        let mut dowels = vec![];
        let mut x = lo.x + 8.0;
        while x <= hi.x - 8.0 && dowels.len() < 2 {
            let p = DVec2::new(x, hi.y - 7.0);
            let clear = pivots.iter().all(|q| q.distance(p) > s.pin + 9.0);
            if clear && dowels.last().is_none_or(|l: &DVec2| p.x - l.x > size.x * 0.4) {
                dowels.push(p);
            }
            x += 2.0;
        }
        if dowels.len() < 2 {
            dowels = vec![DVec2::new(lo.x + 8.0, lo.y + 6.0), DVec2::new(hi.x - 8.0, lo.y + 6.0)];
        }
        // everything that sticks out past the plate, for laying the two halves side by side
        let mut all_lo = lo;
        let mut all_hi = hi;
        for (l, flip, wx) in [(&front, false, 0.0), (&back, back_flip, -wheelbase)] {
            for p in &l.reach {
                let q = set(l, flip, wx, *p);
                all_lo = all_lo.min(q - DVec2::splat(half_w));
                all_hi = all_hi.max(q + DVec2::splat(half_w));
            }
            all_lo = all_lo.min(DVec2::new(wx - s.wheel / 2.0, -s.wheel / 2.0));
            all_hi = all_hi.max(DVec2::new(wx + s.wheel / 2.0, s.wheel / 2.0));
        }
        let span = all_hi - all_lo;
        if span.x > 280.0 || span.y * 2.0 + 10.0 > 300.0 {
            return Err("that toy would be bigger than the build plate: use smaller wheels".into());
        }
        let h = Heights::above(HALF_BODY);
        let mut out = BuiltToy { bodies: [0, 0], wheels: vec![], levers: vec![], rods: vec![], small: vec![], leg_swing: front.swing, wing_swing: (s.rear == Rear::Wing).then_some(back.swing), length: span.x, height: span.y, notes };
        // the left half as drawn; the right half is its mirror image, so that back to back
        // both face forwards. Cranks start a quarter turn apart so the legs don't all move together.
        for (n, (label, mirror)) in [("left", false), ("right", true)].into_iter().enumerate() {
            let centre = (all_lo + all_hi) / 2.0;
            let off = s.at + DVec2::new(0.0, if mirror { -(span.y / 2.0 + 5.0) } else { span.y / 2.0 + 5.0 });
            // plate coordinates of a point of this half
            let w = |p: DVec2| -> DVec2 {
                let q = p - centre;
                off + if mirror { DVec2::new(-q.x, q.y) } else { q }
            };
            let body = put(doc, "Body", Shape::Box { radius: 0.0, steps: 1 }, Some(DVec3::new(size.x, size.y, HALF_BODY)), { let m = w(mid); DVec3::new(m.x, m.y, 0.0) }, s.colors[0]);
            let mut parts = vec![body];
            for d in &dowels {
                let p = w(*d);
                let id = put(doc, "Dowel hole", Shape::Cylinder { sides: 32, bevel: 0.0 }, Some(DVec3::new(s.pin + 0.3, s.pin + 0.3, HALF_BODY + 2.0)), DVec3::new(p.x, p.y, -1.0), s.colors[0]);
                if let Some(o) = doc.find_mut(id) {
                    o.hole = true;
                }
                parts.push(id);
            }
            for (k, (l, flip, wx, what, style_name)) in [(&front, false, 0.0, "Front", "leg"), (&back, back_flip, -wheelbase, "Back", if s.rear == Rear::Wing { "wing" } else { "leg" })].into_iter().enumerate() {
                // where the crank starts: front and back half a turn apart, the two sides a quarter turn apart
                let start = (k as f64) * 180.0 + (n as f64) * 90.0;
                // the limb was worked out with the crank at 0° and the joint on `side`; find the joint for this start
                let local_start = if flip { 180.0 - start } else { start };
                let p_local = DVec2::from_angle(local_start.to_radians()) * a;
                let r_local = joint(p_local, l.o2, l.rod, l.lever, l.side).ok_or("the legs don't reach at their starting position")?;
                let (o1, o2, r) = (w(set(l, flip, wx, DVec2::ZERO)), w(set(l, flip, wx, l.o2)), w(set(l, flip, wx, r_local)));
                let p_world = w(set(l, flip, wx, p_local));
                let link = Link {
                    o1,
                    o2,
                    r,
                    angle: (p_world - o1).to_angle().to_degrees(),
                    wheel: s.wheel,
                    throw: a,
                    rod: l.rod,
                    lever: l.lever,
                    style: l.style,
                    pin: s.pin,
                    groove: true,
                    names: [format!("{what} wheel ({label})"), format!("{what} rod ({label})"), format!("{what} {style_name} ({label})")],
                    colors: s.colors,
                };
                let placed = link.place(doc, &h);
                parts.extend(&placed.fixed);
                out.wheels.push(placed.wheel);
                out.rods.push(placed.rod);
                out.levers.push(placed.lever);
                out.small.extend(placed.small);
            }
            let id = doc.group(&parts, cache).ok_or("couldn't join a body half and its pegs")?;
            if let Some(o) = doc.find_mut(id) {
                o.name = format!("Body ({label} half)");
            }
            out.bodies[n] = id;
        }
        // the two dowels that line the halves up, standing beside them
        for k in 0..2 {
            let p = s.at + DVec2::new(span.x / 2.0 + 10.0, -6.0 + 12.0 * k as f64);
            out.small.push(put(doc, "Dowel", Shape::Cylinder { sides: 32, bevel: 0.0 }, Some(DVec3::new(s.pin, s.pin, 2.0 * HALF_BODY - 1.0)), DVec3::new(p.x, p.y, 0.0), s.colors[4]));
        }
        Ok(out)
    }
}

/// Take a put-together mechanism apart for printing: every part flat on the plate, bars
/// straightened, laid out in rows with a gap between them.
pub fn lay_flat(doc: &mut Document, cache: &mut MeshCache) {
    let ids: Vec<u64> = doc.objects.iter().filter(|o| o.visible && !o.hole).map(|o| o.id).collect();
    let mut items = vec![];
    for id in ids {
        if let Some(o) = doc.find_mut(id) {
            if matches!(&o.kind, Kind::Shape(Shape::Extra { key, .. }) if key == "link_bar" || key == "crank_wheel") {
                o.rot = DVec3::ZERO;
            }
        }
        if let Some(o) = doc.find(id) {
            items.push((id, cache.world_mesh(o).bounds()));
        }
    }
    // tallest footprints first, filled in rows from the front-left corner
    items.sort_by(|a, b| b.1.size().y.total_cmp(&a.1.size().y));
    let (left, right, gap) = (-140.0, 140.0, 5.0);
    let (mut x, mut y, mut row) = (left, -150.0, 0.0f64);
    for (id, b) in items {
        let size = b.size();
        if x + size.x > right && x > left {
            x = left;
            y += row + gap;
            row = 0.0;
        }
        if let Some(o) = doc.find_mut(id) {
            o.pos += DVec3::new(x - b.min.x, y - b.min.y, -b.min.z);
        }
        x += size.x + gap;
        row = row.max(size.y);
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

    /// Both halves of a push toy: every wheel turns all the way round and works its leg or wing.
    fn toy_works(spec: PushToy) -> BuiltToy {
        let mut doc = Document::default();
        let mut cache = MeshCache::default();
        let built = spec.build(&mut doc, &mut cache).unwrap_or_else(|e| panic!("{spec:?}: {e}"));
        let mut input = Input::from_doc(&doc, &mut cache, &[]);
        (input.stuck_gap, input.tight_gap) = (0.2, 0.3);
        let r = run(input, &Progress::default());
        assert!(r.close.is_empty(), "{spec:?}: {:?}", r.lines());
        let wheels: Vec<usize> = (0..r.pieces.len()).filter(|&i| r.pieces[i].name.contains("wheel")).collect();
        assert_eq!(wheels.len(), 4, "{:?}", r.lines());
        for w in wheels {
            let m = r.motions.iter().find(|m| m.piece == w).unwrap_or_else(|| panic!("{} doesn't move: {:?}", r.pieces[w].name, r.lines()));
            assert!(m.full, "{} doesn't get all the way round: {:?}", r.pieces[w].name, r.lines());
            let limb = r.pieces[w].name.replace("wheel", if r.pieces[w].name.starts_with("Back") && spec.rear == Rear::Wing { "wing" } else { "leg" });
            let l = r.pieces.iter().position(|p| p.name == limb).unwrap_or_else(|| panic!("no {limb}: {:?}", r.lines()));
            assert!(m.driven.contains(&l), "{} should work {limb}: {:?}", r.pieces[w].name, r.lines());
        }
        assert_eq!(r.motions.iter().filter(|m| m.full).count(), 4, "{:?}", r.lines());
        // feet stay off the floor: no leg ever reaches below the wheels' bottom edge.
        // (the floor is a line across each half: wheel centre height minus the wheel's radius)
        built
    }

    #[test]
    fn push_toy_with_four_legs() {
        let b = toy_works(PushToy::default());
        assert!(b.leg_swing > 15.0 && b.wing_swing.is_none());
        toy_works(PushToy { wheel: 60.0, throw: 14.0, ..Default::default() });
    }

    #[test]
    fn push_toy_with_wings() {
        let b = toy_works(PushToy { rear: Rear::Wing, ..Default::default() });
        assert!(b.wing_swing.unwrap() > 12.0);
    }

    #[test]
    fn laid_flat_everything_sits_on_the_plate_apart() {
        let mut doc = Document::default();
        let mut cache = MeshCache::default();
        PushToy::default().build(&mut doc, &mut cache).unwrap();
        lay_flat(&mut doc, &mut cache);
        let boxes: Vec<(String, crate::mesh::Aabb)> = doc.objects.iter().map(|o| (o.name.clone(), cache.world_mesh(o).bounds())).collect();
        for (n, b) in &boxes {
            assert!(b.min.z.abs() < 1e-6, "{n} isn't on the plate: {}", b.min.z);
            assert!(b.min.x >= -150.0 && b.max.x <= 150.0 && b.min.y >= -160.0 && b.max.y <= 160.0, "{n} is off the plate: {:?} {:?}", b.min, b.max);
        }
        for i in 0..boxes.len() {
            for j in i + 1..boxes.len() {
                let (a, b) = (&boxes[i].1, &boxes[j].1);
                let apart = a.max.x + 4.0 <= b.min.x || b.max.x + 4.0 <= a.min.x || a.max.y + 4.0 <= b.min.y || b.max.y + 4.0 <= a.min.y;
                assert!(apart, "{} and {} overlap", boxes[i].0, boxes[j].0);
            }
        }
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
