//! Clock hands: an hour hand and a minute hand on one centre, with 12 to 1 gears between them,
//! behind a clock face. Push the minute hand round and the hour hand follows.
//!
//! The minute gear has a rod up the middle that carries the minute hand. It turns a big gear
//! on a post to one side, whose small gear turns the hour gear. The hour gear is a sleeve
//! round the minute hand's rod, and carries the hour hand. Both pairs of gears are the same
//! distance apart, so everything comes back to the one centre.

use crate::extras::{self, CLOCK_HAND_T, CLOCK_HOUR, CLOCK_HUB, CLOCK_MINUTE, CLOCK_SEAT, FACE_T, PIN_PLAY};
use crate::mechanism::put;
use crate::scene::{Document, MeshCache};
use crate::shapes::Shape;
use glam::{DVec2, DVec3};

/// 20 teeth turn 60, then 16 turn 64: 3 x 4 = 12, and 20 + 60 = 16 + 64.
const SIDE: (u32, u32) = (60, 16);
pub const SMALLEST: f64 = 150.0;
pub const BIGGEST: f64 = 170.0;

#[derive(Clone, Debug)]
pub struct ClockHands {
    pub at: DVec2,
    /// across the face
    pub size: f64,
    /// windows in the face, so the gears can be seen
    pub open: bool,
    /// the time the hands show to begin with (hours, minutes)
    pub time: (u32, u32),
    /// filament numbers: base, gears, face, numbers, hands, caps
    pub colors: [u8; 6],
}

impl Default for ClockHands {
    fn default() -> Self {
        ClockHands { at: DVec2::ZERO, size: SMALLEST, open: true, time: (10, 10), colors: [3, 4, 0, 1, 2, 1] }
    }
}

pub struct BuiltClock {
    pub base: u64,
    pub minute_gear: u64,
    pub side_gear: u64,
    pub hour_gear: u64,
    pub face: u64,
    pub hour_hand: u64,
    pub minute_hand: u64,
    pub caps: Vec<u64>,
    pub notes: Vec<String>,
}

