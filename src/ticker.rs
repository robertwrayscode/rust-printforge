//! Tick-tock tester: the part of a clock that keeps time. A pendulum rocks an anchor, and the
//! anchor lets a toothed wheel go one tooth for every full swing. A weight on a thread turns
//! the wheel, and each tooth gives the pendulum a little push as it leaves.
//!
//! It hangs on a wall, so in the design it lies on its back: down the wall is -Y and out from
//! the wall is +Z. The pendulum rocks on a printed knife edge, which rubs far less than a pin.
//!
//! The shapes are a "deadbeat" escapement: the faces that stop a tooth are arcs about the
//! point the anchor rocks on, so the wheel never gets pushed backwards.

use crate::extras::{self, TICK_ANCHOR_Y as ANCHOR_Y};
use crate::mechanism::put;
use crate::scene::{Document, MeshCache};
use crate::shapes::Shape;
use glam::{DVec2, DVec3};

pub const TEETH: u32 = 22;

#[derive(Clone, Debug)]
pub struct Ticker {
    pub at: DVec2,
    /// filament numbers: back plate, ticking wheel, anchor, pendulum, caps and cover, weight cup
    pub colors: [u8; 6],
}

impl Default for Ticker {
    fn default() -> Self {
        Ticker { at: DVec2::ZERO, colors: [3, 4, 2, 0, 1, 5] }
    }
}

pub struct BuiltTicker {
    pub back: u64,
    pub wheel: u64,
    pub anchor: u64,
    pub pendulum: u64,
    pub cover: u64,
    pub cup: u64,
    pub caps: Vec<u64>,
    pub notes: Vec<String>,
}

impl Ticker {
    pub fn build(&self, doc: &mut Document, cache: &mut MeshCache) -> Result<BuiltTicker, String> {
        // the wheel's middle, placed so the whole length sits in the middle of the plate
        let mid = self.at + DVec2::new(0.0, 62.0);
        let [c_back, c_wheel, c_anchor, c_pend, c_cap, c_cup] = self.colors;
        let mut part = |name: &str, key: &str, p: Vec<f64>, at: DVec3, turn: f64, color: u8| {
            let off = DVec2::from_angle(turn.to_radians()).rotate(extras::middle(key, &p));
            let id = put(doc, name, Shape::Extra { key: key.into(), p, text: String::new() }, None, at + (mid + off).extend(0.0), color);
            if let Some(o) = doc.find_mut(id) {
                o.rot.z = turn;
            }
            id
        };
        let start = free_turn(0.0).ok_or("the ticking wheel has no room between the anchor's ends")?;
        let pivot = |z: f64| DVec3::new(0.0, ANCHOR_Y, z);
        let back = part("Back plate", "tick_back", vec![], DVec3::ZERO, 0.0, c_back);
        let wheel = part("Ticking wheel", "tick_wheel", vec![], DVec3::new(0.0, 0.0, extras::TICK_WHEEL_Z), -start, c_wheel);
        let anchor = part("Anchor", "tick_anchor", vec![], pivot(extras::TICK_ANCHOR_Z), 0.0, c_anchor);
        let pendulum = part("Pendulum", "tick_pendulum", vec![], pivot(extras::TICK_ROD_Z), 0.0, c_pend);
        let bob = DVec3::new(0.0, ANCHOR_Y - extras::TICK_LENGTH, 0.0);
        let cover = part("Coin cover", "tick_cover", vec![], bob + DVec3::Z * extras::TICK_COVER_Z, 0.0, c_cap);
        let cap = |z: f64| DVec3::Z * z;
        let caps = vec![
            part("Push cap", "push_cap", vec![5.0], cap(extras::TICK_WHEEL_CAP_Z), 0.0, c_cap),
            part("Push cap", "push_cap", vec![5.0], pivot(extras::TICK_POST_CAP_Z) + DVec3::Y * extras::TICK_TIP_Y, 0.0, c_cap),
            part("Push cap", "push_cap", vec![5.0], bob + cap(extras::TICK_BOB_CAP_Z), 0.0, c_cap),
        ];
        // the weight cup is printed standing up, but hangs from its thread beside the pendulum
        let cup = part("Weight cup", "weight_cup", vec![], DVec3::new(10.0, -130.0, 8.5), 0.0, c_cup);
        if let Some(o) = doc.find_mut(cup) {
            o.rot.x = -90.0;
        }
        let low = doc.find(cup).map(|o| cache.world_mesh(o).bounds().min.z).unwrap_or(0.0);
        if let Some(o) = doc.find_mut(cup) {
            o.pos.z += 8.5 - low;
        }
        Ok(BuiltTicker { back, wheel, anchor, pendulum, cover, cup, caps, notes: vec![
            "This is a tester for the part of a clock that ticks. Hang it on a wall, start the pendulum swinging, and the weight should keep it ticking for about 5 minutes per metre of thread. Try it can check the shapes, but only a print shows whether it really keeps going.".into(),
        ] })
    }
}

