//! The tool ribbon: icon-over-label buttons in captioned groups, with small vector icons
//! drawn in code so they look the same on Windows and Mac and follow the theme colours.

use eframe::egui::{self, pos2, vec2, Align2, Color32, FontId, Pos2, Rect, Response, Sense, Shape, Stroke, Ui};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Icon {
    Select,
    Paint,
    Fill,
    LayFlat,
    SnapFaces,
    Measure,
    PushPull,
    Raise,
    Sculpt,
    Text,
    Sketch,
    Ai,
    Group,
    Ungroup,
    Check,
    Overhangs,
    SeeThrough,
    Preview,
    Wand,
    TryIt,
}

pub const TILE_H: f32 = 48.0;

/// One ribbon button. `on` draws it highlighted (the current tool or a view that's switched on).
pub fn tile(ui: &mut Ui, icon: Icon, label: &str, on: bool, enabled: bool) -> Response {
    // greyed out too when the whole ribbon section is switched off
    let enabled = enabled && ui.is_enabled();
    let font = FontId::proportional(11.0);
    let tw = ui.fonts_mut(|f| f.layout_no_wrap(label.to_string(), font.clone(), Color32::WHITE).size().x);
    let size = vec2((tw + 14.0).max(46.0), TILE_H);
    let sense = if enabled { Sense::click() } else { Sense::hover() };
    let (rect, resp) = ui.allocate_exact_size(size, sense);
    if !ui.is_rect_visible(rect) {
        return resp;
    }
    let p = ui.painter();
    let hovered = enabled && resp.hovered();
    let accent = crate::theme::accent();
    if on {
        p.rect_filled(rect, 7.0, crate::theme::accent_soft());
        p.rect_stroke(rect, 7.0, Stroke::new(1.0, accent), egui::StrokeKind::Inside);
    } else if hovered {
        p.rect_filled(rect, 7.0, crate::theme::tile_hover());
    }
    let fg = if !enabled {
        crate::theme::text_weak().gamma_multiply(0.6)
    } else if on {
        if crate::theme::dark() { Color32::WHITE } else { accent }
    } else if hovered {
        if crate::theme::dark() { Color32::WHITE } else { Color32::BLACK }
    } else {
        crate::theme::tile_text()
    };
    let ic = if on || hovered { accent_icon(on) } else { fg };
    let icon_rect = Rect::from_center_size(pos2(rect.center().x, rect.top() + 17.0), vec2(20.0, 20.0));
    draw_icon(p, icon, icon_rect, if enabled { ic } else { fg });
    p.text(pos2(rect.center().x, rect.bottom() - 9.0), Align2::CENTER_CENTER, label, font, fg);
    resp
}

fn accent_icon(on: bool) -> Color32 {
    if on && crate::theme::dark() { Color32::from_rgb(0x9D, 0xC2, 0xFF) } else { crate::theme::accent() }
}

/// A captioned group of tiles; returns whatever the contents return.
pub fn group<R>(ui: &mut Ui, caption: &str, add: impl FnOnce(&mut Ui) -> R) -> R {
    let mut out = None;
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 1.0;
        let r = ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            out = Some(add(ui));
        });
        let w = r.response.rect.width();
        let (rect, _) = ui.allocate_exact_size(vec2(w, 12.0), Sense::hover());
        ui.painter().text(rect.center(), Align2::CENTER_CENTER, caption.to_uppercase(), FontId::proportional(9.5), crate::theme::header().gamma_multiply(0.8));
    });
    out.unwrap()
}

/// A thin vertical divider between groups.
pub fn divider(ui: &mut Ui) {
    let (rect, _) = ui.allocate_exact_size(vec2(9.0, TILE_H + 13.0), Sense::hover());
    let c = ui.visuals().widgets.noninteractive.bg_stroke.color;
    ui.painter().line_segment([pos2(rect.center().x, rect.top() + 4.0), pos2(rect.center().x, rect.bottom() - 4.0)], Stroke::new(1.0, c));
}

