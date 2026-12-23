//! Step-down gears: ask for a ratio ("12 to 1") and get a train of gears on a base that works
//! first time. RoboForge picks the tooth counts, spaces the posts so the teeth mesh with a
//! little play, and stacks the gears so nothing else touches.
//!
//! Each step is a small gear pushing a big one. The big gear carries the next small gear on
//! its back, so two or three steps multiply up to a large ratio in a small space.

use crate::extras::PIN_PLAY;
use crate::mechanism::{fill_gaps, put};
use crate::scene::{Document, Kind, MeshCache};
use crate::shapes::Shape;
use glam::{DVec2, DVec3};

/// Thickness of a gear.
pub const GEAR_T: f64 = 6.0;
/// Space between one layer of gears and the next.
const LAYER_GAP: f64 = 1.0;
/// Height of the first gear, which is tall so it can be twisted with the fingers.
const GRIP_T: f64 = 20.0;
/// Small gears have at least this many teeth: fewer, and big gears' teeth dig into their roots.
const SMALL: std::ops::RangeInclusive<u32> = 15..=20;
const MOST_TEETH: u32 = 75;
/// The biggest step one pair of gears makes.
const BIGGEST_STEP: f64 = 5.0;
pub const BIGGEST_RATIO: f64 = 100.0;

/// How much further apart than touching the posts are, for `lash` mm of play between teeth
/// (the teeth have 20 degree sides).
fn spread(lash: f64) -> f64 {
    lash / (2.0 * 20f64.to_radians().tan())
}

/// How much to add between two gears' posts so the teeth run freely in the print.
pub fn play_between_posts() -> f64 {
    spread((crate::parts::pip_gap() * 0.8).clamp(0.15, 0.4))
}

/// The tooth counts (small, big) for each step, and the ratio they really make.
pub fn choose_teeth(ratio: f64) -> (Vec<(u32, u32)>, f64) {
    if ratio < 1.0 + 1e-9 {
        return (vec![(24, 24)], 1.0);
    }
    let steps = (1..=3).find(|n| ratio.powf(1.0 / *n as f64) <= BIGGEST_STEP + 1e-9).unwrap_or(3);
    let pairs: Vec<(u32, u32)> = SMALL.flat_map(|s| (s..=MOST_TEETH).map(move |b| (s, b))).filter(|(s, b)| *b as f64 / *s as f64 <= BIGGEST_STEP + 1e-9).collect();
    let r = |p: &(u32, u32)| p.1 as f64 / p.0 as f64;
    // exact beats close; among the exact ones, the smallest gears win
    let mut best: Option<((u64, u32, u32), Vec<(u32, u32)>)> = None;
    let mut consider = |v: Vec<(u32, u32)>| {
        let got: f64 = v.iter().map(r).product();
        let off = (got / ratio).ln().abs();
        let score = (if off < 1e-9 { 0 } else { 1 + (off * 2e4).round() as u64 }, v.iter().map(|p| p.0 + p.1).sum::<u32>(), v.iter().map(|p| p.1).max().unwrap_or(0));
        if best.as_ref().is_none_or(|(s, _)| score < *s) {
            best = Some((score, v));
        }
    };
    // the last step is found by working backwards from what's left of the ratio
    let last = |left: f64| SMALL.filter_map(move |s| {
        let b = (left * s as f64).round() as u32;
        (b >= s && b <= MOST_TEETH && b as f64 / s as f64 <= BIGGEST_STEP + 1e-9).then_some((s, b))
    });
    match steps {
        1 => last(ratio).for_each(|p| consider(vec![p])),
        2 => pairs.iter().for_each(|a| last(ratio / r(a)).for_each(|p| consider(vec![*a, p]))),
        _ => {
            for (i, a) in pairs.iter().enumerate() {
                for b in &pairs[i..] {
                    last(ratio / r(a) / r(b)).for_each(|p| consider(vec![*a, *b, p]));
                }
            }
        }
    }
    let mut v = best.map(|b| b.1).unwrap_or_else(|| vec![(15, 75); steps]);
    // biggest gear last: each post then stands clear of the big gear before it
    v.sort_by_key(|p| (p.1, p.0));
    let got = v.iter().map(r).product();
    (v, got)
}

