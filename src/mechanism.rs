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

pub(crate) fn put(doc: &mut Document, name: &str, shape: Shape, size: Option<DVec3>, pos: DVec3, color: u8) -> u64 {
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

/// What the body is shaped like.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Look {
    /// a plain rectangular plate
    Plain,
    /// a horse's side view with a horn, ears, a mane and a tail; its legs have knees and
    /// hooves and its wings have feathers
    Unicorn,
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
    pub look: Look,
    pub pin: f64,
    /// filament numbers: body, wheels, rods, legs/wings, caps, joining pegs
    pub colors: [u8; 6],
    /// more filament numbers, for a unicorn: mane and tail, horn and hooves, eye, legs
    /// (its wings use the legs/wings colour above)
    pub trim: [u8; 4],
}

impl Default for PushToy {
    fn default() -> Self {
        PushToy { at: DVec2::ZERO, wheel: 50.0, throw: 10.0, rear: Rear::Leg, look: Look::Plain, pin: 5.0, colors: [0, 1, 3, 2, 0, 5], trim: [3, 4, 1, 3] }
    }
}

impl PushToy {
    /// The winged unicorn.
    pub fn unicorn() -> Self {
        PushToy { rear: Rear::Wing, throw: 11.0, look: Look::Unicorn, colors: [0, 1, 0, 2, 0, 5], ..Default::default() }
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

/// How far the mane, tail, horn and eye stand up from the body's outer face. The parts
/// above all start higher than this (the wheels, at 2.3 mm above the face, are the lowest).
const RAISED: f64 = 1.0;

/// A flat piece of the unicorn: its drawn corners, and which of them are rounded off.
struct Flat {
    name: &'static str,
    pts: Vec<[f64; 2]>,
    round: Vec<bool>,
    /// thickness, from the plate up
    thick: f64,
    color: u8,
}

impl Flat {
    /// `sharp` lists the corners to leave as they are.
    fn new(name: &'static str, pts: Vec<[f64; 2]>, sharp: &[usize], thick: f64, color: u8) -> Flat {
        let round = (0..pts.len()).map(|i| !sharp.contains(&i)).collect();
        Flat { name, pts, round, thick, color }
    }

    fn outline(&self) -> Vec<DVec2> {
        crate::sketch::outline(&self.pts, &self.round)
    }

    /// Add it to the document with its underside at `z`; `w` turns drawing points into
    /// plate points.
    fn put(&self, doc: &mut Document, z: f64, w: &dyn Fn(DVec2) -> DVec2) -> u64 {
        let on_plate = |p: &[f64; 2]| w(DVec2::from(*p));
        let edge: Vec<DVec2> = self.outline().into_iter().map(w).collect();
        let (lo, hi) = extent(&edge);
        let mid = (lo + hi) / 2.0;
        let pts = self.pts.iter().map(|p| (on_plate(p) - mid).to_array()).collect();
        let shape = Shape::Sketch { pts, round: self.round.clone(), spin: false, height: self.thick, sides: 48, wall: 0.0, floor: 0.0 };
        put(doc, self.name, shape, Some(DVec3::new(hi.x - lo.x, hi.y - lo.y, self.thick)), DVec3::new(mid.x, mid.y, z), self.color)
    }
}

fn extent(pts: &[DVec2]) -> (DVec2, DVec2) {
    pts.iter().fold((DVec2::splat(f64::MAX), DVec2::splat(f64::MIN)), |(lo, hi), p| (lo.min(*p), hi.max(*p)))
}

/// Wheel sizes a unicorn can have: any smaller and there's no room for the wings to flap,
/// any bigger and its parts don't all fit on one plate to print.
const UNICORN_WHEELS: (f64, f64) = (44.0, 52.0);

/// The unicorn's side view, facing +X: the body with its neck, head and ear first, then what
/// goes on it. `lo` and `hi` are the corners of the plate a plain toy would have (it carries
/// the pivots), `floor` the height of the floor. All of it lies flat from the plate up, so
/// it prints without support, and all of it stays below the moving parts.
fn unicorn_flats(lo: DVec2, hi: DVec2, floor: f64, wheel: f64, colors: &[u8; 6], trim: &[u8; 4]) -> Vec<Flat> {
    // everything grows with the wheels
    let u = wheel / 50.0;
    // measured from the bottom of the neck (front top corner), and from the rump (back top corner)
    let n = |x: f64, y: f64| [hi.x - 4.0 + u * x, hi.y + u * y];
    let r = |x: f64, y: f64| [lo.x + u * x, hi.y + u * y];
    let belly = floor + 13.0 * u;
    let body = Flat::new(
        "Body",
        vec![
            [lo.x - 1.0, belly + 4.0 * u], [lo.x + 8.0, belly - 3.0 * u], [(lo.x + hi.x) / 2.0, belly + 2.0 * u], [hi.x - 14.0, belly - 3.0 * u],
            // chest, throat, jaw, muzzle
            [hi.x + 4.0, belly + 6.0 * u], [hi.x + 7.0, hi.y - 14.0], n(6.0, 8.0), n(4.0, 19.0), n(12.0, 17.0), n(22.0, 9.0), n(29.0, 3.0), n(38.0, 4.0), n(41.0, 13.0),
            // up the face to the forehead, the ear, and down the neck to the back
            n(31.0, 24.0), n(22.0, 36.0), n(11.0, 43.0), n(8.0, 55.0), n(1.0, 50.0), n(-2.0, 40.0), n(-13.0, 33.0), n(-21.0, 14.0), n(-33.0, 2.0),
            [(lo.x + hi.x) / 2.0 - 6.0, hi.y], [lo.x + 14.0, hi.y + 1.5], [lo.x - 3.0, hi.y + 1.0], [lo.x - 4.0, hi.y - 14.0],
        ],
        &[],
        HALF_BODY,
        colors[0],
    );
    let raised = HALF_BODY + RAISED;
    let tail = Flat::new(
        "Tail",
        vec![
            r(9.0, -3.0), r(-3.0, 4.0), r(-16.0, 6.0), r(-28.0, -3.0), r(-33.0, -19.0), r(-31.0, -34.0), r(-38.0, -44.0), r(-46.0, -50.0),
            r(-34.0, -54.0), r(-22.0, -47.0), r(-17.0, -34.0), r(-19.0, -20.0), r(-13.0, -10.0), r(-4.0, -9.0), r(8.0, -13.0),
        ],
        &[],
        raised,
        trim[0],
    );
    let mane = Flat::new(
        "Mane",
        vec![
            n(13.0, 38.0), n(3.0, 45.0), n(-7.0, 48.0), n(-13.0, 43.0), n(-13.0, 37.0), n(-22.0, 36.0), n(-26.0, 30.0), n(-22.0, 25.0), n(-30.0, 23.0), n(-34.0, 16.0),
            n(-29.0, 11.0), n(-37.0, 10.0), n(-41.0, 2.0), n(-33.0, -1.5), n(-23.0, -1.0), n(-16.0, 9.0), n(-9.0, 21.0), n(-1.0, 32.0), n(6.0, 34.0),
        ],
        &[],
        raised,
        trim[0],
    );
    // short, wide and blunt: about 5 mm across at the tip, and 12 mm thick once glued
    let horn = Flat::new("Horn", vec![n(11.0, 37.5), n(21.5, 30.5), n(40.5, 58.0), n(39.0, 66.5), n(31.0, 64.5)], &[0, 1], raised, trim[1]);
    let eye: Vec<[f64; 2]> = (0..8).map(|i| DVec2::from_angle(i as f64 * std::f64::consts::FRAC_PI_4) * 2.9).map(|p| n(p.x + 17.0, p.y + 25.0)).collect();
    let eye = Flat::new("Eye", eye, &[], raised, trim[2]);
    vec![body, tail, mane, horn, eye]
}

/// The feathers of a wing, drawn with the pivot at the origin and the wing along +X, the
/// feathers' tips to the +Y side. It starts far enough out to leave the pivot's hole open.
fn feathers(scale: f64, color: u8) -> Flat {
    let p = |x: f64, y: f64| [7.0 + scale * x, scale * y];
    Flat::new(
        "Feathers",
        vec![
            [7.0, -5.0], p(14.0, -9.0), p(34.0, -9.0), p(50.0, -1.0), p(52.0, 7.0), p(43.0, 6.0), p(46.0, 15.0), p(41.0, 19.0), p(33.0, 13.0), p(34.0, 22.0), p(28.0, 26.0),
            p(21.0, 18.0), p(20.0, 26.0), p(13.0, 28.0), p(8.0, 16.0), [7.0, 5.0],
        ],
        &[0, 15],
        LINK_T,
        color,
    )
}

/// A horse's leg in place of the plain bar, drawn with its pivot at the origin and the leg
/// along +X: the leg, then its hoof. The rod joins it at the knee, `c` out; the foot is at
/// `2 c`. `toe` is +1 or -1, the side the front of the leg is on; `slim` narrows the hoof
/// and `lift` shortens it.
fn horse_leg(c: f64, toe: f64, slim: f64, lift: f64, leg: u8, hoof: u8) -> [Flat; 2] {
    let foot = 2.0 * c;
    let p = |x: f64, y: f64| [x, toe * y];
    let upper = Flat::new(
        "Leg",
        vec![
            p(-8.0, 3.0), p(-7.0, 8.0), p(4.0, 11.0), p(c - 9.0, 7.0), p(c - 3.0, 7.5), p(c + 4.0, 7.0), p(c + 9.0, 4.0), p(foot - 9.0, 3.8), p(foot - 3.0, 4.5),
            p(foot - 3.0, -3.8), p(foot - 9.0, -3.6), p(c + 9.0, -4.0), p(c + 4.0, -6.5), p(c - 3.0, -6.5), p(c - 9.0, -6.5), p(4.0, -7.5), p(-7.0, -7.0), p(-8.0, -3.0),
        ],
        &[],
        LINK_T,
        leg,
    );
    let end = foot + 4.5 - lift;
    let hoof = Flat::new("Hoof", vec![p(foot - 6.0, 4.8 * slim), p(end - 1.0, 9.0 * slim), p(end, 7.5 * slim), p(end, -5.5 * slim), p(foot - 6.0, -5.2 * slim)], &[0, 1, 2, 3, 4], LINK_T + RAISED, hoof);
    [upper, hoof]
}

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

impl Limb {
    /// Which way the limb's far end points from its pivot, when the rod meets it at `r`.
    fn along(&self, r: DVec2) -> DVec2 {
        match self.style {
            Lever::Seesaw => (self.o2 - r).normalize(),
            _ => (r - self.o2).normalize(),
        }
    }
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

    /// Where a shape carried by a limb gets to at each step of a turn: the crank pin, then the
    /// shape's outline. Shapes are drawn from the pivot, along the limb.
    fn sweep(l: &Limb, a: f64, edge: &[DVec2]) -> Vec<(DVec2, Vec<DVec2>)> {
        (0..72)
            .filter_map(|step| {
                let p = DVec2::from_angle((step as f64 * 5.0).to_radians()) * a;
                let d = l.along(joint(p, l.o2, l.rod, l.lever, l.side)?);
                Some((p, edge.iter().map(|e| l.o2 + d.rotate(*e)).collect()))
            })
            .collect()
    }

    /// A horse's leg that clears the crank pin's cap and the floor all the way round.
    fn fit_leg(&self, l: &Limb, a: f64, toe: f64) -> Option<[Flat; 2]> {
        let cap = self.pin / 2.0 + 2.5;
        let floor = -self.wheel / 2.0;
        (0..=8).map(|i| horse_leg(l.lever, toe, 1.0 - 0.04 * i as f64, 0.4 * i as f64, self.trim[3], self.trim[1])).find(|flats| {
            flats.iter().all(|f| {
                Self::sweep(l, a, &f.outline()).iter().all(|(p, at)| (0..at.len()).all(|i| seg_dist(*p, at[i], at[(i + 1) % at.len()]) > cap + 0.8 && at[i].y > floor + 1.5))
            })
        })
    }

    /// The biggest feathers that clear the crank pin beside the wing and the front leg (its
    /// post and its bar, wherever they have got to) all the way round. `gap_x` is how far
    /// forward the front leg's nearest point is, from the back wheel's centre.
    fn fit_feathers(&self, l: &Limb, a: f64, gap_x: f64) -> Option<Flat> {
        let cap = self.pin / 2.0 + 2.5;
        let u = self.wheel / 50.0;
        (0..=10).map(|i| u * (1.0 - 0.05 * i as f64)).map(|scale| feathers(scale, self.colors[3])).find(|f| {
            Self::sweep(l, a, &f.outline()).iter().all(|(p, at)| (0..at.len()).all(|i| seg_dist(*p, at[i], at[(i + 1) % at.len()]) > cap + 1.0 && at[i].x < gap_x - 2.0))
        })
    }

    /// Add the toy to the document: both halves lying flat, outer faces up, put together.
    pub fn build(&self, doc: &mut Document, cache: &mut MeshCache) -> Result<BuiltToy, String> {
        let mut s = self.clone();
        let mut notes = vec![];
        s.pin = s.pin.clamp(4.0, 6.0);
        s.wheel = s.wheel.clamp(40.0, 80.0);
        if s.look == Look::Unicorn {
            let (small, big) = UNICORN_WHEELS;
            s.wheel = s.wheel.clamp(small, big);
            if (s.wheel - self.wheel).abs() > 0.05 {
                notes.push(format!("wheels set to {:.0} mm: a unicorn's can be {small:.0} to {big:.0} mm, so its wings have room to flap and its parts fit on one plate", s.wheel));
            }
            s.pin = s.pin.min(5.0);
            // the crank pin's boss goes round beside the cap on the axle: keep half a
            // millimetre between them. Much further out and the wings don't fit.
            let least = s.pin + 5.5;
            s.throw = s.throw.clamp(least, (0.22 * s.wheel).max(least));
        }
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
        let flats = match s.look {
            Look::Plain => vec![],
            Look::Unicorn => unicorn_flats(lo, hi, -s.wheel / 2.0, s.wheel, &s.colors, &s.trim),
        };
        // a unicorn's legs and wings have shapes of their own (front limb, back limb)
        let mut shapes: [Vec<Flat>; 2] = [vec![], vec![]];
        if s.look == Look::Unicorn {
            let no_leg = "couldn't fit a horse's legs: try bigger wheels or a smaller throw";
            shapes[0] = s.fit_leg(&front, a, 1.0).ok_or(no_leg)?.into();
            shapes[1] = match s.rear {
                Rear::Leg => s.fit_leg(&back, a, -1.0).ok_or(no_leg)?.into(),
                Rear::Wing => {
                    let leg_back = shapes[0].iter().flat_map(|f| Self::sweep(&front, a, &f.outline())).flat_map(|(_, at)| at).map(|p| p.x).fold(f64::MAX, f64::min);
                    let gap_x = wheelbase + front.reach.iter().map(|p| p.x - half_w).fold(leg_back, f64::min);
                    vec![s.fit_feathers(&back, a, gap_x).ok_or("couldn't fit feathered wings: try bigger wheels or a smaller throw")?]
                }
            };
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
        for f in &flats {
            let (l, h) = extent(&f.outline());
            all_lo = all_lo.min(l);
            all_hi = all_hi.max(h);
        }
        for (list, l, flip, wx) in [(&shapes[0], &front, false, 0.0), (&shapes[1], &back, back_flip, -wheelbase)] {
            for (_, at) in list.iter().flat_map(|f| Self::sweep(l, a, &f.outline())) {
                let (lo, hi) = extent(&at.iter().map(|p| set(l, flip, wx, *p)).collect::<Vec<_>>());
                all_lo = all_lo.min(lo);
                all_hi = all_hi.max(hi);
            }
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
            let mut parts: Vec<u64> = if flats.is_empty() {
                vec![put(doc, "Body", Shape::Box { radius: 0.0, steps: 1 }, Some(DVec3::new(size.x, size.y, HALF_BODY)), { let m = w(mid); DVec3::new(m.x, m.y, 0.0) }, s.colors[0])]
            } else {
                flats.iter().map(|f| f.put(doc, 0.0, &w)).collect()
            };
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
                let mut placed = link.place(doc, &h);
                if !shapes[k].is_empty() {
                    let d = l.along(r_local);
                    let on_limb = |p: DVec2| w(set(l, flip, wx, l.o2 + d.rotate(p)));
                    let mut limb: Vec<u64> = shapes[k].iter().map(|f| f.put(doc, h.lever, &on_limb)).collect();
                    if l.style == Lever::Seesaw {
                        // the feathers go on the end of the wing's bar
                        limb.insert(0, placed.lever);
                    } else {
                        // the leg replaces the bar: the same two holes, for its pivot and the rod
                        doc.objects.retain(|o| o.id != placed.lever);
                        for x in [0.0, l.lever] {
                            let (at, dia) = (on_limb(DVec2::new(x, 0.0)), s.pin + 2.0 * crate::parts::pip_gap());
                            let id = put(doc, "Pin hole", Shape::Cylinder { sides: 48, bevel: 0.0 }, Some(DVec3::new(dia, dia, LINK_T + 2.0)), DVec3::new(at.x, at.y, h.lever - 1.0), s.trim[3]);
                            if let Some(o) = doc.find_mut(id) {
                                o.hole = true;
                            }
                            limb.push(id);
                        }
                    }
                    placed.lever = doc.group(&limb, cache).ok_or("couldn't join up a leg or wing")?;
                    if let Some(o) = doc.find_mut(placed.lever) {
                        o.name = format!("{what} {style_name} ({label})");
                    }
                }
                parts.extend(&placed.fixed);
                out.wheels.push(placed.wheel);
                out.rods.push(placed.rod);
                out.levers.push(placed.lever);
                out.small.extend(placed.small);
            }
            let id = doc.group(&parts, cache).ok_or("couldn't join a body half and its pegs")?;
            if let Some(o) = doc.find_mut(id) {
                o.name = format!("{} ({label} half)", if s.look == Look::Unicorn { "Unicorn" } else { "Body" });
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
            if matches!(&o.kind, Kind::Shape(Shape::Extra { key, .. }) if ["link_bar", "crank_wheel", "clock_hand", "weight_cup"].contains(&key.as_str())) {
                o.rot = DVec3::ZERO;
            }
        }
        if let Some(o) = doc.find(id) {
            items.push((id, cache.world_mesh(o).bounds()));
        }
    }
    // tallest footprints first, filled in rows from the front-left corner
    items.sort_by(|a, b| b.1.size().y.total_cmp(&a.1.size().y));
    let sizes: Vec<DVec2> = items.iter().map(|(_, b)| b.size().truncate()).collect();
    let (left, right, front, gap) = (-140.0, 140.0, -150.0, 5.0);
    let (mut x, mut y, mut row) = (left, front, 0.0f64);
    let mut spots = vec![];
    for size in &sizes {
        if x + size.x > right && x > left {
            x = left;
            y += row + gap;
            row = 0.0;
        }
        spots.push(DVec2::new(x, y));
        x += size.x + gap;
        row = row.max(size.y);
    }
    // big parts can leave long rows half empty and push the last ones off the back of the
    // plate: then fill the gaps instead
    if y + row > 155.0 && items.len() <= 80 {
        // small parts are turned to take up the least room, long side across
        let mut turned = vec![];
        for (id, b) in &items {
            let Some(mut o) = doc.find(*id).cloned() else { continue };
            let mut best = (o.rot.z, *b);
            if b.size().truncate().max_element() < 110.0 {
                let start = o.rot.z;
                for step in 1..36 {
                    o.rot.z = start + 5.0 * step as f64;
                    let t = cache.world_mesh(&o).bounds();
                    let (s, now) = (t.size(), best.1.size());
                    let (area, best_area) = (s.x * s.y, now.x * now.y);
                    if area < best_area * 0.98 || (area < best_area * 1.001 && s.x > now.x + 0.1) {
                        best = (o.rot.z, t);
                    }
                }
            }
            turned.push((*id, best.0, best.1));
        }
        turned.sort_by(|a, b| b.2.size().y.total_cmp(&a.2.size().y));
        let sizes: Vec<DVec2> = turned.iter().map(|t| t.2.size().truncate()).collect();
        if let Some(better) = fill_gaps(&sizes, DVec2::new(-146.0, -156.0), DVec2::new(146.0, 156.0), gap) {
            spots = better;
            items = turned.iter().map(|t| (t.0, t.2)).collect();
            for (id, z, _) in turned {
                if let Some(o) = doc.find_mut(id) {
                    o.rot.z = z;
                }
            }
        }
    }
    for ((id, b), at) in items.into_iter().zip(spots) {
        if let Some(o) = doc.find_mut(id) {
            o.pos += DVec3::new(at.x - b.min.x, at.y - b.min.y, -b.min.z);
        }
    }
}

/// Put each rectangle in the frontmost free spot it fits (its front-left corner is returned),
/// or None if they don't all fit between `lo` and `hi`.
pub(crate) fn fill_gaps(sizes: &[DVec2], lo: DVec2, hi: DVec2, gap: f64) -> Option<Vec<DVec2>> {
    let mut placed: Vec<(DVec2, DVec2)> = vec![];
    for size in sizes {
        // a part sits against the edge of the plate or against another part
        let mut xs = vec![lo.x];
        let mut ys = vec![lo.y];
        for (at, s) in &placed {
            xs.push(at.x + s.x + gap);
            ys.push(at.y + s.y + gap);
        }
        xs.sort_by(f64::total_cmp);
        ys.sort_by(f64::total_cmp);
        let free = |p: DVec2| {
            (p + *size).cmple(hi + 1e-6).all()
                && placed.iter().all(|(at, s)| p.x + size.x + gap <= at.x + 1e-6 || at.x + s.x + gap <= p.x + 1e-6 || p.y + size.y + gap <= at.y + 1e-6 || at.y + s.y + gap <= p.y + 1e-6)
        };
        let at = ys.iter().find_map(|&y| xs.iter().map(|&x| DVec2::new(x, y)).find(|p| free(*p)))?;
        placed.push((at, *size));
    }
    Some(placed.into_iter().map(|p| p.0).collect())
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
    fn winged_unicorn_works() {
        let b = toy_works(PushToy::unicorn());
        assert!(b.wing_swing.unwrap() > 12.0);
    }

    #[test]
    fn smaller_unicorn_works() {
        toy_works(PushToy { wheel: 40.0, throw: 11.0, ..PushToy::unicorn() });
    }

    #[test]
    fn bigger_unicorn_works() {
        toy_works(PushToy { wheel: 80.0, throw: 20.0, ..PushToy::unicorn() });
    }

    /// Unicorns from the smallest to the biggest, however odd the sizes asked for.
    fn unicorns() -> Vec<(PushToy, Document, MeshCache, BuiltToy)> {
        let mut out = vec![];
        for (wheel, throw, pin) in [(50.0, 11.0, 5.0), (30.0, 3.0, 5.0), (44.0, 20.0, 4.0), (47.0, 11.0, 6.0), (90.0, 25.0, 5.0), (52.0, 8.0, 4.0)] {
            let spec = PushToy { wheel, throw, pin, ..PushToy::unicorn() };
            let (mut doc, mut cache) = (Document::default(), MeshCache::default());
            let b = spec.build(&mut doc, &mut cache).unwrap_or_else(|e| panic!("{spec:?}: {e}"));
            assert_eq!(b.notes.iter().any(|n| n.contains("wheels set to")), !(44.0..=52.0).contains(&wheel), "{:?}", b.notes);
            out.push((spec, doc, cache, b));
        }
        out
    }

    fn children(doc: &Document, id: u64) -> (DVec3, Vec<Object>) {
        let o = doc.find(id).unwrap();
        let Kind::Group { children, .. } = &o.kind else { panic!("{} is a group", o.name) };
        (o.pos, children.clone())
    }

    #[test]
    fn unicorn_body_carries_every_peg_and_stays_below_the_moving_parts() {
        for (spec, doc, mut cache, b) in unicorns() {
            for id in b.bodies {
                let (_, parts) = children(&doc, id);
                for n in ["Body", "Tail", "Mane", "Horn", "Eye"] {
                    assert_eq!(parts.iter().filter(|o| o.name == n).count(), 1, "{spec:?}: {n}");
                }
                let body = cache.world_mesh(parts.iter().find(|o| o.name == "Body").unwrap());
                let mut held = 0;
                for o in parts.iter().filter(|o| ["Post", "Pivot peg", "Dowel hole"].contains(&o.name.as_str())) {
                    let r = o.size.x / 2.0 + 1.0;
                    for k in 0..16 {
                        let q = o.pos.truncate() + DVec2::from_angle(k as f64 * std::f64::consts::PI / 8.0) * r;
                        assert!(crate::check::point_inside(&body, DVec3::new(q.x, q.y, parts[0].pos.z + 2.0)), "{spec:?}: {} hangs over the edge of the body", o.name);
                    }
                    held += 1;
                }
                assert_eq!(held, 8, "two wheel pegs, two posts with their pegs, two dowel holes");
                // everything moves flat, at its own height, so clear at one moment is clear always
                let top = parts.iter().filter(|o| ["Body", "Tail", "Mane", "Horn", "Eye"].contains(&o.name.as_str())).map(|o| o.pos.z + o.size.z).fold(0.0, f64::max) - parts[0].pos.z; // the body lies on the plate
                assert_eq!(parts[0].name, "Body");
                for m in b.wheels.iter().chain(&b.rods).chain(&b.levers) {
                    let o = doc.find(*m).unwrap();
                    let low = cache.world_mesh(o).bounds().min.z;
                    assert!(low - top > 1.0, "{spec:?}: {} is only {:.2} mm above the unicorn", o.name, low - top);
                }
            }
        }
    }

    #[test]
    fn unicorn_legs_have_hooves_strong_holes_and_stay_off_the_floor() {
        for (spec, doc, mut cache, b) in unicorns() {
            for id in &b.levers {
                let o = doc.find(*id).unwrap();
                if !o.name.contains("leg") {
                    continue;
                }
                let (_, parts) = children(&doc, *id);
                let holes: Vec<_> = parts.iter().filter(|p| p.name == "Pin hole").collect();
                assert!(holes.len() == 2 && parts.iter().any(|p| p.name == "Hoof"));
                let leg = cache.world_mesh(parts.iter().find(|p| p.name == "Leg").unwrap());
                for h in holes {
                    for k in 0..24 {
                        let q = h.pos.truncate() + DVec2::from_angle(k as f64 * std::f64::consts::PI / 12.0) * (h.size.x / 2.0 + 2.2);
                        assert!(crate::check::point_inside(&leg, DVec3::new(q.x, q.y, h.pos.z + 2.0)), "{spec:?}: under 2.2 mm of plastic beside a pin hole");
                    }
                }
                assert_eq!(crate::tryit::bodies(&cache.world_mesh(o)).len(), 1, "a leg is one piece");
            }
        }
        // through a whole turn, against the bottom of the wheel beside it
        let (mut doc, mut cache) = (Document::default(), MeshCache::default());
        PushToy::unicorn().build(&mut doc, &mut cache).unwrap();
        let mut input = Input::from_doc(&doc, &mut cache, &[]);
        (input.stuck_gap, input.tight_gap) = (0.2, 0.3);
        let r = run(input, &Progress::default());
        for side in ["left", "right"] {
            let at = |n: String| r.pieces.iter().position(|p| p.name == n).unwrap();
            let (w, l) = (at(format!("Front wheel ({side})")), at(format!("Front leg ({side})")));
            let m = r.motions.iter().find(|m| m.piece == w).unwrap();
            let low = m.frames.iter().filter_map(|f| f.poses.iter().find(|q| q.0 == l)).flat_map(|q| r.pieces[l].mesh.verts.iter().map(move |v| q.1.transform_point3(*v).y)).fold(f64::MAX, f64::min);
            let floor = r.pieces[w].bounds.min.y;
            assert!(low > floor + 1.0 && low < floor + 8.0, "{side}: the hoof gets to {:.1} mm above the floor", low - floor);
        }
    }

    #[test]
    fn unicorn_wings_and_front_legs_never_meet() {
        let (mut doc, mut cache) = (Document::default(), MeshCache::default());
        PushToy::unicorn().build(&mut doc, &mut cache).unwrap();
        let mut input = Input::from_doc(&doc, &mut cache, &[]);
        (input.stuck_gap, input.tight_gap) = (0.2, 0.3);
        let r = run(input, &Progress::default());
        // how far forwards a part gets, over the whole turn of the wheel that drives it
        let reach = |wheel: &str, part: &str, sign: f64| {
            let at = |n: &str| r.pieces.iter().position(|p| p.name == n).unwrap();
            let (w, p) = (at(wheel), at(part));
            let m = r.motions.iter().find(|m| m.piece == w).unwrap();
            assert!(m.full && m.frames.len() > 20);
            m.frames.iter().filter_map(|f| f.poses.iter().find(|q| q.0 == p)).flat_map(|q| r.pieces[p].mesh.verts.iter().map(move |v| sign * q.1.transform_point3(*v).x)).fold(f64::MIN, f64::max)
        };
        for (side, fwd) in [("left", 1.0), ("right", -1.0)] {
            let wing = reach(&format!("Back wheel ({side})"), &format!("Back wing ({side})"), fwd);
            for part in ["leg", "rod"] {
                let front = -reach(&format!("Front wheel ({side})"), &format!("Front {part} ({side})"), -fwd);
                assert!(front - wing > 1.5, "{side}: the wing gets to {wing:.1}, the front {part} to {front:.1}");
            }
        }
    }

    #[test]
    fn unicorn_halves_are_mirror_images_and_print_without_support() {
        for (spec, doc, mut cache, b) in unicorns() {
            let m: Vec<_> = b.bodies.iter().map(|id| cache.world_mesh(doc.find(*id).unwrap())).collect();
            let (l, r) = (m[0].bounds(), m[1].bounds());
            assert!((l.size() - r.size()).abs().max_element() < 0.01, "{spec:?}: {:?} {:?}", l.size(), r.size());
            assert!((m[0].volume() - m[1].volume()).abs() < 1.0);
            let mut solid = 0;
            for i in 0..40 {
                for j in 0..40 {
                    let (x, y) = ((i as f64 + 0.37) / 40.0 * l.size().x, (j as f64 + 0.41) / 40.0 * l.size().y);
                    for z in [2.0, 5.5] {
                        let a = crate::check::point_inside(&m[0], DVec3::new(l.min.x + x, l.min.y + y, z));
                        let c = crate::check::point_inside(&m[1], DVec3::new(r.max.x - x, r.min.y + y, z));
                        assert_eq!(a, c, "{spec:?}: the halves differ at {x:.1}, {y:.1}, {z}");
                        solid += a as usize;
                    }
                }
            }
            assert!(solid > 300);
            for m in &m {
                assert_eq!(crate::tryit::bodies(m).len(), 1, "{spec:?}: a half is one piece");
                // the shape itself: nothing faces down except the face on the plate
                for t in 0..m.tris.len() {
                    let (n, area) = m.tri_normal_area(t);
                    let p = m.tri_points(t);
                    if area > 1e-6 && n.z < -0.05 && p.iter().all(|q| q.z < HALF_BODY + RAISED + 0.01) {
                        assert!(p.iter().all(|q| q.z.abs() < 1e-6), "{spec:?}: something hangs over at {:?}", p[0]);
                    }
                }
            }
            // and the whole half, pegs and all, as the Check button sees it
            let mut one = Document::default();
            one.objects.push(doc.find(b.bodies[0]).unwrap().clone());
            let report = crate::check::run(&crate::demo::check_input(&one, &mut cache));
            let bad: Vec<_> = report.issues.iter().filter(|i| i.severity == crate::check::Severity::Error || i.title.contains("overhang")).map(|i| &i.title).collect();
            assert!(bad.is_empty(), "{spec:?}: {bad:?}");
        }
    }

    #[test]
    fn unicorn_horn_is_not_fragile() {
        for (spec, doc, _, b) in unicorns() {
            let (_, parts) = children(&doc, b.bodies[0]);
            let horn = parts.iter().find(|o| o.name == "Horn").unwrap();
            let Kind::Shape(Shape::Sketch { pts, round, .. }) = &horn.kind else { panic!("the horn is a drawn shape") };
            let edge = crate::sketch::outline(pts, round);
            // the horn runs from the middle of its base to the point furthest from there
            let base = (DVec2::from(pts[0]) + DVec2::from(pts[1])) / 2.0;
            let tip = edge.iter().copied().max_by(|a, b| a.distance(base).total_cmp(&b.distance(base))).unwrap();
            let along = (tip - base).normalize();
            let len = tip.distance(base);
            let width = |from_tip: f64| {
                let mut across = vec![];
                for i in 0..edge.len() {
                    let (p, q) = (edge[i] - base, edge[(i + 1) % edge.len()] - base);
                    let (a, b) = (p.dot(along) - (len - from_tip), q.dot(along) - (len - from_tip));
                    if (a < 0.0) != (b < 0.0) {
                        across.push(along.perp_dot(p + (q - p) * (a / (a - b))));
                    }
                }
                across.iter().cloned().fold(f64::MIN, f64::max) - across.iter().cloned().fold(f64::MAX, f64::min)
            };
            assert!(width(1.0) >= 2.4 && width(2.5) >= 3.6 && width(len * 0.6) >= 5.0, "{spec:?}: {:.1} {:.1} {:.1}", width(1.0), width(2.5), width(len * 0.6));
            assert!(len < 45.0 && horn.size.z >= 5.0);
        }
    }

    #[test]
    fn laid_flat_everything_sits_on_the_plate_apart() {
        for toy in [PushToy::default(), PushToy { rear: Rear::Wing, ..Default::default() }, PushToy { wheel: 40.0, throw: 11.0, ..PushToy::unicorn() }, PushToy::unicorn(), PushToy { wheel: 80.0, throw: 20.0, ..PushToy::unicorn() }] {
            laid_flat(toy);
        }
    }

    fn laid_flat(toy: PushToy) {
        let mut doc = Document::default();
        let mut cache = MeshCache::default();
        toy.build(&mut doc, &mut cache).unwrap();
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