/// A compact segmented control (used for Move / Rotate / Scale).
pub fn segmented<T: PartialEq + Copy>(ui: &mut Ui, value: &mut T, items: &[(T, &str, &str)]) {
    let font = FontId::proportional(11.5);
    let widths: Vec<f32> = items.iter().map(|(_, l, _)| ui.fonts_mut(|f| f.layout_no_wrap(l.to_string(), font.clone(), Color32::WHITE).size().x) + 16.0).collect();
    let total: f32 = widths.iter().sum();
    let (rect, _) = ui.allocate_exact_size(vec2(total, 22.0), Sense::hover());
    let p = ui.painter().clone();
    p.rect_filled(rect, 6.0, crate::theme::tile_bg());
    let mut x = rect.left();
    for ((v, label, tip), w) in items.iter().zip(widths) {
        let r = Rect::from_min_size(pos2(x, rect.top()), vec2(w, rect.height()));
        let resp = ui.interact(r, ui.id().with(("seg", *label)), Sense::click()).on_hover_text(*tip);
        let on = *value == *v;
        if on {
            p.rect_filled(r.shrink(2.0), 5.0, crate::theme::accent());
        } else if resp.hovered() {
            p.rect_filled(r.shrink(2.0), 5.0, crate::theme::tile_hover());
        }
        let c = if on { Color32::WHITE } else { crate::theme::tile_text() };
        p.text(r.center(), Align2::CENTER_CENTER, *label, font.clone(), c);
        if resp.clicked() {
            *value = *v;
        }
        x += w;
    }
}