/// "12", "7.5"
pub fn plain(v: f64) -> String {
    let s = format!("{v:.2}");
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

#[derive(Clone, Debug)]
pub struct GearTrain {
    /// where the middle goes on the plate
    pub at: DVec2,
    /// turns of the first gear for one turn of the last
    pub ratio: f64,
    /// tooth size (the gears' module)
    pub tooth: f64,
    pub pin: f64,
    /// filament numbers: base, first gear, gears between, last gear, arrows, caps
    pub colors: [u8; 6],
}

impl Default for GearTrain {
    fn default() -> Self {
        GearTrain { at: DVec2::ZERO, ratio: 12.0, tooth: 1.5, pin: 5.0, colors: [5, 2, 3, 4, 0, 0] }
    }
}

pub struct BuiltTrain {
    pub base: u64,
    /// first (the one to twist) to last
    pub gears: Vec<u64>,
    pub caps: Vec<u64>,
    /// (small, big) teeth in each step
    pub teeth: Vec<(u32, u32)>,
    pub ratio: f64,
    pub notes: Vec<String>,
}

impl GearTrain {
    /// Add the gears to the document, put together the way they work.
    pub fn build(&self, doc: &mut Document, cache: &mut MeshCache) -> Result<BuiltTrain, String> {
        let mut notes = vec![];
        let mut want = self.ratio;
        if !want.is_finite() || want <= 0.0 {
            return Err("the ratio must be a number bigger than 0, like 12".into());
        }
        if want < 1.0 {
            want = 1.0 / want;
            notes.push("These are step-down gears. To speed up instead, turn the last gear and the first one goes round faster (gently: that way round is stiff to turn).".into());
        }
        if want > BIGGEST_RATIO + 1e-9 {
            return Err(format!("{} to 1 is too big a step for one set of gears on the plate: ask for {BIGGEST_RATIO:.0} to 1 or less", plain(want)));
        }
        let (teeth, ratio) = choose_teeth(want);
        if (ratio / want - 1.0).abs() > 1e-6 {
            notes.push(format!("No whole numbers of teeth make exactly {} to 1 here, so this is {ratio:.3} to 1.", plain(want)));
        }
        let pin = self.pin.clamp(4.0, 6.0);
        let apart = play_between_posts();
        let far = |m: f64| teeth.iter().map(|(s, b)| m * (s + b) as f64 / 2.0 + apart).collect::<Vec<f64>>();
        let across = |m: f64| far(m).iter().sum::<f64>() + m * (teeth[0].0 + teeth[teeth.len() - 1].1 + 4) as f64 / 2.0;
        let biggest = |m: f64| teeth.iter().map(|t| m * (t.1 + 2) as f64).fold(0.0, f64::max);
        let slab = |m: f64| DVec2::new(far(m).iter().sum::<f64>() + 24.0, (biggest(m) * 0.6).max(34.0));
        // as big as asked for, or as big as the plate has room for (laid flat as well)
        let asked = self.tooth.clamp(1.0, 3.0);
        let room = |m: f64| {
            // the base, the gears and the caps, side by side
            let mut sizes: Vec<DVec2> = teeth.iter().map(|(_, b)| DVec2::splat(m * (b + 2) as f64)).collect();
            sizes.push(DVec2::splat(m * (teeth[0].0 + 2) as f64));
            sizes.push(slab(m));
            sizes.sort_by(|a, b| b.y.total_cmp(&a.y));
            sizes.extend(vec![DVec2::splat(pin + 5.0); teeth.len() + 1]);
            across(m) <= 285.0 && fill_gaps(&sizes, DVec2::new(-146.0, -156.0), DVec2::new(146.0, 156.0), 5.0).is_some()
        };
        let m = [asked, 2.5, 2.0, 1.75, 1.5, 1.25, 1.0].into_iter().filter(|m| *m <= asked + 1e-9).find(|m| room(*m)).ok_or("those gears would be bigger than the build plate: ask for a smaller ratio")?;
        if m < asked - 1e-9 {
            notes.push(format!("Tooth size set to {} so the gears fit on the plate.", plain(m)));
        }

        // posts in a line, the first gear at the left
        let mut x = self.at.x - across(m) / 2.0 + m * (teeth[0].0 + 2) as f64 / 2.0;
        let mut posts = vec![x];
        for d in far(m) {
            x += d;
            posts.push(x);
        }
        let y = self.at.y;
        let n = posts.len();
        let base_t = 4.0;
        let top = base_t - 0.01;
        let layer = GEAR_T + LAYER_GAP;
        // underside of the gears in each layer
        let level = |k: usize| top + 2.0 + 0.3 + k as f64 * layer;
        let [c_base, c_first, c_mid, c_last, c_arrow, c_cap] = self.colors;

        let size = slab(m);
        let slab = put(doc, "Base", Shape::Box { radius: 0.0, steps: 1 }, Some(DVec3::new(size.x, size.y, base_t)), DVec3::new((posts[0] + posts[n - 1]) / 2.0, y, 0.0), c_base);
        let mut fixed = vec![slab];
        let (mut gears, mut caps) = (vec![], vec![]);
        for (i, &px) in posts.iter().enumerate() {
            // which layer it sits on, and how thick it is where it turns on its pin
            let on = i.saturating_sub(1);
            let foot = level(on) - 0.3 - 2.0;
            let holds = if i == 0 { GRIP_T } else if i + 1 < n { GEAR_T + layer } else { GEAR_T };
            if foot > top + 0.1 {
                fixed.push(put(doc, "Post", Shape::Cylinder { sides: 48, bevel: 0.0 }, Some(DVec3::new(pin + 6.0, pin + 6.0, foot - top + 0.01)), DVec3::new(px, y, top), c_base));
            }
            let kit = |key: &str, p: Vec<f64>| Shape::Extra { key: key.into(), p, text: String::new() };
            fixed.push(put(doc, "Pivot peg", kit("pivot_peg", vec![pin, holds]), None, DVec3::new(px, y, foot), c_base));

            // teeth, small gear on top, turned so each big gear's gap meets the small gear's tooth
            let (name, z, small, thick, turn, color, arrow) = if i == 0 {
                ("First gear (twist this)".to_string(), teeth[0].0, 0, GRIP_T, 0.0, c_first, true)
            } else {
                let z = teeth[i - 1].1;
                let turn = if z % 2 == 0 { 180.0 / z as f64 } else { 0.0 };
                if i + 1 < n { (format!("Gear {}", i + 1), z, teeth[i].0, GEAR_T, turn, c_mid, false) } else { ("Last gear".to_string(), z, 0, GEAR_T, turn, c_last, true) }
            };
            // the small gear on top must keep a tooth pointing at the next gear
            let p = vec![z as f64, small as f64, m, pin, thick, layer, if arrow { 1.0 } else { 0.0 }, c_arrow as f64, -turn];
            let mid = crate::extras::step_gear_middle(&p);
            let mid = DVec2::from_angle(turn.to_radians()).rotate(mid);
            let id = put(doc, &name, kit("step_gear", p), None, DVec3::new(px + mid.x, y + mid.y, level(on)), color);
            if let Some(o) = doc.find_mut(id) {
                o.rot.z = turn;
            }
            gears.push(id);
            caps.push(put(doc, "Push cap", kit("push_cap", vec![pin]), None, DVec3::new(px, y, foot + 1.99 + holds + PIN_PLAY), c_cap));
        }
        let base = doc.group(&fixed, cache).ok_or("couldn't join the base and its pegs")?;
        if let Some(o) = doc.find_mut(base) {
            o.name = "Base with pegs".into();
        }
        let how = teeth.iter().map(|(s, b)| format!("{s} teeth turning {b}")).collect::<Vec<_>>().join(", then ");
        notes.push(format!(
            "Twist the first gear {} time{} and the last one goes round once, {} way. The gears: {how}.",
            plain(ratio),
            if (ratio - 1.0).abs() < 1e-6 { "" } else { "s" },
            if teeth.len() % 2 == 0 { "the same" } else { "the other" }
        ));
        Ok(BuiltTrain { base, gears, caps, teeth, ratio, notes })
    }
}

/// Is there a gear from a gear train or a clock in the design?
pub fn has_gears(doc: &Document) -> bool {
    doc.objects.iter().any(|o| matches!(&o.kind, Kind::Shape(Shape::Extra { key, .. }) if key == "step_gear" || key.starts_with("clock_") || key.starts_with("tick_")))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tryit::{run, Input, Progress, Report};

    #[test]
    fn teeth_make_the_ratio_asked_for() {
        for r in [1.0, 1.5, 2.0, 3.0, 4.0, 5.0, 6.0, 7.5, 8.0, 10.0, 12.0, 15.0, 16.0, 20.0, 24.0, 25.0, 30.0, 36.0, 48.0, 50.0, 60.0, 64.0, 72.0, 75.0, 90.0, 100.0] {
            let (t, got) = choose_teeth(r);
            assert!((got / r - 1.0).abs() < 1e-9, "{r}: {t:?} make {got}");
            assert!(t.iter().all(|(s, b)| *s >= 15 && b >= s && *b <= 75), "{r}: {t:?}");
        }
        assert_eq!(choose_teeth(12.0).0.len(), 2);
        assert_eq!(choose_teeth(60.0).0.len(), 3);
        // awkward ones come out within a tenth of a percent
        for r in [std::f64::consts::PI, 7.3, 13.7, 29.53, 97.0] {
            let (t, got) = choose_teeth(r);
            assert!((got / r - 1.0).abs() < 1e-3 || r < 5.0 && (got / r - 1.0).abs() < 0.01, "{r}: {t:?} make {got}");
        }
    }

    #[test]
    fn nothing_is_in_the_way_at_any_ratio() {
        // worked out from the plan alone, for hundreds of ratios at the tightest settings
        for r in 4..=400 {
            let (t, _) = choose_teeth(r as f64 / 4.0);
            let (m, pin) = (1.0, 6.0);
            let mut x = vec![0.0];
            for (s, b) in &t {
                x.push(x[x.len() - 1] + m * (s + b) as f64 / 2.0);
            }
            for j in 1..x.len() {
                let big = m * (t[j - 1].1 + 2) as f64 / 2.0;
                for i in 0..x.len() {
                    // posts of later gears pass this one; the first gear is tall; and earlier
                    // gears' caps come up to this one's height
                    let r_i = if i == 0 { m * (t[0].0 + 2) as f64 / 2.0 } else { pin / 2.0 + 3.0 };
                    if i > j || i + 1 < j {
                        assert!((x[i] - x[j]).abs() - big - r_i > 0.4, "{}: {t:?}: gear {j} and post {i}", r as f64 / 4.0);
                    }
                }
            }
        }
    }

    fn tried(spec: &GearTrain) -> (BuiltTrain, Report) {
        let (mut doc, mut cache) = (Document::default(), MeshCache::default());
        let b = spec.build(&mut doc, &mut cache).unwrap_or_else(|e| panic!("{spec:?}: {e}"));
        let mut input = Input::from_doc(&doc, &mut cache, &[]);
        (input.stuck_gap, input.tight_gap) = (0.2, 0.3);
        (b, run(input, &Progress::default()))
    }

    /// Twist the first gear all the way round: every gear turns, by what the teeth say.
    fn works(spec: GearTrain) {
        let (b, r) = tried(&spec);
        assert!(r.close.is_empty(), "{spec:?}: {:?}", r.lines());
        let at = |n: &str| r.pieces.iter().position(|p| p.name.starts_with(n)).unwrap();
        let m = r.motions.iter().find(|m| m.piece == at("First gear")).unwrap_or_else(|| panic!("{spec:?}: {:?}", r.lines()));
        assert!(m.full, "{spec:?}: {:?}", r.lines());
        assert_eq!(m.driven.len(), b.gears.len() - 1, "{spec:?}: {:?}", r.lines());
        let mut want = 1.0;
        for (i, (s, big)) in b.teeth.iter().enumerate() {
            want *= -(*s as f64) / *big as f64;
            let name = if i + 1 == b.teeth.len() { "Last gear".to_string() } else { format!("Gear {}", i + 2) };
            let got = m.turns_of(at(&name)).unwrap_or_else(|| panic!("{name} doesn't turn: {:?}", r.lines()));
            assert!((got / want - 1.0).abs() < 0.06, "{spec:?}: {name} goes {got:.4} of a turn, the teeth say {want:.4}");
        }
        assert!(r.lines().iter().any(|l| l.contains("For each full turn")), "{:?}", r.lines());
    }

    #[test]
    fn one_step_works() {
        works(GearTrain { ratio: 3.0, ..Default::default() });
    }

    #[test]
    fn two_steps_work() {
        works(GearTrain::default());
    }

    #[test]
    fn three_steps_work() {
        works(GearTrain { ratio: 60.0, ..Default::default() });
    }

    #[test]
    fn odd_teeth_and_other_sizes_work() {
        works(GearTrain { ratio: 7.3, tooth: 2.0, pin: 6.0, at: DVec2::new(5.0, -20.0), ..Default::default() });
        works(GearTrain { ratio: 1.0, tooth: 1.0, pin: 4.0, ..Default::default() });
    }

    #[test]
    fn gears_fit_the_plate_both_ways_and_print_without_support() {
        for ratio in [1.0, 2.0, 5.0, 12.0, 25.0, 60.0, 100.0] {
            for tooth in [1.0, 1.5, 3.0] {
                let (mut doc, mut cache) = (Document::default(), MeshCache::default());
                let b = GearTrain { ratio, tooth, ..Default::default() }.build(&mut doc, &mut cache).unwrap_or_else(|e| panic!("{ratio} {tooth}: {e}"));
                let all = |doc: &Document, cache: &mut MeshCache| doc.objects.iter().map(|o| (o.name.clone(), cache.world_mesh(o).bounds())).collect::<Vec<_>>();
                for (n, w) in all(&doc, &mut cache) {
                    assert!(w.min.x >= -150.0 && w.max.x <= 150.0 && w.min.y >= -160.0 && w.max.y <= 160.0, "{ratio} {tooth}: {n} {w:?}");
                }
                crate::mechanism::lay_flat(&mut doc, &mut cache);
                let flat = all(&doc, &mut cache);
                for (i, (n, w)) in flat.iter().enumerate() {
                    assert!(w.min.z.abs() < 1e-6 && w.min.x >= -150.0 && w.max.x <= 150.0 && w.min.y >= -160.0 && w.max.y <= 160.0, "{ratio} {tooth} laid flat: {n} {w:?}");
                    for (o, v) in &flat[i + 1..] {
                        assert!(w.max.x + 4.0 <= v.min.x || v.max.x + 4.0 <= w.min.x || w.max.y + 4.0 <= v.min.y || v.max.y + 4.0 <= w.min.y, "{ratio} {tooth}: {n} and {o} overlap");
                    }
                }
                for g in b.gears.iter().chain([&b.base]) {
                    let mesh = cache.world_mesh(doc.find(*g).unwrap());
                    assert_eq!(crate::tryit::bodies(&mesh).len(), 1);
                    for t in 0..mesh.tris.len() {
                        let (nn, a) = mesh.tri_normal_area(t);
                        assert!(a < 1e-6 || nn.z > -0.05 || mesh.tri_points(t).iter().all(|p| p.z.abs() < 1e-6), "{ratio} {tooth}: part of a piece hangs over");
                    }
                }
            }
        }
    }

    #[test]
    fn silly_ratios_are_refused_or_turned_round() {
        let (mut doc, mut cache) = (Document::default(), MeshCache::default());
        for r in [0.0, -3.0, f64::NAN, 5000.0] {
            assert!(GearTrain { ratio: r, ..Default::default() }.build(&mut doc, &mut cache).is_err());
            assert!(doc.objects.is_empty(), "nothing half-built is left behind");
        }
        let b = GearTrain { ratio: 0.25, ..Default::default() }.build(&mut doc, &mut cache).unwrap();
        assert!((b.ratio - 4.0).abs() < 1e-9 && b.notes.iter().any(|n| n.contains("speed up")));
    }
}
