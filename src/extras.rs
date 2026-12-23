//! More ready-to-print parts, described by a table of settings so each one gets its
//! Inspector controls automatically: home, home-lab, mechanical, fun, signs.

use crate::mesh::Mesh;
use crate::parts::{arc, circle, cube, cut, cyl_x, cyl_y, cyl_z, hexagon, moved, prism2d, rect2d, rev, rev_loop, rrect, solid, union, xz_extrude, yz_extrude};
use crate::shapes::{extrude, nest_contours, rounded_box, FontChoice};
use glam::{DQuat, DVec2, DVec3};
use std::f64::consts::{PI, TAU};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    Num,
    Int,
    /// a filament number, shown as colour swatches
    Colour,
    /// one of the listed options (value = index)
    Choice(&'static [&'static str]),
}

#[derive(Clone, Copy, Debug)]
pub struct Param {
    pub label: &'static str,
    pub min: f64,
    pub max: f64,
    pub def: f64,
    pub kind: Kind,
}

const fn num(label: &'static str, min: f64, max: f64, def: f64) -> Param {
    Param { label, min, max, def, kind: Kind::Num }
}
const fn int(label: &'static str, min: f64, max: f64, def: f64) -> Param {
    Param { label, min, max, def, kind: Kind::Int }
}
const fn colour(label: &'static str, def: f64) -> Param {
    Param { label, min: 0.0, max: 23.0, def, kind: Kind::Colour }
}
const fn choice(label: &'static str, opts: &'static [&'static str], def: f64) -> Param {
    Param { label, min: 0.0, max: (opts.len() - 1) as f64, def, kind: Kind::Choice(opts) }
}

pub struct Extra {
    pub key: &'static str,
    pub name: &'static str,
    pub category: &'static str,
    pub params: &'static [Param],
    /// default text, if the part takes text
    pub text: Option<&'static str>,
    pub help: &'static str,
}

const BOLTS: &[&str] = &["M3", "M4", "M5", "M6", "M8"];

pub const EXTRAS: &[Extra] = &[
    // ---- home
    Extra { key: "headphone_hanger", name: "Headphone hanger", category: "Home & storage", params: &[num("drop (mm)", 25.0, 80.0, 40.0), num("arm (mm)", 35.0, 80.0, 55.0), num("width (mm)", 15.0, 40.0, 25.0)], text: None, help: "Screws under a desk. Prints lying on its side (as shown) so the hook is strong." },
    Extra { key: "coaster", name: "Coaster", category: "Home & storage", params: &[num("diameter (mm)", 70.0, 120.0, 95.0), num("thickness (mm)", 3.0, 8.0, 4.0), choice("pattern", &["Plain", "Rings", "Hexagons"], 1.0), colour("text colour", 1.0)], text: Some(""), help: "A rim keeps drips in. Type text to raise it in a second colour." },
    Extra { key: "drawer_divider", name: "Drawer divider", category: "Home & storage", params: &[num("length (mm)", 60.0, 320.0, 200.0), num("height (mm)", 20.0, 100.0, 50.0), num("slot spacing (mm)", 20.0, 150.0, 60.0)], text: None, help: "Print two or more. Turn one upside down and slot them together to make a grid." },
    Extra { key: "self_watering_pot", name: "Self-watering pot", category: "Home & storage", params: &[num("diameter (mm)", 60.0, 160.0, 100.0), num("height (mm)", 60.0, 160.0, 100.0)], text: None, help: "Two pieces: the pot sits in the water tank. Thread a cotton cord through the middle hole as a wick; top up through the notch." },
    Extra { key: "key_rack", name: "Key rack", category: "Home & storage", params: &[int("hooks", 2.0, 8.0, 4.0), num("hook spacing (mm)", 20.0, 50.0, 30.0)], text: None, help: "Two countersunk screw holes. Prints flat on its back." },
    // ---- home lab
    Extra { key: "rack_panel", name: "10-inch rack panel", category: "Electronics", params: &[int("height (U)", 1.0, 4.0, 1.0), choice("type", &["Blank", "Keystone", "Vented"], 1.0), int("keystone jacks", 1.0, 12.0, 8.0)], text: None, help: "For 10-inch racks (254 mm). 19-inch panels are too wide for the H2C bed in one piece. Keystone holes fit standard snap-in jacks." },
    Extra { key: "tablet_stand", name: "Tablet stand", category: "Electronics", params: &[num("width (mm)", 50.0, 200.0, 120.0), num("angle (°)", 50.0, 80.0, 65.0), num("device thickness (mm)", 6.0, 16.0, 11.0)], text: None, help: "Prints lying on its side (as shown) for strength. Stand it up to use it." },
    Extra { key: "cable_tray", name: "Under-desk cable tray", category: "Electronics", params: &[num("length (mm)", 100.0, 320.0, 250.0), num("width (mm)", 40.0, 120.0, 70.0), num("depth (mm)", 30.0, 80.0, 45.0)], text: None, help: "Prints upside down (flanges on the plate). Screw the flanges under the desk." },
    // ---- mechanical
    Extra { key: "gt2_pulley", name: "GT2 pulley", category: "Hardware", params: &[int("teeth", 16.0, 60.0, 20.0), num("bore (mm)", 3.0, 8.0, 5.0), choice("belt", &["6 mm", "9 mm"], 0.0)], text: None, help: "For GT2 timing belts (2 mm pitch). M3 set-screw hole in the hub." },
    Extra { key: "thumb_knob", name: "Thumb knob", category: "Hardware", params: &[choice("bolt", BOLTS, 1.0), num("diameter (mm)", 14.0, 45.0, 24.0), num("height (mm)", 8.0, 25.0, 12.0)], text: None, help: "Push a hex nut (or bolt head) into the pocket underneath." },
    Extra { key: "slide_bolt", name: "Slide bolt latch", category: "Hardware", params: &[num("length (mm)", 40.0, 100.0, 60.0), num("gap (mm)", 0.2, 0.6, 0.35)], text: None, help: "Prints in place: the bolt slides in its guides straight off the plate. The small block is the catch for the door frame." },
    // ---- fun
    Extra { key: "d6", name: "Dice (D6)", category: "Fun", params: &[num("size (mm)", 12.0, 30.0, 16.0)], text: None, help: "Rounded die with sunk pips; opposite sides add up to 7. Paint the pips or leave them plain." },
    Extra { key: "d20", name: "Dice (D20)", category: "Fun", params: &[num("size (mm)", 16.0, 35.0, 22.0)], text: None, help: "Numbers sunk into every face; opposite faces add up to 21. 6. and 9. have a dot so you can tell them apart." },
    Extra { key: "ornament", name: "Ornament", category: "Holiday", params: &[choice("shape", &["Bauble", "Star", "Tree", "Disc"], 0.0), num("size (mm)", 40.0, 100.0, 65.0), colour("text colour", 2.0)], text: Some("Robert"), help: "Flat holiday ornament with a hanging loop. The name is raised in a second colour." },
    // ---- holiday
    Extra { key: "ornament_3d", name: "Round ornament", category: "Holiday", params: &[choice("shape", &["Ball", "Teardrop", "Onion dome", "Finial"], 0.0), choice("surface", &["Smooth", "Ribbed", "Twisted star", "Faceted gem"], 0.0), num("width (mm)", 40.0, 110.0, 70.0), choice("bands", &["None", "One stripe", "Three stripes"], 1.0), colour("band colour", 0.0), colour("cap colour", 4.0)], text: None, help: "A full 3D ornament made as two halves that print flat with no supports. Push short pieces of filament into the two little holes as pins, then glue the halves together." },
    Extra { key: "star_3d", name: "3D star", category: "Holiday", params: &[int("points", 4.0, 8.0, 5.0), num("width (mm)", 40.0, 120.0, 70.0), num("thickness (mm)", 8.0, 30.0, 16.0), colour("loop colour", 4.0)], text: None, help: "A puffy, faceted star in two halves that print flat with no supports. Use filament pieces as pins and glue the halves together." },
    Extra { key: "tree_3d", name: "Slot-together tree", category: "Holiday", params: &[num("height (mm)", 50.0, 140.0, 80.0), num("thickness (mm)", 2.0, 4.0, 3.0), num("slot gap (mm)", 0.1, 0.5, 0.2)], text: None, help: "Two flat trees that slide together into a 3D tree. Print flat; no glue needed. If the fit is too tight, raise the slot gap." },
    Extra { key: "snowflake", name: "Snowflake", category: "Holiday", params: &[choice("style", &["Classic", "Fern", "Crystal"], 0.0), num("width (mm)", 40.0, 120.0, 70.0), num("thickness (mm)", 2.0, 5.0, 3.0)], text: None, help: "Six-armed snowflake with a hanging loop. Prints flat." },
    Extra { key: "chess", name: "Chess piece", category: "Fun", params: &[choice("piece", &["Pawn", "Rook", "Knight", "Bishop", "Queen", "King"], 0.0), num("king height (mm)", 40.0, 120.0, 70.0)], text: None, help: "All pieces share one scale: set the king height and every piece matches." },
    Extra { key: "checker", name: "Checker", category: "Fun", params: &[num("diameter (mm)", 20.0, 45.0, 30.0), choice("style", &["Plain", "King"], 0.0)], text: None, help: "Stackable checkers piece with a ridged edge." },
    Extra { key: "gyroscope", name: "Gyroscope spinner", category: "Moving parts", params: &[num("diameter (mm)", 40.0, 90.0, 60.0), int("rings", 3.0, 6.0, 4.0)], text: None, help: "Prints in place: nested rings on cone pins that spin on different axes. Flick the inner rings after printing to free them." },
    // ---- mechanisms: a kit of parts that fit each other (same pin size on all of them)
    Extra { key: "crank_wheel", name: "Crank wheel", category: "Moving parts", params: &[num("diameter (mm)", 24.0, 90.0, 40.0), num("throw (mm)", 6.0, 38.0, 12.0), num("pin (mm)", 3.0, 8.0, 5.0), choice("rim", &["Plain", "Groove for a rubber band"], 0.0)], text: None, help: "A wheel with an off-centre pin. As the wheel turns, a Link bar on the pin is pushed back and forth: this is what makes legs walk and wings flap. 'Throw' is how far the pin is from the middle (the stroke is twice that). The wheel turns on a Pivot peg. For a toy that rolls along the floor, pick the grooved rim and stretch a rubber band round it so the wheel grips instead of sliding." },
    Extra { key: "link_bar", name: "Link bar", category: "Moving parts", params: &[num("hole spacing (mm)", 12.0, 150.0, 40.0), int("holes", 2.0, 5.0, 2.0), num("pin (mm)", 3.0, 8.0, 5.0)], text: None, help: "A flat bar with holes that turn freely on the kit's pins. Two holes make a connecting rod; three or more make a lever or a leg (pivot on one hole, push on another)." },
    Extra { key: "pivot_peg", name: "Pivot peg", category: "Moving parts", params: &[num("pin (mm)", 3.0, 8.0, 5.0), num("holds thickness (mm)", 3.0, 20.0, 6.0)], text: None, help: "A pin on a flat foot. Stand it on your body part where something should turn and Group the two. 6 mm holds a Crank wheel, 4 mm holds a Link bar. A Push cap on the tip keeps the part on." },
    Extra { key: "push_cap", name: "Push cap", category: "Moving parts", params: &[num("pin (mm)", 3.0, 8.0, 5.0)], text: None, help: "Pushes onto the narrow tip of a Pivot peg or a Crank wheel's pin so the part can't slide off. Add a drop of glue if it's loose." },
    Extra { key: "step_gear", name: "Step gear", category: "Moving parts", params: &[int("teeth", 12.0, 80.0, 45.0), int("small gear on top: teeth (0 = none)", 0.0, 40.0, 15.0), num("tooth size", 1.0, 3.0, 1.5), num("pin (mm)", 3.0, 8.0, 5.0), num("thickness (mm)", 4.0, 20.0, 6.0), num("small gear height (mm)", 4.0, 20.0, 7.0), choice("arrow", &["None", "Arrow"], 0.0), colour("arrow colour", 0.0), num("turn small gear (°)", -30.0, 30.0, 0.0)], text: None, help: "A gear that turns on a Pivot peg, with a smaller gear on its back to drive the next one. Gears mesh when their tooth size is the same. Put the pegs (teeth + teeth) x tooth size / 2 apart, plus 0.3 mm. For a whole set with the right spacing, use File > New from template > Step-down gears, or ask the AI helper for a ratio." },
    Extra { key: "clock_face", name: "Clock face", category: "Moving parts", params: &[num("across (mm)", 150.0, 170.0, 150.0), choice("middle", &["Open", "Solid"], 0.0), colour("number colour", 1.0)], text: None, help: "A clock face with raised numbers, held on four posts by Push caps. Open shows the gears behind it. For a whole working set, use File > New from template > Clock hands." },
    Extra { key: "clock_hand", name: "Clock hand", category: "Moving parts", params: &[choice("hand", &["Hour", "Minute"], 0.0), num("length (mm)", 25.0, 80.0, 42.0)], text: None, help: "Pushes onto the Clock hour gear's sleeve or the Clock minute gear's rod. The hole has two flat sides so the hand can't slip round." },
    Extra { key: "clock_minute_gear", name: "Clock minute gear", category: "Moving parts", params: &[num("tooth size", 1.0, 1.2, 1.0)], text: None, help: "20 teeth, with a rod up the middle that carries the minute hand. It turns a Step gear (60 teeth with 16 on top), which turns the Clock hour gear." },
    Extra { key: "clock_hour_gear", name: "Clock hour gear", category: "Moving parts", params: &[num("tooth size", 1.0, 1.2, 1.0)], text: None, help: "64 teeth, with a sleeve that fits round the Clock minute gear's rod and carries the hour hand. It goes round once for 12 turns of the minute gear." },
    Extra { key: "tick_wheel", name: "Ticking wheel", category: "Moving parts", params: &[], text: None, help: "A clock's escape wheel: 22 leaning teeth and a drum for the weight's thread. The Clock anchor lets one tooth past for each full swing of the pendulum. For the whole set, use File > New from template > Tick-tock tester." },
    Extra { key: "tick_anchor", name: "Clock anchor", category: "Moving parts", params: &[], text: None, help: "Rocks with the pendulum. Its two ends take turns stopping the Ticking wheel. It hangs on a knife edge on the back plate's notched post, and the pendulum pushes onto its front." },
    Extra { key: "tick_pendulum", name: "Clock pendulum", category: "Moving parts", params: &[], text: None, help: "Swings over and back about once a second. Fill the three pockets with coins: a heavier pendulum keeps going more easily." },
    Extra { key: "tick_cover", name: "Coin cover", category: "Moving parts", params: &[], text: None, help: "Keeps the coins in the Clock pendulum. Held on by a Push cap." },
    Extra { key: "weight_cup", name: "Weight cup", category: "Moving parts", params: &[], text: None, help: "Hangs on a thread and drives the Ticking wheel. Put coins in until the clock keeps going." },
    Extra { key: "tick_back", name: "Ticker back plate", category: "Moving parts", params: &[], text: None, help: "Screws to the wall. Holds the Ticking wheel's pin and the notched post the Clock anchor rocks on." },
    // ---- signs
    Extra { key: "name_plate", name: "Name plate / sign", category: "Signs & labels", params: &[num("width (mm)", 60.0, 250.0, 140.0), num("height (mm)", 25.0, 90.0, 45.0), colour("text colour", 1.0), choice("mounting", &["None", "Two screws"], 1.0)], text: Some("Robert Wray"), help: "Raised border and text in a second colour." },
    Extra { key: "bin_label", name: "Clip-on bin label", category: "Signs & labels", params: &[num("width (mm)", 20.0, 80.0, 38.0), num("wall (mm)", 0.8, 3.0, 1.2), colour("text colour", 1.0)], text: Some("SCREWS"), help: "Clips over a bin or box wall: set 'wall' to the wall thickness. Prints standing up, as shown." },
    Extra { key: "braille", name: "Braille label", category: "Signs & labels", params: &[colour("dot colour", 0.0)], text: Some("pantry"), help: "Standard Braille spacing (grade 1: letters, numbers, . and ,). Capitals are written as lower case." },
];

pub fn info(key: &str) -> Option<&'static Extra> {
    EXTRAS.iter().find(|e| e.key == key)
}

