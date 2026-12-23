//! Starter templates: ready-laid-out designs to begin from.

use crate::scene::{Document, Kind, Object};
use crate::shapes::Shape;
use glam::DVec3;

pub const TEMPLATES: [(&str, &str); 13] = [
    ("Holiday ornaments ×6", "Six flat ornaments with names, two colours each"),
    ("Gridfinity drawer", "A 3×2 baseplate and bins to fill it"),
    ("Home-lab rack starter", "10-inch keystone and vented panels, plus labels"),
    ("Chess set", "All 32 pieces: white on plate 1, black on plate 2"),
    ("Desk set", "Tablet stand, headphone hanger, coasters and cable clips"),
    ("Crank and rod (to try)", "Plate 1: a wheel, a rod and their caps put together, to watch with Try it. Plate 2: the same parts laid flat to print"),
    ("Crank and lever (to try)", "A wheel that rocks a lever through a rod: the start of a walking leg or a flapping wing. Plate 1 is put together for Try it; plate 2 is laid flat to print"),
    ("Push toy: four legs (to try)", "A toy that stands on four wheels. Push it along and each wheel swings a leg. It prints as two flat halves that glue back to back. Plate 1 to try, plate 2 to print"),
    ("Push toy: legs and wings (to try)", "The same toy with the back wheels flapping a wing on each side instead of a back leg. Plate 1 to try, plate 2 to print"),
    ("Push toy: winged unicorn (to try)", "A unicorn on wheels, with a horn, a mane, a tail, front legs that trot and feathered wings that flap as you push it. It prints as two flat halves that glue back to back. Plate 1 to try, plate 2 to print"),
    ("Step-down gears (to try)", "Twist the first gear 12 times and the arrow on the last one goes round once, like the hands of a clock. Plate 1 is put together for Try it; plate 2 is laid flat to print"),
    ("Clock hands (to try)", "Push the minute hand round and the hour hand follows, 12 to 1, with the gears showing through the face. Plate 1 is put together for Try it; plate 2 is laid flat to print"),
    ("Tick-tock tester (to print and try)", "The part of a clock that ticks: a pendulum lets a wheel go one tooth at a time, driven by a weight on a thread. Hangs on a wall. Plate 1 is put together; plate 2 is laid flat to print"),
];

fn extra(key: &str, p: Vec<f64>, text: &str) -> Shape {
    Shape::Extra { key: key.into(), p, text: text.into() }
}

/// Lays parts out left to right in rows on the plate.
struct Layout {
    x: f64,
    y: f64,
    row: f64,
}

impl Layout {
    fn new() -> Self {
        Layout { x: -155.0, y: -150.0, row: 0.0 }
    }
    fn place(&mut self, doc: &mut Document, name: &str, shape: Shape, color: u8) -> u64 {
        let size = shape.natural_size().unwrap_or(DVec3::splat(20.0));
        if self.x + size.x > 158.0 && self.x > -155.0 {
            self.x = -155.0;
            self.y += self.row + 8.0;
            self.row = 0.0;
        }
        let id = doc.alloc_id();
        let mut o = Object::new(id, name, Kind::Shape(shape), size);
        o.pos = DVec3::new(self.x + size.x / 2.0, self.y + size.y / 2.0, 0.0);
        o.color = color;
        self.x += size.x + 8.0;
        self.row = self.row.max(size.y);
        doc.objects.push(o);
        id
    }
}

/// Put a part at an exact spot (`pos` is the middle of its footprint, at its underside).
fn put_at(doc: &mut Document, name: &str, shape: Shape, size: Option<DVec3>, pos: DVec3, color: u8) -> u64 {
    let size = size.or(shape.natural_size()).unwrap_or(DVec3::splat(20.0));
    let id = doc.alloc_id();
    let mut o = Object::new(id, name, Kind::Shape(shape), size);
    o.pos = pos;
    o.color = color;
    doc.objects.push(o);
    id
}

/// Filament numbers in the default palette.
const WHITE: u8 = 0;
const BLACK: u8 = 1;
const RED: u8 = 2;
const BLUE: u8 = 3;
const YELLOW: u8 = 4;
const GREEN: u8 = 5;