fn draw_icon(p: &egui::Painter, icon: Icon, r: Rect, c: Color32) {
    let s = Stroke::new(1.6, c);
    let thin = Stroke::new(1.2, c);
    // map a point in a 0..1 box onto the icon rect
    let at = |x: f32, y: f32| -> Pos2 { pos2(r.left() + x * r.width(), r.top() + y * r.height()) };
    let line = |pts: &[(f32, f32)], st: Stroke| {
        p.add(Shape::line(pts.iter().map(|&(x, y)| at(x, y)).collect(), st));
    };
    let closed = |pts: &[(f32, f32)], st: Stroke| {
        p.add(Shape::closed_line(pts.iter().map(|&(x, y)| at(x, y)).collect(), st));
    };
    let fill = |pts: &[(f32, f32)], col: Color32| {
        p.add(Shape::convex_polygon(pts.iter().map(|&(x, y)| at(x, y)).collect(), col, Stroke::NONE));
    };
    let box_ = |x0: f32, y0: f32, x1: f32, y1: f32| Rect::from_two_pos(at(x0, y0), at(x1, y1));
    match icon {
        Icon::Select => {
            let pts = [(0.25, 0.08), (0.25, 0.82), (0.43, 0.64), (0.56, 0.93), (0.67, 0.88), (0.54, 0.6), (0.78, 0.6)];
            closed(&pts, s);
        }
        Icon::Paint => {
            line(&[(0.88, 0.1), (0.48, 0.52)], Stroke::new(2.2, c));
            fill(&[(0.42, 0.5), (0.52, 0.6), (0.38, 0.8), (0.12, 0.9), (0.22, 0.64)], c);
        }
        Icon::Fill => {
            closed(&[(0.18, 0.42), (0.48, 0.12), (0.8, 0.44), (0.5, 0.74)], s);
            line(&[(0.18, 0.42), (0.8, 0.44)], thin);
            // drip
            fill(&[(0.86, 0.6), (0.94, 0.78), (0.86, 0.88), (0.78, 0.78)], c);
        }
        Icon::LayFlat => {
            closed(&[(0.28, 0.12), (0.72, 0.12), (0.72, 0.5), (0.28, 0.5)], s);
            line(&[(0.5, 0.56), (0.5, 0.76)], s);
            line(&[(0.4, 0.68), (0.5, 0.78), (0.6, 0.68)], s);
            line(&[(0.08, 0.9), (0.92, 0.9)], Stroke::new(2.0, c));
        }
        Icon::SnapFaces => {
            p.rect_stroke(box_(0.06, 0.3, 0.36, 0.7), 1.5, s, egui::StrokeKind::Middle);
            p.rect_filled(box_(0.64, 0.3, 0.94, 0.7), 1.5, c);
            line(&[(0.4, 0.5), (0.58, 0.5)], s);
            line(&[(0.5, 0.42), (0.58, 0.5), (0.5, 0.58)], s);
        }
        Icon::Measure => {
            closed(&[(0.05, 0.62), (0.62, 0.05), (0.95, 0.38), (0.38, 0.95)], s);
            for k in 0..4 {
                let t = 0.2 + k as f32 * 0.15;
                let (x, y) = (0.05 + t * 0.57, 0.62 - t * 0.57);
                let len = if k % 2 == 0 { 0.16 } else { 0.1 };
                line(&[(x, y), (x + len, y + len)], thin);
            }
        }
        Icon::PushPull => {
            closed(&[(0.12, 0.62), (0.5, 0.78), (0.88, 0.62), (0.5, 0.46)], s);
            line(&[(0.5, 0.5), (0.5, 0.08)], s);
            line(&[(0.38, 0.2), (0.5, 0.08), (0.62, 0.2)], s);
        }
        Icon::Raise => {
            closed(&[(0.05, 0.7), (0.5, 0.92), (0.95, 0.7), (0.5, 0.48)], s);
            fill(&[(0.3, 0.42), (0.5, 0.52), (0.7, 0.42), (0.5, 0.32)], c);
            line(&[(0.3, 0.42), (0.3, 0.6)], thin);
            line(&[(0.7, 0.42), (0.7, 0.6)], thin);
            line(&[(0.5, 0.52), (0.5, 0.7)], thin);
            line(&[(0.5, 0.26), (0.5, 0.06)], s);
            line(&[(0.42, 0.14), (0.5, 0.06), (0.58, 0.14)], s);
        }
        Icon::Sculpt => {
            let pts: Vec<(f32, f32)> = (0..=20)
                .map(|i| {
                    let x = i as f32 / 20.0;
                    let bump = (-(x - 0.5).powi(2) / 0.03).exp();
                    (0.05 + x * 0.9, 0.8 - bump * 0.45)
                })
                .collect();
            line(&pts, s);
            p.circle_stroke(at(0.5, 0.22), r.width() * 0.13, thin);
        }
        Icon::Text => {
            p.text(r.center() + vec2(0.0, 1.0), Align2::CENTER_CENTER, "Aa", FontId::proportional(15.0), c);
        }
        Icon::Sketch => {
            closed(&[(0.68, 0.08), (0.9, 0.3), (0.34, 0.86), (0.1, 0.9), (0.14, 0.66)], s);
            line(&[(0.58, 0.18), (0.8, 0.4)], thin);
        }
        Icon::Ai => {
            let star = |cx: f32, cy: f32, k: f32| {
                let pts = [(cx, cy - k), (cx + k * 0.25, cy - k * 0.25), (cx + k, cy), (cx + k * 0.25, cy + k * 0.25), (cx, cy + k), (cx - k * 0.25, cy + k * 0.25), (cx - k, cy), (cx - k * 0.25, cy - k * 0.25)];
                // fill as triangles from the centre (the star isn't convex)
                for i in 0..8 {
                    let (x0, y0) = pts[i];
                    let (x1, y1) = pts[(i + 1) % 8];
                    p.add(Shape::convex_polygon(vec![at(cx, cy), at(x0, y0), at(x1, y1)], c, Stroke::NONE));
                }
            };
            star(0.42, 0.55, 0.38);
            star(0.8, 0.2, 0.17);
        }
        Icon::Group => {
            p.rect_filled(box_(0.1, 0.1, 0.62, 0.62), 2.0, c.gamma_multiply(0.45));
            p.rect_stroke(box_(0.1, 0.1, 0.62, 0.62), 2.0, s, egui::StrokeKind::Middle);
            p.rect_filled(box_(0.38, 0.38, 0.9, 0.9), 2.0, c);
        }
        Icon::Ungroup => {
            p.rect_stroke(box_(0.06, 0.06, 0.5, 0.5), 2.0, s, egui::StrokeKind::Middle);
            p.rect_stroke(box_(0.5, 0.5, 0.94, 0.94), 2.0, s, egui::StrokeKind::Middle);
            line(&[(0.62, 0.12), (0.88, 0.12), (0.88, 0.38)], Stroke::new(1.0, c));
            line(&[(0.12, 0.62), (0.12, 0.88), (0.38, 0.88)], Stroke::new(1.0, c));
        }
        Icon::Check => {
            p.circle_stroke(r.center(), r.width() * 0.45, s);
            line(&[(0.28, 0.52), (0.44, 0.68), (0.74, 0.34)], Stroke::new(2.0, c));
        }
        Icon::Overhangs => {
            closed(&[(0.1, 0.9), (0.1, 0.14), (0.9, 0.14), (0.9, 0.36), (0.36, 0.36), (0.36, 0.9)], s);
            for x in [0.5, 0.66, 0.82] {
                line(&[(x, 0.48), (x, 0.62)], thin);
                line(&[(x, 0.74), (x, 0.88)], thin);
            }
        }
        Icon::SeeThrough => {
            let top: Vec<(f32, f32)> = (0..=12).map(|i| { let t = i as f32 / 12.0; (0.05 + t * 0.9, 0.5 - (t * std::f32::consts::PI).sin() * 0.3) }).collect();
            let bot: Vec<(f32, f32)> = (0..=12).map(|i| { let t = i as f32 / 12.0; (0.05 + t * 0.9, 0.5 + (t * std::f32::consts::PI).sin() * 0.3) }).collect();
            line(&top, s);
            line(&bot, s);
            p.circle_stroke(r.center(), r.width() * 0.14, s);
            p.circle_filled(r.center(), r.width() * 0.05, c);
        }
        Icon::Preview => {
            for (k, y) in [0.25f32, 0.5, 0.75].iter().enumerate() {
                let w = 0.42 - k as f32 * 0.04;
                closed(&[(0.5 - w, *y), (0.5, y - 0.12), (0.5 + w, *y), (0.5, y + 0.12)], if k == 0 { s } else { thin });
            }
        }
        Icon::TryIt => {
            // a play button: set it going
            p.circle_stroke(r.center(), r.width() * 0.45, s);
            fill(&[(0.4, 0.28), (0.74, 0.5), (0.4, 0.72)], c);
        }
        Icon::Wand => {
            line(&[(0.1, 0.9), (0.62, 0.38)], Stroke::new(2.4, c));
            for (x, y, k) in [(0.75f32, 0.22f32, 0.14f32), (0.38, 0.14, 0.08), (0.88, 0.58, 0.08)] {
                line(&[(x - k, y), (x + k, y)], thin);
                line(&[(x, y - k), (x, y + k)], thin);
            }
        }
    }
}