/// The settings for a part, filling in defaults and keeping them in range.
pub fn values(key: &str, p: &[f64]) -> Vec<f64> {
    let Some(e) = info(key) else { return p.to_vec() };
    e.params
        .iter()
        .enumerate()
        .map(|(i, s)| {
            let v = p.get(i).copied().unwrap_or(s.def).clamp(s.min, s.max);
            if matches!(s.kind, Kind::Num) { v } else { v.round() }
        })
        .collect()
}

pub fn build(key: &str, p: &[f64], text: &str) -> Option<Mesh> {
    let m = raw(key, p, text)?;
    // sit on the plate, centred
    let b = m.bounds();
    Some(moved(m, DVec3::new(-b.center().x, -b.center().y, -b.min.z)))
}

/// Parts are placed by the middle of their outline: this is where that is, measured from the
/// point the part is drawn about (usually what it turns on).
pub fn middle(key: &str, p: &[f64]) -> DVec2 {
    raw(key, p, "").map(|m| m.bounds().center().truncate()).unwrap_or_default()
}

fn raw(key: &str, p: &[f64], text: &str) -> Option<Mesh> {
    let v = values(key, p);
    let m = match key {
        "headphone_hanger" => headphone_hanger(v[0], v[1], v[2]),
        "coaster" => coaster(v[0], v[1], v[2] as usize, v[3] as u8, text),
        "drawer_divider" => drawer_divider(v[0], v[1], v[2]),
        "self_watering_pot" => self_watering_pot(v[0], v[1]),
        "key_rack" => key_rack(v[0] as usize, v[1]),
        "rack_panel" => rack_panel(v[0] as usize, v[1] as usize, v[2] as usize),
        "tablet_stand" => tablet_stand(v[0], v[1], v[2]),
        "cable_tray" => cable_tray(v[0], v[1], v[2]),
        "gt2_pulley" => gt2_pulley(v[0] as usize, v[1], if v[2] > 0.5 { 9.0 } else { 6.0 }),
        "thumb_knob" => thumb_knob(v[0] as usize, v[1], v[2]),
        "slide_bolt" => slide_bolt(v[0], v[1]),
        "d6" => d6(v[0]),
        "d20" => d20(v[0]),
        "ornament" => ornament(v[0] as usize, v[1], v[2] as u8, text),
        "ornament_3d" => ornament_3d(v[0] as usize, v[1] as usize, v[2], v[3] as usize, v[4] as u8, v[5] as u8),
        "star_3d" => star_3d(v[0] as usize, v[1], v[2], v[3] as u8),
        "tree_3d" => tree_3d(v[0], v[1], v[2]),
        "snowflake" => snowflake(v[0] as usize, v[1], v[2]),
        "chess" => chess(v[0] as usize, v[1]),
        "checker" => checker(v[0], v[1] > 0.5),
        "gyroscope" => gyroscope(v[0], v[1] as usize),
        "crank_wheel" => crank_wheel(v[0], v[1], v[2], v[3] >= 0.5),
        "link_bar" => link_bar(v[0], v[1] as usize, v[2]),
        "pivot_peg" => pivot_peg(v[0], v[1]),
        "push_cap" => push_cap(v[0]),
        "step_gear" => step_gear(&v),
        "clock_face" => clock_face(v[0], v[1] < 0.5, v[2] as u8),
        "clock_hand" => clock_hand(v[0] > 0.5, v[1]),
        "clock_minute_gear" => clock_minute_gear(v[0]),
        "clock_hour_gear" => clock_hour_gear(v[0]),
        "tick_wheel" => tick_wheel(),
        "tick_anchor" => tick_anchor(),
        "tick_pendulum" => tick_pendulum(),
        "tick_cover" => tick_cover(),
        "weight_cup" => weight_cup(),
        "tick_back" => tick_back(),
        "name_plate" => name_plate(v[0], v[1], v[2] as u8, v[3] > 0.5, text),
        "bin_label" => bin_label(v[0], v[1], v[2] as u8, text),
        "braille" => braille(text, v[0] as u8),
        _ => return None,
    };
    if m.tris.is_empty() {
        return None;
    }
    Some(m)
}

// ------------------------------------------------------------------ helpers

fn coloured(mut m: Mesh, c: u8) -> Mesh {
    m.colors = vec![c; m.tris.len()];
    m
}

fn sphere(c: DVec3, r: f64, sides: u32) -> Mesh {
    let n = 16;
    let prof: Vec<(f64, f64)> = (0..=n).map(|k| {
        let a = -PI / 2.0 + PI * k as f64 / n as f64;
        (r * a.cos().max(0.0), r * a.sin())
    }).collect();
    let mut p = prof;
    p[0].0 = 0.0;
    p[n].0 = 0.0;
    moved(rev(&p, sides), c)
}

/// Rotate and move a mesh (rotation keeps it inside-out-correct).
fn xform(mut m: Mesh, q: DQuat, t: DVec3) -> Mesh {
    for v in &mut m.verts {
        *v = q * *v + t;
    }
    m
}

/// Cone (or cylinder) from `base` along unit `dir`.
fn cone(base: DVec3, dir: DVec3, len: f64, r0: f64, r1: f64) -> Mesh {
    let m = rev(&[(0.0, 0.0), (r0, 0.0), (r1.max(0.0), len), (0.0, len)], 32);
    xform(m, DQuat::from_rotation_arc(DVec3::Z, dir.normalize()), base)
}

/// Text outlines `h` mm tall, centred on the origin; shrunk to fit `max_w` if given.
pub(crate) fn text_outlines(text: &str, h: f64, max_w: f64) -> Vec<Vec<DVec2>> {
    let t = text.trim();
    if t.is_empty() {
        return vec![];
    }
    let mut c = crate::makers::text_mm(t, FontChoice::Sans, h);
    let (mut mn, mut mx) = (DVec2::splat(f64::MAX), DVec2::splat(f64::MIN));
    for p in c.iter().flatten() {
        mn = mn.min(*p);
        mx = mx.max(*p);
    }
    let w = mx.x - mn.x;
    let s = if max_w > 0.0 && w > max_w { max_w / w } else { 1.0 };
    let mid = (mn + mx) / 2.0;
    for p in c.iter_mut().flatten() {
        *p = (*p - mid) * s;
    }
    c
}

fn text_solid(text: &str, h: f64, max_w: f64, z0: f64, z1: f64) -> Mesh {
    let c = text_outlines(text, h, max_w);
    if c.is_empty() {
        return Mesh::new();
    }
    solid(extrude(&nest_contours(c), z0, z1))
}

fn countersink(x: f64, y: f64, top: f64, r: f64) -> Mesh {
    union(vec![cyl_z(x, y, r, -1.0, top + 1.0, 24), moved(rev(&[(0.0, 0.0), (r, 0.0), (r * 2.1, r * 1.1), (r * 2.1, r * 1.1 + 1.0), (0.0, r * 1.1 + 1.0)], 24), DVec3::new(x, y, top - r * 1.1))])
}

fn poly(pts: &[(f64, f64)]) -> Vec<DVec2> {
    pts.iter().map(|p| DVec2::new(p.0, p.1)).collect()
}

// ------------------------------------------------------------------ home

fn headphone_hanger(drop: f64, arm: f64, w: f64) -> Mesh {
    // drawn side-on in X/Y, w thick in Z (prints lying down)
    let x0 = -30.0;
    let parts = vec![
        cube(DVec3::new(x0, 0.0, 0.0), DVec3::new(x0 + 6.0, drop + 5.0, w)),
        cube(DVec3::new(x0, drop, 0.0), DVec3::new(30.0, drop + 5.0, w)),
        cube(DVec3::new(x0, 0.0, 0.0), DVec3::new(x0 + arm, 6.0, w)),
        cube(DVec3::new(x0 + arm - 6.0, 0.0, 0.0), DVec3::new(x0 + arm, 14.0, w)),
        prism2d(poly(&[(x0 + 5.0, 5.0), (x0 + 18.0, 5.0), (x0 + 5.0, 18.0)]), 0.0, w),
        prism2d(poly(&[(x0 + 5.0, drop + 1.0), (x0 + 5.0, drop - 12.0), (x0 + 18.0, drop + 1.0)]), 0.0, w),
    ];
    let mut holes = vec![];
    for x in [0.0, 22.0] {
        holes.push(cyl_y(x, w / 2.0, 2.2, drop - 1.0, drop + 6.0, 24));
        // countersink on the underside of the plate (the screw head side), facing -Y
        let cs = rev(&[(0.0, -0.5), (4.6, -0.5), (4.6, 0.0), (2.2, 2.4), (0.0, 2.4)], 24);
        holes.push(xform(cs, DQuat::from_rotation_arc(DVec3::Z, DVec3::Y), DVec3::new(x, drop, w / 2.0)));
    }
    cut(union(parts), holes)
}

fn coaster(d: f64, t: f64, pattern: usize, col: u8, text: &str) -> Mesh {
    let r = d / 2.0;
    let base = union(vec![cyl_z(0.0, 0.0, r, 0.0, t, 120), rev_loop(&[(r - 3.0, t - 0.1), (r, t - 0.1), (r, t + 1.2), (r - 3.0, t + 1.2)], 120)]);
    let mut grooves = vec![];
    match pattern {
        1 => {
            let mut rr = 7.0;
            while rr < r - 6.0 {
                grooves.push(rev_loop(&[(rr - 0.6, t - 0.6), (rr + 0.6, t - 0.6), (rr + 0.6, t + 0.5), (rr - 0.6, t + 0.5)], 96));
                rr += 6.0;
            }
        }
        2 => {
            let (sx, sy) = (10.0, 10.0 * (3f64).sqrt() / 2.0);
            let n = (r / sy) as i32 + 1;
            for j in -n..=n {
                for i in -n..=n {
                    let x = i as f64 * sx + if j % 2 != 0 { sx / 2.0 } else { 0.0 };
                    let y = j as f64 * sy;
                    if (x * x + y * y).sqrt() < r - 9.0 {
                        let h: Vec<DVec2> = hexagon(8.0).iter().map(|p| *p + DVec2::new(x, y)).collect();
                        grooves.push(prism2d(h, t - 0.6, t + 0.5));
                    }
                }
            }
        }
        _ => {}
    }
    let body = if grooves.is_empty() { base } else { cut(base, grooves) };
    let txt = text_solid(text, (r * 0.3).min(14.0), r * 1.3, t - 0.2, t + 1.0);
    if txt.tris.is_empty() {
        body
    } else {
        union(vec![body, coloured(txt, col)])
    }
}