pub fn build(i: usize) -> Document {
    let mut doc = Document::default();
    let mut l = Layout::new();
    match i {
        0 => {
            let names = ["Joy", "Peace", "Noel", "Hope", "Love", "Merry"];
            for (k, n) in names.iter().enumerate() {
                let (body, text) = [(RED, WHITE), (GREEN, YELLOW), (WHITE, RED), (BLUE, WHITE), (RED, YELLOW), (GREEN, WHITE)][k];
                l.place(&mut doc, &format!("Ornament – {n}"), extra("ornament", vec![(k % 4) as f64, 65.0, text as f64], n), body);
            }
        }
        1 => {
            l.place(&mut doc, "Baseplate 3×2", Shape::GridPlate { gx: 3, gy: 2 }, BLACK);
            for (gx, gy, dx, c) in [(1, 1, 1, BLUE), (1, 1, 2, BLUE), (2, 1, 3, YELLOW), (1, 2, 1, RED), (1, 1, 1, GREEN)] {
                l.place(&mut doc, &format!("Bin {gx}×{gy}"), Shape::GridBin { gx, gy, hu: 3, div_x: dx, div_y: 1, magnets: false, lip: true }, c);
            }
        }
        2 => {
            l.place(&mut doc, "Patch panel 1U", extra("rack_panel", vec![1.0, 1.0, 8.0], ""), BLACK);
            l.place(&mut doc, "Vented panel 1U", extra("rack_panel", vec![1.0, 2.0, 1.0], ""), BLACK);
            l.place(&mut doc, "Blank panel 2U", extra("rack_panel", vec![2.0, 0.0, 1.0], ""), BLACK);
            for t in ["PATCH", "SWITCH", "ROUTER", "NAS"] {
                l.place(&mut doc, &format!("Label {t}"), extra("bin_label", vec![38.0, 1.2, WHITE as f64], t), BLUE);
            }
        }
        3 => {
            let set = [(0usize, 8usize), (1, 2), (2, 2), (3, 2), (4, 1), (5, 1)];
            let names = ["Pawn", "Rook", "Knight", "Bishop", "Queen", "King"];
            for (plate, colour) in [(0usize, WHITE), (1, BLACK)] {
                if plate == 1 {
                    doc.add_plate();
                    doc.switch_plate(1);
                    l = Layout::new();
                }
                for (piece, n) in set {
                    for _ in 0..n {
                        l.place(&mut doc, names[piece], extra("chess", vec![piece as f64, 70.0], ""), colour);
                    }
                }
            }
            doc.switch_plate(0);
        }
        5 => {
            // put together the way it works, not the way it prints: a wheel turning on a peg,
            // with a rod on its crank pin, each kept on by a cap
            use crate::extras::{crank_throw, CRANK_BOSS, LINK_T, PIN_PLAY, WHEEL_T};
            let (pin, dia, spacing) = (5.0, 40.0, 40.0);
            let throw = crank_throw(dia, 12.0, pin);
            let put = |doc: &mut Document, name: &str, shape: Shape, size: Option<DVec3>, pos: DVec3, color: u8| -> u64 {
                let size = size.or(shape.natural_size()).unwrap_or(DVec3::splat(20.0));
                let id = doc.alloc_id();
                let mut o = Object::new(id, name, Kind::Shape(shape), size);
                o.pos = pos;
                o.color = color;
                doc.objects.push(o);
                id
            };
            let cx = -25.0;
            let base = put(&mut doc, "Base", Shape::Box { radius: 0.0, steps: 1 }, Some(DVec3::new(110.0, 56.0, 4.0)), DVec3::ZERO, BLACK);
            let peg = put(&mut doc, "Pivot peg", extra("pivot_peg", vec![pin, WHEEL_T], ""), None, DVec3::new(cx, 0.0, 3.99), BLACK);
            let mut cache = crate::scene::MeshCache::default();
            if let Some(g) = doc.group(&[base, peg], &mut cache) {
                if let Some(o) = doc.find_mut(g) {
                    o.name = "Base with peg".into();
                }
            }
            let wheel_z = 3.99 + 2.0 + 0.3;
            put(&mut doc, "Crank wheel", extra("crank_wheel", vec![dia, throw, pin], ""), None, DVec3::new(cx, 0.0, wheel_z), RED);
            put(&mut doc, "Push cap", extra("push_cap", vec![pin], ""), None, DVec3::new(cx, 0.0, 3.99 + 1.99 + WHEEL_T + PIN_PLAY), WHITE);
            let rod_z = wheel_z + WHEEL_T + CRANK_BOSS;
            put(&mut doc, "Link bar", extra("link_bar", vec![spacing, 2.0, pin], ""), None, DVec3::new(cx + throw + spacing / 2.0, 0.0, rod_z + 0.3), YELLOW);
            put(&mut doc, "Push cap", extra("push_cap", vec![pin], ""), None, DVec3::new(cx + throw, 0.0, rod_z - 0.01 + LINK_T + PIN_PLAY), WHITE);
            // plate 2: the same parts, each flat on the plate, ready to print
            doc.add_plate();
            doc.switch_plate(1);
            l = Layout::new();
            let base = l.place(&mut doc, "Base", Shape::Box { radius: 0.0, steps: 1 }, BLACK);
            if let Some(o) = doc.find_mut(base) {
                o.size = DVec3::new(110.0, 56.0, 4.0);
                o.pos = DVec3::new(-155.0 + 55.0, -150.0 + 28.0, 0.0);
            }
            let peg = put(&mut doc, "Pivot peg", extra("pivot_peg", vec![pin, WHEEL_T], ""), None, DVec3::new(-155.0 + 55.0 + cx, -150.0 + 28.0, 3.99), BLACK);
            if let Some(g) = doc.group(&[base, peg], &mut cache) {
                if let Some(o) = doc.find_mut(g) {
                    o.name = "Base with peg".into();
                }
            }
            l.x = -155.0 + 110.0 + 8.0;
            l.row = 56.0;
            l.place(&mut doc, "Crank wheel", extra("crank_wheel", vec![dia, throw, pin], ""), RED);
            l.place(&mut doc, "Link bar", extra("link_bar", vec![spacing, 2.0, pin], ""), YELLOW);
            for _ in 0..2 {
                l.place(&mut doc, "Push cap", extra("push_cap", vec![pin], ""), WHITE);
            }
            doc.switch_plate(0);
        }
        6 => {
            // a four-bar linkage from the kit: the wheel's crank pin pushes a rod, and the rod
            // rocks a lever that is pinned to a post on the same base
            use crate::extras::{crank_throw, CRANK_BOSS, LINK_T, PIN_PLAY, WHEEL_T};
            let (pin, dia, rod, lever) = (5.0, 40.0, 40.0, 40.0);
            let throw = crank_throw(dia, 12.0, pin);
            let z = |h: f64| DVec3::new(0.0, 0.0, h);
            let o1 = DVec3::new(-30.0, -20.0, 0.0); // the wheel's centre
            let r = o1 + DVec3::new(throw + rod, 0.0, 0.0); // where the rod meets the lever
            let o2 = r + DVec3::new(0.0, lever, 0.0); // the lever's pivot
            let top = 3.99; // just into the base's top face
            let wheel_z = top + 2.0 + 0.3;
            let rod_z = wheel_z + WHEEL_T + CRANK_BOSS + 0.3;
            let lever_z = rod_z + LINK_T + 0.3;
            let foot2 = lever_z - 0.3 - 2.0; // the lever's peg stands on a post this high
            let join = 2.0 * LINK_T + 0.3; // the joining peg holds the rod and the lever
            let mut cache = crate::scene::MeshCache::default();
            let mut body = |doc: &mut Document, at: DVec3| {
                let base = put_at(doc, "Base", Shape::Box { radius: 0.0, steps: 1 }, Some(DVec3::new(120.0, 80.0, 4.0)), at, BLACK);
                let p1 = put_at(doc, "Pivot peg", extra("pivot_peg", vec![pin, WHEEL_T], ""), None, at + o1 + z(top), BLACK);
                let post = put_at(doc, "Post", Shape::Cylinder { sides: 48, bevel: 0.0 }, Some(DVec3::new(pin + 6.0, pin + 6.0, foot2 - top + 0.01)), at + o2 + z(top), BLACK);
                let p2 = put_at(doc, "Pivot peg", extra("pivot_peg", vec![pin, LINK_T], ""), None, at + o2 + z(foot2), BLACK);
                if let Some(g) = doc.group(&[base, p1, post, p2], &mut cache) {
                    if let Some(o) = doc.find_mut(g) {
                        o.name = "Base with pegs".into();
                    }
                }
            };
            body(&mut doc, DVec3::ZERO);
            put_at(&mut doc, "Crank wheel", extra("crank_wheel", vec![dia, throw, pin], ""), None, o1 + z(wheel_z), RED);
            put_at(&mut doc, "Push cap", extra("push_cap", vec![pin], ""), None, o1 + z(top + 1.99 + WHEEL_T + PIN_PLAY), WHITE);
            put_at(&mut doc, "Rod", extra("link_bar", vec![rod, 2.0, pin], ""), None, o1 + DVec3::new(throw + rod / 2.0, 0.0, rod_z), YELLOW);
            put_at(&mut doc, "Push cap", extra("push_cap", vec![pin], ""), None, o1 + DVec3::new(throw, 0.0, rod_z - 0.31 + LINK_T + PIN_PLAY), WHITE);
            let lv = put_at(&mut doc, "Lever", extra("link_bar", vec![lever, 2.0, pin], ""), None, (r + o2) / 2.0 + z(lever_z), BLUE);
            if let Some(o) = doc.find_mut(lv) {
                o.rot.z = 90.0;
            }
            put_at(&mut doc, "Joining peg", extra("pivot_peg", vec![pin, join], ""), None, r + z(rod_z - 0.3 - 2.0), GREEN);
            put_at(&mut doc, "Push cap", extra("push_cap", vec![pin], ""), None, r + z(rod_z - 0.31 + join + PIN_PLAY), WHITE);
            put_at(&mut doc, "Push cap", extra("push_cap", vec![pin], ""), None, o2 + z(foot2 + 1.99 + LINK_T + PIN_PLAY), WHITE);
            // plate 2: the same parts, each flat on the plate, ready to print
            doc.add_plate();
            doc.switch_plate(1);
            body(&mut doc, DVec3::new(-155.0 + 60.0, -150.0 + 40.0, 0.0));
            l = Layout::new();
            l.x = -155.0 + 120.0 + 8.0;
            l.row = 80.0;
            l.place(&mut doc, "Crank wheel", extra("crank_wheel", vec![dia, throw, pin], ""), RED);
            l.place(&mut doc, "Rod", extra("link_bar", vec![rod, 2.0, pin], ""), YELLOW);
            l.place(&mut doc, "Lever", extra("link_bar", vec![lever, 2.0, pin], ""), BLUE);
            l.place(&mut doc, "Joining peg", extra("pivot_peg", vec![pin, join], ""), GREEN);
            for _ in 0..4 {
                l.place(&mut doc, "Push cap", extra("push_cap", vec![pin], ""), WHITE);
            }
            doc.switch_plate(0);
        }
        7..=9 => {
            // a push toy from the kit: two halves, each with two wheels that work a leg or a wing
            use crate::mechanism::{lay_flat, PushToy, Rear};
            let toy = match i {
                9 => PushToy::unicorn(),
                8 => PushToy { rear: Rear::Wing, ..Default::default() },
                _ => PushToy::default(),
            };
            let mut cache = crate::scene::MeshCache::default();
            let _ = toy.build(&mut doc, &mut cache);
            // plate 2: the same parts taken apart and laid flat, ready to print
            doc.add_plate();
            doc.switch_plate(1);
            let _ = toy.build(&mut doc, &mut cache);
            lay_flat(&mut doc, &mut cache);
            doc.switch_plate(0);
        }
        10 => {
            let gears = crate::gears::GearTrain::default();
            let mut cache = crate::scene::MeshCache::default();
            let _ = gears.build(&mut doc, &mut cache);
            // plate 2: the same parts taken apart and laid flat, ready to print
            doc.add_plate();
            doc.switch_plate(1);
            let _ = gears.build(&mut doc, &mut cache);
            crate::mechanism::lay_flat(&mut doc, &mut cache);
            doc.switch_plate(0);
        }
        11 => {
            let clock = crate::clock::ClockHands::default();
            let mut cache = crate::scene::MeshCache::default();
            let _ = clock.build(&mut doc, &mut cache);
            // plate 2: the same parts taken apart and laid flat, ready to print
            doc.add_plate();
            doc.switch_plate(1);
            let _ = clock.build(&mut doc, &mut cache);
            crate::mechanism::lay_flat(&mut doc, &mut cache);
            doc.switch_plate(0);
        }
        12 => {
            let ticker = crate::ticker::Ticker::default();
            let mut cache = crate::scene::MeshCache::default();
            let _ = ticker.build(&mut doc, &mut cache);
            // plate 2: the same parts taken apart and laid flat, ready to print
            doc.add_plate();
            doc.switch_plate(1);
            let _ = ticker.build(&mut doc, &mut cache);
            crate::mechanism::lay_flat(&mut doc, &mut cache);
            doc.switch_plate(0);
        }
        _ => {
            l.place(&mut doc, "Tablet stand", extra("tablet_stand", vec![], ""), BLACK);
            l.place(&mut doc, "Headphone hanger", extra("headphone_hanger", vec![], ""), BLACK);
            for c in [BLUE, GREEN] {
                l.place(&mut doc, "Coaster", extra("coaster", vec![95.0, 4.0, 1.0, WHITE as f64], ""), c);
            }
            for _ in 0..4 {
                l.place(&mut doc, "Cable clip", Shape::CableClip { cable: 6.0 }, WHITE);
            }
        }
    }
    // keep everything on the plate it was laid out on
    doc
}

#[cfg(test)]
mod tests {
    #[test]
    fn templates_fit_on_the_plate() {
        let mut cache = crate::scene::MeshCache::default();
        for i in 0..super::TEMPLATES.len() {
            let doc = super::build(i);
            assert!(!doc.objects.is_empty(), "{}", super::TEMPLATES[i].0);
            for p in 0..doc.plate_count() {
                let d = doc.plate_doc(p);
                for o in &d.objects {
                    let b = cache.world_mesh(o).bounds();
                    assert!(b.min.x >= -166.0 && b.max.x <= 166.0 && b.min.y >= -161.0 && b.max.y <= 161.0, "{} {} off the plate: {:?}", super::TEMPLATES[i].0, o.name, b);
                }
            }
        }
    }
}
