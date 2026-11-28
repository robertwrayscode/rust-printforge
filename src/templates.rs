//! Starter templates: ready-laid-out designs to begin from.

use crate::scene::{Document, Kind, Object};
use crate::shapes::Shape;
use glam::DVec3;

pub const TEMPLATES: [(&str, &str); 5] = [
    ("Holiday ornaments ×6", "Six flat ornaments with names, two colours each"),
    ("Gridfinity drawer", "A 3×2 baseplate and bins to fill it"),
    ("Home-lab rack starter", "10-inch keystone and vented panels, plus labels"),
    ("Chess set", "All 32 pieces: white on plate 1, black on plate 2"),
    ("Desk set", "Tablet stand, headphone hanger, coasters and cable clips"),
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