fn drawer_divider(l: f64, h: f64, spacing: f64) -> Mesh {
    let t = 2.0;
    let strip = cube(DVec3::new(0.0, 0.0, 0.0), DVec3::new(l, h, t));
    let mut slots = vec![];
    let mut x = spacing;
    while x < l - 5.0 {
        slots.push(cube(DVec3::new(x - (t + 0.4) / 2.0, h / 2.0, -1.0), DVec3::new(x + (t + 0.4) / 2.0, h + 1.0, t + 1.0)));
        x += spacing;
    }
    if slots.is_empty() { strip } else { cut(strip, slots) }
}

fn self_watering_pot(d: f64, h: f64) -> Mesh {
    let r = d / 2.0;
    let (wall, gap) = (2.0, 0.6);
    let hr = 0.4 * h;
    // water tank, with a fill notch
    let tank = rev(&[(0.0, 0.0), (r, 0.0), (r, hr), (r - wall, hr), (r - wall, wall), (0.0, wall)], 120);
    let notch = cube(DVec3::new(r - wall - 1.0, -8.0, hr - 14.0), DVec3::new(r + 1.0, 8.0, hr + 1.0));
    let tank = cut(tank, vec![notch]);
    // pot: hangs in the tank on a chamfered rim
    let rp = r - wall - gap;
    let fz = 0.75 * hr;
    let rim = r + 1.0;
    let pot = rev(
        &[(0.0, 0.0), (rp, 0.0), (rp, fz - (rim - rp)), (rim, fz), (rim, fz + 2.0), (rp, fz + 2.0), (rp, h), (rp - wall, h), (rp - wall, wall), (0.0, wall)],
        120,
    );
    let mut holes = vec![cyl_z(0.0, 0.0, 4.5, -1.0, wall + 1.0, 32)];
    for k in 0..6 {
        let a = TAU * k as f64 / 6.0;
        holes.push(cyl_z(rp * 0.55 * a.cos(), rp * 0.55 * a.sin(), 1.6, -1.0, wall + 1.0, 16));
    }
    let pot = cut(pot, holes);
    union(vec![tank, moved(pot, DVec3::new(2.0 * r + 8.0, 0.0, 0.0))])
}

fn key_rack(n: usize, spacing: f64) -> Mesh {
    let w = n as f64 * spacing + 16.0;
    let plate = rrect(w, 44.0, 5.0, 5.0);
    let mut parts = vec![plate];
    for i in 0..n {
        let x = -w / 2.0 + 8.0 + spacing * (i as f64 + 0.5);
        let hook = yz_extrude(vec![poly(&[(-3.0, 4.0), (3.0, 4.0), (3.0, 14.0), (9.0, 20.0), (9.0, 24.0), (-3.0, 24.0)])], 6.0);
        parts.push(moved(hook, DVec3::new(x, -8.0, 0.0)));
    }
    let body = union(parts);
    cut(body, vec![countersink(-w / 2.0 + 10.0, 14.0, 5.0, 2.2), countersink(w / 2.0 - 10.0, 14.0, 5.0, 2.2)])
}

// ------------------------------------------------------------------ home lab

fn obround(cx: f64, cy: f64, len: f64, r: f64, z0: f64, z1: f64) -> Mesh {
    let mut pts = arc(cx + len / 2.0, cy, r, -PI / 2.0, PI / 2.0, 12);
    pts.extend(arc(cx - len / 2.0, cy, r, PI / 2.0, 1.5 * PI, 12));
    prism2d(pts, z0, z1)
}

fn rack_panel(u: usize, kind: usize, jacks: usize) -> Mesh {
    let w = 254.0;
    let h = u as f64 * 44.45 - 0.8;
    let t = if kind == 1 { 2.2 } else { 3.0 };
    let mut parts = vec![cube(DVec3::new(-w / 2.0, -h / 2.0, 0.0), DVec3::new(w / 2.0, h / 2.0, t))];
    // stiffening ribs behind, between the ears
    for y in [-h / 2.0, h / 2.0 - 2.0] {
        parts.push(cube(DVec3::new(-104.0, y, 0.0), DVec3::new(104.0, y + 2.0, 12.0)));
    }
    if kind == 1 {
        // keystone jacks need a thin face but the rest can be thicker: frame around them
        parts.push(cube(DVec3::new(-104.0, -h / 2.0, 0.0), DVec3::new(-102.0, h / 2.0, 12.0)));
        parts.push(cube(DVec3::new(102.0, -h / 2.0, 0.0), DVec3::new(104.0, h / 2.0, 12.0)));
    }
    let body = union(parts);
    let mut holes = vec![];
    let top = h / 2.0 + 0.4;
    for k in 0..u {
        for off in [6.35, 38.1] {
            let y = top - k as f64 * 44.45 - off;
            for x in [-118.25, 118.25] {
                holes.push(obround(x, y, 4.0, 3.25, -1.0, t + 1.0));
            }
        }
    }
    match kind {
        1 => {
            let n = jacks.clamp(1, 12) as f64;
            let (kw, kh, gap) = (14.9, 16.3, 5.5);
            let total = n * kw + (n - 1.0) * gap;
            for i in 0..jacks.clamp(1, 12) {
                let x = -total / 2.0 + kw / 2.0 + i as f64 * (kw + gap);
                holes.push(cube(DVec3::new(x - kw / 2.0, -kh / 2.0, -1.0), DVec3::new(x + kw / 2.0, kh / 2.0, t + 1.0)));
            }
        }
        2 => {
            let mut x = -95.0;
            while x <= 95.0 {
                let sl = cube(DVec3::new(x - 1.6, -(h / 2.0 - 9.0), -1.0), DVec3::new(x + 1.6, h / 2.0 - 9.0, t + 1.0));
                holes.push(sl);
                x += 6.5;
            }
        }
        _ => {}
    }
    cut(body, holes)
}

fn tablet_stand(width: f64, angle: f64, slot: f64) -> Mesh {
    let a = angle.to_radians();
    let d = DVec2::new(-a.cos(), a.sin());
    let n = DVec2::new(-a.sin(), -a.cos());
    let lip_x = 30.0;
    let p0 = DVec2::new(lip_x - slot, 6.0);
    let len = 95.0;
    let p1 = p0 + d * len;
    let base_back = (p1 + n * 6.0).x.min(-30.0) - 4.0;
    let q = p0 + d * (len * 0.55);
    let parts = vec![
        prism2d(rect2d(base_back, 0.0, lip_x + 6.0, 6.0), 0.0, width),
        prism2d(rect2d(lip_x, 0.0, lip_x + 6.0, 20.0), 0.0, width),
        prism2d(vec![p0, p1, p1 + n * 6.0, p0 + n * 6.0], 0.0, width),
        prism2d(vec![DVec2::new(base_back, 0.0), DVec2::new(base_back + 8.0, 0.0), q + n * 5.0, q + n * 5.0 + d * 8.0], 0.0, width),
    ];
    // a cable hole through the base for charging
    let cable = cube(DVec3::new(lip_x - slot - 2.0, -1.0, width / 2.0 - 7.0), DVec3::new(lip_x + 1.0, 7.0, width / 2.0 + 7.0));
    cut(union(parts), vec![cable])
}

fn cable_tray(l: f64, w: f64, d: f64) -> Mesh {
    let t = 2.5;
    let c = 10.0f64.min(w / 3.0);
    let outer = yz_extrude(vec![poly(&[(-w / 2.0 - t, 0.0), (w / 2.0 + t, 0.0), (w / 2.0 + t, d - c), (w / 2.0 + t - c, d + t), (-w / 2.0 - t + c, d + t), (-w / 2.0 - t, d - c)])], l);
    let inner = yz_extrude(vec![poly(&[(-w / 2.0, -1.0), (w / 2.0, -1.0), (w / 2.0, d - c), (w / 2.0 - c, d), (-w / 2.0 + c, d), (-w / 2.0, d - c)])], l + 2.0);
    let flanges = vec![
        cube(DVec3::new(-l / 2.0, w / 2.0, 0.0), DVec3::new(l / 2.0, w / 2.0 + t + 16.0, 3.0)),
        cube(DVec3::new(-l / 2.0, -w / 2.0 - t - 16.0, 0.0), DVec3::new(l / 2.0, -w / 2.0, 3.0)),
    ];
    let mut body = union(vec![cut(outer, vec![inner]), union(flanges)]);
    let mut holes = vec![];
    let xs: Vec<f64> = if l > 200.0 { vec![-l / 2.0 + 20.0, 0.0, l / 2.0 - 20.0] } else { vec![-l / 2.0 + 20.0, l / 2.0 - 20.0] };
    for x in xs {
        for y in [w / 2.0 + t + 8.0, -w / 2.0 - t - 8.0] {
            holes.push(cyl_z(x, y, 2.2, -1.0, 4.0, 20));
        }
    }
    body = cut(body, holes);
    body
}

// ------------------------------------------------------------------ mechanical

fn gt2_pulley(teeth: usize, bore: f64, belt: f64) -> Mesh {
    let n = teeth as f64;
    let ro = n * 2.0 / (2.0 * PI) - 0.254;
    let hub_r = (ro + 1.5).max(8.0);
    let hub_h = 7.0;
    let tz0 = hub_h + 1.0;
    let tz1 = tz0 + belt + 0.5;
    let fr = ro + 1.3;
    let body = union(vec![
        cyl_z(0.0, 0.0, hub_r, 0.0, hub_h, 64),
        cyl_z(0.0, 0.0, fr, hub_h - 0.1, tz0, 96),
        cyl_z(0.0, 0.0, ro, tz0 - 0.1, tz1 + 0.1, (teeth * 8) as u32),
        rev(&[(0.0, tz1), (ro, tz1), (fr, tz1 + 1.3), (fr, tz1 + 2.0), (0.0, tz1 + 2.0)], 96),
    ]);
    let mut holes = vec![cyl_z(0.0, 0.0, bore / 2.0 + 0.1, -1.0, tz1 + 3.0, 40), cyl_x(0.0, hub_h / 2.0, 1.5, 0.0, hub_r + 1.0, 16)];
    let c = ro - 0.195;
    for k in 0..teeth {
        let a = TAU * k as f64 / n;
        holes.push(cyl_z(c * a.cos(), c * a.sin(), 0.555, tz0 + 0.0, tz1 + 0.05, 12));
    }
    cut(body, holes)
}

fn thumb_knob(bolt: usize, d: f64, h: f64) -> Mesh {
    let (bd, af, nh) = [(3.0, 5.5, 2.4), (4.0, 7.0, 3.2), (5.0, 8.0, 4.0), (6.0, 10.0, 5.0), (8.0, 13.0, 6.5)][bolt.min(4)];
    let r = (d / 2.0).max(af / 2.0 + 3.0);
    let bumps = ((r * 1.2) as usize).clamp(8, 40) as f64;
    let outline: Vec<DVec2> = (0..360).map(|i| {
        let a = TAU * i as f64 / 360.0;
        let k = ((1.0 + (bumps * a).cos()) / 2.0).powi(2);
        DVec2::from_angle(a) * (r - 1.2 * (1.0 - k))
    }).collect();
    let body = prism2d(outline, 0.0, h.max(nh + 3.0));
    let pocket = prism2d(hexagon(af + 0.3), -1.0, nh + 0.2);
    let hole = cyl_z(0.0, 0.0, bd / 2.0 + 0.2, -1.0, h + 1.0, 24);
    // soften the top edge
    let top = rev_loop(&[(r - 1.0, h + 0.01), (r + 1.0, h + 0.01), (r + 1.0, h - 2.0)], 96);
    cut(body, vec![pocket, hole, top])
}