pub const PUT_TOGETHER: &str = "To put it together: tie about 1 m of thread through the small hole in the ticking wheel's rim, wind it clockwise round the drum, and hang the weight cup on the end. Put the wheel on its pin with a cap. Hang the anchor on the notched post, push the pendulum onto the front of the anchor, and add a cap. Fill the pendulum with coins and put its cover on. Screw the back plate to the wall by the top hole and tilt it until the tick and the tock sound even, then add the bottom screw. Start with about 15 quarters (85 g) in the cup, pull the pendulum about 3 cm to one side and let go. Add weight if it stops.";

fn spun(p: DVec2, deg: f64) -> DVec2 {
    DVec2::from_angle(deg.to_radians()).rotate(p)
}

fn crosses(a: &[DVec2], b: &[DVec2]) -> bool {
    let side = |p: DVec2, q: DVec2, r: DVec2| (q - p).perp_dot(r - p);
    let inside = |p: DVec2, poly: &[DVec2]| {
        let mut r = false;
        for i in 0..poly.len() {
            let (a, b) = (poly[i], poly[(i + poly.len() - 1) % poly.len()]);
            if (a.y > p.y) != (b.y > p.y) && p.x < (b.x - a.x) * (p.y - a.y) / (b.y - a.y) + a.x {
                r = !r;
            }
        }
        r
    };
    for i in 0..a.len() {
        let (p, q) = (a[i], a[(i + 1) % a.len()]);
        for j in 0..b.len() {
            let (r, s) = (b[j], b[(j + 1) % b.len()]);
            if side(p, q, r) * side(p, q, s) < 0.0 && side(r, s, p) * side(r, s, q) < 0.0 {
                return true;
            }
        }
    }
    inside(a[0], b) || inside(b[0], a)
}

/// Is the wheel, turned `turn` degrees clockwise, clear of the anchor rocked `swing` degrees?
/// `fat` is how much too big the parts came out all round, and `off` how much too far apart.
fn clear(turn: f64, swing: f64, fat: f64, off: f64) -> bool {
    let pitch = 360.0 / TEETH as f64;
    let tooth = extras::tick_tooth(fat);
    for (end, near) in extras::tick_pallets(fat).iter().zip([135.0, 45.0]) {
        let end: Vec<DVec2> = end.iter().map(|p| spun(*p, swing) + DVec2::new(0.0, ANCHOR_Y + off)).collect();
        for k in 0..TEETH {
            let a = 90.0 - turn - k as f64 * pitch;
            if ((a - near + 540.0f64).rem_euclid(360.0) - 180.0).abs() < 25.0 {
                let t: Vec<DVec2> = tooth.iter().map(|p| spun(*p, a - 90.0)).collect();
                if crosses(&t, &end) {
                    return false;
                }
            }
        }
    }
    true
}