/// A row of small buttons in one rounded pill, right-aligned to `right_top`. Returns the clicked index.
pub fn view_pill(ui: &mut Ui, right_top: Pos2, items: &[(&str, &str)]) -> Option<usize> {
    let font = FontId::proportional(12.0);
    let widths: Vec<f32> = items.iter().map(|(l, _)| ui.fonts_mut(|f| f.layout_no_wrap(l.to_string(), font.clone(), Color32::WHITE).size().x) + 18.0).collect();
    let total: f32 = widths.iter().sum::<f32>() + 4.0;
    let rect = Rect::from_min_size(pos2(right_top.x - total, right_top.y), vec2(total, 26.0));
    let p = ui.painter().clone();
    let bg = ui.visuals().window_fill.gamma_multiply(0.92);
    p.rect_filled(rect, 8.0, bg);
    p.rect_stroke(rect, 8.0, ui.visuals().window_stroke, egui::StrokeKind::Inside);
    let mut x = rect.left() + 2.0;
    let mut hit = None;
    for (i, ((label, tip), w)) in items.iter().zip(widths).enumerate() {
        let r = Rect::from_min_size(pos2(x, rect.top() + 2.0), vec2(w, rect.height() - 4.0));
        let resp = ui.interact(r, ui.id().with(("viewpill", i)), Sense::click()).on_hover_text(*tip);
        if resp.hovered() {
            p.rect_filled(r, 6.0, crate::theme::tile_hover());
        }
        let c = if resp.hovered() { crate::theme::accent() } else { crate::theme::tile_text() };
        p.text(r.center(), Align2::CENTER_CENTER, *label, font.clone(), c);
        if i > 0 {
            p.line_segment([pos2(x, r.top() + 5.0), pos2(x, r.bottom() - 5.0)], Stroke::new(1.0, ui.visuals().widgets.noninteractive.bg_stroke.color));
        }
        if resp.clicked() {
            hit = Some(i);
        }
        x += w;
    }
    hit
}