fn slide_bolt(l: f64, g: f64) -> Mesh {
    let (bw, bh) = (8.0, 4.0);
    let half = bw / 2.0 + g;
    let rails = vec![
        cube(DVec3::new(-l / 2.0, -11.0, 0.0), DVec3::new(l / 2.0, -half, 3.0)),
        cube(DVec3::new(-l / 2.0, half, 0.0), DVec3::new(l / 2.0, 11.0, 3.0)),
    ];
    let mut guides = vec![];
    for c in [-l / 4.0, l / 4.0] {
        let g1 = cube(DVec3::new(c - 4.0, -11.0, 0.0), DVec3::new(c + 4.0, 11.0, bh + g + 2.0));
        guides.push(cut(g1, vec![cube(DVec3::new(c - 5.0, -half, -1.0), DVec3::new(c + 5.0, half, bh + g))]));
    }
    let mut base = union(rails.into_iter().chain(guides).collect());
    let mut holes = vec![];
    for x in [-l / 2.0 + 5.0, l / 2.0 - 5.0] {
        for y in [-7.5, 7.5] {
            holes.push(cyl_z(x, y, 1.7, -1.0, 4.0, 16));
        }
    }
    base = cut(base, holes);
    let bolt = union(vec![
        cube(DVec3::new(-l / 2.0 + 2.0, -bw / 2.0, 0.0), DVec3::new(l / 2.0 + 10.0, bw / 2.0, bh)),
        cyl_z(0.0, 0.0, 3.5, bh - 0.1, bh + 9.0, 24),
    ]);
    // the catch for the frame
    let kx = l / 2.0 + 16.0;
    let keeper = cut(
        cube(DVec3::new(kx, -11.0, 0.0), DVec3::new(kx + 10.0, 11.0, bh + g + 2.0)),
        vec![cube(DVec3::new(kx - 1.0, -half, -1.0), DVec3::new(kx + 11.0, half, bh + g)), cyl_z(kx + 5.0, -7.5, 1.7, -1.0, 9.0, 16), cyl_z(kx + 5.0, 7.5, 1.7, -1.0, 9.0, 16)],
    );
    union(vec![base, bolt, keeper])
}

// ------------------------------------------------------------------ fun

fn d6(s: f64) -> Mesh {
    let body = moved(rounded_box(DVec3::splat(s), s * 0.16, 4), DVec3::new(0.0, 0.0, -s / 2.0));
    let pr = s * 0.085;
    let g = s * 0.26;
    let layout = |n: usize| -> Vec<(f64, f64)> {
        let c = (0.0, 0.0);
        let (tl, tr, bl, br, ml, mr) = ((-g, g), (g, g), (-g, -g), (g, -g), (-g, 0.0), (g, 0.0));
        match n {
            1 => vec![c],
            2 => vec![tl, br],
            3 => vec![tl, c, br],
            4 => vec![tl, tr, bl, br],
            5 => vec![tl, tr, c, bl, br],
            _ => vec![tl, tr, ml, mr, bl, br],
        }
    };
    // face normal, its "right" and "up", and the number on it (opposites add to 7)
    let faces = [
        (DVec3::Z, DVec3::X, DVec3::Y, 1),
        (-DVec3::Z, DVec3::X, -DVec3::Y, 6),
        (-DVec3::Y, DVec3::X, DVec3::Z, 2),
        (DVec3::Y, -DVec3::X, DVec3::Z, 5),
        (DVec3::X, DVec3::Y, DVec3::Z, 3),
        (-DVec3::X, -DVec3::Y, DVec3::Z, 4),
    ];
    let mut pits = vec![];
    for (n, u, v, k) in faces {
        for (a, b) in layout(k) {
            pits.push(sphere(n * (s / 2.0 + pr * 0.25) + u * a + v * b, pr, 20));
        }
    }
    moved(cut(body, pits), DVec3::new(0.0, 0.0, s / 2.0))
}

fn d20(size: f64) -> Mesh {
    let phi = (1.0 + 5f64.sqrt()) / 2.0;
    let mut vs = vec![];
    for a in [-1.0, 1.0] {
        for b in [-phi, phi] {
            vs.push(DVec3::new(0.0, a, b));
            vs.push(DVec3::new(a, b, 0.0));
            vs.push(DVec3::new(b, 0.0, a));
        }
    }
    // faces: triples of vertices all 2 apart
    let mut faces: Vec<[usize; 3]> = vec![];
    for i in 0..12 {
        for j in i + 1..12 {
            for k in j + 1..12 {
                let e = |a: usize, b: usize| (vs[a].distance(vs[b]) - 2.0).abs() < 1e-6;
                if e(i, j) && e(j, k) && e(i, k) {
                    let n = (vs[j] - vs[i]).cross(vs[k] - vs[i]);
                    let c = vs[i] + vs[j] + vs[k];
                    faces.push(if n.dot(c) > 0.0 { [i, j, k] } else { [i, k, j] });
                }
            }
        }
    }
    // size = distance across opposite faces
    let f0 = faces[0];
    let inr = ((vs[f0[0]] + vs[f0[1]] + vs[f0[2]]) / 3.0).length();
    let scale = size / 2.0 / inr;
    let mut m = Mesh::new();
    for v in &vs {
        m.add_vert(*v * scale);
    }
    for f in &faces {
        m.add_tri(f[0] as u32, f[1] as u32, f[2] as u32);
    }
    let m = solid(m);
    let pv: Vec<DVec3> = vs.iter().map(|v| *v * scale).collect();
    // numbers: opposite faces add to 21
    let centre = |f: &[usize; 3]| (pv[f[0]] + pv[f[1]] + pv[f[2]]) / 3.0;
    let mut num = vec![0usize; 20];
    let mut next = 1;
    for i in 0..20 {
        if num[i] != 0 {
            continue;
        }
        let ci = centre(&faces[i]);
        let j = (0..20).find(|&j| centre(&faces[j]).distance(-ci) < 1e-6).unwrap_or(i);
        num[i] = next;
        num[j] = 21 - next;
        next += 1;
    }
    let edge = pv[faces[0][0]].distance(pv[faces[0][1]]);
    let th = edge * 0.3;
    let mut cuts = vec![];
    for (fi, f) in faces.iter().enumerate() {
        let c = centre(f);
        let n = c.normalize();
        let up = (pv[f[0]] - c).normalize();
        let right = up.cross(n);
        let label = match num[fi] {
            6 => "6.".to_string(),
            9 => "9.".to_string(),
            k => k.to_string(),
        };
        let outl = text_outlines(&label, th, edge * 0.5);
        if outl.is_empty() {
            continue;
        }
        let t = solid(extrude(&nest_contours(outl), -0.6, 1.0));
        let rot = glam::DMat3::from_cols(right, up, n);
        let q = DQuat::from_mat3(&rot);
        cuts.push(xform(t, q, c));
    }
    let mut out = cut(m, cuts);
    // stand it on a face
    let down = centre(&faces[0]).normalize();
    let q = DQuat::from_rotation_arc(down, -DVec3::Z);
    for v in &mut out.verts {
        *v = q * *v;
    }
    out
}

fn ornament(shape: usize, size: f64, col: u8, text: &str) -> Mesh {
    let r = size / 2.0;
    let t = 3.5;
    let (outline, top_y): (Vec<DVec2>, f64) = match shape {
        1 => {
            let pts = (0..10).map(|i| {
                let a = PI / 2.0 + PI * i as f64 / 5.0;
                DVec2::from_angle(a) * if i % 2 == 0 { r } else { r * 0.45 }
            }).collect();
            (pts, r)
        }
        2 => {
            let w = r * 0.95;
            let pts = poly(&[
                (0.0, r), (w * 0.45, r * 0.35), (w * 0.22, r * 0.35), (w * 0.7, -r * 0.25), (w * 0.3, -r * 0.25), (w, -r * 0.75),
                (r * 0.15, -r * 0.75), (r * 0.15, -r), (-r * 0.15, -r), (-r * 0.15, -r * 0.75), (-w, -r * 0.75),
                (-w * 0.3, -r * 0.25), (-w * 0.7, -r * 0.25), (-w * 0.22, r * 0.35), (-w * 0.45, r * 0.35),
            ]);
            (pts, r)
        }
        3 => (circle(r, 96), r),
        _ => {
            // bauble: a ball with a cap
            let mut pts = arc(0.0, 0.0, r * 0.9, PI / 2.0 + 0.32, PI / 2.0 + TAU - 0.32, 90);
            pts.extend(poly(&[(r * 0.28, r * 0.85), (r * 0.28, r * 1.0), (-r * 0.28, r * 1.0), (-r * 0.28, r * 0.85)]));
            (pts, r)
        }
    };
    let body = prism2d(outline, 0.0, t);
    let loop_ring = prism2d(circle(4.5, 32).iter().map(|p| *p + DVec2::new(0.0, top_y + 2.5)).collect(), 0.0, t);
    let body = cut(union(vec![body, loop_ring]), vec![cyl_z(0.0, top_y + 2.5, 2.2, -1.0, t + 1.0, 24)]);
    let txt = text_solid(text, r * 0.28, r * if shape == 1 { 0.9 } else { 1.25 }, t - 0.2, t + 1.0);
    let txt = if shape == 2 { moved(txt, DVec3::new(0.0, -r * 0.35, 0.0)) } else { txt };
    if txt.tris.is_empty() { body } else { union(vec![body, coloured(txt, col)]) }
}

// ------------------------------------------------------------------ holiday

/// Split a closed solid at z = 0 into two halves that each print flat-face-down, with
/// two holes for filament pins (1.75 mm) to line them up, laid side by side along X.
/// The hanging direction (+Y) is kept on both halves.
fn print_halves(parts: Vec<Mesh>, pins: &[(f64, f64)]) -> Mesh {
    let mut b = crate::mesh::Aabb::empty();
    for p in &parts {
        b = b.union(&p.bounds());
    }
    let (lo, hi) = (b.min - DVec3::splat(5.0), b.max + DVec3::splat(5.0));
    let below = cube(DVec3::new(lo.x, lo.y, lo.z), DVec3::new(hi.x, hi.y, 0.0));
    let above = cube(DVec3::new(lo.x, lo.y, 0.0), DVec3::new(hi.x, hi.y, hi.z));
    // cut each part on its own (cutting a merged multi-colour body can trip up the CSG)
    let mut tops = vec![];
    let mut bots = vec![];
    for p in parts {
        tops.push(cut(p.clone(), vec![below.clone()]));
        bots.push(cut(p, vec![above.clone()]));
    }
    let holes: Vec<Mesh> = pins.iter().map(|&(x, y)| cyl_z(x, y, 0.95, -4.0, 4.0, 16)).collect();
    let mut top = union(tops.into_iter().filter(|m| !m.tris.is_empty()).collect());
    let mut bot = union(bots.into_iter().filter(|m| !m.tris.is_empty()).collect());
    if !holes.is_empty() {
        top = cut(top, holes.clone());
        bot = cut(bot, holes);
    }
    let bot = xform(bot, DQuat::from_rotation_y(PI), DVec3::ZERO);
    let (bt, bb) = (top.bounds(), bot.bounds());
    let gap = 6.0;
    let top = moved(top, DVec3::new(-bt.max.x - gap / 2.0, 0.0, 0.0));
    let bot = moved(bot, DVec3::new(-bb.min.x + gap / 2.0, 0.0, 0.0));
    union(vec![top, bot])
}

/// A body of revolution with a shaped cross-section: `prof(t)` is the radius at height
/// t ∈ [0, 1] (0 at both ends), `cross(angle, t)` scales it round the outside.
fn loft(height: f64, rings: usize, sides: usize, prof: &dyn Fn(f64) -> f64, cross: &dyn Fn(f64, f64) -> f64) -> Mesh {
    let mut m = Mesh::new();
    let bottom = m.add_vert(DVec3::ZERO);
    let mut rows = vec![];
    for k in 1..rings {
        let t = k as f64 / rings as f64;
        let row: Vec<u32> = (0..sides)
            .map(|j| {
                let a = TAU * j as f64 / sides as f64;
                let r = prof(t) * cross(a, t);
                m.add_vert(DVec3::new(r * a.cos(), r * a.sin(), t * height))
            })
            .collect();
        rows.push(row);
    }
    let top = m.add_vert(DVec3::new(0.0, 0.0, height));
    for j in 0..sides {
        let j1 = (j + 1) % sides;
        m.add_tri(bottom, rows[0][j1], rows[0][j]);
        let last = &rows[rows.len() - 1];
        m.add_tri(top, last[j], last[j1]);
    }
    for k in 0..rows.len() - 1 {
        for j in 0..sides {
            let j1 = (j + 1) % sides;
            let (a, b, c, d) = (rows[k][j], rows[k][j1], rows[k + 1][j1], rows[k + 1][j]);
            m.add_quad(a, b, c, d);
        }
    }
    solid(m)
}

/// A slice of a lofted body between heights t0 and t1, closed with flat caps.
fn loft_band(height: f64, t0: f64, t1: f64, steps: usize, sides: usize, prof: &dyn Fn(f64) -> f64, cross: &dyn Fn(f64, f64) -> f64) -> Mesh {
    let mut m = Mesh::new();
    let c0 = m.add_vert(DVec3::new(0.0, 0.0, t0 * height));
    let rows: Vec<Vec<u32>> = (0..=steps)
        .map(|k| {
            let t = t0 + (t1 - t0) * k as f64 / steps as f64;
            (0..sides)
                .map(|j| {
                    let a = TAU * j as f64 / sides as f64;
                    let r = prof(t) * cross(a, t);
                    m.add_vert(DVec3::new(r * a.cos(), r * a.sin(), t * height))
                })
                .collect()
        })
        .collect();
    let c1 = m.add_vert(DVec3::new(0.0, 0.0, t1 * height));
    for j in 0..sides {
        let j1 = (j + 1) % sides;
        m.add_tri(c0, rows[0][j1], rows[0][j]);
        m.add_tri(c1, rows[steps][j], rows[steps][j1]);
        for k in 0..steps {
            m.add_quad(rows[k][j], rows[k][j1], rows[k + 1][j1], rows[k + 1][j]);
        }
    }
    solid(m)
}