/// The middle of the room the wheel has with the anchor at `swing`, in degrees clockwise.
fn free_turn(swing: f64) -> Option<f64> {
    let pitch = 360.0 / TEETH as f64;
    let n = 160;
    let free: Vec<bool> = (0..2 * n).map(|i| clear(i as f64 * pitch / n as f64, swing, 0.0, 0.0)).collect();
    let (mut best, mut from) = ((0, 0), None);
    for i in 0..=free.len() {
        match (free.get(i).copied().unwrap_or(false), from) {
            (true, None) => from = Some(i),
            (false, Some(f)) => {
                if i - f > best.0 {
                    best = (i - f, f);
                }
                from = None;
            }
            _ => {}
        }
    }
    (best.0 > 0).then(|| (best.1 as f64 + (best.0 - 1) as f64 / 2.0) * pitch / n as f64)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Swing the pendulum out and back with the weight always pulling the wheel round.
    /// Returns how many teeth went by, the furthest the wheel was pushed back, and the
    /// biggest single jump (all in teeth).
    fn one_swing(fat: f64, off: f64, wide: f64) -> Result<(f64, f64, f64), String> {
        let pitch = 360.0 / TEETH as f64;
        let n = 80i64;
        let at = |i: i64| i as f64 * pitch / n as f64;
        let ok = |i: i64, s: f64| clear(at(i), s, fat, off);
        let start = (0..n).find(|i| ok(*i, wide) && !ok(i + 1, wide)).ok_or("the wheel isn't stopped at the end of the swing")?;
        let (mut i, mut back, mut jump) = (start, 0, 0);
        let steps = (wide / 0.25) as i64;
        for s in (-steps..=steps).rev().chain(-steps + 1..=steps) {
            let s = s as f64 * 0.25;
            let mut b = 0;
            while !ok(i, s) {
                i -= 1;
                b += 1;
                if b > n / 4 {
                    return Err(format!("jams with the pendulum at {s}"));
                }
            }
            let mut f = 0;
            while ok(i + 1, s) {
                i += 1;
                f += 1;
                if f > n {
                    return Err(format!("the wheel runs away with the pendulum at {s}"));
                }
            }
            (back, jump) = (back.max(b), jump.max(f));
        }
        Ok(((i - start) as f64 / n as f64, back as f64 / n as f64, jump as f64 / n as f64))
    }

    #[test]
    fn each_swing_lets_one_tooth_by() {
        // printed right, fat, thin, with the pins too close or too far apart, and for small
        // and wide swings
        for (fat, off) in [(0.0, 0.0), (0.15, 0.0), (0.15, -0.4), (0.15, 0.4), (-0.15, -0.4), (-0.15, 0.4)] {
            for wide in [4.5, 6.0, 8.0] {
                let (teeth, back, jump) = one_swing(fat, off, wide).unwrap_or_else(|e| panic!("fat {fat} off {off} swing {wide}: {e}"));
                assert!((teeth - 1.0).abs() < 0.03, "fat {fat} off {off} swing {wide}: {teeth} teeth");
                assert!(back <= 0.04, "fat {fat} off {off} swing {wide}: pushed back {back}");
                assert!(jump < 0.45, "fat {fat} off {off} swing {wide}: jumps {jump}");
            }
        }
    }

    #[test]
    fn a_small_swing_stops_the_wheel() {
        // too small a swing to let a tooth go: the wheel must stay put, not run away
        let (teeth, _, _) = one_swing(0.0, 0.0, 0.75).unwrap_or((0.0, 0.0, 0.0));
        assert!(teeth.abs() < 0.03, "{teeth}");
    }

    #[test]
    fn try_it_rocks_the_pendulum() {
        use crate::tryit::{run, Input, Progress};
        let (mut doc, mut cache) = (Document::default(), MeshCache::default());
        Ticker::default().build(&mut doc, &mut cache).unwrap();
        let mut input = Input::from_doc(&doc, &mut cache, &[]);
        (input.stuck_gap, input.tight_gap) = (0.2, 0.3);
        let r = run(input, &Progress::default());
        assert!(r.close.is_empty(), "{:?}", r.lines());
        let at = |n: &str| r.pieces.iter().position(|p| p.name == n).unwrap();
        let hang = [at("Anchor"), at("Pendulum")];
        let m = r.motions.iter().find(|m| hang.contains(&m.piece)).unwrap_or_else(|| panic!("{:?}", r.lines()));
        assert!(m.hi >= 8.0 && m.lo <= -8.0, "{:?}", r.lines());
        assert!(hang.iter().all(|h| *h == m.piece || m.carried.contains(h) || m.driven.contains(h)), "{:?}", r.lines());
        assert!(!m.driven.contains(&at("Back plate")), "{:?}", r.lines());
    }

    #[test]
    fn ticker_fits_the_plate_and_prints_without_support() {
        let (mut doc, mut cache) = (Document::default(), MeshCache::default());
        Ticker::default().build(&mut doc, &mut cache).unwrap();
        for o in &doc.objects {
            let w = cache.world_mesh(o).bounds();
            assert!(w.min.z >= -1e-6 && w.min.x >= -150.0 && w.max.x <= 150.0 && w.min.y >= -160.0 && w.max.y <= 160.0, "{} {w:?}", o.name);
        }
        crate::mechanism::lay_flat(&mut doc, &mut cache);
        let flat: Vec<_> = doc.objects.iter().map(|o| (o.name.clone(), cache.world_mesh(o))).collect();
        assert_eq!(flat.len(), 9);
        for (i, (n, mesh)) in flat.iter().enumerate() {
            let w = mesh.bounds();
            assert!(w.min.z.abs() < 1e-6 && w.min.x >= -150.0 && w.max.x <= 150.0 && w.min.y >= -160.0 && w.max.y <= 160.0, "{n} {w:?}");
            for (o, v) in &flat[i + 1..] {
                let v = v.bounds();
                assert!(w.max.x + 4.0 <= v.min.x || v.max.x + 4.0 <= w.min.x || w.max.y + 4.0 <= v.min.y || v.max.y + 4.0 <= w.min.y, "{n} and {o} overlap");
            }
            assert_eq!(crate::tryit::bodies(mesh).len(), 1, "{n} is in one piece");
            for t in 0..mesh.tris.len() {
                let (nn, a) = mesh.tri_normal_area(t);
                let p = mesh.tri_points(t);
                assert!(a < 0.01 || nn.z > -0.72 || p.iter().all(|p| p.z.abs() < 1e-6), "{n} hangs over {p:?}");
            }
        }
    }
}