impl ClockHands {
    /// Add the clock to the document, lying on its back, put together the way it works.
    pub fn build(&self, doc: &mut Document, cache: &mut MeshCache) -> Result<BuiltClock, String> {
        if !self.size.is_finite() || self.size <= 0.0 {
            return Err("the size must be a number of millimetres, like 150".into());
        }
        let mut notes = vec![];
        let size = self.size.clamp(SMALLEST, BIGGEST);
        if (size - self.size).abs() > 0.5 {
            notes.push(format!("The face is {size:.0} mm across: it can be {SMALLEST:.0} to {BIGGEST:.0} mm, so the gears aren't too fine and every part fits on the plate."));
        }
        let k = size / 150.0;
        let m = k;
        let pin = 5.0;
        let [c_base, c_gear, c_face, c_num, c_hand, c_cap] = self.colors;
        let kit = |key: &str, p: Vec<f64>| Shape::Extra { key: key.into(), p, text: String::new() };
        let at = |x: f64, y: f64, z: f64| DVec3::new(self.at.x + x, self.at.y + y, z);
        let round = |d: f64, h: f64| (Shape::Cylinder { sides: 48, bevel: 0.0 }, Some(DVec3::new(d, d, h)));

        // heights
        let top = 4.0 - 0.01;
        let low = top + 2.0 + 0.3; // minute gear, and the big gear on the side post
        let high = low + 7.0; // hour gear, and the small gear on the side post
        let face_z = high + CLOCK_HUB + 0.4;
        let hour_z = high + CLOCK_HOUR;
        let minute_z = low + CLOCK_MINUTE;

        // the base, with a stub for the middle, a peg for the side gear and four posts for the face
        let far = extras::clock_post(size);
        let wide = 2.0 * far + 14.0;
        let mut fixed = vec![put(doc, "Base", Shape::Box { radius: 0.0, steps: 1 }, Some(DVec3::new(wide, wide, 4.0)), at(0.0, 0.0, 0.0), c_base)];
        let (s, d) = round(pin + 6.0, 2.0);
        fixed.push(put(doc, "Foot", s, d, at(0.0, 0.0, top), c_base));
        let (s, d) = round(pin, CLOCK_SEAT + 0.3);
        fixed.push(put(doc, "Middle pin", s, d, at(0.0, 0.0, top + 1.99), c_base));
        let apart = m * 40.0 + crate::gears::play_between_posts();
        fixed.push(put(doc, "Side peg", kit("pivot_peg", vec![pin, 13.0]), None, at(0.0, -apart, top), c_base));
        let mut caps = vec![put(doc, "Push cap", kit("push_cap", vec![pin]), None, at(0.0, -apart, top + 1.99 + 13.0 + PIN_PLAY), c_cap)];
        for (x, y) in [(far, far), (-far, far), (-far, -far), (far, -far)] {
            let (s, d) = round(pin + 6.0, face_z - 2.0 - top + 0.01);
            fixed.push(put(doc, "Post", s, d, at(x, y, top), c_base));
            fixed.push(put(doc, "Face peg", kit("pivot_peg", vec![pin, FACE_T]), None, at(x, y, face_z - 2.0), c_base));
            caps.push(put(doc, "Push cap", kit("push_cap", vec![pin]), None, at(x, y, face_z - 0.01 + FACE_T + PIN_PLAY), c_cap));
        }

        // everything meshes with both hands at 12; from there each part goes as far round as
        // the time asked for takes it
        let minutes = ((self.time.0 % 12) * 60 + self.time.1.min(59)) as f64;
        let (minute_turn, hour_turn) = (-minutes * 6.0, -minutes * 0.5);
        let side_turn = -minute_turn / 3.0 + 3.0;
        let turned = |doc: &mut Document, name: &str, shape: Shape, mid: DVec2, x: DVec3, turn: f64, color: u8| {
            let turn = turn.rem_euclid(360.0);
            let mid = DVec2::from_angle(turn.to_radians()).rotate(mid);
            let id = put(doc, name, shape, None, x + mid.extend(0.0), color);
            if let Some(o) = doc.find_mut(id) {
                o.rot.z = turn;
            }
            id
        };
        let minute_gear = turned(doc, "Minute gear", kit("clock_minute_gear", vec![m]), DVec2::ZERO, at(0.0, 0.0, low), minute_turn, c_gear);
        let p = vec![SIDE.0 as f64, SIDE.1 as f64, m, pin, 6.0, 7.0, 0.0, 0.0, -3.0];
        let mid = extras::step_gear_middle(&p);
        let side_gear = turned(doc, "Side gear", kit("step_gear", p), mid, at(0.0, -apart, low), side_turn, c_gear);
        let hour_gear = turned(doc, "Hour gear", kit("clock_hour_gear", vec![m]), DVec2::ZERO, at(0.0, 0.0, high), hour_turn, c_gear);
        let face = put(doc, "Clock face", kit("clock_face", vec![size, if self.open { 0.0 } else { 1.0 }, c_num as f64]), None, at(0.0, 0.0, face_z), c_face);
        let hour = vec![0.0, 42.0 * k];
        let hour_hand = turned(doc, "Hour hand", kit("clock_hand", hour.clone()), extras::clock_hand_middle(&hour), at(0.0, 0.0, hour_z), hour_turn, c_hand);
        let minute = vec![1.0, 66.0 * k];
        let minute_hand = turned(doc, "Minute hand", kit("clock_hand", minute.clone()), extras::clock_hand_middle(&minute), at(0.0, 0.0, minute_z), minute_turn, c_hand);
        caps.push(put(doc, "Push cap", kit("push_cap", vec![pin]), None, at(0.0, 0.0, minute_z + CLOCK_HAND_T + 0.2), c_cap));

        let base = doc.group(&fixed, cache).ok_or("couldn't join the base and its posts")?;
        if let Some(o) = doc.find_mut(base) {
            o.name = "Base with posts".into();
        }
        notes.push("Push the minute hand round: each time it goes all the way round, the hour hand moves on by one hour. You turn it by hand; it doesn't run by itself yet.".into());
        Ok(BuiltClock { base, minute_gear, side_gear, hour_gear, face, hour_hand, minute_hand, caps, notes })
    }
}