fn ornament_3d(shape: usize, surface: usize, width: f64, bands: usize, band_col: u8, cap_col: u8) -> Mesh {
    let r = width / 2.0;
    // radius along the height, before scaling to the wanted width
    let raw = move |t: f64| -> f64 {
        let s = (PI * t).sin().max(0.0);
        let round = 2.0 * (t * (1.0 - t)).max(0.0).sqrt();
        match shape {
            1 => round * (1.0 - t).max(0.0).powf(0.45),
            2 => s * (1.0 - t).max(0.0).powf(1.25),
            3 => (PI * t.powf(1.8)).sin().max(0.0),
            _ => round,
        }
    };
    let peak = (0..=400).map(|i| raw(i as f64 / 400.0)).fold(0.0, f64::max);
    let height = match shape {
        1 => 2.3 * r,
        2 => 2.4 * r,
        3 => 3.2 * r,
        _ => 2.0 * r,
    };
    let prof = move |t: f64| raw(t) / peak * r;
    let (rings, sides) = if surface == 3 { (8, 8) } else { (72, 96) };
    let cross = move |a: f64, t: f64| -> f64 {
        match surface {
            1 => 1.0 - 0.06 * (0.5 - 0.5 * (12.0 * a).cos()),
            2 => {
                let ph = 6.0 * (a + t * PI * 0.5);
                let tri = (ph / TAU).fract() * 2.0 - 1.0; // -1..1 saw
                1.0 - 0.2 * tri.abs()
            }
            _ => 1.0,
        }
    };
    let body = loft(height, rings, sides, &prof, &cross);
    let mut parts = vec![body];
    // raised bands in a second colour
    let band_ts: &[f64] = match bands {
        1 => &[0.5],
        2 => &[0.3, 0.5, 0.7],
        _ => &[],
    };
    if !band_ts.is_empty() {
        let fat = |t: f64| prof(t) + 0.6;
        let bw = (r * 0.09).max(2.5);
        // bands sit around the widest part of the shape
        let peak_t = (0..=400).map(|i| i as f64 / 400.0).fold((0.0, 0.0), |(bt, bv), t| if raw(t) > bv { (t, raw(t)) } else { (bt, bv) }).0;
        for &bt in band_ts {
            let t = peak_t + (bt - 0.5) * 0.7;
            let half = bw / 2.0 / height;
            let band = loft_band(height, (t - half).max(0.02), (t + half).min(0.98), 4, sides, &fat, &cross);
            parts.push(coloured(band, band_col));
        }
    }
    // cap and hanging loop
    let cap_r = (r * 0.2).max(4.5);
    let cap_h = cap_r * 0.9;
    let z_top = height;
    let cap = union(vec![
        cyl_z(0.0, 0.0, cap_r, z_top - cap_h * 0.6, z_top + cap_h * 0.4, 48),
        cyl_z(0.0, 0.0, cap_r + 0.8, z_top - cap_h * 0.6, z_top - cap_h * 0.6 + 1.2, 48),
    ]);
    let ring_y = z_top + cap_h * 0.4 + 3.4;
    // the loop lies flat across the split so each half gets half its thickness
    let ring = xz_extrude(vec![circle(5.0, 40).iter().map(|p| *p + DVec2::new(0.0, ring_y)).collect()], 3.0);
    let ring = cut(ring, vec![cyl_y(0.0, ring_y, 2.6, -3.0, 3.0, 32)]);
    parts.push(coloured(union(vec![cap, ring]), cap_col));
    // the body doesn't need to be merged with the bands and cap before splitting
    // stand it up so it hangs along +Y, centred, then split down the middle
    let parts: Vec<Mesh> = parts.into_iter().map(|p| xform(p, DQuat::from_rotation_x(-PI / 2.0), DVec3::new(0.0, -height / 2.0, 0.0))).collect();
    let mid_y = (0..=400).map(|i| i as f64 / 400.0).fold((0.0, 0.0), |(bt, bv), t| if raw(t) > bv { (t, raw(t)) } else { (bt, bv) }).0 * height - height / 2.0;
    let pin = r * 0.38;
    print_halves(parts, &[(-pin, mid_y), (pin, mid_y)])
}

fn star_outline(points: usize, r: f64, inner: f64) -> Vec<DVec2> {
    (0..points * 2)
        .map(|i| {
            let a = PI / 2.0 + PI * i as f64 / points as f64;
            DVec2::from_angle(a) * if i % 2 == 0 { r } else { r * inner }
        })
        .collect()
}

fn star_3d(points: usize, width: f64, thick: f64, loop_col: u8) -> Mesh {
    let r = width / 2.0;
    let outline = star_outline(points, r, 0.45);
    let h = thick / 2.0;
    let mut m = Mesh::new();
    let ring: Vec<u32> = outline.iter().map(|p| m.add_vert(DVec3::new(p.x, p.y, 0.0))).collect();
    let up = m.add_vert(DVec3::new(0.0, 0.0, h));
    let dn = m.add_vert(DVec3::new(0.0, 0.0, -h));
    let n = ring.len();
    for i in 0..n {
        let j = (i + 1) % n;
        m.add_tri(ring[i], ring[j], up);
        m.add_tri(ring[j], ring[i], dn);
    }
    let star = solid(m);
    // loop on the top point, thin enough to split into two printable halves
    let lt = 3.0f64.min(thick * 0.5);
    let ly = r + 3.0;
    let lp = prism2d(circle(4.5, 36).iter().map(|p| *p + DVec2::new(0.0, ly)).collect(), -lt / 2.0, lt / 2.0);
    let lp = cut(lp, vec![cyl_z(0.0, ly, 2.3, -5.0, 5.0, 24)]);
    let pin = r * 0.16;
    print_halves(vec![star, coloured(lp, loop_col)], &[(-pin, 0.0), (pin, 0.0)])
}

fn tree_outline(h: f64) -> Vec<DVec2> {
    let w = h * 0.38;
    let pts = [
        (0.0, 1.0), (0.55, 0.68), (0.3, 0.68), (0.78, 0.38), (0.45, 0.38), (1.0, 0.1), (0.14, 0.1), (0.14, 0.0),
        (-0.14, 0.0), (-0.14, 0.1), (-1.0, 0.1), (-0.45, 0.38), (-0.78, 0.38), (-0.3, 0.68), (-0.55, 0.68),
    ];
    pts.iter().map(|&(x, y)| DVec2::new(x * w, y * h)).collect()
}

fn tree_3d(height: f64, thick: f64, gap: f64) -> Mesh {
    let o = tree_outline(height);
    let sw = thick + gap;
    let mid = height * 0.5;
    // piece A: slot from the top down to the middle (pronged top)
    let a = prism2d(o.clone(), 0.0, thick);
    let a = cut(a, vec![cube(DVec3::new(-sw / 2.0, mid, -1.0), DVec3::new(sw / 2.0, height + 1.0, thick + 1.0))]);
    // piece B: slot from the bottom up to the middle, and the hanging loop on top
    let b = prism2d(o, 0.0, thick);
    let ly = height + 3.0;
    let tab = prism2d(circle(4.0, 32).iter().map(|p| *p + DVec2::new(0.0, ly)).collect(), 0.0, thick);
    let b = cut(union(vec![b, tab]), vec![
        cube(DVec3::new(-sw / 2.0, -1.0, -1.0), DVec3::new(sw / 2.0, mid, thick + 1.0)),
        cyl_z(0.0, ly, 2.0, -1.0, thick + 1.0, 24),
    ]);
    let w = height * 0.38;
    union(vec![moved(a, DVec3::new(-w - 3.0, 0.0, 0.0)), moved(b, DVec3::new(w + 3.0, 0.0, 0.0))])
}

fn bar(p: DVec2, q: DVec2, w: f64) -> Vec<DVec2> {
    let d = (q - p).normalize_or_zero();
    let n = DVec2::new(-d.y, d.x) * (w / 2.0);
    vec![p - n, q - n, q + n, p + n]
}

fn snowflake(style: usize, width: f64, thick: f64) -> Mesh {
    let r = width / 2.0;
    let w = (r * 0.09).max(2.2);
    let mut pieces = vec![prism2d(hexagon(r * 0.42), 0.0, thick)];
    // one arm drawn pointing along +Y, then copied round six times
    let mut arm: Vec<Vec<DVec2>> = vec![bar(DVec2::ZERO, DVec2::new(0.0, r * 0.92), w)];
    let branch = |at: f64, len: f64, ang: f64| -> Vec<Vec<DVec2>> {
        let p = DVec2::new(0.0, at * r);
        let d1 = DVec2::from_angle(PI / 2.0 - ang);
        let d2 = DVec2::from_angle(PI / 2.0 + ang);
        vec![bar(p, p + d1 * len * r, w * 0.85), bar(p, p + d2 * len * r, w * 0.85)]
    };
    match style {
        1 => {
            for (at, len) in [(0.35, 0.2), (0.5, 0.26), (0.65, 0.22), (0.8, 0.15)] {
                arm.extend(branch(at, len, PI / 4.0));
            }
        }
        2 => {
            arm.extend(branch(0.45, 0.3, PI / 3.0));
            arm.push(hexagon(w * 2.6).iter().map(|p| *p + DVec2::new(0.0, r * 0.75)).collect());
        }
        _ => {
            arm.extend(branch(0.45, 0.28, PI / 3.0));
            arm.extend(branch(0.72, 0.18, PI / 3.0));
        }
    }
    for k in 0..6 {
        let rot = DVec2::from_angle(TAU * k as f64 / 6.0);
        for pg in &arm {
            pieces.push(prism2d(pg.iter().map(|p| rot.rotate(*p)).collect(), 0.0, thick));
        }
    }
    let ly = r * 0.92 + 3.0;
    pieces.push(prism2d(circle(4.0, 32).iter().map(|p| *p + DVec2::new(0.0, ly)).collect(), 0.0, thick));
    cut(union(pieces), vec![cyl_z(0.0, ly, 2.0, -1.0, thick + 1.0, 24)])
}

fn chess(piece: usize, king_h: f64) -> Mesh {
    let k = king_h;
    let rb = 0.2 * k;
    let base = |r: f64| vec![(0.0, 0.0), (r, 0.0), (r, 0.035 * k), (r * 0.9, 0.05 * k), (r * 0.72, 0.075 * k), (r * 0.62, 0.1 * k)];
    let ball = |z: f64, r: f64| sphere(DVec3::new(0.0, 0.0, z), r, 40);
    match piece {
        0 => {
            let r = rb * 0.8;
            let mut p = base(r);
            p.extend([(r * 0.38, 0.28 * k), (r * 0.72, 0.30 * k), (r * 0.72, 0.32 * k), (r * 0.35, 0.34 * k), (0.0, 0.34 * k)]);
            union(vec![rev(&p, 64), ball(0.42 * k, 0.1 * k)])
        }
        1 => {
            let r = rb * 0.9;
            let mut p = base(r);
            p.extend([(r * 0.55, 0.40 * k), (r * 0.8, 0.45 * k), (r * 0.8, 0.58 * k), (0.0, 0.58 * k)]);
            let body = rev(&p, 64);
            let mut cuts = vec![cyl_z(0.0, 0.0, r * 0.5, 0.52 * k, 0.6 * k, 48)];
            for i in 0..4 {
                let a = PI / 4.0 + i as f64 * PI / 2.0;
                let d = DVec3::new(a.cos(), a.sin(), 0.0);
                let s = cube(DVec3::new(-r, -0.035 * k, 0.5 * k), DVec3::new(r, 0.035 * k, 0.6 * k));
                cuts.push(xform(moved(s, DVec3::new(r * 0.6, 0.0, 0.0)), DQuat::from_rotation_arc(DVec3::X, d), DVec3::ZERO));
            }
            cut(body, cuts)
        }
        2 => {
            let r = rb * 0.95;
            let mut p = base(r);
            p.extend([(r * 0.55, 0.16 * k), (0.0, 0.16 * k)]);
            let head = xz_extrude(vec![poly(&[
                (-0.13, 0.13), (0.13, 0.13), (0.12, 0.26), (0.06, 0.34), (0.15, 0.42), (0.18, 0.49), (0.16, 0.54),
                (0.08, 0.55), (0.03, 0.62), (-0.02, 0.66), (-0.05, 0.6), (-0.1, 0.54), (-0.14, 0.42), (-0.15, 0.25),
            ]).iter().map(|q| *q * k).collect()], 0.2 * k);
            union(vec![rev(&p, 64), head])
        }
        3 => {
            let r = rb * 0.9;
            let mut p = base(r);
            p.extend([(r * 0.33, 0.42 * k), (r * 0.65, 0.45 * k), (r * 0.65, 0.47 * k), (r * 0.3, 0.49 * k), (0.0, 0.49 * k)]);
            let head = rev(&[(0.0, 0.47 * k), (0.07 * k, 0.5 * k), (0.085 * k, 0.56 * k), (0.06 * k, 0.63 * k), (0.0, 0.67 * k)], 48);
            let slit = xform(cube(DVec3::new(-0.15 * k, -0.012 * k, -0.06 * k), DVec3::new(0.15 * k, 0.012 * k, 0.06 * k)), DQuat::from_rotation_y(0.6), DVec3::new(0.03 * k, 0.0, 0.6 * k));
            union(vec![rev(&p, 64), cut(head, vec![slit]), ball(0.69 * k, 0.025 * k)])
        }
        4 => {
            let r = rb;
            let mut p = base(r);
            p.extend([(r * 0.3, 0.6 * k), (r * 0.7, 0.64 * k), (r * 0.7, 0.66 * k), (r * 0.35, 0.68 * k), (r * 0.7, 0.8 * k), (0.0, 0.8 * k)]);
            let mut parts = vec![rev(&p, 64), ball(0.84 * k, 0.045 * k)];
            for i in 0..8 {
                let a = TAU * i as f64 / 8.0;
                parts.push(moved(ball(0.0, 0.025 * k), DVec3::new(r * 0.68 * a.cos(), r * 0.68 * a.sin(), 0.8 * k)));
            }
            union(parts)
        }
        _ => {
            let r = rb;
            let mut p = base(r);
            p.extend([(r * 0.3, 0.66 * k), (r * 0.7, 0.7 * k), (r * 0.7, 0.72 * k), (r * 0.35, 0.74 * k), (r * 0.6, 0.86 * k), (0.0, 0.86 * k)]);
            let cw = 0.035 * k;
            union(vec![
                rev(&p, 64),
                cube(DVec3::new(-cw / 2.0, -cw / 2.0, 0.85 * k), DVec3::new(cw / 2.0, cw / 2.0, k)),
                cube(DVec3::new(-0.06 * k, -cw / 2.0, 0.91 * k), DVec3::new(0.06 * k, cw / 2.0, 0.91 * k + cw)),
            ])
        }
    }
}

