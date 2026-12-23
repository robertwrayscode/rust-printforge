//! The RoboForge desktop application.

use crate::check::{self, CheckInput, Report, Severity};
use crate::io;
use crate::mesh::{Aabb, Bvh, Mesh, NO_COLOR};
use crate::render::{Batch, Pass, Renderer, SharedRenderer};
use crate::scene::{Document, Filament, Kind, MeshCache, Object, normalize_mesh};
use crate::shapes::{FontChoice, LIBRARY, Shape};
use eframe::egui::{self, Color32, Key, Pos2, Rect, RichText, Sense, Stroke, Vec2};
use glam::{DMat3, DMat4, DQuat, DVec2, DVec3, EulerRot, Vec3};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, mpsc};
use transform_gizmo_egui::prelude::*;

// ------------------------------------------------------------------ camera

#[derive(Clone)]
pub struct Camera {
    pub target: DVec3,
    pub yaw: f64,
    pub pitch: f64,
    pub dist: f64,
    pub ortho: bool,
}

impl Default for Camera {
    fn default() -> Self {
        Camera { target: DVec3::new(0.0, 0.0, 10.0), yaw: -60.0, pitch: 32.0, dist: 320.0, ortho: false }
    }
}

impl Camera {
    pub fn eye(&self) -> DVec3 {
        let (y, p) = (self.yaw.to_radians(), self.pitch.to_radians());
        self.target + DVec3::new(p.cos() * y.cos(), p.cos() * y.sin(), p.sin()) * self.dist
    }
    pub fn view(&self) -> DMat4 {
        let up = if self.pitch.abs() > 89.0 { DVec3::new(-self.yaw.to_radians().cos(), -self.yaw.to_radians().sin(), 0.0) * self.pitch.signum() } else { DVec3::Z };
        DMat4::look_at_rh(self.eye(), self.target, up)
    }
    pub fn proj(&self, aspect: f64) -> DMat4 {
        let fov = 35f64.to_radians();
        if self.ortho {
            let h = self.dist * (fov / 2.0).tan();
            DMat4::orthographic_rh_gl(-h * aspect, h * aspect, -h, h, -20000.0, 20000.0)
        } else {
            DMat4::perspective_rh_gl(fov, aspect, (self.dist * 0.01).max(0.5), 20000.0)
        }
    }
    pub fn ray(&self, rect: Rect, p: Pos2) -> (DVec3, DVec3) {
        let aspect = (rect.width() / rect.height().max(1.0)) as f64;
        let inv = (self.proj(aspect) * self.view()).inverse();
        let nx = ((p.x - rect.left()) / rect.width()) as f64 * 2.0 - 1.0;
        let ny = 1.0 - ((p.y - rect.top()) / rect.height()) as f64 * 2.0;
        let a = inv.project_point3(DVec3::new(nx, ny, -1.0));
        let b = inv.project_point3(DVec3::new(nx, ny, 1.0));
        (a, (b - a).normalize())
    }
    pub fn project(&self, rect: Rect, w: DVec3) -> Option<Pos2> {
        let aspect = (rect.width() / rect.height().max(1.0)) as f64;
        let c = (self.proj(aspect) * self.view()) * w.extend(1.0);
        if c.w <= 1e-9 {
            return None;
        }
        let n = c.truncate() / c.w;
        Some(Pos2::new(
            rect.left() + ((n.x + 1.0) * 0.5) as f32 * rect.width(),
            rect.top() + ((1.0 - n.y) * 0.5) as f32 * rect.height(),
        ))
    }
}

// ------------------------------------------------------------------ app state

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tool {
    Select,
    Paint,
    Fill,
    Measure,
    LayFlat,
    SnapFaces,
    PushPull,
    Decal,
    SurfaceText,
    Sculpt,
    Raise,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum GizmoKind {
    Off,
    Move,
    Rotate,
    Scale,
}

#[derive(Clone, PartialEq, Eq, Debug)]
enum PendingAction {
    Close,
    New,
    Open,
    OpenPath(PathBuf),
    Template(usize),
    /// restart into a newly installed version
    Restart,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ExportKind {
    Bambu,
    /// Export, then open in Bambu Studio ready to slice and print.
    Print,
    Generic3mf,
    Stl,
    Obj,
}

struct Entry {
    id: u64,
    key: u64,
    hole: bool,
    mesh: Mesh,
    bvh: Option<Arc<Bvh>>,
}

#[derive(Clone)]
struct ResizeDrag {
    id: u64,
    axis: usize,
    sign: f64,
    start: Object,
    anchor: DVec3,
    origin: DVec3,
    dir: DVec3,
    s0: f64,
}

#[derive(Clone)]
/// The object being sculpted, kept in its own frame between strokes.
struct SculptTarget {
    id: u64,
    mesh: crate::mesh::Mesh,
    /// the mesh we last put on the object (to notice if it was changed elsewhere)
    arc: Arc<crate::mesh::Mesh>,
    /// where the last dab went (object frame), during a stroke
    last: Option<DVec3>,
    drag: Option<SculptDrag>,
}

#[derive(Clone)]
struct SculptDrag {
    start_obj: Object,
    start_mesh: crate::mesh::Mesh,
    grab: DVec3,
    grab_w: DVec3,
    plane_n: DVec3,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum RaiseShape {
    Rect,
    Circle,
    Draw,
}

/// Raise / sink an area: a face plane, an outline on it, and a height.
#[derive(Clone)]
struct RaiseFace {
    id: u64,
    origin: DVec3,
    n: DVec3,
    u: DVec3,
    v: DVec3,
}

struct RaiseState {
    shape: RaiseShape,
    face: Option<RaiseFace>,
    /// outline in face coordinates (mm)
    pts: Vec<DVec2>,
    /// rectangle / circle being dragged out: start point
    drag_from: Option<DVec2>,
    done: bool,
    /// + raises, - sinks
    height: f64,
}

impl Default for RaiseState {
    fn default() -> Self {
        RaiseState { shape: RaiseShape::Rect, face: None, pts: vec![], drag_from: None, done: false, height: 2.0 }
    }
}

#[derive(Clone)]
struct PushPull {
    id: u64,
    region: Vec<u32>,
    n: DVec3,
    origin: DVec3,
    dist: f64,
    dragging: bool,
    s0: f64,
}

fn mods_shift(ui: &egui::Ui) -> bool {
    ui.input(|i| i.modifiers.shift)
}

/// Parameter along the line `o + s*dir` closest to the ray `ro + t*rd`.
fn line_param(o: DVec3, dir: DVec3, ro: DVec3, rd: DVec3) -> f64 {
    let w0 = o - ro;
    let b = dir.dot(rd);
    let d = dir.dot(w0);
    let e = rd.dot(w0);
    let den = 1.0 - b * b;
    if den.abs() < 1e-9 { 0.0 } else { (b * e - d) / den }
}

struct AiPanel {
    open: bool,
    settings: crate::ai::AiSettings,
    show_settings: bool,
    /// what the user sees: (from user?, text)
    shown: Vec<(bool, String)>,
    /// what the model sees
    history: Vec<crate::ai::Msg>,
    input: String,
    rx: Option<std::sync::mpsc::Receiver<Result<String, String>>>,
    test_rx: Option<std::sync::mpsc::Receiver<Result<String, String>>>,
    test_result: String,
    started: Option<std::time::Instant>,
    /// Try it running on what the helper just built: (what it found, is anything wrong)
    try_rx: Option<std::sync::mpsc::Receiver<(Vec<String>, bool)>>,
    /// the helper has already been sent back once to fix this request
    fixed_once: bool,
}

impl Default for AiPanel {
    fn default() -> Self {
        let settings = crate::ai::AiSettings::load();
        let show_settings = crate::settings::get("ai_url").is_empty();
        Self { open: false, settings, show_settings, shown: vec![], history: vec![], input: String::new(), rx: None, test_rx: None, test_result: String::new(), started: None, try_rx: None, fixed_once: false }
    }
}

struct PreviewState {
    meshes: Vec<Mesh>,
    est: crate::preview::Estimate,
    merges: Option<Vec<crate::preview::Merge>>,
    /// layers shown: 1..=est.layers
    layer: usize,
    edits: u64,
}

struct ImgDialog {
    path: PathBuf,
    pic: Arc<crate::imaging::Picture>,
    tex: Option<egui::TextureHandle>,
    opts: crate::imaging::ImageOptions,
    decal: bool,
    decal_width: f64,
    skip_bg: bool,
}

struct SvgDialog {
    path: PathBuf,
    layers: Vec<crate::imaging::SvgLayer>,
    width: f64,
    height: f64,
}

struct Hit {
    entry: usize,
    tri: u32,
    point: DVec3,
}

enum Drag {
    None,
    Orbit,
    Pan,
    Move { plane_z: f64, start_hit: DVec3, start: Vec<(u64, DVec3)>, sb: Aabb, others: Vec<Aabb>, riding: bool, samples: Vec<(f64, f64, f64)> },
    Box { start: Pos2 },
    Paint,
}

pub struct App {
    pub doc: Document,
    cache: MeshCache,
    pub selection: Vec<u64>,
    undo: Vec<Document>,
    redo: Vec<Document>,
    committed: Document,
    changed: bool,
    clipboard: Vec<Object>,
    pub camera: Camera,
    pub tool: Tool,
    gizmo: Gizmo,
    gizmo_kind: GizmoKind,
    gizmo_start: Option<Vec<(u64, DVec3, DVec3, DVec3)>>,
    gizmo_grab: bool,
    gizmo_ctx: (Aabb, Vec<Aabb>),
    snap: f64,
    renderer: SharedRenderer,
    entries: Vec<Entry>,
    geometry_dirty: bool,
    drag: Drag,
    hover: Option<Hit>,
    // painting
    paint_slot: u8,
    brush_mm: f64,
    /// brush stops at sharp edges, so paint doesn't spill over corners and rims
    paint_edges: bool,
    fill_angle: f64,
    erase: bool,
    refine_mm: f64,
    // measure
    measure: Vec<DVec3>,
    snap_from: Option<(u64, DVec3, DVec3)>,
    last_view_rect: Rect,
    guides: Vec<(DVec3, DVec3)>,
    // check
    report: Option<Report>,
    check_rx: Option<mpsc::Receiver<Report>>,
    selected_issue: Option<usize>,
    overhang_deg: f64,
    pending_export: Option<(ExportKind, PathBuf)>,
    export_confirm: Option<(ExportKind, PathBuf)>,
    // misc
    file: Option<PathBuf>,
    opened_at_start: bool,
    img_dialog: Option<ImgDialog>,
    sketch: Option<crate::sketch::SketchEditor>,
    my_fils: Option<Vec<Filament>>,
    history: Option<Vec<crate::history::Version>>,
    ai: AiPanel,
    decal: Option<crate::decal::Decal>,
    decal_tex: Option<egui::TextureHandle>,
    svg_dialog: Option<SvgDialog>,
    last_autosave: std::time::Instant,
    recover_offer: bool,
    show_overhangs: bool,
    xray: bool,
    stext: crate::surface_text::SurfaceText,
    edge_radius: f64,
    edge_chamfer: bool,
    edge_skip_bottom: bool,
    edge_apply: Option<u64>,
    /// parts list window rows, while it's open
    parts_list: Option<Vec<PartRow>>,
    /// "Import from a link" window: the link typed, and a download in progress
    link_url: Option<String>,
    link_job: Option<std::sync::mpsc::Receiver<Result<crate::linkimport::Files, String>>>,
    link_msg: String,
    /// printer status window: connection details, live link and latest status
    printer_win: Option<crate::printer::Conn>,
    printer_rx: Option<std::sync::mpsc::Receiver<crate::printer::Msg>>,
    printer_status: Option<crate::printer::Status>,
    printer_msg: String,
    /// fit the view to everything once the scene is rebuilt (after opening a template)
    fit_next: bool,
    hollow_wall: f64,
    hollow_drain: f64,
    hollow_open: bool,
    hollow_apply: Option<u64>,
    /// whole-selection actions queued from the Inspector
    sel_action: Option<SelAction>,
    split_axis: usize,
    split_at: Option<(u64, usize, f64)>,
    split_pins: bool,
    split_pin_d: f64,
    split_preview: Option<(u64, usize, f64)>,
    big: BigPrint,
    /// colour scans imported this session, by object
    scan_cols: HashMap<u64, crate::scancolor::ScanColours>,
    /// Big objects shelf: sample thumbnails, the user's items (with thumbnails), a load job
    big_thumbs: Vec<egui::TextureHandle>,
    big_items: Option<Vec<(crate::bigobjects::Item, Option<egui::TextureHandle>)>>,
    big_load: Option<BigLoad>,
    split_apply: Option<u64>,
    thread_outside: bool,
    thread_d: Option<(u64, f64)>,
    thread_pitch_auto: bool,
    thread_pitch: f64,
    thread_len: f64,
    thread_top: bool,
    thread_apply: Option<u64>,
    preview: Option<PreviewState>,
    xray_edges: HashMap<u64, Arc<Vec<(Vec3, Vec3)>>>,
    support_cols: Option<(Vec<u64>, f64, Arc<Vec<crate::supports::Column>>)>,
    bands: Vec<(f64, u8)>,
    printable_report: Option<Vec<String>>,
    resize: Option<ResizeDrag>,
    pp: Option<PushPull>,
    brush: crate::sculpt::Brush,
    sculpt_t: Option<SculptTarget>,
    /// brush ring to draw: (centre, surface normal) in world space
    sculpt_ring: Option<(DVec3, DVec3)>,
    /// camera is under the plate (plate drawn see-through)
    bed_below: bool,
    raise: RaiseState,
    thumbs: Vec<egui::TextureHandle>,
    /// saved My Parts and their thumbnails (loaded on first use)
    my_parts: Option<Vec<(crate::my_parts::MyPart, egui::TextureHandle)>>,
    /// faint preview of a shape being dragged in from the Shapes panel:
    /// (what's dragged, its mesh centred at the origin, where it would land)
    ghost: Option<(GhostSrc, Arc<crate::mesh::Mesh>, DVec3)>,
    /// name being typed in the "Save to My Parts" window
    save_part: Option<String>,
    /// (part index, new name) while renaming
    rename_part: Option<(usize, String)>,
    /// category chosen in the "Save to My Parts" window
    save_part_cat: String,
    /// Shapes panel: search text, which sections are open, a section to scroll to
    lib_search: String,
    lib_open: std::collections::HashSet<String>,
    lib_jump: Option<String>,
    /// last parts added from the panel ("lib:<name>" / "my:<name>")
    recent_shapes: Vec<String>,
    /// the user's own categories (loaded on first use)
    my_cats: Option<Vec<crate::my_parts::Category>>,
    /// "New category" window: (name being typed, what to do with it)
    new_cat: Option<(String, NewCatThen)>,
    /// (old name, new name) while renaming a category
    rename_cat: Option<(String, String)>,
    /// category waiting for "are you sure?"
    delete_cat: Option<String>,
    edits: u64,
    saved_edits: u64,
    confirm_discard: Option<PendingAction>,
    allow_close: bool,
    last_title: String,
    status: String,
    uniform_scale: bool,
    show_array: bool,
    array_count: u32,
    array_offset: DVec3,
    array_circular: bool,
    array_radius_angle: f64,
    show_help: bool,
    upd: UpdateState,
    guide: GuideState,
    fixw: FixWalk,
    asm: Option<AsmView>,
    /// Try it: the moving-parts view, while it's open
    tryit: Option<TryView>,
    screenshot: Option<(PathBuf, u32)>,
}

fn rgba(c: [u8; 3], a: f32) -> [f32; 4] {
    [c[0] as f32 / 255.0, c[1] as f32 / 255.0, c[2] as f32 / 255.0, a]
}

fn c32(c: [u8; 3]) -> Color32 {
    Color32::from_rgb(c[0], c[1], c[2])
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>, doc: Document, file: Option<PathBuf>, screenshot: Option<PathBuf>) -> Self {
        crate::theme::apply(&cc.egui_ctx, crate::theme::load_saved());
        let committed = doc.clone();
        App {
            doc,
            cache: MeshCache::default(),
            selection: vec![],
            undo: vec![],
            redo: vec![],
            committed,
            changed: false,
            clipboard: vec![],
            camera: Camera::default(),
            tool: Tool::Select,
            gizmo: Gizmo::default(),
            gizmo_kind: GizmoKind::Move,
            gizmo_start: None,
            gizmo_grab: false,
            gizmo_ctx: (Aabb::empty(), vec![]),
            snap: 1.0,
            renderer: Arc::new(Mutex::new(Renderer::default())),
            entries: vec![],
            geometry_dirty: true,
            drag: Drag::None,
            hover: None,
            paint_slot: 2,
            brush_mm: 2.0,
            paint_edges: true,
            fill_angle: 30.0,
            erase: false,
            refine_mm: 1.0,
            measure: vec![],
            snap_from: None,
            last_view_rect: Rect::from_min_size(Pos2::ZERO, Vec2::new(800.0, 600.0)),
            guides: vec![],
            report: None,
            check_rx: None,
            selected_issue: None,
            overhang_deg: 45.0,
            pending_export: None,
            export_confirm: None,
            file,
            opened_at_start: false,
            img_dialog: None,
            sketch: None,
            my_fils: None,
            history: None,
            ai: AiPanel::default(),
            decal: None,
            decal_tex: None,
            svg_dialog: None,
            last_autosave: std::time::Instant::now(),
            recover_offer: crate::settings::autosave_path().map(|p| p.exists()).unwrap_or(false),
            show_overhangs: false,
            xray: false,
            stext: crate::surface_text::SurfaceText { text: "HELLO".into(), font: crate::shapes::FontChoice::Sans, height: 8.0, engrave: false, depth: 1.0, rotation: 0.0, color: 3, from_view: false },
            edge_radius: 2.0,
            edge_chamfer: false,
            edge_skip_bottom: true,
            edge_apply: None,
            parts_list: None,
            link_url: None,
            link_job: None,
            link_msg: String::new(),
            printer_win: None,
            printer_rx: None,
            printer_status: None,
            printer_msg: String::new(),
            fit_next: false,
            hollow_wall: 2.0,
            hollow_drain: 5.0,
            hollow_open: false,
            hollow_apply: None,
            sel_action: None,
            split_axis: 0,
            split_at: None,
            split_pins: true,
            split_pin_d: 5.0,
            split_preview: None,
            big: BigPrint::default(),
            scan_cols: HashMap::new(),
            big_thumbs: vec![],
            big_items: None,
            big_load: None,
            split_apply: None,
            thread_outside: true,
            thread_d: None,
            thread_pitch_auto: true,
            thread_pitch: 1.5,
            thread_len: 10.0,
            thread_top: true,
            thread_apply: None,
            preview: None,
            xray_edges: HashMap::new(),
            support_cols: None,
            bands: vec![(0.0, 0), (5.0, 2)],
            printable_report: None,
            resize: None,
            pp: None,
            brush: crate::sculpt::Brush::default(),
            sculpt_t: None,
            sculpt_ring: None,
            bed_below: false,
            raise: RaiseState::default(),
            thumbs: vec![],
            my_parts: None,
            ghost: None,
            save_part: None,
            rename_part: None,
            save_part_cat: String::new(),
            lib_search: String::new(),
            lib_open: crate::settings::get("lib_toggled").into_iter().collect(),
            lib_jump: None,
            recent_shapes: crate::settings::get("recent_shapes"),
            my_cats: None,
            new_cat: None,
            rename_cat: None,
            delete_cat: None,
            edits: 0,
            saved_edits: 0,
            confirm_discard: None,
            allow_close: false,
            last_title: String::new(),
            status: "Welcome to RoboForge — pick a shape on the left to start.".into(),
            uniform_scale: false,
            show_array: false,
            array_count: 4,
            array_offset: DVec3::new(25.0, 0.0, 0.0),
            array_circular: false,
            array_radius_angle: 360.0,
            show_help: false,
            upd: UpdateState::default(),
            guide: GuideState::default(),
            fixw: FixWalk::default(),
            asm: None,
            tryit: None,
            screenshot: screenshot.map(|p| (p, 0)),
        }
    }

    // ---------------------------------------------------------- sculpt

    /// Get the object ready to sculpt (turning it into a mesh the first time).
    fn sculpt_begin(&mut self, id: u64) -> bool {
        let Some(o) = self.doc.find(id).cloned() else { return false };
        if o.locked {
            self.status = "That part is locked.".into();
            return false;
        }
        if let (Some(t), Kind::Mesh(m)) = (&self.sculpt_t, &o.kind) {
            if t.id == id && Arc::ptr_eq(&t.arc, m) {
                return true;
            }
        }
        let was_mesh = matches!(o.kind, Kind::Mesh(_));
        let local = self.cache.colored_mesh(&o);
        let mesh = crate::sculpt::prepare(&local);
        let arc = Arc::new(mesh.clone());
        if let Some(ob) = self.doc.find_mut(id) {
            ob.kind = Kind::Mesh(arc.clone());
            ob.paint = None;
        }
        self.sculpt_t = Some(SculptTarget { id, mesh, arc, last: None, drag: None });
        if !was_mesh {
            self.status = format!("{} is now a sculpted mesh — its shape settings no longer apply. Ctrl+Z (Cmd+Z) undoes a stroke.", o.name);
        }
        true
    }

    /// Put a sculpted mesh (in `base`'s frame) on the object, keeping it where it was.
    /// Returns how far the object's frame moved (to shift stored points by).
    fn sculpt_store(&mut self, base: &Object, local: crate::mesh::Mesh) -> DVec3 {
        let b = local.bounds();
        let off = DVec3::new(b.center().x, b.center().y, b.min.z);
        let mut norm = local;
        for v in &mut norm.verts {
            *v -= off;
        }
        let v0 = norm.verts.first().copied().unwrap_or_default();
        let w_old = base.transform().transform_point3(v0 + off);
        let arc = Arc::new(norm.clone());
        let mut o = base.clone();
        o.size = b.size().max(DVec3::splat(0.01));
        o.kind = Kind::Mesh(arc.clone());
        o.paint = None;
        let w_new = o.transform().transform_point3(v0);
        o.pos += w_old - w_new;
        if let Some(slot) = self.doc.find_mut(base.id) {
            slot.kind = o.kind;
            slot.size = o.size;
            slot.pos = o.pos;
            slot.paint = None;
        }
        if let Some(t) = &mut self.sculpt_t {
            t.mesh = norm;
            t.arc = arc;
        }
        self.touch();
        off
    }

    /// Hit on the sculpt target only: (world point, object-frame point).
    fn sculpt_hit(&mut self, rect: Rect, p: Pos2, id: u64) -> Option<(DVec3, DVec3)> {
        let h = self.pick(rect, p)?;
        if self.entries[h.entry].id != id {
            return None;
        }
        let o = self.doc.find(id)?;
        Some((h.point, o.transform().inverse().transform_point3(h.point)))
    }

    fn sculpt_interact(&mut self, ui: &egui::Ui, rect: Rect, hovered: bool, pressed: bool, down: bool, pos: Option<Pos2>) -> bool {
        self.sculpt_ring = None;
        let Some(p) = pos.filter(|p| rect.contains(*p)) else {
            if !down {
                if let Some(t) = &mut self.sculpt_t {
                    t.last = None;
                    t.drag = None;
                }
            }
            return false;
        };
        // brush ring under the pointer
        if let Some(h) = self.pick(rect, p) {
            let e = &self.entries[h.entry];
            let (n, _) = e.mesh.tri_normal_area(h.tri as usize);
            self.sculpt_ring = Some((h.point, n));
        }
        let stroking = self.sculpt_t.as_ref().is_some_and(|t| t.last.is_some() || t.drag.is_some());
        if pressed && hovered && !stroking {
            let Some(h) = self.pick(rect, p) else { return false };
            let id = self.entries[h.entry].id;
            if !self.sculpt_begin(id) {
                return false;
            }
            self.selection = vec![id];
            let Some((w, local)) = self.sculpt_hit(rect, p, id) else { return false };
            let brush = self.brush;
            if brush.mode == crate::sculpt::Mode::Drag {
                let o = self.doc.find(id).cloned().unwrap();
                let t = self.sculpt_t.as_ref().unwrap();
                let start_mesh = crate::sculpt::prepare_drag(&t.mesh, local, &brush);
                let (_, rd) = self.camera.ray(rect, p);
                if let Some(t) = &mut self.sculpt_t {
                    t.drag = Some(SculptDrag { start_obj: o, start_mesh, grab: local, grab_w: w, plane_n: rd });
                }
            } else {
                let mesh = crate::sculpt::dab(&self.sculpt_t.as_ref().unwrap().mesh, local, &brush);
                let base = self.doc.find(id).cloned().unwrap();
                let off = self.sculpt_store(&base, mesh);
                if let Some(t) = &mut self.sculpt_t {
                    t.last = Some(local - off);
                }
            }
            ui.ctx().request_repaint();
            return true;
        }
        if !down {
            if let Some(t) = &mut self.sculpt_t {
                t.last = None;
                t.drag = None;
            }
            return false;
        }
        let Some(t) = &self.sculpt_t else { return false };
        let id = t.id;
        let brush = self.brush;
        if let Some(d) = &t.drag {
            // move the grabbed spot with the pointer, on a plane facing the camera
            let (ro, rd) = self.camera.ray(rect, p);
            let den = rd.dot(d.plane_n);
            if den.abs() < 1e-9 {
                return true;
            }
            let s = (d.grab_w - ro).dot(d.plane_n) / den;
            let wp = ro + rd * s;
            let delta_w = wp - d.grab_w;
            let delta = d.start_obj.transform().inverse().transform_vector3(delta_w);
            let mesh = crate::sculpt::drag(&d.start_mesh, d.grab, delta, &brush);
            let base = d.start_obj.clone();
            let keep = SculptDrag { start_obj: base.clone(), start_mesh: d.start_mesh.clone(), grab: d.grab, grab_w: d.grab_w, plane_n: d.plane_n };
            self.sculpt_store(&base, mesh);
            if let Some(t) = &mut self.sculpt_t {
                t.drag = Some(keep);
            }
            ui.ctx().request_repaint();
            return true;
        }
        let Some(last) = t.last else { return false };
        let Some((_, local)) = self.sculpt_hit(rect, p, id) else { return true };
        if local.distance(last) < (brush.radius * 0.25).max(0.3) {
            return true;
        }
        // dabs evenly spaced from the last one to here
        let steps = ((local.distance(last) / (brush.radius * 0.25).max(0.3)).ceil() as usize).clamp(1, 8);
        let mut mesh = self.sculpt_t.as_ref().unwrap().mesh.clone();
        for k in 1..=steps {
            let q = last.lerp(local, k as f64 / steps as f64);
            mesh = crate::sculpt::dab(&mesh, q, &brush);
        }
        let base = self.doc.find(id).cloned().unwrap();
        let off = self.sculpt_store(&base, mesh);
        if let Some(t) = &mut self.sculpt_t {
            t.last = Some(local - off);
        }
        ui.ctx().request_repaint();
        true
    }

    fn sculpt_panel(&mut self, ui: &mut egui::Ui) {
        crate::theme::section(ui, "Sculpt");
        ui.label("Click and drag on a part to shape its surface. Your part turns into a mesh the first time you sculpt it.");
        for (m, name, tip) in crate::sculpt::Mode::ALL {
            ui.horizontal(|ui| {
                ui.radio_value(&mut self.brush.mode, m, name);
                ui.label(RichText::new(tip).small().weak());
            });
        }
        ui.add(egui::Slider::new(&mut self.brush.radius, 1.0..=40.0).text("brush size (mm)"));
        ui.add(egui::Slider::new(&mut self.brush.strength, 0.05..=1.0).text("strength"));
        ui.checkbox(&mut self.brush.mirror, "Mirror left ↔ right").on_hover_text("Do the same on the other side of the part — for faces, animals, anything symmetrical");
        ui.label(RichText::new("[ and ] change the brush size. Ctrl+Z (Cmd+Z) undoes a whole stroke.").small().weak());
        if let Some(t) = &self.sculpt_t {
            if self.selection.contains(&t.id) {
                ui.label(RichText::new(format!("{} triangles", t.mesh.tris.len())).small().weak());
                if t.mesh.tris.len() >= crate::sculpt::MAX_TRIS {
                    ui.colored_label(Color32::from_rgb(240, 170, 60), "Detail limit reached — use a bigger brush for more shaping.");
                }
            }
        }
    }

    // ---------------------------------------------------------- raise / sink

    fn raise_plane_point(&self, rect: Rect, p: Pos2) -> Option<DVec2> {
        let f = self.raise.face.as_ref()?;
        let (ro, rd) = self.camera.ray(rect, p);
        let den = rd.dot(f.n);
        if den.abs() < 1e-9 {
            return None;
        }
        let s = (f.origin - ro).dot(f.n) / den;
        let w = ro + rd * s - f.origin;
        Some(DVec2::new(w.dot(f.u), w.dot(f.v)))
    }

    fn raise_world(&self, q: DVec2, h: f64) -> DVec3 {
        let f = self.raise.face.as_ref().unwrap();
        f.origin + f.u * q.x + f.v * q.y + f.n * h
    }

    fn raise_shape_pts(shape: RaiseShape, a: DVec2, b: DVec2) -> Vec<DVec2> {
        match shape {
            RaiseShape::Circle => {
                let r = a.distance(b);
                (0..48).map(|k| a + DVec2::from_angle(k as f64 * std::f64::consts::TAU / 48.0) * r).collect()
            }
            _ => vec![a, DVec2::new(b.x, a.y), b, DVec2::new(a.x, b.y)],
        }
    }

    fn raise_interact(&mut self, ui: &egui::Ui, rect: Rect, hovered: bool, pressed: bool, down: bool, pos: Option<Pos2>) -> bool {
        let Some(p) = pos.filter(|p| rect.contains(*p)) else { return self.raise.drag_from.is_some() };
        if self.raise.done {
            return false;
        }
        if pressed && hovered {
            if self.raise.face.is_none() {
                let Some(h) = self.pick(rect, p) else { return false };
                let e = &self.entries[h.entry];
                let id = e.id;
                if self.doc.find(id).map(|o| o.locked).unwrap_or(true) {
                    self.status = "That part is locked.".into();
                    return false;
                }
                let (n, _) = e.mesh.tri_normal_area(h.tri as usize);
                let up = if n.z.abs() < 0.9 { DVec3::Z } else { DVec3::Y };
                let u = up.cross(n).normalize();
                let v = n.cross(u);
                self.raise.face = Some(RaiseFace { id, origin: h.point, n, u, v });
                self.raise.pts.clear();
                self.selection = vec![id];
            }
            let Some(q) = self.raise_plane_point(rect, p) else { return true };
            match self.raise.shape {
                RaiseShape::Draw => {
                    let close = self.raise.pts.len() >= 3 && {
                        let first = self.raise_world(self.raise.pts[0], 0.0);
                        self.camera.project(rect, first).is_some_and(|s| s.distance(p) < 10.0)
                    };
                    if close {
                        self.raise_finish();
                    } else {
                        self.raise.pts.push(q);
                    }
                }
                _ => {
                    self.raise.drag_from = Some(q);
                    self.raise.pts = Self::raise_shape_pts(self.raise.shape, q, q);
                }
            }
            ui.ctx().request_repaint();
            return true;
        }
        if let Some(a) = self.raise.drag_from {
            if let Some(q) = self.raise_plane_point(rect, p) {
                self.raise.pts = Self::raise_shape_pts(self.raise.shape, a, q);
            }
            if !down {
                self.raise.drag_from = None;
                self.raise_finish();
            }
            ui.ctx().request_repaint();
            return true;
        }
        self.raise.face.is_some()
    }

    fn raise_finish(&mut self) {
        let pts = &self.raise.pts;
        let (mut mn, mut mx) = (DVec2::splat(f64::MAX), DVec2::splat(f64::MIN));
        for q in pts {
            mn = mn.min(*q);
            mx = mx.max(*q);
        }
        if pts.len() < 3 || (mx - mn).min_element() < 0.5 {
            self.status = "That area is too small — drag out a bigger shape.".into();
            self.raise.pts.clear();
            if self.raise.shape != RaiseShape::Draw {
                self.raise.face = None;
            }
            return;
        }
        self.raise.done = true;
        self.status = "Set the height in the panel on the right (negative sinks it in), then Apply.".into();
    }

    fn raise_cancel(&mut self) {
        let shape = self.raise.shape;
        let h = self.raise.height;
        self.raise = RaiseState { shape, height: h, ..Default::default() };
    }

    fn raise_apply(&mut self) {
        let Some(f) = self.raise.face.clone() else { return };
        let h = self.raise.height;
        if h.abs() < 0.05 {
            self.status = "Set a height first.".into();
            return;
        }
        let Some(target) = self.doc.find(f.id).cloned() else { return };
        let (mut mn, mut mx) = (DVec2::splat(f64::MAX), DVec2::splat(f64::MIN));
        for q in &self.raise.pts {
            mn = mn.min(*q);
            mx = mx.max(*q);
        }
        let c = (mn + mx) / 2.0;
        let pts: Vec<[f64; 2]> = self.raise.pts.iter().map(|q| [q.x - c.x, q.y - c.y]).collect();
        if let Some(msg) = crate::sketch::problem(&pts, &vec![false; pts.len()], false) {
            self.status = format!("That outline won't work: {msg}");
            return;
        }
        // raised: from just under the surface up; sunk: from just above the surface down
        let (base_off, height) = if h > 0.0 { (-0.1, h + 0.1) } else { (h, -h + 0.3) };
        let shape = Shape::Sketch { pts: pts.clone(), round: vec![false; pts.len()], spin: false, height, sides: 64, wall: 0.0, floor: 0.0 };
        let size = crate::sketch::natural_size(&pts, &vec![false; pts.len()], false, height);
        let id = self.doc.alloc_id();
        let mut o = Object::new(id, if h > 0.0 { "Raised area" } else { "Sunk area" }, Kind::Shape(shape), size);
        o.hole = h < 0.0;
        o.color = target.color;
        let q = DQuat::from_mat3(&DMat3::from_cols(f.u, f.v, f.n));
        let (z, y, x) = q.to_euler(EulerRot::ZYX);
        o.rot = DVec3::new(x.to_degrees(), y.to_degrees(), z.to_degrees());
        let base = f.origin + f.u * c.x + f.v * c.y + f.n * base_off;
        let half = DVec3::new(0.0, 0.0, size.z * 0.5);
        o.pos = base - half + o.rotation() * half;
        self.doc.objects.push(o);
        let name = target.name.clone();
        let gid = self.doc.group(&[f.id, id], &mut self.cache);
        if let Some(g) = gid.and_then(|g| self.doc.find_mut(g)) {
            g.name = name;
        }
        if let Some(g) = gid {
            self.selection = vec![g];
        }
        self.touch();
        self.status = format!("{} {:.1} mm. Ungroup to move or resize the area later.", if h > 0.0 { "Raised" } else { "Sunk" }, h.abs());
        self.raise_cancel();
    }

    fn raise_panel(&mut self, ui: &mut egui::Ui) {
        crate::theme::section(ui, "Raise / sink an area");
        ui.label("Pick a shape, then draw it on a flat face. Set the height and Apply — positive raises it, negative sinks it in. Crisp edges, exact millimetres.");
        ui.horizontal(|ui| {
            let busy = self.raise.face.is_some();
            ui.add_enabled_ui(!busy, |ui| {
                ui.selectable_value(&mut self.raise.shape, RaiseShape::Rect, "▭ Rectangle");
                ui.selectable_value(&mut self.raise.shape, RaiseShape::Circle, "◯ Circle");
                ui.selectable_value(&mut self.raise.shape, RaiseShape::Draw, "✏ Draw");
            });
        });
        let tip = match (self.raise.shape, self.raise.face.is_some(), self.raise.done) {
            (_, _, true) => "Outline ready.",
            (RaiseShape::Draw, true, false) => "Click to add corners; click the first corner again to finish.",
            (RaiseShape::Draw, false, false) => "Click on a face to start the outline.",
            (RaiseShape::Circle, _, _) => "Press on a face at the circle's centre and drag out.",
            _ => "Press on a face and drag out the rectangle.",
        };
        ui.label(RichText::new(tip).small().weak());
        ui.add(egui::Slider::new(&mut self.raise.height, -20.0..=20.0).step_by(0.1).text("height (mm)"));
        ui.horizontal(|ui| {
            if ui.add_enabled(self.raise.done, egui::Button::new(RichText::new("Apply").strong())).clicked() {
                self.raise_apply();
            }
            if ui.add_enabled(self.raise.face.is_some(), egui::Button::new("Cancel")).clicked() {
                self.raise_cancel();
            }
        });
        ui.label(RichText::new("The area becomes its own part grouped with yours, so you can Ungroup to move, resize or reshape it later.").small().weak());
    }

    /// Outline preview for raise/sink and the sculpt brush ring.
    fn draw_tool_overlays(&self, painter: &egui::Painter, rect: Rect) {
        let blue = Color32::from_rgb(90, 165, 255);
        if let Some((c, n)) = self.sculpt_ring {
            if self.tool == Tool::Sculpt {
                let up = if n.z.abs() < 0.9 { DVec3::Z } else { DVec3::Y };
                let u = up.cross(n).normalize();
                let v = n.cross(u);
                let r = self.brush.radius;
                let ring: Vec<Pos2> = (0..=48).filter_map(|k| self.camera.project(rect, c + (u * (k as f64 / 48.0 * std::f64::consts::TAU).cos() + v * (k as f64 / 48.0 * std::f64::consts::TAU).sin()) * r)).collect();
                painter.add(egui::Shape::line(ring, Stroke::new(1.5, Color32::from_white_alpha(200))));
                if let (Some(a), Some(b)) = (self.camera.project(rect, c), self.camera.project(rect, c + n * r * 0.5)) {
                    painter.line_segment([a, b], Stroke::new(1.5, blue));
                }
            }
        }
        if self.tool == Tool::Raise && self.raise.face.is_some() && !self.raise.pts.is_empty() {
            let h = if self.raise.done { self.raise.height } else { 0.0 };
            let ring = |hh: f64| -> Vec<Pos2> {
                let mut v: Vec<Pos2> = self.raise.pts.iter().filter_map(|q| self.camera.project(rect, self.raise_world(*q, hh))).collect();
                if (self.raise.done || self.raise.shape != RaiseShape::Draw) && !v.is_empty() {
                    v.push(v[0]);
                }
                v
            };
            painter.add(egui::Shape::line(ring(0.0), Stroke::new(2.0, blue)));
            for q in &self.raise.pts {
                if let Some(s) = self.camera.project(rect, self.raise_world(*q, 0.0)) {
                    if self.raise.shape == RaiseShape::Draw {
                        painter.circle_filled(s, 3.0, blue);
                    }
                }
            }
            if self.raise.done && h.abs() > 0.01 {
                let col = if h > 0.0 { Color32::from_rgb(120, 220, 140) } else { Color32::from_rgb(240, 120, 110) };
                painter.add(egui::Shape::line(ring(h), Stroke::new(1.5, col)));
                let n = self.raise.pts.len();
                let every = if self.raise.shape == RaiseShape::Circle { 6 } else { 1 };
                for (k, q) in self.raise.pts.iter().enumerate() {
                    if k % every == 0 || n < 8 {
                        if let (Some(a), Some(b)) = (self.camera.project(rect, self.raise_world(*q, 0.0)), self.camera.project(rect, self.raise_world(*q, h))) {
                            painter.line_segment([a, b], Stroke::new(1.0, col));
                        }
                    }
                }
            }
        }
    }

    // ---------------------------------------------------------- plates

    fn switch_plate(&mut self, to: usize) {
        if to == self.doc.plate {
            return;
        }
        self.doc.switch_plate(to);
        self.selection.clear();
        self.touch();
        self.status = format!("Now editing plate {}.", to + 1);
    }

    fn move_selection_to_plate(&mut self, to: usize) {
        let ids: Vec<u64> = self.selection.iter().copied().filter(|id| self.doc.find(*id).is_some_and(|o| !o.locked)).collect();
        if ids.is_empty() {
            return;
        }
        self.doc.move_to_plate(&ids, to);
        self.selection.clear();
        self.touch();
        self.status = format!("Moved {} object(s) to plate {}.", ids.len(), to + 1);
    }

    /// Plate tabs along the top-left of the viewport.
    fn plate_tabs(&mut self, ui: &mut egui::Ui, rect: Rect) {
        let n = self.doc.plate_count();
        // leave room for the view buttons on the right
        let avail = (rect.width() - 310.0).max(150.0);
        let area = Rect::from_min_size(rect.left_top() + Vec2::new(8.0, 8.0), Vec2::new(avail, 26.0));
        let mut go = None;
        let mut add = false;
        let mut remove = None;
        let count_of = |p: usize| if p == self.doc.plate { self.doc.objects.len() } else { self.doc.plates.get(p).map_or(0, |v| v.len()) };
        let compact = n as f32 * 86.0 + 70.0 > avail;
        ui.scope_builder(egui::UiBuilder::new().max_rect(area), |ui| {
            ui.horizontal(|ui| {
                if compact {
                    // too many plates for tabs: arrows and a list
                    let cur = self.doc.plate;
                    if ui.add_enabled(cur > 0, egui::Button::new("◀").small()).on_hover_text("Previous plate").clicked() {
                        go = Some(cur - 1);
                    }
                    egui::ComboBox::from_id_salt("plate_pick").selected_text(format!("Plate {} of {n}  ({})", cur + 1, count_of(cur))).width(150.0).show_ui(ui, |ui| {
                        for p in 0..n {
                            if ui.selectable_label(p == cur, format!("Plate {}  ({} parts)", p + 1, count_of(p))).clicked() {
                                go = Some(p);
                            }
                        }
                    });
                    if ui.add_enabled(cur + 1 < n, egui::Button::new("▶").small()).on_hover_text("Next plate").clicked() {
                        go = Some(cur + 1);
                    }
                } else {
                    for p in 0..n {
                        let count = count_of(p);
                        let label = if n == 1 { "Plate 1".to_string() } else { format!("Plate {} ({count})", p + 1) };
                        let r = ui.selectable_label(p == self.doc.plate, label).on_hover_text("Each plate prints separately. Bambu Studio gets every plate in one file.");
                        if r.clicked() {
                            go = Some(p);
                        }
                        r.context_menu(|ui| {
                            if count == 0 && n > 1 {
                                if ui.button("Delete this empty plate").clicked() {
                                    remove = Some(p);
                                    ui.close();
                                }
                            } else {
                                ui.label("Only empty plates can be deleted.");
                            }
                        });
                    }
                }
                if ui.small_button("+ Plate").on_hover_text("Add another build plate").clicked() {
                    add = true;
                }
            });
        });
        if let Some(p) = go {
            self.switch_plate(p);
        }
        if add {
            let p = self.doc.add_plate();
            self.switch_plate(p);
        }
        if let Some(p) = remove {
            if self.doc.remove_plate(p) {
                self.selection.clear();
                self.touch();
                self.status = "Plate deleted.".into();
            }
        }
    }

    // ---------------------------------------------------------- doc helpers

    fn touch(&mut self) {
        self.edits += 1;
        self.changed = true;
        self.geometry_dirty = true;
        self.report = None;
        self.selected_issue = None;
    }

    fn commit_if_idle(&mut self, ctx: &egui::Context) {
        let busy = ctx.input(|i| i.pointer.any_down()) || ctx.egui_wants_keyboard_input() && ctx.input(|i| i.events.is_empty());
        if self.changed && !busy {
            let prev = std::mem::replace(&mut self.committed, self.doc.clone());
            self.undo.push(prev);
            if self.undo.len() > 200 {
                self.undo.remove(0);
            }
            self.redo.clear();
            self.changed = false;
        }
    }

    fn do_undo(&mut self) {
        if self.changed {
            let cur = std::mem::replace(&mut self.doc, self.committed.clone());
            self.redo.push(cur);
            self.changed = false;
        } else if let Some(prev) = self.undo.pop() {
            let cur = std::mem::replace(&mut self.doc, prev);
            self.redo.push(cur);
            self.committed = self.doc.clone();
        }
        self.after_history();
    }

    fn do_redo(&mut self) {
        if let Some(next) = self.redo.pop() {
            let cur = std::mem::replace(&mut self.doc, next);
            self.undo.push(cur);
            self.committed = self.doc.clone();
            self.changed = false;
        }
        self.after_history();
    }

    fn after_history(&mut self) {
        self.edits += 1;
        let ids: Vec<u64> = self.doc.objects.iter().map(|o| o.id).collect();
        self.selection.retain(|s| ids.contains(s));
        self.geometry_dirty = true;
        self.report = None;
    }

    fn selected(&self) -> Vec<&Object> {
        self.doc.objects.iter().filter(|o| self.selection.contains(&o.id)).collect()
    }

    fn world_bounds(&mut self, id: u64) -> Aabb {
        if !self.geometry_dirty {
            if let Some(e) = self.entries.iter().find(|e| e.id == id) {
                return e.mesh.bounds();
            }
        }
        match self.doc.find(id) {
            Some(o) => {
                let o = o.clone();
                self.cache.world_mesh(&o).bounds()
            }
            None => Aabb::empty(),
        }
    }

    fn selection_bounds(&mut self) -> Aabb {
        let ids = self.selection.clone();
        ids.iter().fold(Aabb::empty(), |b, &id| {
            let wb = self.world_bounds(id);
            b.union(&wb)
        })
    }

    // ---------------------------------------------------------- My Parts

    /// Mesh (centred, on z = 0) of what a Shapes-panel tile would add.
    fn ghost_mesh(&mut self, src: GhostSrc) -> Option<crate::mesh::Mesh> {
        match src {
            GhostSrc::Shape(i) => {
                let info = LIBRARY.get(i)?;
                let mut shape = (info.shape)();
                if let Some(g) = crate::settings::fit_gap() {
                    shape.apply_fit(g);
                }
                let mut size = shape.natural_size().unwrap_or(DVec3::from(info.default_size));
                if let Some(a) = shape.text_aspect() {
                    size.x = size.y * a;
                }
                Some(shape.generate(size))
            }
            GhostSrc::MyPart(i) => {
                let part = self.my_parts.as_ref()?.get(i)?.0.clone();
                let mut m = crate::mesh::Mesh::new();
                for o in part.objects.iter().filter(|o| o.visible && !o.hole) {
                    m.append(&self.cache.world_mesh(o));
                }
                let b = m.bounds();
                let off = DVec3::new(b.center().x, b.center().y, b.min.z);
                for v in &mut m.verts {
                    *v -= off;
                }
                Some(m)
            }
        }
    }

    /// Where a dragged-in part of this size would land under the pointer.
    fn drop_point(&mut self, rect: Rect, p: Pos2, size: DVec3, ignore: &[u64]) -> Option<DVec3> {
        let hit = self.pick(rect, p);
        let t = match &hit {
            Some(h) if !self.entries[h.entry].hole && !ignore.contains(&self.entries[h.entry].id) => Some(h.point),
            _ => {
                let (o, d) = self.camera.ray(rect, p);
                if d.z.abs() > 1e-6 && (-o.z / d.z) > 0.0 { Some(o + d * (-o.z / d.z)) } else { None }
            }
        }?;
        let (mut x, mut y) = (t.x, t.y);
        if self.snap > 0.0 {
            x = (x / self.snap).round() * self.snap;
            y = (y / self.snap).round() * self.snap;
        }
        let mut floor: f64 = 0.0;
        for (dx, dy) in [(0.0, 0.0), (-0.45, -0.45), (0.45, -0.45), (-0.45, 0.45), (0.45, 0.45)] {
            floor = floor.max(self.surface_below(x + dx * size.x, y + dy * size.y, ignore));
        }
        Some(DVec3::new(x, y, floor))
    }

    /// Show (or move, or clear) the drag preview.
    fn update_ghost(&mut self, src: Option<GhostSrc>, rect: Rect, pointer: Option<Pos2>) {
        let want = match (src, pointer) {
            (Some(s), Some(p)) => Some((s, p)),
            _ => None,
        };
        let Some((src, p)) = want else {
            if self.ghost.take().is_some() {
                self.rebuild_batches();
            }
            return;
        };
        let mesh = match &self.ghost {
            Some((s, m, _)) if *s == src => m.clone(),
            _ => match self.ghost_mesh(src) {
                Some(m) => Arc::new(m),
                None => return,
            },
        };
        let size = mesh.bounds().size();
        let Some(at) = self.drop_point(rect, p, size, &[]) else { return };
        let moved = !matches!(&self.ghost, Some((s, _, q)) if *s == src && q.distance(at) < 1e-6);
        self.ghost = Some((src, mesh, at));
        if moved {
            self.rebuild_batches();
        }
    }

    fn add_my_part_at(&mut self, idx: usize, rect: Rect, p: Pos2) {
        self.add_my_part(idx);
        let Some(&id) = self.selection.first() else { return };
        let b = match self.doc.find(id) {
            Some(o) => self.cache.world_mesh(&o.clone()).bounds(),
            None => return,
        };
        let Some(at) = self.drop_point(rect, p, b.size(), &[id]) else { return };
        if let Some(o) = self.doc.find_mut(id) {
            // the part's footprint centre should land on the pointer
            let shift = DVec3::new(at.x - b.center().x, at.y - b.center().y, at.z - b.min.z);
            o.pos += shift;
        }
        self.touch();
    }

    fn load_my_parts(&mut self, ctx: &egui::Context) {
        let mut out = vec![];
        for p in crate::my_parts::list() {
            let px = crate::my_parts::thumbnail(&p, &mut self.cache);
            let img = egui::ColorImage::from_rgba_premultiplied([crate::thumbs::THUMB, crate::thumbs::THUMB], &px);
            let tex = ctx.load_texture(format!("mypart-{}", p.path.display()), img, egui::TextureOptions::LINEAR);
            out.push((p, tex));
        }
        self.my_parts = Some(out);
    }

    /// Save the selection as a reusable part.
    fn save_selection_as_part(&mut self, name: &str, category: &str) {
        let b = self.selection_bounds();
        if b.is_empty() {
            return;
        }
        let off = DVec3::new(b.center().x, b.center().y, b.min.z);
        let mut objects: Vec<Object> = self.selection.iter().filter_map(|id| self.doc.find(*id).cloned()).collect();
        for o in &mut objects {
            o.pos -= off;
            o.locked = false;
        }
        // keep only the filaments the part uses, numbered from 0
        let mut used: Vec<u8> = objects.iter().flat_map(crate::scene::used_colors).collect();
        used.sort_unstable();
        used.dedup();
        used.retain(|c| (*c as usize) < self.doc.filaments.len());
        for o in &mut objects {
            crate::scene::map_colors(o, &|c| used.iter().position(|u| *u == c).unwrap_or(0) as u8);
        }
        let filaments = used.iter().map(|c| self.doc.filaments[*c as usize].clone()).collect();
        let part = crate::my_parts::MyPart { name: name.trim().to_string(), saved: String::new(), filaments, objects, category: category.to_string(), path: Default::default() };
        match crate::my_parts::save(&part) {
            Ok(_) => {
                self.status = format!("Saved \"{}\" to My Parts — it's at the top of the Shapes panel.", part.name);
                self.my_parts = None;
            }
            Err(e) => self.status = format!("Couldn't save the part: {e}"),
        }
    }

    fn add_my_part(&mut self, idx: usize) {
        let Some(parts) = &self.my_parts else { return };
        let Some((part, _)) = parts.get(idx) else { return };
        let part = part.clone();
        let map = crate::my_parts::color_map(&part, &self.doc.filaments);
        let mut objs = part.objects.clone();
        let mut size = Aabb::empty();
        for o in &mut objs {
            crate::scene::map_colors(o, &|c| map.get(c as usize).copied().unwrap_or(0));
            crate::scene::renumber(o, &mut self.doc);
            size = size.union(&self.cache.world_mesh(o).bounds());
        }
        let spot = self.free_spot(size.size());
        let ids: Vec<u64> = objs.iter().map(|o| o.id).collect();
        for mut o in objs {
            o.pos += DVec3::new(spot.x, spot.y, 0.0);
            self.doc.objects.push(o);
        }
        let id = if ids.len() > 1 { self.doc.group(&ids, &mut self.cache) } else { ids.first().copied() };
        if let Some(id) = id {
            if let Some(o) = self.doc.find_mut(id) {
                o.name = part.name.clone();
            }
            self.selection = vec![id];
        }
        self.touch();
        self.status = format!("Added {}. Resize it with W, D and H (tick Keep proportions to scale it evenly).", part.name);
    }

    fn my_parts_windows(&mut self, ctx: &egui::Context) {
        let mut new_cat_for_save = false;
        if let Some(name) = &mut self.save_part {
            let mut open = true;
            let mut go = false;
            egui::Window::new("Save to My Parts").open(&mut open).collapsible(false).resizable(false).show(ctx, |ui| {
                ui.label("Name");
                let r = ui.add(egui::TextEdit::singleline(name).desired_width(240.0));
                r.request_focus();
                if r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                    go = true;
                }
                let cats: Vec<String> = crate::my_parts::categories().into_iter().map(|c| c.name).collect();
                ui.horizontal(|ui| {
                    ui.label("Category");
                    let shown = if self.save_part_cat.is_empty() { "Unsorted".to_string() } else { self.save_part_cat.clone() };
                    egui::ComboBox::from_id_salt("save_cat").selected_text(shown).width(150.0).show_ui(ui, |ui| {
                        ui.selectable_value(&mut self.save_part_cat, String::new(), "Unsorted");
                        for c in &cats {
                            ui.selectable_value(&mut self.save_part_cat, c.clone(), c);
                        }
                    });
                    if ui.small_button("+ New…").on_hover_text("Make a new category for this part").clicked() {
                        new_cat_for_save = true;
                    }
                });
                ui.label(RichText::new("Saves the selected parts with their colours and settings. A part with the same name is replaced.").small().weak());
                if ui.add_enabled(!name.trim().is_empty(), egui::Button::new(RichText::new("Save").strong())).clicked() {
                    go = true;
                }
            });
            if go && !name.trim().is_empty() {
                let n = name.clone();
                self.save_part = None;
                let c = self.save_part_cat.clone();
                self.save_selection_as_part(&n, &c);
            } else if !open {
                self.save_part = None;
            }
        }
        if new_cat_for_save {
            self.new_cat = Some((String::new(), NewCatThen::ForSave));
        }
        self.category_windows(ctx);
        if let Some((idx, name)) = &mut self.rename_part {
            let mut open = true;
            let mut go = false;
            egui::Window::new("Rename part").open(&mut open).collapsible(false).resizable(false).show(ctx, |ui| {
                let r = ui.add(egui::TextEdit::singleline(name).desired_width(240.0));
                r.request_focus();
                if (r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter))) || ui.button("Rename").clicked() {
                    go = true;
                }
            });
            if go {
                let (i, n) = (*idx, name.clone());
                self.rename_part = None;
                if let Some((p, _)) = self.my_parts.as_ref().and_then(|v| v.get(i)) {
                    if let Err(e) = crate::my_parts::rename(p, &n) {
                        self.status = e;
                    }
                }
                self.my_parts = None;
            } else if !open {
                self.rename_part = None;
            }
        }
    }

    pub fn add_shape(&mut self, info_idx: usize) {
        let info = &LIBRARY[info_idx];
        let mut shape = (info.shape)();
        if let Some(g) = crate::settings::fit_gap() {
            shape.apply_fit(g);
        }
        let mut size = shape.natural_size().unwrap_or(DVec3::from(info.default_size));
        if let Some(a) = shape.text_aspect() {
            size.x = size.y * a;
        }
        let id = self.doc.alloc_id();
        let mut o = Object::new(id, info.name, Kind::Shape(shape), size);
        o.color = (self.doc.objects.len() % self.doc.filaments.len().max(1)) as u8;
        o.pos = self.free_spot(size);
        let is_container = matches!(o.kind, Kind::Shape(Shape::Container { .. }));
        let is_jar = matches!(o.kind, Kind::Shape(Shape::Jar { .. }));
        let (cw, cpos) = (o.size, o.pos);
        self.doc.objects.push(o);
        self.selection = vec![id];
        if is_container {
            let lid_id = self.doc.alloc_id();
            let mut l = Object::new(lid_id, "Lid", Kind::Shape({
                let mut l = Shape::Lid { wall: 2.0, lip: 4.0, clearance: 0.25, radius: 4.0 };
                if let Some(g) = crate::settings::fit_gap() {
                    l.apply_fit(g);
                }
                l
            }), DVec3::new(cw.x, cw.y, 6.0));
            l.pos = cpos + DVec3::new(0.0, cw.y + 8.0, 0.0);
            l.color = 0;
            self.doc.objects.push(l);
            self.selection.push(lid_id);
        }
        if is_jar {
            let cap_id = self.doc.alloc_id();
            let cs = crate::parts::jar_cap_size(cw.x, cw.z);
            let mut c = Object::new(cap_id, "Jar cap", Kind::Shape({
                let mut c = Shape::JarCap { clearance: 0.4 };
                if let Some(g) = crate::settings::fit_gap() {
                    c.apply_fit(g);
                }
                c
            }), cs);
            c.pos = cpos + DVec3::new(cw.x / 2.0 + cs.x / 2.0 + 8.0, 0.0, 0.0);
            c.color = 0;
            self.doc.objects.push(c);
            self.selection.push(cap_id);
        }
        self.touch();
        self.status = format!("Added {}.", info.name);
    }

    fn delete_selection(&mut self) {
        let sel = self.selection.clone();
        self.doc.objects.retain(|o| !sel.contains(&o.id) || o.locked);
        self.selection.clear();
        self.touch();
    }

    fn copy(&mut self) {
        self.clipboard = self.selected().into_iter().cloned().collect();
        self.status = format!("Copied {} object(s).", self.clipboard.len());
    }

    fn paste(&mut self, offset: DVec3) {
        if self.clipboard.is_empty() {
            return;
        }
        let mut new = vec![];
        for o in self.clipboard.clone() {
            let mut o = o;
            o.id = self.doc.alloc_id();
            o.pos += offset;
            o.locked = false;
            new.push(o.id);
            self.doc.objects.push(o);
        }
        self.selection = new;
        self.touch();
    }

    fn duplicate(&mut self) {
        self.copy();
        self.paste(DVec3::new(self.snap.max(1.0) * 5.0, self.snap.max(1.0) * 5.0, 0.0));
    }

    fn set_hole(&mut self, hole: bool) {
        for id in self.selection.clone() {
            if let Some(o) = self.doc.find_mut(id) {
                o.hole = hole;
            }
        }
        self.touch();
    }

    fn group(&mut self) {
        let sel = self.selection.clone();
        if sel.len() < 2 {
            self.status = "Select two or more objects to group (Shift-click to add).".into();
            return;
        }
        if let Some(id) = self.doc.group(&sel, &mut self.cache) {
            self.selection = vec![id];
            let warn = self.cache.warnings.values().flatten().cloned().collect::<Vec<_>>();
            self.status = if warn.is_empty() { "Grouped.".into() } else { format!("Grouped with warnings: {}", warn.join("; ")) };
            self.touch();
        }
    }

    fn ungroup(&mut self) {
        let mut new = vec![];
        for id in self.selection.clone() {
            new.extend(self.doc.ungroup(id, &mut self.cache));
        }
        if !new.is_empty() {
            self.selection = new;
            self.touch();
        }
    }

    fn drop_to_bed(&mut self) {
        for id in self.selection.clone() {
            let b = self.world_bounds(id);
            if let Some(o) = self.doc.find_mut(id) {
                o.pos.z -= b.min.z;
            }
        }
        self.touch();
    }

    fn center_on_bed(&mut self) {
        let b = self.selection_bounds();
        if b.is_empty() {
            return;
        }
        let d = DVec3::new(-b.center().x, -b.center().y, -b.min.z);
        for id in self.selection.clone() {
            if let Some(o) = self.doc.find_mut(id) {
                o.pos += d;
            }
        }
        self.touch();
    }

    fn mirror(&mut self, axis: usize) {
        for id in self.selection.clone() {
            if let Some(o) = self.doc.find_mut(id) {
                o.mirror[axis] = !o.mirror[axis];
            }
        }
        self.touch();
    }

    fn rotate_sel(&mut self, axis: DVec3, deg: f64) {
        let q = DQuat::from_axis_angle(axis, deg.to_radians());
        let b = self.selection_bounds();
        let pivot = b.center();
        let multi = self.selection.len() > 1;
        for id in self.selection.clone() {
            if let Some(o) = self.doc.find_mut(id) {
                let half = DVec3::new(0.0, 0.0, o.size.z / 2.0);
                let c = o.pos + half;
                let nc = if multi { pivot + q * (c - pivot) } else { c };
                o.set_rotation(q * o.rotation());
                o.pos = nc - half;
            }
        }
        self.touch();
    }

    fn align(&mut self, axis: usize, mode: i32) {
        let b = self.selection_bounds();
        let target = match mode { -1 => b.min[axis], 0 => b.center()[axis], _ => b.max[axis] };
        for id in self.selection.clone() {
            let ob = self.world_bounds(id);
            let cur = match mode { -1 => ob.min[axis], 0 => ob.center()[axis], _ => ob.max[axis] };
            if let Some(o) = self.doc.find_mut(id) {
                o.pos[axis] += target - cur;
            }
        }
        self.touch();
    }

    fn arrange(&mut self) {
        let bed = self.doc.printer.bed_multi;
        let gap = 5.0;
        let ids: Vec<u64> = self.doc.objects.iter().filter(|o| o.visible && !o.hole).map(|o| o.id).collect();
        let mut items: Vec<(u64, Aabb)> = ids.iter().map(|&id| (id, self.world_bounds(id))).collect();
        items.sort_by(|a, b| b.1.size().y.partial_cmp(&a.1.size().y).unwrap());
        let (mut x, mut y, mut row_h) = (-bed[0] / 2.0, -bed[1] / 2.0, 0.0f64);
        for (id, b) in items {
            let s = b.size();
            if x + s.x > bed[0] / 2.0 && x > -bed[0] / 2.0 {
                x = -bed[0] / 2.0;
                y += row_h + gap;
                row_h = 0.0;
            }
            let d = DVec3::new(x + s.x / 2.0 - b.center().x, y + s.y / 2.0 - b.center().y, -b.min.z);
            if let Some(o) = self.doc.find_mut(id) {
                o.pos += d;
            }
            x += s.x + gap;
            row_h = row_h.max(s.y);
        }
        // centre the whole layout
        let all: Vec<u64> = self.doc.objects.iter().filter(|o| o.visible && !o.hole).map(|o| o.id).collect();
        let tb = all.iter().fold(Aabb::empty(), |acc, &id| {
            let b = self.world_bounds(id);
            acc.union(&b)
        });
        if !tb.is_empty() {
            for id in all {
                if let Some(o) = self.doc.find_mut(id) {
                    o.pos.x -= tb.center().x;
                    o.pos.y -= tb.center().y;
                }
            }
        }
        self.touch();
        self.status = "Arranged all parts on the plate.".into();
    }

    /// Arrange this plate's parts, and move any that don't fit onto new plates after it.
    /// Returns how many parts were moved to other plates.
    fn spread_over_plates(&mut self) -> usize {
        let bed = self.doc.printer.bed_multi;
        let ids: Vec<u64> = self.doc.objects.iter().filter(|o| o.visible && !o.hole).map(|o| o.id).collect();
        let bs: Vec<Aabb> = ids.iter().map(|&id| self.world_bounds(id)).collect();
        let sizes: Vec<DVec2> = bs.iter().map(|b| DVec2::new(b.size().x, b.size().y)).collect();
        let spots = crate::bigprint::pack(&sizes, DVec2::new(bed[0], bed[1]), 6.0);
        let needed = spots.iter().map(|s| s.0).max().unwrap_or(0) + 1;
        if needed <= 1 {
            self.arrange();
            return 0;
        }
        let first_new = self.doc.plate_count();
        for _ in 1..needed {
            self.doc.add_plate();
        }
        let mut moved = 0;
        for ((&id, b), (plate, x, y)) in ids.iter().zip(&bs).zip(spots) {
            let d = DVec3::new(x + b.size().x / 2.0 - b.center().x, y + b.size().y / 2.0 - b.center().y, -b.min.z);
            if let Some(o) = self.doc.find_mut(id) {
                o.pos += d;
            }
            if plate > 0 {
                if let Some(i) = self.doc.objects.iter().position(|o| o.id == id) {
                    let ob = self.doc.objects.remove(i);
                    let idx = first_new + plate - 1;
                    if self.doc.plates.len() <= idx {
                        self.doc.plates.resize(idx + 1, vec![]);
                    }
                    self.doc.plates[idx].push(ob);
                    moved += 1;
                }
            }
        }
        self.selection.retain(|id| self.doc.find(*id).is_some());
        self.touch();
        moved
    }

    fn make_array(&mut self) {
        let base: Vec<Object> = self.selected().into_iter().cloned().collect();
        if base.is_empty() {
            return;
        }
        let pivot = self.selection_bounds().center();
        let mut new = vec![];
        for k in 1..self.array_count.max(2) {
            for o in &base {
                let mut c = o.clone();
                c.id = self.doc.alloc_id();
                c.locked = false;
                if self.array_circular {
                    let ang = self.array_radius_angle / self.array_count as f64 * k as f64;
                    let q = DQuat::from_rotation_z(ang.to_radians());
                    let half = DVec3::new(0.0, 0.0, c.size.z / 2.0);
                    let cc = c.pos + half;
                    let centre = DVec3::new(pivot.x + self.array_offset.x, pivot.y + self.array_offset.y, cc.z);
                    c.pos = centre + q * (cc - centre) - half;
                    c.set_rotation(q * c.rotation());
                } else {
                    c.pos += self.array_offset * k as f64;
                }
                new.push(c.id);
                self.doc.objects.push(c);
            }
        }
        self.selection.extend(new);
        self.touch();
    }

    /// Convert a selected object into a finely subdivided mesh so paint can follow detail.
    fn refine_for_paint(&mut self) {
        let Some(&id) = self.selection.first() else { return };
        let Some(o) = self.doc.find(id).cloned() else { return };
        let mut m = (*self.cache.base_mesh(&o)).clone();
        if let Some(p) = &o.paint {
            if p.len() == m.colors.len() {
                for (c, &pc) in m.colors.iter_mut().zip(p) {
                    if pc != NO_COLOR {
                        *c = pc;
                    }
                }
            }
        }
        let r = m.subdivide(self.refine_mm.max(0.2), 3_000_000);
        let n = r.tris.len();
        if let Some(o) = self.doc.find_mut(id) {
            o.kind = Kind::Mesh(Arc::new(r));
            o.paint = None;
        }
        self.status = format!("Refined to {n} triangles for painting (shape is now a mesh; size/position still editable).");
        self.touch();
    }

    fn repair_selection(&mut self) {
        for id in self.selection.clone() {
            let Some(o) = self.doc.find(id).cloned() else { continue };
            let m = self.cache.colored_mesh(&o);
            let (r, st) = m.repair(1e-4);
            let (nm, size, _off) = normalize_mesh(r);
            if let Some(o) = self.doc.find_mut(id) {
                o.kind = Kind::Mesh(Arc::new(nm));
                o.size = size;
                o.paint = None;
            }
            self.status = format!(
                "Repair: welded {} vertices, removed {} bad faces, flipped {}, closed {} holes.",
                st.welded, st.removed_faces, st.flipped_faces, st.holes_filled
            );
        }
        self.touch();
    }

    // ---------------------------------------------------------- files

    fn new_doc(&mut self) {
        self.doc = Document::default();
        self.committed = self.doc.clone();
        self.undo.clear();
        self.redo.clear();
        self.selection.clear();
        self.file = None;
        self.geometry_dirty = true;
        self.report = None;
        self.edits = 0;
        self.saved_edits = 0;
    }

    fn clear_autosave(&mut self) {
        if let Some(p) = crate::settings::autosave_path() {
            let _ = std::fs::remove_file(p);
        }
    }

    /// Re-orient every free-standing part for printing: best face down, on the plate,
    /// spread out on the bed.
    /// Lids and jar caps sitting on their box/jar would print fused to it: move each one
    /// (with anything sitting on it, like raised text) onto the plate beside it.
    fn separate_lids(&mut self) -> Vec<String> {
        fn has_lid(o: &Object) -> (bool, bool) {
            match &o.kind {
                Kind::Shape(Shape::Lid { .. } | Shape::JarCap { .. }) => (true, false),
                Kind::Shape(Shape::Container { .. } | Shape::Jar { .. }) => (false, true),
                Kind::Group { children, .. } => children.iter().map(has_lid).fold((false, false), |a, b| (a.0 || b.0, a.1 || b.1)),
                _ => (false, false),
            }
        }
        let mut out = vec![];
        let lids: Vec<u64> = self.doc.objects.iter().filter(|o| o.visible && !o.hole && !o.locked).filter(|o| has_lid(o) == (true, false)).map(|o| o.id).collect();
        for id in lids {
            let b = self.world_bounds(id);
            if b.min.z < 0.5 {
                continue;
            }
            // things resting on the lid travel with it
            let riders: Vec<u64> = self
                .doc
                .objects
                .iter()
                .filter(|o| o.id != id && o.visible)
                .map(|o| o.id)
                .collect::<Vec<_>>()
                .into_iter()
                .filter(|&r| {
                    let rb = self.world_bounds(r);
                    rb.min.z >= b.max.z - 0.5 - (b.max.z - b.min.z) && rb.min.z > b.min.z + 0.1 && rb.min.x < b.max.x && rb.max.x > b.min.x && rb.min.y < b.max.y && rb.max.y > b.min.y
                })
                .collect();
            let mut all = b;
            for &r in &riders {
                let rb = self.world_bounds(r);
                all.min = all.min.min(rb.min);
                all.max = all.max.max(rb.max);
            }
            let size = all.max - all.min;
            // look for room beside it, temporarily ignoring the lid group itself
            let moving: Vec<u64> = std::iter::once(id).chain(riders.iter().copied()).collect();
            let used: Vec<Aabb> = self.doc.objects.clone().iter().filter(|o| o.visible && !moving.contains(&o.id)).map(|o| self.cache.world_mesh(o).bounds()).collect();
            let mut x = all.max.x + 10.0 + size.x / 2.0;
            let cy = (all.min.y + all.max.y) / 2.0;
            for _ in 0..60 {
                let cand = Aabb { min: DVec3::new(x - size.x / 2.0, cy - size.y / 2.0, 0.0), max: DVec3::new(x + size.x / 2.0, cy + size.y / 2.0, size.z) };
                if !used.iter().any(|u| u.overlaps(&cand, -2.0)) {
                    break;
                }
                x += 10.0;
            }
            let delta = DVec3::new(x - (all.min.x + all.max.x) / 2.0, 0.0, -b.min.z);
            for m in &moving {
                if let Some(o) = self.doc.find_mut(*m) {
                    o.pos += delta;
                }
            }
            let name = self.doc.find(id).map(|o| o.name.clone()).unwrap_or_default();
            out.push(format!("Moved '{name}' off its box onto the plate beside it, so they print as separate pieces."));
        }
        out
    }

    fn make_printable(&mut self) {
        let mut lines = self.separate_lids();
        let ids: Vec<u64> = self.doc.objects.iter().filter(|o| o.visible && !o.hole && !o.locked).map(|o| o.id).collect();
        let bounds: Vec<Aabb> = ids.iter().map(|&id| self.world_bounds(id)).collect();
        let resting = crate::check::resting_on(&bounds);
        let deg = self.overhang_deg;
        for (k, &id) in ids.iter().enumerate() {
            if resting[k].is_some() {
                continue; // stacked parts stay with what they sit on
            }
            let Some(o) = self.doc.find(id).cloned() else { continue };
            if matches!(o.kind, Kind::Shape(Shape::Lid { .. } | Shape::JarCap { .. })) {
                continue; // lids and caps are already modelled the way they print
            }
            let wm = self.cache.world_mesh(&o);
            let c = wm.bounds().center();
            // candidate "down" directions: the 6 axes + the 3 biggest flat faces
            let mut dirs: Vec<DVec3> = vec![DVec3::NEG_Z, DVec3::Z, DVec3::X, DVec3::NEG_X, DVec3::Y, DVec3::NEG_Y];
            let mut by_n: HashMap<(i32, i32, i32), (DVec3, f64)> = HashMap::new();
            for t in 0..wm.tris.len() {
                let (n, a) = wm.tri_normal_area(t);
                let key = ((n.x * 20.0).round() as i32, (n.y * 20.0).round() as i32, (n.z * 20.0).round() as i32);
                let e = by_n.entry(key).or_insert((DVec3::ZERO, 0.0));
                e.0 += n * a;
                e.1 += a;
            }
            let mut faces: Vec<(DVec3, f64)> = by_n.into_values().collect();
            faces.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap());
            dirs.extend(faces.iter().take(3).map(|f| f.0.normalize_or_zero()).filter(|d| d.length() > 0.5));
            let score = |q: DQuat| -> (f64, f64, f64) {
                let pts: Vec<DVec3> = wm.verts.iter().map(|v| q * (*v - c)).collect();
                let minz = pts.iter().map(|p| p.z).fold(f64::INFINITY, f64::min);
                let maxz = pts.iter().map(|p| p.z).fold(f64::NEG_INFINITY, f64::max);
                let (mut contact, mut over) = (0.0, 0.0);
                let lim = (90.0 - deg).to_radians().cos();
                for t in &wm.tris {
                    let (a, b, cc) = (pts[t[0] as usize], pts[t[1] as usize], pts[t[2] as usize]);
                    let nn = (b - a).cross(cc - a);
                    let area = nn.length() * 0.5;
                    if area < 1e-12 {
                        continue;
                    }
                    let n = nn / (2.0 * area);
                    let low = a.z.max(b.z).max(cc.z) < minz + 0.05;
                    if n.z < -0.995 && low {
                        contact += area;
                    } else if n.z < -lim && a.z.min(b.z).min(cc.z) > minz + 0.1 {
                        over += area;
                    }
                }
                (over - crate::tools::contact_credit(contact) + 0.02 * (maxz - minz), contact, over)
            };
            let base = score(DQuat::IDENTITY);
            let mut best = (DQuat::IDENTITY, base);
            for d in dirs {
                let q = DQuat::from_rotation_arc(d.normalize(), DVec3::NEG_Z);
                let sc = score(q);
                if sc.0 < best.1.0 - 1.0 {
                    best = (q, sc);
                }
            }
            let rotated = best.0 != DQuat::IDENTITY;
            if let Some(ob) = self.doc.find_mut(id) {
                if rotated {
                    ob.set_rotation(best.0 * ob.rotation());
                }
            }
            if rotated {
                lines.push(format!("• '{}': turned onto a better face (overhangs {:.0} to {:.0} mm², flat contact {:.0} to {:.0} mm²).", o.name, base.2, best.1.2, base.1, best.1.1));
            }
            let h = self.world_bounds(id).size().z;
            if best.1.1 > 0.0 && h / best.1.1.sqrt() > 8.0 && h > 30.0 {
                lines.push(format!("• '{}' is tall on a small base — enable a brim in Bambu Studio (Others > Brim).", o.name));
            }
        }
        self.touch();
        self.refresh_world();
        // everything onto the plate
        let all: Vec<u64> = ids.clone();
        let bs: Vec<Aabb> = all.iter().map(|&id| self.world_bounds(id)).collect();
        let rest = crate::check::resting_on(&bs);
        for (k, &id) in all.iter().enumerate() {
            if rest[k].is_none() && bs[k].min.z.abs() > 0.005 {
                if let Some(o) = self.doc.find_mut(id) {
                    o.pos.z -= bs[k].min.z;
                }
            }
        }
        self.touch();
        self.refresh_world();
        // spread out if parts overlap or leave the plate
        let bs: Vec<Aabb> = all.iter().map(|&id| self.world_bounds(id)).collect();
        let (hx, hy) = (self.doc.printer.bed_multi[0] / 2.0, self.doc.printer.bed_multi[1] / 2.0);
        let off_bed = bs.iter().any(|b| b.min.x < -hx || b.max.x > hx || b.min.y < -hy || b.max.y > hy);
        let mut overlap = false;
        for i in 0..bs.len() {
            for j in i + 1..bs.len() {
                let (a, b) = (&bs[i], &bs[j]);
                if a.min.x < b.max.x && b.min.x < a.max.x && a.min.y < b.max.y && b.min.y < a.max.y && rest[i].is_none() && rest[j].is_none() {
                    overlap = true;
                }
            }
        }
        if off_bed || overlap {
            let moved = self.spread_over_plates();
            if moved > 0 {
                lines.push(format!("• They don't all fit on one plate, so {moved} part{} went onto {}. Use the plate buttons above the view to see each one.", if moved == 1 { "" } else { "s" }, if moved == 1 { "another plate" } else { "other plates" }));
            } else {
                lines.push("• Parts were overlapping or off the plate, so they were spread out on the plate.".into());
            }
        }
        lines.push("• Everything is sitting on the plate.".into());
        self.start_check();
        lines.push("• A print check is running — see the right panel for anything left to fix.".into());
        self.status = "Made printable.".into();
        self.printable_report = Some(lines);
    }

    /// Bake horizontal colour stripes into the selected part.
    fn apply_bands(&mut self) {
        let Some(&id) = self.selection.first() else { return };
        let Some(o) = self.doc.find(id).cloned() else { return };
        let mut wm = self.cache.world_mesh(&o);
        let bottom = wm.bounds().min.z;
        let mut bands = self.bands.clone();
        bands.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap());
        for (h, _) in &bands {
            if *h > 0.0 {
                wm = wm.split_at_z(bottom + h);
            }
        }
        for t in 0..wm.tris.len() {
            let z = wm.tri_centroid(t).z - bottom;
            if let Some((_, col)) = bands.iter().rev().find(|(h, _)| z >= *h - 1e-6) {
                wm.colors[t] = *col;
            }
        }
        let local = wm.transformed(&o.transform().inverse());
        if let Some(ob) = self.doc.find_mut(id) {
            ob.kind = Kind::Mesh(Arc::new(local));
            ob.paint = None;
        }
        self.touch();
        self.status = format!("Applied {} colour bands to '{}'.", bands.len(), o.name);
    }

    fn unsaved(&self) -> bool {
        self.edits != self.saved_edits && !self.doc.objects.is_empty()
            || self.edits != self.saved_edits && self.file.is_some()
    }

    /// Run an action that would lose work, asking first if there are unsaved changes.
    fn guarded(&mut self, a: PendingAction, ctx: &egui::Context) {
        if self.unsaved() {
            self.confirm_discard = Some(a);
        } else {
            self.run_pending(a, ctx);
        }
    }

    fn run_pending(&mut self, a: PendingAction, ctx: &egui::Context) {
        match a {
            PendingAction::Close => {
                self.allow_close = true;
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
            PendingAction::New => self.new_doc(),
            PendingAction::Template(i) => {
                self.new_doc();
                self.doc = crate::templates::build(i);
                self.committed = self.doc.clone();
                self.geometry_dirty = true;
                self.fit_next = true;
                self.status = format!("Started from the '{}' template.", crate::templates::TEMPLATES[i].0);
            }
            PendingAction::Open => self.open(),
            PendingAction::OpenPath(p) => self.open_path(p),
            PendingAction::Restart => {
                self.clear_autosave();
                if let Err(e) = crate::updater::restart() {
                    self.status = format!("Couldn't restart: {e}. Close RoboForge and open it again to use the new version.");
                }
            }
        }
    }

    fn open(&mut self) {
        let Some(p) = rfd::FileDialog::new().add_filter("RoboForge project", &["pforge"]).pick_file() else { return };
        self.open_path(p);
    }

    fn open_path(&mut self, p: PathBuf) {
        match io::load_project(&p) {
            Ok(d) => {
                self.new_doc();
                self.doc = d;
                self.committed = self.doc.clone();
                self.status = format!("Opened {}", p.display());
                crate::settings::add_recent(&p);
                self.file = Some(p);
                self.edits = 0;
                self.saved_edits = 0;
            }
            Err(e) => self.status = format!("Couldn't open: {e}"),
        }
    }

    /// Returns true if the project was saved.
    fn save(&mut self, as_new: bool) -> bool {
        let path = if as_new || self.file.is_none() {
            rfd::FileDialog::new().add_filter("RoboForge project", &["pforge"]).set_file_name("design.pforge").save_file()
        } else {
            self.file.clone()
        };
        let Some(p) = path else { return false };
        let p = if p.extension().is_none() { p.with_extension("pforge") } else { p };
        match io::save_project(&p, &self.doc) {
            Ok(()) => {
                self.status = format!("Saved {}", p.display());
                crate::history::record(&p);
                crate::settings::add_recent(&p);
                self.file = Some(p);
                self.clear_autosave();
                self.saved_edits = self.edits;
                true
            }
            Err(e) => {
                self.status = format!("Save failed: {e}");
                false
            }
        }
    }

    fn import(&mut self) {
        let Some(paths) = rfd::FileDialog::new().add_filter("3D models, scans, pictures, SVG", &["stl", "obj", "ply", "glb", "gltf", "3mf", "png", "jpg", "jpeg", "svg"]).pick_files() else { return };
        for p in paths {
            self.import_path(&p);
        }
    }

    fn import_path(&mut self, p: &std::path::Path) {
        let ext = p.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
        if ["png", "jpg", "jpeg", "bmp", "webp", "gif"].contains(&ext.as_str()) {
            self.open_image(p.to_path_buf());
            return;
        }
        if ext == "svg" {
            self.open_svg(p.to_path_buf());
            return;
        }
        match io::import_file(p) {
            Ok(r) => {
                self.add_imported(r);
                crate::settings::add_recent(p);
            }
            Err(e) => self.status = format!("Import failed for {}: {e}", p.display()),
        }
    }

    pub fn add_imported(&mut self, r: io::ImportResult) {
        // map imported colours onto filament slots
        let mut slot_of: Vec<u8> = Vec::new();
        for c in &r.colors {
            let slot = match self.doc.filaments.iter().position(|f| f.color == *c) {
                Some(i) => i,
                None if self.doc.filaments.len() < 24 => {
                    self.doc.filaments.push(Filament { name: format!("Imported {}", self.doc.filaments.len() + 1), color: *c, material: "PLA".into() });
                    self.doc.filaments.len() - 1
                }
                None => self
                    .doc
                    .filaments
                    .iter()
                    .enumerate()
                    .min_by_key(|(_, f)| (0..3).map(|k| (f.color[k] as i32 - c[k] as i32).pow(2)).sum::<i32>())
                    .map(|x| x.0)
                    .unwrap_or(0),
            };
            slot_of.push(slot as u8);
        }
        let all = r.objects.iter().fold(Aabb::empty(), |b, o| b.union(&o.mesh.bounds()));
        let shift = DVec3::new(-all.center().x, -all.center().y, -all.min.z);
        let mut ids = vec![];
        let mut warn_units = false;
        let mut coloured = 0;
        for mut ob in r.objects {
            for c in &mut ob.mesh.colors {
                if *c != NO_COLOR {
                    *c = slot_of.get(*c as usize).copied().unwrap_or(0);
                }
            }
            let mut scan_cols = None;
            if let Some(src) = ob.scan.take() {
                let (m, sc) = crate::scancolor::import(&ob.mesh, &src, 5, &mut self.doc.filaments);
                ob.mesh = m;
                scan_cols = Some(sc);
                coloured += 1;
            }
            ob.mesh.translate(shift);
            let (m, size, off) = normalize_mesh(ob.mesh);
            if size.max_element() < 3.0 {
                warn_units = true;
            }
            let id = self.doc.alloc_id();
            let mut o = Object::new(id, &ob.name, Kind::Mesh(Arc::new(m)), size);
            o.pos = off;
            o.color = 0;
            ids.push(id);
            if let Some(sc) = scan_cols {
                self.scan_cols.insert(id, sc);
            }
            self.doc.objects.push(o);
        }
        self.status = format!("Imported {} object(s){}.{}", ids.len(), if coloured > 0 { " with scan colours — change them under Scan colours in the Inspector" } else { "" }, if warn_units { " It's tiny — it may be in inches or metres; scale it up in the inspector." } else { "" });
        self.selection = ids;
        self.touch();
    }

    fn open_image(&mut self, path: PathBuf) {
        match crate::imaging::load_picture(&path) {
            Ok(pic) => {
                let mut opts = crate::imaging::ImageOptions::default();
                opts.use_filaments = vec![true; self.doc.filaments.len()];
                // a part is selected: most likely they want the picture ON it
                let decal = !self.selection.is_empty();
                let has_alpha = pic.rgba.chunks(4).any(|p| p[3] < 250);
                self.img_dialog = Some(ImgDialog { path, pic: Arc::new(pic), tex: None, opts, decal, decal_width: 40.0, skip_bg: !has_alpha });
            }
            Err(e) => self.status = format!("Couldn't read that picture: {e}"),
        }
    }

    fn open_svg(&mut self, path: PathBuf) {
        match std::fs::read(&path).map_err(|e| e.to_string()).and_then(|d| crate::imaging::load_svg(&d)) {
            Ok(layers) => self.svg_dialog = Some(SvgDialog { path, layers, width: 60.0, height: 3.0 }),
            Err(e) => self.status = format!("Couldn't read that SVG: {e}"),
        }
    }

    fn slot_for_color(&mut self, c: [u8; 3]) -> u8 {
        let near = self
            .doc
            .filaments
            .iter()
            .enumerate()
            .map(|(i, f)| (i, (0..3).map(|k| (f.color[k] as i32 - c[k] as i32).pow(2)).sum::<i32>()))
            .min_by_key(|x| x.1);
        match near {
            Some((i, d)) if d < 40 * 40 * 3 || self.doc.filaments.len() >= 24 => i as u8,
            _ => {
                self.doc.filaments.push(Filament { name: format!("#{:02X}{:02X}{:02X}", c[0], c[1], c[2]), color: c, material: "PLA".into() });
                (self.doc.filaments.len() - 1) as u8
            }
        }
    }

    /// Somewhere on the plate next to existing objects, Tinkercad-style.
    fn free_spot(&mut self, size: DVec3) -> DVec3 {
        let used: Vec<Aabb> = self.doc.objects.clone().iter().map(|o| self.cache.world_mesh(o).bounds()).collect();
        let free = |x: f64, y: f64| {
            let b = Aabb { min: DVec3::new(x - size.x / 2.0, y - size.y / 2.0, 0.0), max: DVec3::new(x + size.x / 2.0, y + size.y / 2.0, size.z) };
            !used.iter().any(|u| u.overlaps(&b, -1.0))
        };
        // look for room on the plate first: centre outwards, row by row
        let (hx, hy) = (165.0 - size.x / 2.0 - 2.0, 160.0 - size.y / 2.0 - 2.0);
        let step = 5.0;
        let mut ys = vec![0.0];
        let mut k = 1.0;
        while k * step <= hy {
            ys.push(k * step);
            ys.push(-k * step);
            k += 1.0;
        }
        for &y in &ys {
            let mut xs = vec![0.0];
            let mut j = 1.0;
            while j * step <= hx {
                xs.push(j * step);
                xs.push(-j * step);
                j += 1.0;
            }
            for &x in &xs {
                if free(x, y) {
                    return DVec3::new(x, y, 0.0);
                }
            }
        }
        // plate full: line up to the right
        let mut x = 0.0;
        for _ in 0..40 {
            if free(x, 0.0) {
                break;
            }
            x += size.x.max(10.0) + 5.0;
        }
        DVec3::new(x, 0.0, 0.0)
    }

    fn place_new_mesh(&mut self, name: &str, mesh: Mesh) -> u64 {
        let (m, size, _off) = normalize_mesh(mesh);
        let id = self.doc.alloc_id();
        let o = Object::new(id, name, Kind::Mesh(Arc::new(m)), size);
        self.doc.objects.push(o);
        id
    }

    fn picture_windows(&mut self, ctx: &egui::Context) {
        self.sketch_window(ctx);
        self.my_parts_windows(ctx);
        self.ai_window(ctx);
        self.my_filaments_window(ctx);
        self.history_window(ctx);
        self.parts_list_window(ctx);
        self.link_window(ctx);
        self.printer_window(ctx);
        use crate::imaging::ImageMode;
        let mut close_img = false;
        let mut create_img = None;
        let mut place_decal = None;
        if let Some(d) = &mut self.img_dialog {
            if d.tex.is_none() {
                let img = egui::ColorImage::from_rgba_unmultiplied([d.pic.w as usize, d.pic.h as usize], &d.pic.rgba);
                d.tex = Some(ctx.load_texture("img-preview", img, egui::TextureOptions::LINEAR));
            }
            let mut open = true;
            egui::Window::new("Picture to 3D").open(&mut open).resizable(false).default_width(380.0).show(ctx, |ui| {
                ui.label(RichText::new(d.path.file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_default()).weak());
                if let Some(t) = &d.tex {
                    let w = 340.0f32;
                    let h = w * d.pic.h as f32 / d.pic.w as f32;
                    ui.add(egui::Image::new(t).fit_to_exact_size(Vec2::new(w, h.min(260.0))));
                }
                ui.horizontal_wrapped(|ui| {
                    for (m, n) in [(ImageMode::Lithophane, "Lithophane"), (ImageMode::Relief, "Raised relief"), (ImageMode::ColourPlate, "Colour plate"), (ImageMode::LampShade, "Lamp shade")] {
                        if ui.selectable_label(!d.decal && d.opts.mode == m, n).clicked() {
                            if m == ImageMode::LampShade && d.opts.mode != m {
                                d.opts.width_mm = 80.0;
                                d.opts.min_mm = 0.8;
                                d.opts.max_mm = 3.0;
                            }
                            d.opts.mode = m;
                            d.decal = false;
                        }
                    }
                    if ui.selectable_label(d.decal, "On a part's surface").clicked() {
                        d.decal = true;
                    }
                });
                if d.decal {
                    ui.label(RichText::new("Paints the picture onto a part you click, using your filament colours. It prints in colour with no extra setup.").small().weak());
                    ui.add(egui::Slider::new(&mut d.decal_width, 5.0..=250.0).text("width (mm)"));
                    ui.checkbox(&mut d.skip_bg, "Leave the background unpainted").on_hover_text("Skips the colour found in the picture's corners (e.g. the white around a logo). Transparent areas are always skipped.");
                    ui.label("Use these filaments:");
                    ui.horizontal_wrapped(|ui| {
                        for (i, f) in self.doc.filaments.iter().enumerate() {
                            if d.opts.use_filaments.len() <= i {
                                d.opts.use_filaments.push(true);
                            }
                            let on = &mut d.opts.use_filaments[i];
                            let (r, resp) = ui.allocate_exact_size(Vec2::splat(22.0), Sense::click());
                            ui.painter().rect_filled(r, 3.0, c32(f.color));
                            ui.painter().rect_stroke(r, 3.0, Stroke::new(if *on { 2.5 } else { 1.0 }, if *on { crate::theme::accent() } else { Color32::from_gray(90) }), egui::StrokeKind::Outside);
                            if !*on {
                                ui.painter().line_segment([r.left_top(), r.right_bottom()], Stroke::new(2.0, Color32::from_gray(160)));
                            }
                            if resp.on_hover_text(&f.name).clicked() {
                                *on = !*on;
                            }
                        }
                    });
                    ui.add_space(4.0);
                    if ui.button(RichText::new("Place on a part…").strong()).clicked() {
                        place_decal = Some((d.pic.clone(), d.tex.clone(), d.decal_width, d.skip_bg, d.opts.use_filaments.clone()));
                    }
                    return;
                }
                let hint = match d.opts.mode {
                    ImageMode::Lithophane => "Thin where the photo is bright, thick where dark. Print in white and hold it up to a light. Tip: print it standing up for best detail.",
                    ImageMode::Relief => "A plate with the bright parts raised (tick Invert to raise the dark parts).",
                    ImageMode::ColourPlate => "A flat plate whose top is coloured with your filaments — each spot uses the closest filament colour.",
                    ImageMode::LampShade => "A round lithophane: the photo wraps round a tube. Print in white PLA, then put an LED tea light inside. Wide photos (panoramas) work best.",
                };
                ui.label(RichText::new(hint).small().weak());
                if d.opts.mode == ImageMode::LampShade {
                    ui.add(egui::Slider::new(&mut d.opts.width_mm, 40.0..=200.0).text("diameter (mm)"));
                } else {
                    ui.add(egui::Slider::new(&mut d.opts.width_mm, 20.0..=300.0).text("width (mm)"));
                }
                match d.opts.mode {
                    ImageMode::LampShade => {
                        ui.add(egui::Slider::new(&mut d.opts.min_mm, 0.4..=3.0).text("thinnest (mm)"));
                        ui.add(egui::Slider::new(&mut d.opts.max_mm, 1.0..=6.0).text("thickest (mm)"));
                        ui.add(egui::Slider::new(&mut d.opts.repeats, 1..=4).text("times round"));
                        let h = crate::imaging::lamp_height(&d.pic, &d.opts);
                        ui.label(format!("Height: {h:.0} mm"));
                        if h > 300.0 {
                            ui.colored_label(Color32::from_rgb(240, 170, 60), "Too tall for the H2C — make it narrower or repeat the picture more times.");
                        } else if h < 25.0 {
                            ui.colored_label(Color32::from_rgb(240, 170, 60), "Very short — use fewer repeats or a wider shade.");
                        }
                    }
                    ImageMode::Lithophane => {
                        ui.add(egui::Slider::new(&mut d.opts.min_mm, 0.4..=3.0).text("thinnest (mm)"));
                        ui.add(egui::Slider::new(&mut d.opts.max_mm, 1.0..=8.0).text("thickest (mm)"));
                    }
                    ImageMode::Relief => {
                        ui.add(egui::Slider::new(&mut d.opts.min_mm, 0.6..=5.0).text("base (mm)"));
                        ui.add(egui::Slider::new(&mut d.opts.max_mm, 0.4..=15.0).text("relief height (mm)"));
                    }
                    ImageMode::ColourPlate => {
                        ui.add(egui::Slider::new(&mut d.opts.min_mm, 0.8..=6.0).text("plate thickness (mm)"));
                        ui.label("Use these filaments:");
                        ui.horizontal_wrapped(|ui| {
                            for (i, f) in self.doc.filaments.iter().enumerate() {
                                if d.opts.use_filaments.len() <= i {
                                    d.opts.use_filaments.push(true);
                                }
                                let on = &mut d.opts.use_filaments[i];
                                let (r, resp) = ui.allocate_exact_size(Vec2::splat(22.0), Sense::click());
                                ui.painter().rect_filled(r, 3.0, c32(f.color));
                                ui.painter().rect_stroke(r, 3.0, Stroke::new(if *on { 2.5 } else { 1.0 }, if *on { crate::theme::accent() } else { Color32::from_gray(90) }), egui::StrokeKind::Outside);
                                if !*on {
                                    ui.painter().line_segment([r.left_top(), r.right_bottom()], Stroke::new(2.0, Color32::from_gray(160)));
                                }
                                if resp.on_hover_text(&f.name).clicked() {
                                    *on = !*on;
                                }
                            }
                        });
                    }
                }
                let frame = if d.opts.mode == ImageMode::LampShade { "solid rims (mm)" } else { "frame (mm)" };
                ui.add(egui::Slider::new(&mut d.opts.border_mm, 0.0..=10.0).text(frame));
                ui.add(egui::Slider::new(&mut d.opts.detail, 1.0..=8.0).text("detail (points/mm)"));
                if d.opts.mode != ImageMode::ColourPlate {
                    ui.checkbox(&mut d.opts.invert, "Invert");
                }
                ui.add_space(4.0);
                if ui.button(RichText::new("Create").strong()).clicked() {
                    create_img = Some((d.pic.clone(), d.opts.clone()));
                }
            });
            if !open {
                close_img = true;
            }
        }
        if let Some((pic, tex, width, skip_background, allowed)) = place_decal {
            self.decal = Some(crate::decal::Decal { pic, width, rotation: 0.0, allowed, skip_background, from_view: false });
            self.decal_tex = tex;
            self.tool = Tool::Decal;
            self.geometry_dirty = true;
            self.status = "Click on a part to put the picture there. Esc to cancel.".into();
            close_img = true;
        }
        if let Some((pic, opts)) = create_img {
            let mesh = crate::imaging::picture_to_mesh(&pic, &opts, &self.doc.filaments);
            let name = match opts.mode {
                crate::imaging::ImageMode::Lithophane => "Lithophane",
                crate::imaging::ImageMode::Relief => "Relief",
                crate::imaging::ImageMode::ColourPlate => "Photo plate",
                crate::imaging::ImageMode::LampShade => "Lamp shade",
            };
            let id = self.place_new_mesh(name, mesh);
            self.selection = vec![id];
            self.touch();
            self.fit_view(true);
            self.status = format!("Created {name}.");
            close_img = true;
        }
        if close_img {
            self.img_dialog = None;
        }
        // SVG
        let mut close_svg = false;
        let mut create_svg = false;
        if let Some(d) = &mut self.svg_dialog {
            let mut open = true;
            egui::Window::new("Logo from SVG").open(&mut open).resizable(false).show(ctx, |ui| {
                ui.label(RichText::new(d.path.file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_default()).weak());
                ui.label(format!("{} colour layer(s):", d.layers.len()));
                ui.horizontal_wrapped(|ui| {
                    for l in &d.layers {
                        let (r, _) = ui.allocate_exact_size(Vec2::splat(18.0), Sense::hover());
                        ui.painter().rect_filled(r, 3.0, c32(l.color));
                        ui.painter().rect_stroke(r, 3.0, Stroke::new(1.0, Color32::from_gray(120)), egui::StrokeKind::Inside);
                    }
                });
                ui.add(egui::Slider::new(&mut d.width, 5.0..=300.0).text("width (mm)"));
                ui.add(egui::Slider::new(&mut d.height, 0.4..=30.0).text("thickness (mm)"));
                ui.label(RichText::new("Each colour becomes its own part in the matching filament (new filaments are added for colours you don't have), grouped together.").small().weak());
                if ui.button(RichText::new("Create").strong()).clicked() {
                    create_svg = true;
                }
            });
            if !open {
                close_svg = true;
            }
        }
        if create_svg {
            let d = self.svg_dialog.take().unwrap();
            let meshes = crate::imaging::svg_meshes(&d.layers, d.width, d.height);
            let mut ids = vec![];
            for (col, mut m) in meshes {
                let slot = self.slot_for_color(col);
                m.set_color(NO_COLOR);
                let (nm, size, off) = normalize_mesh(m);
                let id = self.doc.alloc_id();
                let mut o = Object::new(id, &format!("Logo #{:02X}{:02X}{:02X}", col[0], col[1], col[2]), Kind::Mesh(Arc::new(nm)), size);
                o.pos = off;
                o.color = slot;
                self.doc.objects.push(o);
                ids.push(id);
            }
            if ids.len() > 1 {
                if let Some(g) = self.doc.group(&ids, &mut self.cache) {
                    if let Some(o) = self.doc.find_mut(g) {
                        o.name = d.path.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or("Logo".into());
                    }
                    ids = vec![g];
                }
            }
            self.selection = ids;
            self.touch();
            self.fit_view(true);
            self.status = "Logo created.".into();
            close_svg = true;
        }
        if close_svg {
            self.svg_dialog = None;
        }
    }

    /// Export to a file of our own and hand it to Bambu Studio — no save dialog.
    fn request_print(&mut self) {
        if self.doc.objects.iter().all(|o| o.hole || !o.visible) {
            self.status = "Nothing to print yet.".into();
            return;
        }
        let name = self.file.as_ref().and_then(|f| f.file_stem()).map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "RoboForge design".into());
        let safe: String = name.chars().map(|c| if c.is_alphanumeric() || " -_".contains(c) { c } else { '_' }).collect();
        let p = crate::bambu_studio::print_folder().join(format!("{safe}.3mf"));
        self.pending_export = Some((ExportKind::Print, p));
        self.start_check();
        self.status = "Checking, then opening in Bambu Studio…".into();
    }

    fn open_in_bambu(&mut self, file: &std::path::Path) -> String {
        let app = crate::bambu_studio::find().or_else(|| {
            let mut d = rfd::FileDialog::new().set_title("Where is Bambu Studio? (only asked once)");
            if cfg!(windows) {
                d = d.add_filter("Bambu Studio", &["exe"]).set_directory("C:\\Program Files");
            } else if cfg!(target_os = "macos") {
                d = d.set_directory("/Applications");
            }
            let p = d.pick_file()?;
            crate::bambu_studio::remember(&p);
            Some(p)
        });
        let Some(app) = app else {
            return format!("Saved {} — couldn't find Bambu Studio, so open that file in it yourself.", file.display());
        };
        match crate::bambu_studio::open(&app, file) {
            Ok(()) => "Opening in Bambu Studio… press Slice plate, then Print. Colours and filament types are already set.".into(),
            Err(e) => format!("Saved {} but couldn't start Bambu Studio ({e}). Open the file in it yourself.", file.display()),
        }
    }

    fn request_export(&mut self, kind: ExportKind) {
        let (filter, ext, def) = match kind {
            ExportKind::Bambu | ExportKind::Print => ("Bambu Studio project", "3mf", "design_bambu_H2C.3mf"),
            ExportKind::Generic3mf => ("3MF with colours", "3mf", "design.3mf"),
            ExportKind::Stl => ("STL", "stl", "design.stl"),
            ExportKind::Obj => ("OBJ with colours", "obj", "design.obj"),
        };
        let Some(p) = rfd::FileDialog::new().add_filter(filter, &[ext]).set_file_name(def).save_file() else { return };
        let p = if p.extension().is_none() { p.with_extension(ext) } else { p };
        self.pending_export = Some((kind, p));
        self.start_check();
    }

    fn do_export(&mut self, kind: ExportKind, p: PathBuf) {
        let objs = io::collect_export(&self.doc, &mut self.cache);
        let n = self.doc.plate_count();
        let r = match kind {
            ExportKind::Bambu | ExportKind::Print if n > 1 => {
                let plates: Vec<_> = (0..n).map(|k| io::collect_export(&self.doc.plate_doc(k), &mut self.cache)).collect();
                io::write_bambu_3mf_plates(&p, &self.doc, &plates)
            }
            ExportKind::Bambu | ExportKind::Print => io::write_bambu_3mf(&p, &self.doc, &objs),
            ExportKind::Generic3mf => io::write_generic_3mf(&p, &self.doc, &objs),
            ExportKind::Stl => io::write_stl(&p, &objs),
            ExportKind::Obj => io::write_obj(&p, &self.doc, &objs),
        };
        self.status = match r {
            Ok(()) if kind == ExportKind::Print => self.open_in_bambu(&p),
            Ok(()) => match kind {
                ExportKind::Bambu if n > 1 => format!("Exported {} with {n} plates — open it in Bambu Studio and press Slice all.", p.display()),
                ExportKind::Bambu => format!("Exported {} — open it in Bambu Studio and press Slice; colours are already assigned.", p.display()),
                _ if n > 1 => format!("Exported {} (plate {} only — this format holds one plate).", p.display(), self.doc.plate + 1),
                ExportKind::Stl => format!("Exported {} (STL has no colour information).", p.display()),
                _ => format!("Exported {}", p.display()),
            },
            Err(e) => format!("Export failed: {e}"),
        };
    }

    // ---------------------------------------------------------- checking

    pub fn build_check_input(&mut self) -> CheckInput {
        let mut objects = vec![];
        for o in self.doc.objects.clone() {
            if o.visible && !o.hole {
                let mut m = self.cache.world_mesh(&o);
                m.fill_unset_color(o.color);
                objects.push((o.id, o.name.clone(), m));
            }
        }
        let loose_holes = self.doc.objects.iter().filter(|o| o.visible && o.hole).map(|o| o.name.clone()).collect();
        let hidden = self.doc.objects.iter().filter(|o| !o.visible).map(|o| o.name.clone()).collect();
        CheckInput {
            objects,
            loose_holes,
            hidden,
            csg_warnings: self.cache.warnings.values().flatten().cloned().collect(),
            filament_names: self.doc.filaments.iter().map(|f| f.name.clone()).collect(),
            filament_materials: self.doc.filaments.iter().map(|f| f.material.clone()).collect(),
            printer: self.doc.printer.clone(),
            overhang_deg: self.overhang_deg,
        }
    }

    /// The problems the walkthrough goes through: must-fix ones first, then the warnings.
    fn walk_list(&self) -> Vec<usize> {
        let Some(r) = &self.report else { return vec![] };
        let mut v: Vec<usize> = (0..r.issues.len()).filter(|&i| r.issues[i].severity != Severity::Info).collect();
        v.sort_by_key(|&i| if r.issues[i].severity == Severity::Error { 0 } else { 1 });
        v
    }

    /// Point the camera at problem `i`: zoom to the highlighted spots, look at them from the
    /// side they face, number them, and turn on see-through if they're hidden inside.
    fn focus_issue(&mut self, i: usize) {
        let Some(issue) = self.report.as_ref().and_then(|r| r.issues.get(i)).cloned() else { return };
        self.selected_issue = Some(i);
        if let Some(id) = issue.object {
            self.selection = vec![id];
            self.selection.extend(issue.also.iter().copied());
        }
        self.fixw.markers.clear();
        self.fixw.marker_issue = Some(i);
        if self.fixw.auto_xray {
            self.xray = false;
            self.fixw.auto_xray = false;
        }
        self.geometry_dirty = true;
        let entry = issue.object.and_then(|id| self.entries.iter().position(|e| e.id == id));
        let Some(ei) = entry else {
            if issue.object.is_some() {
                self.fit_view(true);
                self.shift_for_walk();
            }
            return;
        };
        let tris: Vec<usize> = issue.tris.iter().map(|&t| t as usize).filter(|&t| t < self.entries[ei].mesh.tris.len()).collect();
        // the whole part (or most of it): no spots to point at, just show all of it in pink
        if tris.len() * 2 > self.entries[ei].mesh.tris.len() {
            self.fixw.whole = true;
            let b = self.entries[ei].mesh.bounds();
            self.camera.target = b.center();
            self.camera.dist = (b.size().length() * 1.8).max(40.0);
            self.shift_for_walk();
            return;
        }
        self.fixw.whole = false;
        if tris.is_empty() {
            // about the whole part: show all of it
            let b = self.entries[ei].mesh.bounds();
            self.camera.target = b.center();
            self.camera.dist = (b.size().length() * 1.8).max(40.0);
            self.shift_for_walk();
            return;
        }
        let m = &self.entries[ei].mesh;
        // where the spots are: group nearby triangles, biggest groups first
        let mut tb = Aabb::empty();
        let mut normal = DVec3::ZERO;
        for &t in &tris {
            for p in m.tri_points(t) {
                tb.grow(p);
            }
            let (n, a) = m.tri_normal_area(t);
            normal += n * a.max(1e-6);
        }
        let radius = (tb.size().length() * 0.12).max(6.0);
        let mut clusters: Vec<(DVec3, usize)> = vec![];
        for &t in &tris {
            let c = m.tri_centroid(t);
            match clusters.iter_mut().find(|(p, _)| p.distance(c) < radius) {
                Some((p, n)) => {
                    *p = (*p * *n as f64 + c) / (*n + 1) as f64;
                    *n += 1;
                }
                None => clusters.push((c, 1)),
            }
        }
        clusters.sort_by(|a, b| b.1.cmp(&a.1));
        clusters.truncate(9);
        // frame them
        let size = tb.size().length().max(25.0);
        self.camera.target = tb.center();
        self.camera.dist = (size * 1.9).max(45.0);
        let total_area: f64 = tris.iter().map(|&t| m.tri_normal_area(t).1).sum();
        if normal.length() > total_area * 0.3 {
            let n = normal.normalize();
            self.camera.yaw = n.y.atan2(n.x).to_degrees();
            self.camera.pitch = n.z.asin().to_degrees().clamp(-15.0, 70.0);
        }
        // hidden inside the part? then look through it
        if self.entries[ei].bvh.is_none() {
            self.entries[ei].bvh = Some(Arc::new(Bvh::build(&self.entries[ei].mesh)));
        }
        let eye = self.camera.eye();
        let e = &self.entries[ei];
        let bvh = e.bvh.as_ref().unwrap();
        let mut hidden = 0;
        for &(c, _) in &clusters {
            let d = c - eye;
            let len = d.length();
            if let Some((hit, _)) = bvh.raycast(&e.mesh, eye, d / len, None) {
                if hit < len - 1.0 {
                    hidden += 1;
                }
            }
        }
        if hidden * 2 > clusters.len() && !self.xray {
            self.xray = true;
            self.fixw.auto_xray = true;
        }
        self.fixw.markers = clusters.into_iter().map(|c| c.0).collect();
        self.shift_for_walk();
    }

    /// With the walkthrough window open on the left of the view, slide the problem over to
    /// the right so the window doesn't cover it.
    fn shift_for_walk(&mut self) {
        if !self.fixw.on {
            return;
        }
        let y = self.camera.yaw.to_radians();
        let right = DVec3::new(-y.sin(), y.cos(), 0.0);
        self.camera.target -= right * self.camera.dist * 0.2;
    }

    fn leave_fix(&mut self) {
        self.fixw.on = false;
        self.fixw.markers.clear();
        self.fixw.marker_issue = None;
        if self.fixw.auto_xray {
            self.xray = false;
            self.fixw.auto_xray = false;
            self.geometry_dirty = true;
        }
    }

    fn start_walkthrough(&mut self) {
        self.fixw.on = true;
        self.fixw.pos = 0;
        if let Some(&i) = self.walk_list().first() {
            self.focus_issue(i);
        }
    }

    /// Do one of the fixes the Fix it card offers, on the part problem `i` is about.
    fn do_fix(&mut self, i: usize, act: crate::fixguide::Act) {
        use crate::fixguide::Act;
        let Some(issue) = self.report.as_ref().and_then(|r| r.issues.get(i)).cloned() else { return };
        if let Some(id) = issue.object {
            self.selection = vec![id];
        }
        let changes = matches!(act, Act::Repair | Act::CleanOverlaps | Act::DropToBed | Act::CentreOnBed | Act::ArrangeAll | Act::AutoOrient | Act::Group | Act::Delete);
        match act {
            Act::Repair => self.repair_selection(),
            Act::CleanOverlaps => self.clean_overlaps(),
            Act::DropToBed => self.drop_to_bed(),
            Act::CentreOnBed => self.center_on_bed(),
            Act::ArrangeAll => self.arrange(),
            Act::AutoOrient => self.auto_orient(),
            Act::LayFlat => self.set_tool(Tool::LayFlat),
            Act::ShowOverhangs => {
                self.show_overhangs = true;
                self.geometry_dirty = true;
            }
            Act::SeeThrough => {
                self.xray = !self.xray;
                self.fixw.auto_xray = false;
                self.geometry_dirty = true;
            }
            Act::BigPrint => {
                self.big.open_next = true;
                self.status = "Big print is open in the Inspector on the right.".into();
            }
            Act::Group => {
                self.selection.extend(issue.also.iter().copied());
                self.group();
            }
            Act::Delete => self.delete_selection(),
            Act::SaveTime => {
                if self.preview.is_none() {
                    self.start_preview();
                }
                self.geometry_dirty = true;
            }
            Act::PaintTool => self.set_tool(Tool::Paint),
            Act::PushPull => self.set_tool(Tool::PushPull),
        }
        if changes {
            // see whether that fixed it, and carry on from there
            self.fixw.recheck = true;
            self.fixw.markers.clear();
            self.start_check();
        }
    }

    /// Merge a part with itself so no surface passes through another.
    fn clean_overlaps(&mut self) {
        let mut done = 0;
        for id in self.selection.clone() {
            let Some(o) = self.doc.find(id).cloned() else { continue };
            let m = self.cache.colored_mesh(&o);
            // split it into its separate shells and join them, so overlapping shells merge
            let (comp, n) = m.components();
            let mut shells: Vec<crate::mesh::Mesh> = (0..n).map(|_| crate::mesh::Mesh::new()).collect();
            let mut map: Vec<HashMap<u32, u32>> = vec![HashMap::new(); n];
            for (t, tri) in m.tris.iter().enumerate() {
                let c = comp[t] as usize;
                let mut ids = [0u32; 3];
                for k in 0..3 {
                    let v = tri[k];
                    ids[k] = *map[c].entry(v).or_insert_with(|| shells[c].add_vert(m.verts[v as usize]));
                }
                shells[c].add_tri(ids[0], ids[1], ids[2]);
                *shells[c].colors.last_mut().unwrap() = m.colors[t];
            }
            let r = crate::csg::combine(&shells, &[]);
            if !r.warnings.is_empty() || r.mesh.tris.is_empty() {
                continue;
            }
            let (nm, size, _off) = normalize_mesh(r.mesh);
            if let Some(o) = self.doc.find_mut(id) {
                o.kind = Kind::Mesh(Arc::new(nm));
                o.size = size;
                o.paint = None;
                done += 1;
            }
        }
        if done > 0 {
            self.status = "Cleaned up the overlaps. Ctrl+Z undoes it.".into();
            self.touch();
        } else {
            self.status = "Couldn't clean that up automatically — try Repair it.".into();
        }
    }

    /// The Fix it card: what's wrong, how to fix it, and the fixes RoboForge can do.
    fn fix_card(&mut self, ui: &mut egui::Ui, i: usize, in_walk: bool) {
        let Some(issue) = self.report.as_ref().and_then(|r| r.issues.get(i)).cloned() else { return };
        let h = crate::fixguide::help(&issue.title);
        if !h.why.is_empty() {
            ui.label(RichText::new(h.why));
        }
        if !in_walk || h.why.is_empty() {
            ui.label(RichText::new(&issue.detail).small().weak());
        }
        let n = self.fixw.markers.len();
        if self.fixw.marker_issue == Some(i) && n > 0 {
            let where_ = if n == 1 { "Marked ① in the view, in pink.".to_string() } else { format!("{n} spots, numbered 1–{n} in the view, in pink.") };
            let mut t = where_;
            if self.fixw.auto_xray {
                t.push_str(" They're inside the part, so see-through is on.");
            }
            ui.label(RichText::new(t).small().color(crate::theme::accent()));
        } else if self.fixw.marker_issue == Some(i) && self.fixw.whole {
            ui.label(RichText::new("The whole part is affected — it's shown in pink.").small().color(crate::theme::accent()));
        } else if issue.object.is_some() && issue.tris.is_empty() {
            ui.label(RichText::new("It's about the whole part, which is selected.").small().weak());
        }
        if !h.steps.is_empty() {
            ui.add_space(4.0);
            ui.label(RichText::new("How to fix it").strong());
            for (k, st) in h.steps.iter().enumerate() {
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new(format!("{}.", k + 1)).strong().color(crate::theme::accent()));
                    ui.label(*st);
                });
            }
        }
        let mut act = None;
        if !h.acts.is_empty() {
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                for (k, a) in h.acts.iter().enumerate() {
                    let text = if k == 0 { RichText::new(a.label()).strong() } else { RichText::new(a.label()) };
                    if ui.button(text).on_hover_text(a.tip()).clicked() {
                        act = Some(*a);
                    }
                }
            });
        }
        if !in_walk && !issue.tris.is_empty() && ui.small_button("Show me again").on_hover_text("Turn the view back to the problem").clicked() {
            self.focus_issue(i);
        }
        if let Some(a) = act {
            self.do_fix(i, a);
        }
    }

    /// The walkthrough: one problem at a time, with what to do and Back / Next.
    fn fix_window(&mut self, ctx: &egui::Context) {
        if !self.fixw.on {
            return;
        }
        let mut open = true;
        let list = self.walk_list();
        let mut go: Option<usize> = None;
        let mut finish = false;
        let mut recheck = false;
        egui::Window::new("Fix problems").open(&mut open).collapsible(true).resizable(false).default_width(380.0).default_pos([328.0, 150.0]).show(ctx, |ui| {
            ui.set_width(380.0);
            if self.check_rx.is_some() {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label("Checking again…");
                });
                return;
            }
            if self.report.is_none() {
                ui.label("The design has changed since the last check.");
                if ui.button(RichText::new("Check again").strong()).clicked() {
                    recheck = true;
                }
                return;
            }
            if list.is_empty() {
                ui.label(RichText::new("✔  Nothing left to fix").size(17.0).strong().color(crate::theme::export_green()));
                ui.label("It's ready to print.");
                if ui.button("Close").clicked() {
                    finish = true;
                }
                return;
            }
            let pos = self.fixw.pos.min(list.len() - 1);
            let i = list[pos];
            let Some(issue) = self.report.as_ref().and_then(|r| r.issues.get(i)).cloned() else { return };
            let (icon, col, kind) = match issue.severity {
                Severity::Error => ("✖", crate::theme::error(), "Must fix"),
                Severity::Warning => ("⚠", crate::theme::warn(), "Worth a look"),
                Severity::Info => ("ℹ", crate::theme::info(), "For information"),
            };
            ui.horizontal(|ui| {
                ui.label(RichText::new(format!("Problem {} of {}", pos + 1, list.len())).small().weak());
                ui.label(RichText::new(kind).small().color(col));
            });
            ui.add(egui::ProgressBar::new((pos + 1) as f32 / list.len() as f32).desired_height(4.0));
            let who = issue.object.and_then(|id| self.doc.find(id)).map(|o| o.name.clone());
            ui.label(RichText::new(format!("{icon} {}", issue.title)).size(16.0).strong().color(col));
            if let Some(w) = who {
                ui.label(RichText::new(format!("on {w}")).small().weak());
            }
            ui.add_space(4.0);
            self.fix_card(ui, i, true);
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if ui.add_enabled(pos > 0, egui::Button::new("◀ Back")).clicked() {
                    go = Some(pos - 1);
                }
                if ui.button("Show me again").clicked() {
                    go = Some(pos);
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if pos + 1 < list.len() {
                        if ui.button(RichText::new("Next ▶").strong()).on_hover_text("Leave this one and go to the next problem").clicked() {
                            go = Some(pos + 1);
                        }
                    } else if ui.button(RichText::new("Check again").strong()).clicked() {
                        recheck = true;
                    }
                });
            });
        });
        if let Some(p) = go {
            self.fixw.pos = p;
            if let Some(&i) = list.get(p) {
                self.focus_issue(i);
            }
        }
        if recheck {
            self.fixw.recheck = true;
            self.start_check();
        }
        if !open || finish {
            self.leave_fix();
        }
    }

    fn start_check(&mut self) {
        let input = self.build_check_input();
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(check::run(&input));
        });
        self.check_rx = Some(rx);
        self.status = "Checking for print problems…".into();
    }

    fn poll_check(&mut self) {
        let Some(rx) = &self.check_rx else { return };
        if let Ok(r) = rx.try_recv() {
            self.check_rx = None;
            let errors = r.issues.iter().filter(|i| i.severity == Severity::Error).count();
            let warns = r.issues.iter().filter(|i| i.severity == Severity::Warning).count();
            self.status = format!("Check finished: {errors} error(s), {warns} warning(s).");
            self.report = Some(r);
            self.selected_issue = None;
            self.geometry_dirty = true;
            if std::mem::take(&mut self.fixw.recheck) {
                let list = self.walk_list();
                if list.is_empty() {
                    self.status = "Checked again: nothing left to fix.".into();
                    self.fixw.markers.clear();
                    if self.fixw.auto_xray {
                        self.xray = false;
                        self.fixw.auto_xray = false;
                    }
                } else {
                    self.fixw.pos = self.fixw.pos.min(list.len() - 1);
                    if self.fixw.on {
                        self.focus_issue(list[self.fixw.pos]);
                    }
                }
            }
            if let Some((k, p)) = self.pending_export.take() {
                if errors > 0 {
                    self.export_confirm = Some((k, p));
                } else {
                    self.do_export(k, p);
                }
            }
        }
    }

    // ---------------------------------------------------------- world / rendering

    fn refresh_world(&mut self) {
        if !self.geometry_dirty {
            return;
        }
        self.geometry_dirty = false;
        if self.asm.is_some() {
            self.assembly_entries();
            self.rebuild_batches();
            return;
        }
        if self.tryit.as_ref().is_some_and(|t| t.report.is_some()) {
            self.tryit_entries();
            self.rebuild_batches();
            return;
        }
        let mut old: HashMap<u64, Entry> = self.entries.drain(..).map(|e| (e.id, e)).collect();
        for o in self.doc.objects.clone() {
            if !o.visible {
                continue;
            }
            let mut h = std::collections::hash_map::DefaultHasher::new();
            use std::hash::{Hash, Hasher};
            o.geom_key().hash(&mut h);
            for v in [o.pos, o.rot].iter().flat_map(|v| v.to_array()) {
                v.to_bits().hash(&mut h);
            }
            o.mirror.hash(&mut h);
            let key = h.finish();
            let mesh = self.cache.world_mesh(&o);
            // picking structure is rebuilt lazily (not every frame while dragging)
            let bvh = match old.remove(&o.id) {
                Some(e) if e.key == key && e.mesh.tris.len() == mesh.tris.len() => e.bvh,
                _ => None,
            };
            self.entries.push(Entry { id: o.id, key, hole: o.hole, mesh, bvh });
        }
        self.cache.gc();
        if self.xray_edges.len() > 256 {
            let keep: std::collections::HashSet<u64> = self.entries.iter().map(|e| e.key).collect();
            self.xray_edges.retain(|k, _| keep.contains(k));
        }
        self.rebuild_batches();
    }

    fn rebuild_batches(&mut self) {
        let mut solid = Batch::new(Pass::Opaque);
        let mut holes = Batch::new(Pass::Transparent);
        let mut lines = Batch::new(Pass::Lines);
        let mut overlay = Batch::new(Pass::Overlay);
        let fil = &self.doc.filaments;
        if let Some(pv) = &self.preview {
            let z = pv.layer as f64 * crate::preview::LAYER_H;
            for m in &pv.meshes {
                for t in 0..m.tris.len() {
                    let p = m.tri_points(t);
                    let col = fil.get(m.colors[t] as usize).map(|f| f.color).unwrap_or([200, 200, 200]);
                    for [a, b, c] in crate::preview::clip_below(p, z) {
                        solid.tri(a.as_vec3(), b.as_vec3(), c.as_vec3(), rgba(col, 1.0));
                    }
                    if let Some((a, b)) = crate::preview::section(p, z - 1e-4) {
                        let lc = [col[0] as f32 / 255.0 * 0.6 + 0.4, col[1] as f32 / 255.0 * 0.6 + 0.4, col[2] as f32 / 255.0 * 0.6 + 0.4, 1.0];
                        let lift = Vec3::new(0.0, 0.0, 0.02);
                        lines.line(a.as_vec3() + lift, b.as_vec3() + lift, lc);
                    }
                }
            }
        }
        for e in self.entries.iter().filter(|_| self.preview.is_none()) {
            let sel = self.selection.contains(&e.id);
            let asm_col = self.asm_colour(e.id);
            for t in 0..e.mesh.tris.len() {
                let [a, b, c] = e.mesh.tri_points(t);
                let (a, b, c) = (a.as_vec3(), b.as_vec3(), c.as_vec3());
                if e.hole {
                    holes.tri(a, b, c, crate::theme::hole_color(sel));
                } else {
                    let ci = e.mesh.colors[t];
                    let col = asm_col.unwrap_or_else(|| fil.get(ci as usize).map(|f| f.color).unwrap_or([200, 200, 200]));
                    if self.xray {
                        holes.tri(a, b, c, rgba(col, 0.28));
                    } else {
                        solid.tri(a, b, c, rgba(col, 1.0));
                    }
                }
            }
            if self.xray && !e.hole {
                // crisp outlines of the sharp edges so the see-through shape stays readable
                let edges = self.xray_edges.entry(e.key).or_insert_with(|| Arc::new(feature_edges(&e.mesh))).clone();
                let col = if sel { [0.35, 0.65, 1.0, 0.95] } else { [0.85, 0.88, 0.95, 0.55] };
                for &(a, b) in edges.iter() {
                    lines.line(a, b, col);
                }
            }
            if sel {
                let bb = e.mesh.bounds();
                box_lines(&mut lines, bb, [0.1, 0.45, 0.95, 1.0]);
            }
        }
        // drag-in preview: a faint copy where it would land
        if let Some((_, m, at)) = &self.ghost {
            let off = at.as_vec3();
            let col = fil.first().map(|f| f.color).unwrap_or([200, 200, 200]);
            for t in 0..m.tris.len() {
                let [a, b, c] = m.tri_points(t);
                holes.tri(a.as_vec3() + off, b.as_vec3() + off, c.as_vec3() + off, rgba(col, 0.35));
            }
            let bb = m.bounds();
            box_lines(&mut lines, crate::mesh::Aabb { min: bb.min + *at, max: bb.max + *at }, [0.35, 0.65, 1.0, 0.8]);
            // footprint outline where it will sit
            let (x0, y0, x1, y1) = ((bb.min.x + at.x) as f32, (bb.min.y + at.y) as f32, (bb.max.x + at.x) as f32, (bb.max.y + at.y) as f32);
            let z = 0.04;
            let zf = at.z as f32 + z;
            let fc = [0.35, 0.65, 1.0, 1.0];
            for (p, q) in [((x0, y0), (x1, y0)), ((x1, y0), (x1, y1)), ((x1, y1), (x0, y1)), ((x0, y1), (x0, y0))] {
                lines.line(Vec3::new(p.0, p.1, zf), Vec3::new(q.0, q.1, zf), fc);
            }
        }
        // issue highlight
        if let (Some(r), Some(i)) = (&self.report, self.selected_issue) {
            if let Some(issue) = r.issues.get(i) {
                if let Some(e) = issue.object.and_then(|id| self.entries.iter().find(|e| e.id == id)) {
                    for &t in &issue.tris {
                        if (t as usize) < e.mesh.tris.len() {
                            let [a, b, c] = e.mesh.tri_points(t as usize);
                            overlay.tri(a.as_vec3(), b.as_vec3(), c.as_vec3(), [1.0, 0.1, 0.6, 1.0]);
                        }
                    }
                }
            }
        }
        // Try it: the part being moved, the line it turns about, and what's in the way
        if let Some((t, r)) = self.tryit.as_ref().and_then(|t| t.report.as_ref().map(|r| (t, r))) {
            let entry = |i: usize| self.entries.iter().find(|e| e.id == TRY_ID + i as u64);
            let mut paint = |i: usize, tris: &[u32], col: [f32; 4]| {
                if let Some(e) = entry(i) {
                    for &k in tris {
                        if (k as usize) < e.mesh.tris.len() {
                            let [a, b, c] = e.mesh.tri_points(k as usize);
                            overlay.tri(a.as_vec3(), b.as_vec3(), c.as_vec3(), col);
                        }
                    }
                }
            };
            if let Some(c) = t.close.and_then(|c| r.close.get(c)) {
                paint(c.a, &c.tris_a, [1.0, 0.1, 0.6, 1.0]);
                paint(c.b, &c.tris_b, [1.0, 0.1, 0.6, 1.0]);
            }
            if let Some(m) = t.motion.and_then(|m| r.motions.get(m)) {
                let stop = if m.full { None } else if (t.q - m.hi).abs() < 0.5 { m.stop_hi.as_ref() } else if (t.q - m.lo).abs() < 0.5 { m.stop_lo.as_ref() } else { None };
                if let Some(s) = stop {
                    paint(s.piece, &s.tris, [1.0, 0.55, 0.1, 1.0]);
                }
                for (k, &i) in std::iter::once(&m.piece).chain(&m.carried).chain(&m.driven).enumerate() {
                    if let Some(e) = entry(i) {
                        let driven = k > m.carried.len();
                        box_lines(&mut lines, e.mesh.bounds(), if driven { [0.95, 0.7, 0.2, 0.9] } else { [0.1, 0.45, 0.95, 1.0] });
                    }
                }
                if let crate::tryit::Joint::Turn { pivot, axis } = m.joint {
                    let len = r.pieces[m.piece].bounds.size().length() * 0.6 + 6.0;
                    lines.line((pivot - axis * len).as_vec3(), (pivot + axis * len).as_vec3(), [1.0, 0.3, 0.75, 1.0]);
                }
            }
        }
        // overhang view: faces that need support, plus a rough preview of the support columns
        if self.show_overhangs {
            let lim = (90.0 - self.overhang_deg).to_radians().cos();
            let keys: Vec<u64> = self.entries.iter().filter(|e| !e.hole).map(|e| e.key).collect();
            let fresh = matches!(&self.support_cols, Some((k, d, _)) if *k == keys && *d == self.overhang_deg);
            if !fresh {
                for e in self.entries.iter_mut().filter(|e| !e.hole) {
                    if e.bvh.is_none() {
                        e.bvh = Some(Arc::new(Bvh::build(&e.mesh)));
                    }
                }
                let parts: Vec<(&crate::mesh::Mesh, &Bvh)> = self.entries.iter().filter(|e| !e.hole).map(|e| (&e.mesh, e.bvh.as_deref().unwrap())).collect();
                let cols = crate::supports::columns(&parts, lim);
                self.support_cols = Some((keys, self.overhang_deg, Arc::new(cols)));
            }
            if let Some((_, _, cols)) = &self.support_cols {
                for c in cols.iter() {
                    let col = if c.on_part { [1.0, 0.38, 0.38, 0.5] } else { [1.0, 0.66, 0.35, 0.38] };
                    support_column(&mut holes, c.top.as_vec3(), c.bottom.as_vec3(), col);
                }
            }
            for e in self.entries.iter().filter(|e| !e.hole) {
                let minz = e.mesh.bounds().min.z;
                for t in 0..e.mesh.tris.len() {
                    let (n, _) = e.mesh.tri_normal_area(t);
                    let [a, b, c] = e.mesh.tri_points(t);
                    if n.z < -lim && a.z.min(b.z).min(c.z) > minz.max(0.0) + 0.1 {
                        overlay.tri(a.as_vec3(), b.as_vec3(), c.as_vec3(), [1.0, 0.45, 0.1, 1.0]);
                    }
                }
            }
        }
        // push/pull: highlight face and preview the extrusion
        if let Some(pp) = &self.pp {
            if let Some(e) = self.entries.iter().find(|e| e.id == pp.id) {
                for &t in &pp.region {
                    if (t as usize) < e.mesh.tris.len() {
                        let [a, b, c] = e.mesh.tri_points(t as usize);
                        overlay.tri(a.as_vec3(), b.as_vec3(), c.as_vec3(), [0.95, 0.35, 0.75, 1.0]);
                    }
                }
                if pp.dist.abs() > 1e-6 {
                    let prism = e.mesh.region_prism(&pp.region, pp.n, 0.0, pp.dist, 0);
                    for t in 0..prism.tris.len() {
                        let [a, b, c] = prism.tri_points(t);
                        let col = if pp.dist > 0.0 { [0.2, 0.75, 0.35, 0.45] } else { [0.9, 0.2, 0.2, 0.45] };
                        holes.tri(a.as_vec3(), b.as_vec3(), c.as_vec3(), col);
                    }
                }
            }
        }
        // bed: see-through when looking from underneath, with what touches it in green
        let p = &self.doc.printer;
        let (hx, hy) = (330.0f32 / 2.0, 320.0f32 / 2.0);
        let z = -0.05;
        let bc = crate::theme::bed_color();
        if self.bed_below {
            let bt = [bc[0], bc[1], bc[2], 0.3];
            holes.tri(Vec3::new(-hx, -hy, z), Vec3::new(hx, -hy, z), Vec3::new(hx, hy, z), bt);
            holes.tri(Vec3::new(-hx, -hy, z), Vec3::new(hx, hy, z), Vec3::new(-hx, hy, z), bt);
            let green = [0.25, 0.85, 0.4, 1.0];
            for e in self.entries.iter().filter(|e| !e.hole) {
                for t in 0..e.mesh.tris.len() {
                    let [a, b, c] = e.mesh.tri_points(t);
                    if a.z.max(b.z).max(c.z) < 0.05 && (b - a).cross(c - a).z < 0.0 {
                        overlay.tri(a.as_vec3(), b.as_vec3(), c.as_vec3(), green);
                    }
                }
            }
        } else {
            solid.tri(Vec3::new(-hx, -hy, z), Vec3::new(hx, -hy, z), Vec3::new(hx, hy, z), bc);
            solid.tri(Vec3::new(-hx, -hy, z), Vec3::new(hx, hy, z), Vec3::new(-hx, hy, z), bc);
        }
        let gc = crate::theme::grid_color();
        let ga = crate::theme::grid_axis_color();
        let mut x = -150.0f32;
        while x <= 150.0 {
            lines.line(Vec3::new(x, -hy, 0.0), Vec3::new(x, hy, 0.0), if x == 0.0 { ga } else { gc });
            x += 10.0;
        }
        let mut y = -160.0f32;
        while y <= 160.0 {
            lines.line(Vec3::new(-hx, y, 0.0), Vec3::new(hx, y, 0.0), if y == 0.0 { ga } else { gc });
            y += 10.0;
        }
        let (mx, my) = (p.bed_multi[0] as f32 / 2.0, p.bed_multi[1] as f32 / 2.0);
        let rc = [0.2, 0.55, 0.3, 1.0];
        for (a, b) in [((-mx, -my), (mx, -my)), ((mx, -my), (mx, my)), ((mx, my), (-mx, my)), ((-mx, my), (-mx, -my))] {
            lines.line(Vec3::new(a.0, a.1, 0.02), Vec3::new(b.0, b.1, 0.02), rc);
        }
        lines.line(Vec3::new(-hx, -hy, 0.03), Vec3::new(-hx + 30.0, -hy, 0.03), [0.9, 0.1, 0.1, 1.0]);
        lines.line(Vec3::new(-hx, -hy, 0.03), Vec3::new(-hx, -hy + 30.0, 0.03), [0.1, 0.7, 0.1, 1.0]);
        lines.line(Vec3::new(-hx, -hy, 0.03), Vec3::new(-hx, -hy, 30.0), [0.1, 0.3, 0.9, 1.0]);
        self.renderer.lock().unwrap().set_batches(vec![solid, lines, overlay, holes]);
    }

    fn pick(&mut self, rect: Rect, pos: Pos2) -> Option<Hit> {
        let (o, d) = self.camera.ray(rect, pos);
        let mut best: Option<(f64, Hit)> = None;
        for (i, e) in self.entries.iter_mut().enumerate() {
            let bvh = e.bvh.get_or_insert_with(|| Arc::new(Bvh::build(&e.mesh))).clone();
            if let Some((t, tri)) = bvh.raycast(&e.mesh, o, d, None) {
                // prefer solids over holes when both are hit at similar depth
                let t_adj = if e.hole { t + 0.01 } else { t };
                if best.as_ref().map(|b| t_adj < b.0).unwrap_or(true) {
                    best = Some((t_adj, Hit { entry: i, tri, point: o + d * t }));
                }
            }
        }
        best.map(|b| b.1)
    }

    // ---------------------------------------------------------- painting

    /// Where a decal would go for this hover/click: (object id, local frame, world frame).
    fn decal_frame(&self, h: &Hit) -> Option<(u64, crate::decal::Frame, crate::decal::Frame)> {
        let d = self.decal.as_ref()?;
        let e = self.entries.get(h.entry)?;
        if e.hole || (h.tri as usize) >= e.mesh.tris.len() {
            return None;
        }
        let o = self.doc.find(e.id)?;
        let iv = self.camera.view().inverse();
        let (back, cam_up) = (iv.transform_vector3(DVec3::Z).normalize(), iv.transform_vector3(DVec3::Y).normalize());
        let n = if d.from_view {
            back
        } else {
            let (n, _) = e.mesh.tri_normal_area(h.tri as usize);
            if n.dot(back) < 0.0 { back } else { n }
        };
        let wf = d.frame(h.point, n, DVec3::Z, cam_up);
        let inv = o.transform().inverse();
        let lf = crate::decal::Frame {
            centre: inv.transform_point3(wf.centre),
            n: inv.transform_vector3(wf.n).normalize(),
            right: inv.transform_vector3(wf.right).normalize(),
            up: inv.transform_vector3(wf.up).normalize(),
        };
        Some((o.id, lf, wf))
    }

    fn stext_frame(&self, h: &Hit) -> Option<(u64, crate::surface_text::Frame)> {
        let e = self.entries.get(h.entry)?;
        if e.hole || (h.tri as usize) >= e.mesh.tris.len() {
            return None;
        }
        let iv = self.camera.view().inverse();
        let (back, cam_up) = (iv.transform_vector3(DVec3::Z).normalize(), iv.transform_vector3(DVec3::Y).normalize());
        let n = if self.stext.from_view {
            back
        } else {
            let (n, _) = e.mesh.tri_normal_area(h.tri as usize);
            if n.dot(back) < 0.0 { back } else { n }
        };
        Some((e.id, self.stext.frame(h.point, n, cam_up)))
    }

    fn apply_stext(&mut self, h: &Hit) {
        let Some((id, wf)) = self.stext_frame(h) else { return };
        let Some(o) = self.doc.find(id).cloned() else { return };
        if o.locked {
            self.status = "That part is locked.".into();
            return;
        }
        let mut wm = self.cache.world_mesh(&o);
        wm.fill_unset_color(o.color);
        match self.stext.apply(&wm, &wf) {
            Ok(mut m) => {
                let inv = o.transform().inverse();
                for v in &mut m.verts {
                    *v = inv.transform_point3(*v);
                }
                crate::shapes::orient_outward(&mut m);
                let (mm, size, off) = normalize_mesh(m);
                // the part may have grown (raised text): keep it where it was
                if let Some(ob) = self.doc.find_mut(id) {
                    // keep every point where it was: solve for the new position given the new size
                    let mir = DVec3::new(if ob.mirror[0] { -1.0 } else { 1.0 }, if ob.mirror[1] { -1.0 } else { 1.0 }, if ob.mirror[2] { -1.0 } else { 1.0 });
                    let rm = |v: DVec3| ob.rotation() * (v * mir);
                    let half = DVec3::new(0.0, 0.0, ob.size.z * 0.5);
                    let half2 = DVec3::new(0.0, 0.0, size.z * 0.5);
                    ob.pos = ob.pos + half - half2 + rm(off - half + half2);
                    ob.size = size;
                    ob.kind = Kind::Mesh(Arc::new(mm));
                    ob.paint = None;
                }
                self.selection = vec![id];
                self.touch();
                self.status = format!("{} '{}' on '{}'. Ctrl+Z undoes it.", if self.stext.engrave { "Cut" } else { "Raised" }, self.stext.text, o.name);
            }
            Err(e) => self.status = e,
        }
    }

    fn stext_panel(&mut self, ui: &mut egui::Ui) {
        crate::theme::section(ui, "Text on a part");
        ui.label("Move over a part to place the text, then click.");
        let st = &mut self.stext;
        ui.add(egui::TextEdit::singleline(&mut st.text).hint_text("Your text"));
        ui.horizontal(|ui| {
            ui.radio_value(&mut st.engrave, false, "Raised");
            ui.radio_value(&mut st.engrave, true, "Cut in");
        });
        ui.add(egui::Slider::new(&mut st.height, 2.0..=80.0).text("letter height (mm)"));
        ui.add(egui::Slider::new(&mut st.depth, 0.2..=5.0).text(if st.engrave { "depth (mm)" } else { "raised by (mm)" }));
        ui.add(egui::Slider::new(&mut st.rotation, -180.0..=180.0).text("turn (°)"));
        ui.horizontal(|ui| {
            ui.label("Font");
            ui.radio_value(&mut st.font, crate::shapes::FontChoice::Sans, "Sans");
            ui.radio_value(&mut st.font, crate::shapes::FontChoice::Mono, "Mono");
        });
        ui.horizontal_wrapped(|ui| {
            ui.label("Colour");
            for (i, f) in self.doc.filaments.iter().enumerate() {
                let (r, resp) = ui.allocate_exact_size(Vec2::splat(18.0), Sense::click());
                ui.painter().rect_filled(r, 3.0, c32(f.color));
                if st.color as usize == i {
                    ui.painter().rect_stroke(r, 3.0, Stroke::new(2.0, crate::theme::accent()), egui::StrokeKind::Outside);
                }
                if resp.on_hover_text(&f.name).clicked() {
                    st.color = i as u8;
                }
            }
        });
        ui.checkbox(&mut st.from_view, "Project from my view").on_hover_text("Off: lies flat on the face you point at. On: straight from the screen — good for round parts.");
        ui.label(RichText::new("Letters at least 5 mm tall and 0.6 mm deep print cleanly. Cut-in letters are filled with the colour you pick.").small().weak());
        if ui.button("Done").clicked() {
            self.tool = Tool::Select;
        }
    }

    fn apply_decal(&mut self, h: &Hit) {
        let Some((id, lf, _)) = self.decal_frame(h) else { return };
        let Some(o) = self.doc.find(id).cloned() else { return };
        if o.locked {
            self.status = "That part is locked.".into();
            return;
        }
        let Some(d) = self.decal.clone() else { return };
        let mut m = (*self.cache.base_mesh(&o)).clone();
        if let Some(p) = o.paint.as_ref().filter(|p| p.len() == m.colors.len()) {
            for (c, &pc) in m.colors.iter_mut().zip(p) {
                if pc != NO_COLOR {
                    *c = pc;
                }
            }
        }
        m.fill_unset_color(o.color);
        let (out, n) = d.apply(&m, &lf, &self.doc.filaments);
        if n == 0 {
            self.status = "Nothing to paint there — try a face that points toward you.".into();
            return;
        }
        if let Some(ob) = self.doc.find_mut(id) {
            ob.kind = Kind::Mesh(Arc::new(out));
            ob.paint = None;
        }
        self.selection = vec![id];
        self.touch();
        self.tool = Tool::Select;
        self.status = "Picture painted on. Ctrl+Z (Cmd+Z on Mac) to undo; the part keeps its size and position but its shape settings no longer apply.".into();
    }

    fn decal_panel(&mut self, ui: &mut egui::Ui) {
        crate::theme::section(ui, "Picture on a part");
        let Some(d) = &mut self.decal else {
            ui.label(RichText::new("No picture loaded. Use File > Picture to 3D… and choose \"On a part's surface\".").weak());
            return;
        };
        ui.label("Move over a part to see where the picture lands, then click to paint it on.");
        if let Some(t) = &self.decal_tex {
            let w = 200.0f32;
            let h = (w * d.pic.h as f32 / d.pic.w.max(1) as f32).min(160.0);
            ui.add(egui::Image::new(t).fit_to_exact_size(Vec2::new(w, h)));
        }
        ui.add(egui::Slider::new(&mut d.width, 5.0..=250.0).text("width (mm)"));
        ui.add(egui::Slider::new(&mut d.rotation, -180.0..=180.0).text("turn (°)"));
        ui.checkbox(&mut d.skip_background, "Leave the background unpainted");
        ui.checkbox(&mut d.from_view, "Project from my view").on_hover_text("Off: the picture lies flat on the face you point at. On: it is projected straight from the screen — best for wrapping around round parts.");
        ui.add_space(4.0);
        if ui.button("Cancel").clicked() {
            self.tool = Tool::Select;
        }
    }

    fn start_preview(&mut self) {
        let objs: Vec<Mesh> = crate::io::collect_export(&self.doc, &mut self.cache).into_iter().map(|o| o.mesh).collect();
        let est = crate::preview::estimate(&objs, &self.doc.filaments);
        let layer = match &self.preview {
            Some(p) if p.layer < p.est.layers => p.layer.min(est.layers),
            _ => est.layers,
        };
        self.preview = Some(PreviewState { meshes: objs, est, merges: None, layer, edits: self.edits });
    }

    fn preview_panel(&mut self, ui: &mut egui::Ui) {
        if self.preview.as_ref().map(|p| p.edits != self.edits).unwrap_or(false) {
            self.start_preview();
            self.geometry_dirty = true;
        }
        let fils = self.doc.filaments.clone();
        let Some(pv) = &mut self.preview else { return };
        crate::theme::section(ui, "Print preview");
        if pv.meshes.is_empty() {
            ui.label("Nothing to print yet.");
            return;
        }
        let e = &pv.est;
        let before = pv.layer;
        ui.horizontal(|ui| {
            if ui.small_button("◀").clicked() && pv.layer > 1 {
                pv.layer -= 1;
            }
            ui.spacing_mut().slider_width = (ui.available_width() - 40.0).max(80.0);
            ui.add(egui::Slider::new(&mut pv.layer, 1..=e.layers).show_value(false));
            if ui.small_button("▶").clicked() && pv.layer < e.layers {
                pv.layer += 1;
            }
        });
        let l = pv.layer;
        ui.label(format!("Layer {} of {}  ·  {:.1} mm", l, e.layers, l as f64 * crate::preview::LAYER_H));
        let m = e.layer_colors.get(l - 1).copied().unwrap_or(0);
        ui.horizontal_wrapped(|ui| {
            ui.label("Colours on this layer:");
            for c in 0..64u8 {
                if m & (1 << c) != 0 {
                    let (r, _) = ui.allocate_exact_size(Vec2::splat(14.0), Sense::hover());
                    ui.painter().rect_filled(r, 3.0, c32(fils.get(c as usize).map(|f| f.color).unwrap_or([200, 200, 200])));
                }
            }
            let s = e.swaps_per_layer.get(l - 1).copied().unwrap_or(0);
            if s > 0 {
                ui.label(RichText::new(format!("{s} change{}", if s == 1 { "" } else { "s" })).weak());
            }
        });
        if pv.layer != before {
            self.geometry_dirty = true;
        }
        let e = &self.preview.as_ref().unwrap().est;
        ui.add_space(6.0);
        crate::theme::section(ui, "Estimate (Bambu Lab H2C, 0.2 mm layers)");
        egui::Grid::new("pv_est").num_columns(2).spacing([12.0, 4.0]).show(ui, |ui| {
            ui.label("Print time");
            ui.label(RichText::new(format!("about {}", crate::preview::fmt_time(e.time_s))).strong());
            ui.end_row();
            ui.label("Colour changes");
            ui.label(RichText::new(e.swaps.to_string()).strong());
            ui.end_row();
            ui.label("Change waste");
            ui.label(format!("≈ {:.1} g", e.waste_g));
            ui.end_row();
            let total: f64 = e.grams.iter().map(|g| g.1).sum::<f64>() + e.waste_g;
            ui.label("Filament total");
            ui.label(RichText::new(format!("≈ {total:.0} g")).strong());
            ui.end_row();
        });
        ui.add_space(4.0);
        for (c, g) in &e.grams {
            ui.horizontal(|ui| {
                let f = fils.get(*c as usize);
                let (r, _) = ui.allocate_exact_size(Vec2::splat(14.0), Sense::hover());
                ui.painter().rect_filled(r, 3.0, c32(f.map(|f| f.color).unwrap_or([200, 200, 200])));
                ui.label(format!("{} {}", f.map(|f| f.name.as_str()).unwrap_or("?"), f.map(|f| f.material.as_str()).unwrap_or("")));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(format!("{g:.1} g"));
                });
            });
        }
        if e.colors_used > 7 {
            ui.colored_label(Color32::from_rgb(240, 170, 60), format!("{} filaments: more than the H2C's 7 hotends, so some changes need a full purge (slower, more waste).", e.colors_used));
        } else if e.swaps > 300 {
            ui.label(RichText::new("Lots of colour changes. Fewer colours per layer (or colours that start at a layer boundary) print much faster.").small().color(Color32::from_rgb(240, 170, 60)));
        }
        ui.label(RichText::new("Rough estimate (±30%) using standard 15% infill and 2 walls. Bambu Studio shows exact numbers after slicing.").small().weak());
        if e.swaps > 0 {
            ui.add_space(6.0);
            crate::theme::section(ui, "Save time");
            let mut apply: Option<(u8, u8)> = None;
            match &self.preview.as_ref().unwrap().merges {
                None => {
                    if ui.button("Find ways to cut colour changes").clicked() {
                        let pv = self.preview.as_mut().unwrap();
                        pv.merges = Some(crate::preview::merge_suggestions(&pv.meshes, &fils, &pv.est));
                    }
                }
                Some(list) if list.is_empty() => {
                    ui.label(RichText::new("No single colour swap saves any changes — this design is already efficient.").small());
                }
                Some(list) => {
                    for m in list {
                        let (fa, fb) = (fils.get(m.from as usize), fils.get(m.to as usize));
                        ui.horizontal_wrapped(|ui| {
                            for f in [fa, fb] {
                                let (r, _) = ui.allocate_exact_size(Vec2::splat(14.0), Sense::hover());
                                ui.painter().rect_filled(r, 3.0, c32(f.map(|f| f.color).unwrap_or([128; 3])));
                            }
                            let look = if m.distance < 40.0 { "nearly the same colour" } else if m.distance < 120.0 { "a similar colour" } else { "a different colour" };
                            ui.label(format!(
                                "Print {} as {} ({look}): {} fewer changes, about {} faster",
                                fa.map(|f| f.name.as_str()).unwrap_or("?"),
                                fb.map(|f| f.name.as_str()).unwrap_or("?"),
                                m.swaps_saved,
                                crate::preview::fmt_time(m.time_saved_s)
                            ));
                            if ui.small_button("Apply").clicked() {
                                apply = Some((m.from, m.to));
                            }
                        });
                    }
                    ui.label(RichText::new("Apply recolours the design (Ctrl+Z undoes it).").small().weak());
                }
            }
            if let Some((from, to)) = apply {
                self.remap_color(from, to);
            }
        }
        if ui.button("Close preview").clicked() {
            self.preview = None;
            self.geometry_dirty = true;
        }
    }

    /// Filament slots actually used by visible parts (object colours and painting).
    fn used_slots(&self) -> Vec<u8> {
        let mut used = [false; 256];
        for o in &self.doc.objects {
            if o.hole || !o.visible {
                continue;
            }
            used[o.color as usize] = true;
            for &c in o.paint.iter().flatten() {
                used[c as usize] = true;
            }
            if let Kind::Mesh(m) = &o.kind {
                for &c in &m.colors {
                    used[c as usize] = true;
                }
            }
        }
        used[NO_COLOR as usize] = false;
        (0..255u8).filter(|&c| used[c as usize]).collect()
    }

    fn history_window(&mut self, ctx: &egui::Context) {
        let Some(list) = &self.history else { return };
        let mut open = true;
        let mut restore: Option<PathBuf> = None;
        let mut copy: Option<PathBuf> = None;
        let name = self.file.as_ref().and_then(|f| f.file_name()).map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
        egui::Window::new("Version history").open(&mut open).default_width(460.0).resizable(true).show(ctx, |ui| {
            ui.label(RichText::new(format!("Every save of {name} is kept here (the last 100). Restoring loads that version; your current design stays in undo, so Ctrl+Z brings it back.")).small().weak());
            if list.is_empty() {
                ui.label("No saved versions yet — they appear from the next save on.");
            }
            egui::ScrollArea::vertical().max_height(380.0).show(ui, |ui| {
                egui::Grid::new("hist").num_columns(4).striped(true).spacing([10.0, 6.0]).show(ui, |ui| {
                    for (i, v) in list.iter().enumerate() {
                        ui.label(RichText::new(&v.when).strong());
                        ui.label(RichText::new(format!("{} part{} · {} KB{}", v.objects, if v.objects == 1 { "" } else { "s" }, (v.bytes + 1023) / 1024, if i == 0 { " · latest" } else { "" })).weak());
                        if ui.button("Restore").clicked() {
                            restore = Some(v.path.clone());
                        }
                        if ui.button("Save a copy…").clicked() {
                            copy = Some(v.path.clone());
                        }
                        ui.end_row();
                    }
                });
            });
        });
        if let Some(p) = restore {
            match io::load_project(&p) {
                Ok(d) => {
                    self.doc = d;
                    self.selection.clear();
                    self.touch();
                    self.status = "Restored an earlier version. Save to keep it, or Ctrl+Z to go back.".into();
                    self.history = None;
                    return;
                }
                Err(e) => self.status = format!("Couldn't open that version: {e}"),
            }
        }
        if let Some(p) = copy {
            if let Some(dest) = rfd::FileDialog::new().add_filter("RoboForge project", &["pforge"]).set_file_name("earlier version.pforge").save_file() {
                let dest = if dest.extension().is_none() { dest.with_extension("pforge") } else { dest };
                self.status = match std::fs::copy(&p, &dest) {
                    Ok(_) => format!("Saved a copy as {}", dest.display()),
                    Err(e) => format!("Couldn't copy: {e}"),
                };
            }
        }
        if !open {
            self.history = None;
        }
    }

    fn my_filaments_window(&mut self, ctx: &egui::Context) {
        let Some(lib) = &mut self.my_fils else { return };
        let mut open = true;
        let mut add: Option<Filament> = None;
        let mut del: Option<usize> = None;
        let mut save_all = false;
        egui::Window::new("My Filaments").open(&mut open).collapsible(false).resizable(true).default_width(420.0).show(ctx, |ui| {
            ui.label(RichText::new("Spools you've saved with ★. They're kept on this computer for every design.").small().weak());
            if lib.is_empty() {
                ui.label("Nothing saved yet. Set up a filament in the Filaments list (colour, name, type), then click its ★.");
            }
            egui::ScrollArea::vertical().max_height(360.0).show(ui, |ui| {
                for (i, f) in lib.iter().enumerate() {
                    ui.horizontal(|ui| {
                        let (r, _) = ui.allocate_exact_size(Vec2::new(22.0, 16.0), Sense::hover());
                        ui.painter().rect_filled(r, 3.0, c32(f.color));
                        ui.label(RichText::new(&f.name).strong());
                        ui.label(RichText::new(format!("{} · {}", crate::materials::short(&f.material), f.hex())).weak());
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.small_button("🗑").on_hover_text("Remove from My Filaments").clicked() {
                                del = Some(i);
                            }
                            if ui.button("Add to design").clicked() {
                                add = Some(f.clone());
                            }
                        });
                    });
                }
            });
            ui.separator();
            if ui.button("★ Save all filaments in this design").clicked() {
                save_all = true;
            }
        });
        if let Some(i) = del {
            lib.remove(i);
            let _ = crate::materials::save_library(lib);
        }
        if save_all {
            for f in &self.doc.filaments {
                if !lib.iter().any(|x| x.name == f.name && x.color == f.color && x.material == f.material) {
                    lib.push(f.clone());
                }
            }
            let _ = crate::materials::save_library(lib);
            self.status = "Saved this design's filaments to My Filaments.".into();
        }
        if let Some(f) = add {
            if let Some(i) = self.doc.filaments.iter().position(|x| x.color == f.color && x.material == f.material) {
                self.status = format!("'{}' is already filament {} in this design.", f.name, i + 1);
            } else if self.doc.filaments.len() >= 24 {
                self.status = "This design already has 24 filaments (the most the H2C can use).".into();
            } else {
                self.status = format!("Added '{}' as filament {}.", f.name, self.doc.filaments.len() + 1);
                self.doc.filaments.push(f);
                self.touch();
            }
        }
        if !open {
            self.my_fils = None;
        }
    }

    fn ai_send(&mut self, ctx: &egui::Context) {
        if self.ai.rx.is_some() {
            return;
        }
        self.ai.fixed_once = false;
        let text = self.ai.input.trim().to_string();
        self.ai.input.clear();
        self.ai_ask(ctx, text);
    }

    /// After the helper builds something that moves: run Try it on the result, so the user
    /// (and the helper, next time it's asked) hears whether it works.
    fn ai_try(&mut self, ctx: &egui::Context) {
        let input = crate::tryit::Input::from_doc(&self.doc, &mut self.cache, &[]);
        if input.objects.is_empty() {
            return;
        }
        let (tx, rx) = std::sync::mpsc::channel();
        let ctx2 = ctx.clone();
        std::thread::spawn(move || {
            let r = crate::tryit::run(input, &crate::tryit::Progress::default());
            // a crank that can't get all the way round, or parts in each other's way, is a fault
            let stuck = r.motions.iter().any(|m| r.pieces[m.piece].name.to_lowercase().contains("wheel") && m.joint.is_turn() && !m.full);
            let bad = !r.close.is_empty() || stuck || r.motions.is_empty() || r.skipped.is_some();
            let lines: Vec<String> = r.lines().into_iter().filter(|l| l.starts_with("[problem]") || l.starts_with("[moves]") || r.skipped.is_some() || l.starts_with("No moving")).map(|l| l.replace("[problem] ", "✖ ").replace("[moves] ", "")).collect();
            let _ = tx.send((lines, bad));
            ctx2.request_repaint();
        });
        self.ai.try_rx = Some(rx);
    }

    fn ai_ask(&mut self, ctx: &egui::Context, text: String) {
        if text.is_empty() || self.ai.rx.is_some() {
            return;
        }
        self.ai.shown.push((true, text.clone()));
        self.ai.history.push(crate::ai::Msg { user: true, text });
        let keep = self.ai.history.len().saturating_sub(10);
        let history: Vec<crate::ai::Msg> = self.ai.history[keep..].to_vec();
        let system = crate::ai::system_prompt(&self.doc, &self.selection);
        let settings = self.ai.settings.clone();
        let (tx, rx) = std::sync::mpsc::channel();
        let ctx2 = ctx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(crate::ai::chat(&settings, &system, &history));
            ctx2.request_repaint();
        });
        self.ai.rx = Some(rx);
        self.ai.started = Some(std::time::Instant::now());
    }

    fn ai_poll(&mut self, ctx: &egui::Context) {
        if let Some(rx) = &self.ai.try_rx {
            if let Ok((lines, bad)) = rx.try_recv() {
                self.ai.try_rx = None;
                let found = lines.join("\n");
                if bad && !self.ai.fixed_once && self.ai.rx.is_none() {
                    // send the helper back once to put it right
                    self.ai.fixed_once = true;
                    self.ai.shown.push((false, format!("▶ I tried it and it isn't right yet:\n{found}\nHaving another go…")));
                    self.ai_ask(ctx, format!("RoboForge tried the design with Try it and found this:\n{found}\nPlease fix it so the wheel turns all the way round and nothing is in anything else's way."));
                    // that follow-up is the program talking, not the user: don't show it as theirs
                    if self.ai.shown.last().is_some_and(|m| m.0) {
                        self.ai.shown.pop();
                    }
                } else {
                    let head = if bad { "▶ I tried it and it still isn't right:" } else { "▶ I tried it and it works:" };
                    let tail = if bad { "\nTell me what to change, or press Ctrl+Z to undo." } else { "\nClick Try it in the ribbon to watch it move." };
                    self.ai.shown.push((false, format!("{head}\n{found}{tail}")));
                    self.ai.history.push(crate::ai::Msg { user: true, text: format!("(RoboForge's Try it result for the design as it is now: {found})") });
                }
            }
        }
        if let Some(rx) = &self.ai.test_rx {
            if let Ok(r) = rx.try_recv() {
                self.ai.test_result = match r {
                    Ok(s) => format!("✔ {s}"),
                    Err(e) => format!("✖ {e}"),
                };
                self.ai.test_rx = None;
            }
        }
        let Some(rx) = &self.ai.rx else { return };
        let Ok(r) = rx.try_recv() else { return };
        self.ai.rx = None;
        match r {
            Err(e) => {
                self.ai.history.pop();
                self.ai.shown.push((false, format!("⚠ {e}")));
            }
            Ok(reply) => {
                let raw: String = reply.chars().take(6000).collect();
                match crate::ai::extract_json(&reply) {
                    Some(plan) if plan["actions"].as_array().map(|a| !a.is_empty()).unwrap_or(false) => {
                        let r = crate::ai::apply(&plan, &mut self.doc, &mut self.cache);
                        // the app's font has no arrow glyphs: models like to type them
                        let mut msg = if r.say.is_empty() { "Done.".to_string() } else { r.say.replace(['→', '➜', '➔', '⇒'], ">").replace('←', "<") };
                        for n in &r.notes {
                            msg.push_str(&format!("\n{n}"));
                        }
                        if !r.problems.is_empty() {
                            msg.push_str(&format!("\n(Skipped: {})", r.problems.join("; ")));
                        }
                        msg.push_str("\nNot right? Ctrl+Z undoes it, or tell me what to change.");
                        // anything with a crank or gears in it gets tried, whether the helper just
                        // built it or just changed something near it
                        let has_crank = self.doc.objects.iter().any(|o| matches!(&o.kind, Kind::Shape(crate::shapes::Shape::Extra { key, .. }) if key == "crank_wheel"));
                        if r.mechanisms > 0 || has_crank || crate::gears::has_gears(&self.doc) {
                            self.ai_try(ctx);
                        }
                        self.ai.shown.push((false, msg));
                        self.ai.history.push(crate::ai::Msg { user: false, text: raw });
                        if !r.changed.is_empty() {
                            self.selection = r.changed.clone();
                        }
                        self.touch();
                        self.status = "AI helper changed the design.".into();
                    }
                    Some(plan) => {
                        let say = plan["say"].as_str().unwrap_or("(no changes)").to_string();
                        self.ai.shown.push((false, say));
                        self.ai.history.push(crate::ai::Msg { user: false, text: raw });
                    }
                    None => {
                        let t: String = reply.trim().chars().take(600).collect();
                        self.ai.shown.push((false, format!("{t}\n\n(The AI didn't send a plan RoboForge can build. Try rephrasing, or a bigger model.)")));
                        self.ai.history.push(crate::ai::Msg { user: false, text: raw });
                    }
                }
            }
        }
    }

    fn ai_window(&mut self, ctx: &egui::Context) {
        self.ai_poll(ctx);
        if !self.ai.open {
            return;
        }
        let mut open = true;
        let mut send = false;
        let mut test = false;
        egui::Window::new("✨ AI helper").open(&mut open).default_width(400.0).default_pos([300.0, 120.0]).resizable(true).show(ctx, |ui| {
            let busy = self.ai.rx.is_some();
            ui.horizontal(|ui| {
                let who = match self.ai.settings.provider {
                    crate::ai::Provider::OpenAi => format!("Local / OpenAI-style · {}", if self.ai.settings.model.is_empty() { "default model" } else { &self.ai.settings.model }),
                    crate::ai::Provider::Anthropic => format!("Claude · {}", if self.ai.settings.model.is_empty() { "claude-sonnet-5-5" } else { &self.ai.settings.model }),
                };
                ui.label(RichText::new(who).small().weak());
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.small_button(if self.ai.show_settings { "Hide settings" } else { "⚙ Settings" }).clicked() {
                        self.ai.show_settings = !self.ai.show_settings;
                    }
                    if ui.small_button("New chat").on_hover_text("Forget the conversation (the design stays)").clicked() {
                        self.ai.shown.clear();
                        self.ai.history.clear();
                    }
                });
            });
            if self.ai.show_settings {
                egui::Frame::group(ui.style()).show(ui, |ui| {
                    let st = &mut self.ai.settings;
                    ui.horizontal(|ui| {
                        if ui.radio_value(&mut st.provider, crate::ai::Provider::OpenAi, "Local model (llama.cpp, Ollama, LM Studio…)").clicked() && st.url.contains("anthropic") {
                            st.url = "http://localhost:8080/v1".into();
                        }
                    });
                    ui.radio_value(&mut st.provider, crate::ai::Provider::Anthropic, "Claude (Anthropic API key)");
                    egui::Grid::new("ai_set").num_columns(2).show(ui, |ui| {
                        if st.provider == crate::ai::Provider::OpenAi {
                            ui.label("Address");
                            ui.add(egui::TextEdit::singleline(&mut st.url).desired_width(240.0)).on_hover_text("llama.cpp server: http://localhost:8080/v1 · Ollama: http://localhost:11434/v1 · LM Studio: http://localhost:1234/v1 · another PC: use its IP");
                            ui.end_row();
                        }
                        ui.label("Model");
                        ui.add(egui::TextEdit::singleline(&mut st.model).desired_width(240.0).hint_text(if st.provider == crate::ai::Provider::Anthropic { "claude-sonnet-5-5" } else { "blank = whatever is loaded" }));
                        ui.end_row();
                        ui.label("Key");
                        ui.add(egui::TextEdit::singleline(&mut st.key).password(true).desired_width(240.0).hint_text(if st.provider == crate::ai::Provider::Anthropic { "sk-ant-…" } else { "usually blank for local" }));
                        ui.end_row();
                    });
                    ui.horizontal(|ui| {
                        if ui.add_enabled(self.ai.test_rx.is_none(), egui::Button::new("Save & test connection")).clicked() {
                            test = true;
                        }
                        if self.ai.test_rx.is_some() {
                            ui.spinner();
                        }
                    });
                    if !self.ai.test_result.is_empty() {
                        ui.label(RichText::new(&self.ai.test_result).small());
                    }
                    ui.label(RichText::new("Settings (including the key) are stored on this computer only.").small().weak());
                });
            }
            egui::ScrollArea::vertical().max_height(300.0).stick_to_bottom(true).show(ui, |ui| {
                if self.ai.shown.is_empty() {
                    ui.label(RichText::new("Try: \"a 60 mm box with a hinged lid and ROBERT raised on top in blue\", \"a phone stand with my name on the front\", or \"make the selected part 10 mm taller\".").weak());
                }
                for (user, t) in &self.ai.shown {
                    let (bg, al) = if *user { (crate::theme::accent().gamma_multiply(0.25), egui::Align::Max) } else { (Color32::from_gray(45), egui::Align::Min) };
                    ui.with_layout(egui::Layout::top_down(al), |ui| {
                        egui::Frame::new().fill(bg).corner_radius(6.0).inner_margin(6.0).show(ui, |ui| {
                            ui.set_max_width(320.0);
                            ui.label(t);
                        });
                    });
                    ui.add_space(4.0);
                }
                if busy {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        let secs = self.ai.started.map(|s| s.elapsed().as_secs()).unwrap_or(0);
                        ui.label(RichText::new(format!("Thinking… {secs}s (local models can take a minute)")).weak());
                    });
                }
            });
            ui.separator();
            ui.horizontal(|ui| {
                let r = ui.add_enabled(!busy, egui::TextEdit::multiline(&mut self.ai.input).desired_rows(2).desired_width(ui.available_width() - 60.0).hint_text("Describe what to make or change… (Ctrl+V or right-click to paste)"));
                // Ctrl+V backup: if the system paste event didn't arrive, read the clipboard ourselves
                if r.has_focus() {
                    let (ctrl_v, got_paste) = ui.input(|i| {
                        (
                            i.events.iter().any(|e| matches!(e, egui::Event::Key { key: Key::V, pressed: true, modifiers, .. } if modifiers.command)),
                            i.events.iter().any(|e| matches!(e, egui::Event::Paste(_))),
                        )
                    });
                    if ctrl_v && !got_paste {
                        if let Some(t) = clipboard_text() {
                            self.ai.input.push_str(&t);
                        }
                    }
                }
                r.context_menu(|ui| {
                    if ui.button("Paste").clicked() {
                        if let Some(t) = clipboard_text() {
                            self.ai.input.push_str(&t);
                        }
                        ui.close();
                    }
                    if ui.button("Copy all").clicked() {
                        ui.ctx().copy_text(self.ai.input.clone());
                        ui.close();
                    }
                    if ui.button("Clear").clicked() {
                        self.ai.input.clear();
                        ui.close();
                    }
                });
                if r.has_focus() && ui.input(|i| i.key_pressed(Key::Enter) && !i.modifiers.shift) {
                    // Enter sends, Shift+Enter makes a new line
                    if self.ai.input.ends_with('\n') {
                        self.ai.input.pop();
                    }
                    send = true;
                }
                if ui.add_enabled(!busy, egui::Button::new("Send")).clicked() {
                    send = true;
                }
            });
        });
        if test {
            self.ai.settings.save();
            let st = self.ai.settings.clone();
            let (tx, rx) = std::sync::mpsc::channel();
            let c2 = ctx.clone();
            std::thread::spawn(move || {
                let _ = tx.send(crate::ai::test(&st));
                c2.request_repaint();
            });
            self.ai.test_rx = Some(rx);
            self.ai.test_result.clear();
        }
        if send {
            self.ai.settings.save();
            self.ai_send(ctx);
        }
        if self.ai.rx.is_some() || self.ai.try_rx.is_some() {
            ctx.request_repaint_after(std::time::Duration::from_millis(250));
        }
        if !open {
            self.ai.open = false;
        }
    }

    fn apply_thread(&mut self, id: u64) {
        let Some(o) = self.doc.find(id).cloned() else { return };
        let mut wm = self.cache.world_mesh(&o);
        wm.fill_unset_color(o.color);
        let b = wm.bounds();
        let d = self.thread_d.filter(|t| t.0 == id).map(|t| t.1).unwrap_or((b.max.x - b.min.x).min(b.max.y - b.min.y));
        let opts = crate::parts::ThreadOptions {
            outside: self.thread_outside,
            diameter: d,
            pitch: self.thread_pitch,
            length: self.thread_len,
            at_top: self.thread_top,
            gap: crate::settings::fit_gap().unwrap_or(0.2),
        };
        let centre = glam::DVec2::new((b.min.x + b.max.x) / 2.0, (b.min.y + b.max.y) / 2.0);
        match crate::parts::add_thread(&wm, centre, &opts) {
            Ok(mut m) => {
                for c in m.colors.iter_mut() {
                    if *c == NO_COLOR {
                        *c = o.color;
                    }
                }
                let inv = o.transform().inverse();
                for v in &mut m.verts {
                    *v = inv.transform_point3(*v);
                }
                crate::shapes::orient_outward(&mut m);
                if let Some(ob) = self.doc.find_mut(id) {
                    ob.kind = Kind::Mesh(Arc::new(m));
                    ob.paint = None;
                }
                self.touch();
                self.status = format!("Added a {:.1} mm {} (pitch {:.2} mm) to '{}'.", d, if self.thread_outside { "screw thread" } else { "threaded hole" }, self.thread_pitch, o.name);
            }
            Err(e) => self.status = e,
        }
    }

    fn apply_split(&mut self, id: u64) {
        let Some(o) = self.doc.find(id).cloned() else { return };
        let Some((_, axis, at)) = self.split_at.filter(|s| s.0 == id) else { return };
        let mut wm = self.cache.world_mesh(&o);
        wm.fill_unset_color(o.color);
        // files like STL repeat every corner for each triangle: join them so it's one solid
        wm.weld(1e-5);
        // and an inside-out file is turned the right way out
        if crate::tools::is_closed(&wm) && wm.volume() < 0.0 {
            crate::shapes::orient_outward(&mut wm);
        }
        let gap = crate::settings::fit_gap().unwrap_or(0.15).max(0.05);
        let opts = crate::split::SplitOptions { axis, at, pins: self.split_pins, pin_d: self.split_pin_d, pin_len: (self.split_pin_d * 2.0).max(6.0), gap };
        let r = match crate::split::split(&wm, &opts) {
            Ok(r) => r,
            Err(e) => {
                self.status = e;
                return;
            }
        };
        self.doc.objects.retain(|x| x.id != id);
        let mut ids = vec![];
        for (k, m) in [r.low, r.high].into_iter().enumerate() {
            let (mm, size, off) = normalize_mesh(m);
            let nid = self.doc.alloc_id();
            let mut ob = Object::new(nid, &format!("{} (piece {})", o.name, k + 1), Kind::Mesh(Arc::new(mm)), size);
            ob.color = o.color;
            ob.pos = off;
            if k == 1 {
                if axis == 2 {
                    // top piece: put it on the plate, cut face down, beside the bottom piece
                    ob.pos.z = 0.0;
                    ob.pos.x += (wm.bounds().max.x - wm.bounds().min.x) + 10.0;
                } else {
                    ob.pos[axis] += 10.0;
                }
            }
            self.doc.objects.push(ob);
            ids.push(nid);
        }
        let b = wm.bounds();
        for (i, _) in r.pin_spots.iter().enumerate() {
            let nid = self.doc.alloc_id();
            let d = self.split_pin_d;
            let len = (d * 2.0).max(6.0);
            let mut ob = Object::new(nid, "Alignment pin", Kind::Shape(Shape::Cylinder { sides: 32, bevel: 0.4 }), DVec3::new(d, d, len));
            ob.color = o.color;
            ob.pos = DVec3::new(b.min.x + i as f64 * (d + 5.0) + d / 2.0, b.min.y - d - 8.0, 0.0);
            self.doc.objects.push(ob);
            ids.push(nid);
        }
        self.selection = ids;
        self.split_at = None;
        self.touch();
        self.status = if r.pin_spots.is_empty() && self.split_pins {
            "Split into 2 pieces. No room for alignment pins on this cut (needs a thicker cross-section).".into()
        } else {
            format!("Split into 2 pieces{}. Click Make it printable to lay them flat.", if r.pin_spots.is_empty() { String::new() } else { format!(" with {} alignment pin(s)", r.pin_spots.len()) })
        };
    }

    fn big_print_section(&mut self, ui: &mut egui::Ui, id: u64, wb: Aabb) {
        let busy = self.big.job.is_some();
        if self.big.for_id != Some(id) {
            // Smooth is for blocky scans; don't carry it over to the next part by accident
            self.big.for_id = Some(id);
            self.big.smooth = false;
        }
        ui.label(RichText::new("For 3D scans and anything too big for the plate: tidy it up, set the size, then cut it into pieces that fit, with pins or magnets and numbered joining faces.").small().weak());
        let tris = self.doc.find(id).map(|o| self.cache.world_mesh(o).tris.len()).unwrap_or(0);
        ui.add_space(4.0);
        ui.label(RichText::new("1  Tidy up the scan").strong());
        ui.label(RichText::new(format!("Now {} triangles.", group_digits(tris))).small().weak());
        ui.horizontal(|ui| {
            ui.checkbox(&mut self.big.scraps, "Remove floating bits");
            ui.checkbox(&mut self.big.fill, "Fill holes");
            ui.checkbox(&mut self.big.smooth, "Smooth").on_hover_text("Round off a blocky, low-poly model: its triangles are split up and the surface smoothed. Also softens sharp edges, so leave it off for crisp, boxy shapes.");
        });
        ui.horizontal(|ui| {
            ui.label("Detail");
            for (i, (n, tip)) in [("Low", "150,000 triangles — quickest"), ("Medium", "300,000 triangles"), ("High", "600,000 triangles — slowest to cut"), ("Keep all", "Don't reduce")].iter().enumerate() {
                ui.selectable_value(&mut self.big.detail, i, *n).on_hover_text(*tip);
            }
        });
        ui.add(egui::Slider::new(&mut self.big.base_mm, 0.0..=40.0).text("flat base: slice off bottom (mm)"));
        if ui.add_enabled(!busy, egui::Button::new("Tidy up")).on_hover_text("Weld, remove scraps, close holes, smooth if ticked, reduce triangles and flatten the base. Ctrl+Z undoes it.").clicked() {
            self.start_big_clean(id);
        }
        if let Some(r) = &self.big.report {
            let txt = format!(
                "{}{}{}{}",
                if r.smoothed { "Smoothed. " } else { "" },
                if r.holes_filled > 0 { format!("Filled {} hole{}. ", r.holes_filled, if r.holes_filled == 1 { "" } else { "s" }) } else { String::new() },
                if r.scraps_removed > 0 { format!("Removed {} floating bit{}. ", r.scraps_removed, if r.scraps_removed == 1 { "" } else { "s" }) } else { String::new() } + &if r.parts_joined > 1 { format!("Joined {} overlapping parts. ", r.parts_joined) } else { String::new() },
                if r.tris_after < r.tris_before { format!("{} down to {} triangles.", group_digits(r.tris_before), group_digits(r.tris_after)) } else { format!("{} triangles.", group_digits(r.tris_after)) }
            );
            ui.label(RichText::new(txt).small());
            if r.closed {
                ui.label(RichText::new("✔ Closed solid — ready to cut").small().color(crate::theme::export_green()));
            } else {
                ui.label(RichText::new("⚠ Still has gaps. Cutting may fail; try Repair selected mesh (Edit menu), then Tidy up again.").small().color(crate::theme::warn()));
            }
        }
        ui.add_space(6.0);
        ui.label(RichText::new("2  Final size").strong());
        ui.label(RichText::new(format!("Now {:.0} × {:.0} × {:.0} mm. Set W, D or H under Size below with Keep proportions ticked.", wb.size().x, wb.size().y, wb.size().z)).small().weak());
        ui.add_space(6.0);
        ui.label(RichText::new("3  Pieces").strong());
        let p = &self.doc.printer;
        let max = DVec3::new(p.bed[0] - 10.0, p.bed[1] - 10.0, p.height - 10.0);
        let needs_new = self.big.plan.as_ref().map(|(pid, _, b)| *pid != id || (b.size() - wb.size()).length() > 0.01 || (b.min - wb.min).length() > 0.01).unwrap_or(true);
        if needs_new {
            self.big.plan = Some((id, crate::bigprint::auto_plan(&wb, max), wb));
        }
        let mut plan = self.big.plan.as_ref().unwrap().1.clone();
        let mut changed = false;
        for (a, name) in ["Across (X)", "Front to back (Y)", "Height (Z)"].iter().enumerate() {
            let n = plan.cuts[a].len() + 1;
            ui.horizontal(|ui| {
                ui.label(format!("{name}:"));
                if ui.small_button("−").clicked() && n > 1 {
                    plan.cuts[a] = crate::bigprint::evenly(&wb, a, n - 1);
                    changed = true;
                }
                ui.label(RichText::new(format!("{n}")).strong());
                if ui.small_button("+").clicked() && n < 12 {
                    plan.cuts[a] = crate::bigprint::evenly(&wb, a, n + 1);
                    changed = true;
                }
                ui.label(RichText::new(if n == 1 { "piece" } else { "pieces" }).weak());
            });
            for k in 0..plan.cuts[a].len() {
                let lo = if k == 0 { wb.min[a] } else { plan.cuts[a][k - 1] } + 5.0;
                let hi = if k + 1 < plan.cuts[a].len() { plan.cuts[a][k + 1] } else { wb.max[a] } - 5.0;
                if hi > lo {
                    let mut v = plan.cuts[a][k];
                    if ui.add(egui::Slider::new(&mut v, lo..=hi).text(format!("cut {}", k + 1)).fixed_decimals(0)).changed() {
                        plan.cuts[a][k] = v;
                        changed = true;
                    }
                }
            }
        }
        if ui.small_button("Fewest pieces that fit").clicked() {
            plan = crate::bigprint::auto_plan(&wb, max);
            changed = true;
        }
        if changed {
            self.big.plan = Some((id, plan.clone(), wb));
        }
        let cell = crate::bigprint::biggest_cell(&wb, &plan);
        let fits = cell.x <= max.x + 10.0 && cell.y <= max.y + 10.0 && cell.z <= max.z + 10.0;
        let cells: usize = plan.cuts.iter().map(|c| c.len() + 1).product();
        let txt = format!("Up to {cells} pieces · biggest {:.0} × {:.0} × {:.0} mm", cell.x, cell.y, cell.z);
        ui.label(RichText::new(txt).small());
        if fits {
            ui.label(RichText::new("✔ Every piece fits the H2C").small().color(crate::theme::export_green()));
        } else {
            ui.label(RichText::new("✖ Some pieces are too big for the plate — add more pieces").small().color(crate::theme::error()));
        }
        ui.label(RichText::new("The orange planes in the view show the cuts. Move them away from faces and fine details.").small().weak());
        ui.add_space(6.0);
        ui.label(RichText::new("4  Solid or hollow").strong());
        ui.horizontal(|ui| {
            ui.radio_value(&mut self.big.hollow, false, "Solid pieces").on_hover_text("The pieces are solid; the slicer's infill keeps them light");
            ui.radio_value(&mut self.big.hollow, true, "Hollow skin").on_hover_text("Each piece is just a skin, open where it was cut. Uses much less filament.");
        });
        if self.big.hollow {
            ui.add(egui::Slider::new(&mut self.big.skin, 2.0..=10.0).text("skin thickness (mm)").fixed_decimals(1));
            let (jr, jd) = match self.big.joint {
                0 => (self.big.pin_d / 2.0 + 0.15, self.big.pin_depth + 0.5),
                1 => (self.big.mag_d / 2.0 + 0.1, self.big.mag_t + 0.3),
                3 => (0.0, self.big.lip_h + 0.15),
                _ => (0.0, 0.0),
            };
            let (rt, rh) = crate::bigprint::rim_size(self.big.skin, jr, jd);
            ui.checkbox(&mut self.big.rims, format!("Thick walls at the joins ({rt:.0} mm for {rh:.0} mm each side of a cut)"))
                .on_hover_text("The skin is made thick enough along every cut for the pins, magnets or lip to sit inside the wall itself. Steadier joins and more to glue; uses a little more plastic.");
            if self.big.joint == 3 && !self.big.rims && self.big.skin < 5.0 {
                ui.label(RichText::new("⚠ A lip needs a wall at least 5 mm thick: tick Thick walls at the joins, or no lips will be made.").small().color(crate::theme::warn()));
            }
            ui.label(RichText::new(if self.big.rims && self.big.joint == 3 { "The lip and groove sit inside the thick wall at each join; numbers go on small tabs. Parts thinner than two skins stay solid. Supports inside a piece come out through its open side." } else if self.big.rims { "Pins sit inside the thick wall at each join; numbers go on small tabs. Parts thinner than two skins stay solid. Supports inside a piece come out through its open side." } else { "Pins and numbers sit in small solid pads inside the skin. Parts thinner than two skins stay solid. Supports inside a piece come out through its open side." }).small().weak());
        }
        ui.add_space(6.0);
        ui.label(RichText::new("5  Joining the pieces").strong());
        ui.horizontal(|ui| {
            ui.radio_value(&mut self.big.joint, 0, "Pins");
            ui.radio_value(&mut self.big.joint, 1, "Magnets");
            ui.radio_value(&mut self.big.joint, 3, "Lip").on_hover_text("A raised lip round the edge of one piece slots into a groove in the next");
            ui.radio_value(&mut self.big.joint, 2, "Glue only");
        });
        match self.big.joint {
            0 => {
                ui.add(egui::Slider::new(&mut self.big.pin_d, 3.0..=12.0).text("pin diameter (mm)"));
                ui.add(egui::Slider::new(&mut self.big.pin_depth, 4.0..=20.0).text("into each piece (mm)"));
                ui.label(RichText::new("The pins print separately; glue them in as you assemble.").small().weak());
            }
            1 => {
                ui.horizontal(|ui| {
                    ui.label("Magnet");
                    ui.add(egui::DragValue::new(&mut self.big.mag_d).range(3.0..=20.0).speed(0.1).suffix(" mm across"));
                    ui.add(egui::DragValue::new(&mut self.big.mag_t).range(1.0..=10.0).speed(0.1).suffix(" mm thick"));
                });
                ui.label(RichText::new("One pocket on each side of a joint: press or glue in a magnet, checking the poles attract before the glue sets. Lets you take the model apart again.").small().weak());
            }
            3 => {
                ui.add(egui::Slider::new(&mut self.big.lip_w, 1.5..=5.0).text("lip width (mm)").fixed_decimals(1));
                ui.add(egui::Slider::new(&mut self.big.lip_h, 2.0..=8.0).text("lip height (mm)").fixed_decimals(1));
                ui.label(RichText::new("The lower (or left, or front) piece gets a lip just inside its outside edge; the piece it joins gets a matching groove. The pieces line up by themselves and the seam is harder to see. Glue in the groove.").small().weak());
            }
            _ => {}
        }
        ui.checkbox(&mut self.big.labels, "Number the joining faces").on_hover_text("Each joining face gets e.g. \"3-7\": this is piece 3, and it joins piece 7 (whose face says 7-3)");
        ui.checkbox(&mut self.big.maps, "Press a map into each piece (where it goes)").on_hover_text("A small grid of all the pieces on a cut face, with this one filled in, the front marked, and the pieces it joins");
        ui.add_space(4.0);
        let can = !busy && fits && cells > 1;
        if ui.add_enabled(can, egui::Button::new(RichText::new("Cut into pieces").strong())).on_disabled_hover_text(if cells <= 1 { "Add at least one cut" } else if !fits { "Some pieces are still too big" } else { "Working…" }).clicked() {
            self.start_big_cut(id);
        }
        if let Some(job) = &self.big.job {
            let (d, t, what) = job.progress.lock().map(|g| g.clone()).unwrap_or_default();
            if t > 0 {
                ui.add(egui::ProgressBar::new(d as f32 / t as f32).text(format!("{what} {d} of {t}")));
            } else {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(what);
                });
            }
        }
    }

    fn scan_colour_section(&mut self, ui: &mut egui::Ui, id: u64) {
        let Some(sc) = self.scan_cols.get(&id).cloned() else { return };
        ui.label(RichText::new("The scan's colours, boiled down to a few filaments. Choose how many, and which filament prints each one — pick the same filament for two colours to merge them (e.g. a shadow into skin).").small().weak());
        let mut k = sc.palette.colors.len();
        let mut changed = None;
        ui.horizontal(|ui| {
            ui.label("Colours");
            if ui.add(egui::Slider::new(&mut k, 2..=8)).changed() {
                changed = Some(k);
            }
        });
        let mut new_map = sc.map.clone();
        let mut map_changed = false;
        let mut add_new: Option<usize> = None;
        for (i, c) in sc.palette.colors.iter().enumerate() {
            ui.horizontal(|ui| {
                let (r, _) = ui.allocate_exact_size(Vec2::new(26.0, 18.0), Sense::hover());
                ui.painter().rect_filled(r, 4.0, Color32::from_rgb(c[0], c[1], c[2]));
                ui.label(RichText::new(format!("{:>4.1}%", sc.palette.share[i] * 100.0)).monospace().small());
                ui.label(RichText::new("prints as").small().weak());
                let cur = new_map[i] as usize;
                let fil = self.doc.filaments.get(cur).cloned();
                let label = fil.as_ref().map(|f| f.name.clone()).unwrap_or_else(|| "?".into());
                let (sw, _) = ui.allocate_exact_size(Vec2::new(14.0, 14.0), Sense::hover());
                if let Some(f) = &fil {
                    ui.painter().rect_filled(sw, 3.0, Color32::from_rgb(f.color[0], f.color[1], f.color[2]));
                }
                egui::ComboBox::from_id_salt(("scanmap", id, i)).selected_text(label).width(130.0).show_ui(ui, |ui| {
                    for (fi, f) in self.doc.filaments.iter().enumerate() {
                        ui.horizontal(|ui| {
                            let (sw, _) = ui.allocate_exact_size(Vec2::new(12.0, 12.0), Sense::hover());
                            ui.painter().rect_filled(sw, 3.0, Color32::from_rgb(f.color[0], f.color[1], f.color[2]));
                            ui.painter().rect_stroke(sw, 3.0, Stroke::new(1.0, Color32::from_gray(120)), egui::StrokeKind::Inside);
                            if ui.selectable_label(fi == cur, f.name.clone()).clicked() {
                                new_map[i] = fi as u8;
                                map_changed = true;
                            }
                        });
                    }
                    ui.separator();
                    if ui.button("New filament in this colour").clicked() {
                        add_new = Some(i);
                    }
                });
            });
        }
        if let Some(i) = add_new {
            if self.doc.filaments.len() < 24 {
                let c = sc.palette.colors[i];
                self.doc.filaments.push(Filament { name: format!("Scan colour {}", self.doc.filaments.len() + 1), color: c, material: "PLA".into() });
                new_map[i] = (self.doc.filaments.len() - 1) as u8;
                map_changed = true;
            } else {
                self.status = "You already have 24 filaments — pick one of them instead.".into();
            }
        }
        let used: std::collections::HashSet<u8> = new_map.iter().copied().collect();
        ui.label(RichText::new(format!("Prints with {} filament{}.", used.len(), if used.len() == 1 { "" } else { "s" })).small());
        let mut next = None;
        if let Some(k) = changed {
            let palette = crate::scancolor::reduce(&sc.baked, k);
            let map = crate::scancolor::map_to_filaments(&palette, &mut self.doc.filaments);
            next = Some(crate::scancolor::ScanColours { baked: sc.baked.clone(), palette, map });
        } else if map_changed {
            next = Some(crate::scancolor::ScanColours { map: new_map, ..sc.clone() });
        }
        if let Some(n) = next {
            if let Some(o) = self.doc.find_mut(id) {
                if let Kind::Mesh(m) = &o.kind {
                    let mut mm = (**m).clone();
                    n.apply(&mut mm);
                    o.kind = Kind::Mesh(Arc::new(mm));
                }
            }
            self.scan_cols.insert(id, n);
            self.touch();
        }
    }

    fn big_add(&mut self) {
        let Some(p) = rfd::FileDialog::new().add_filter("Big scan or model", &["zip", "glb", "gltf", "obj", "ply", "stl", "3mf"]).pick_file() else { return };
        match crate::bigobjects::add(&p) {
            Ok(it) => {
                self.status = format!("Added {} to Big objects.", it.name);
                self.big_items = None;
                let idx = crate::bigobjects::list().iter().position(|x| x.dir == it.dir);
                if let Some(k) = idx {
                    self.big_items = None;
                    // load it straight away
                    self.big_open_item(it, k);
                }
            }
            Err(e) => self.status = e,
        }
    }

    fn big_open(&mut self, builtin: Option<usize>, user: Option<usize>) {
        if let Some(i) = builtin {
            let b = &crate::bigobjects::BUILTIN[i];
            let (tx, rx) = mpsc::channel();
            std::thread::spawn(move || {
                let r = crate::bigobjects::fetch_builtin(i).and_then(|p| io::import_file(&p));
                let _ = tx.send(r);
            });
            let what = if crate::bigobjects::builtin_cached(i).is_some() { format!("Opening {}…", b.name) } else { format!("Downloading {}…", b.name) };
            self.status = what.clone();
            self.big_load = Some(BigLoad { what, rx, size_mm: Some(b.size_mm), item: None });
        } else if let Some(k) = user {
            if let Some((it, _)) = self.big_items.as_ref().and_then(|v| v.get(k)).cloned() {
                self.big_open_item(it, k);
            }
        }
    }

    fn big_open_item(&mut self, it: crate::bigobjects::Item, _k: usize) {
        let (tx, rx) = mpsc::channel();
        let f = it.file.clone();
        std::thread::spawn(move || {
            let _ = tx.send(io::import_file(&f));
        });
        let what = format!("Opening {}…", it.name);
        self.status = what.clone();
        self.big_load = Some(BigLoad { what, rx, size_mm: None, item: Some(it) });
    }

    fn poll_big_load(&mut self) {
        let Some(l) = &self.big_load else { return };
        let Ok(res) = l.rx.try_recv() else { return };
        let l = self.big_load.take().unwrap();
        match res {
            Err(e) => self.status = e,
            Ok(r) => {
                self.add_imported(r);
                let ids = self.selection.clone();
                if let Some(target) = l.size_mm {
                    for id in &ids {
                        if let Some(o) = self.doc.find_mut(*id) {
                            let f = target / o.size.max_element().max(1e-6);
                            o.size *= f;
                            o.pos.x *= f;
                            o.pos.y *= f;
                        }
                    }
                    self.touch();
                }
                // a thumbnail for the user's own item, the first time
                if let (Some(it), Some(&id)) = (&l.item, ids.first()) {
                    if !it.thumb_path().exists() {
                        if let Some(o) = self.doc.find(id).cloned() {
                            let m = self.cache.world_mesh(&o);
                            let fil: Vec<[u8; 3]> = self.doc.filaments.iter().map(|f| f.color).collect();
                            let base = o.color as usize;
                            let px = crate::thumbs::render_mesh(&m, &|t| {
                                let c = m.colors.get(t).copied().unwrap_or(crate::mesh::NO_COLOR);
                                let i = if c == crate::mesh::NO_COLOR { base } else { c as usize };
                                fil.get(i).copied().unwrap_or([200, 200, 200])
                            });
                            let n = crate::thumbs::THUMB as u32;
                            if let Some(img) = image::RgbaImage::from_raw(n, n, px) {
                                let _ = img.save(it.thumb_path());
                            }
                            self.big_items = None;
                        }
                    }
                }
                let name = l.what.trim_start_matches("Downloading ").trim_start_matches("Opening ").trim_end_matches('…').to_string();
                for id in &ids {
                    if let Some(o) = self.doc.find_mut(*id) {
                        o.name = name.clone();
                    }
                }
                self.fit_view(true);
                self.big.open_next = true;
                let sz = ids.first().map(|&id| self.world_bounds(id).size()).unwrap_or_default();
                self.status = format!("{name} is in ({:.0} × {:.0} × {:.0} mm). Big print is open in the Inspector: Tidy up, choose solid or hollow, then Cut into pieces.", sz.x, sz.y, sz.z);
            }
        }
    }

    /// Show a Big print cut put back together: every piece where it sat in the original,
    /// numbered, with the glue order beside it.
    fn enter_assembly(&mut self, group: u64) {
        let Some(asm) = self.doc.assemblies.iter().find(|a| a.id == group).cloned() else { return };
        let mut pieces = vec![];
        let cur = self.doc.plate;
        let mut lists: Vec<(usize, Vec<Object>)> = vec![(cur, self.doc.objects.clone())];
        for (i, p) in self.doc.plates.iter().enumerate() {
            if i != cur {
                lists.push((i, p.clone()));
            }
        }
        let mut bounds = Aabb::empty();
        for (plate, objs) in lists {
            for o in objs {
                let Some(tag) = o.piece.clone().filter(|t| t.group == group) else { continue };
                let mut o0 = o.clone();
                o0.pos = DVec3::ZERO;
                o0.rot = DVec3::ZERO;
                o0.mirror = [false; 3];
                let mut m = self.cache.world_mesh(&o0);
                let t = DMat4::from_cols_array(&tag.to_orig);
                for v in &mut m.verts {
                    *v = t.transform_point3(*v);
                }
                let b = m.bounds();
                bounds.grow(b.min);
                bounds.grow(b.max);
                pieces.push(AsmPiece { id: o.id, number: tag.number, centre: b.center(), plate, mesh: Arc::new(m) });
            }
        }
        if pieces.is_empty() {
            self.status = "None of this cut's pieces are left in the project.".into();
            return;
        }
        pieces.sort_by_key(|p| p.number);
        let missing = asm.layout.total().saturating_sub(pieces.len());
        let saved = self.camera.clone();
        self.camera.target = bounds.center();
        self.camera.dist = (bounds.size().length() * 1.5).max(80.0);
        self.camera.yaw = -60.0;
        self.camera.pitch = 24.0;
        self.preview = None;
        self.leave_fix();
        self.asm = Some(AsmView { group, name: asm.name.clone(), layout: asm.layout.clone(), size: asm.size, explode: 0.25, pieces, centre: bounds.center(), saved, saved_sel: std::mem::take(&mut self.selection), pdf: None });
        self.geometry_dirty = true;
        self.status = if missing > 0 { format!("{missing} of the pieces have been deleted, so they're missing from the map.") } else { "Assembly map: drag to turn it, click a piece to see where it goes.".into() };
    }

    fn leave_assembly(&mut self) {
        if let Some(a) = self.asm.take() {
            let _ = a.group;
            self.camera = a.saved;
            self.selection = a.saved_sel.into_iter().filter(|id| self.doc.find(*id).is_some()).collect();
        }
        self.geometry_dirty = true;
    }

    /// The pieces' meshes as shown: pulled apart from the middle by the explode amount.
    fn assembly_entries(&mut self) {
        let Some(a) = &self.asm else { return };
        self.entries.clear();
        for p in &a.pieces {
            let off = (p.centre - a.centre) * a.explode as f64;
            let mut m = (*p.mesh).clone();
            m.translate(off);
            let key = p.id ^ (a.explode.to_bits() as u64) << 20;
            self.entries.push(Entry { id: p.id, key, hole: false, mesh: m, bvh: None });
        }
    }

    fn asm_colour(&self, id: u64) -> Option<[u8; 3]> {
        let a = self.asm.as_ref()?;
        let n = a.pieces.iter().find(|p| p.id == id)?.number;
        const PAL: [[u8; 3]; 10] = [[110, 160, 230], [240, 170, 90], [120, 200, 140], [230, 120, 130], [180, 140, 220], [100, 200, 210], [230, 200, 90], [200, 150, 120], [150, 190, 90], [220, 130, 200]];
        Some(PAL[(n - 1) % PAL.len()])
    }

    fn asm_viewport(&mut self, ui: &mut egui::Ui) {
        let rect = ui.available_rect_before_wrap();
        let resp = ui.allocate_rect(rect, Sense::click_and_drag());
        self.last_view_rect = rect;
        let aspect = (rect.width() / rect.height().max(1.0)) as f64;
        let renderer = self.renderer.clone();
        ui.painter().add(egui::PaintCallback {
            rect,
            callback: Arc::new(eframe::egui_glow::CallbackFn::new(move |_info, painter| unsafe {
                renderer.lock().unwrap().paint(painter.gl());
            })),
        });
        // turn, slide, zoom
        let delta = resp.drag_delta();
        if resp.dragged_by(egui::PointerButton::Primary) && !ui.input(|i| i.modifiers.shift) {
            self.camera.yaw -= delta.x as f64 * 0.35;
            self.camera.pitch = (self.camera.pitch + delta.y as f64 * 0.35).clamp(-89.9, 89.9);
        } else if resp.dragged_by(egui::PointerButton::Secondary) || resp.dragged_by(egui::PointerButton::Middle) || resp.dragged_by(egui::PointerButton::Primary) {
            let s = self.camera.dist * 0.0016;
            let v = self.camera.view().inverse();
            self.camera.target += (-v.transform_vector3(DVec3::X) * delta.x as f64 + v.transform_vector3(DVec3::Y) * delta.y as f64) * s;
        }
        if resp.hovered() {
            let (scroll, zoom) = ui.input(|i| (i.smooth_scroll_delta.y, i.zoom_delta()));
            let k = (-(scroll as f64) * 0.0018).exp() / zoom as f64;
            self.camera.dist = (self.camera.dist * k).clamp(5.0, 5000.0);
        }
        self.refresh_world();
        if resp.clicked() {
            if let Some(p) = resp.interact_pointer_pos() {
                self.selection = self.pick(rect, p).map(|h| vec![self.entries[h.entry].id]).unwrap_or_default();
                self.geometry_dirty = true;
            }
        }
        {
            let mut r = self.renderer.lock().unwrap();
            r.view_proj = (self.camera.proj(aspect) * self.camera.view()).as_mat4();
            r.clear = crate::theme::clear_color();
            r.eye = self.camera.eye().as_vec3();
        }
        // the numbers, on each piece
        let painter = ui.painter_at(rect);
        let Some(a) = &self.asm else { return };
        let mut labels: Vec<(f32, Pos2, usize, bool, [u8; 3])> = vec![];
        for p in &a.pieces {
            let c = p.centre + (p.centre - a.centre) * a.explode as f64;
            if let Some(q) = self.camera.project(rect, c) {
                let depth = (c - self.camera.eye()).length() as f32;
                labels.push((depth, q, p.number, self.selection.contains(&p.id), self.asm_colour(p.id).unwrap_or([120, 120, 120])));
            }
        }
        // far ones first, so near numbers sit on top
        labels.sort_by(|x, y| y.0.total_cmp(&x.0));
        for (_, q, n, sel, col) in labels {
            let r = if sel { 17.0 } else { 13.0 };
            let dark = Color32::from_rgb(col[0] / 2, col[1] / 2, col[2] / 2);
            painter.circle_filled(q, r, if sel { Color32::from_rgb(255, 40, 150) } else { dark });
            painter.circle_stroke(q, r, Stroke::new(2.0, Color32::WHITE));
            painter.text(q, egui::Align2::CENTER_CENTER, n.to_string(), egui::FontId::proportional(if sel { 17.0 } else { 13.0 }), Color32::WHITE);
        }
        if a.pdf.is_none() {
            painter.text(rect.left_top() + Vec2::new(12.0, 12.0), egui::Align2::LEFT_TOP, format!("Assembly map — {}", a.name), egui::FontId::proportional(16.0), crate::theme::accent());
        }
    }

    /// The panel beside the assembly view: explode, glue order, the chosen piece, PDF.
    fn asm_window(&mut self, ctx: &egui::Context) {
        let Some(a) = &self.asm else { return };
        if a.pdf.is_some() {
            return; // taking the picture for the PDF
        }
        let layout = a.layout.clone();
        let mut explode = a.explode;
        let sel = self.selection.first().and_then(|id| a.pieces.iter().find(|p| p.id == *id)).map(|p| (p.number, p.plate, p.id));
        let ids: Vec<(usize, u64)> = a.pieces.iter().map(|p| (p.number, p.id)).collect();
        let mut leave = false;
        let mut goto: Option<(usize, u64)> = None;
        let mut pick: Option<u64> = None;
        let mut pdf = false;
        egui::Window::new("Assembly map").collapsible(true).resizable(false).default_width(320.0).anchor(egui::Align2::RIGHT_TOP, [-12.0, 120.0]).show(ctx, |ui| {
            ui.set_width(320.0);
            let [nx, ny, nz] = layout.dims;
            ui.label(RichText::new(format!("{} pieces · {nx} across × {ny} front to back × {nz} high", layout.total())).small().weak());
            ui.add(egui::Slider::new(&mut explode, 0.0..=0.8).text("pull apart").show_value(false));
            ui.separator();
            match sel {
                Some((n, plate, id)) => {
                    ui.label(RichText::new(format!("Piece {n}")).size(16.0).strong());
                    let nb: Vec<String> = layout.neighbours(n).iter().map(|(m, side)| format!("{m} ({side})")).collect();
                    if !nb.is_empty() {
                        ui.label(format!("Joins {}", nb.join(", ")));
                    }
                    ui.label(RichText::new(format!("On plate {}", plate + 1)).small().weak());
                    if ui.button("Show it on its plate").clicked() {
                        goto = Some((plate, id));
                    }
                }
                None => {
                    ui.label(RichText::new("Click a piece to see what it joins.").weak());
                }
            }
            ui.separator();
            ui.label(RichText::new("Glue order").strong());
            egui::ScrollArea::vertical().max_height(260.0).show(ui, |ui| {
                let mut order: Vec<(usize, [usize; 3])> = layout.cells.clone();
                order.sort_by_key(|(n, c)| (c[2], c[1], c[0], *n));
                for (k, (step, (n, _))) in layout.steps().iter().zip(order.iter()).enumerate() {
                    let here = sel.map(|s| s.0) == Some(*n);
                    let r = ui.selectable_label(here, format!("{}. {step}", k + 1));
                    if r.clicked() {
                        pick = ids.iter().find(|x| x.0 == *n).map(|x| x.1);
                    }
                }
            });
            ui.separator();
            ui.label(RichText::new("Each piece also has its own map pressed into a cut face.").small().weak());
            ui.horizontal(|ui| {
                if ui.button(RichText::new("Save as PDF…").strong()).on_hover_text("A page with this picture, a grid of every level and the glue order, to print and keep by your bench").clicked() {
                    pdf = true;
                }
                if ui.button("Back to the plates").clicked() {
                    leave = true;
                }
            });
        });
        if let Some(a) = self.asm.as_mut() {
            if (a.explode - explode).abs() > 1e-4 {
                a.explode = explode;
                self.geometry_dirty = true;
            }
        }
        if let Some(id) = pick {
            self.selection = vec![id];
            self.geometry_dirty = true;
        }
        if pdf {
            let name = self.asm.as_ref().map(|a| a.name.clone()).unwrap_or_default();
            let path = match std::env::var("ROBOFORGE_PDF_TO") {
                Ok(p) => Some(PathBuf::from(p)),
                Err(_) => rfd::FileDialog::new().add_filter("PDF", &["pdf"]).set_file_name(format!("{name} assembly map.pdf")).save_file(),
            };
            if let Some(path) = path {
                if let Some(a) = self.asm.as_mut() {
                    a.pdf = Some((path, 0));
                }
            }
        }
        if let Some((plate, id)) = goto {
            self.leave_assembly();
            self.doc.switch_plate(plate);
            self.selection = vec![id];
            self.geometry_dirty = true;
            self.fit_next = true;
        }
        if leave {
            self.leave_assembly();
        }
    }

    /// Taking the picture for the PDF: wait a couple of frames with the panel hidden, ask for
    /// a screenshot, then crop it to the view and write the file.
    fn asm_pdf_step(&mut self, ctx: &egui::Context) {
        let Some(a) = self.asm.as_mut() else { return };
        let Some((path, frame)) = a.pdf.clone() else { return };
        let shot = ctx.input(|i| i.raw.events.iter().find_map(|e| if let egui::Event::Screenshot { image, .. } = e { Some(image.clone()) } else { None }));
        if let Some(img) = shot {
            let ppp = ctx.pixels_per_point();
            let r = self.last_view_rect;
            let (x0, y0) = ((r.min.x * ppp) as usize, (r.min.y * ppp) as usize);
            let (w, h) = (((r.width() * ppp) as usize).min(img.size[0].saturating_sub(x0)), ((r.height() * ppp) as usize).min(img.size[1].saturating_sub(y0)));
            let mut rgb = Vec::with_capacity(w * h * 3);
            for y in y0..y0 + h {
                for x in x0..x0 + w {
                    let p = img.pixels[y * img.size[0] + x];
                    rgb.extend([p.r(), p.g(), p.b()]);
                }
            }
            let pic = crate::asmpdf::Picture { width: w as u32, height: h as u32, rgb };
            let a = self.asm.as_mut().unwrap();
            a.pdf = None;
            let date = chrono::Local::now().format("%B %-d, %Y").to_string();
            let bytes = crate::asmpdf::build(&a.name, &a.layout, a.size.to_array(), Some(&pic), env!("CARGO_PKG_VERSION"), &date);
            self.status = match std::fs::write(&path, bytes) {
                Ok(()) => format!("Saved the assembly map to {}.", path.display()),
                Err(e) => format!("Couldn't save the PDF: {e}"),
            };
            return;
        }
        if frame == 2 {
            ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::default()));
        }
        if frame > 60 {
            a.pdf = None;
            self.status = "Couldn't take the picture for the PDF.".into();
            return;
        }
        a.pdf = Some((path, frame + 1));
        ctx.request_repaint();
    }

    fn set_tool(&mut self, tool: Tool) {
        self.tool = tool;
        self.measure.clear();
        self.snap_from = None;
        self.pp = None;
        self.raise_cancel();
        self.sculpt_ring = None;
        self.geometry_dirty = true;
    }

    /// The Feature guide's "Show me".
    fn guide_go(&mut self, go: crate::guide::Go) {
        use crate::guide::Go;
        match go {
            Go::None => {}
            Go::Tool(t) => {
                self.set_tool(t);
                self.status = "Tool picked — it's highlighted in the ribbon.".into();
            }
            Go::Sketch => self.sketch = Some(crate::sketch::SketchEditor::new()),
            Go::Ai => self.ai.open = true,
            Go::Overhangs => {
                self.show_overhangs = true;
                self.geometry_dirty = true;
            }
            Go::SeeThrough => {
                self.xray = true;
                self.geometry_dirty = true;
            }
            Go::Preview => {
                if self.preview.is_none() {
                    self.start_preview();
                }
                self.geometry_dirty = true;
            }
            Go::Check => self.start_check(),
            Go::TryIt => self.enter_tryit(),
            Go::MakePrintable => self.make_printable(),
            Go::Library(k) => self.lib_jump = Some(k.to_string()),
            Go::BigPrint => {
                if self.selection.len() == 1 {
                    self.big.open_next = true;
                    self.status = "Big print is open in the Inspector on the right.".into();
                } else {
                    self.lib_jump = Some("big".into());
                    self.status = "Pick a Big object (or select your scan), and Big print opens in the Inspector.".into();
                }
            }
            Go::Shortcuts => self.show_help = true,
            Go::Import => self.import(),
            Go::PictureTo3d => {
                if let Some(p) = rfd::FileDialog::new().add_filter("Pictures", &["png", "jpg", "jpeg", "bmp", "webp", "gif"]).pick_file() {
                    self.open_image(p);
                }
            }
            Go::Updates => {
                self.upd.window = true;
                self.start_update_check(true);
            }
        }
    }

    /// "New to RoboForge?" card, shown until it's answered once.
    fn guide_tip(&mut self, ctx: &egui::Context) {
        if self.guide.tip.is_none() {
            let seen = !crate::settings::get("guide_tip").is_empty() || std::env::var_os("ROBOFORGE_NO_GUIDE_TIP").is_some();
            self.guide.tip = Some(!seen);
        }
        if self.guide.tip != Some(true) || self.guide.open {
            return;
        }
        let mut close = false;
        egui::Window::new("guide-tip").title_bar(false).resizable(false).anchor(egui::Align2::RIGHT_BOTTOM, [-16.0, -40.0]).show(ctx, |ui| {
            ui.set_width(270.0);
            ui.label(RichText::new("New to RoboForge?").strong());
            ui.label("The Feature guide walks you through everything, with short videos for the trickier parts.");
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                if ui.button(RichText::new("Open the Feature guide").strong()).clicked() {
                    self.guide.open = true;
                    close = true;
                }
                if ui.button("Not now").clicked() {
                    close = true;
                }
            });
            ui.label(RichText::new("It's always in the Help menu.").small().weak());
        });
        if close {
            self.guide.tip = Some(false);
            crate::settings::set("guide_tip", &["seen".to_string()]);
        }
    }

    fn guide_window(&mut self, ctx: &egui::Context) {
        if !self.guide.open {
            return;
        }
        use crate::guide::SECTIONS;
        let now = ctx.input(|i| i.time);
        // a clip that finished downloading
        if let Some((name, rx)) = &self.guide.loading {
            match rx.try_recv() {
                Ok(r) => {
                    let name = name.clone();
                    self.guide.loading = None;
                    match r.and_then(crate::guide::Player::new) {
                        Ok(p) => self.guide.clip = Some(GuideClip { name, player: p, tex: None }),
                        Err(e) => self.guide.error = Some((name, e)),
                    }
                }
                Err(mpsc::TryRecvError::Empty) => ctx.request_repaint_after(std::time::Duration::from_millis(100)),
                Err(_) => self.guide.loading = None,
            }
        }
        let mut open = true;
        let mut go = None;
        let max_w = ctx.content_rect().width() - 40.0;
        egui::Window::new("Feature guide").open(&mut open).default_size([940.0, 680.0]).min_width(640.0).min_height(380.0).max_width(max_w).resizable(true).collapsible(false).show(ctx, |ui| {
            ui.horizontal_top(|ui| {
                // the list of features
                ui.vertical(|ui| {
                    ui.set_width(230.0);
                    ui.add(egui::TextEdit::singleline(&mut self.guide.query).hint_text("Search features…").desired_width(222.0));
                    ui.add_space(4.0);
                    let hits: Option<Vec<(usize, usize)>> = if self.guide.query.trim().is_empty() { None } else { Some(crate::guide::search(&self.guide.query)) };
                    egui::ScrollArea::vertical().id_salt("guide-list").auto_shrink([false, false]).show(ui, |ui| {
                        for (si, sec) in SECTIONS.iter().enumerate() {
                            let items: Vec<usize> = (0..sec.features.len()).filter(|fi| hits.as_ref().map(|h| h.contains(&(si, *fi))).unwrap_or(true)).collect();
                            if items.is_empty() {
                                continue;
                            }
                            ui.add_space(4.0);
                            ui.label(RichText::new(sec.name.to_uppercase()).small().strong().weak());
                            for fi in items {
                                let f = &sec.features[fi];
                                let label = if f.clip.is_some() { format!("{}  ▶", f.title) } else { f.title.to_string() };
                                let r = ui.selectable_label(self.guide.sel == (si, fi), label);
                                let r = if f.clip.is_some() { r.on_hover_text("Has a short video") } else { r };
                                if r.clicked() {
                                    self.guide.sel = (si, fi);
                                }
                            }
                        }
                        if hits.as_ref().map(|h| h.is_empty()).unwrap_or(false) {
                            ui.label(RichText::new("Nothing matches. Try another word.").weak());
                        }
                    });
                });
                ui.separator();
                // the chosen feature
                let (si, fi) = self.guide.sel;
                let f = &SECTIONS[si].features[fi];
                ui.vertical(|ui| {
                    ui.set_max_width(ui.available_width());
                    egui::ScrollArea::vertical().id_salt("guide-detail").auto_shrink([false, false]).show(ui, |ui| {
                        ui.label(RichText::new(SECTIONS[si].name).small().weak());
                        ui.label(RichText::new(f.title).heading().strong());
                        ui.add_space(4.0);
                        ui.label(f.what);
                        if let Some(name) = f.clip {
                            ui.add_space(8.0);
                            let w = (ui.available_width() - 8.0).clamp(240.0, 760.0);
                            let showing = self.guide.clip.as_ref().map(|c| c.name == name).unwrap_or(false);
                            if showing {
                                let c = self.guide.clip.as_mut().unwrap();
                                if c.player.advance(now) || c.tex.is_none() {
                                    if let Some(img) = c.player.current.clone() {
                                        match &mut c.tex {
                                            Some(t) => t.set(img, egui::TextureOptions::LINEAR),
                                            None => c.tex = Some(ui.ctx().load_texture("guide-clip", img, egui::TextureOptions::LINEAR)),
                                        }
                                    }
                                }
                                if let Some(t) = &c.tex {
                                    let [iw, ih] = c.player.size;
                                    let h = w * ih as f32 / iw.max(1) as f32;
                                    let r = ui.add(egui::Image::new((t.id(), egui::vec2(w, h))).corner_radius(6.0).sense(Sense::click()));
                                    if r.on_hover_text("Click to pause or play").clicked() {
                                        c.player.paused = !c.player.paused;
                                    }
                                    ui.horizontal(|ui| {
                                        if ui.small_button(if c.player.paused { "▶ Play" } else { "Pause" }).clicked() {
                                            c.player.paused = !c.player.paused;
                                        }
                                        if ui.small_button("Show bigger").clicked() {
                                            self.guide.big = true;
                                        }
                                    });
                                }
                                if !c.player.paused {
                                    ctx.request_repaint_after(std::time::Duration::from_millis(30));
                                }
                            } else if self.guide.loading.as_ref().map(|l| l.0 == name).unwrap_or(false) {
                                ui.horizontal(|ui| {
                                    ui.spinner();
                                    ui.label("Loading the video…");
                                });
                            } else if let Some((_, e)) = self.guide.error.as_ref().filter(|e| e.0 == name) {
                                ui.label(RichText::new(e.clone()).color(crate::theme::warn()));
                                if ui.button("Try again").clicked() {
                                    self.guide.error = None;
                                }
                            } else if self.guide.loading.is_none() {
                                // start loading as soon as a feature with a video is shown
                                let (tx, rx) = mpsc::channel();
                                let n = name.to_string();
                                std::thread::spawn(move || {
                                    let _ = tx.send(crate::guide::fetch_clip(&n));
                                });
                                self.guide.loading = Some((name.to_string(), rx));
                                self.guide.clip = None;
                            }
                        }
                        ui.add_space(8.0);
                        ui.label(RichText::new("How").strong());
                        for (k, st) in f.steps.iter().enumerate() {
                            ui.horizontal_wrapped(|ui| {
                                ui.label(RichText::new(format!("{}.", k + 1)).strong().color(crate::theme::accent()));
                                ui.label(*st);
                            });
                        }
                        if !f.tip.is_empty() {
                            ui.add_space(6.0);
                            ui.label(RichText::new(format!("Tip: {}", f.tip)).small().weak());
                        }
                        ui.add_space(10.0);
                        ui.horizontal(|ui| {
                            if f.go != crate::guide::Go::None && ui.button(RichText::new("Show me").strong()).on_hover_text("Opens the tool or panel for this").clicked() {
                                go = Some(f.go);
                            }
                            let flat: Vec<(usize, usize)> = SECTIONS.iter().enumerate().flat_map(|(a, s)| (0..s.features.len()).map(move |b| (a, b))).collect();
                            let total = flat.len();
                            let pos = flat.iter().position(|x| *x == (si, fi)).unwrap_or(0);
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if ui.add_enabled(pos + 1 < total, egui::Button::new("Next ▶")).clicked() {
                                    self.guide.sel = flat[pos + 1];
                                }
                                ui.label(RichText::new(format!("{} of {total}", pos + 1)).weak());
                                if ui.add_enabled(pos > 0, egui::Button::new("◀ Back")).clicked() {
                                    self.guide.sel = flat[pos - 1];
                                }
                            });
                        });
                    });
                });
            });
        });
        // the video, large
        if self.guide.big {
            let mut bopen = true;
            match &self.guide.clip {
                Some(GuideClip { player, tex: Some(t), .. }) => {
                    let [iw, ih] = player.size;
                    let avail = ctx.content_rect().size() * 0.9;
                    let scale = (avail.x / iw.max(1) as f32).min((avail.y - 40.0) / ih.max(1) as f32).min(1.4);
                    let sz = egui::vec2(iw as f32 * scale, ih as f32 * scale);
                    egui::Window::new("Video").open(&mut bopen).collapsible(false).resizable(false).anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0]).show(ctx, |ui| {
                        ui.add(egui::Image::new((t.id(), sz)).corner_radius(6.0));
                    });
                }
                _ => bopen = false,
            }
            if !bopen {
                self.guide.big = false;
            }
        }
        if !open {
            self.guide.open = false;
            self.guide.clip = None;
            self.guide.big = false;
        }
        if let Some(g) = go {
            self.guide_go(g);
        }
    }


    fn start_update_check(&mut self, manual: bool) {
        if self.upd.checking.is_some() || self.upd.downloading.is_some() || self.upd.ready.is_some() {
            return;
        }
        self.upd.manual = manual;
        self.upd.message = None;
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(crate::updater::check());
        });
        self.upd.checking = Some(rx);
    }

    fn poll_update(&mut self, ctx: &egui::Context) {
        if !self.upd.started {
            self.upd.started = true;
            crate::updater::tidy_after_update();
            if crate::updater::auto_check() && std::env::var_os("ROBOFORGE_NO_UPDATE_CHECK").is_none() {
                self.start_update_check(false);
            }
        }
        if let Some(rx) = &self.upd.checking {
            match rx.try_recv() {
                Ok(r) => {
                    self.upd.checking = None;
                    match r {
                        Ok(Some(rel)) => {
                            let skipped = !self.upd.manual && crate::updater::skipped().as_deref() == Some(rel.version.as_str());
                            self.upd.dismissed = skipped;
                            self.upd.found = Some(rel);
                        }
                        Ok(None) => self.upd.message = Some(format!("You have the newest version, {}.", crate::updater::current())),
                        Err(e) => self.upd.message = Some(e),
                    }
                }
                Err(mpsc::TryRecvError::Empty) => ctx.request_repaint_after(std::time::Duration::from_millis(200)),
                Err(_) => self.upd.checking = None,
            }
        }
        if let Some((rx, _)) = &self.upd.downloading {
            match rx.try_recv() {
                Ok(r) => {
                    self.upd.downloading = None;
                    match r {
                        Ok(()) => {
                            let v = self.upd.found.as_ref().map(|r| r.version.clone()).unwrap_or_default();
                            self.status = format!("RoboForge {v} is installed. Restart to use it.");
                            self.upd.ready = Some(v);
                        }
                        Err(e) => {
                            self.upd.message = Some(e.clone());
                            self.status = e;
                        }
                    }
                }
                Err(mpsc::TryRecvError::Empty) => ctx.request_repaint_after(std::time::Duration::from_millis(150)),
                Err(_) => self.upd.downloading = None,
            }
        }
    }

    fn start_update_install(&mut self) {
        let Some(rel) = self.upd.found.clone() else { return };
        if self.upd.downloading.is_some() {
            return;
        }
        let prog = Arc::new(std::sync::Mutex::new((0u64, rel.size)));
        let pr = prog.clone();
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let r = crate::updater::install(&rel, &|d, t| {
                if let Ok(mut g) = pr.lock() {
                    *g = (d, t);
                }
            });
            let _ = tx.send(r);
        });
        self.upd.message = None;
        self.upd.downloading = Some((rx, prog));
    }

    fn update_bar(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        ui.horizontal(|ui| {
            if let Some(v) = self.upd.ready.clone() {
                ui.label(RichText::new(format!("✔ RoboForge {v} is installed.")).strong().color(crate::theme::export_green()));
                if ui.button(RichText::new("Restart now").strong()).clicked() {
                    self.guarded(PendingAction::Restart, ctx);
                }
                ui.label(RichText::new("or it starts next time you open RoboForge").weak());
            } else if let Some((_, prog)) = &self.upd.downloading {
                let (d, t) = prog.lock().map(|g| *g).unwrap_or((0, 0));
                ui.spinner();
                let v = self.upd.found.as_ref().map(|r| r.version.clone()).unwrap_or_default();
                let frac = if t > 0 { d as f32 / t as f32 } else { 0.0 };
                ui.add(egui::ProgressBar::new(frac).desired_width(260.0).text(format!("Downloading RoboForge {v}… {:.0} of {:.0} MB", d as f64 / 1e6, t as f64 / 1e6)));
            } else if let Some(rel) = self.upd.found.clone() {
                ui.label(RichText::new("⬆").strong().color(crate::theme::accent()));
                ui.label(RichText::new(format!("RoboForge {} is ready (you have {}).", rel.version, crate::updater::current())).strong());
                if ui.button(RichText::new("Update now").strong()).clicked() {
                    self.start_update_install();
                }
                if ui.button("What's new").clicked() {
                    self.upd.window = true;
                }
                if ui.button("Later").clicked() {
                    self.upd.dismissed = true;
                }
                if ui.button("Skip this version").clicked() {
                    crate::updater::skip(&rel.version);
                    self.upd.dismissed = true;
                }
            }
        });
    }

    fn update_window(&mut self, ctx: &egui::Context) {
        if !self.upd.window {
            return;
        }
        let mut open = true;
        egui::Window::new("Updates").open(&mut open).collapsible(false).resizable(true).default_width(460.0).anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0]).show(ctx, |ui| {
            ui.label(format!("You have RoboForge {}.", crate::updater::current()));
            ui.add_space(4.0);
            if self.upd.checking.is_some() {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label("Checking GitHub for a newer version…");
                });
            } else if let Some(v) = self.upd.ready.clone() {
                ui.label(RichText::new(format!("✔ RoboForge {v} is installed.")).strong().color(crate::theme::export_green()));
                if ui.button(RichText::new("Restart now").strong()).clicked() {
                    self.upd.window = false;
                    self.guarded(PendingAction::Restart, ctx);
                }
            } else if let Some(rel) = self.upd.found.clone() {
                ui.label(RichText::new(format!("RoboForge {} is ready.", rel.version)).strong());
                if !rel.notes.is_empty() {
                    ui.label(RichText::new("What's new").strong());
                    egui::ScrollArea::vertical().max_height(260.0).show(ui, |ui| {
                        // changelog bullets wrap onto indented lines: join them back up
                        let mut items: Vec<String> = vec![];
                        for line in rel.notes.lines() {
                            let t = line.trim();
                            if t.is_empty() {
                                continue;
                            }
                            if let Some(rest) = t.strip_prefix("- ") {
                                items.push(rest.to_string());
                            } else if let Some(last) = items.last_mut() {
                                last.push(' ');
                                last.push_str(t);
                            } else {
                                items.push(t.to_string());
                            }
                        }
                        for it in items {
                            ui.label(format!("•  {}", it.replace("**", "").replace(" → ", " > ")));
                        }
                    });
                }
                ui.add_space(4.0);
                if self.upd.downloading.is_some() {
                    ui.label("Downloading… you can keep working.");
                } else if ui.button(RichText::new("Update now").strong()).clicked() {
                    self.start_update_install();
                }
            }
            if let Some(m) = &self.upd.message {
                ui.label(m);
            }
            ui.add_space(4.0);
            ui.label(RichText::new("Updates come from RoboForge's Releases page on GitHub. Your designs and settings are kept.").small().weak());
        });
        if !open {
            self.upd.window = false;
        }
    }

    fn start_big_clean(&mut self, id: u64) {
        let Some(o) = self.doc.find(id).cloned() else { return };
        let mut wm = self.cache.world_mesh(&o);
        wm.fill_unset_color(o.color);
        let opts = crate::bigprint::CleanOptions { remove_scraps: self.big.scraps, fill_holes: self.big.fill, target_tris: [150_000, 300_000, 600_000, 0][self.big.detail.min(3)], smooth: self.big.smooth };
        let base = self.big.base_mm;
        let progress = Arc::new(std::sync::Mutex::new((0, 0, "Tidying up the scan…".to_string())));
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let (m, rep) = crate::bigprint::clean(&wm, &opts);
            let m = if base > 0.0 { crate::bigprint::flat_base(&m, base) } else { m };
            let _ = tx.send(BigDone::Cleaned(m, rep));
        });
        self.big.job = Some(BigJob { id, rx, progress });
        self.status = "Tidying up the scan…".into();
    }

    fn start_big_cut(&mut self, id: u64) {
        let Some(o) = self.doc.find(id).cloned() else { return };
        let Some((_, plan, _)) = self.big.plan.clone() else { return };
        let mut wm = self.cache.world_mesh(&o);
        wm.fill_unset_color(o.color);
        // files like STL repeat every corner for each triangle: join them so it's one solid
        wm.weld(1e-5);
        // and an inside-out file is turned the right way out
        if crate::tools::is_closed(&wm) && wm.volume() < 0.0 {
            crate::shapes::orient_outward(&mut wm);
        }
        let gap = crate::settings::fit_gap().unwrap_or(0.15).max(0.05);
        let joint = match self.big.joint {
            0 => crate::bigprint::Joint::Pins { d: self.big.pin_d, depth: self.big.pin_depth },
            1 => crate::bigprint::Joint::Magnets { d: self.big.mag_d, thick: self.big.mag_t },
            3 => crate::bigprint::Joint::Lip { w: self.big.lip_w, h: self.big.lip_h },
            _ => crate::bigprint::Joint::None,
        };
        let opts = crate::bigprint::CutOptions { joint, gap: if self.big.joint == 1 { 0.1 } else { gap }, labels: self.big.labels, shell: if self.big.hollow { Some(self.big.skin) } else { None }, rims: self.big.rims, maps: self.big.maps };
        let progress = Arc::new(std::sync::Mutex::new((0, 0, "Finding joints…".to_string())));
        let pr = progress.clone();
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let r = crate::bigprint::cut(&wm, &plan, &opts, &|d, t| {
                if let Ok(mut g) = pr.lock() {
                    *g = (d, t, "Cutting piece".into());
                }
            });
            let _ = tx.send(match r {
                Ok(r) => BigDone::Cut(r, joint),
                Err(e) => BigDone::Failed(e),
            });
        });
        self.big.job = Some(BigJob { id, rx, progress });
        self.status = "Cutting into pieces…".into();
    }

    fn poll_big(&mut self) {
        let Some(job) = &self.big.job else { return };
        let Ok(done) = job.rx.try_recv() else { return };
        let id = job.id;
        self.big.job = None;
        let Some(o) = self.doc.find(id).cloned() else { return };
        match done {
            BigDone::Failed(e) => self.status = e,
            BigDone::Cleaned(m, rep) => {
                let (mm, size, off) = normalize_mesh(m);
                if let Some(ob) = self.doc.find_mut(id) {
                    ob.kind = Kind::Mesh(Arc::new(mm));
                    ob.size = size;
                    ob.pos = off;
                    // smoothing can lift the bottom a little: sit it back on the plate
                    ob.pos.z = 0.0;
                    ob.rot = DVec3::ZERO;
                }
                self.status = if rep.closed { "Tidied up — it's a closed solid, ready to cut.".to_string() } else { "Tidied up, but there are still gaps.".to_string() };
                self.big.report = Some(rep);
                self.big.plan = None;
                self.touch();
            }
            BigDone::Cut(r, joint) => {
                // remember where every piece goes, for its assembly map
                let group = self.doc.alloc_id();
                let whole = self.world_bounds(id).size();
                self.doc.assemblies.push(crate::scene::Assembly { id: group, name: o.name.clone(), layout: r.layout.clone(), size: whole });
                self.doc.objects.retain(|x| x.id != id);
                // pieces keep their upright orientation: each one stands on a flat cut face
                let mut items: Vec<(Object, DVec2)> = vec![];
                let npieces = r.pieces.len();
                for p in r.pieces {
                    // a hollow top piece prints better on its closed end than on its open rim
                    let q = crate::tools::upright_or_flipped(&p.mesh);
                    let pm = if q == DQuat::IDENTITY { p.mesh } else { p.mesh.transformed(&DMat4::from_quat(q)) };
                    let (mm, size, off) = normalize_mesh(pm);
                    let nid = self.doc.alloc_id();
                    let mut ob = Object::new(nid, &format!("Piece {}", p.number), Kind::Mesh(Arc::new(mm)), size);
                    ob.color = o.color;
                    // its own mesh -> where it sat: undo the move to the origin, then the flip
                    let to_orig = DMat4::from_quat(q.inverse()) * DMat4::from_translation(off);
                    ob.piece = Some(crate::scene::PieceTag { group, number: p.number, to_orig: to_orig.to_cols_array() });
                    items.push((ob, DVec2::new(size.x, size.y)));
                }
                let mut pins = 0;
                if let crate::bigprint::Joint::Pins { d, depth } = joint {
                    for _ in 0..r.joints {
                        let nid = self.doc.alloc_id();
                        let len = 2.0 * depth;
                        let ob = Object::new(nid, "Joint pin", Kind::Shape(Shape::Cylinder { sides: 32, bevel: 0.4 }), DVec3::new(d, d, len));
                        items.push((ob, DVec2::new(d, d)));
                        pins += 1;
                    }
                }
                let p = &self.doc.printer;
                let spots = crate::bigprint::pack(&items.iter().map(|i| i.1).collect::<Vec<_>>(), DVec2::new(p.bed[0], p.bed[1]), 6.0);
                let plates_needed = spots.iter().map(|s| s.0).max().unwrap_or(0) + 1;
                let first_new = if plates_needed > 1 { Some(self.doc.plate_count()) } else { None };
                for _ in 1..plates_needed {
                    self.doc.add_plate();
                }
                let mut sel = vec![];
                for ((mut ob, sz), (plate, x, y)) in items.into_iter().zip(spots) {
                    ob.pos = DVec3::new(x + sz.x / 2.0, y + sz.y / 2.0, 0.0);
                    if plate == 0 {
                        sel.push(ob.id);
                        self.doc.objects.push(ob);
                    } else if let Some(fp) = first_new {
                        let idx = fp + plate - 1;
                        if self.doc.plates.len() <= idx {
                            self.doc.plates.resize(idx + 1, vec![]);
                        }
                        self.doc.plates[idx].push(ob);
                    }
                }
                self.selection = sel;
                self.big.plan = None;
                self.touch();
                let jt = match joint {
                    crate::bigprint::Joint::Pins { .. } => format!(", {pins} pins to print"),
                    crate::bigprint::Joint::Magnets { d, thick } => format!(", needs {} magnets ({d:.0} × {thick:.0} mm)", r.joints * 2),
                    crate::bigprint::Joint::Lip { .. } => {
                        let faces = r.joints;
                        format!(", lips on {faces} join{}", if faces == 1 { "" } else { "s" })
                    }
                    crate::bigprint::Joint::None => String::new(),
                };
                let saved = if r.volume < r.solid_volume * 0.8 { format!(" The skin uses about {:.0}% of the plastic of solid pieces.", 100.0 * r.volume / r.solid_volume.max(1.0)) } else { String::new() };
                let unl = if r.unlabelled > 0 { format!(" {} joining face(s) were too small for a number.", r.unlabelled) } else { String::new() };
                let maps = if r.maps[0] + r.maps[1] > 0 {
                    if r.maps[2] > 0 { format!(" {} pieces had no room for a map.", r.maps[2]) } else { " Each piece has a map of where it goes.".to_string() }
                } else {
                    String::new()
                };
                self.status = format!("Cut into {npieces} pieces on {} plate{}{jt}.{saved}{unl}{maps} See them together: Assembly map in the Inspector.", plates_needed, if plates_needed == 1 { "" } else { "s" });
            }
        }
    }

    fn apply_edges(&mut self, id: u64) {
        let Some(o) = self.doc.find(id).cloned() else { return };
        let mut wm = self.cache.world_mesh(&o);
        wm.fill_unset_color(o.color);
        let opts = crate::edges::EdgeOptions { radius: self.edge_radius, chamfer: self.edge_chamfer, skip_bottom: self.edge_skip_bottom, min_angle: 30.0 };
        match crate::edges::round_edges(&wm, &opts) {
            Ok(mut m) => {
                let inv = o.transform().inverse();
                for v in &mut m.verts {
                    *v = inv.transform_point3(*v);
                }
                crate::shapes::orient_outward(&mut m);
                if let Some(ob) = self.doc.find_mut(id) {
                    ob.kind = Kind::Mesh(Arc::new(m));
                    ob.paint = None;
                }
                self.touch();
                self.status = format!("{} edges of '{}' by {:.1} mm.", if self.edge_chamfer { "Bevelled" } else { "Rounded" }, o.name, self.edge_radius);
            }
            Err(e) => self.status = e,
        }
    }

    fn apply_hollow(&mut self, id: u64) {
        let Some(o) = self.doc.find(id).cloned() else { return };
        let mut wm = self.cache.world_mesh(&o);
        wm.fill_unset_color(o.color);
        match crate::tools::hollow(&wm, self.hollow_wall, if self.hollow_open { 0.0 } else { self.hollow_drain }, self.hollow_open) {
            Ok(mut m) => {
                let saved = wm.volume() - m.volume();
                let inv = o.transform().inverse();
                for v in &mut m.verts {
                    *v = inv.transform_point3(*v);
                }
                crate::shapes::orient_outward(&mut m);
                if let Some(ob) = self.doc.find_mut(id) {
                    ob.kind = Kind::Mesh(Arc::new(m));
                    ob.paint = None;
                }
                self.touch();
                self.status = format!("Hollowed '{}' with {:.1} mm walls — about {:.0} g less plastic.", o.name, self.hollow_wall, saved / 1000.0 * 1.24);
            }
            Err(e) => self.status = e,
        }
    }

    fn printer_window(&mut self, ctx: &egui::Context) {
        if let Some(rx) = &self.printer_rx {
            loop {
                match rx.try_recv() {
                    Ok(crate::printer::Msg::Connected) => self.printer_msg = "Connected — waiting for the printer's report…".into(),
                    Ok(crate::printer::Msg::Status(s)) => {
                        self.printer_msg.clear();
                        self.printer_status = Some(s);
                    }
                    Ok(crate::printer::Msg::Error(e)) => {
                        self.printer_msg = e;
                        self.printer_rx = None;
                        break;
                    }
                    Err(std::sync::mpsc::TryRecvError::Empty) => break,
                    Err(_) => {
                        self.printer_rx = None;
                        break;
                    }
                }
            }
            ctx.request_repaint_after(std::time::Duration::from_millis(500));
        }
        let Some(conn) = &mut self.printer_win else { return };
        let mut open = true;
        let mut connect = false;
        let mut disconnect = false;
        let live = self.printer_rx.is_some();
        egui::Window::new("Printer status").open(&mut open).resizable(false).default_width(380.0).show(ctx, |ui| {
            if !live {
                egui::Grid::new("printer_conn").num_columns(2).show(ui, |ui| {
                    ui.label("Printer IP address");
                    ui.add(egui::TextEdit::singleline(&mut conn.ip).hint_text("192.168.1.50").desired_width(200.0));
                    ui.end_row();
                    ui.label("Serial number");
                    ui.add(egui::TextEdit::singleline(&mut conn.serial).desired_width(200.0));
                    ui.end_row();
                    ui.label("Access code");
                    ui.add(egui::TextEdit::singleline(&mut conn.code).password(true).desired_width(200.0));
                    ui.end_row();
                });
                ui.label(RichText::new("On the H2C: Settings → Network shows the IP and access code; Settings → Device shows the serial number. The printer must be in LAN Only Mode with Developer Mode on. RoboForge only reads the status — it never controls the printer.").small().weak());
                if ui.add_enabled(!conn.ip.trim().is_empty() && !conn.serial.trim().is_empty() && !conn.code.trim().is_empty(), egui::Button::new(RichText::new("Connect").strong())).clicked() {
                    connect = true;
                }
            } else {
                if let Some(s) = &self.printer_status {
                    ui.heading(s.state_text());
                    if !s.file.is_empty() {
                        ui.label(&s.file);
                    }
                    if s.state == "RUNNING" || s.state == "PAUSE" || s.state == "PREPARE" {
                        ui.add(egui::ProgressBar::new((s.percent / 100.0) as f32).text(format!("{:.0}%", s.percent)));
                        let left = s.remaining_min * 60.0;
                        let done_at = chrono::Local::now() + chrono::Duration::seconds(left as i64);
                        ui.label(format!("{} left · done about {}", crate::preview::fmt_time(left), done_at.format("%-I:%M %p")));
                        if s.layers > 0 {
                            ui.label(format!("Layer {} of {}", s.layer, s.layers));
                        }
                    }
                    ui.label(format!("Nozzle {:.0}°C{}  ·  Bed {:.0}°C{}{}", s.nozzle, if s.nozzle_target > 0.0 { format!(" → {:.0}", s.nozzle_target) } else { String::new() }, s.bed, if s.bed_target > 0.0 { format!(" → {:.0}", s.bed_target) } else { String::new() }, if s.chamber > 0.0 { format!("  ·  Chamber {:.0}°C", s.chamber) } else { String::new() }));
                    if s.error != 0 {
                        ui.colored_label(Color32::from_rgb(240, 110, 90), format!("The printer reports a problem (code {:X}). Check its screen.", s.error));
                    }
                }
                if ui.button("Disconnect").clicked() {
                    disconnect = true;
                }
            }
            if !self.printer_msg.is_empty() {
                ui.colored_label(if live { Color32::GRAY } else { Color32::from_rgb(240, 170, 60) }, &self.printer_msg);
            }
        });
        if connect {
            conn.save();
            self.printer_status = None;
            self.printer_msg = "Connecting…".into();
            self.printer_rx = Some(crate::printer::watch(conn.clone()));
        }
        if disconnect || !open {
            self.printer_rx = None;
            self.printer_status = None;
            self.printer_msg.clear();
        }
        if !open {
            self.printer_win = None;
        }
    }

    fn photo_silhouette(&mut self) {
        let Some(p) = rfd::FileDialog::new().add_filter("Pictures", &["png", "jpg", "jpeg", "webp", "bmp"]).pick_file() else { return };
        let pic = match crate::imaging::load_picture(&p) {
            Ok(pic) => pic,
            Err(e) => {
                self.status = format!("Couldn't open the picture: {e}");
                return;
            }
        };
        // a dark subject on a light background, or the other way round: keep the outline
        // that fills a sensible part of the frame
        let a = crate::makers::trace_picture(&pic, false, 60.0);
        let b = crate::makers::trace_picture(&pic, true, 60.0);
        let area = |o: &Option<Vec<[f64; 2]>>| {
            o.as_ref().map(|v| {
                let pts: Vec<glam::DVec2> = v.iter().map(|q| glam::DVec2::new(q[0], q[1])).collect();
                crate::makers::area(&pts).abs()
            })
        };
        let pick = match (area(&a), area(&b)) {
            (Some(x), Some(y)) => {
                // the subject usually covers less than the whole picture but more than a speck
                let good = |v: f64| (300.0..3000.0).contains(&v);
                if good(x) || !good(y) { a } else { b }
            }
            (Some(_), None) => a,
            (None, Some(_)) => b,
            _ => None,
        };
        let Some(pts) = pick else {
            self.status = "Couldn't find a clear shape in that photo. A photo of one thing on a plain background works best.".into();
            return;
        };
        let shape = Shape::Silhouette { pts, style: 0, thick: 4.0, color2: 1 };
        let size = shape.natural_size().unwrap_or(DVec3::new(60.0, 60.0, 4.0));
        let id = self.doc.alloc_id();
        let name = p.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "Silhouette".into());
        let mut o = Object::new(id, &name, Kind::Shape(shape), size);
        o.pos = self.free_spot(size);
        o.color = (self.doc.objects.len() % self.doc.filaments.len().max(1)) as u8;
        self.doc.objects.push(o);
        self.selection = vec![id];
        self.touch();
        self.status = "Traced the photo. Pick Cut-out, Keychain or Standee in the Inspector.".into();
    }

    fn link_window(&mut self, ctx: &egui::Context) {
        // finished download?
        if let Some(rx) = &self.link_job {
            match rx.try_recv() {
                Ok(Ok(files)) => {
                    self.link_job = None;
                    let dir = std::env::temp_dir().join(format!("roboforge-link-{}", std::process::id()));
                    let _ = std::fs::create_dir_all(&dir);
                    let n = files.len();
                    for (name, bytes) in files.into_iter().take(20) {
                        let safe: String = name.chars().map(|c| if c.is_alphanumeric() || ".-_ ".contains(c) { c } else { '_' }).collect();
                        let p = dir.join(safe);
                        if std::fs::write(&p, bytes).is_ok() {
                            self.import_path(&p);
                        }
                    }
                    self.link_msg = if n > 20 { format!("Imported the first 20 of {n} files.") } else { format!("Imported {n} file(s).") };
                    self.status = format!("{} Check the model page for its licence and credit the maker if you share it.", self.link_msg);
                    self.link_url = None;
                }
                Ok(Err(e)) => {
                    self.link_job = None;
                    self.link_msg = e;
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => ctx.request_repaint_after(std::time::Duration::from_millis(200)),
                Err(_) => self.link_job = None,
            }
        }
        let Some(url) = &mut self.link_url else { return };
        let mut open = true;
        let mut go = false;
        let busy = self.link_job.is_some();
        egui::Window::new("Import from a link").open(&mut open).collapsible(false).resizable(false).default_width(420.0).show(ctx, |ui| {
            ui.label("Paste a link:");
            let r = ui.add_enabled(!busy, egui::TextEdit::singleline(url).desired_width(400.0).hint_text("https://www.thingiverse.com/thing:…"));
            r.context_menu(|ui| {
                if ui.button("Paste").clicked() {
                    if let Some(t) = clipboard_text() {
                        *url = t.trim().to_string();
                    }
                    ui.close();
                }
            });
            if r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                go = true;
            }
            ui.label(RichText::new("Works with Thingiverse pages and direct STL / 3MF / OBJ (or zip) download links. For Printables, right-click a file's download button → Copy link.").small().weak());
            ui.horizontal(|ui| {
                if ui.add_enabled(!busy && !url.trim().is_empty(), egui::Button::new(RichText::new("Import").strong())).clicked() {
                    go = true;
                }
                if busy {
                    ui.spinner();
                    ui.label("Downloading…");
                }
            });
            if !self.link_msg.is_empty() {
                ui.colored_label(Color32::from_rgb(240, 170, 60), &self.link_msg);
            }
        });
        if go && !busy {
            let u = url.clone();
            let (tx, rx) = std::sync::mpsc::channel();
            std::thread::spawn(move || {
                let _ = tx.send(crate::linkimport::fetch(&u));
            });
            self.link_job = Some(rx);
            self.link_msg.clear();
        }
        if !open {
            self.link_url = None;
        }
    }

    fn build_parts_list(&mut self) -> Vec<PartRow> {
        let mut rows: Vec<PartRow> = vec![];
        let fils = self.doc.filaments.clone();
        for p in 0..self.doc.plate_count() {
            let d = self.doc.plate_doc(p);
            for o in d.objects.iter().filter(|o| o.visible && !o.hole) {
                let key = format!("{}|{:.2?}|{}|{}", o.kind_debug(), o.size, o.color, o.name);
                if let Some(r) = rows.iter_mut().find(|r| r.key == key && r.plate == p) {
                    r.count += 1;
                    continue;
                }
                let mut m = self.cache.world_mesh(o);
                m.fill_unset_color(o.color);
                let e = crate::preview::estimate(&[m.clone()], &fils);
                let grams: f64 = e.grams.iter().map(|g| g.1).sum();
                let b = m.bounds();
                rows.push(PartRow { key, plate: p, name: o.name.clone(), color: o.color, size: b.size(), grams, time_s: e.time_s, count: 1 });
            }
        }
        rows
    }

    fn parts_list_window(&mut self, ctx: &egui::Context) {
        let Some(rows) = &self.parts_list else { return };
        let mut open = true;
        let multi = self.doc.plate_count() > 1;
        let fils = self.doc.filaments.clone();
        let mut copy = None;
        egui::Window::new("Parts list").open(&mut open).default_width(560.0).resizable(true).show(ctx, |ui| {
            let (mut tg, mut tt, mut tn) = (0.0, 0.0, 0);
            egui::Grid::new("parts_grid").striped(true).num_columns(if multi { 7 } else { 6 }).show(ui, |ui| {
                if multi {
                    ui.strong("Plate");
                }
                for h in ["", "Part", "How many", "Size (mm)", "Plastic", "Time"] {
                    ui.strong(h);
                }
                ui.end_row();
                for r in rows {
                    if multi {
                        ui.label(format!("{}", r.plate + 1));
                    }
                    let (rect, _) = ui.allocate_exact_size(Vec2::splat(14.0), Sense::hover());
                    ui.painter().rect_filled(rect, 3.0, c32(fils.get(r.color as usize).map(|f| f.color).unwrap_or([128, 128, 128])));
                    ui.label(&r.name);
                    ui.label(format!("×{}", r.count));
                    ui.label(format!("{:.0} × {:.0} × {:.0}", r.size.x, r.size.y, r.size.z));
                    ui.label(format!("{:.0} g", r.grams * r.count as f64));
                    ui.label(crate::preview::fmt_time(r.time_s * r.count as f64));
                    ui.end_row();
                    tg += r.grams * r.count as f64;
                    tt += r.time_s * r.count as f64;
                    tn += r.count;
                }
            });
            ui.separator();
            ui.label(RichText::new(format!("{tn} pieces · about {tg:.0} g · about {} if printed one at a time", crate::preview::fmt_time(tt))).strong());
            ui.label(RichText::new("Plastic and time are rough estimates for each part on its own; Bambu Studio gives exact numbers for a whole plate.").small().weak());
            if ui.button("Copy list").clicked() {
                let mut s = String::new();
                for r in rows {
                    let fil = fils.get(r.color as usize).map(|f| f.name.clone()).unwrap_or_default();
                    s += &format!("{}x {} ({}) - {:.0}x{:.0}x{:.0} mm, {:.0} g\n", r.count, r.name, fil, r.size.x, r.size.y, r.size.z, r.grams * r.count as f64);
                }
                copy = Some(s);
            }
        });
        if let Some(s) = copy {
            ctx.copy_text(s);
            self.status = "Parts list copied.".into();
        }
        if !open {
            self.parts_list = None;
        }
    }

    /// Turn each selected part to its best printing position and set it on the plate.
    fn auto_orient(&mut self) {
        let mut n = 0;
        for id in self.selection.clone() {
            let Some(o) = self.doc.find(id).cloned() else { continue };
            if o.locked {
                continue;
            }
            let before = self.world_bounds(id);
            let wm = self.cache.world_mesh(&o);
            let q = crate::tools::best_orientation(&wm);
            if (q.w.abs() - 1.0).abs() < 1e-9 {
                continue;
            }
            if let Some(ob) = self.doc.find_mut(id) {
                ob.set_rotation(q * o.rotation());
            }
            let after = self.world_bounds(id);
            if let Some(ob) = self.doc.find_mut(id) {
                ob.pos += DVec3::new(before.center().x - after.center().x, before.center().y - after.center().y, -after.min.z);
            }
            n += 1;
        }
        self.touch();
        self.status = if n == 0 { "Already in the best position to print.".into() } else { format!("Turned {n} part(s) to print with the fewest supports.") };
    }

    fn do_sel_action(&mut self, a: SelAction) {
        let ids: Vec<u64> = self.selection.iter().copied().filter(|id| self.doc.find(*id).is_some_and(|o| !o.locked)).collect();
        if ids.is_empty() {
            return;
        }
        let all = self.selection_bounds();
        let bs: Vec<(u64, Aabb)> = ids.iter().map(|id| (*id, self.world_bounds(*id))).collect();
        match a {
            SelAction::Distribute(axis) => {
                if bs.len() < 3 {
                    self.status = "Select three or more parts to space them out.".into();
                    return;
                }
                let mut v = bs.clone();
                v.sort_by(|a, b| a.1.center()[axis].total_cmp(&b.1.center()[axis]));
                let used: f64 = v.iter().map(|(_, b)| b.max[axis] - b.min[axis]).sum();
                let gap = ((all.max[axis] - all.min[axis]) - used) / (v.len() - 1) as f64;
                let mut at = all.min[axis];
                for (id, b) in &v {
                    let d = at - b.min[axis];
                    if let Some(o) = self.doc.find_mut(*id) {
                        o.pos[axis] += d;
                    }
                    at += (b.max[axis] - b.min[axis]) + gap;
                }
                self.status = format!("Spaced {} parts evenly ({:.1} mm apart).", v.len(), gap);
            }
            SelAction::Intersect => {
                if ids.len() < 2 {
                    return;
                }
                let meshes: Vec<Mesh> = ids
                    .iter()
                    .filter_map(|id| self.doc.find(*id).cloned())
                    .map(|o| {
                        let mut m = self.cache.world_mesh(&o);
                        m.fill_unset_color(o.color);
                        m
                    })
                    .collect();
                let m = crate::tools::intersect(&meshes);
                if m.tris.is_empty() {
                    self.status = "Those parts don't overlap, so nothing is left.".into();
                    return;
                }
                let name = self.doc.find(ids[0]).map(|o| o.name.clone()).unwrap_or_default();
                let color = self.doc.find(ids[0]).map(|o| o.color).unwrap_or(0);
                self.doc.objects.retain(|o| !ids.contains(&o.id));
                let (m, size, off) = normalize_mesh(m);
                let id = self.doc.alloc_id();
                let mut o = Object::new(id, &format!("{name} (overlap)"), Kind::Mesh(Arc::new(m)), size);
                o.pos = off;
                o.color = color;
                self.doc.objects.push(o);
                self.selection = vec![id];
                self.status = "Kept only where the parts overlap.".into();
            }
        }
        self.touch();
    }

    /// Everything printed in filament `from` is printed in `to` instead.
    fn remap_color(&mut self, from: u8, to: u8) {
        for o in self.doc.objects.iter_mut() {
            crate::scene::map_colors(o, &|c| if c == from { to } else { c });
        }
        self.touch();
        let names = |i: u8| self.doc.filaments.get(i as usize).map(|f| f.name.clone()).unwrap_or_default();
        self.status = format!("{} is now printed as {}.", names(from), names(to));
    }

    fn sketch_window(&mut self, ctx: &egui::Context) {
        let Some(ed) = &mut self.sketch else { return };
        match ed.show(ctx) {
            crate::sketch::SketchResult::None => {}
            crate::sketch::SketchResult::Cancel => self.sketch = None,
            crate::sketch::SketchResult::Done(shape) => {
                let editing = ed.editing;
                self.sketch = None;
                let size = shape.natural_size().unwrap_or(DVec3::splat(20.0));
                if let Some(o) = editing.and_then(|id| self.doc.find_mut(id)) {
                    o.kind = Kind::Shape(shape);
                    o.size = size;
                    self.selection = vec![o.id];
                    self.status = "Sketch updated.".into();
                } else {
                    let id = self.doc.alloc_id();
                    let name = shape.label().to_string();
                    let mut o = Object::new(id, &name, Kind::Shape(shape), size);
                    o.color = self.doc.objects.len() as u8 % self.doc.filaments.len().max(1) as u8;
                    o.pos = self.free_spot(size);
                    self.doc.objects.push(o);
                    self.selection = vec![id];
                    self.status = "Sketch added. Resize it like any part, or click Edit sketch… in the Inspector.".into();
                }
                self.touch();
            }
        }
    }

    fn paint_at(&mut self, hit: &Hit, fill: bool) {
        let id = self.entries[hit.entry].id;
        let Some(o) = self.doc.find(id).cloned() else { return };
        if o.hole || o.locked {
            return;
        }
        let local = (*self.cache.base_mesh(&o)).clone();
        let n = local.tris.len();
        let mut paint = o.paint.clone().filter(|p| p.len() == n).unwrap_or_else(|| vec![NO_COLOR; n]);
        let value = if self.erase { NO_COLOR } else { self.paint_slot };
        let inv = o.transform().inverse();
        let lp = inv.transform_point3(hit.point);
        let mut changed = false;
        if fill {
            let nb = local.tri_neighbors();
            let start = hit.tri as usize;
            if start >= n {
                return;
            }
            let (n0, _) = local.tri_normal_area(start);
            let lim = self.fill_angle.to_radians().cos();
            let mut stack = vec![start];
            let mut seen = vec![false; n];
            seen[start] = true;
            while let Some(t) = stack.pop() {
                if paint[t] != value {
                    paint[t] = value;
                    changed = true;
                }
                let (nt, _) = local.tri_normal_area(t);
                for &x in &nb[t] {
                    if x == u32::MAX || seen[x as usize] {
                        continue;
                    }
                    let (nx, _) = local.tri_normal_area(x as usize);
                    let ok = if self.fill_angle >= 180.0 { true } else { nx.dot(nt) >= lim * 0.999 || nx.dot(n0) >= lim };
                    if ok {
                        seen[x as usize] = true;
                        stack.push(x as usize);
                    }
                }
            }
        } else {
            // Real brush: refine the surface under the brush so it paints a round dab
            // instead of whole (possibly huge) triangles.
            let r = self.brush_mm.max(0.05);
            let target = (r * 0.5).max(0.2);
            let mut m = local.clone();
            for (c, &pc) in m.colors.iter_mut().zip(&paint) {
                if pc != NO_COLOR {
                    *c = pc;
                }
            }
            let refined = m.refine_near(lp, r + target, target, 2_500_000);
            let mut out = refined;
            let mut any = false;
            let in_brush = |out: &crate::mesh::Mesh, t: usize| {
                let [a, b, c] = out.tri_points(t);
                let cen = (a + b + c) / 3.0;
                cen.distance(lp) <= r || crate::mesh::closest_on_tri(lp, a, b, c).distance(lp) <= r * 0.35
            };
            let mut hit_tris: Vec<usize> = vec![];
            if self.paint_edges {
                // start from the triangle under the pointer and spread only across gentle
                // edges, so a sharp rim or corner stops the paint
                let near: Vec<usize> = (0..out.tris.len()).filter(|&t| in_brush(&out, t)).collect();
                if let Some(&start) = near.iter().min_by(|&&a, &&b| {
                    let [p, q, s] = out.tri_points(a);
                    let [p2, q2, s2] = out.tri_points(b);
                    crate::mesh::closest_on_tri(lp, p, q, s).distance(lp).total_cmp(&crate::mesh::closest_on_tri(lp, p2, q2, s2).distance(lp))
                }) {
                    let nb = out.tri_neighbors();
                    let lim = 35f64.to_radians().cos();
                    let mut seen = std::collections::HashSet::new();
                    let mut stack = vec![start];
                    seen.insert(start);
                    while let Some(t) = stack.pop() {
                        hit_tris.push(t);
                        let (nt, _) = out.tri_normal_area(t);
                        for &x in &nb[t] {
                            let x = x as usize;
                            if x == u32::MAX as usize || seen.contains(&x) || !in_brush(&out, x) {
                                continue;
                            }
                            let (nx, _) = out.tri_normal_area(x);
                            if nx.dot(nt) >= lim {
                                seen.insert(x);
                                stack.push(x);
                            }
                        }
                    }
                }
            } else {
                hit_tris = (0..out.tris.len()).filter(|&t| in_brush(&out, t)).collect();
            }
            for t in hit_tris {
                if out.colors[t] != value {
                    out.colors[t] = value;
                    any = true;
                }
            }
            if any || out.tris.len() != n {
                if let Some(ob) = self.doc.find_mut(id) {
                    if matches!(ob.kind, Kind::Shape(_)) && !self.status.starts_with("Painting turned") {
                        self.status = "Painting turned this shape into a mesh (size/position still editable; shape settings no longer apply).".into();
                    }
                    ob.kind = Kind::Mesh(Arc::new(out));
                    ob.paint = None;
                }
                self.touch();
            }
            return;
        }
        if changed {
            if let Some(o) = self.doc.find_mut(id) {
                o.paint = if paint.iter().all(|&p| p == NO_COLOR) { None } else { Some(paint) };
            }
            self.touch();
        }
    }

    // ---------------------------------------------------------- UI: panels

    fn menu_bar(&mut self, ui: &mut egui::Ui) {
        egui::MenuBar::new().ui(ui, |ui| {
            ui.label(RichText::new("RoboForge").strong().size(15.0).color(crate::theme::accent()));
            ui.add_space(6.0);
            let ctx = ui.ctx().clone();
            let sc = |m: egui::Modifiers, k: Key| ctx.format_shortcut(&egui::KeyboardShortcut::new(m, k));
            ui.menu_button("File", |ui| {
                if ui.button("New").clicked() {
                    self.guarded(PendingAction::New, &ui.ctx().clone());
                    ui.close();
                }
                ui.menu_button("New from template", |ui| {
                    for (i, (name, about)) in crate::templates::TEMPLATES.iter().enumerate() {
                        if ui.button(*name).on_hover_text(*about).clicked() {
                            self.guarded(PendingAction::Template(i), &ui.ctx().clone());
                            ui.close();
                        }
                    }
                });
                if ui.button("Open project…").clicked() {
                    self.guarded(PendingAction::Open, &ui.ctx().clone());
                    ui.close();
                }
                ui.menu_button("Open recent", |ui| {
                    let rec = crate::settings::recent();
                    if rec.is_empty() {
                        ui.label(RichText::new("Nothing yet").weak());
                    }
                    for p in rec {
                        let name = p.file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
                        if ui.button(&name).on_hover_text(p.display().to_string()).clicked() {
                            let ctx = ui.ctx().clone();
                            if p.extension().map(|e| e.eq_ignore_ascii_case("pforge")).unwrap_or(false) {
                                self.guarded(PendingAction::OpenPath(p.clone()), &ctx);
                            } else {
                                self.import_path(&p);
                            }
                            ui.close();
                        }
                    }
                });
                if ui.add(egui::Button::new("Save").shortcut_text(sc(egui::Modifiers::COMMAND, Key::S))).clicked() {
                    self.save(false);
                    ui.close();
                }
                if ui.add_enabled(self.file.is_some(), egui::Button::new("Version history…")).on_disabled_hover_text("Save the design first — every save after that is kept").clicked() {
                    self.history = self.file.as_ref().map(|f| crate::history::list(f));
                    ui.close();
                }
                if ui.button("Save as…").clicked() {
                    self.save(true);
                    ui.close();
                }
                ui.separator();
                if ui.button("Photo silhouette…").on_hover_text("Trace the outline of a pet, person or logo from a photo and make it a cut-out, keychain or standee").clicked() {
                    self.photo_silhouette();
                    ui.close();
                }
                if ui.button("Import from a link…").on_hover_text("Paste a Thingiverse page or a direct STL / 3MF / OBJ download link").clicked() {
                    self.link_url = Some(String::new());
                    self.link_msg.clear();
                    ui.close();
                }
                if ui.button("Import STL / OBJ / PLY / GLB / 3MF…").clicked() {
                    self.import();
                    ui.close();
                }
                if ui.button("Picture to 3D (lithophane, lamp shade, relief, colour plate)…").clicked() {
                    if let Some(p) = rfd::FileDialog::new().add_filter("Pictures", &["png", "jpg", "jpeg", "bmp", "webp", "gif"]).pick_file() {
                        self.open_image(p);
                    }
                    ui.close();
                }
                if ui.button("Sketch a shape…").clicked() {
                    self.sketch = Some(crate::sketch::SketchEditor::new());
                    ui.close();
                }
                if ui.button("Picture onto a part's surface…").clicked() {
                    if let Some(p) = rfd::FileDialog::new().add_filter("Pictures", &["png", "jpg", "jpeg", "bmp", "webp", "gif"]).pick_file() {
                        self.open_image(p);
                        if let Some(d) = &mut self.img_dialog {
                            d.decal = true;
                        }
                    }
                    ui.close();
                }
                if ui.button("Logo from SVG…").clicked() {
                    if let Some(p) = rfd::FileDialog::new().add_filter("SVG", &["svg"]).pick_file() {
                        self.open_svg(p);
                    }
                    ui.close();
                }
                ui.separator();
                if ui.button("Export for Bambu Studio (H2C, colour) …").clicked() {
                    self.request_export(ExportKind::Bambu);
                    ui.close();
                }
                if ui.button("Export 3MF with colours (other slicers)…").clicked() {
                    self.request_export(ExportKind::Generic3mf);
                    ui.close();
                }
                if ui.button("Export STL…").clicked() {
                    self.request_export(ExportKind::Stl);
                    ui.close();
                }
                if ui.button("Export OBJ + MTL…").clicked() {
                    self.request_export(ExportKind::Obj);
                    ui.close();
                }
            });
            ui.menu_button("Edit", |ui| {
                if ui.add(egui::Button::new("Undo").shortcut_text(sc(egui::Modifiers::COMMAND, Key::Z))).clicked() {
                    self.do_undo();
                    ui.close();
                }
                if ui.add(egui::Button::new("Redo").shortcut_text(sc(egui::Modifiers::COMMAND, Key::Y))).clicked() {
                    self.do_redo();
                    ui.close();
                }
                ui.separator();
                if ui.add(egui::Button::new("Copy").shortcut_text(sc(egui::Modifiers::COMMAND, Key::C))).clicked() {
                    self.copy();
                    ui.close();
                }
                if ui.add(egui::Button::new("Paste").shortcut_text(sc(egui::Modifiers::COMMAND, Key::V))).clicked() {
                    self.paste(DVec3::new(10.0, 10.0, 0.0));
                    ui.close();
                }
                if ui.add(egui::Button::new("Duplicate").shortcut_text(sc(egui::Modifiers::COMMAND, Key::D))).clicked() {
                    self.duplicate();
                    ui.close();
                }
                if ui.add(egui::Button::new("Delete").shortcut_text("Del")).clicked() {
                    self.delete_selection();
                    ui.close();
                }
                if ui.add(egui::Button::new("Select all").shortcut_text(sc(egui::Modifiers::COMMAND, Key::A))).clicked() {
                    self.selection = self.doc.objects.iter().map(|o| o.id).collect();
                    self.geometry_dirty = true;
                    ui.close();
                }
                ui.separator();
                if ui.add(egui::Button::new("Group").shortcut_text(sc(egui::Modifiers::COMMAND, Key::G))).clicked() {
                    self.group();
                    ui.close();
                }
                if ui.add(egui::Button::new("Ungroup").shortcut_text(sc(egui::Modifiers::COMMAND | egui::Modifiers::SHIFT, Key::G))).clicked() {
                    self.ungroup();
                    ui.close();
                }
                ui.separator();
                if ui.button("Pattern / array copies…").clicked() {
                    self.show_array = true;
                    ui.close();
                }
                if ui.button("Arrange all on plate").clicked() {
                    self.arrange();
                    ui.close();
                }
                if ui.button("Repair selected mesh").clicked() {
                    self.repair_selection();
                    ui.close();
                }
            });
            ui.menu_button("View", |ui| {
                for (n, y, p) in [("Home", -60.0, 32.0), ("Top", -90.0, 90.0), ("Front", -90.0, 0.0), ("Right", 0.0, 0.0), ("Back", 90.0, 0.0), ("Left", 180.0, 0.0)] {
                    if ui.button(n).clicked() {
                        self.camera.yaw = y;
                        self.camera.pitch = p;
                        ui.close();
                    }
                }
                if ui.add(egui::Button::new("Fit all").shortcut_text("F")).clicked() {
                    self.fit_view(false);
                    ui.close();
                }
                if self.tryit.is_some() {
                    if ui.button("Back to designing (close Try it)").clicked() {
                        self.leave_tryit();
                        ui.close();
                    }
                } else if self.asm.is_none() && ui.button("Try it…").on_hover_text("See your moving parts move before you print").clicked() {
                    self.enter_tryit();
                    ui.close();
                }
                if self.asm.is_some() {
                    if ui.button("Close the assembly map").clicked() {
                        self.leave_assembly();
                        ui.close();
                    }
                } else if !self.doc.assemblies.is_empty() {
                    ui.menu_button("Assembly map", |ui| {
                        let list: Vec<(u64, String)> = self.doc.assemblies.iter().map(|a| (a.id, format!("{} ({} pieces)", a.name, a.layout.total()))).collect();
                        for (g, n) in list {
                            if ui.button(n).clicked() {
                                self.enter_assembly(g);
                                ui.close();
                            }
                        }
                    });
                }
                if ui.button("Printer status…").on_hover_text("Watch your H2C's progress on the local network").clicked() {
                    self.printer_win = Some(crate::printer::Conn::load());
                    ui.close();
                }
                if ui.button("Parts list…").clicked() {
                    self.parts_list = Some(self.build_parts_list());
                    ui.close();
                }
                ui.checkbox(&mut self.camera.ortho, "Orthographic");
                ui.separator();
                let mut d = crate::theme::dark();
                if ui.checkbox(&mut d, "Dark theme").changed() {
                    crate::theme::apply(ui.ctx(), d);
                    crate::theme::save(d);
                    self.rebuild_batches();
                }
            });
            ui.menu_button("Help", |ui| {
                if ui.button(RichText::new("Feature guide").strong()).clicked() {
                    self.guide.open = true;
                    ui.close();
                }
                if ui.button("Controls & shortcuts").clicked() {
                    self.show_help = true;
                    ui.close();
                }
                ui.separator();
                if ui.button("Check for updates…").clicked() {
                    self.upd.window = true;
                    self.start_update_check(true);
                    ui.close();
                }
                let mut auto = crate::updater::auto_check();
                if ui.checkbox(&mut auto, "Check for updates when RoboForge starts").changed() {
                    crate::updater::set_auto_check(auto);
                }
                if ui.button("All versions on GitHub").clicked() {
                    ctx_open_url(ui.ctx(), crate::updater::RELEASES_PAGE);
                    ui.close();
                }
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.spacing_mut().button_padding = egui::vec2(12.0, 3.0);
                let print = egui::Button::new(RichText::new("▶  Print").strong().color(egui::Color32::from_rgb(0x0B, 0x2A, 0x17)))
                    .fill(crate::theme::export_green())
                    .corner_radius(6.0)
                    .min_size(egui::vec2(78.0, 24.0));
                if ui.add(print).on_hover_text("Check the design, then open it in Bambu Studio ready to slice and print (Ctrl+P)").clicked() {
                    self.request_print();
                }
                let export = egui::Button::new(RichText::new("⬆  Export to Bambu").color(crate::theme::export_green()))
                    .stroke(egui::Stroke::new(1.0, crate::theme::export_green().gamma_multiply(0.7)))
                    .fill(egui::Color32::TRANSPARENT)
                    .corner_radius(6.0)
                    .min_size(egui::vec2(0.0, 24.0));
                if ui.add(export).on_hover_text("Save a Bambu Studio file somewhere you choose").clicked() {
                    self.request_export(ExportKind::Bambu);
                }
            });
        });
    }

    fn tool_bar(&mut self, ui: &mut egui::Ui) {
        use crate::ribbon::{divider, group, segmented, tile, Icon};
        ui.add_space(3.0);
        egui::ScrollArea::horizontal().id_salt("ribbon").show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                let trying = self.tryit.is_some();
                ui.add_enabled_ui(!trying, |ui| {
                let mut tool = self.tool;
                let pick = |ui: &mut egui::Ui, t: Tool, icon: Icon, label: &str, tip: &str, tool: &mut Tool| {
                    if tile(ui, icon, label, *tool == t, true).on_hover_text(tip).clicked() {
                        *tool = t;
                    }
                };
                group(ui, "Tools", |ui| {
                    pick(ui, Tool::Select, Icon::Select, "Select", "Pick, move, turn and resize parts (Esc)", &mut tool);
                    pick(ui, Tool::Paint, Icon::Paint, "Paint", "Brush colour onto a part — stays inside sharp edges", &mut tool);
                    pick(ui, Tool::Fill, Icon::Fill, "Fill", "Colour a whole face or area in one click", &mut tool);
                    pick(ui, Tool::LayFlat, Icon::LayFlat, "Lay flat", "Click a face to make it the bottom", &mut tool);
                    pick(ui, Tool::SnapFaces, Icon::SnapFaces, "Snap faces", "Click a face, then a face on another part, to stick them together", &mut tool);
                    pick(ui, Tool::Measure, Icon::Measure, "Measure", "Click two points to measure between them", &mut tool);
                });
                divider(ui);
                let mut open_sketch = false;
                group(ui, "Shape", |ui| {
                    pick(ui, Tool::PushPull, Icon::PushPull, "Push/Pull", "Drag a flat face in or out", &mut tool);
                    pick(ui, Tool::Raise, Icon::Raise, "Raise/Sink", "Draw a rectangle, circle or outline on a face and raise it up or sink it in", &mut tool);
                    pick(ui, Tool::Sculpt, Icon::Sculpt, "Sculpt", "Push, pull, smooth and drag areas of a surface with a soft brush", &mut tool);
                    if tile(ui, Icon::Text, "Text", tool == Tool::SurfaceText, true).on_hover_text("Raised or cut-in lettering on any face of a part, flat or curved").clicked() {
                        tool = if tool == Tool::SurfaceText { Tool::Select } else { Tool::SurfaceText };
                    }
                    if tile(ui, Icon::Sketch, "Sketch", false, true).on_hover_text("Draw your own outline, then push it up or spin it into a 3D part").clicked() {
                        open_sketch = true;
                    }
                    if tile(ui, Icon::Ai, "AI helper", self.ai.open, true).on_hover_text("Describe what you want and an AI builds it (your local model or Claude)").clicked() {
                        self.ai.open = !self.ai.open;
                    }
                });
                if open_sketch {
                    self.sketch = Some(crate::sketch::SketchEditor::new());
                }
                if tool != self.tool {
                    self.set_tool(tool);
                }
                divider(ui);
                let (mut grp, mut ungrp) = (false, false);
                group(ui, "Arrange", |ui| {
                    grp = tile(ui, Icon::Group, "Group", false, self.selection.len() >= 2).on_hover_text("Combine selected (holes cut solids) — Ctrl/Cmd+G").clicked();
                    ungrp = tile(ui, Icon::Ungroup, "Ungroup", false, !self.selection.is_empty()).on_hover_text("Ctrl/Cmd+Shift+G").clicked();
                    ui.add_space(4.0);
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 4.0;
                        ui.add_space(1.0);
                        if self.tool == Tool::Select {
                            segmented(ui, &mut self.gizmo_kind, &[
                                (GizmoKind::Move, "Move", "Arrows to slide the part"),
                                (GizmoKind::Rotate, "Rotate", "Rings to turn the part"),
                                (GizmoKind::Scale, "Scale", "Handles to resize the part"),
                                (GizmoKind::Off, "Off", "Hide the handles"),
                            ]);
                        } else {
                            ui.add_space(22.0);
                        }
                        ui.horizontal(|ui| {
                            ui.label(RichText::new("Snap").size(11.5).color(crate::theme::tile_text()));
                            egui::ComboBox::from_id_salt("snap").width(62.0).selected_text(if self.snap == 0.0 { "off".to_string() } else { format!("{} mm", self.snap) }).show_ui(ui, |ui| {
                                for s in [0.0, 0.1, 0.25, 0.5, 1.0, 2.0, 5.0, 10.0] {
                                    ui.selectable_value(&mut self.snap, s, if s == 0.0 { "off".to_string() } else { format!("{s} mm") });
                                }
                            });
                        });
                    });
                });
                if grp {
                    self.group();
                }
                if ungrp {
                    self.ungroup();
                }
                divider(ui);
                group(ui, "Check & view", |ui| {
                    let checking = self.check_rx.is_some();
                    if tile(ui, Icon::Check, if checking { "Checking…" } else { "Check" }, false, !checking).on_hover_text("Look for anything that won't print well").clicked() {
                        self.start_check();
                    }
                    if tile(ui, Icon::Wand, "Make printable", false, true).on_hover_text("Turn parts onto their best face, put everything on the plate, spread parts out, then check").clicked() {
                        self.make_printable();
                    }
                    if tile(ui, Icon::Overhangs, "Overhangs", self.show_overhangs, true).on_hover_text("Show faces that need support (orange) and roughly where the slicer will put supports. Bambu Studio builds the real ones when it slices.").clicked() {
                        self.show_overhangs = !self.show_overhangs;
                        self.geometry_dirty = true;
                    }
                    if tile(ui, Icon::SeeThrough, "See-through", self.xray, true).on_hover_text("Make every part see-through so you can look inside (X)").clicked() {
                        self.xray = !self.xray;
                        self.geometry_dirty = true;
                    }
                    if tile(ui, Icon::Preview, "Preview", self.preview.is_some(), true).on_hover_text("Layer-by-layer preview with print time, filament and colour-change estimates").clicked() {
                        if self.preview.is_some() {
                            self.preview = None;
                        } else {
                            self.start_preview();
                        }
                        self.geometry_dirty = true;
                    }
                });
                }); // everything above is switched off while parts are being tried
                divider(ui);
                group(ui, "Test", |ui| {
                    if tile(ui, Icon::TryIt, "Try it", trying, true).on_hover_text("See your moving parts move before you print: what turns, swings or slides, how far it goes, and anything that would print stuck. Click again to go back to designing.").clicked() {
                        if trying {
                            self.leave_tryit();
                        } else {
                            self.enter_tryit();
                        }
                    }
                });
            });
        });
        ui.add_space(2.0);
    }

    fn note_recent(&mut self, key: String) {
        self.recent_shapes.retain(|k| *k != key);
        self.recent_shapes.insert(0, key);
        self.recent_shapes.truncate(8);
        crate::settings::set("recent_shapes", &self.recent_shapes);
    }

    fn lib_item_name(&self, it: LibItem) -> String {
        match it {
            LibItem::Lib(i) => LIBRARY[i].name.to_string(),
            LibItem::My(k) => self.my_parts.as_ref().and_then(|v| v.get(k)).map(|(p, _)| p.name.clone()).unwrap_or_default(),
        }
    }

    /// Draw tiles in a grid, adding right-click menus; `in_cat` is the user's category the
    /// grid belongs to (for "Remove from …").
    fn lib_grid(&self, ui: &mut egui::Ui, id: &str, items: &[LibItem], cols: usize, tile: Vec2, in_cat: Option<&str>, cats: &[String], acts: &mut Vec<LibAct>) {
        let ghosting = self.ghost.is_some();
        egui::Grid::new(("libgrid", id)).num_columns(cols).spacing([4.0, 4.0]).show(ui, |ui| {
            for (n, it) in items.iter().enumerate() {
                let name = self.lib_item_name(*it);
                let tex = match *it {
                    LibItem::Lib(i) => self.thumbs[i].id(),
                    LibItem::My(k) => match self.my_parts.as_ref().and_then(|v| v.get(k)) {
                        Some((_, t)) => t.id(),
                        None => continue,
                    },
                };
                let r = lib_tile(ui, tile, tex, &name, ghosting);
                match *it {
                    LibItem::Lib(i) => {
                        let r = r.on_hover_text(format!("{name} — click to add, or drag onto the plate or another part. Right-click to put it in one of your categories."));
                        if r.clicked() {
                            acts.push(LibAct::Add(*it));
                        }
                        if r.drag_started() || r.dragged() {
                            r.dnd_set_drag_payload(i);
                        }
                        r.context_menu(|ui| {
                            if let Some(c) = in_cat {
                                if ui.button(format!("Remove from {c}")).clicked() {
                                    acts.push(LibAct::Pin(c.to_string(), i, false));
                                    ui.close();
                                }
                                ui.separator();
                            }
                            ui.menu_button("Add to my category", |ui| {
                                for c in cats {
                                    if ui.button(c).clicked() {
                                        acts.push(LibAct::Pin(c.clone(), i, true));
                                        ui.close();
                                    }
                                }
                                if !cats.is_empty() {
                                    ui.separator();
                                }
                                if ui.button("New category…").clicked() {
                                    acts.push(LibAct::NewCat(NewCatThen::Pin(i)));
                                    ui.close();
                                }
                            });
                        });
                    }
                    LibItem::My(k) => {
                        let saved = self.my_parts.as_ref().and_then(|v| v.get(k)).map(|(p, _)| p.saved.clone()).unwrap_or_default();
                        let r = r.on_hover_text(format!("{name} — saved {saved}. Click or drag onto the plate to add. Drag onto a category heading to move it; right-click for more."));
                        if r.clicked() {
                            acts.push(LibAct::Add(*it));
                        }
                        if r.drag_started() || r.dragged() {
                            r.dnd_set_drag_payload(MyPartDrag(k));
                        }
                        r.context_menu(|ui| {
                            ui.menu_button("Move to", |ui| {
                                for c in cats {
                                    if in_cat != Some(c.as_str()) && ui.button(c).clicked() {
                                        acts.push(LibAct::MovePart(k, c.clone()));
                                        ui.close();
                                    }
                                }
                                if in_cat.is_some() && ui.button("Unsorted").clicked() {
                                    acts.push(LibAct::MovePart(k, String::new()));
                                    ui.close();
                                }
                                ui.separator();
                                if ui.button("New category…").clicked() {
                                    acts.push(LibAct::NewCat(NewCatThen::Move(k)));
                                    ui.close();
                                }
                            });
                            if ui.button("Rename…").clicked() {
                                acts.push(LibAct::RenamePart(k));
                                ui.close();
                            }
                            ui.separator();
                            if ui.button("Delete from My Parts").clicked() {
                                acts.push(LibAct::DeletePart(k));
                                ui.close();
                            }
                        });
                    }
                }
                if (n + 1) % cols == 0 {
                    ui.end_row();
                }
            }
        });
    }

    /// Search box and section shortcuts, kept above the scrolling list.
    fn shapes_header(&mut self, ui: &mut egui::Ui) {
        crate::theme::section(ui, "Shapes");
        // search
        ui.horizontal(|ui| {
            let w = ui.available_width() - if self.lib_search.is_empty() { 0.0 } else { 26.0 };
            ui.add(egui::TextEdit::singleline(&mut self.lib_search).hint_text("🔍  Search parts…").desired_width(w));
            if !self.lib_search.is_empty() && ui.small_button("✕").on_hover_text("Clear the search").clicked() {
                self.lib_search.clear();
            }
        });
        // quick-jump chips
        if self.lib_search.trim().is_empty() {
            ui.add_space(2.0);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = Vec2::new(4.0, 4.0);
                ui.spacing_mut().button_padding = Vec2::new(7.0, 1.0);
                let chip = |ui: &mut egui::Ui, label: &str| -> bool {
                    ui.add(egui::Button::new(RichText::new(label).size(11.0)).corner_radius(10.0).fill(crate::theme::tile_bg())).clicked()
                };
                if chip(ui, "★ My designs") {
                    self.lib_jump = Some("my".into());
                }
                if chip(ui, "Big objects") {
                    self.lib_jump = Some("big".into());
                }
                for (cat, short) in LIB_SECTIONS {
                    if chip(ui, short) {
                        self.lib_jump = Some(cat.to_string());
                    }
                }
            });
        }
        ui.add_space(4.0);
    }

    fn shapes_library(&mut self, ui: &mut egui::Ui) {
        if self.thumbs.is_empty() {
            for i in 0..LIBRARY.len() {
                let img = egui::ColorImage::from_rgba_premultiplied([crate::thumbs::THUMB, crate::thumbs::THUMB], &crate::thumbs::render(i));
                self.thumbs.push(ui.ctx().load_texture(format!("shape-thumb-{i}"), img, egui::TextureOptions::LINEAR));
            }
        }
        if self.my_parts.is_none() {
            self.load_my_parts(ui.ctx());
        }
        if self.my_cats.is_none() {
            self.my_cats = Some(crate::my_parts::categories());
        }
        let cats: Vec<crate::my_parts::Category> = self.my_cats.clone().unwrap_or_default();
        let cat_names: Vec<String> = cats.iter().map(|c| c.name.clone()).collect();
        let parts: Vec<(String, String)> = self.my_parts.as_ref().map(|v| v.iter().map(|(p, _)| (p.name.clone(), p.category.clone())).collect()).unwrap_or_default();

        let searching = !self.lib_search.trim().is_empty();
        ui.add_space(4.0);
        let cols = ((ui.available_width() + 4.0) / 78.0).floor().max(2.0) as usize;
        let tile = Vec2::new((ui.available_width() - (cols as f32 - 1.0) * 4.0) / cols as f32, 76.0);
        let mut acts: Vec<LibAct> = vec![];
        let mut big_add = false;
        let mut big_pick: Option<(Option<usize>, Option<usize>)> = None;
        let mut big_delete: Option<usize> = None;
        let jump = self.lib_jump.clone();
        let mut jumped = false;
        let mut do_jump = |ui: &mut egui::Ui, key: &str, r: &egui::Response| {
            if jump.as_deref() == Some(key) {
                ui.scroll_to_rect(r.rect, Some(egui::Align::TOP));
                jumped = true;
            }
        };

        if searching {
            let q = self.lib_search.trim().to_lowercase();
            let mut items: Vec<LibItem> = parts.iter().enumerate().filter(|(_, (n, c))| n.to_lowercase().contains(&q) || c.to_lowercase().contains(&q)).map(|(k, _)| LibItem::My(k)).collect();
            items.extend(LIBRARY.iter().enumerate().filter(|(_, x)| x.name.to_lowercase().contains(&q) || x.category.to_lowercase().contains(&q)).map(|(i, _)| LibItem::Lib(i)));
            let (_, _) = lib_header(ui, "Results", items.len(), true, false, false);
            if items.is_empty() {
                ui.label(RichText::new("Nothing matches. Try another word, like hook, box or star.").small().weak());
            }
            self.lib_grid(ui, "search", &items, cols, tile, None, &cat_names, &mut acts);
        } else {
            // recently used
            let recent: Vec<LibItem> = self
                .recent_shapes
                .iter()
                .filter_map(|k| {
                    if let Some(n) = k.strip_prefix("lib:") {
                        LIBRARY.iter().position(|x| x.name == n).map(LibItem::Lib)
                    } else {
                        let n = k.strip_prefix("my:")?;
                        parts.iter().position(|(p, _)| p == n).map(LibItem::My)
                    }
                })
                .take(cols)
                .collect();
            if !recent.is_empty() {
                lib_header(ui, "Recently used", recent.len(), true, false, false);
                self.lib_grid(ui, "recent", &recent, cols, tile, None, &cat_names, &mut acts);
                ui.add_space(6.0);
            }

            // the user's own designs and categories
            let (r, _) = {
                let w = ui.available_width();
                let row = ui.allocate_ui_with_layout(Vec2::new(w, 22.0), egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.add(egui::Button::new(RichText::new("+ New category").size(11.0)).corner_radius(10.0)).on_hover_text("Make your own section, e.g. Christmas, Home lab or Gifts").clicked() {
                        acts.push(LibAct::NewCat(NewCatThen::Nothing));
                    }
                    ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                        ui.label(RichText::new("★ MY DESIGNS").size(10.5).strong().color(crate::theme::accent()));
                    });
                });
                (row.response, ())
            };
            do_jump(ui, "my", &r);
            if parts.is_empty() && cats.is_empty() {
                ui.label(RichText::new("Select something you made and click ★ Save to My Parts in the Inspector to keep it here. Make categories like Christmas to sort your designs — you can add built-in parts to them too.").small().weak());
            }
            for c in &cats {
                let mut items: Vec<LibItem> = parts.iter().enumerate().filter(|(_, (_, pc))| *pc == c.name).map(|(k, _)| LibItem::My(k)).collect();
                items.extend(c.builtins.iter().filter_map(|b| LIBRARY.iter().position(|x| x.name == b).map(LibItem::Lib)));
                let key = format!("my:{}", c.name);
                let open = !self.lib_open.contains(&key); // your categories start open
                let dragging = ui.ctx().dragged_id().is_some();
                let (r, toggled) = lib_header(ui, &c.name, items.len(), open, items.len() > cols, false);
                let hl = dragging && (r.dnd_hover_payload::<MyPartDrag>().is_some() || r.dnd_hover_payload::<usize>().is_some());
                if hl {
                    ui.painter().rect_stroke(r.rect, 5.0, Stroke::new(1.5, crate::theme::accent()), egui::StrokeKind::Inside);
                }
                if let Some(d) = r.dnd_release_payload::<MyPartDrag>() {
                    acts.push(LibAct::MovePart(d.0, c.name.clone()));
                }
                if let Some(i) = r.dnd_release_payload::<usize>() {
                    acts.push(LibAct::Pin(c.name.clone(), *i, true));
                }
                if toggled {
                    acts.push(LibAct::Toggle(key.clone()));
                }
                let cname = c.name.clone();
                r.on_hover_text("Drag a part here to put it in this category. Right-click to rename or delete.").context_menu(|ui| {
                    if ui.button("Rename category…").clicked() {
                        acts.push(LibAct::RenameCat(cname.clone()));
                        ui.close();
                    }
                    if ui.button("Delete category…").clicked() {
                        acts.push(LibAct::DeleteCat(cname.clone()));
                        ui.close();
                    }
                });
                if items.is_empty() {
                    ui.label(RichText::new("Empty — drag parts onto this heading, or right-click any part and choose Add to my category.").small().weak());
                }
                let shown = if open { &items[..] } else { &items[..items.len().min(cols)] };
                self.lib_grid(ui, &key, shown, cols, tile, Some(&c.name), &cat_names, &mut acts);
                ui.add_space(4.0);
            }
            let unsorted: Vec<LibItem> = parts.iter().enumerate().filter(|(_, (_, pc))| !cat_names.contains(pc)).map(|(k, _)| LibItem::My(k)).collect();
            if !unsorted.is_empty() {
                let key = "my:".to_string();
                let open = !self.lib_open.contains(&key);
                let title = if cats.is_empty() { "Saved parts" } else { "Unsorted" };
                let (r, toggled) = lib_header(ui, title, unsorted.len(), open, unsorted.len() > cols, false);
                if let Some(d) = r.dnd_release_payload::<MyPartDrag>() {
                    acts.push(LibAct::MovePart(d.0, String::new()));
                }
                if toggled {
                    acts.push(LibAct::Toggle(key.clone()));
                }
                let shown = if open { &unsorted[..] } else { &unsorted[..unsorted.len().min(cols)] };
                self.lib_grid(ui, "unsorted", shown, cols, tile, None, &cat_names, &mut acts);
            }
            ui.add_space(8.0);

            // big objects: free samples and the user's own big scans
            {
                let (r, _) = {
                    let w = ui.available_width();
                    let row = ui.allocate_ui_with_layout(Vec2::new(w, 22.0), egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.add(egui::Button::new(RichText::new("+ Add").size(11.0)).corner_radius(10.0)).on_hover_text("Add your own big scan or model (a zip, GLB, OBJ, PLY, STL or 3MF). It's copied here with its texture files, so the colour comes too.").clicked() {
                            big_add = true;
                        }
                        ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                            ui.label(RichText::new("BIG OBJECTS").size(10.5).color(crate::theme::header()));
                        });
                    });
                    (row.response, ())
                };
                do_jump(ui, "big", &r);
                if self.big_thumbs.is_empty() {
                    for b in crate::bigobjects::BUILTIN {
                        let img = image::load_from_memory(b.thumb).map(|i| i.to_rgba8()).ok();
                        let ci = img.map(|i| egui::ColorImage::from_rgba_unmultiplied([i.width() as usize, i.height() as usize], &i)).unwrap_or_else(|| egui::ColorImage::new([4, 4], vec![Color32::GRAY; 16]));
                        self.big_thumbs.push(ui.ctx().load_texture(format!("big-{}", b.key), ci, egui::TextureOptions::LINEAR));
                    }
                }
                if self.big_items.is_none() {
                    let items = crate::bigobjects::list()
                        .into_iter()
                        .map(|it| {
                            let tex = image::open(it.thumb_path()).ok().map(|i| i.to_rgba8()).map(|i| ui.ctx().load_texture(format!("bigu-{}", it.name), egui::ColorImage::from_rgba_unmultiplied([i.width() as usize, i.height() as usize], &i), egui::TextureOptions::LINEAR));
                            (it, tex)
                        })
                        .collect();
                    self.big_items = Some(items);
                }
                let busy = self.big_load.is_some();
                let items = self.big_items.clone().unwrap_or_default();
                let fallback = self.big_thumbs.first().map(|t| t.id());
                egui::Grid::new("bigobj").num_columns(cols).spacing([4.0, 4.0]).show(ui, |ui| {
                    let mut n = 0;
                    for (k, (it, tex)) in items.iter().enumerate() {
                        let tid = tex.as_ref().map(|t| t.id()).or(fallback).unwrap();
                        let r = lib_tile(ui, tile, tid, &it.name, true).on_hover_text(format!("{} — your big object. Click to add it, then use Big print to cut it into pieces. Right-click to remove it.", it.name));
                        if r.clicked() && !busy {
                            big_pick = Some((None, Some(k)));
                        }
                        r.context_menu(|ui| {
                            if ui.button("Remove from Big objects").clicked() {
                                big_delete = Some(k);
                                ui.close();
                            }
                        });
                        n += 1;
                        if n % cols == 0 {
                            ui.end_row();
                        }
                    }
                    for (i, b) in crate::bigobjects::BUILTIN.iter().enumerate() {
                        let have = crate::bigobjects::builtin_cached(i).is_some();
                        let tip = format!("{} — free sample to try Big print with, set to {:.0} mm ({:.0} in). {}{}", b.name, b.size_mm, b.size_mm / 25.4, b.credit, if have { "" } else { ". Downloads the first time you use it." });
                        let r = lib_tile(ui, tile, self.big_thumbs[i].id(), b.name, true).on_hover_text(tip);
                        if r.clicked() && !busy {
                            big_pick = Some((Some(i), None));
                        }
                        n += 1;
                        if n % cols == 0 {
                            ui.end_row();
                        }
                    }
                });
                if let Some(l) = &self.big_load {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label(RichText::new(&l.what).small());
                    });
                }
                ui.add_space(8.0);
            }

            // built-in sections: one row each until opened
            for (cat, _) in LIB_SECTIONS {
                let items: Vec<LibItem> = LIBRARY.iter().enumerate().filter(|(_, x)| x.category == *cat).map(|(i, _)| LibItem::Lib(i)).collect();
                let open = self.lib_open.contains(*cat);
                let (r, toggled) = lib_header(ui, cat, items.len(), open, items.len() > cols, false);
                do_jump(ui, cat, &r);
                if toggled {
                    acts.push(LibAct::Toggle(cat.to_string()));
                }
                let shown = if open { &items[..] } else { &items[..items.len().min(cols)] };
                self.lib_grid(ui, cat, shown, cols, tile, None, &cat_names, &mut acts);
                if !open && items.len() > cols {
                    let more = items.len() - cols;
                    if ui.add(egui::Label::new(RichText::new(format!("+ {more} more")).size(11.0).color(crate::theme::text_weak())).sense(Sense::click())).on_hover_text("Show the whole section").clicked() {
                        acts.push(LibAct::Toggle(cat.to_string()));
                    }
                }
                ui.add_space(4.0);
            }
        }
        if jumped {
            self.lib_jump = None;
        }
        if big_add {
            self.big_add();
        }
        if let Some(k) = big_delete {
            if let Some((it, _)) = self.big_items.as_ref().and_then(|v| v.get(k)).cloned() {
                match crate::bigobjects::delete(&it) {
                    Ok(()) => self.status = format!("Removed {} from Big objects.", it.name),
                    Err(e) => self.status = format!("Couldn't remove it: {e}"),
                }
                self.big_items = None;
            }
        }
        if let Some((builtin, user)) = big_pick {
            self.big_open(builtin, user);
        }

        // carry out what was clicked
        let mut reload_parts = false;
        let mut reload_cats = false;
        for a in acts {
            match a {
                LibAct::Add(it) => {
                    let key = match it {
                        LibItem::Lib(i) => format!("lib:{}", LIBRARY[i].name),
                        LibItem::My(k) => format!("my:{}", self.lib_item_name(LibItem::My(k))),
                    };
                    match it {
                        LibItem::Lib(i) => self.add_shape(i),
                        LibItem::My(k) => self.add_my_part(k),
                    }
                    self.note_recent(key);
                }
                LibAct::RenamePart(k) => {
                    self.rename_part = Some((k, self.lib_item_name(LibItem::My(k))));
                }
                LibAct::DeletePart(k) => {
                    if let Some((p, _)) = self.my_parts.as_ref().and_then(|v| v.get(k)) {
                        crate::my_parts::delete(p);
                        self.status = format!("Deleted {} from My Parts.", p.name);
                    }
                    reload_parts = true;
                }
                LibAct::MovePart(k, c) => {
                    if let Some((p, _)) = self.my_parts.as_ref().and_then(|v| v.get(k)) {
                        match crate::my_parts::set_category(p, &c) {
                            Ok(()) => self.status = if c.is_empty() { format!("Moved {} to Unsorted.", p.name) } else { format!("Moved {} to {c}.", p.name) },
                            Err(e) => self.status = format!("Couldn't move it: {e}"),
                        }
                    }
                    reload_parts = true;
                }
                LibAct::Pin(c, i, on) => {
                    crate::my_parts::pin_builtin(&c, LIBRARY[i].name, on);
                    self.status = if on { format!("Added {} to {c}.", LIBRARY[i].name) } else { format!("Removed {} from {c}.", LIBRARY[i].name) };
                    reload_cats = true;
                }
                LibAct::NewCat(then) => self.new_cat = Some((String::new(), then)),
                LibAct::Toggle(k) => {
                    if !self.lib_open.remove(&k) {
                        self.lib_open.insert(k);
                    }
                    let v: Vec<String> = self.lib_open.iter().cloned().collect();
                    crate::settings::set("lib_toggled", &v);
                }
                LibAct::RenameCat(c) => self.rename_cat = Some((c.clone(), c)),
                LibAct::DeleteCat(c) => self.delete_cat = Some(c),
            }
        }
        if reload_parts {
            self.my_parts = None;
        }
        if reload_cats {
            self.my_cats = None;
        }
    }

    /// New / rename / delete category windows.
    fn category_windows(&mut self, ctx: &egui::Context) {
        if let Some((name, then)) = &mut self.new_cat {
            let mut open = true;
            let mut go = false;
            egui::Window::new("New category").open(&mut open).collapsible(false).resizable(false).anchor(egui::Align2::CENTER_CENTER, [0.0, -80.0]).show(ctx, |ui| {
                ui.label("Name, e.g. Christmas, Home lab or Gifts");
                let r = ui.add(egui::TextEdit::singleline(name).desired_width(240.0));
                r.request_focus();
                if (r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter))) || ui.add_enabled(!name.trim().is_empty(), egui::Button::new(RichText::new("Make category").strong())).clicked() {
                    go = true;
                }
            });
            if go && !name.trim().is_empty() {
                let (n, then) = (name.clone(), then.clone());
                self.new_cat = None;
                if let Some(c) = crate::my_parts::add_category(&n) {
                    match then {
                        NewCatThen::Nothing => self.status = format!("Made the {c} category. Drag parts onto its heading to fill it."),
                        NewCatThen::ForSave => self.save_part_cat = c.clone(),
                        NewCatThen::Move(k) => {
                            if let Some((p, _)) = self.my_parts.as_ref().and_then(|v| v.get(k)) {
                                let _ = crate::my_parts::set_category(p, &c);
                                self.status = format!("Moved {} to {c}.", p.name);
                            }
                            self.my_parts = None;
                        }
                        NewCatThen::Pin(i) => {
                            crate::my_parts::pin_builtin(&c, LIBRARY[i].name, true);
                            self.status = format!("Added {} to {c}.", LIBRARY[i].name);
                        }
                    }
                }
                self.my_cats = None;
            } else if !open {
                self.new_cat = None;
            }
        }
        if let Some((old, new)) = &mut self.rename_cat {
            let mut open = true;
            let mut go = false;
            egui::Window::new("Rename category").open(&mut open).collapsible(false).resizable(false).anchor(egui::Align2::CENTER_CENTER, [0.0, -80.0]).show(ctx, |ui| {
                let r = ui.add(egui::TextEdit::singleline(new).desired_width(240.0));
                r.request_focus();
                if (r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter))) || ui.button("Rename").clicked() {
                    go = true;
                }
            });
            if go {
                let (o, n) = (old.clone(), new.clone());
                self.rename_cat = None;
                if let Err(e) = crate::my_parts::rename_category(&o, &n) {
                    self.status = e;
                }
                self.my_cats = None;
                self.my_parts = None;
            } else if !open {
                self.rename_cat = None;
            }
        }
        if let Some(c) = self.delete_cat.clone() {
            let n = self.my_parts.as_ref().map(|v| v.iter().filter(|(p, _)| p.category == c).count()).unwrap_or(0);
            let mut open = true;
            let mut answer = None;
            egui::Window::new("Delete category?").open(&mut open).collapsible(false).resizable(false).anchor(egui::Align2::CENTER_CENTER, [0.0, -80.0]).show(ctx, |ui| {
                ui.label(format!("Delete the {c} category?"));
                ui.label(RichText::new(if n == 0 { "Nothing is deleted except the heading.".to_string() } else { format!("Your {n} saved design{} in it {} kept and move to Unsorted.", if n == 1 { "" } else { "s" }, if n == 1 { "is" } else { "are" }) }).small().weak());
                ui.horizontal(|ui| {
                    if ui.button(RichText::new("Delete category").color(crate::theme::error())).clicked() {
                        answer = Some(true);
                    }
                    if ui.button("Cancel").clicked() {
                        answer = Some(false);
                    }
                });
            });
            if answer == Some(true) {
                crate::my_parts::delete_category(&c);
                self.status = format!("Deleted the {c} category.");
                self.my_cats = None;
                self.my_parts = None;
            }
            if answer.is_some() || !open {
                self.delete_cat = None;
            }
        }
    }

    fn left_panel(&mut self, ui: &mut egui::Ui) {
        self.shapes_header(ui);
        egui::ScrollArea::vertical().show(ui, |ui| {
            self.shapes_library(ui);
            ui.add_space(4.0);
            if ui.add_sized([ui.available_width(), 24.0], egui::Button::new("Import STL / OBJ / PLY / GLB / 3MF…")).clicked() {
                self.import();
            }
            ui.horizontal(|ui| {
                let w = (ui.available_width() - 6.0) / 2.0;
                if ui.add_sized([w, 24.0], egui::Button::new("Picture to 3D…")).on_hover_text("Lithophane, raised relief or colour photo plate").clicked() {
                    if let Some(p) = rfd::FileDialog::new().add_filter("Pictures", &["png", "jpg", "jpeg", "bmp", "webp", "gif"]).pick_file() {
                        self.open_image(p);
                    }
                }
                if ui.add_sized([w, 24.0], egui::Button::new("Logo from SVG…")).clicked() {
                    if let Some(p) = rfd::FileDialog::new().add_filter("SVG", &["svg"]).pick_file() {
                        self.open_svg(p);
                    }
                }
            });
            if ui.add_sized([ui.available_width(), 28.0], egui::Button::new(RichText::new("✏ Sketch a shape…").strong())).on_hover_text("Draw your own outline, then push it up or spin it into a 3D part").clicked() {
                self.sketch = Some(crate::sketch::SketchEditor::new());
            }
            if ui.add_sized([ui.available_width(), 24.0], egui::Button::new("Picture onto a part…")).on_hover_text("Paint a photo or logo onto a part's surface in filament colours").clicked() {
                if let Some(p) = rfd::FileDialog::new().add_filter("Pictures", &["png", "jpg", "jpeg", "bmp", "webp", "gif"]).pick_file() {
                    self.open_image(p);
                    if let Some(d) = &mut self.img_dialog {
                        d.decal = true;
                    }
                }
            }
            ui.separator();
            crate::theme::section(ui, "Filaments");
            ui.label(RichText::new("These become the filament list in Bambu Studio, each with Bambu's own settings for its type. Match them to your AMS spools.").small().weak());
            let mut remove = false;
            let n = self.doc.filaments.len();
            let mut changed = false;
            let mut to_lib: Option<Filament> = None;
            for i in 0..n {
                ui.horizontal(|ui| {
                    let f = &mut self.doc.filaments[i];
                    ui.label(format!("{:>2}", i + 1));
                    if ui.color_edit_button_srgb(&mut f.color).changed() {
                        changed = true;
                    }
                    if ui.add(egui::TextEdit::singleline(&mut f.name).desired_width(78.0)).changed() {
                        changed = true;
                    }
                    if ui.small_button("★").on_hover_text("Save this filament to My Filaments").clicked() {
                        to_lib = Some(f.clone());
                    }
                    let active = self.paint_slot as usize == i;
                    if ui.radio(active, "").on_hover_text("Use for the paint brush").clicked() {
                        self.paint_slot = i as u8;
                        self.erase = false;
                    }
                });
                ui.horizontal(|ui| {
                    ui.add_space(18.0);
                    let f = &mut self.doc.filaments[i];
                    // hex colour code, kept as typed while editing
                    let id = egui::Id::new(("fil_hex", i));
                    let mut txt = ui.data_mut(|d| d.get_temp::<String>(id)).unwrap_or_else(|| f.hex());
                    let r = ui.add(egui::TextEdit::singleline(&mut txt).desired_width(62.0).font(egui::TextStyle::Monospace)).on_hover_text("Colour code, e.g. #C8102E (from the spool label or Bambu's website)");
                    if r.changed() {
                        if let Some(c) = crate::materials::parse_hex(&txt) {
                            f.color = c;
                            changed = true;
                        }
                    }
                    if r.has_focus() {
                        ui.data_mut(|d| d.insert_temp(id, txt));
                    } else {
                        ui.data_mut(|d| d.remove::<String>(id));
                    }
                    let cur = crate::materials::canonical(&f.material).name.clone();
                    egui::ComboBox::from_id_salt(("fil_mat", i)).width(104.0).height(440.0).selected_text(crate::materials::short(&f.material)).show_ui(ui, |ui| {
                        let mut last_generic = false;
                        for m in crate::materials::all() {
                            let g = m.name.starts_with("Generic");
                            if g && !last_generic {
                                ui.separator();
                            }
                            last_generic = g;
                            if ui.selectable_label(m.name == cur, m.name.trim_start_matches("Bambu ")).on_hover_text(format!("{} · {} °C · {} g/cm³", m.kind, m.nozzle_temp, m.density)).clicked() {
                                f.material = m.name.clone();
                                changed = true;
                            }
                        }
                    });
                });
            }
            ui.horizontal_wrapped(|ui| {
                if ui.add_enabled(n < 24, egui::Button::new("+ Add")).clicked() {
                    self.doc.filaments.push(Filament { name: format!("Filament {}", n + 1), color: [128, 128, 128], material: "Bambu PLA Basic".into() });
                    changed = true;
                }
                if ui.add_enabled(n > 1, egui::Button::new("− Remove last")).clicked() {
                    remove = true;
                }
                if ui.button("★ My Filaments…").on_hover_text("Your saved spools — add them to any design").clicked() {
                    self.my_fils = Some(crate::materials::library());
                }
            });
            {
                let refs: Vec<&Filament> = self.used_slots().into_iter().filter_map(|c| self.doc.filaments.get(c as usize)).collect();
                for w in crate::materials::warnings(&refs) {
                    ui.label(RichText::new(format!("⚠ {w}")).small().color(Color32::from_rgb(240, 170, 60)));
                }
            }
            if let Some(f) = to_lib {
                let mut lib = crate::materials::library();
                lib.retain(|x| !(x.name == f.name && x.color == f.color && x.material == f.material));
                lib.push(f.clone());
                self.status = match crate::materials::save_library(&lib) {
                    Ok(()) => format!("Saved '{}' to My Filaments.", f.name),
                    Err(e) => format!("Couldn't save My Filaments: {e}"),
                };
            }
            if remove {
                self.doc.filaments.pop();
                let max = self.doc.filaments.len() as u8 - 1;
                for o in &mut self.doc.objects {
                    o.color = o.color.min(max);
                }
                self.paint_slot = self.paint_slot.min(max);
                changed = true;
            }
            if changed {
                self.touch();
            }
            ui.separator();
            crate::theme::section(ui, "Objects");
            let mut click: Option<(u64, bool)> = None;
            let mut toggles: Vec<(u64, u8)> = vec![];
            for o in &self.doc.objects {
                ui.horizontal(|ui| {
                    if ui.small_button(if o.visible { "show" } else { "hidden" }).on_hover_text("Show/hide").clicked() {
                        toggles.push((o.id, 0));
                    }
                    if ui.small_button(if o.locked { "locked" } else { "lock" }).on_hover_text("Lock").clicked() {
                        toggles.push((o.id, 1));
                    }
                    let col = if o.hole { Color32::GRAY } else { c32(self.doc.filaments.get(o.color as usize).map(|f| f.color).unwrap_or([128; 3])) };
                    let (r, _) = ui.allocate_exact_size(Vec2::splat(12.0), Sense::hover());
                    ui.painter().rect_filled(r, 2.0, col); ui.painter().rect_stroke(r, 2.0, Stroke::new(1.0, Color32::from_gray(120)), egui::StrokeKind::Inside);
                    let label = format!("{}{}", o.name, if o.hole { " (hole)" } else if o.is_group() { " (group)" } else { "" });
                    let resp = ui.selectable_label(self.selection.contains(&o.id), label);
                    if resp.clicked() {
                        click = Some((o.id, ui.input(|i| i.modifiers.shift || i.modifiers.command)));
                    }
                });
            }
            for (id, what) in toggles {
                if let Some(o) = self.doc.find_mut(id) {
                    if what == 0 { o.visible = !o.visible } else { o.locked = !o.locked }
                }
                self.touch();
            }
            if let Some((id, add)) = click {
                self.select_click(Some(id), add);
            }
        });
    }

    fn select_click(&mut self, id: Option<u64>, add: bool) {
        match (id, add) {
            (Some(id), true) => {
                if let Some(p) = self.selection.iter().position(|&s| s == id) {
                    self.selection.remove(p);
                } else {
                    self.selection.push(id);
                }
            }
            (Some(id), false) => self.selection = vec![id],
            (None, false) => self.selection.clear(),
            _ => {}
        }
        self.geometry_dirty = true;
    }

    fn right_panel(&mut self, ui: &mut egui::Ui) {
        if self.tryit.is_some() {
            egui::ScrollArea::vertical().show(ui, |ui| self.tryit_panel(ui));
            return;
        }
        egui::ScrollArea::vertical().show(ui, |ui| {
            if self.preview.is_some() {
                self.preview_panel(ui);
                ui.separator();
            }
            match self.tool {
                Tool::Paint | Tool::Fill => self.paint_panel(ui),
                Tool::Measure => {
                    crate::theme::section(ui, "Measure");
                    ui.label("Click two points on your model.");
                    if self.measure.len() == 2 {
                        let d = self.measure[1] - self.measure[0];
                        ui.label(RichText::new(format!("Distance: {:.2} mm", d.length())).strong());
                        ui.label(format!("ΔX {:.2}   ΔY {:.2}   ΔZ {:.2}", d.x.abs(), d.y.abs(), d.z.abs()));
                    }
                    if ui.button("Clear").clicked() {
                        self.measure.clear();
                    }
                }
                Tool::Decal => self.decal_panel(ui),
                Tool::SurfaceText => self.stext_panel(ui),
                Tool::Sculpt => self.sculpt_panel(ui),
                Tool::Raise => self.raise_panel(ui),
                Tool::PushPull => {
                    crate::theme::section(ui, "Push / Pull a face");
                    ui.label("Click a flat face, then drag it outward to extrude or inward to cut. Or type an exact distance below.");
                    let mut apply = None;
                    if let Some(pp) = &mut self.pp {
                        ui.horizontal(|ui| {
                            ui.label("Distance");
                            ui.add(egui::DragValue::new(&mut pp.dist).speed(0.1).suffix(" mm"));
                        });
                        ui.label(RichText::new("Positive = extrude out, negative = push in.").small().weak());
                        ui.horizontal(|ui| {
                            if ui.button(RichText::new("Apply").strong()).clicked() {
                                apply = Some(pp.dist);
                            }
                            if ui.button("Cancel").clicked() {
                                apply = Some(f64::NAN);
                            }
                        });
                    } else {
                        ui.label(RichText::new("No face selected.").weak());
                    }
                    match apply {
                        Some(d) if d.is_nan() => {
                            self.pp = None;
                            self.rebuild_batches();
                        }
                        Some(d) => self.apply_pushpull(d),
                        None => {}
                    }
                    ui.label(RichText::new("The part becomes a mesh afterwards (size/position still editable).").small().weak());
                }
                Tool::SnapFaces => {
                    crate::theme::section(ui, "Snap faces together");
                    if self.snap_from.is_none() {
                        ui.label("1. Click the face of the part you want to MOVE.");
                    } else {
                        ui.label(RichText::new("2. Now click the face it should attach to.").strong());
                        if ui.button("Cancel").clicked() {
                            self.snap_from = None;
                        }
                    }
                    ui.label(RichText::new("The first part is turned and moved so the two faces sit flush, touching at the points you clicked.").small().weak());
                }
                Tool::LayFlat => {
                    crate::theme::section(ui, "Lay flat");
                    ui.label("Click a face of an object; it'll be rotated so that face sits on the plate. Great for reducing supports.");
                }
                Tool::Select => {}
            }
            if self.tool == Tool::Select || !self.selection.is_empty() {
                self.split_preview = None;
                self.big.preview = None;
                self.inspector(ui);
                if let Some(id) = self.thread_apply.take() {
                    self.apply_thread(id);
                }
                if let Some(id) = self.split_apply.take() {
                    self.apply_split(id);
                }
                if let Some(id) = self.edge_apply.take() {
                    self.apply_edges(id);
                }
                if let Some(id) = self.hollow_apply.take() {
                    self.apply_hollow(id);
                }
                if let Some(a) = self.sel_action.take() {
                    self.do_sel_action(a);
                }
            }
            ui.separator();
            self.check_panel(ui);
        });
    }

    fn paint_panel(&mut self, ui: &mut egui::Ui) {
        crate::theme::section(ui, if self.tool == Tool::Paint { "Paint brush" } else { "Bucket fill" });
        ui.label("Pick a filament, then click/drag on a model. The brush paints a round dab of the radius below.");
        ui.horizontal_wrapped(|ui| {
            for (i, f) in self.doc.filaments.iter().enumerate() {
                let sel = self.paint_slot as usize == i && !self.erase;
                let (r, resp) = ui.allocate_exact_size(Vec2::splat(26.0), Sense::click());
                ui.painter().rect_filled(r, 4.0, c32(f.color)); ui.painter().rect_stroke(r, 4.0, Stroke::new(1.0, Color32::from_gray(120)), egui::StrokeKind::Inside);
                if sel {
                    ui.painter().rect_stroke(r.expand(2.0), 4.0, Stroke::new(2.5, crate::theme::accent()), egui::StrokeKind::Outside);
                }
                if resp.on_hover_text(format!("{} — {}", i + 1, f.name)).clicked() {
                    self.paint_slot = i as u8;
                    self.erase = false;
                }
            }
        });
        ui.checkbox(&mut self.erase, "Eraser (back to object colour)");
        if self.tool == Tool::Paint {
            ui.add(egui::Slider::new(&mut self.brush_mm, 0.2..=30.0).text("brush radius (mm)").logarithmic(true));
            ui.checkbox(&mut self.paint_edges, "Stay inside edges").on_hover_text("The brush stops at sharp edges and corners, so colour doesn't spill out of a dimple, over a rim or round a corner. Turn off to paint across them.");
        } else {
            ui.add(egui::Slider::new(&mut self.fill_angle, 1.0..=180.0).text("edge angle limit (°)"));
            ui.label(RichText::new("Fill spreads across faces until it meets an edge sharper than this. 180° = whole connected part.").small().weak());
        }
        ui.separator();
        ui.label("Detail for the selected object:");
        ui.horizontal(|ui| {
            ui.add(egui::DragValue::new(&mut self.refine_mm).range(0.2..=10.0).speed(0.05).suffix(" mm"));
            if ui.button("Refine for painting").on_hover_text("Splits faces so no edge is longer than this, so the brush can paint small areas.").clicked() {
                self.refine_for_paint();
            }
        });
        if ui.button("Clear paint on selection").clicked() {
            for id in self.selection.clone() {
                if let Some(o) = self.doc.find_mut(id) {
                    o.paint = None;
                }
            }
            self.touch();
        }
        ui.separator();
    }

    fn inspector(&mut self, ui: &mut egui::Ui) {
        let sel = self.selection.clone();
        if sel.is_empty() {
            crate::theme::section(ui, "Inspector");
            ui.label("Select an object to edit it.");
            return;
        }
        if sel.len() > 1 {
            crate::theme::section(ui, &format!("{} objects selected", sel.len()));
            ui.horizontal(|ui| {
                if ui.button("Solid").clicked() {
                    self.set_hole(false);
                }
                if ui.button("Hole").clicked() {
                    self.set_hole(true);
                }
                if ui.button("Group").clicked() {
                    self.group();
                }
            });
            self.color_picker(ui, &sel);
            ui.label(RichText::new("Line up").strong());
            for (axis, names) in [(0, ["Left", "Centre", "Right"]), (1, ["Front", "Centre", "Back"]), (2, ["Bottom", "Middle", "Top"])] {
                ui.horizontal(|ui| {
                    for (k, n) in names.iter().enumerate() {
                        if ui.button(*n).clicked() {
                            self.align(axis, k as i32 - 1);
                        }
                    }
                });
            }
            ui.horizontal(|ui| {
                ui.label("Space out evenly:");
                if ui.button("↔ left–right").clicked() {
                    self.sel_action = Some(SelAction::Distribute(0));
                }
                if ui.button("↕ front–back").clicked() {
                    self.sel_action = Some(SelAction::Distribute(1));
                }
            });
            if ui.button("Keep only the overlap (intersect)").on_hover_text("Replace the selected parts with just the space they all share").clicked() {
                self.sel_action = Some(SelAction::Intersect);
            }
            self.common_buttons(ui);
            return;
        }
        let id = sel[0];
        let Some(mut o) = self.doc.find(id).cloned() else { return };
        let mut open_sketch = None;
        let mut open_asm: Option<u64> = None;
        let before = format!("{:?}", (&o.name, &o.kind_debug(), o.size, o.pos, o.rot, o.hole, o.color, &o.mirror));
        ui.horizontal(|ui| {
            crate::theme::section(ui, "Inspector");
            if o.locked {
                ui.label("(locked)");
            }
        });
        ui.add(egui::TextEdit::singleline(&mut o.name).desired_width(200.0));
        ui.horizontal(|ui| {
            ui.selectable_value(&mut o.hole, false, "■ Solid");
            ui.selectable_value(&mut o.hole, true, "▨ Hole");
        });
        let mut keep_colors_changed = false;
        if let Kind::Group { keep_colors, .. } = &mut o.kind {
            if ui.checkbox(keep_colors, "Keep each part's colour").on_hover_text("Off = the whole group uses one colour (Tinkercad's default)").changed() {
                keep_colors_changed = true;
            }
        }
        // colour (kept visible for holes, greyed out, so the layout doesn't jump)
        {
            let hole = o.hole;
            ui.add_enabled_ui(!hole, |ui| {
                ui.horizontal_wrapped(|ui| {
                ui.label("Colour");
                for (i, f) in self.doc.filaments.iter().enumerate() {
                    let (r, resp) = ui.allocate_exact_size(Vec2::splat(20.0), Sense::click());
                    ui.painter().rect_filled(r, 3.0, c32(f.color)); ui.painter().rect_stroke(r, 3.0, Stroke::new(1.0, Color32::from_gray(120)), egui::StrokeKind::Inside);
                    if o.color as usize == i {
                        ui.painter().rect_stroke(r.expand(1.5), 3.0, Stroke::new(2.0, crate::theme::accent()), egui::StrokeKind::Outside);
                    }
                    if resp.on_hover_text(format!("{} — {}", i + 1, f.name)).clicked() {
                        o.color = i as u8;
                    }
                }
            });
            });
        }
        // shape parameters
        if let Kind::Shape(s) = &mut o.kind {
            ui.label(RichText::new(s.label()).strong());
            let before_params = format!("{s:?}");
            shape_params(ui, s);
            if matches!(s, Shape::Sketch { .. }) && ui.button("✏ Edit sketch…").clicked() {
                open_sketch = crate::sketch::SketchEditor::from_shape(s, o.id);
            }
            if matches!(s, Shape::CookieCutter { .. }) && ui.button("✏ Draw or trace the outline…").clicked() {
                open_sketch = crate::sketch::SketchEditor::from_shape(s, o.id);
            }
            if format!("{s:?}") != before_params {
                if let Shape::CookieCutter { height, .. } = s {
                    o.size.z = *height;
                } else if let Some(n) = s.natural_size() {
                    o.size = n;
                }
            }
        } else if let Kind::Mesh(m) = &o.kind {
            ui.label(format!("Mesh · {} triangles", m.tris.len()));
        }
        if let Some(tag) = o.piece.clone() {
            if let Some(asm) = self.doc.assemblies.iter().find(|a| a.id == tag.group) {
                let total = asm.layout.total();
                let nb: Vec<String> = asm.layout.neighbours(tag.number).iter().map(|(m, side)| format!("{m} ({side})")).collect();
                egui::Frame::new().fill(crate::theme::accent_soft()).corner_radius(6.0).inner_margin(8.0).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(RichText::new(format!("Piece {} of {total} · {}", tag.number, asm.name)).strong());
                    if !nb.is_empty() {
                        ui.label(RichText::new(format!("Joins {}", nb.join(", "))).small());
                    }
                    if ui.button(RichText::new("Assembly map").strong()).on_hover_text("See every piece put back together, numbered, with the order to glue them").clicked() {
                        open_asm = Some(tag.group);
                    }
                });
            }
        }
        if open_sketch.is_some() {
            self.sketch = open_sketch;
        }
        if let Some(g) = open_asm {
            self.enter_assembly(g);
            return;
        }
        if !o.hole {
            egui::CollapsingHeader::new("Round / bevel edges").id_salt("edges_hdr").show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.radio_value(&mut self.edge_chamfer, false, "Round");
                    ui.radio_value(&mut self.edge_chamfer, true, "Bevel");
                    ui.add(egui::DragValue::new(&mut self.edge_radius).range(0.2..=20.0).speed(0.1).suffix(" mm"));
                });
                ui.checkbox(&mut self.edge_skip_bottom, "Keep edges on the plate sharp").on_hover_text("Rounded bottom edges print as overhangs; a bevel there is fine");
                if ui.button("Apply to all sharp outside edges").clicked() {
                    self.edge_apply = Some(o.id);
                }
                ui.label(RichText::new("The part becomes a mesh, so its shape settings no longer apply. Ctrl+Z undoes it.").small().weak());
            });
            egui::CollapsingHeader::new("Hollow it out").id_salt("hollow_hdr").show(ui, |ui| {
                ui.add(egui::Slider::new(&mut self.hollow_wall, 0.8..=6.0).text("wall (mm)"));
                ui.checkbox(&mut self.hollow_open, "Open the bottom").on_hover_text("For lamp covers, vases and anything that sits over something");
                if !self.hollow_open {
                    ui.add(egui::Slider::new(&mut self.hollow_drain, 0.0..=12.0).text("hole in the bottom (mm, 0 = none)"));
                }
                if ui.button("Hollow").clicked() {
                    self.hollow_apply = Some(o.id);
                }
                ui.label(RichText::new("Saves plastic and time on big solid parts. In Bambu Studio set the wall loops to cover the thickness you chose.").small().weak());
            });
            let wb = self.world_bounds(o.id);
            if self.scan_cols.contains_key(&o.id) {
                let ntris = match &o.kind {
                    Kind::Mesh(m) => m.tris.len(),
                    _ => 0,
                };
                if self.scan_cols.get(&o.id).map(|s| s.baked.mesh.tris.len() == ntris).unwrap_or(false) {
                    egui::CollapsingHeader::new("Scan colours").id_salt("scan_cols").default_open(true).show(ui, |ui| {
                        self.scan_colour_section(ui, o.id);
                    });
                }
            }
            let force = if std::mem::take(&mut self.big.open_next) { Some(true) } else { None };
            let big_open = egui::CollapsingHeader::new("Big print — cut into pieces").id_salt("big_hdr").open(force).show(ui, |ui| {
                self.big_print_section(ui, o.id, wb);
            });
            if big_open.body_returned.is_some() {
                self.big.preview = Some(o.id);
            }
            egui::CollapsingHeader::new("Add a thread").id_salt("thread_hdr").show(ui, |ui| {
                ui.horizontal(|ui| {
                    if ui.radio(self.thread_outside, "Screw thread").clicked() {
                        self.thread_outside = true;
                        self.thread_d = None;
                    }
                    if ui.radio(!self.thread_outside, "Threaded hole").clicked() {
                        self.thread_outside = false;
                        self.thread_d = None;
                    }
                });
                let width = (wb.max.x - wb.min.x).min(wb.max.y - wb.min.y);
                let mut d = match self.thread_d {
                    Some((id, d)) if id == o.id => d,
                    _ => if self.thread_outside { width } else { (width * 0.5).round().max(3.0) },
                };
                ui.add(egui::Slider::new(&mut d, 2.0..=width.max(3.0)).text("diameter (mm)"));
                self.thread_d = Some((o.id, d));
                ui.horizontal(|ui| {
                    ui.checkbox(&mut self.thread_pitch_auto, "Standard pitch");
                    if self.thread_pitch_auto {
                        self.thread_pitch = crate::parts::coarse_pitch(d).max((d / 10.0).min(3.0));
                        ui.label(format!("{:.2} mm", self.thread_pitch));
                    } else {
                        ui.add(egui::DragValue::new(&mut self.thread_pitch).range(0.4..=6.0).speed(0.05).suffix(" mm"));
                    }
                });
                let hmax = (wb.max.z - wb.min.z).max(1.0);
                self.thread_len = self.thread_len.min(hmax);
                ui.add(egui::Slider::new(&mut self.thread_len, 1.0..=hmax).text("length (mm)"));
                ui.horizontal(|ui| {
                    ui.radio_value(&mut self.thread_top, true, "At the top");
                    ui.radio_value(&mut self.thread_top, false, "At the bottom");
                });
                if ui.button("Add thread").clicked() {
                    self.thread_apply = Some(o.id);
                }
                ui.label(RichText::new(if self.thread_outside {
                    "That end of the part becomes a solid screw. Matching hole: same diameter and pitch (the hole gets your Fit test gap)."
                } else {
                    "Cuts a threaded hole down the middle, with a lead-in at the opening."
                }).small().weak());
            });
            egui::CollapsingHeader::new("Split into pieces").id_salt("split_hdr").show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label("Cut across");
                    for (i, n) in ["X", "Y", "Z"].iter().enumerate() {
                        ui.radio_value(&mut self.split_axis, i, *n);
                    }
                });
                let a = self.split_axis;
                let (lo, hi) = (wb.min[a], wb.max[a]);
                let mut at = match self.split_at {
                    Some((id, ax, v)) if id == o.id && ax == a => v,
                    _ => (lo + hi) / 2.0,
                };
                ui.add(egui::Slider::new(&mut at, (lo + 1.0)..=(hi - 1.0).max(lo + 1.0)).text("cut at (mm)"));
                self.split_at = Some((o.id, a, at));
                self.split_preview = Some((o.id, a, at));
                ui.checkbox(&mut self.split_pins, "Alignment pins (printed separately, glue in)");
                if self.split_pins {
                    ui.add(egui::Slider::new(&mut self.split_pin_d, 2.0..=10.0).text("pin diameter (mm)"));
                }
                if ui.button("Split").clicked() {
                    self.split_apply = Some(o.id);
                }
                ui.label(RichText::new("The orange plane shows the cut. Then use Make it printable to lay the pieces flat.").small().weak());
            });
        }
        ui.separator();
        ui.label(RichText::new("Size (mm)").strong());
        let old_size = o.size;
        ui.horizontal(|ui| {
            ui.label("W");
            ui.add(egui::DragValue::new(&mut o.size.x).speed(0.2).range(0.05..=2000.0).max_decimals(2));
            ui.label("D");
            ui.add(egui::DragValue::new(&mut o.size.y).speed(0.2).range(0.05..=2000.0).max_decimals(2));
            ui.label("H");
            ui.add(egui::DragValue::new(&mut o.size.z).speed(0.2).range(0.05..=2000.0).max_decimals(2));
        });
        ui.checkbox(&mut self.uniform_scale, "Keep proportions");
        if self.uniform_scale && o.size != old_size {
            let f = (0..3).find(|&k| o.size[k] != old_size[k]).map(|k| o.size[k] / old_size[k]).unwrap_or(1.0);
            o.size = old_size * f;
        }
        ui.label(RichText::new("Position (mm, bottom centre)").strong());
        ui.horizontal(|ui| {
            ui.label("X");
            ui.add(egui::DragValue::new(&mut o.pos.x).speed(0.2).max_decimals(2));
            ui.label("Y");
            ui.add(egui::DragValue::new(&mut o.pos.y).speed(0.2).max_decimals(2));
            ui.label("Z");
            ui.add(egui::DragValue::new(&mut o.pos.z).speed(0.2).max_decimals(2));
        });
        ui.label(RichText::new("Rotation (°)").strong());
        ui.horizontal(|ui| {
            ui.label("X");
            ui.add(egui::DragValue::new(&mut o.rot.x).speed(1.0).max_decimals(1));
            ui.label("Y");
            ui.add(egui::DragValue::new(&mut o.rot.y).speed(1.0).max_decimals(1));
            ui.label("Z");
            ui.add(egui::DragValue::new(&mut o.rot.z).speed(1.0).max_decimals(1));
        });
        let after = format!("{:?}", (&o.name, &o.kind_debug(), o.size, o.pos, o.rot, o.hole, o.color, &o.mirror));
        if (after != before || keep_colors_changed) && !o.locked {
            if o.size != old_size {
                o.paint = o.paint.take(); // paint survives scaling (same topology)
            }
            if let Some(slot) = self.doc.find_mut(id) {
                *slot = o.clone();
            }
            self.touch();
        }
        ui.horizontal(|ui| {
            ui.label("Rotate 90°:");
            for (n, ax) in [("X", DVec3::X), ("Y", DVec3::Y), ("Z", DVec3::Z)] {
                if ui.small_button(format!("↻{n}")).clicked() {
                    self.rotate_sel(ax, 90.0);
                }
            }
        });
        self.color_picker_paint_info(ui, &o);
        egui::CollapsingHeader::new("Colour by height (stripes)").default_open(false).show(ui, |ui| {
            ui.label(RichText::new("From each height up (measured from the part's bottom), use that filament.").small().weak());
            let mut remove = None;
            let nfil = self.doc.filaments.len();
            for (i, (h, c)) in self.bands.iter_mut().enumerate() {
                ui.horizontal(|ui| {
                    ui.label("from");
                    ui.add(egui::DragValue::new(h).range(0.0..=1000.0).speed(0.2).suffix(" mm"));
                    for f in 0..nfil {
                        let (r, resp) = ui.allocate_exact_size(Vec2::splat(16.0), Sense::click());
                        let col = self.doc.filaments[f].color;
                        ui.painter().rect_filled(r, 2.0, c32(col));
                        ui.painter().rect_stroke(r, 2.0, Stroke::new(if *c as usize == f { 2.0 } else { 1.0 }, if *c as usize == f { crate::theme::accent() } else { Color32::from_gray(120) }), egui::StrokeKind::Outside);
                        if resp.clicked() {
                            *c = f as u8;
                        }
                    }
                    if ui.small_button("✖").clicked() {
                        remove = Some(i);
                    }
                });
            }
            if let Some(i) = remove {
                self.bands.remove(i);
            }
            ui.horizontal(|ui| {
                if ui.button("+ Add band").clicked() {
                    let last = self.bands.last().map(|b| b.0).unwrap_or(0.0);
                    self.bands.push((last + 5.0, (self.bands.len() % nfil.max(1)) as u8));
                }
                if ui.add_enabled(!self.bands.is_empty() && !o.locked, egui::Button::new(RichText::new("Apply stripes").strong())).clicked() {
                    self.apply_bands();
                }
            });
        });
        self.common_buttons(ui);
    }

    fn color_picker(&mut self, ui: &mut egui::Ui, sel: &[u64]) {
        ui.horizontal_wrapped(|ui| {
            ui.label("Colour all");
            let fl = self.doc.filaments.clone();
            for (i, f) in fl.iter().enumerate() {
                let (r, resp) = ui.allocate_exact_size(Vec2::splat(20.0), Sense::click());
                ui.painter().rect_filled(r, 3.0, c32(f.color)); ui.painter().rect_stroke(r, 3.0, Stroke::new(1.0, Color32::from_gray(120)), egui::StrokeKind::Inside);
                if resp.on_hover_text(&f.name).clicked() {
                    for id in sel {
                        if let Some(o) = self.doc.find_mut(*id) {
                            o.color = i as u8;
                        }
                    }
                    self.touch();
                }
            }
        });
    }

    fn color_picker_paint_info(&self, ui: &mut egui::Ui, o: &Object) {
        if let Some(p) = &o.paint {
            let n = p.iter().filter(|&&c| c != NO_COLOR).count();
            ui.label(RichText::new(format!("{n} painted faces")).small());
        }
    }

    fn common_buttons(&mut self, ui: &mut egui::Ui) {
        ui.separator();
        ui.horizontal_wrapped(|ui| {
            if ui.button("Drop to bed").clicked() {
                self.drop_to_bed();
            }
            if ui.button("Auto-orient").on_hover_text("Turn it to print with the fewest supports and the most on the plate").clicked() {
                self.auto_orient();
            }
            if ui.button("Centre on bed").clicked() {
                self.center_on_bed();
            }
            if ui.button("Duplicate").clicked() {
                self.duplicate();
            }
            if ui.button("Delete").clicked() {
                self.delete_selection();
            }
        });
        if ui.button("★ Save to My Parts…").on_hover_text("Keep this design to reuse in other projects").clicked() {
            let name = if self.selection.len() == 1 { self.doc.find(self.selection[0]).map(|o| o.name.clone()).unwrap_or_default() } else { String::new() };
            self.save_part = Some(name);
        }
        let n = self.doc.plate_count();
        if n > 1 {
            ui.horizontal_wrapped(|ui| {
                ui.label("Move to:");
                let cur = self.doc.plate;
                for p in (0..n).filter(|p| *p != cur) {
                    if ui.small_button(format!("Plate {}", p + 1)).clicked() {
                        self.move_selection_to_plate(p);
                    }
                }
            });
        }
        ui.horizontal(|ui| {
            ui.label("Mirror:");
            for (n, ax) in [("X", 0), ("Y", 1), ("Z", 2)] {
                if ui.small_button(n).clicked() {
                    self.mirror(ax);
                }
            }
            if ui.small_button("Array…").clicked() {
                self.show_array = true;
            }
            if ui.small_button("Repair").on_hover_text("Fix holes / flipped faces in imported meshes").clicked() {
                self.repair_selection();
            }
        });
    }

    fn check_panel(&mut self, ui: &mut egui::Ui) {
        crate::theme::section(ui, "Print check");
        ui.horizontal(|ui| {
            if ui.add_enabled(self.check_rx.is_none(), egui::Button::new("Run check")).clicked() {
                self.start_check();
            }
            if self.check_rx.is_some() {
                ui.spinner();
            }
            ui.add(egui::DragValue::new(&mut self.overhang_deg).range(20.0..=80.0).suffix("° overhang limit"));
        });
        let Some(r) = self.report.clone() else {
            ui.label(RichText::new("Not checked since the last change.").weak());
            return;
        };
        // plain-language verdict
        let errors = r.issues.iter().filter(|i| i.severity == Severity::Error).count();
        let warns = r.issues.iter().filter(|i| i.severity == Severity::Warning).count();
        let (title, sub, fg, bg) = if errors > 0 {
            (
                "✖  Not ready to print".to_string(),
                format!("Fix the {errors} red problem{} below first — the print would likely fail or come out wrong.", if errors == 1 { "" } else { "s" }),
                crate::theme::bad_banner().0,
                crate::theme::bad_banner().1,
            )
        } else if warns > 0 {
            (
                "✔  Ready to print".to_string(),
                format!("It will print. {warns} orange note{} below {} worth a look but won't stop the print.", if warns == 1 { "" } else { "s" }, if warns == 1 { "is" } else { "are" }),
                crate::theme::ok_banner().0,
                crate::theme::ok_banner().1,
            )
        } else {
            (
                "✔  Ready to print".to_string(),
                "No problems found.".to_string(),
                crate::theme::ok_banner().0,
                crate::theme::ok_banner().1,
            )
        };
        let mut walk = false;
        egui::Frame::new().fill(bg).corner_radius(6.0).inner_margin(8.0).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(RichText::new(title).size(17.0).strong().color(fg));
            ui.label(RichText::new(sub).color(fg));
            if errors + warns > 0 {
                ui.add_space(4.0);
                let label = if errors > 0 { "Walk me through fixing these" } else { "Walk me through these" };
                if ui.button(RichText::new(label).strong()).on_hover_text("Shows each problem in the view, one at a time, with how to fix it").clicked() {
                    walk = true;
                }
            }
        });
        if walk {
            self.start_walkthrough();
        }
        ui.label(RichText::new("✖ red = must fix   ⚠ orange = worth knowing   ℹ blue = info only").small().weak());
        ui.add_space(4.0);
        for s in r.summary.iter().filter(|s| !s.starts_with("No problems found")) {
            ui.label(RichText::new(s).small());
        }
        ui.add_space(4.0);
        let mut clicked = None;
        for (i, is) in r.issues.iter().enumerate() {
            let (icon, col) = match is.severity {
                Severity::Error => ("✖", crate::theme::error()),
                Severity::Warning => ("⚠", crate::theme::warn()),
                Severity::Info => ("ℹ", crate::theme::info()),
            };
            let sel = self.selected_issue == Some(i);
            let who = is.object.and_then(|id| self.doc.find(id)).map(|o| format!(" · {}", o.name)).unwrap_or_default();
            let resp = ui.selectable_label(sel, RichText::new(format!("{icon} {}{who}", is.title)).color(col).strong());
            if resp.clicked() {
                clicked = Some(i);
            }
            if sel && !self.fixw.on {
                egui::Frame::new().fill(crate::theme::accent_soft()).corner_radius(6.0).inner_margin(8.0).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    self.fix_card(ui, i, false);
                });
            }
        }
        if let Some(i) = clicked {
            if self.selected_issue == Some(i) {
                self.selected_issue = None;
                self.leave_fix();
            } else {
                self.focus_issue(i);
                if let Some(p) = self.walk_list().iter().position(|&x| x == i) {
                    self.fixw.pos = p;
                }
            }
            self.geometry_dirty = true;
        }
    }

    fn fit_view(&mut self, selection_only: bool) {
        let b = if selection_only && !self.selection.is_empty() {
            self.selection_bounds()
        } else {
            self.entries.iter().fold(Aabb::empty(), |a, e| a.union(&e.mesh.bounds()))
        };
        if b.is_empty() {
            self.camera.target = DVec3::new(0.0, 0.0, 10.0);
            self.camera.dist = 320.0;
            return;
        }
        self.camera.target = b.center();
        self.camera.dist = (b.size().length() * 1.8).max(30.0);
    }

    // ---------------------------------------------------------- viewport

    fn viewport(&mut self, ui: &mut egui::Ui) {
        if self.asm.is_some() {
            self.asm_viewport(ui);
            return;
        }
        if self.tryit.is_some() {
            self.tryit_viewport(ui);
            return;
        }
        let rect = ui.available_rect_before_wrap();
        let resp = ui.allocate_rect(rect, Sense::click_and_drag());
        self.last_view_rect = rect;
        let aspect = (rect.width() / rect.height().max(1.0)) as f64;
        let view = self.camera.view();
        let proj = self.camera.proj(aspect);
        // GL paint
        let renderer = self.renderer.clone();
        let cb = egui::PaintCallback {
            rect,
            callback: Arc::new(eframe::egui_glow::CallbackFn::new(move |_info, painter| unsafe {
                renderer.lock().unwrap().paint(painter.gl());
            })),
        };
        ui.painter().add(cb);


        // one-sided resize handles (Tinkercad-style)
        let mut handle_active = self.resize.is_some();
        let (p_pressed, p_down, p_pos) = ui.input(|i| (i.pointer.button_pressed(egui::PointerButton::Primary), i.pointer.button_down(egui::PointerButton::Primary), i.pointer.hover_pos()));
        let handles = self.resize_handles(rect);
        if p_pressed && self.tool == Tool::Select && resp.hovered() {
            if let Some(pp) = p_pos {
                if let Some(h) = handles.iter().find(|h| h.2.distance(pp) < 10.0) {
                    let o = self.doc.find(self.selection[0]).cloned().unwrap();
                    let (ro, rd) = self.camera.ray(rect, pp);
                    let s0 = line_param(h.3, h.4, ro, rd);
                    // the opposite face stays put
                    let anchor = self.face_world(&o, h.0, -h.1);
                    self.resize = Some(ResizeDrag { id: o.id, axis: h.0, sign: h.1, start: o, anchor, origin: h.3, dir: h.4, s0 });
                    handle_active = true;
                }
            }
        }
        if let Some(rd) = self.resize.clone() {
            handle_active = true;
            if !p_down {
                self.resize = None;
            } else if let Some(pp) = p_pos {
                let (ro, rdir) = self.camera.ray(rect, pp);
                let s = line_param(rd.origin, rd.dir, ro, rdir);
                let mut len = rd.start.size[rd.axis] + (s - rd.s0);
                if self.snap > 0.0 && !mods_shift(ui) {
                    len = (len / self.snap).round() * self.snap;
                }
                let len = len.max(0.1);
                let mut o = rd.start.clone();
                o.size[rd.axis] = len;
                o.pos = DVec3::ZERO;
                let at_zero = self.face_world(&o, rd.axis, -rd.sign);
                o.pos = rd.anchor - at_zero;
                if let Some(slot) = self.doc.find_mut(rd.id) {
                    if slot.size != o.size || slot.pos != o.pos {
                        *slot = o;
                        self.touch();
                    }
                }
            }
        }

        // push / pull
        let mut pp_active = false;
        if self.tool == Tool::PushPull {
            if p_pressed && resp.hovered() {
                if let Some(pp) = p_pos {
                    if let Some(h) = self.pick(rect, pp) {
                        let e = &self.entries[h.entry];
                        if !self.doc.find(e.id).map(|o| o.locked).unwrap_or(true) {
                            let region = e.mesh.flat_region(h.tri as usize, 1.0);
                            let (n, _) = e.mesh.tri_normal_area(h.tri as usize);
                            let (ro, rd) = self.camera.ray(rect, pp);
                            let s0 = line_param(h.point, n, ro, rd);
                            self.pp = Some(PushPull { id: e.id, region, n, origin: h.point, dist: 0.0, dragging: true, s0 });
                            self.selection = vec![e.id];
                            self.rebuild_batches();
                        }
                    }
                }
            }
            if let Some(mut pp) = self.pp.clone() {
                if pp.dragging {
                    pp_active = true;
                    if p_down {
                        if let Some(p) = p_pos {
                            let (ro, rd) = self.camera.ray(rect, p);
                            let mut d = line_param(pp.origin, pp.n, ro, rd) - pp.s0;
                            if self.snap > 0.0 && !mods_shift(ui) {
                                d = (d / self.snap).round() * self.snap;
                            }
                            if (d - pp.dist).abs() > 1e-9 {
                                pp.dist = d;
                                self.pp = Some(pp.clone());
                                self.rebuild_batches();
                            }
                        }
                    } else {
                        pp.dragging = false;
                        let d = pp.dist;
                        self.pp = Some(pp);
                        if d.abs() > 1e-6 {
                            self.apply_pushpull(d);
                        }
                    }
                }
            }
        }

        if self.tool == Tool::Sculpt && self.sculpt_interact(ui, rect, resp.hovered(), p_pressed, p_down, p_pos) {
            pp_active = true;
        }
        if self.tool == Tool::Raise && self.raise_interact(ui, rect, resp.hovered(), p_pressed, p_down, p_pos) && (p_down || p_pressed) {
            pp_active = true;
        }

        // gizmo
        let mut gizmo_active = handle_active || pp_active;
        if !handle_active && !pp_active && self.tool == Tool::Select && self.gizmo_kind != GizmoKind::Off && !self.selection.is_empty() && !self.selected().iter().any(|o| o.locked) {
            let b = self.selection_bounds();
            let single = if self.selection.len() == 1 { self.doc.find(self.selection[0]).cloned() } else { None };
            let rot = single.as_ref().map(|o| o.rotation()).unwrap_or(DQuat::IDENTITY);
            // No centre handles: they sit on top of the object and would steal a normal drag
            // (the view-plane move handle also changes height, which looks like sinking).
            let modes = match self.gizmo_kind {
                GizmoKind::Move => GizmoMode::TranslateX | GizmoMode::TranslateY | GizmoMode::TranslateZ | GizmoMode::TranslateXY,
                GizmoKind::Rotate => GizmoMode::RotateX | GizmoMode::RotateY | GizmoMode::RotateZ,
                _ => GizmoMode::ScaleX | GizmoMode::ScaleY | GizmoMode::ScaleZ | GizmoMode::ScaleXY,
            };
            let shift = ui.input(|i| i.modifiers.shift);
            self.gizmo.update_config(GizmoConfig {
                view_matrix: view.into(),
                projection_matrix: proj.into(),
                viewport: rect,
                modes,
                orientation: if self.gizmo_kind == GizmoKind::Scale { GizmoOrientation::Local } else { GizmoOrientation::Global },
                snapping: !shift,
                snap_angle: 15f32.to_radians(),
                snap_distance: self.snap.max(0.01) as f32,
                snap_scale: 0.05,
                visuals: GizmoVisuals { gizmo_size: 110.0, stroke_width: 5.0, ..Default::default() },
                ..Default::default()
            });
            let t = transform_gizmo_egui::math::Transform::from_scale_rotation_translation(
                DVec3::ONE,
                if self.gizmo_kind == GizmoKind::Scale { rot } else { DQuat::IDENTITY },
                b.center(),
            );
            if let Some(result) = self.drive_gizmo(ui, &resp, rect, t) {
                gizmo_active = true;
                if self.gizmo_start.is_none() {
                    self.gizmo_start = Some(self.selected().iter().map(|o| (o.id, o.pos, o.rot, o.size)).collect());
                    let ids = self.selection.clone();
                    let others = self.entries.iter().filter(|e| !ids.contains(&e.id) && !e.hole).map(|e| e.mesh.bounds()).collect();
                    self.gizmo_ctx = (b, others);
                }
                let start = self.gizmo_start.clone().unwrap();
                let pivot = b.center();
                match result {
                    GizmoResult::Translation { total, .. } => {
                        let mut d = DVec3::from(total);
                        if !shift {
                            let moving = [d.x.abs() > 1e-9, d.y.abs() > 1e-9, d.z.abs() > 1e-9];
                            self.grid_snap_abs(start[0].1, &mut d, moving);
                            self.guides.clear();
                            let (gsb, gothers) = self.gizmo_ctx.clone();
                            self.snap_to_neighbours(&gsb, &gothers, &mut d, [moving[0], moving[1]]);
                        }
                        for (id, p, _, _) in &start {
                            if let Some(o) = self.doc.find_mut(*id) {
                                o.pos = *p + d;
                            }
                        }
                    }
                    GizmoResult::Rotation { axis, total, .. } => {
                        let q = DQuat::from_axis_angle(DVec3::from(axis).normalize(), -total);
                        let multi = start.len() > 1;
                        // rotate about the selection centre at drag start
                        let sp: DVec3 = if multi {
                            pivot
                        } else {
                            DVec3::ZERO
                        };
                        for (id, p, r, s) in &start {
                            if let Some(o) = self.doc.find_mut(*id) {
                                let half = DVec3::new(0.0, 0.0, s.z / 2.0);
                                o.rot = *r;
                                let r0 = o.rotation();
                                o.set_rotation(q * r0);
                                let c = *p + half;
                                o.pos = if multi { sp + q * (c - sp) - half } else { *p };
                            }
                        }
                    }
                    GizmoResult::Scale { total } => {
                        let f = DVec3::from(total);
                        for (id, p, _, s) in &start {
                            if let Some(o) = self.doc.find_mut(*id) {
                                o.size = (*s * f).max(DVec3::splat(0.05));
                                let half0 = s.z / 2.0;
                                let half1 = o.size.z / 2.0;
                                o.pos = DVec3::new(p.x, p.y, p.z + half0 - half1);
                            }
                        }
                    }
                    _ => {}
                }
                self.touch();
            }
            if self.gizmo_grab {
                gizmo_active = true;
            }
        } else {
            self.gizmo_grab = false;
        }
        if !gizmo_active && !ui.input(|i| i.pointer.primary_down()) {
            if self.gizmo_start.is_some() {
                self.guides.clear();
            }
            self.gizmo_start = None;
        }

        // hover
        let pointer = resp.hover_pos();
        let dragging_obj = matches!(self.drag, Drag::Move { .. } | Drag::Orbit | Drag::Pan) || gizmo_active;
        self.hover = if dragging_obj { None } else { pointer.and_then(|p| self.pick(rect, p)) };

        // drags
        let mods = ui.input(|i| i.modifiers);
        if !gizmo_active {
            if resp.drag_started_by(egui::PointerButton::Primary) {
                let press = ui.input(|i| i.pointer.press_origin()).unwrap_or_default();
                let hit = self.pick(rect, press);
                self.drag = match (&self.tool, hit) {
                    (Tool::Paint, Some(h)) => {
                        self.paint_at(&h, false);
                        Drag::Paint
                    }
                    (Tool::Select, Some(h)) => {
                        let id = self.entries[h.entry].id;
                        if !self.selection.contains(&id) {
                            self.selection = vec![id];
                            self.geometry_dirty = true;
                        }
                        if mods.alt {
                            self.duplicate_in_place();
                        }
                        if self.selected().iter().any(|o| o.locked) {
                            Drag::Orbit
                        } else {
                            self.begin_move(h.point)
                        }
                    }
                    (_, None) if mods.shift => Drag::Box { start: press },
                    _ => Drag::Orbit,
                };
            }
            if resp.drag_started_by(egui::PointerButton::Secondary) {
                // right-drag slides the view; Shift+right-drag orbits
                self.drag = if mods.shift { Drag::Orbit } else { Drag::Pan };
            }
            if resp.drag_started_by(egui::PointerButton::Middle) {
                self.drag = Drag::Pan;
            }
        }
        let delta = resp.drag_delta();
        match &self.drag {
            Drag::Orbit => {
                self.camera.yaw -= delta.x as f64 * 0.35;
                self.camera.pitch = (self.camera.pitch + delta.y as f64 * 0.35).clamp(-89.9, 89.9);
            }
            Drag::Pan => {
                let s = self.camera.dist * 0.0016;
                let v = self.camera.view().inverse();
                let right = v.transform_vector3(DVec3::X);
                let up = v.transform_vector3(DVec3::Y);
                self.camera.target += (-right * delta.x as f64 + up * delta.y as f64) * s;
            }
            Drag::Move { plane_z, start_hit, start, sb, others, riding, samples } => {
                let (plane_z, start_hit, start, sb, others, riding, samples) =
                    (*plane_z, *start_hit, start.clone(), *sb, others.clone(), *riding, samples.clone());
                if let Some(p) = pointer {
                    let (o, d) = self.camera.ray(rect, p);
                    let ids_now: Vec<u64> = start.iter().map(|x| x.0).collect();
                    // follow the surface under the cursor (Tinkercad-style); else the drag plane
                    let surf = if mods.shift { None } else { self.pick_excluding(o, d, &ids_now) };
                    if d.z.abs() > 1e-6 || surf.is_some() {
                        let t = if d.z.abs() > 1e-6 { (plane_z - o.z) / d.z } else { -1.0 };
                        if t > 0.0 || surf.is_some() {
                            let h = surf.unwrap_or(o + d * t);
                            let mut dd = h - start_hit;
                            dd.z = 0.0;
                            let free = mods.shift;
                            if !free {
                                self.grid_snap_abs(start[0].1, &mut dd, [true, true, false]);
                            }
                            self.guides.clear();
                            if !free {
                                self.snap_to_neighbours(&sb, &others, &mut dd, [true, true]);
                            }
                            let ids: Vec<u64> = start.iter().map(|x| x.0).collect();
                            if riding && !free {
                                // sit on whatever is under the footprint (or the plate)
                                let mut floor: f64 = 0.0;
                                for (x, y, off) in &samples {
                                    let top = self.surface_below(x + dd.x, y + dd.y, &ids);
                                    floor = floor.max(top - off);
                                }
                                dd.z = floor - sb.min.z;
                            }
                            for (id, sp) in start {
                                if let Some(ob) = self.doc.find_mut(id) {
                                    ob.pos = sp + dd;
                                }
                            }
                            self.touch();
                        }
                    }
                }
            }
            Drag::Paint => {
                if let Some(h) = self.hover.take() {
                    self.paint_at(&h, false);
                }
            }
            Drag::Box { start } => {
                if let Some(p) = pointer {
                    let r = Rect::from_two_pos(*start, p);
                    ui.painter().rect(r, 0.0, Color32::from_rgba_unmultiplied(40, 110, 230, 30), Stroke::new(1.0, Color32::from_rgb(40, 110, 230)), egui::StrokeKind::Inside);
                }
            }
            Drag::None => {}
        }
        if resp.drag_stopped() {
            self.guides.clear();
            if let Drag::Box { start } = self.drag {
                if let Some(p) = pointer {
                    let r = Rect::from_two_pos(start, p);
                    let ids: Vec<u64> = self
                        .entries
                        .iter()
                        .filter(|e| self.camera.project(rect, e.mesh.bounds().center()).map(|q| r.contains(q)).unwrap_or(false))
                        .map(|e| e.id)
                        .collect();
                    self.selection = ids;
                    self.geometry_dirty = true;
                }
            }
            self.drag = Drag::None;
        }

        // double-click a part to zoom in on it
        if resp.double_clicked() && !gizmo_active && self.tool == Tool::Select {
            if let Some(h) = pointer.and_then(|p| self.pick(rect, p)) {
                let id = self.entries[h.entry].id;
                self.selection = vec![id];
                self.fit_view(true);
            }
        }
        // clicks
        if resp.clicked() && !gizmo_active {
            let hit = pointer.and_then(|p| self.pick(rect, p));
            match self.tool {
                Tool::Select => {
                    let id = hit.map(|h| self.entries[h.entry].id);
                    self.select_click(id, mods.shift || mods.command);
                }
                Tool::Paint => {
                    if let Some(h) = hit {
                        self.paint_at(&h, false);
                    }
                }
                Tool::Fill => {
                    if let Some(h) = hit {
                        self.paint_at(&h, true);
                    }
                }
                Tool::Measure => {
                    if let Some(h) = hit {
                        if self.measure.len() >= 2 {
                            self.measure.clear();
                        }
                        self.measure.push(h.point);
                    }
                }
                Tool::LayFlat => {
                    if let Some(h) = hit {
                        self.lay_flat(&h);
                    }
                }
                Tool::SnapFaces => {
                    if let Some(h) = hit {
                        self.snap_face_click(&h);
                    }
                }
                Tool::PushPull | Tool::Sculpt | Tool::Raise => {}
                Tool::Decal => {
                    if let Some(h) = hit {
                        self.apply_decal(&h);
                    }
                }
                Tool::SurfaceText => {
                    if let Some(h) = hit {
                        self.apply_stext(&h);
                    }
                }
            }
        }

        // zoom
        if resp.hovered() {
            let (scroll, zoom) = ui.input(|i| (i.smooth_scroll_delta.y, i.zoom_delta()));
            let mut k = 1.0;
            if scroll != 0.0 {
                k *= (-(scroll as f64) * 0.0018).exp();
            }
            if zoom != 1.0 {
                k /= zoom as f64;
            }
            if k != 1.0 {
                let old = self.camera.dist;
                let new = (old * k).clamp(5.0, 5000.0);
                // zoom towards whatever is under the pointer, so it stays put on screen
                let focus = pointer.and_then(|p| {
                    self.pick(rect, p).map(|h| h.point).or_else(|| {
                        let (o, d) = self.camera.ray(rect, p);
                        (d.z.abs() > 1e-6 && -o.z / d.z > 0.0).then(|| o + d * (-o.z / d.z))
                    })
                });
                if let Some(f) = focus {
                    let k = new / old;
                    self.camera.target = f + (self.camera.target - f) * k;
                }
                self.camera.dist = new;
            }
        }

        self.refresh_world();
        if self.fit_next {
            self.fit_next = false;
            self.camera.yaw = -60.0;
            self.camera.pitch = 32.0;
            self.fit_view(false);
        }
        let below = self.camera.eye().z < 0.0;
        if below != self.bed_below {
            self.bed_below = below;
            self.rebuild_batches();
        }

        {
            let mut r = self.renderer.lock().unwrap();
            r.view_proj = (self.camera.proj(aspect) * self.camera.view()).as_mat4();
            r.clear = crate::theme::clear_color();
            r.eye = self.camera.eye().as_vec3();
        }
        // overlays: gizmo draws itself; dimension labels, brush, measure
        let painter = ui.painter_at(rect);
        if self.tool == Tool::Select && !self.selection.is_empty() {
            let b = self.selection_bounds();
            if !b.is_empty() {
                let s = b.size();
                let lbl = |p: DVec3, t: String| {
                    if let Some(q) = self.camera.project(rect, p) {
                        let g = painter.layout_no_wrap(t, egui::FontId::proportional(13.0), Color32::WHITE);
                        let r = Rect::from_center_size(q, g.size() + Vec2::new(8.0, 4.0));
                        painter.rect_filled(r, 3.0, Color32::from_rgba_unmultiplied(40, 90, 190, 225));
                        painter.galley(r.min + Vec2::new(4.0, 2.0), g, Color32::WHITE);
                    }
                };
                lbl(DVec3::new(b.center().x, b.min.y, b.min.z), format!("{:.2}", s.x));
                lbl(DVec3::new(b.max.x, b.center().y, b.min.z), format!("{:.2}", s.y));
                lbl(DVec3::new(b.max.x, b.min.y, b.center().z), format!("{:.2}", s.z));
                if b.min.z.abs() > 0.005 {
                    lbl(DVec3::new(b.min.x, b.min.y, b.min.z), format!("↕ {:.2} above bed", b.min.z));
                }
            }
        }
        // numbered rings on the problem being shown
        if self.fixw.marker_issue.is_some() && self.fixw.marker_issue == self.selected_issue && !self.fixw.markers.is_empty() {
            let t = ui.ctx().input(|i| i.time);
            let pulse = (t * 3.0).sin() as f32;
            let pink = Color32::from_rgb(255, 40, 150);
            for (k, m) in self.fixw.markers.iter().enumerate() {
                if let Some(q) = self.camera.project(rect, *m) {
                    let r = 20.0 + pulse * 4.0;
                    painter.circle_stroke(q, r, Stroke::new(3.0, pink));
                    painter.circle_stroke(q, r + 2.5, Stroke::new(1.5, Color32::WHITE));
                    let tag = q + Vec2::new(r * 0.75, -r * 0.75);
                    painter.circle_filled(tag, 10.0, pink);
                    painter.text(tag, egui::Align2::CENTER_CENTER, format!("{}", k + 1), egui::FontId::proportional(12.0), Color32::WHITE);
                }
            }
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(40));
        }
        if matches!(self.tool, Tool::Paint) {
            if let (Some(h), Some(p)) = (&self.hover, pointer) {
                // approximate brush radius in pixels
                let a = self.camera.project(rect, h.point);
                let v = self.camera.view().inverse().transform_vector3(DVec3::X);
                let b2 = self.camera.project(rect, h.point + v * self.brush_mm);
                if let (Some(a), Some(b2)) = (a, b2) {
                    let col = if self.erase { Color32::BLACK } else { c32(self.doc.filaments[self.paint_slot as usize].color) };
                    painter.circle_stroke(a, a.distance(b2).max(2.0), Stroke::new(2.0, col));
                    painter.circle_stroke(a, a.distance(b2).max(2.0) + 1.5, Stroke::new(1.0, Color32::WHITE));
                }
                let _ = p;
            }
        }
        if let Some((id, a, at)) = self.split_preview {
            if self.doc.find(id).is_some() {
                let b = self.world_bounds(id);
                let (lo, hi) = (b.min - DVec3::splat(3.0), b.max + DVec3::splat(3.0));
                let (u, v) = match a {
                    0 => (1, 2),
                    1 => (0, 2),
                    _ => (0, 1),
                };
                let mut cs = vec![];
                for (pu, pv) in [(lo[u], lo[v]), (hi[u], lo[v]), (hi[u], hi[v]), (lo[u], hi[v])] {
                    let mut p = DVec3::ZERO;
                    p[a] = at;
                    p[u] = pu;
                    p[v] = pv;
                    cs.push(p);
                }
                let pts: Vec<Pos2> = cs.iter().filter_map(|c| self.camera.project(rect, *c)).collect();
                if pts.len() == 4 {
                    painter.add(egui::Shape::convex_polygon(pts.clone(), Color32::from_rgba_unmultiplied(255, 150, 40, 50), Stroke::new(2.0, Color32::from_rgb(255, 150, 40))));
                }
            }
        }
        if let Some(id) = self.big.preview {
            if self.doc.find(id).is_some() && self.big.plan.as_ref().map(|p| p.0 == id).unwrap_or(false) {
                let b = self.world_bounds(id);
                let plan = self.big.plan.as_ref().unwrap().1.clone();
                let (lo, hi) = (b.min - DVec3::splat(3.0), b.max + DVec3::splat(3.0));
                for a in 0..3 {
                    let (u, v) = match a {
                        0 => (1, 2),
                        1 => (0, 2),
                        _ => (0, 1),
                    };
                    for &at in &plan.cuts[a] {
                        let mut cs = vec![];
                        for (pu, pv) in [(lo[u], lo[v]), (hi[u], lo[v]), (hi[u], hi[v]), (lo[u], hi[v])] {
                            let mut p = DVec3::ZERO;
                            p[a] = at;
                            p[u] = pu;
                            p[v] = pv;
                            cs.push(p);
                        }
                        let pts: Vec<Pos2> = cs.iter().filter_map(|c| self.camera.project(rect, *c)).collect();
                        if pts.len() == 4 {
                            painter.add(egui::Shape::convex_polygon(pts, Color32::from_rgba_unmultiplied(255, 150, 40, 40), Stroke::new(1.5, Color32::from_rgb(255, 150, 40))));
                        }
                    }
                }
            }
        }
        if self.tool == Tool::SurfaceText {
            if let Some((_, wf)) = self.hover.as_ref().and_then(|h| self.stext_frame(h)) {
                let cs = self.stext.corners(&wf);
                let pts: Vec<Pos2> = cs.iter().filter_map(|c| self.camera.project(rect, *c)).collect();
                if pts.len() == 4 {
                    let col = self.doc.filaments.get(self.stext.color as usize).map(|f| f.color).unwrap_or([255, 255, 255]);
                    painter.add(egui::Shape::convex_polygon(pts.clone(), Color32::from_rgba_unmultiplied(col[0], col[1], col[2], 70), Stroke::new(2.0, crate::theme::accent())));
                    let c = Pos2::new(pts.iter().map(|p| p.x).sum::<f32>() / 4.0, pts.iter().map(|p| p.y).sum::<f32>() / 4.0);
                    painter.text(c, egui::Align2::CENTER_CENTER, &self.stext.text, egui::FontId::proportional(((pts[0].distance(pts[3])) * 0.8).clamp(8.0, 60.0)), Color32::WHITE);
                }
            }
        }
        if self.tool == Tool::Decal {
            if let Some((_, _, wf)) = self.hover.as_ref().and_then(|h| self.decal_frame(h)) {
                if let Some(d) = &self.decal {
                    let cs = d.corners(&wf);
                    let pts: Vec<Pos2> = cs.iter().filter_map(|c| self.camera.project(rect, *c)).collect();
                    if pts.len() == 4 {
                        if let Some(t) = &self.decal_tex {
                            let mut mesh = egui::Mesh::with_texture(t.id());
                            let tint = Color32::from_white_alpha(190);
                            for (p, uv) in pts.iter().zip([(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)]) {
                                mesh.vertices.push(egui::epaint::Vertex { pos: *p, uv: Pos2::new(uv.0, uv.1), color: tint });
                            }
                            mesh.indices.extend_from_slice(&[0, 1, 2, 0, 2, 3]);
                            painter.add(egui::Shape::mesh(mesh));
                        }
                        let mut ring = pts.clone();
                        ring.push(pts[0]);
                        painter.add(egui::Shape::line(ring, Stroke::new(2.0, crate::theme::accent())));
                    }
                }
            }
        }
        for (i, m) in self.measure.iter().enumerate() {
            if let Some(q) = self.camera.project(rect, *m) {
                painter.circle_filled(q, 5.0, Color32::from_rgb(230, 60, 20));
                if i == 1 {
                    if let Some(q0) = self.camera.project(rect, self.measure[0]) {
                        painter.line_segment([q0, q], Stroke::new(2.0, Color32::from_rgb(230, 60, 20)));
                        let d = (self.measure[1] - self.measure[0]).length();
                        painter.text(q0.lerp(q, 0.5) + Vec2::new(0.0, -14.0), egui::Align2::CENTER_CENTER, format!("{d:.2} mm"), egui::FontId::proportional(15.0), Color32::from_rgb(160, 30, 10));
                    }
                }
            }
        }
        if self.tool == Tool::Select {
            let hp = ui.input(|i| i.pointer.hover_pos());
            for h in self.resize_handles(rect) {
                let hot = hp.map(|p| p.distance(h.2) < 10.0).unwrap_or(false) || self.resize.as_ref().map(|r| r.axis == h.0 && r.sign == h.1).unwrap_or(false);
                let r = Rect::from_center_size(h.2, Vec2::splat(if hot { 12.0 } else { 9.0 }));
                painter.rect_filled(r, 2.0, if hot { crate::theme::accent() } else { Color32::WHITE });
                painter.rect_stroke(r, 2.0, Stroke::new(1.5, crate::theme::accent()), egui::StrokeKind::Middle);
            }
            if let Some(rd) = &self.resize {
                if let (Some(o), Some(p)) = (self.doc.find(rd.id), ui.input(|i| i.pointer.hover_pos())) {
                    painter.text(p + Vec2::new(14.0, -14.0), egui::Align2::LEFT_BOTTOM, format!("{} {:.2} mm", ["W", "D", "H"][rd.axis], o.size[rd.axis]), egui::FontId::proportional(15.0), crate::theme::accent());
                }
            }
        }
        if let (Tool::PushPull, Some(pp)) = (self.tool, &self.pp) {
            if let Some(q) = self.camera.project(rect, pp.origin + pp.n * pp.dist) {
                let q0 = self.camera.project(rect, pp.origin).unwrap_or(q);
                painter.line_segment([q0, q], Stroke::new(2.0, Color32::from_rgb(230, 40, 160)));
                painter.text(q + Vec2::new(12.0, -12.0), egui::Align2::LEFT_BOTTOM, format!("{:+.2} mm", pp.dist), egui::FontId::proportional(15.0), Color32::from_rgb(160, 20, 110));
            }
        }
        for (a, b) in &self.guides {
            if let (Some(pa), Some(pb)) = (self.camera.project(rect, *a), self.camera.project(rect, *b)) {
                painter.line_segment([pa, pb], Stroke::new(1.5, Color32::from_rgb(230, 40, 160)));
            }
        }
        if let Some((_, p, _)) = self.snap_from {
            if let Some(q) = self.camera.project(rect, p) {
                painter.circle_filled(q, 6.0, Color32::from_rgb(230, 40, 160));
                painter.circle_stroke(q, 8.0, Stroke::new(1.5, Color32::WHITE));
            }
        }
        // drop new shapes dragged in from the Shapes panel, with a faint preview on the way
        let hovering = resp.dnd_hover_payload::<usize>().map(|i| GhostSrc::Shape(*i)).or_else(|| resp.dnd_hover_payload::<MyPartDrag>().map(|i| GhostSrc::MyPart(i.0)));
        let had_ghost = self.ghost.is_some();
        // while something is being dragged egui doesn't report hovering, so use the raw pointer
        let drag_ptr = ui.ctx().pointer_latest_pos().filter(|p| rect.contains(*p));
        self.update_ghost(hovering, rect, drag_ptr);
        if had_ghost || self.ghost.is_some() {
            // the 3D view only redraws on input; keep it fresh while the preview moves
            ui.ctx().request_repaint();
        }
        if let Some(idx) = resp.dnd_release_payload::<usize>() {
            self.update_ghost(None, rect, None);
            if let Some(p) = pointer.or(drag_ptr) {
                self.add_shape_at(*idx, rect, p);
                self.note_recent(format!("lib:{}", LIBRARY[*idx].name));
            }
        }
        if let Some(idx) = resp.dnd_release_payload::<MyPartDrag>() {
            self.update_ghost(None, rect, None);
            if let Some(p) = pointer.or(drag_ptr) {
                if let Some(n) = self.my_parts.as_ref().and_then(|v| v.get(idx.0)).map(|(p, _)| p.name.clone()) {
                    self.note_recent(format!("my:{n}"));
                }
                self.add_my_part_at(idx.0, rect, p);
            }
        }
        // view cube-ish buttons
        self.plate_tabs(ui, rect);
        let mut go_home = false;
        let views = [("Home", -60.0, 32.0), ("Top", -90.0, 89.99), ("Front", -90.0, 0.0), ("Right", 0.0, 0.0), ("Back", 90.0, 0.0), ("Left", 180.0, 0.0)];
        let labels: Vec<(&str, &str)> = views.iter().map(|v| (v.0, if v.0 == "Home" { "Angled view of everything (F fits to the selection)" } else { "Look straight at this side" })).collect();
        if let Some(i) = crate::ribbon::view_pill(ui, rect.right_top() + Vec2::new(-10.0, 8.0), &labels) {
            self.camera.yaw = views[i].1;
            self.camera.pitch = views[i].2;
            go_home = i == 0;
        }
        if go_home && !self.doc.objects.is_empty() {
            self.fit_view(false);
        }
        self.draw_tool_overlays(&painter, rect);
        if self.show_overhangs && !self.doc.objects.is_empty() {
            let (n, on_part) = self.support_cols.as_ref().map(|(_, _, c)| (c.len(), c.iter().filter(|c| c.on_part).count())).unwrap_or((0, 0));
            let msg = if n == 0 {
                "No supports needed".to_string()
            } else if on_part == 0 {
                format!("Supports needed — about {n} support points, all standing on the plate")
            } else {
                format!("Supports needed — about {n} support points; {on_part} stand on the part (red) and may leave marks")
            };
            let pos = rect.center_bottom() + Vec2::new(0.0, -18.0);
            let galley = painter.layout_no_wrap(msg.clone(), egui::FontId::proportional(13.0), egui::Color32::WHITE);
            let bg = Rect::from_center_size(pos, galley.size() + Vec2::new(20.0, 10.0));
            painter.rect_filled(bg, 8.0, egui::Color32::from_black_alpha(170));
            let fg = if n == 0 { crate::theme::export_green() } else { egui::Color32::from_rgb(0xFF, 0xB0, 0x70) };
            painter.text(pos, egui::Align2::CENTER_CENTER, msg, egui::FontId::proportional(13.0), fg);
        }
        if self.doc.objects.is_empty() && self.ghost.is_none() {
            painter.text(rect.center(), egui::Align2::CENTER_CENTER, "Click or drag a shape from the left to begin", egui::FontId::proportional(20.0), crate::theme::hint());
        }
    }

    /// World position of the centre of an object's local box face (axis, ±1).
    fn face_world(&self, o: &Object, axis: usize, sign: f64) -> DVec3 {
        let mut p = DVec3::new(0.0, 0.0, o.size.z * 0.5);
        p[axis] += sign * o.size[axis] * 0.5;
        o.transform().transform_point3(p)
    }

    /// Side handles of the single selected object: (axis, sign, screen pos, world pos, world dir).
    fn resize_handles(&self, rect: Rect) -> Vec<(usize, f64, Pos2, DVec3, DVec3)> {
        if self.selection.len() != 1 || self.gizmo_kind == GizmoKind::Rotate {
            return vec![];
        }
        let Some(o) = self.doc.find(self.selection[0]) else { return vec![] };
        if o.locked {
            return vec![];
        }
        let mut out = vec![];
        for (axis, sign) in [(0, 1.0), (0, -1.0), (1, 1.0), (1, -1.0), (2, 1.0)] {
            let w = self.face_world(o, axis, sign);
            let mut step = DVec3::new(0.0, 0.0, o.size.z * 0.5);
            step[axis] += sign * (o.size[axis] * 0.5 + 1.0);
            let dir = (o.transform().transform_point3(step) - w).normalize_or_zero();
            if let Some(sp) = self.camera.project(rect, w) {
                out.push((axis, sign, sp, w, dir));
            }
        }
        out
    }

    fn apply_pushpull(&mut self, dist: f64) {
        let Some(pp) = self.pp.clone() else { return };
        let Some(e) = self.entries.iter().find(|e| e.id == pp.id) else { return };
        let Some(o) = self.doc.find(pp.id).cloned() else { return };
        let mesh = e.mesh.clone();
        let color = {
            let mut c = std::collections::HashMap::new();
            for &t in &pp.region {
                *c.entry(mesh.colors[t as usize]).or_insert(0usize) += 1;
            }
            c.into_iter().max_by_key(|x| x.1).map(|x| x.0).unwrap_or(o.color)
        };
        let eps = 0.01;
        let r = if dist > 0.0 {
            let prism = mesh.region_prism(&pp.region, pp.n, -eps, dist, color);
            crate::csg::combine(&[mesh, prism], &[])
        } else {
            let prism = mesh.region_prism(&pp.region, pp.n, dist, eps, color);
            crate::csg::combine(&[mesh], &[prism])
        };
        if !r.warnings.is_empty() || r.mesh.tris.is_empty() {
            self.status = format!("Push/Pull couldn't be applied: {}", r.warnings.join("; "));
            return;
        }
        let (nm, size, off) = normalize_mesh(r.mesh);
        if let Some(slot) = self.doc.find_mut(pp.id) {
            slot.kind = Kind::Mesh(Arc::new(nm));
            slot.size = size;
            slot.pos = off;
            slot.rot = DVec3::ZERO;
            slot.mirror = [false; 3];
            slot.paint = None;
        }
        self.pp = None;
        self.status = format!("{} the face by {:.2} mm.", if dist > 0.0 { "Extruded" } else { "Pushed in" }, dist.abs());
        self.touch();
    }

    fn begin_move(&mut self, hit: DVec3) -> Drag {
        self.refresh_world();
        let ids: Vec<u64> = self.selection.clone();
        let start: Vec<(u64, DVec3)> = self.selected().iter().map(|o| (o.id, o.pos)).collect();
        let sb = self.selection_bounds();
        let others: Vec<Aabb> = self.entries.iter().filter(|e| !ids.contains(&e.id)).map(|e| e.mesh.bounds()).collect();
        // sample the selection's underside so it can rest on other parts' tops
        let mut samples = Vec::new();
        let n = 7;
        for i in 0..n {
            for j in 0..n {
                let x = sb.min.x + (sb.max.x - sb.min.x) * (i as f64 + 0.5) / n as f64;
                let y = sb.min.y + (sb.max.y - sb.min.y) * (j as f64 + 0.5) / n as f64;
                if let Some(z) = self.underside(x, y, &ids) {
                    samples.push((x, y, z - sb.min.z));
                }
            }
        }
        for c in [sb.min, DVec3::new(sb.max.x, sb.min.y, 0.0), DVec3::new(sb.min.x, sb.max.y, 0.0), sb.max] {
            let (x, y) = (c.x * 0.98 + sb.center().x * 0.02, c.y * 0.98 + sb.center().y * 0.02);
            if let Some(z) = self.underside(x, y, &ids) {
                samples.push((x, y, z - sb.min.z));
            }
        }
        // "riding" only if it currently rests on the plate or on another part
        let mut floor: f64 = 0.0;
        for (x, y, off) in &samples {
            floor = floor.max(self.surface_below(*x, *y, &ids) - off);
        }
        let riding = (sb.min.z - floor).abs() < 0.05 || sb.min.z.abs() < 0.05;
        Drag::Move { plane_z: hit.z, start_hit: hit, start, sb, others, riding, samples }
    }

    /// Closest hit of a ray against solid objects not in `exclude`.
    fn pick_excluding(&mut self, o: DVec3, d: DVec3, exclude: &[u64]) -> Option<DVec3> {
        let mut best: Option<(f64, f64)> = None;
        for e in self.entries.iter_mut() {
            if e.hole || exclude.contains(&e.id) {
                continue;
            }
            let bvh = e.bvh.get_or_insert_with(|| Arc::new(Bvh::build(&e.mesh))).clone();
            if let Some((t, tri)) = bvh.raycast(&e.mesh, o, d, None) {
                if best.map_or(true, |b| t < b.0) {
                    best = Some((t, e.mesh.tri_normal_area(tri as usize).0.z));
                }
            }
        }
        // only follow upward-facing surfaces (tops); over a side wall keep the current height
        best.filter(|b| b.1 > 0.5).map(|b| o + d * b.0)
    }

    /// Height of the highest upward-facing surface under (x, y), ignoring `exclude`. 0 = plate.
    fn surface_below(&mut self, x: f64, y: f64, exclude: &[u64]) -> f64 {
        let o = DVec3::new(x, y, 1.0e5);
        let d = DVec3::NEG_Z;
        let mut best: f64 = 0.0;
        for e in self.entries.iter_mut() {
            if e.hole || exclude.contains(&e.id) {
                continue;
            }
            let b = e.mesh.bounds();
            if x < b.min.x || x > b.max.x || y < b.min.y || y > b.max.y {
                continue;
            }
            let bvh = e.bvh.get_or_insert_with(|| Arc::new(Bvh::build(&e.mesh))).clone();
            if let Some((t, _)) = bvh.raycast(&e.mesh, o, d, None) {
                best = best.max(o.z - t);
            }
        }
        best
    }

    /// Lowest point of the selection directly above/below (x, y).
    fn underside(&mut self, x: f64, y: f64, ids: &[u64]) -> Option<f64> {
        let o = DVec3::new(x, y, -1.0e5);
        let mut best: Option<f64> = None;
        for e in self.entries.iter_mut() {
            if !ids.contains(&e.id) || e.hole {
                continue;
            }
            let bvh = e.bvh.get_or_insert_with(|| Arc::new(Bvh::build(&e.mesh))).clone();
            if let Some((t, _)) = bvh.raycast(&e.mesh, o, DVec3::Z, None) {
                let z = o.z + t;
                best = Some(best.map_or(z, |b: f64| b.min(z)));
            }
        }
        best
    }

    /// Snap the moving selection's edges/centres to nearby objects' edges/centres.
    /// Snap the object's absolute position (not the distance moved) to the grid.
    fn grid_snap_abs(&self, start_pos: DVec3, dd: &mut DVec3, axes: [bool; 3]) {
        if self.snap <= 0.0 {
            return;
        }
        for a in 0..3 {
            if axes[a] {
                let target = ((start_pos[a] + dd[a]) / self.snap).round() * self.snap;
                dd[a] = target - start_pos[a];
            }
        }
    }

    fn snap_to_neighbours(&mut self, sb: &Aabb, others: &[Aabb], dd: &mut DVec3, axes: [bool; 2]) {
        // ~12 screen pixels, but never less than a grid step so the grid can't jump past it
        let c = sb.center() + *dd;
        let right = self.camera.view().inverse().transform_vector3(DVec3::X);
        let rect = self.last_view_rect;
        let px_per_mm = match (self.camera.project(rect, c), self.camera.project(rect, c + right)) {
            (Some(a), Some(b)) => (a.distance(b) as f64).max(1e-3),
            _ => 1.0,
        };
        let thr = (12.0 / px_per_mm).max(self.snap * 0.75).clamp(0.3, 20.0);
        for axis in 0..2 {
            if !axes[axis] {
                continue;
            }
            let moved_min = sb.min[axis] + dd[axis];
            let moved_max = sb.max[axis] + dd[axis];
            let mine = [moved_min, (moved_min + moved_max) * 0.5, moved_max];
            let mut best: Option<(f64, f64, &Aabb)> = None; // (correction, target value, other)
            for ob in others {
                // only consider neighbours that are reasonably close on the other axis
                let oa = 1 - axis;
                let gap = (ob.min[oa] - (sb.max[oa] + dd[oa])).max((sb.min[oa] + dd[oa]) - ob.max[oa]).max(0.0);
                if gap > 60.0 {
                    continue;
                }
                for t in [ob.min[axis], (ob.min[axis] + ob.max[axis]) * 0.5, ob.max[axis]] {
                    for m in mine {
                        let c = t - m;
                        if c.abs() < thr && best.map_or(true, |b| c.abs() < b.0.abs()) {
                            best = Some((c, t, ob));
                        }
                    }
                }
            }
            if let Some((c, t, ob)) = best {
                dd[axis] += c;
                let oa = 1 - axis;
                let lo = ob.min[oa].min(sb.min[oa] + dd[oa]) - 5.0;
                let hi = ob.max[oa].max(sb.max[oa] + dd[oa]) + 5.0;
                let z = 0.05;
                let (a, b) = if axis == 0 {
                    (DVec3::new(t, lo, z), DVec3::new(t, hi, z))
                } else {
                    (DVec3::new(lo, t, z), DVec3::new(hi, t, z))
                };
                self.guides.push((a, b));
            }
        }
    }

    fn snap_face_click(&mut self, h: &Hit) {
        let e = &self.entries[h.entry];
        let (id, (n, _)) = (e.id, e.mesh.tri_normal_area(h.tri as usize));
        match self.snap_from {
            None => {
                if self.doc.find(id).map(|o| o.locked).unwrap_or(true) {
                    self.status = "That object is locked.".into();
                    return;
                }
                self.snap_from = Some((id, h.point, n));
                self.selection = vec![id];
                self.geometry_dirty = true;
                self.status = "Now click the face to attach it to.".into();
            }
            Some((src, pa, na)) => {
                if src == id {
                    self.status = "Pick a face on a different object.".into();
                    return;
                }
                let Some(o) = self.doc.find(src).cloned() else { return };
                let q = DQuat::from_rotation_arc(na, -n);
                let local = o.transform().inverse().transform_point3(pa);
                let mut moved = o.clone();
                moved.set_rotation(q * o.rotation());
                // place so the clicked point lands on the target point
                let now = moved.transform().transform_point3(local);
                moved.pos += h.point - now;
                if let Some(slot) = self.doc.find_mut(src) {
                    *slot = moved;
                }
                self.snap_from = None;
                self.selection = vec![src, id];
                self.touch();
                self.status = "Snapped face to face. Press Group (Ctrl/Cmd+G) to join them.".into();
            }
        }
    }

    fn add_shape_at(&mut self, idx: usize, rect: Rect, p: Pos2) {
        self.add_shape(idx);
        let Some(&id) = self.selection.first() else { return };
        let size = self.doc.find(id).map(|o| o.size).unwrap_or(DVec3::ONE);
        let Some(at) = self.drop_point(rect, p, size, &[id]) else { return };
        if let Some(o) = self.doc.find_mut(id) {
            o.pos = at;
        }
        self.touch();
    }

    /// Feed the gizmo our own pointer state. (The crate's `interact` puts an input widget
    /// under the cursor every frame, which swallows every click in the viewport.)
    fn drive_gizmo(&mut self, ui: &egui::Ui, resp: &egui::Response, rect: Rect, t: transform_gizmo_egui::math::Transform) -> Option<GizmoResult> {
        let cursor = ui.input(|i| i.pointer.hover_pos()).unwrap_or_default();
        let (pressed, down) = ui.input(|i| (i.pointer.button_pressed(egui::PointerButton::Primary), i.pointer.button_down(egui::PointerButton::Primary)));
        let cfg = *self.gizmo.config();
        self.gizmo.update_config(GizmoConfig { pixels_per_point: ui.ctx().pixels_per_point(), ..cfg });
        let hovered = resp.hovered() || resp.dragged();
        let result = self.gizmo.update(
            GizmoInteraction { cursor_pos: (cursor.x, cursor.y), hovered, drag_started: pressed && hovered, dragging: down },
            &[t],
        );
        if pressed {
            // grabbed only if the press landed on a gizmo handle
            self.gizmo_grab = hovered && self.gizmo.is_focused();
        }
        if !down {
            self.gizmo_grab = false;
        }
        let dd = self.gizmo.draw();
        ui.painter_at(rect).add(egui::Mesh {
            indices: dd.indices,
            vertices: dd
                .vertices
                .into_iter()
                .zip(dd.colors)
                .map(|(pos, [r, g, b, a])| egui::epaint::Vertex {
                    pos: pos.into(),
                    uv: Pos2::default(),
                    color: egui::Rgba::from_rgba_premultiplied(r, g, b, a).into(),
                })
                .collect(),
            ..Default::default()
        });
        result.map(|r| r.0)
    }

    fn duplicate_in_place(&mut self) {
        self.copy();
        self.paste(DVec3::ZERO);
    }

    fn lay_flat(&mut self, h: &Hit) {
        let e = &self.entries[h.entry];
        let id = e.id;
        let (n, _) = e.mesh.tri_normal_area(h.tri as usize);
        let q = DQuat::from_rotation_arc(n, -DVec3::Z);
        if let Some(o) = self.doc.find_mut(id) {
            if o.locked {
                return;
            }
            let r = o.rotation();
            o.set_rotation(q * r);
        }
        self.selection = vec![id];
        self.drop_to_bed();
        self.status = "Laid flat on the chosen face.".into();
    }

    fn shortcuts(&mut self, ctx: &egui::Context) {
        if ctx.egui_wants_keyboard_input() {
            return;
        }
        if self.asm.is_some() {
            if ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Escape)) {
                self.leave_assembly();
            }
            return;
        }
        if self.tryit.is_some() {
            let (esc, space) = ctx.input_mut(|i| (i.consume_key(egui::Modifiers::NONE, Key::Escape), i.consume_key(egui::Modifiers::NONE, Key::Space)));
            if esc {
                self.leave_tryit();
            } else if space {
                if let Some(t) = self.tryit.as_mut() {
                    t.playing = !t.playing && t.motion.is_some();
                }
            }
            return;
        }
        let mut nudge = DVec3::ZERO;
        let mut print_now = false;
        let step = if self.snap > 0.0 { self.snap } else { 1.0 };
        ctx.input_mut(|i| {
            let cmd = egui::Modifiers::COMMAND;
            let cmd_shift = egui::Modifiers::COMMAND | egui::Modifiers::SHIFT;
            if i.consume_key(cmd_shift, Key::Z) || i.consume_key(cmd, Key::Y) {
                self.do_redo();
            }
            if i.consume_key(cmd, Key::Z) {
                self.do_undo();
            }
            if i.consume_key(cmd_shift, Key::G) {
                self.ungroup();
            }
            if i.consume_key(cmd, Key::G) {
                self.group();
            }
            if i.consume_key(cmd, Key::D) {
                self.duplicate();
            }
            if i.consume_key(cmd, Key::C) {
                self.copy();
            }
            if i.consume_key(cmd, Key::V) {
                self.paste(DVec3::new(10.0, 10.0, 0.0));
            }
            if i.consume_key(cmd, Key::S) {
                self.save(false);
            }
            if i.consume_key(cmd, Key::A) {
                self.selection = self.doc.objects.iter().map(|o| o.id).collect();
                self.geometry_dirty = true;
            }
            if i.consume_key(egui::Modifiers::NONE, Key::Delete) || i.consume_key(egui::Modifiers::NONE, Key::Backspace) {
                self.delete_selection();
            }
            if i.consume_key(egui::Modifiers::NONE, Key::H) {
                self.set_hole(true);
            }
            if i.consume_key(egui::Modifiers::NONE, Key::S) {
                self.set_hole(false);
            }
            if i.consume_key(egui::Modifiers::NONE, Key::D) {
                self.drop_to_bed();
            }
            if i.consume_key(egui::Modifiers::NONE, Key::F) {
                self.fit_view(true);
            }
            if i.consume_key(egui::Modifiers::COMMAND, Key::P) {
                print_now = true;
            }
            if i.consume_key(egui::Modifiers::NONE, Key::X) {
                self.xray = !self.xray;
                self.geometry_dirty = true;
            }
            if i.consume_key(egui::Modifiers::NONE, Key::P) {
                self.tool = Tool::Paint;
            }
            if i.consume_key(egui::Modifiers::NONE, Key::B) {
                self.tool = Tool::Fill;
            }
            if i.consume_key(egui::Modifiers::NONE, Key::Num1) {
                self.tool = Tool::Select;
                self.gizmo_kind = GizmoKind::Move;
            }
            if i.consume_key(egui::Modifiers::NONE, Key::Num2) {
                self.tool = Tool::Select;
                self.gizmo_kind = GizmoKind::Rotate;
            }
            if i.consume_key(egui::Modifiers::NONE, Key::Num3) {
                self.tool = Tool::Select;
                self.gizmo_kind = GizmoKind::Scale;
            }
            if self.tool == Tool::Sculpt {
                if i.key_pressed(Key::OpenBracket) {
                    self.brush.radius = (self.brush.radius / 1.2).max(1.0);
                }
                if i.key_pressed(Key::CloseBracket) {
                    self.brush.radius = (self.brush.radius * 1.2).min(40.0);
                }
            }
            if self.tool == Tool::Raise && self.raise.face.is_some() && i.consume_key(egui::Modifiers::NONE, Key::Escape) {
                self.raise_cancel();
            } else if i.consume_key(egui::Modifiers::NONE, Key::Escape) {
                if self.tool != Tool::Select {
                    self.tool = Tool::Select;
                } else {
                    self.selection.clear();
                    self.geometry_dirty = true;
                }
            }
            let big = if i.modifiers.shift { 10.0 } else { 1.0 };
            for (k, d) in [(Key::ArrowLeft, DVec3::NEG_X), (Key::ArrowRight, DVec3::X), (Key::ArrowUp, DVec3::Y), (Key::ArrowDown, DVec3::NEG_Y)] {
                if i.key_pressed(k) {
                    nudge += if i.modifiers.command { if k == Key::ArrowUp { DVec3::Z } else if k == Key::ArrowDown { DVec3::NEG_Z } else { DVec3::ZERO } } else { d } * step * big;
                }
            }
        });
        if print_now {
            self.request_print();
        }
        if nudge != DVec3::ZERO && !self.selection.is_empty() {
            for id in self.selection.clone() {
                if let Some(o) = self.doc.find_mut(id) {
                    if !o.locked {
                        o.pos += nudge;
                    }
                }
            }
            self.touch();
        }
    }

    fn windows(&mut self, ctx: &egui::Context) {
        if self.show_array {
            let mut open = true;
            egui::Window::new("Pattern / array").open(&mut open).resizable(false).show(ctx, |ui| {
                ui.radio_value(&mut self.array_circular, false, "Straight line");
                ui.radio_value(&mut self.array_circular, true, "Circle (around Z)");
                ui.add(egui::DragValue::new(&mut self.array_count).range(2..=200).prefix("Total copies: "));
                if self.array_circular {
                    ui.add(egui::DragValue::new(&mut self.array_radius_angle).range(1.0..=360.0).suffix("° total sweep"));
                    ui.label("Centre offset from selection (X, Y):");
                } else {
                    ui.label("Step between copies (X, Y, Z):");
                }
                ui.horizontal(|ui| {
                    ui.add(egui::DragValue::new(&mut self.array_offset.x).speed(0.5).suffix(" mm"));
                    ui.add(egui::DragValue::new(&mut self.array_offset.y).speed(0.5).suffix(" mm"));
                    if !self.array_circular {
                        ui.add(egui::DragValue::new(&mut self.array_offset.z).speed(0.5).suffix(" mm"));
                    }
                });
                if ui.add_enabled(!self.selection.is_empty(), egui::Button::new("Create")).clicked() {
                    self.make_array();
                }
            });
            self.show_array = open;
        }
        if self.show_help {
            let mut open = true;
            egui::Window::new("Controls").open(&mut open).show(ctx, |ui| {
                ui.label("Mouse: left-drag an object to move it on the plate · left-drag empty space or Shift+right-drag to orbit · right-drag or middle-drag to slide the view · scroll/pinch zooms towards the pointer · double-click a part (or press F) to zoom in on it · Shift+drag on empty space to box-select · Alt+drag to drag out a copy.");
                ui.label("Keys (Ctrl on Windows, Cmd on Mac): Z undo · Shift+Z / Y redo · C/V copy/paste · D duplicate · G group · Shift+G ungroup · A select all · S save.");
                ui.label("Plain keys: H make hole · S make solid · D drop to bed · F fit view · P paint · B fill · 1/2/3 move/rotate/scale gizmo · arrows nudge (Shift ×10, Ctrl/Cmd+↑↓ raise/lower) · Delete removes · Esc back to select.");
                ui.label("Side handles: drag a white square on a selected part to stretch just that side. Push/Pull tool: click a flat face and drag it out or in.");
                ui.label("Dragged parts ride on top of other parts and snap to their edges and centres (pink guides). Snap faces tool: click a face to move, then the face to attach to. Drag shapes from the panel onto the plate or a part. Hold Shift while dragging for free movement with no snapping.");
            });
            self.show_help = open;
        }
        if self.recover_offer {
            egui::Window::new("Recover unsaved design?").collapsible(false).resizable(false).anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0]).show(ctx, |ui| {
                ui.label("RoboForge closed last time without saving. An automatic backup of that design was kept.");
                ui.horizontal(|ui| {
                    if ui.button(RichText::new("Recover it").strong()).clicked() {
                        if let Some(p) = crate::settings::autosave_path() {
                            if let Ok(d) = io::load_project(&p) {
                                self.doc = d;
                                self.committed = self.doc.clone();
                                self.edits = 1;
                                self.saved_edits = 0;
                                self.geometry_dirty = true;
                                self.status = "Recovered your unsaved design — remember to Save it.".into();
                            }
                        }
                        self.recover_offer = false;
                    }
                    if ui.button("Discard").clicked() {
                        self.clear_autosave();
                        self.recover_offer = false;
                    }
                });
            });
        }
        if let Some(lines) = self.printable_report.clone() {
            let mut open = true;
            egui::Window::new("Make it printable").open(&mut open).resizable(false).show(ctx, |ui| {
                for l in &lines {
                    ui.label(l);
                }
            });
            if !open {
                self.printable_report = None;
            }
        }
        if let Some(action) = self.confirm_discard.clone() {
            let what = match action {
                PendingAction::Close => "closing",
                PendingAction::New | PendingAction::Template(_) => "starting a new design",
                PendingAction::Open | PendingAction::OpenPath(_) => "opening another project",
                PendingAction::Restart => "restarting into the new version",
            };
            egui::Window::new("Unsaved changes").collapsible(false).resizable(false).anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0]).show(ctx, |ui| {
                ui.label(RichText::new("Your design has changes that haven't been saved.").strong());
                ui.label(format!("Save before {what}? Exported 3MF/STL files don't count as saving the project."));
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    if ui.button(RichText::new("Save").strong()).clicked() {
                        self.confirm_discard = None;
                        if self.save(false) {
                            self.run_pending(action.clone(), ctx);
                        }
                    }
                    if ui.button("Don't save").clicked() {
                        self.confirm_discard = None;
                        self.saved_edits = self.edits;
                        self.run_pending(action.clone(), ctx);
                    }
                    if ui.button("Cancel").clicked() {
                        self.confirm_discard = None;
                    }
                });
            });
        }
        if let Some((k, p)) = self.export_confirm.clone() {
            egui::Window::new("Problems found").collapsible(false).resizable(false).anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0]).show(ctx, |ui| {
                let n = self.report.as_ref().map(|r| r.issues.iter().filter(|i| i.severity == Severity::Error).count()).unwrap_or(0);
                ui.label(format!("The check found {n} error(s) that will probably cause a failed or incorrect print. They're listed in the Print check panel."));
                ui.horizontal(|ui| {
                    if ui.button("Fix them first").clicked() {
                        self.export_confirm = None;
                    }
                    if ui.button("Export anyway").clicked() {
                        self.export_confirm = None;
                        self.do_export(k, p.clone());
                    }
                });
            });
        }
    }
}

trait KindDebug {
    fn kind_debug(&self) -> String;
}
impl KindDebug for Object {
    fn kind_debug(&self) -> String {
        match &self.kind {
            Kind::Shape(s) => format!("{s:?}"),
            Kind::Mesh(m) => format!("mesh{}", m.tris.len()),
            Kind::Group { keep_colors, children } => format!("group{}{}", keep_colors, children.len()),
        }
    }
}

fn box_lines(b: &mut Batch, bb: Aabb, col: [f32; 4]) {
    let (mn, mx) = (bb.min.as_vec3(), bb.max.as_vec3());
    let c = |x: bool, y: bool, z: bool| Vec3::new(if x { mx.x } else { mn.x }, if y { mx.y } else { mn.y }, if z { mx.z } else { mn.z });
    for &(a, bq) in &[
        ((false, false, false), (true, false, false)),
        ((true, false, false), (true, true, false)),
        ((true, true, false), (false, true, false)),
        ((false, true, false), (false, false, false)),
        ((false, false, true), (true, false, true)),
        ((true, false, true), (true, true, true)),
        ((true, true, true), (false, true, true)),
        ((false, true, true), (false, false, true)),
        ((false, false, false), (false, false, true)),
        ((true, false, false), (true, false, true)),
        ((true, true, false), (true, true, true)),
        ((false, true, false), (false, true, true)),
    ] {
        b.line(c(a.0, a.1, a.2), c(bq.0, bq.1, bq.2), col);
    }
}

fn shape_params(ui: &mut egui::Ui, s: &mut Shape) {
    let sides = |ui: &mut egui::Ui, v: &mut u32, lo: u32, hi: u32, lbl: &str| {
        ui.add(egui::Slider::new(v, lo..=hi).text(lbl));
    };
    match s {
        Shape::Box { radius, steps } => {
            ui.add(egui::Slider::new(radius, 0.0..=50.0).text("corner radius (mm)"));
            if *radius > 0.0 {
                sides(ui, steps, 1, 16, "smoothness");
            }
        }
        Shape::Cylinder { sides: n, bevel } => {
            sides(ui, n, 3, 256, "sides");
            ui.add(egui::Slider::new(bevel, 0.0..=20.0).text("bevel (mm)"));
        }
        Shape::Sphere { steps } | Shape::HalfSphere { steps } => sides(ui, steps, 4, 128, "steps"),
        Shape::Cone { sides: n, top } => {
            sides(ui, n, 3, 256, "sides");
            ui.add(egui::Slider::new(top, 0.0..=1.0).text("top size"));
        }
        Shape::Pyramid { sides: n } | Shape::Polygon { sides: n } => sides(ui, n, 3, 64, "sides"),
        Shape::RoundRoof { sides: n } | Shape::Paraboloid { sides: n } => sides(ui, n, 4, 256, "sides"),
        Shape::Torus { sides: n, tube } => {
            sides(ui, n, 3, 256, "sides");
            ui.add(egui::Slider::new(tube, 0.02..=0.25).text("tube thickness"));
        }
        Shape::Tube { sides: n, wall } => {
            sides(ui, n, 3, 256, "sides");
            ui.add(egui::Slider::new(wall, 0.4..=50.0).text("wall (mm)"));
        }
        Shape::Star { points, inner } => {
            sides(ui, points, 3, 64, "points");
            ui.add(egui::Slider::new(inner, 0.05..=0.95).text("inner radius"));
        }
        Shape::Text { text, font, spacing } => {
            ui.add(egui::TextEdit::multiline(text).desired_rows(2).desired_width(220.0));
            ui.horizontal(|ui| {
                ui.selectable_value(font, FontChoice::Sans, "Sans");
                ui.selectable_value(font, FontChoice::Mono, "Mono");
            });
            ui.add(egui::Slider::new(spacing, -0.2..=1.0).text("letter spacing"));
        }
        Shape::Roof | Shape::Wedge | Shape::Heart => {}
        Shape::Container { wall, floor, radius } => {
            ui.add(egui::Slider::new(wall, 0.8..=10.0).text("wall (mm)"));
            ui.add(egui::Slider::new(floor, 0.6..=10.0).text("floor (mm)"));
            ui.add(egui::Slider::new(radius, 0.0..=20.0).text("corner radius (mm)"));
            ui.label(RichText::new("Size is the outside of the box. Pair it with a Lid of the same W and D.").small().weak());
        }
        Shape::Lid { wall, lip, clearance, radius } => {
            ui.add(egui::Slider::new(wall, 0.8..=10.0).text("box wall (mm)"));
            ui.add(egui::Slider::new(lip, 0.0..=15.0).text("lip depth (mm)"));
            ui.add(egui::Slider::new(clearance, 0.0..=1.0).text("fit clearance (mm)"));
            ui.add(egui::Slider::new(radius, 0.0..=20.0).text("corner radius (mm)"));
            ui.label(RichText::new("Prints face-down; flip it onto the box. 0.2–0.3 mm clearance = snug fit.").small().weak());
        }
        Shape::Bracket { thickness, hole } => {
            ui.add(egui::Slider::new(thickness, 1.0..=10.0).text("thickness (mm)"));
            ui.add(egui::Slider::new(hole, 0.0..=10.0).text("screw hole (mm)"));
        }
        Shape::Gear { teeth, bore } => {
            sides(ui, teeth, 6, 120, "teeth");
            ui.add(egui::Slider::new(bore, 0.0..=40.0).text("bore (mm)"));
            ui.label(RichText::new("Gears mesh when they share the same tooth size: keep diameter / (teeth + 2) equal.").small().weak());
        }
        Shape::Knob { grips, bore } => {
            sides(ui, grips, 3, 40, "grips");
            ui.add(egui::Slider::new(bore, 0.0..=20.0).text("D-shaft hole (mm)"));
        }
        Shape::CableClip { cable } => {
            ui.add(egui::Slider::new(cable, 1.0..=30.0).text("cable diameter (mm)"));
        }
        Shape::Bolt { diameter, length } => {
            ui.add(egui::Slider::new(diameter, 3.0..=20.0).text("M size (mm)"));
            ui.add(egui::Slider::new(length, 4.0..=120.0).text("thread length (mm)"));
            ui.label(RichText::new(format!("Coarse pitch {:.2} mm. Prints head-down.", crate::parts::coarse_pitch(*diameter))).small().weak());
        }
        Shape::Nut { diameter, clearance } => {
            ui.add(egui::Slider::new(diameter, 3.0..=20.0).text("M size (mm)"));
            ui.add(egui::Slider::new(clearance, 0.0..=0.8).text("thread clearance (mm)"));
            ui.label(RichText::new("Matches a printed Bolt of the same size. 0.2–0.3 mm clearance for PLA.").small().weak());
        }
        Shape::Hinge { knuckles, clearance } => {
            sides(ui, knuckles, 3, 15, "knuckles");
            ui.add(egui::Slider::new(clearance, 0.15..=1.0).text("gap (mm)"));
            ui.label(RichText::new("Prints already assembled — print flat, then snap it loose.").small().weak());
        }
        Shape::SnapHook { arm, catch } => {
            ui.add(egui::Slider::new(arm, 0.6..=4.0).text("arm thickness (mm)"));
            ui.add(egui::Slider::new(catch, 0.3..=4.0).text("catch depth (mm)"));
        }
        Shape::Washer { hole } | Shape::Standoff { hole } => {
            ui.add(egui::Slider::new(hole, 0.5..=60.0).text("hole (mm)"));
        }
        Shape::Pulley { bore, groove } => {
            ui.add(egui::Slider::new(bore, 1.0..=40.0).text("bore (mm)"));
            ui.add(egui::Slider::new(groove, 0.5..=15.0).text("groove depth (mm)"));
        }
        Shape::Wheel { bore, spokes } => {
            ui.add(egui::Slider::new(bore, 1.0..=40.0).text("bore (mm)"));
            sides(ui, spokes, 3, 16, "spokes");
        }
        Shape::Spring { coils, wire } => {
            ui.add(egui::Slider::new(coils, 1.0..=30.0).text("coils"));
            ui.add(egui::Slider::new(wire, 0.8..=8.0).text("wire thickness (mm)"));
            ui.label(RichText::new("Print standing up. PETG or TPU springs back best.").small().weak());
        }
        Shape::Rack { module } => {
            ui.add(egui::Slider::new(module, 0.5..=5.0).text("tooth size (module)"));
            ui.label(RichText::new("Meshes with a Gear whose diameter / (teeth + 2) equals this number.").small().weak());
        }
        Shape::Dovetail { clearance } => {
            ui.add(egui::Slider::new(clearance, 0.05..=1.0).text("fit clearance (mm)"));
            ui.label(RichText::new("Two pieces that slide together.").small().weak());
        }
        Shape::LivingHinge { film, gap } => {
            ui.add(egui::Slider::new(film, 0.3..=1.5).text("hinge film (mm)"));
            ui.add(egui::Slider::new(gap, 1.0..=20.0).text("gap (mm)"));
            ui.label(RichText::new("Flexes best in PETG or PP.").small().weak());
        }
        Shape::WallHook { hole } | Shape::CornerBrace { hole } | Shape::Handle { hole } => {
            ui.add(egui::Slider::new(hole, 0.0..=10.0).text("screw hole (mm)"));
        }
        Shape::PipeClamp { pipe } => {
            ui.add(egui::Slider::new(pipe, 3.0..=80.0).text("pipe diameter (mm)"));
        }
        Shape::CableComb { slots, cable } => {
            sides(ui, slots, 1, 30, "slots");
            ui.add(egui::Slider::new(cable, 1.0..=20.0).text("cable diameter (mm)"));
        }
        Shape::Grommet { hole } => {
            ui.add(egui::Slider::new(hole, 5.0..=120.0).text("hole (mm)"));
        }
        Shape::PhoneStand { angle } => {
            ui.add(egui::Slider::new(angle, 45.0..=85.0).text("lean angle (°)"));
        }
        Shape::DividedBin { cols, rows, wall } => {
            sides(ui, cols, 1, 12, "columns");
            sides(ui, rows, 1, 12, "rows");
            ui.add(egui::Slider::new(wall, 0.8..=5.0).text("wall (mm)"));
        }
        Shape::Planter { wall, hole } => {
            ui.add(egui::Slider::new(wall, 1.0..=6.0).text("wall (mm)"));
            ui.add(egui::Slider::new(hole, 0.0..=30.0).text("drain hole (mm)"));
        }
        Shape::Funnel { spout } => {
            ui.add(egui::Slider::new(spout, 3.0..=40.0).text("spout (mm)"));
        }
        Shape::KeyTag { hole } => {
            ui.add(egui::Slider::new(hole, 1.0..=10.0).text("ring hole (mm)"));
            ui.label(RichText::new("Add Text on top and Group for a name tag.").small().weak());
        }
        Shape::Jar { wall } => {
            ui.add(egui::Slider::new(wall, 1.2..=4.0).text("wall (mm)"));
            ui.label(RichText::new("Pair with a Jar cap that is 5 mm wider than the jar.").small().weak());
        }
        Shape::JarCap { clearance } => {
            ui.add(egui::Slider::new(clearance, 0.1..=1.0).text("thread clearance (mm)"));
        }
        Shape::PegHook | Shape::KeyholePlate | Shape::Saucer => {}
        Shape::GridBin { gx, gy, hu, div_x, div_y, magnets, lip } => {
            ui.label(RichText::new("Size is set in Gridfinity units: 42 mm squares, 7 mm height steps.").small().weak());
            sides(ui, gx, 1, 7, "wide (units)");
            sides(ui, gy, 1, 7, "deep (units)");
            sides(ui, hu, 2, 20, "tall (×7 mm)");
            sides(ui, div_x, 1, 12, "compartments across");
            sides(ui, div_y, 1, 12, "compartments front-to-back");
            ui.checkbox(magnets, "Magnet holes (6×2 mm)");
            ui.checkbox(lip, "Stacking lip");
        }
        Shape::GridPlate { gx, gy } => {
            ui.label(RichText::new("Bins snap into the pockets. Glue or screw it into a drawer.").small().weak());
            sides(ui, gx, 1, 7, "wide (units)");
            sides(ui, gy, 1, 7, "deep (units)");
        }
        Shape::Keychain { text, font, letter_h, border, thick, raise, ring, text_color } => {
            ui.add(egui::TextEdit::singleline(text).hint_text("Name"));
            ui.horizontal(|ui| {
                ui.radio_value(font, FontChoice::Sans, "Sans");
                ui.radio_value(font, FontChoice::Mono, "Mono");
            });
            ui.horizontal(|ui| {
                ui.label("Ring");
                ui.radio_value(ring, 1, "Left");
                ui.radio_value(ring, 2, "Top");
                ui.radio_value(ring, 0, "None");
            });
            ui.horizontal_wrapped(|ui| {
                ui.label("Letter colour");
                for c in 0..8u32 {
                    let (r, resp) = ui.allocate_exact_size(Vec2::splat(16.0), Sense::click());
                    ui.painter().rect_filled(r, 3.0, c32(crate::scene::default_filaments().get(c as usize).map(|f| f.color).unwrap_or([128, 128, 128])));
                    if *text_color == c {
                        ui.painter().rect_stroke(r, 3.0, Stroke::new(2.0, crate::theme::accent()), egui::StrokeKind::Outside);
                    }
                    if resp.clicked() {
                        *text_color = c;
                    }
                }
            });
            ui.add(egui::Slider::new(letter_h, 6.0..=40.0).text("letter height (mm)"));
            ui.add(egui::Slider::new(border, 1.5..=8.0).text("border (mm)"));
            ui.add(egui::Slider::new(thick, 2.0..=6.0).text("tag thickness (mm)"));
            ui.add(egui::Slider::new(raise, 0.6..=3.0).text("letters raised (mm)"));
            ui.label(RichText::new("The tag colour is the part's colour above. Bambu Studio swaps filament once, where the letters start.").small().weak());
        }
        Shape::CookieCutter { pts, wall, height, flange, .. } => {
            ui.label(RichText::new(format!("Outline: {} points. Size it with W and D below — the walls stay the same thickness.", pts.len())).small().weak());
            ui.add(egui::Slider::new(wall, 0.8..=2.0).text("cutting wall (mm)"));
            ui.add(egui::Slider::new(height, 8.0..=30.0).text("height (mm)"));
            ui.add(egui::Slider::new(flange, 0.0..=6.0).text("grip rim (mm)"));
            ui.label(RichText::new("Print in PLA or PETG and hand wash. Use it on cold dough.").small().weak());
        }
        Shape::QrCode { wifi, text, ssid, password, open, raise, nfc, dark } => {
            ui.horizontal(|ui| {
                ui.radio_value(wifi, true, "Wi-Fi login");
                ui.radio_value(wifi, false, "Link or text");
            });
            if *wifi {
                ui.horizontal(|ui| {
                    ui.label("Network");
                    ui.text_edit_singleline(ssid);
                });
                ui.checkbox(open, "Open network (no password)");
                if !*open {
                    ui.horizontal(|ui| {
                        ui.label("Password");
                        ui.add(egui::TextEdit::singleline(password).password(true));
                    });
                }
                ui.label(RichText::new("Guests point their phone camera at it to join. The password is printed into the code, so anyone who scans it can read it.").small().weak());
            } else {
                ui.add(egui::TextEdit::multiline(text).desired_rows(2).hint_text("https://… or any text"));
            }
            ui.horizontal_wrapped(|ui| {
                ui.label("Code colour");
                for c in 0..8u32 {
                    let (r, resp) = ui.allocate_exact_size(Vec2::splat(16.0), Sense::click());
                    ui.painter().rect_filled(r, 3.0, c32(crate::scene::default_filaments().get(c as usize).map(|f| f.color).unwrap_or([128, 128, 128])));
                    if *dark == c {
                        ui.painter().rect_stroke(r, 3.0, Stroke::new(2.0, crate::theme::accent()), egui::StrokeKind::Outside);
                    }
                    if resp.clicked() {
                        *dark = c;
                    }
                }
            });
            ui.add(egui::Slider::new(raise, 0.4..=3.0).text("raised (mm)"));
            ui.checkbox(nfc, "Pocket underneath for a 25 mm NFC sticker");
            let payload = if *wifi { crate::parts::wifi_payload(ssid, password, *open) } else { text.clone() };
            let cells = crate::parts::qr_modules(&payload);
            if cells > 0 {
                ui.label(RichText::new(format!("{cells}×{cells} squares — make the plaque at least {} mm wide so each square is 1 mm or more.", cells)).small().weak());
            }
        }
        Shape::Enclosure { board, custom_w, custom_d, extra_h, vents, wall_mount, gap } => {
            let boards = crate::parts::BOARDS;
            egui::ComboBox::from_id_salt("enc_board").selected_text(boards[(*board as usize).min(boards.len() - 1)].name).show_ui(ui, |ui| {
                for (i, b) in boards.iter().enumerate() {
                    ui.selectable_value(board, i as u32, b.name);
                }
            });
            let b = &boards[(*board as usize).min(boards.len() - 1)];
            if b.name == "Custom board" {
                ui.add(egui::Slider::new(custom_w, 10.0..=250.0).text("board width (mm)"));
                ui.add(egui::Slider::new(custom_d, 10.0..=250.0).text("board depth (mm)"));
                ui.label(RichText::new("Screw posts go 3.5 mm in from each corner. Cut extra openings with Hole shapes.").small().weak());
            } else {
                let sides = ["front", "right", "back", "left"];
                let list: Vec<String> = b.ports.iter().map(|p| sides[p.0 as usize].to_string()).collect();
                ui.label(RichText::new(format!("{} openings ({}), {} screw posts. Check them against your board before printing — clones can differ.", b.ports.len(), list.join(", "), b.holes.len())).small().weak());
            }
            ui.add(egui::Slider::new(extra_h, 0.0..=60.0).text("extra height (mm)")).on_hover_text("Room for a HAT, fan or wires");
            ui.checkbox(vents, "Vent slots in the lid");
            ui.checkbox(wall_mount, "Wall-mount tabs");
            ui.add(egui::Slider::new(gap, 0.05..=0.8).text("lid fit gap (mm)"));
        }
        Shape::FlexiJoint { width, gap, swing, kind } => {
            let kinds = crate::parts::JOINT_KINDS;
            let k = (*kind as usize).min(kinds.len() - 1);
            egui::ComboBox::from_id_salt("joint_kind").selected_text(kinds[k].0).show_ui(ui, |ui| {
                for (i, (n, _)) in kinds.iter().enumerate() {
                    ui.selectable_value(kind, i as u32, *n);
                }
            });
            ui.label(RichText::new(kinds[k].1).small().weak());
            if *kind == 4 {
                ui.label(RichText::new("Push the ball into the socket after printing. The size sets the ball.").small().weak());
            } else {
                ui.label(RichText::new("Put one body piece on each end block (keep them clear of the joint itself), select them all and Group. Chain more joints for a longer body.").small().weak());
            }
            ui.add(egui::Slider::new(width, 6.0..=30.0).text("size (mm)"));
            if *kind != 4 {
                let max = if *kind == 3 { 30.0 } else { 40.0 };
                ui.add(egui::Slider::new(swing, 10.0..=max).text("swing each way (°)"));
                ui.add(egui::Slider::new(gap, 0.15..=0.6).text("gap (mm)"));
            }
        }
        Shape::FlexiChain { segments, width, gap, snake } => {
            ui.label(RichText::new("Prints in one piece and comes off the plate already moving. Flex it gently the first time.").small().weak());
            ui.checkbox(snake, "Snake (head and tail)");
            sides(ui, segments, 2, 60, "segments");
            ui.add(egui::Slider::new(width, 6.0..=40.0).text("width (mm)"));
            ui.add(egui::Slider::new(gap, 0.15..=0.8).text("joint gap (mm)"));
        }
        Shape::Spinner { rings, gap } => {
            ui.label(RichText::new("Rings locked together by a V ridge — print flat, then spin. W sets the diameter, H the height.").small().weak());
            sides(ui, rings, 2, 8, "rings");
            ui.add(egui::Slider::new(gap, 0.15..=0.8).text("gap (mm)"));
        }
        Shape::GearPair { teeth1, teeth2, module, gap } => {
            ui.label(RichText::new("Base with two posts set exactly the right distance apart, plus the two gears. Push the gears onto the posts.").small().weak());
            sides(ui, teeth1, 8, 80, "teeth (gear 1)");
            sides(ui, teeth2, 8, 80, "teeth (gear 2)");
            ui.add(egui::Slider::new(module, 0.8..=4.0).text("tooth size (module)"));
            ui.add(egui::Slider::new(gap, 0.1..=0.8).text("post gap (mm)"));
            ui.label(RichText::new(format!("Ratio {}:{} = {:.2}", teeth1, teeth2, *teeth2 as f64 / *teeth1 as f64)).small());
        }
        Shape::Silhouette { pts, style, thick, color2 } => {
            ui.label(RichText::new(format!("Traced from a photo · {} points", pts.len())).small().weak());
            ui.horizontal(|ui| {
                ui.radio_value(style, 0, "Cut-out");
                ui.radio_value(style, 1, "Keychain");
                ui.radio_value(style, 2, "Standee");
            });
            ui.add(egui::Slider::new(thick, 1.5..=10.0).text("thickness (mm)"));
            if *style == 1 {
                ui.horizontal_wrapped(|ui| {
                    ui.label("Shape colour");
                    for c in 0..8u32 {
                        let (r, resp) = ui.allocate_exact_size(Vec2::splat(16.0), Sense::click());
                        ui.painter().rect_filled(r, 3.0, c32(crate::scene::default_filaments().get(c as usize).map(|f| f.color).unwrap_or([128, 128, 128])));
                        if *color2 == c {
                            ui.painter().rect_stroke(r, 3.0, Stroke::new(2.0, crate::theme::accent()), egui::StrokeKind::Outside);
                        }
                        if resp.clicked() {
                            *color2 = c;
                        }
                    }
                });
            }
            ui.label(RichText::new("Resize it with W and D. Works best with a photo of one thing on a plain background.").small().weak());
        }
        Shape::Extra { key, p, text } => {
            if let Some(e) = crate::extras::info(key) {
                let mut v = crate::extras::values(key, p);
                ui.label(RichText::new(e.help).small().weak());
                if e.text.is_some() {
                    ui.add(egui::TextEdit::singleline(text).hint_text("Text (leave empty for none)"));
                }
                for (i, prm) in e.params.iter().enumerate() {
                    match prm.kind {
                        crate::extras::Kind::Num => {
                            ui.add(egui::Slider::new(&mut v[i], prm.min..=prm.max).text(prm.label));
                        }
                        crate::extras::Kind::Int => {
                            ui.add(egui::Slider::new(&mut v[i], prm.min..=prm.max).step_by(1.0).text(prm.label));
                        }
                        crate::extras::Kind::Choice(opts) => {
                            ui.horizontal_wrapped(|ui| {
                                ui.label(prm.label);
                                for (k, o) in opts.iter().enumerate() {
                                    if ui.selectable_label(v[i] as usize == k, *o).clicked() {
                                        v[i] = k as f64;
                                    }
                                }
                            });
                        }
                        crate::extras::Kind::Colour => {
                            ui.horizontal_wrapped(|ui| {
                                ui.label(prm.label);
                                for c in 0..8u32 {
                                    let (r, resp) = ui.allocate_exact_size(Vec2::splat(16.0), Sense::click());
                                    ui.painter().rect_filled(r, 3.0, c32(crate::scene::default_filaments().get(c as usize).map(|f| f.color).unwrap_or([128, 128, 128])));
                                    if v[i] as u32 == c {
                                        ui.painter().rect_stroke(r, 3.0, Stroke::new(2.0, crate::theme::accent()), egui::StrokeKind::Outside);
                                    }
                                    if resp.clicked() {
                                        v[i] = c as f64;
                                    }
                                }
                            });
                        }
                    }
                }
                if *p != v {
                    *p = v;
                }
            }
        }
        Shape::Model { key } => {
            if let Some((_, _, _, credit)) = crate::parts::MODELS.iter().find(|m| m.0 == key) {
                ui.label(RichText::new("A ready-made model. Resize it, colour it, or reshape it with Sculpt and Raise/Sink.").small().weak());
                ui.label(RichText::new(*credit).small().weak());
            }
        }
        Shape::Head => {
            ui.label(RichText::new("A realistic head with a flat base under the jaw. Resize it, then use the Sculpt tool (Mirror on) to change the face, or Raise/Sink for details.").small().weak());
            ui.label(RichText::new("Head scan by Lee Perry-Smith (Infinite-Realities), CC BY 3.0.").small().weak());
        }
        Shape::FitTest => {
            ui.label(RichText::new("1. Print this (any PLA). 2. Push the peg into each hole. 3. Click the number of the TIGHTEST hole the peg still slides into by hand:").small());
            ui.horizontal_wrapped(|ui| {
                let cur = crate::settings::fit_gap();
                for (i, g) in crate::parts::FIT_GAPS.iter().enumerate() {
                    let on = cur.map(|c| (c - g).abs() < 0.01).unwrap_or(false);
                    if ui.selectable_label(on, format!(" {} ", i + 1)).on_hover_text(format!("{g:.1} mm gap")).clicked() {
                        crate::settings::set_fit_gap(*g);
                    }
                }
            });
            match crate::settings::fit_gap() {
                Some(g) => ui.label(RichText::new(format!("Saved: {g:.1} mm. New lids, caps, nuts, hinges and dovetails use it automatically.")).small().color(Color32::from_rgb(110, 200, 130))),
                None => ui.label(RichText::new("Not set yet — parts use RoboForge's defaults (0.2 mm).").small().weak()),
            };
        }
        Shape::Sketch { spin, height, sides: n, wall, floor, .. } => {
            if *spin {
                sides(ui, n, 8, 256, "smoothness");
                let mut hollow = *wall > 0.0;
                if ui.checkbox(&mut hollow, "Hollow (open top)").changed() {
                    *wall = if hollow { 2.0 } else { 0.0 };
                    *floor = if hollow { 2.0 } else { 0.0 };
                }
                if hollow {
                    ui.add(egui::Slider::new(wall, 0.4..=10.0).text("wall (mm)"));
                    ui.add(egui::Slider::new(floor, 0.4..=20.0).text("floor (mm)"));
                }
            } else {
                ui.add(egui::Slider::new(height, 0.2..=300.0).text("height (mm)"));
            }
        }
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        if let Some(p) = std::env::var_os("ROBOFORGE_OPEN_AT_START").filter(|_| !self.opened_at_start) {
            self.opened_at_start = true;
            self.import_path(std::path::Path::new(&p));
        }
        // files dropped onto the window
        let dropped: Vec<PathBuf> = ctx.input(|i| i.raw.dropped_files.iter().map(|f| f.path().to_path_buf()).filter(|p| !p.as_os_str().is_empty()).collect());
        for p in dropped {
            if p.extension().map(|e| e.eq_ignore_ascii_case("pforge")).unwrap_or(false) {
                self.guarded(PendingAction::OpenPath(p), &ctx);
            } else {
                self.import_path(&p);
            }
        }
        // auto-save every minute while there are unsaved changes
        if self.unsaved() && self.last_autosave.elapsed().as_secs() >= std::env::var("ROBOFORGE_AUTOSAVE_SECS").ok().and_then(|v| v.parse().ok()).unwrap_or(60) {
            if let Some(p) = crate::settings::autosave_path() {
                let _ = io::save_project(&p, &self.doc);
            }
            self.last_autosave = std::time::Instant::now();
        }
        if self.unsaved() {
            ctx.request_repaint_after(std::time::Duration::from_secs(std::env::var("ROBOFORGE_AUTOSAVE_SECS").ok().and_then(|v| v.parse().ok()).unwrap_or(60) + 1));
        }
        if ctx.input(|i| i.viewport().close_requested()) && (self.allow_close || !self.unsaved()) {
            self.clear_autosave();
        }
        if ctx.input(|i| i.viewport().close_requested()) && !self.allow_close && self.unsaved() {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.confirm_discard = Some(PendingAction::Close);
        }
        if let Some(r) = PENDING_IMPORT.lock().ok().and_then(|mut g| g.take()) {
            self.add_imported(r);
            self.fit_view(true);
        }
        self.poll_check();
        self.poll_tryit(&ctx);
        self.poll_update(&ctx);
        self.poll_big();
        self.poll_big_load();
        if self.big_load.is_some() {
            ctx.request_repaint_after(std::time::Duration::from_millis(200));
        }
        if self.big.job.is_some() {
            ctx.request_repaint_after(std::time::Duration::from_millis(150));
        }
        if self.check_rx.is_some() {
            ctx.request_repaint_after(std::time::Duration::from_millis(100));
        }
        self.shortcuts(&ctx);
        egui::Panel::top("menu").show(ui, |ui| self.menu_bar(ui));
        egui::Panel::top("tools").show(ui, |ui| {
            // the tools work on the plates, not on the assembly map
            let on = self.asm.is_none();
            ui.add_enabled_ui(on, |ui| self.tool_bar(ui));
        });
        if self.upd.banner() {
            egui::Panel::top("update").frame(egui::Frame::default().fill(crate::theme::accent_soft()).inner_margin(egui::Margin::symmetric(8, 5))).show(ui, |ui| self.update_bar(ui, &ctx));
        }
        egui::Panel::bottom("status").show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(&self.status);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(RichText::new(format!("RoboForge v{} · {} · {}", env!("CARGO_PKG_VERSION"), self.doc.printer.name, if self.unsaved() { "unsaved changes".to_string() } else { self.file.as_ref().map(|f| f.display().to_string()).unwrap_or("not saved yet".into()) })).weak());
                });
            });
        });
        egui::Panel::left("left").resizable(true).default_size(240.0).show(ui, |ui| {
            // nothing is added or changed while parts are being tried
            let on = self.tryit.is_none();
            ui.add_enabled_ui(on, |ui| self.left_panel(ui));
        });
        egui::Panel::right("right").resizable(true).default_size(300.0).show(ui, |ui| self.right_panel(ui));
        egui::CentralPanel::default().frame(egui::Frame::NONE).show(ui, |ui| self.viewport(ui));
        self.windows(&ctx);
        self.update_window(&ctx);
        self.guide_window(&ctx);
        self.guide_tip(&ctx);
        self.fix_window(&ctx);
        self.asm_window(&ctx);
        self.asm_pdf_step(&ctx);
        self.picture_windows(&ctx);
        // drop-target hint
        if ctx.input(|i| !i.raw.hovered_files.is_empty()) {
            let r = ctx.content_rect();
            let p = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::new("drop")));
            p.rect_filled(r, 0.0, Color32::from_black_alpha(140));
            p.text(r.center(), egui::Align2::CENTER_CENTER, "Drop to open / import", egui::FontId::proportional(28.0), Color32::WHITE);
        }
        self.commit_if_idle(&ctx);
        let title = format!(
            "{}{} — RoboForge v{}",
            if self.unsaved() { "● " } else { "" },
            self.file.as_ref().and_then(|f| f.file_stem()).map(|s| s.to_string_lossy().to_string()).unwrap_or("Untitled".into()),
            env!("CARGO_PKG_VERSION")
        );
        if title != self.last_title {
            ctx.send_viewport_cmd(egui::ViewportCommand::Title(title.clone()));
            self.last_title = title;
        }
        self.screenshot_step(&ctx);
    }
}

impl App {
    fn screenshot_step(&mut self, ctx: &egui::Context) {
        let Some((path, frame)) = self.screenshot.clone() else { return };
        let shot = ctx.input(|i| {
            i.raw.events.iter().find_map(|e| if let egui::Event::Screenshot { image, .. } = e { Some(image.clone()) } else { None })
        });
        if let Some(img) = shot {
            let f = std::fs::File::create(&path).unwrap();
            let mut enc = png::Encoder::new(std::io::BufWriter::new(f), img.size[0] as u32, img.size[1] as u32);
            enc.set_color(png::ColorType::Rgba);
            enc.set_depth(png::BitDepth::Eight);
            let mut w = enc.write_header().unwrap();
            let data: Vec<u8> = img.pixels.iter().flat_map(|p| p.to_array()).collect();
            w.write_image_data(&data).unwrap();
            drop(w);
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            self.screenshot = None;
            return;
        }
        if frame == 1 {
            if let Ok(p) = std::env::var("ROBOFORGE_SHOT_OPEN") {
                self.import_path(std::path::Path::new(&p));
            }
        }
        if frame == 2 {
            self.fit_view(false);
            if let Ok(v) = std::env::var("ROBOFORGE_SHOT_VIEW") {
                let p: Vec<f64> = v.split(',').filter_map(|x| x.parse().ok()).collect();
                if p.len() >= 2 {
                    self.camera.yaw = p[0];
                    self.camera.pitch = p[1];
                }
                if p.len() >= 3 {
                    self.camera.dist *= p[2];
                }
            }
        }
        if frame == 6 {
            if std::env::var("ROBOFORGE_SHOT_SELECT").is_ok() {
                self.selection = self.doc.objects.first().map(|o| vec![o.id]).unwrap_or_default();
                self.geometry_dirty = true;
            }
            if let Ok(t) = std::env::var("ROBOFORGE_SHOT_TOOL") {
                self.tool = match t.as_str() { "paint" => Tool::Paint, "fill" => Tool::Fill, _ => Tool::Select };
            }
            if std::env::var("ROBOFORGE_SHOT_CHECK").is_ok() {
                let r = check::run(&self.build_check_input());
                self.selected_issue = r.issues.iter().position(|i| !i.tris.is_empty());
                if let Some(id) = self.selected_issue.and_then(|i| r.issues[i].object) {
                    self.selection = vec![id];
                }
                self.report = Some(r);
                self.geometry_dirty = true;
            }
        }
        if frame == 6 {
            // ROBOFORGE_SHOT_AI="a request": open the AI helper, send it, and wait for the answer
            if let Ok(v) = std::env::var("ROBOFORGE_SHOT_AI") {
                if !self.ai.open {
                    self.ai.open = true;
                    self.ai.show_settings = false;
                    self.ai.input = v;
                    self.ai_send(ctx);
                }
                self.ai_poll(ctx);
                if self.ai.rx.is_some() || self.ai.try_rx.is_some() {
                    ctx.request_repaint();
                    return;
                }
            }
        }
        if frame == 7 {
            if let Ok(v) = std::env::var("ROBOFORGE_SHOT_TRYIT") {
                if self.tryit.is_none() {
                    self.enter_tryit();
                }
                if self.tryit.as_ref().is_some_and(|t| t.rx.is_some()) {
                    // still working it out: wait here
                    ctx.request_repaint();
                    return;
                }
                // "play": press Play on the first moving part and let it run a while, to
                // check it keeps going by itself (the status bar then says how far it got)
                if v == "play" {
                    static PASSES: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
                    let n = PASSES.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    if let Some(t) = self.tryit.as_mut() {
                        if n == 0 {
                            t.motion = Some(0);
                            t.close = None;
                            t.q = 0.0;
                            t.playing = true;
                        }
                        if n < 40 {
                            self.status = format!("played {n} frames: now at {:.1}, still playing: {}", t.q, t.playing);
                            self.geometry_dirty = true;
                            ctx.request_repaint();
                            return;
                        }
                    }
                    self.screenshot = Some((path, frame + 1));
                    return;
                }
                // "<part number>,<how far along, 0 to 1>" picks a moving part and stops it there
                let p: Vec<f64> = v.split(',').filter_map(|x| x.parse().ok()).collect();
                if let Some(t) = self.tryit.as_mut() {
                    t.playing = false;
                    if let (Some(r), true) = (t.report.clone(), p.len() >= 2) {
                        if let Some(m) = r.motions.get(p[0] as usize) {
                            t.motion = Some(p[0] as usize);
                            t.close = None;
                            t.q = if m.full { 360.0 * p[1] } else { m.lo + (m.hi - m.lo) * p[1] };
                        }
                    }
                }
                self.geometry_dirty = true;
            }
        }
        if frame == 10 {
            ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::default()));
        }
        self.screenshot = Some((path, frame + 1));
        ctx.request_repaint();
    }
}

// ------------------------------------------------------------------ try it

/// Entry ids for pieces in the Try it view (well clear of real object ids).
const TRY_ID: u64 = 1 << 40;

/// Try it: the design taken apart into its pieces, with the moving ones ready to move.
struct TryView {
    progress: Arc<crate::tryit::Progress>,
    rx: Option<mpsc::Receiver<crate::tryit::Report>>,
    report: Option<Arc<crate::tryit::Report>>,
    /// the moving part being tried, and how far along its travel it is (degrees or mm)
    motion: Option<usize>,
    q: f64,
    playing: bool,
    dir: f64,
    /// the problem being shown
    close: Option<usize>,
    /// the part is being dragged with the mouse
    grab: bool,
    /// only the selected parts were looked at
    only_selected: bool,
    edits: u64,
    /// the view and selection to go back to
    saved: Camera,
    saved_sel: Vec<u64>,
}

impl App {
    fn enter_tryit(&mut self) {
        if self.tryit.is_none() && self.asm.is_none() {
            self.start_tryit(vec![]);
        }
    }

    fn start_tryit(&mut self, only: Vec<u64>) {
        let input = crate::tryit::Input::from_doc(&self.doc, &mut self.cache, &only);
        if input.objects.is_empty() {
            self.status = "Nothing to try yet: add a part first.".into();
            return;
        }
        let progress = Arc::new(crate::tryit::Progress::default());
        let (tx, rx) = mpsc::channel();
        let p = progress.clone();
        std::thread::spawn(move || {
            let _ = tx.send(crate::tryit::run(input, &p));
        });
        let (saved, saved_sel) = match self.tryit.take() {
            Some(t) => (t.saved, t.saved_sel),
            None => (self.camera.clone(), std::mem::take(&mut self.selection)),
        };
        self.preview = None;
        self.leave_fix();
        self.set_tool(Tool::Select);
        self.tryit = Some(TryView { progress, rx: Some(rx), report: None, motion: None, q: 0.0, playing: false, dir: 1.0, close: None, grab: false, only_selected: !only.is_empty(), edits: self.edits, saved, saved_sel });
        self.geometry_dirty = true;
        self.status = "Try it: working out how your parts move…".into();
    }

    fn leave_tryit(&mut self) {
        if let Some(t) = self.tryit.take() {
            t.progress.cancel.store(true, std::sync::atomic::Ordering::Relaxed);
            self.camera = t.saved;
            self.selection = t.saved_sel.into_iter().filter(|id| self.doc.find(*id).is_some()).collect();
            self.status = "Back to designing.".into();
        }
        self.geometry_dirty = true;
    }

    /// Pick up the result when it's ready, and keep a playing part moving.
    fn poll_tryit(&mut self, ctx: &egui::Context) {
        let Some(t) = self.tryit.as_mut() else { return };
        if t.edits != self.edits {
            self.leave_tryit();
            return;
        }
        if let Some(rx) = &t.rx {
            match rx.try_recv() {
                Ok(r) => {
                    t.rx = None;
                    if r.skipped.is_some() && !t.only_selected && !t.saved_sel.is_empty() {
                        // too much on the plate: try just what was selected
                        let only = t.saved_sel.clone();
                        self.start_tryit(only);
                        return;
                    }
                    let b = r.pieces.iter().fold(Aabb::empty(), |b, p| b.union(&p.bounds));
                    t.close = if r.close.is_empty() { None } else { Some(0) };
                    t.motion = if r.close.is_empty() && !r.motions.is_empty() { Some(0) } else { None };
                    t.playing = t.motion.is_some();
                    t.q = 0.0;
                    let status = match (r.close.len(), r.motions.len()) {
                        (0, 0) => "Try it: no moving parts found.".to_string(),
                        (0, m) => format!("Try it: {m} moving part{} found. Drag one to move it.", if m == 1 { "" } else { "s" }),
                        (c, _) => format!("Try it: {c} thing{} to fix before printing.", if c == 1 { "" } else { "s" }),
                    };
                    t.report = Some(Arc::new(r));
                    if !b.is_empty() {
                        self.camera.target = b.center();
                        self.camera.dist = (b.size().length() * 1.8).max(30.0);
                    }
                    self.status = status;
                    self.geometry_dirty = true;
                }
                Err(mpsc::TryRecvError::Empty) => ctx.request_repaint_after(std::time::Duration::from_millis(100)),
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.leave_tryit();
                    self.status = "Try it couldn't finish on this design.".into();
                    return;
                }
            }
        }
        let Some(t) = self.tryit.as_mut() else { return };
        let Some(m) = t.report.as_ref().zip(t.motion).and_then(|(r, m)| r.motions.get(m)) else { return };
        if t.playing && !t.grab {
            let dt = ctx.input(|i| i.stable_dt).min(0.05) as f64;
            let turn = m.joint.is_turn();
            let speed = if turn { 90.0 } else { ((m.hi - m.lo) / 2.5).max(8.0) };
            if m.full {
                t.q = (t.q + speed * dt).rem_euclid(360.0);
            } else {
                t.q += t.dir * speed * dt;
                if t.q >= m.hi {
                    t.q = m.hi;
                    t.dir = -1.0;
                } else if t.q <= m.lo {
                    t.q = m.lo;
                    t.dir = 1.0;
                }
            }
            self.geometry_dirty = true;
            ctx.request_repaint();
        }
    }

    /// The pieces where they are at this point in the motion.
    fn tryit_entries(&mut self) {
        let Some((r, frame_of, q)) = self.tryit.as_ref().and_then(|t| t.report.clone().map(|r| (r, t.motion, t.q))) else { return };
        let frame = frame_of.and_then(|m| r.motions.get(m)).and_then(|m| m.frame(q));
        let mut old: HashMap<u64, Entry> = self.entries.drain(..).map(|e| (e.id, e)).collect();
        for (i, p) in r.pieces.iter().enumerate() {
            let pose = frame.and_then(|f| f.poses.iter().find(|x| x.0 == i)).map(|x| x.1);
            let id = TRY_ID + i as u64;
            let mut h = std::collections::hash_map::DefaultHasher::new();
            use std::hash::{Hash, Hasher};
            i.hash(&mut h);
            for v in pose.unwrap_or(DMat4::IDENTITY).to_cols_array() {
                v.to_bits().hash(&mut h);
            }
            let key = h.finish();
            match old.remove(&id) {
                Some(e) if e.key == key => self.entries.push(e),
                _ => {
                    let mesh = match pose {
                        Some(m) => p.mesh.transformed(&m),
                        None => p.mesh.clone(),
                    };
                    self.entries.push(Entry { id, key, hole: false, mesh, bvh: None });
                }
            }
        }
    }

    /// Show a moving part (and set it going), or nothing.
    fn tryit_show_motion(&mut self, m: Option<usize>) {
        if let Some(t) = self.tryit.as_mut() {
            t.motion = m;
            t.close = None;
            t.q = 0.0;
            t.dir = 1.0;
            t.playing = m.is_some();
        }
        self.geometry_dirty = true;
    }

    /// Show a problem: the two pieces at rest, the tight spot coloured in, the view on it.
    fn tryit_show_close(&mut self, c: usize) {
        let Some(t) = self.tryit.as_mut() else { return };
        let Some(r) = t.report.clone() else { return };
        let Some(cl) = r.close.get(c) else { return };
        t.close = Some(c);
        t.motion = None;
        t.playing = false;
        t.q = 0.0;
        let mut b = Aabb::empty();
        for (i, tris) in [(cl.a, &cl.tris_a), (cl.b, &cl.tris_b)] {
            for &k in tris {
                if (k as usize) < r.pieces[i].mesh.tris.len() {
                    for p in r.pieces[i].mesh.tri_points(k as usize) {
                        b.grow(p);
                    }
                }
            }
        }
        if !b.is_empty() {
            self.camera.target = b.center();
            self.camera.dist = (b.size().length() * 3.0).max(40.0);
        }
        self.geometry_dirty = true;
    }

    /// A piece was clicked: show the way it moves, or the problem it's part of.
    fn tryit_click(&mut self, piece: usize) {
        let Some(r) = self.tryit.as_ref().and_then(|t| t.report.clone()) else { return };
        let now = self.tryit.as_ref().and_then(|t| t.motion);
        // clicking the same part again steps through its other ways of moving
        let mine: Vec<usize> = (0..r.motions.len()).filter(|&k| r.motions[k].piece == piece).collect();
        let pick = match now.and_then(|n| mine.iter().position(|&k| k == n)) {
            Some(at) if mine.len() > 1 => Some(mine[(at + 1) % mine.len()]),
            Some(at) => Some(mine[at]),
            None => mine
                .first()
                .copied()
                .or_else(|| r.motions.iter().position(|m| m.carried.contains(&piece)))
                .or_else(|| r.motions.iter().position(|m| m.driven.contains(&piece)))
                .or_else(|| r.motions.iter().position(|m| m.partner == Some(piece))),
        };
        match pick {
            Some(k) => {
                self.status = r.motion_title(&r.motions[k]);
                self.tryit_show_motion(Some(k));
            }
            None => match r.close.iter().position(|c| c.a == piece || c.b == piece) {
                Some(c) => self.tryit_show_close(c),
                None => {
                    self.status = format!("{} doesn't move.", r.pieces[piece].name);
                    self.tryit_show_motion(None);
                }
            },
        }
    }

    fn tryit_viewport(&mut self, ui: &mut egui::Ui) {
        let rect = ui.available_rect_before_wrap();
        let resp = ui.allocate_rect(rect, Sense::click_and_drag());
        self.last_view_rect = rect;
        let aspect = (rect.width() / rect.height().max(1.0)) as f64;
        let renderer = self.renderer.clone();
        ui.painter().add(egui::PaintCallback {
            rect,
            callback: Arc::new(eframe::egui_glow::CallbackFn::new(move |_info, painter| unsafe {
                renderer.lock().unwrap().paint(painter.gl());
            })),
        });
        self.refresh_world();
        let ready = self.tryit.as_ref().is_some_and(|t| t.report.is_some());
        // grab a moving part and drag it along its travel
        if ready && resp.drag_started_by(egui::PointerButton::Primary) && !ui.input(|i| i.modifiers.shift) {
            let hit = resp.interact_pointer_pos().and_then(|p| self.pick(rect, p)).map(|h| self.entries[h.entry].id);
            if let (Some(id), Some(t)) = (hit.filter(|id| *id >= TRY_ID), self.tryit.as_mut()) {
                let piece = (id - TRY_ID) as usize;
                let r = t.report.clone().unwrap();
                let held = |m: &crate::tryit::Motion| m.piece == piece || m.carried.contains(&piece) || m.driven.contains(&piece);
                let k = t.motion.filter(|&k| r.motions.get(k).is_some_and(held)).or_else(|| r.motions.iter().position(held));
                if let Some(k) = k {
                    if t.motion != Some(k) {
                        t.q = 0.0;
                    }
                    t.motion = Some(k);
                    t.close = None;
                    t.grab = true;
                    t.playing = false;
                    self.geometry_dirty = true;
                }
            }
        }
        if !resp.dragged() {
            if let Some(t) = self.tryit.as_mut() {
                t.grab = false;
            }
        }
        let delta = resp.drag_delta();
        let grabbed = self.tryit.as_ref().is_some_and(|t| t.grab);
        if grabbed {
            if let Some(t) = self.tryit.as_mut() {
                if let Some(m) = t.report.as_ref().zip(t.motion).and_then(|(r, k)| r.motions.get(k)) {
                    let d = (delta.x - delta.y) as f64;
                    if m.full {
                        t.q = (t.q + d * 0.6).rem_euclid(360.0);
                    } else {
                        t.q = (t.q + d * (m.hi - m.lo) / 320.0).clamp(m.lo, m.hi);
                    }
                    if d != 0.0 {
                        self.geometry_dirty = true;
                    }
                }
            }
        } else if resp.dragged_by(egui::PointerButton::Primary) && !ui.input(|i| i.modifiers.shift) {
            self.camera.yaw -= delta.x as f64 * 0.35;
            self.camera.pitch = (self.camera.pitch + delta.y as f64 * 0.35).clamp(-89.9, 89.9);
        } else if resp.dragged_by(egui::PointerButton::Secondary) || resp.dragged_by(egui::PointerButton::Middle) || resp.dragged_by(egui::PointerButton::Primary) {
            let s = self.camera.dist * 0.0016;
            let v = self.camera.view().inverse();
            self.camera.target += (-v.transform_vector3(DVec3::X) * delta.x as f64 + v.transform_vector3(DVec3::Y) * delta.y as f64) * s;
        }
        if resp.hovered() {
            let (scroll, zoom) = ui.input(|i| (i.smooth_scroll_delta.y, i.zoom_delta()));
            let k = (-(scroll as f64) * 0.0018).exp() / zoom as f64;
            self.camera.dist = (self.camera.dist * k).clamp(5.0, 5000.0);
        }
        if ready && resp.clicked() {
            if let Some(p) = resp.interact_pointer_pos() {
                match self.pick(rect, p).map(|h| self.entries[h.entry].id).filter(|id| *id >= TRY_ID) {
                    Some(id) => self.tryit_click((id - TRY_ID) as usize),
                    None => self.tryit_show_motion(None),
                }
            }
        }
        self.refresh_world();
        {
            let mut r = self.renderer.lock().unwrap();
            r.view_proj = (self.camera.proj(aspect) * self.camera.view()).as_mat4();
            r.clear = crate::theme::clear_color();
            r.eye = self.camera.eye().as_vec3();
        }
        let painter = ui.painter_at(rect);
        painter.text(rect.left_top() + Vec2::new(12.0, 12.0), egui::Align2::LEFT_TOP, "Try it", egui::FontId::proportional(16.0), crate::theme::accent());
        let hint = if ready { "Click a part to see it move  ·  drag a moving part to move it yourself  ·  drag empty space to look around" } else { "Working out how your parts move…" };
        painter.text(rect.left_top() + Vec2::new(12.0, 34.0), egui::Align2::LEFT_TOP, hint, egui::FontId::proportional(12.5), crate::theme::text_weak());
    }

    /// The panel beside the Try it view: what was found, and the controls for the part being moved.
    fn tryit_panel(&mut self, ui: &mut egui::Ui) {
        crate::theme::section(ui, "Try it");
        let Some(t) = self.tryit.as_ref() else { return };
        let Some(r) = t.report.clone() else {
            let pct = t.progress.percent.load(std::sync::atomic::Ordering::Relaxed);
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(format!("Working out how your parts move… {pct}%"));
            });
            ui.label(RichText::new("It takes the design apart into its separate pieces and tries moving each one.").small().weak());
            if ui.button("Cancel").clicked() {
                self.leave_tryit();
            }
            return;
        };
        let (cur_motion, cur_close, playing, only) = (t.motion, t.close, t.playing, t.only_selected);
        let mut q = t.q;
        let mut leave = false;
        if let Some(s) = &r.skipped {
            ui.label(s);
            if ui.button("Back to designing").clicked() {
                self.leave_tryit();
            }
            return;
        }
        let n = r.pieces.len();
        ui.label(RichText::new(format!("{n} separate piece{}{}", if n == 1 { "" } else { "s" }, if only { " (selected parts only)" } else { "" })).strong());
        if n == 1 {
            ui.label("This is one solid piece, so nothing in it can move.");
        }
        // ----- problems
        let mut show_close = None;
        if !r.close.is_empty() {
            let (fg, bg) = crate::theme::bad_banner();
            egui::Frame::new().fill(bg).corner_radius(6.0).inner_margin(8.0).show(ui, |ui| {
                ui.set_width(ui.available_width());
                let k = r.close.len();
                ui.label(RichText::new(format!("✖  {k} thing{} to fix before printing", if k == 1 { "" } else { "s" })).size(16.0).strong().color(fg));
                ui.label(RichText::new("Click one to see the spot, coloured pink.").color(fg));
            });
            for (i, c) in r.close.iter().enumerate() {
                let head = if c.overlap { "In each other's way" } else if c.gap < r.stuck_gap { "Will print stuck together" } else { "May print stiff" };
                let col = if c.overlap || c.gap < r.stuck_gap { crate::theme::error() } else { crate::theme::warn() };
                if ui.selectable_label(cur_close == Some(i), RichText::new(format!("{} {head}", if col == crate::theme::error() { "✖" } else { "⚠" })).color(col).strong()).clicked() {
                    show_close = Some(i);
                }
                ui.label(RichText::new(r.close_text(c)).small());
            }
        } else if n > 1 {
            let (fg, bg) = crate::theme::ok_banner();
            egui::Frame::new().fill(bg).corner_radius(6.0).inner_margin(8.0).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(RichText::new("✔  Nothing is stuck").size(16.0).strong().color(fg));
                ui.label(RichText::new("No pieces are in each other's way or too close to print apart.").color(fg));
            });
        }
        // ----- moving parts
        ui.add_space(6.0);
        crate::theme::section(ui, "Moving parts");
        let mut show_motion: Option<Option<usize>> = None;
        let mut set_playing = None;
        if r.motions.is_empty() && n > 1 {
            ui.label("No moving parts found.");
            ui.label(RichText::new("Try it looks at the parts where they sit on the plate. To try gears, a lid or anything else printed apart, put the parts together first (gears on their posts, the lid on its box), then click Try it again.").small().weak());
        }
        for (k, m) in r.motions.iter().enumerate() {
            let on = cur_motion == Some(k);
            if ui.selectable_label(on, RichText::new(r.motion_title(m)).strong()).clicked() {
                show_motion = Some(if on { None } else { Some(k) });
            }
            if !on {
                continue;
            }
            egui::Frame::new().fill(crate::theme::accent_soft()).corner_radius(6.0).inner_margin(8.0).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(r.motion_text(m));
                ui.add_space(4.0);
                let unit = if m.joint.is_turn() { "°" } else { " mm" };
                let (lo, hi) = if m.full { (0.0, 360.0) } else { (m.lo, m.hi) };
                ui.horizontal(|ui| {
                    if ui.button(if playing { "⏸ Pause" } else { "▶ Play" }).on_hover_text("Space").clicked() {
                        set_playing = Some(!playing);
                    }
                    ui.spacing_mut().slider_width = (ui.available_width() - 70.0).max(80.0);
                    // the slider rounds the number it shows, which counts as "changed" even
                    // when nobody touched it: only a real drag, or typing while paused, moves the part
                    let mut shown = q;
                    let r = ui.add(egui::Slider::new(&mut shown, lo..=hi).suffix(unit).fixed_decimals(if m.joint.is_turn() { 0 } else { 1 }));
                    if r.dragged() || r.drag_stopped() {
                        q = shown;
                        set_playing = Some(false);
                    } else if r.changed() && !playing && (shown - q).abs() >= 0.5 {
                        q = shown;
                    }
                });
                let at_end = !m.full && ((q - m.hi).abs() < 0.5 || (q - m.lo).abs() < 0.5);
                let stop = if (q - m.hi).abs() < 0.5 { m.stop_hi.as_ref() } else { m.stop_lo.as_ref() };
                if let (true, Some(s)) = (at_end, stop) {
                    ui.label(RichText::new(format!("Stopped by {} (the spot is coloured orange).", r.pieces[s.piece].name)).small().color(crate::theme::warn()));
                }
            });
        }
        // ----- the rest
        if !r.loose.is_empty() && !r.motions.is_empty() {
            ui.add_space(6.0);
            let mut names: Vec<&str> = r.loose.iter().take(6).map(|&i| r.pieces[i].name.as_str()).collect();
            let more = r.loose.len().saturating_sub(names.len());
            let extra = format!("and {more} more");
            if more > 0 {
                names.push(&extra);
            }
            ui.label(RichText::new(format!("Not joined to anything where they sit: {}.", names.join(", "))).small().weak());
        }
        ui.add_space(8.0);
        ui.label(RichText::new("Try it goes by the shapes and the gaps between them. It can't tell how strong, bendy or springy the print will be.").small().weak());
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            if ui.button(RichText::new("Back to designing").strong()).on_hover_text("Esc").clicked() {
                leave = true;
            }
            if ui.button("Copy the results").on_hover_text("Copies what was found as text").clicked() {
                ui.ctx().copy_text(r.lines().join("\n"));
            }
        });
        let mut flat = false;
        if !r.motions.is_empty() && ui.button("Lay the parts flat to print").on_hover_text("Takes the mechanism apart: every part flat on the plate, spread out, ready to print. Ctrl+Z puts it back together.").clicked() {
            flat = true;
        }
        // ----- apply what was clicked
        if let Some(t) = self.tryit.as_mut() {
            if (t.q - q).abs() > 1e-9 {
                t.q = q;
                self.geometry_dirty = true;
            }
            if let Some(p) = set_playing {
                t.playing = p;
            }
        }
        if let Some(m) = show_motion {
            self.tryit_show_motion(m);
        }
        if let Some(c) = show_close {
            self.tryit_show_close(c);
        }
        if leave || flat {
            self.leave_tryit();
        }
        if flat {
            crate::mechanism::lay_flat(&mut self.doc, &mut self.cache);
            self.selection.clear();
            self.touch();
            self.status = "Parts laid flat to print. Ctrl+Z puts the mechanism back together.".into();
        }
    }
}

/// Edges where the surface bends sharply (> ~25°), plus open edges.
fn feature_edges(m: &Mesh) -> Vec<(Vec3, Vec3)> {
    if m.tris.len() > 400_000 {
        return vec![];
    }
    let nb = m.tri_neighbors();
    let normals: Vec<DVec3> = (0..m.tris.len()).map(|t| m.tri_normal_area(t).0).collect();
    let mut out = vec![];
    for (i, t) in m.tris.iter().enumerate() {
        for k in 0..3 {
            let j = nb[i][k];
            let sharp = j == u32::MAX || ((j as usize) > i && normals[i].dot(normals[j as usize]) < 0.9);
            if sharp && (j == u32::MAX || (j as usize) > i) {
                let (a, b) = (m.verts[t[k] as usize], m.verts[t[(k + 1) % 3] as usize]);
                out.push((a.as_vec3(), b.as_vec3()));
            }
        }
    }
    out
}

/// Text on the system clipboard (used by the right-click Paste and as a Ctrl+V backup).
fn clipboard_text() -> Option<String> {
    let t = arboard::Clipboard::new().ok()?.get_text().ok()?;
    let t = t.replace("\r\n", "\n");
    (!t.is_empty()).then_some(t)
}

/// What a drag from the Shapes panel carries.
#[derive(Clone, Copy, PartialEq, Debug)]
enum GhostSrc {
    Shape(usize),
    MyPart(usize),
}

/// Drag payload for a My Parts tile.
#[derive(Clone, Copy)]
struct MyPartDrag(usize);

fn ctx_open_url(ctx: &egui::Context, url: &str) {
    ctx.open_url(egui::OpenUrl::new_tab(url));
}

/// The assembly map being shown in the view.
struct AsmView {
    group: u64,
    name: String,
    layout: crate::piecemap::Layout,
    size: DVec3,
    /// how far the pieces are pulled apart (0 = together)
    explode: f32,
    pieces: Vec<AsmPiece>,
    centre: DVec3,
    /// the view and selection to go back to
    saved: Camera,
    saved_sel: Vec<u64>,
    /// saving a PDF: where, and frames waited for the picture
    pdf: Option<(PathBuf, u32)>,
}

struct AsmPiece {
    id: u64,
    number: usize,
    /// where it sat in the original part
    mesh: Arc<Mesh>,
    centre: DVec3,
    plate: usize,
}

/// The print-check walkthrough and the markers on the problem being shown.
#[derive(Default)]
struct FixWalk {
    /// the walkthrough window is open
    on: bool,
    /// which problem of the walk list
    pos: usize,
    /// numbered spots for the problem being shown
    markers: Vec<DVec3>,
    marker_issue: Option<usize>,
    /// see-through was turned on to show a problem inside the part
    auto_xray: bool,
    /// a fix was just made: check again and carry on
    recheck: bool,
    /// the problem covers the whole part
    whole: bool,
}

struct GuideClip {
    name: String,
    player: crate::guide::Player,
    tex: Option<egui::TextureHandle>,
}

#[derive(Default)]
struct GuideState {
    open: bool,
    /// (section, feature)
    sel: (usize, usize),
    query: String,
    clip: Option<GuideClip>,
    loading: Option<(String, mpsc::Receiver<Result<Vec<u8>, String>>)>,
    error: Option<(String, String)>,
    /// the "new here?" card: None until decided at start-up
    tip: Option<bool>,
    /// show the video large, in its own window
    big: bool,
}

/// Where the in-app updater has got to.
#[derive(Default)]
struct UpdateState {
    /// looked yet this run
    started: bool,
    checking: Option<mpsc::Receiver<Result<Option<crate::updater::Release>, String>>>,
    /// the user asked (so "you're up to date" and errors are shown)
    manual: bool,
    found: Option<crate::updater::Release>,
    /// hidden for this run
    dismissed: bool,
    downloading: Option<(mpsc::Receiver<Result<(), String>>, Arc<std::sync::Mutex<(u64, u64)>>)>,
    /// installed, waiting for a restart
    ready: Option<String>,
    message: Option<String>,
    window: bool,
}

impl UpdateState {
    fn banner(&self) -> bool {
        self.ready.is_some() || self.downloading.is_some() || (self.found.is_some() && !self.dismissed)
    }
}

/// A model given on the command line, imported on the first frame.
pub static PENDING_IMPORT: std::sync::Mutex<Option<io::ImportResult>> = std::sync::Mutex::new(None);

/// Settings and state of the Big print section.
struct BigPrint {
    /// press a map of where it goes into each piece
    maps: bool,
    /// the part the section was last shown for
    for_id: Option<u64>,
    scraps: bool,
    fill: bool,
    smooth: bool,
    detail: usize,
    base_mm: f64,
    /// (object, cut plan, the object's bounds when planned)
    plan: Option<(u64, crate::bigprint::Plan, Aabb)>,
    joint: usize,
    pin_d: f64,
    pin_depth: f64,
    mag_d: f64,
    mag_t: f64,
    lip_w: f64,
    lip_h: f64,
    labels: bool,
    /// hollow skin pieces instead of solid ones
    hollow: bool,
    skin: f64,
    /// hollow: thicker wall along the cuts so joints sit in the wall
    rims: bool,
    report: Option<crate::bigprint::CleanReport>,
    job: Option<BigJob>,
    /// object whose cut planes are drawn this frame
    preview: Option<u64>,
    /// open the Big print section next time it's drawn
    open_next: bool,
}

impl Default for BigPrint {
    fn default() -> Self {
        BigPrint { maps: true, for_id: None, scraps: true, fill: true, smooth: false, lip_w: 3.0, lip_h: 4.0, detail: 1, base_mm: 0.0, plan: None, joint: 0, pin_d: 6.0, pin_depth: 8.0, mag_d: 6.0, mag_t: 3.0, labels: true, hollow: false, skin: 4.0, rims: true, report: None, job: None, preview: None, open_next: false }
    }
}

/// A big object being downloaded / read in the background.
struct BigLoad {
    what: String,
    rx: mpsc::Receiver<Result<io::ImportResult, String>>,
    /// longest side to scale to, for the samples
    size_mm: Option<f64>,
    /// the user's item, to save a thumbnail for once it's in
    item: Option<crate::bigobjects::Item>,
}

struct BigJob {
    id: u64,
    rx: mpsc::Receiver<BigDone>,
    progress: Arc<std::sync::Mutex<(usize, usize, String)>>,
}

enum BigDone {
    Cleaned(Mesh, crate::bigprint::CleanReport),
    Cut(crate::bigprint::CutResult, crate::bigprint::Joint),
    Failed(String),
}

fn group_digits(n: usize) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// What to do with a category once it's been made in the "New category" window.
#[derive(Clone, PartialEq)]
enum NewCatThen {
    Nothing,
    ForSave,
    /// move this saved part (index into my_parts) into it
    Move(usize),
    /// pin this built-in part (library index) in it
    Pin(usize),
}

/// One tile in the Shapes panel.
#[derive(Clone, Copy, PartialEq)]
enum LibItem {
    Lib(usize),
    My(usize),
}

/// Things clicked in the Shapes panel, done after drawing it.
enum LibAct {
    Add(LibItem),
    RenamePart(usize),
    DeletePart(usize),
    MovePart(usize, String),
    Pin(String, usize, bool),
    NewCat(NewCatThen),
    Toggle(String),
    RenameCat(String),
    DeleteCat(String),
}

const LIB_SECTIONS: &[(&str, &str)] = &[
    ("Basic shapes", "Basic"),
    ("Heads & animals", "Heads & animals"),
    ("Quick makers", "Makers"),
    ("Holiday", "Holiday"),
    ("Fun", "Fun"),
    ("Signs & labels", "Signs"),
    ("Moving parts", "Moving"),
    ("Joints", "Joints"),
    ("Electronics", "Electronics"),
    ("Hardware", "Hardware"),
    ("Mounting", "Mounting"),
    ("Home & storage", "Home"),
];

/// A library tile: thumbnail and name, clickable and draggable.
fn lib_tile(ui: &mut egui::Ui, size: Vec2, tex: egui::TextureId, name: &str, ghosting: bool) -> egui::Response {
    let (rect, r) = ui.allocate_exact_size(size, Sense::click_and_drag());
    if !ui.is_rect_visible(rect) {
        return r;
    }
    let bg = if r.hovered() || r.dragged() { crate::theme::tile_hover() } else { crate::theme::tile_bg() };
    ui.painter().rect_filled(rect, 7.0, bg);
    if r.hovered() {
        ui.painter().rect_stroke(rect, 7.0, Stroke::new(1.0, crate::theme::accent()), egui::StrokeKind::Inside);
    }
    let img = (size.y - 22.0).min(size.x - 12.0).max(24.0);
    let img_rect = Rect::from_center_size(Pos2::new(rect.center().x, rect.top() + 4.0 + img / 2.0), Vec2::splat(img));
    ui.painter().image(tex, img_rect, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::WHITE);
    let max_chars = ((size.x - 6.0) / 6.2).max(4.0) as usize;
    let label: String = if name.chars().count() > max_chars { name.chars().take(max_chars - 1).collect::<String>() + "…" } else { name.to_string() };
    ui.painter().text(Pos2::new(rect.center().x, rect.bottom() - 9.0), egui::Align2::CENTER_CENTER, label, egui::FontId::proportional(11.0), crate::theme::tile_text());
    if r.dragged() && !ghosting {
        if let Some(p) = ui.ctx().pointer_hover_pos() {
            let layer = ui.painter().clone().with_layer_id(egui::LayerId::new(egui::Order::Tooltip, egui::Id::new("dnd")));
            layer.image(tex, Rect::from_center_size(p + Vec2::new(4.0, 4.0), Vec2::splat(44.0)), Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::from_white_alpha(200));
        }
    }
    r
}

/// A section heading: NAME · count, with "Show all ▾" on the right when there's more.
/// Returns the row's response and whether the show-all link was clicked.
fn lib_header(ui: &mut egui::Ui, title: &str, count: usize, open: bool, more: bool, highlight: bool) -> (egui::Response, bool) {
    let w = ui.available_width();
    let (rect, r) = ui.allocate_exact_size(Vec2::new(w, 22.0), Sense::click());
    let p = ui.painter();
    if highlight {
        p.rect_filled(rect, 5.0, crate::theme::accent_soft());
        p.rect_stroke(rect, 5.0, Stroke::new(1.0, crate::theme::accent()), egui::StrokeKind::Inside);
    } else if r.hovered() && more {
        p.rect_filled(rect, 5.0, crate::theme::tile_bg());
    }
    let g = p.layout_no_wrap(title.to_uppercase(), egui::FontId::proportional(10.5), crate::theme::header());
    let tw = g.size().x;
    p.galley(Pos2::new(rect.left() + 2.0, rect.center().y - g.size().y / 2.0), g, crate::theme::header());
    p.text(Pos2::new(rect.left() + tw + 8.0, rect.center().y), egui::Align2::LEFT_CENTER, format!("{count}"), egui::FontId::proportional(10.5), crate::theme::text_weak());
    let mut toggled = false;
    if more {
        let link = if open { "Show less".to_string() } else { "Show all".to_string() };
        let c = if r.hovered() { crate::theme::accent() } else { crate::theme::text_weak() };
        p.text(Pos2::new(rect.right() - 2.0, rect.center().y), egui::Align2::RIGHT_CENTER, link, egui::FontId::proportional(11.0), c);
        toggled = r.clicked();
    }
    (r, toggled)
}

/// Actions on the whole selection (from the Inspector).
#[derive(Clone, Copy, Debug)]
enum SelAction {
    Distribute(usize),
    Intersect,
}

/// One line of the parts list.
struct PartRow {
    key: String,
    plate: usize,
    name: String,
    color: u8,
    size: DVec3,
    grams: f64,
    time_s: f64,
    count: usize,
}

/// A thin tapered post (narrow where it touches the overhang, wider at the foot), like one
/// branch of a tree support.
fn support_column(b: &mut Batch, top: Vec3, bottom: Vec3, col: [f32; 4]) {
    let (rt, rb) = (0.35f32, 0.9f32);
    let corners = [(-1.0f32, -1.0f32), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)];
    for i in 0..4 {
        let (ax, ay) = corners[i];
        let (bx, by) = corners[(i + 1) % 4];
        let t0 = top + Vec3::new(ax * rt, ay * rt, 0.0);
        let t1 = top + Vec3::new(bx * rt, by * rt, 0.0);
        let b0 = bottom + Vec3::new(ax * rb, ay * rb, 0.0);
        let b1 = bottom + Vec3::new(bx * rb, by * rb, 0.0);
        b.tri(b0, b1, t1, col);
        b.tri(b0, t1, t0, col);
    }
}