/// How to put the printed parts together.
pub const PUT_TOGETHER: &str = "To put it together: minute gear on the middle pin, side gear on its peg with a cap, then the hour gear over the minute gear's rod, with the flat sides of both lined up. Next the face on its four posts with caps. Push the hour hand on, then the minute hand and the last cap. Point both hands the same way, at 12, as you push them on. The flat sides stop them slipping round.";

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tryit::{run, Input, Progress};

    /// Push the minute hand all the way round: the hour hand goes one hour, the same way.
    fn keeps_time(spec: ClockHands) {
        let (mut doc, mut cache) = (Document::default(), MeshCache::default());
        spec.build(&mut doc, &mut cache).unwrap();
        let mut input = Input::from_doc(&doc, &mut cache, &[]);
        (input.stuck_gap, input.tight_gap) = (0.2, 0.3);
        let r = run(input, &Progress::default());
        assert!(r.close.is_empty(), "{spec:?}: {:?}", r.lines());
        let at = |n: &str| r.pieces.iter().position(|p| p.name == n).unwrap();
        let hands = [at("Minute hand"), at("Minute gear")];
        let m = r.motions.iter().find(|m| hands.contains(&m.piece) || hands.iter().all(|h| m.carried.contains(h))).unwrap_or_else(|| panic!("{:?}", r.lines()));
        assert!(m.full, "{:?}", r.lines());
        for (name, want) in [("Side gear", -1.0 / 3.0), ("Hour gear", 1.0 / 12.0), ("Hour hand", 1.0 / 12.0)] {
            let got = m.turns_of(at(name)).unwrap_or_else(|| panic!("{name} doesn't turn: {:?}", r.lines()));
            assert!((got / want - 1.0).abs() < 0.08, "{name} goes {got:.4} of a turn, not {want:.4}");
        }
        let moved: Vec<usize> = m.frames.iter().flat_map(|f| f.poses.iter().map(|p| p.0)).collect();
        assert!(hands.iter().all(|h| moved.contains(h)), "the hand and its gear go together: {:?}", r.lines());
        assert!(!r.motions.iter().any(|m| m.piece == at("Clock face")), "only the hands and gears move: {:?}", r.lines());
        assert!(!moved.contains(&at("Clock face")) && !moved.contains(&at("Base with posts")));
    }

    #[test]
    fn hands_keep_time() {
        keeps_time(ClockHands::default());
    }

    #[test]
    fn hands_keep_time_big_and_solid() {
        keeps_time(ClockHands { size: BIGGEST, open: false, time: (3, 47), at: DVec2::new(10.0, 5.0), ..Default::default() });
    }

    #[test]
    fn hands_point_at_the_time() {
        for (time, hour, minute) in [((12, 0), 0.0, 0.0), ((3, 0), 90.0, 0.0), ((10, 10), 305.0, 60.0), ((6, 30), 195.0, 180.0)] {
            let (mut doc, mut cache) = (Document::default(), MeshCache::default());
            let b = ClockHands { time, ..Default::default() }.build(&mut doc, &mut cache).unwrap();
            for (id, want) in [(b.hour_hand, hour), (b.minute_hand, minute)] {
                // the tip is the point furthest from the middle; angles are clockwise from 12
                let mesh = cache.world_mesh(doc.find(id).unwrap());
                let tip = mesh.verts.iter().map(|v| v.truncate()).max_by(|a, b| a.length().total_cmp(&b.length())).unwrap();
                let got = tip.x.atan2(tip.y).to_degrees();
                assert!(((got - want + 540.0_f64).rem_euclid(360.0) - 180.0).abs() < 1.5, "{time:?}: {got} not {want}");
            }
        }
    }

    #[test]
    fn clock_fits_the_plate_and_prints_without_support() {
        for (size, open) in [(SMALLEST, true), (160.0, false), (BIGGEST, true)] {
            let (mut doc, mut cache) = (Document::default(), MeshCache::default());
            ClockHands { size, open, ..Default::default() }.build(&mut doc, &mut cache).unwrap();
            crate::mechanism::lay_flat(&mut doc, &mut cache);
            let flat: Vec<_> = doc.objects.iter().map(|o| (o.name.clone(), cache.world_mesh(o))).collect();
            assert_eq!(flat.len(), 13);
            for (i, (n, mesh)) in flat.iter().enumerate() {
                let w = mesh.bounds();
                assert!(w.min.z.abs() < 1e-6 && w.min.x >= -150.0 && w.max.x <= 150.0 && w.min.y >= -160.0 && w.max.y <= 160.0, "{size}: {n} {w:?}");
                for (o, v) in &flat[i + 1..] {
                    let v = v.bounds();
                    assert!(w.max.x + 4.0 <= v.min.x || v.max.x + 4.0 <= w.min.x || w.max.y + 4.0 <= v.min.y || v.max.y + 4.0 <= w.min.y, "{size}: {n} and {o} overlap");
                }
                assert_eq!(crate::tryit::bodies(mesh).len(), 1, "{n} is in one piece");
                for t in 0..mesh.tris.len() {
                    let (nn, a) = mesh.tri_normal_area(t);
                    assert!(a < 0.01 || nn.z > -0.72 || mesh.tri_points(t).iter().all(|p| p.z.abs() < 1e-6), "{size}: {n} hangs over {nn} {a} {:?}", mesh.tri_points(t));
                }
            }
        }
    }

    #[test]
    fn silly_sizes() {
        let (mut doc, mut cache) = (Document::default(), MeshCache::default());
        assert!(ClockHands { size: f64::NAN, ..Default::default() }.build(&mut doc, &mut cache).is_err() && doc.objects.is_empty());
        let b = ClockHands { size: 900.0, ..Default::default() }.build(&mut doc, &mut cache).unwrap();
        assert!(b.notes.iter().any(|n| n.contains("170 mm across")), "{:?}", b.notes);
    }
}