fn checker(d: f64, king: bool) -> Mesh {
    let r = d / 2.0;
    let h = d * 0.22;
    let ridges = ((d * 1.2) as usize).max(24) as f64;
    let outline: Vec<DVec2> = (0..(ridges as usize * 6)).map(|i| {
        let a = TAU * i as f64 / (ridges * 6.0);
        DVec2::from_angle(a) * (r - 0.6 * ((ridges * a).cos() * 0.5 + 0.5))
    }).collect();
    let body = prism2d(outline, 0.0, h);
    // shallow ring on top, and a matching foot underneath so they stack
    let mut out = cut(body, vec![rev_loop(&[(r * 0.55, h - 0.6), (r * 0.65, h - 0.6), (r * 0.65, h + 1.0), (r * 0.55, h + 1.0)], 64)]);
    if king {
        let star: Vec<DVec2> = (0..10).map(|i| DVec2::from_angle(PI / 2.0 + PI * i as f64 / 5.0) * if i % 2 == 0 { r * 0.45 } else { r * 0.2 }).collect();
        out = union(vec![out, prism2d(star, h - 0.1, h + 1.2)]);
    }
    out
}

// ------------------------------------------------------------------ mechanism kit
//
// Every part uses the same pin: a round pin of the chosen diameter with a narrower tip for a
// Push cap. Holes are the pin plus the moving-parts gap all round, so anything turns on anything.

/// Thickness of a Link bar, and of a Crank wheel.
pub const LINK_T: f64 = 4.0;
pub const WHEEL_T: f64 = 6.0;
/// Height of a Push cap (and of the narrow tip it pushes onto).
pub const CAP_T: f64 = 3.0;
/// Slack along a pin, so a part isn't pinched between its seat and the cap.
pub const PIN_PLAY: f64 = 0.6;
/// How far a Crank wheel's pin is lifted, so a Link bar on it swings clear over the wheel's own cap.
pub const CRANK_BOSS: f64 = PIN_PLAY + CAP_T + 0.6;

fn tip_r(pin: f64) -> f64 {
    (pin / 2.0 - 0.9).max(1.0)
}

/// The throw a Crank wheel really has (kept clear of the middle hole and inside the rim).
pub fn crank_throw(dia: f64, throw: f64, pin: f64) -> f64 {
    let g = crate::parts::pip_gap();
    let boss = pin / 2.0 + 2.5;
    let lo = pin / 2.0 + g + boss + 0.8;
    let hi = (dia / 2.0 - boss - 0.5).max(lo);
    throw.clamp(lo, hi)
}

/// A pin standing on z0 that holds a part `hold` thick, with the tip for a cap on top.
fn kit_pin(x: f64, y: f64, pin: f64, z0: f64, hold: f64) -> Mesh {
    let top = z0 + hold + PIN_PLAY;
    union(vec![cyl_z(x, y, pin / 2.0, z0, top, 48), cyl_z(x, y, tip_r(pin), top - 0.01, top + CAP_T, 32)])
}

fn pivot_peg(pin: f64, hold: f64) -> Mesh {
    let foot = cyl_z(0.0, 0.0, pin / 2.0 + 3.0, 0.0, 2.0, 48);
    union(vec![foot, kit_pin(0.0, 0.0, pin, 1.99, hold)])
}

fn push_cap(pin: f64) -> Mesh {
    // a snug push fit on the tip: half the gap of a sliding fit
    let press = crate::settings::fit_gap().unwrap_or(0.2).clamp(0.05, 0.4) * 0.5;
    cut(cyl_z(0.0, 0.0, pin / 2.0 + 2.5, 0.0, CAP_T, 48), vec![cyl_z(0.0, 0.0, tip_r(pin) + press, -1.0, CAP_T + 1.0, 32)])
}

fn link_bar(spacing: f64, holes: usize, pin: f64) -> Mesh {
    let g = crate::parts::pip_gap();
    let n = holes.clamp(2, 5);
    let half_w = pin / 2.0 + g + 2.7;
    let len = spacing * (n - 1) as f64;
    let body = union(vec![
        cube(DVec3::new(0.0, -half_w, 0.0), DVec3::new(len, half_w, LINK_T)),
        cyl_z(0.0, 0.0, half_w, 0.0, LINK_T, 48),
        cyl_z(len, 0.0, half_w, 0.0, LINK_T, 48),
    ]);
    cut(body, (0..n).map(|k| cyl_z(spacing * k as f64, 0.0, pin / 2.0 + g, -1.0, LINK_T + 1.0, 48)).collect())
}

fn crank_wheel(dia: f64, throw: f64, pin: f64, groove: bool) -> Mesh {
    let g = crate::parts::pip_gap();
    let th = crank_throw(dia, throw, pin);
    let mut holes = vec![cyl_z(0.0, 0.0, pin / 2.0 + g, -1.0, WHEEL_T + 1.0, 48)];
    if groove {
        // a V round the rim for a rubber-band tyre; its 45° sides print without support
        let (r, mid, deep) = (dia / 2.0, WHEEL_T / 2.0, 1.4);
        let mut v = crate::shapes::revolve_loop(&[(r - deep, mid), (r + 1.0, mid - deep - 1.0), (r + 1.0, mid + deep + 1.0)], 96);
        v.weld(1e-9);
        crate::shapes::orient_outward(&mut v);
        holes.push(v);
    }
    let disc = cut(cyl_z(0.0, 0.0, dia / 2.0, 0.0, WHEEL_T, 96), holes);
    let boss = cyl_z(th, 0.0, pin / 2.0 + 2.5, WHEEL_T - 0.01, WHEEL_T + CRANK_BOSS, 48);
    union(vec![disc, boss, kit_pin(th, 0.0, pin, WHEEL_T + CRANK_BOSS - 0.01, LINK_T)])
}

fn gyroscope(d: f64, rings: usize) -> Mesh {
    let r0 = d / 2.0;
    let t = 3.2;
    let g = crate::parts::pip_gap();
    let n = rings.clamp(3, 6);
    let inner_most = r0 - (n - 1) as f64 * (t + g) - t;
    let hz = (inner_most * 0.6).min(r0 * 0.3).max(3.0);
    let band = |ro: f64, ri: f64| -> Mesh {
        let k = 12;
        let mut p = vec![];
        for i in 0..=k {
            let z = -hz + 2.0 * hz * i as f64 / k as f64;
            p.push(((ro * ro - z * z).sqrt(), z));
        }
        if ri <= 0.0 {
            let mut q = vec![(0.0, -hz)];
            q.extend(p);
            q.push((0.0, hz));
            return rev(&q, 96);
        }
        for i in (0..=k).rev() {
            let z = -hz + 2.0 * hz * i as f64 / k as f64;
            p.push(((ri * ri - z * z).sqrt(), z));
        }
        rev_loop(&p, 96)
    };
    let mut bodies: Vec<Mesh> = (0..n).map(|i| {
        let ro = r0 - i as f64 * (t + g);
        let ri = if i == n - 1 { 0.0 } else { ro - t };
        band(ro, ri)
    }).collect();
    // cone pins from each ring into the next, on alternating axes
    for i in 0..n - 1 {
        let ri = r0 - i as f64 * (t + g) - t; // inner surface of ring i
        let axis = if i % 2 == 0 { DVec3::X } else { DVec3::Y };
        let (pr, depth) = (1.5, 1.6);
        let mut pins = vec![];
        let mut sockets = vec![];
        for s in [-1.0, 1.0] {
            let dir = -axis * s; // pointing inwards
            let base = axis * s * (ri + 0.6);
            pins.push(cone(base, dir, 0.6 + g + depth, pr, 0.35));
            sockets.push(cone(axis * s * (ri - g + 0.6), dir, 0.6 + depth + g, pr + g, 0.35 + g));
        }
        bodies[i] = union(std::iter::once(bodies[i].clone()).chain(pins).collect());
        bodies[i + 1] = cut(bodies[i + 1].clone(), sockets);
    }
    moved(union(bodies), DVec3::new(0.0, 0.0, hz))
}

/// A spur gear, with a smaller one on its back if asked for, turning about the origin.
fn step_gear(v: &[f64]) -> Mesh {
    let (teeth, small, m, pin, t, step, arrow, col, turn) = (v[0], v[1], v[2], v[3], v[4], v[5], v[6] > 0.5, v[7] as u8, v[8]);
    let teeth_of = |n: f64, turn: f64| -> Vec<DVec2> {
        let r = DVec2::from_angle(turn.to_radians());
        crate::parts::gear_outline(n as u32, 20.0).into_iter().map(|p| r.rotate(p * m * (n + 2.0))).collect()
    };
    let root = |n: f64| m * (n / 2.0 - 1.25);
    let hub = pin / 2.0 + 2.5; // as wide as the cap that sits on it
    let mut solids = vec![prism2d(teeth_of(teeth, 0.0), 0.0, t)];
    let mut holes = vec![cyl_z(0.0, 0.0, pin / 2.0 + crate::parts::pip_gap(), -1.0, t + step + 2.0, 48)];
    if small >= 12.0 {
        // never wider than the gear it stands on, so it prints without support
        solids.push(prism2d(teeth_of(small.min(teeth - 3.0).max(8.0), turn), t - 0.01, t + step));
    }
    if arrow {
        // raised arrow on the top face, from beside the cap to just inside the teeth
        let (a, b) = (hub + 0.8, root(teeth) - 0.6);
        let len = b - a;
        if len > 1.5 {
            let head = len.min(12.0);
            let w = (head * 0.6).min(6.0);
            let mut pts = vec![DVec2::new(b, 0.0), DVec2::new(b - head, w)];
            if len > head + 1.0 {
                pts.extend([DVec2::new(b - head, w * 0.35), DVec2::new(a, w * 0.35), DVec2::new(a, -w * 0.35), DVec2::new(b - head, -w * 0.35)]);
            }
            pts.push(DVec2::new(b - head, -w));
            solids.push(coloured(prism2d(pts, t - 0.01, t + 0.8), col));
        }
    } else {
        // lighten a big plain gear with round windows between the hub and the rim
        let inner = if small >= 12.0 { m * (small.min(teeth - 3.0) / 2.0 + 1.0) } else { hub } + 2.0;
        let outer = root(teeth) - 3.5;
        let r = (outer - inner) / 2.0;
        if r > 3.0 {
            let mid = (outer + inner) / 2.0;
            // as many as fit with 4 mm spokes
            let n = (PI / ((r + 2.0) / mid).min(1.0).asin()).floor().clamp(3.0, 9.0);
            for k in 0..n as usize {
                let c = DVec2::from_angle(TAU * k as f64 / n) * mid;
                holes.push(cyl_z(c.x, c.y, r, -1.0, t + 1.0, 40));
            }
        }
    }
    cut(union(solids), holes)
}

/// Parts are placed by the middle of their outline, which isn't quite a gear's axle when the
/// number of teeth is odd: this is where that middle is, measured from the axle.
pub fn step_gear_middle(p: &[f64]) -> DVec2 {
    step_gear(&values("step_gear", p)).bounds().center().truncate()
}

// ---- clock hands: see clock.rs for how these go together

pub const CLOCK_HAND_T: f64 = 3.0;
pub const FACE_T: f64 = 3.0;
/// How far the middle pin goes up into the minute gear.
pub const CLOCK_SEAT: f64 = 6.0;
/// Hour gear: height of the wide part that stops just under the face, then of the seat for the hand.
pub const CLOCK_HUB: f64 = 10.3;
pub const CLOCK_HOUR: f64 = 15.5;
/// Minute gear: height of the seat for the hand, 1 mm above the hour hand.
pub const CLOCK_MINUTE: f64 = 7.0 + CLOCK_HOUR + CLOCK_HAND_T + 1.0;
const MINUTE_ROD: f64 = 8.0;
const HOUR_SLEEVE: f64 = 14.0;

/// Where the posts that hold the face stand: this far across and this far up from the middle.
pub fn clock_post(size: f64) -> f64 {
    size / 150.0 * 62.0 / 2f64.sqrt()
}

/// What to cut off a round rod to give it two flat sides, left and right, for a hand to push
/// onto. (`loose` makes the same shape a little bigger, for the hole in the hand.)
fn key_flats(d: f64, z0: f64, z1: f64, loose: f64) -> Vec<Mesh> {
    let flat = d / 2.0 - 0.9 + loose;
    vec![cube(DVec3::new(flat, -d, z0), DVec3::new(2.0 * d, d, z1)), cube(DVec3::new(-2.0 * d, -d, z0), DVec3::new(-flat, d, z1))]
}

fn clock_teeth(teeth: u32, m: f64, turn: f64) -> Mesh {
    let r = DVec2::from_angle(turn.to_radians());
    prism2d(crate::parts::gear_outline(teeth, 20.0).into_iter().map(|p| r.rotate(p * m * (teeth + 2) as f64)).collect(), 0.0, 6.0)
}

fn clock_minute_gear(m: f64) -> Mesh {
    let pin = 5.0;
    let top = CLOCK_MINUTE + CLOCK_HAND_T + 0.2;
    let hole = pin / 2.0 + crate::parts::pip_gap();
    let solids = vec![
        clock_teeth(20, m, 0.0),
        cyl_z(0.0, 0.0, 5.5, 5.99, 6.7, 48), // the hour gear rests on this
        cut(cyl_z(0.0, 0.0, MINUTE_ROD / 2.0, 5.99, top, 48), key_flats(MINUTE_ROD, CLOCK_MINUTE, top + 1.0, 0.0)),
        cyl_z(0.0, 0.0, tip_r(pin), top - 0.01, top + CAP_T, 32),
    ];
    // the hole for the middle pin ends in a cone, so it prints without support
    let deep = CLOCK_SEAT + 0.5;
    cut(union(solids), vec![rev(&[(0.0, -1.0), (hole, -1.0), (hole, deep), (0.0, deep + hole)], 48)])
}

fn clock_hour_gear(m: f64) -> Mesh {
    let solids = vec![
        clock_teeth(64, m, 180.0 / 64.0),
        cyl_z(0.0, 0.0, 9.5, 5.99, CLOCK_HUB, 64),
        cut(cyl_z(0.0, 0.0, HOUR_SLEEVE / 2.0, CLOCK_HUB - 0.01, CLOCK_HOUR + CLOCK_HAND_T, 64), key_flats(HOUR_SLEEVE, CLOCK_HOUR, CLOCK_HOUR + CLOCK_HAND_T + 1.0, 0.0)),
    ];
    let mut holes = vec![cyl_z(0.0, 0.0, MINUTE_ROD / 2.0 + crate::parts::pip_gap(), -1.0, CLOCK_HOUR + 10.0, 48)];
    for i in 0..6 {
        let c = DVec2::from_angle(TAU * i as f64 / 6.0) * (19.0 * m);
        holes.push(cyl_z(c.x, c.y, 6.5 * m, -1.0, 7.0, 40));
    }
    cut(union(solids), holes)
}

fn clock_hand(minute: bool, len: f64) -> Mesh {
    let press = crate::settings::fit_gap().unwrap_or(0.2).clamp(0.05, 0.4) * 0.5;
    let (rod, hub, w) = if minute { (MINUTE_ROD, 7.5, 3.0) } else { (HOUR_SLEEVE, 10.5, 4.5) };
    let t = CLOCK_HAND_T;
    let mut solids = vec![
        cyl_z(0.0, 0.0, hub, 0.0, t, 64),
        // widest two thirds of the way along, then in to a blunt tip
        prism2d(poly(&[(-w * 0.7, 0.0), (w * 0.7, 0.0), (w, len * 0.65), (0.8, len), (-0.8, len), (-w, len * 0.65)]), 0.0, t),
    ];
    if minute {
        // a round tail, to push it round by
        solids.push(prism2d(rect2d(-w * 0.7, -14.0, w * 0.7, 0.0), 0.0, t));
        solids.push(cyl_z(0.0, -14.0, 4.0, 0.0, t, 40));
    }
    cut(union(solids), vec![cut(cyl_z(0.0, 0.0, rod / 2.0 + press, -1.0, t + 1.0, if minute { 48 } else { 64 }), key_flats(rod, -2.0, t + 2.0, press))])
}

/// Where the middle of a hand's outline is, measured from the hole it turns on.
pub fn clock_hand_middle(p: &[f64]) -> DVec2 {
    let v = values("clock_hand", p);
    clock_hand(v[0] > 0.5, v[1]).bounds().center().truncate()
}

fn clock_face(size: f64, open: bool, col: u8) -> Mesh {
    let k = size / 150.0;
    let r = size / 2.0;
    let t = FACE_T;
    let mut holes = vec![cyl_z(0.0, 0.0, HOUR_SLEEVE / 2.0 + 0.5, -1.0, t + 1.0, 64)];
    let post = clock_post(size);
    for (x, y) in [(post, post), (-post, post), (-post, -post), (post, -post)] {
        holes.push(cyl_z(x, y, 2.5 + crate::parts::pip_gap(), -1.0, t + 1.0, 40));
    }
    if open {
        // four windows, leaving an X that runs out to the posts
        let ring = cut(cyl_z(0.0, 0.0, 47.0 * k, -1.0, t + 1.0, 120), vec![cyl_z(0.0, 0.0, 15.0, -2.0, t + 2.0, 64)]);
        let arms = [45.0f64, 135.0].map(|a| {
            let q = DVec2::from_angle(a.to_radians());
            prism2d(rect2d(-r, -5.0, r, 5.0).into_iter().map(|p| q.rotate(p)).collect(), -2.0, t + 2.0)
        });
        holes.push(cut(ring, arms.to_vec()));
    }
    let mut solids = vec![cut(cyl_z(0.0, 0.0, r, 0.0, t, 180), holes)];
    for i in 0..60 {
        let hour = i % 5 == 0;
        let q = DVec2::from_angle(PI / 2.0 - TAU * i as f64 / 60.0);
        let (w, a) = if hour { (1.0, r - 6.0 * k) } else { (0.5, r - 4.5 * k) };
        solids.push(coloured(prism2d(rect2d(a, -w, r - 2.0 * k, w).into_iter().map(|p| q.rotate(p)).collect(), t - 0.01, t + 0.8), col));
        if hour {
            let n = if i == 0 { 12 } else { i / 5 };
            let at = q * (r - 17.0 * k);
            solids.push(coloured(moved(text_solid(&n.to_string(), 12.0 * k, 0.0, t - 0.01, t + 0.8), at.extend(0.0)), col));
        }
    }
    union(solids)
}

// ---- tick-tock tester: see ticker.rs for how these go together

const TICK_R: f64 = 46.0;
/// How far above the ticking wheel's pin the anchor rocks: lines from there just graze the wheel.
pub const TICK_ANCHOR_Y: f64 = TICK_R * std::f64::consts::SQRT_2;
/// From the point the pendulum rocks on to the middle of its weight.
pub const TICK_LENGTH: f64 = 250.0;
// heights above the wall
const TICK_PLATE: f64 = 5.0;
pub const TICK_WHEEL_Z: f64 = TICK_PLATE - 0.01 + 2.0 + 0.3;
const TICK_WHEEL_H: f64 = 16.0;
pub const TICK_WHEEL_CAP_Z: f64 = TICK_WHEEL_Z - 0.31 + TICK_WHEEL_H + PIN_PLAY;
pub const TICK_ANCHOR_Z: f64 = 6.5;
pub const TICK_ROD_Z: f64 = 28.0;
const TICK_ROD_T: f64 = 5.0;
const TICK_BOB_H: f64 = 12.0;
pub const TICK_COVER_Z: f64 = TICK_ROD_Z + TICK_BOB_H;
pub const TICK_BOB_CAP_Z: f64 = TICK_COVER_Z + 2.0;
pub const TICK_POST_CAP_Z: f64 = TICK_ROD_Z + TICK_ROD_T + PIN_PLAY;
/// The cap's pin is this far below the point the pendulum rocks on.
pub const TICK_TIP_Y: f64 = -2.8;
const TICK_BOSS: f64 = 17.0;

/// One tooth of the ticking wheel, pointing up (+Y) with the wheel turning clockwise. Only its
/// tip ever touches: both sides lean back from it. `fat` = how much too big it came out.
pub fn tick_tooth(fat: f64) -> [DVec2; 4] {
    let (r, root) = (TICK_R + fat * 0.5, TICK_R - 9.0);
    [DVec2::new(-1.2 + fat, root), DVec2::new(0.5 + fat, r), DVec2::new(-0.5 - fat, r), DVec2::new(-3.4 - fat, root)]
}

/// The two working ends of the anchor (left, right), about the point it rocks on. Each is a
/// slice of a ring round that point, 2.8 mm thick, with a slanted end: the round face stops a
/// tooth for 1 degree or more of swing, then the tooth pushes the slant aside for 4 degrees.
pub fn tick_pallets(fat: f64) -> [Vec<DVec2>; 2] {
    let (ro, ri) = (TICK_R + 1.4 + fat, TICK_R - 1.4 - fat);
    let more = (fat / TICK_R).to_degrees();
    let at = |r: f64, a: f64| DVec2::from_angle(a.to_radians()) * r;
    let (shallow, deep) = (225.0 - 2.0 + 1.0 + more, 225.0 + 2.0 + 1.0 + more);
    let steps = |r: f64, a: f64, b: f64| (0..=12).map(move |i| at(r, a + (b - a) * i as f64 / 12.0));
    let left: Vec<DVec2> = steps(ro, 212.0, shallow).chain(steps(ri, deep, 212.0)).collect();
    // the right end is stopped on its inside face, so there the slant goes the other way
    let right: Vec<DVec2> = steps(ro, 540.0 - deep, 328.0).chain(steps(ri, 328.0, 540.0 - shallow)).collect();
    [left, right]
}

fn tick_wheel() -> Mesh {
    let n = 22;
    let mut pts = vec![];
    for k in 0..n {
        let q = DVec2::from_angle(TAU * k as f64 / n as f64);
        pts.extend(tick_tooth(0.0).map(|p| q.rotate(p)));
    }
    let drum = 10.0;
    let solids = vec![
        prism2d(pts, 0.0, 5.0),
        // drum for the thread, with a rim that slopes out so it prints without support
        rev(&[(0.0, 4.99), (drum, 4.99), (drum, 11.0), (drum + 4.0, 15.0), (drum + 4.0, TICK_WHEEL_H), (0.0, TICK_WHEEL_H)], 64),
    ];
    let mut holes = vec![cyl_z(0.0, 0.0, 2.5 + crate::parts::pip_gap(), -1.0, TICK_WHEEL_H + 1.0, 48), cyl_z(0.0, drum + 1.9, 1.0, 8.0, TICK_WHEEL_H + 1.0, 20)];
    for i in 0..5 {
        let c = DVec2::from_angle(TAU * i as f64 / 5.0) * 23.5;
        holes.push(cyl_z(c.x, c.y, 8.5, -1.0, 6.0, 48));
    }
    cut(union(solids), holes)
}

/// The hole the anchor and pendulum hang by: round, but with a knife edge pointing down into
/// the middle that sits in the notch of the post.
fn knife_hole(z0: f64, z1: f64) -> Mesh {
    let mut pts = arc(0.0, 0.0, 5.0 + crate::parts::pip_gap() + 0.1, (120.0f64).to_radians(), (420.0f64).to_radians(), 60);
    pts.push(DVec2::new(0.0, 0.1));
    prism2d(pts, z0, z1)
}

fn tick_anchor() -> Mesh {
    let t = 7.0;
    let boss = TICK_ROD_Z - TICK_ANCHOR_Z;
    let top = boss + TICK_ROD_T;
    let mut solids = vec![cut(cyl_z(0.0, 0.0, TICK_BOSS / 2.0, 0.0, top, 64), key_flats(TICK_BOSS, boss, top + 1.0, 0.0))];
    let at = |r: f64, a: f64| DVec2::from_angle(a.to_radians()) * r;
    for (end, side) in tick_pallets(0.0).into_iter().zip([1.0, -1.0]) {
        solids.push(prism2d(end, 0.0, t));
        // a thick arm out to it, staying clear of the wheel
        let a = |deg: f64| if side > 0.0 { deg } else { 540.0 - deg };
        let mut arm = vec![at(4.0, a(130.0)), at(47.4, a(203.0)), at(47.4, a(208.0)), at(47.4, a(213.0)), at(47.2, a(217.0)), at(41.0, a(217.0)), at(38.0, a(211.0)), at(8.0, a(260.0))];
        if side < 0.0 {
            arm.reverse();
        }
        solids.push(prism2d(arm, 0.0, t));
    }
    cut(union(solids), vec![knife_hole(-1.0, top + 1.0)])
}

fn tick_pendulum() -> Mesh {
    let press = crate::settings::fit_gap().unwrap_or(0.2).clamp(0.05, 0.4) * 0.5;
    let t = TICK_ROD_T;
    let y = -TICK_LENGTH;
    let hole = cut(cyl_z(0.0, 0.0, TICK_BOSS / 2.0 + press, -1.0, t + 1.0, 64), key_flats(TICK_BOSS, -2.0, t + 2.0, press));
    let rod = cut(union(vec![cyl_z(0.0, 0.0, 13.0, 0.0, t, 64), cube(DVec3::new(-4.5, y, 0.0), DVec3::new(4.5, 0.0, t))]), vec![hole]);
    let pockets = (0..3).map(|i| {
        let c = DVec2::from_angle(PI / 2.0 + TAU * i as f64 / 3.0) * 17.0;
        cyl_z(c.x, y + c.y, 13.0, 1.6, TICK_BOB_H + 1.0, 64)
    }).collect();
    let bob = cyl_z(0.0, y, 32.5, 0.0, TICK_BOB_H, 96);
    // room for the cover, then the tip for its cap
    union(vec![cut(union(vec![rod, bob]), pockets), cyl_z(0.0, y, 1.6, TICK_BOB_H - 0.01, TICK_BOB_H + 2.0 + CAP_T, 32)])
}

fn tick_cover() -> Mesh {
    cut(cyl_z(0.0, 0.0, 32.5, 0.0, 2.0, 96), vec![cyl_z(0.0, 0.0, 1.6 + 0.3, -1.0, 3.0, 32)])
}

fn weight_cup() -> Mesh {
    let (w, d, h) = (30.0, 18.0, 56.0); // two stacks of eight quarters
    let body = cube(DVec3::new(-w / 2.0, -d / 2.0, 0.0), DVec3::new(w / 2.0, d / 2.0, h));
    let inside = cube(DVec3::new(-w / 2.0 + 1.8, -d / 2.0 + 1.8, 1.8), DVec3::new(w / 2.0 - 1.8, d / 2.0 - 1.8, h + 1.0));
    // diamond holes for the thread, so their tops print without support
    cut(body, vec![inside, yz_extrude(vec![poly(&[(0.0, h - 6.5), (1.2, h - 4.5), (0.0, h - 2.5), (-1.2, h - 4.5)])], 2.0 * w)])
}

fn tick_back() -> Mesh {
    let (y0, y1) = (-64.0, 93.0);
    let t = TICK_PLATE;
    let plate = moved(rrect(44.0, y1 - y0, t, 8.0), DVec3::new(0.0, (y0 + y1) / 2.0, 0.0));
    let y = TICK_ANCHOR_Y;
    let top = TICK_POST_CAP_Z;
    // the post: round, with a wide notch down from the top to the point the knife edge rocks on
    let mut post = arc(0.0, y, 5.0, (140.0f64).to_radians(), (400.0f64).to_radians(), 52);
    post.push(DVec2::new(0.0, y));
    let slot = 7.0;
    let holes = vec![
        countersink(0.0, 85.0, t, 2.2),
        // the bottom screw goes in a slot, so the plate can be tilted first
        cube(DVec3::new(-slot, -57.0 - 2.2, -1.0), DVec3::new(slot, -57.0 + 2.2, t + 1.0)),
        cyl_z(-slot, -57.0, 2.2, -1.0, t + 1.0, 24),
        cyl_z(slot, -57.0, 2.2, -1.0, t + 1.0, 24),
    ];
    union(vec![
        cut(plate, holes),
        moved(pivot_peg(5.0, TICK_WHEEL_H), DVec3::new(0.0, 0.0, t - 0.01)),
        cyl_z(0.0, y, 8.0, t - 0.01, TICK_ANCHOR_Z - 0.4, 48),
        prism2d(post, t - 0.01, top),
        cyl_z(0.0, y + TICK_TIP_Y, tip_r(5.0), top - 0.01, top + CAP_T, 32),
    ])
}

// ------------------------------------------------------------------ signs

fn name_plate(w: f64, h: f64, col: u8, holes: bool, text: &str) -> Mesh {
    let t = 3.0;
    let plate = rrect(w, h, t, 5.0);
    let border = cut(rrect(w, h, t + 1.2, 5.0), vec![moved(rrect(w - 5.0, h - 5.0, t + 3.0, 3.5), DVec3::new(0.0, 0.0, -1.0))]);
    let room = if holes { w - 34.0 } else { w - 14.0 };
    let txt = text_solid(text, (h * 0.45).min(28.0), room, t - 0.2, t + 1.2);
    let mut body = plate;
    if holes {
        body = cut(body, vec![countersink(-w / 2.0 + 9.0, 0.0, t, 2.0), countersink(w / 2.0 - 9.0, 0.0, t, 2.0)]);
    }
    let mut parts = vec![body, coloured(border, col)];
    if !txt.tris.is_empty() {
        parts.push(coloured(txt, col));
    }
    union(parts)
}

fn bin_label(w: f64, wall: f64, col: u8, text: &str) -> Mesh {
    let (ft, lh) = (1.6, 12.0);
    let parts = vec![
        cube(DVec3::new(-w / 2.0, 0.0, 0.0), DVec3::new(w / 2.0, ft, lh)),
        cube(DVec3::new(-w / 2.0, 0.0, lh), DVec3::new(w / 2.0, ft + wall + 1.6, lh + 1.6)),
        cube(DVec3::new(-w / 2.0, ft + wall, lh * 0.5), DVec3::new(w / 2.0, ft + wall + 1.6, lh + 1.6)),
    ];
    let outl = text_outlines(text, 6.0, w - 4.0);
    let body = union(parts);
    if outl.is_empty() {
        return body;
    }
    let shifted: Vec<Vec<DVec2>> = outl.into_iter().map(|c| c.into_iter().map(|p| p + DVec2::new(0.0, lh / 2.0)).collect()).collect();
    let mut t = extrude(&nest_contours(shifted), -0.8, 0.2);
    for v in &mut t.verts {
        *v = DVec3::new(v.x, v.z, v.y);
    }
    let t = solid(t);
    union(vec![body, coloured(t, col)])
}

/// Dots (1–6) for a Braille cell.
fn braille_cell(c: char) -> Option<&'static [u8]> {
    Some(match c {
        'a' | '1' => &[1],
        'b' | '2' => &[1, 2],
        'c' | '3' => &[1, 4],
        'd' | '4' => &[1, 4, 5],
        'e' | '5' => &[1, 5],
        'f' | '6' => &[1, 2, 4],
        'g' | '7' => &[1, 2, 4, 5],
        'h' | '8' => &[1, 2, 5],
        'i' | '9' => &[2, 4],
        'j' | '0' => &[2, 4, 5],
        'k' => &[1, 3],
        'l' => &[1, 2, 3],
        'm' => &[1, 3, 4],
        'n' => &[1, 3, 4, 5],
        'o' => &[1, 3, 5],
        'p' => &[1, 2, 3, 4],
        'q' => &[1, 2, 3, 4, 5],
        'r' => &[1, 2, 3, 5],
        's' => &[2, 3, 4],
        't' => &[2, 3, 4, 5],
        'u' => &[1, 3, 6],
        'v' => &[1, 2, 3, 6],
        'w' => &[2, 4, 5, 6],
        'x' => &[1, 3, 4, 6],
        'y' => &[1, 3, 4, 5, 6],
        'z' => &[1, 3, 5, 6],
        '.' => &[2, 5, 6],
        ',' => &[2],
        '#' => &[3, 4, 5, 6],
        ' ' => &[],
        _ => return None,
    })
}

/// Text as Braille cells, with the number sign before each run of digits.
pub fn braille_cells(text: &str) -> Vec<&'static [u8]> {
    let mut out = vec![];
    let mut in_num = false;
    for c in text.to_lowercase().chars() {
        if c.is_ascii_digit() {
            if !in_num {
                out.push(braille_cell('#').unwrap());
                in_num = true;
            }
        } else {
            in_num = false;
        }
        if let Some(d) = braille_cell(c) {
            out.push(d);
        }
    }
    out
}

fn braille(text: &str, col: u8) -> Mesh {
    let cells = braille_cells(if text.trim().is_empty() { "braille" } else { text });
    let (dot_d, dot_h, dx, cell) = (1.5, 0.6, 2.5, 6.2);
    let w = cells.len() as f64 * cell + 8.0;
    let h = 14.0;
    let t = 1.6;
    let plate = rrect(w, h, t, 2.5);
    let rr = dot_d / 2.0;
    // spherical cap profile: radius rr at the base, dot_h tall
    let sr = (rr * rr + dot_h * dot_h) / (2.0 * dot_h);
    let mut prof = vec![(0.0, 0.0)];
    for k in 0..=8 {
        let z = dot_h * k as f64 / 8.0;
        let rz = (sr * sr - (z + sr - dot_h).powi(2)).max(0.0).sqrt();
        prof.push((rz.min(rr), z));
    }
    prof.push((0.0, dot_h));
    let dome = rev(&prof, 20);
    let mut dots = vec![];
    for (i, c) in cells.iter().enumerate() {
        let x0 = -w / 2.0 + 4.0 + i as f64 * cell + (cell - dx) / 2.0;
        for &d in c.iter() {
            let col_i = if d <= 3 { 0.0 } else { 1.0 };
            let row = ((d - 1) % 3) as f64;
            dots.push(moved(dome.clone(), DVec3::new(x0 + col_i * dx, dx - row * dx, t - 0.05)));
        }
    }
    if dots.is_empty() {
        return plate;
    }
    union(vec![plate, coloured(union(dots), col)])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_extra_is_closed() {
        for e in EXTRAS {
            let m = build(e.key, &[], e.text.unwrap_or("")).unwrap_or_else(|| panic!("{} built nothing", e.key));
            let mut ed = std::collections::HashMap::new();
            for t in &m.tris {
                for i in 0..3 {
                    *ed.entry((t[i], t[(i + 1) % 3])).or_insert(0) += 1;
                }
            }
            let bad = ed.iter().filter(|(k, n)| !(**n == 1 && ed.get(&(k.1, k.0)) == Some(&1))).count();
            let b = m.bounds();
            eprintln!("EXTRA {}: tris {} bad {} size {:.1?} vol {:.0}", e.key, m.tris.len(), bad, b.size(), m.volume());
            assert_eq!(bad, 0, "{} not closed", e.key);
            assert!(m.volume() > 0.0, "{}", e.key);
            assert!(b.size().x <= 330.0 && b.size().y <= 320.0, "{} too big", e.key);
        }
    }

    #[test]
    fn every_option_is_closed() {
        for e in EXTRAS {
            for (pi, prm) in e.params.iter().enumerate() {
                if let Kind::Choice(opts) = prm.kind {
                    for o in 0..opts.len() {
                        let mut p: Vec<f64> = e.params.iter().map(|q| q.def).collect();
                        p[pi] = o as f64;
                        let m = build(e.key, &p, e.text.unwrap_or("")).unwrap();
                        let mut ed = std::collections::HashMap::new();
                        for t in &m.tris {
                            for i in 0..3 {
                                *ed.entry((t[i], t[(i + 1) % 3])).or_insert(0) += 1;
                            }
                        }
                        let bad = ed.iter().filter(|(k, n)| !(**n == 1 && ed.get(&(k.1, k.0)) == Some(&1))).count();
                        eprintln!("OPTION {} {}: tris {} bad {} size {:.1?}", e.key, opts[o], m.tris.len(), bad, m.bounds().size());
                        assert_eq!(bad, 0, "{} {}", e.key, opts[o]);
                        assert!(m.volume() > 0.0);
                    }
                }
            }
        }
    }

    #[test]
    fn braille_numbers() {
        let c = braille_cells("a1");
        assert_eq!(c.len(), 3);
        assert_eq!(c[1], &[3, 4, 5, 6]);
        assert_eq!(c[2], &[1]);
    }
}

#[cfg(test)]
mod holiday_tests {
    #[test]
    fn round_ornament_splits_into_two_low_halves() {
        for shape in 0..4 {
            for bands in [0.0, 2.0] {
                let m = super::build("ornament_3d", &[shape as f64, 0.0, 70.0, bands], "").unwrap();
                let b = m.bounds();
                assert!(b.size().z < 40.0, "shape {shape} bands {bands}: halves are {} tall", b.size().z);
                assert!(crate::tools::is_closed(&m), "shape {shape} not closed");
            }
        }
        let s = super::build("star_3d", &[], "").unwrap();
        assert!(s.bounds().size().z < 9.0, "{:?}", s.bounds());
    }
}
