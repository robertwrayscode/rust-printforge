//! File formats: Bambu Studio project 3MF (colour-ready for the H2C), generic colour 3MF,
//! STL, OBJ (+MTL), and RoboForge project files.

use crate::mesh::{Mesh, NO_COLOR};
use crate::scene::{Document, Filament, MeshCache};
use glam::{DMat4, DVec3};
use serde_json::{Map, Value};
use std::collections::{BTreeMap, HashMap};
use std::fmt::Write as _;
use std::io::{Read, Seek, Write};
use std::path::Path;

type Res<T> = Result<T, String>;

fn err<E: std::fmt::Display>(e: E) -> String {
    e.to_string()
}

#[derive(Clone)]
pub struct ExportObject {
    pub name: String,
    /// World-space mesh of all parts; colours are filament slots (0-based into doc.filaments).
    pub mesh: Mesh,
    /// The separate parts (more than one when parts are stacked on each other).
    pub parts: Vec<(String, Mesh)>,
}

pub fn collect_export(doc: &Document, cache: &mut MeshCache) -> Vec<ExportObject> {
    let items: Vec<(String, Mesh)> = doc
        .printable_meshes(cache)
        .into_iter()
        .map(|(i, mut m)| {
            m.fill_unset_color(doc.objects[i].color);
            (doc.objects[i].name.clone(), m)
        })
        .collect();
    // Slicers drop every object onto the plate, so parts stacked on each other are
    // exported as one object with several parts.
    let bounds: Vec<crate::mesh::Aabb> = items.iter().map(|x| x.1.bounds()).collect();
    let groups = crate::check::stack_groups(&bounds);
    let mut order: Vec<usize> = Vec::new();
    let mut by_group: std::collections::BTreeMap<usize, Vec<usize>> = Default::default();
    for (i, &g) in groups.iter().enumerate() {
        if !by_group.contains_key(&g) {
            order.push(g);
        }
        by_group.entry(g).or_default().push(i);
    }
    order
        .into_iter()
        .map(|g| {
            let mut members = by_group[&g].clone();
            members.sort_by(|&a, &b| bounds[a].min.z.partial_cmp(&bounds[b].min.z).unwrap());
            let mut mesh = Mesh::new();
            let mut parts = Vec::new();
            for &i in &members {
                mesh.append(&items[i].1);
                parts.push(items[i].clone());
            }
            let name = if members.len() > 1 {
                members.iter().map(|&i| items[i].0.as_str()).collect::<Vec<_>>().join(" + ")
            } else {
                items[members[0]].0.clone()
            };
            ExportObject { name, mesh, parts }
        })
        .collect()
}

/// Bambu's per-triangle paint encoding (TriangleSelector::serialize, leaf only).
pub fn bambu_paint_code(extruder: u32) -> String {
    let mut n = extruder as i64;
    let mut nibbles: Vec<u8> = Vec::new();
    if n < 3 {
        nibbles.push((n as u8) << 2);
    } else {
        nibbles.push(0b1100);
        n -= 3;
        while n >= 15 {
            nibbles.push(0b1111);
            n -= 15;
        }
        nibbles.push(n as u8);
    }
    nibbles.iter().rev().map(|d| format!("{:X}", d)).collect()
}

pub fn decode_bambu_paint(s: &str) -> Option<u32> {
    let digits: Vec<u8> = s.chars().rev().map(|c| c.to_digit(16).map(|d| d as u8)).collect::<Option<_>>()?;
    let first = *digits.first()?;
    if first & 0b11 != 0 {
        return None; // split triangle: not a whole-face colour
    }
    let st = first >> 2;
    if st < 3 {
        return Some(st as u32);
    }
    let mut n = 3u32;
    for d in &digits[1..] {
        n += *d as u32;
        if *d != 15 {
            break;
        }
    }
    Some(n)
}

fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

fn fmt_f(v: f64) -> String {
    let s = format!("{:.6}", v);
    let s = s.trim_end_matches('0').trim_end_matches('.').to_string();
    if s == "-0" { "0".into() } else { s }
}

/// Remap used filament slots to 1-based extruder numbers.
fn filament_map(objs: &[ExportObject]) -> BTreeMap<u8, u32> {
    let mut used: Vec<u8> = objs.iter().flat_map(|o| o.mesh.used_colors()).collect();
    used.sort_unstable();
    used.dedup();
    if used.is_empty() {
        used.push(0);
    }
    used.into_iter().enumerate().map(|(i, s)| (s, i as u32 + 1)).collect()
}

fn dominant(m: &Mesh) -> u8 {
    let mut area: HashMap<u8, f64> = HashMap::new();
    for t in 0..m.tris.len() {
        *area.entry(m.colors[t]).or_default() += m.tri_normal_area(t).1;
    }
    area.into_iter().max_by(|a, b| a.1.partial_cmp(&b.1).unwrap()).map(|x| x.0).unwrap_or(0)
}

pub const BAMBU_TEMPLATE: &str = include_str!("../assets/bambu_h2c_template.json");
const BED_CENTER: [f64; 2] = [165.0, 160.0];

/// Very rough flush estimate (mm³) from colour lightness difference; Bambu recalculates
/// on demand, this just gives sensible starting values.
fn flush_volume(from: [u8; 3], to: [u8; 3]) -> f64 {
    let lum = |c: [u8; 3]| 0.2126 * c[0] as f64 + 0.7152 * c[1] as f64 + 0.0722 * c[2] as f64;
    let d = (lum(from) - lum(to)).max(0.0) / 255.0;
    let hue = ((from[0] as f64 - to[0] as f64).abs() + (from[1] as f64 - to[1] as f64).abs() + (from[2] as f64 - to[2] as f64).abs()) / 765.0;
    (107.0 + 450.0 * d + 250.0 * hue).round()
}

pub fn bambu_project_config(fils: &[&Filament]) -> Value {
    let t: Value = serde_json::from_str(BAMBU_TEMPLATE).expect("template");
    let n = fils.len().max(1);
    let variants: Vec<Value> = t["variants"].as_array().unwrap().clone();
    let nv = variants.len();
    let mut out: Map<String, Value> = t["global"].as_object().unwrap().clone();
    for (k, v) in t["per_filament"].as_object().unwrap() {
        let unit = v.as_array().cloned().unwrap_or_default();
        let first = unit.first().cloned().unwrap_or(Value::String(String::new()));
        out.insert(k.clone(), Value::Array(vec![first; n]));
    }
    for (k, v) in t["per_variant"].as_object().unwrap() {
        let mut unit = v.as_array().cloned().unwrap_or_default();
        unit.resize(nv, unit.first().cloned().unwrap_or(Value::String("nil".into())));
        let mut arr = Vec::with_capacity(n * nv);
        for _ in 0..n {
            arr.extend(unit.iter().cloned());
        }
        out.insert(k.clone(), Value::Array(arr));
    }
    // each filament's own Bambu preset (PETG temperatures for PETG, etc.)
    for (i, f) in fils.iter().enumerate() {
        let (pf, pv) = crate::materials::overrides(&f.material);
        for (k, v) in pf.as_object().into_iter().flatten() {
            if let (Some(Value::Array(arr)), Some(val)) = (out.get_mut(k), v.as_array().and_then(|a| a.first())) {
                if i < arr.len() {
                    arr[i] = val.clone();
                }
            }
        }
        for (k, v) in pv.as_object().into_iter().flatten() {
            if let (Some(Value::Array(arr)), Some(vals)) = (out.get_mut(k), v.as_array()) {
                for (j, val) in vals.iter().enumerate().take(nv) {
                    if let Some(slot) = arr.get_mut(i * nv + j) {
                        *slot = val.clone();
                    }
                }
            }
        }
    }
    let s = |x: String| Value::String(x);
    out.insert("filament_colour".into(), Value::Array(fils.iter().map(|f| s(f.hex())).collect()));
    out.insert("default_filament_colour".into(), Value::Array(vec![s(String::new()); n]));
    out.insert("filament_map".into(), Value::Array(vec![s("1".into()); n]));
    out.insert("filament_map_mode".into(), s("Auto For Flush".into()));
    out.insert(
        "filament_extruder_variant".into(),
        Value::Array((0..n).flat_map(|_| variants.iter().cloned()).collect()),
    );
    out.insert(
        "filament_self_index".into(),
        Value::Array((0..n).flat_map(|i| std::iter::repeat_n(s((i + 1).to_string()), nv)).collect()),
    );
    out.insert("different_settings_to_system".into(), Value::Array(vec![s(String::new()); n + 2]));
    let mut matrix = Vec::new();
    for _ext in 0..2 {
        for a in fils {
            for b in fils {
                let v = if std::ptr::eq(*a, *b) { 0.0 } else { flush_volume(a.color, b.color) };
                matrix.push(s(fmt_f(v)));
            }
        }
    }
    if fils.is_empty() {
        matrix = vec![s("0".into()); 2];
    }
    out.insert("flush_volumes_matrix".into(), Value::Array(matrix));
    out.insert("flush_volumes_vector".into(), Value::Array(vec![s("140".into()); 2 * n]));
    out.insert("name".into(), s("project_settings".into()));
    out.insert("from".into(), s("project".into()));
    Value::Object(out)
}

fn zip_opts() -> zip::write::SimpleFileOptions {
    zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated)
}

fn mesh_xml(m: &Mesh, offset: DVec3, colors: impl Fn(usize) -> String) -> String {
    let mut s = String::with_capacity(m.tris.len() * 64);
    s.push_str("   <mesh>\n    <vertices>\n");
    for v in &m.verts {
        let p = *v - offset;
        let _ = writeln!(s, "     <vertex x=\"{}\" y=\"{}\" z=\"{}\"/>", fmt_f(p.x), fmt_f(p.y), fmt_f(p.z));
    }
    s.push_str("    </vertices>\n    <triangles>\n");
    for (i, t) in m.tris.iter().enumerate() {
        let _ = writeln!(s, "     <triangle v1=\"{}\" v2=\"{}\" v3=\"{}\"{}/>", t[0], t[1], t[2], colors(i));
    }
    s.push_str("    </triangles>\n   </mesh>\n");
    s
}

/// Write a Bambu Studio project for the H2C with filament colours and per-face colour
/// assignment, so it opens ready to slice and print.
pub fn write_bambu_3mf(path: &Path, doc: &Document, objs: &[ExportObject]) -> Res<()> {
    write_bambu_3mf_plates(path, doc, &[objs.to_vec()])
}

/// Where Bambu Studio puts plate `i` of `n` (it lays plates out in a grid, a fifth of a
/// plate apart).
pub fn bambu_plate_origin(i: usize, n: usize) -> (f64, f64) {
    let v = (n as f64).sqrt();
    let cols = if v > v.round() { v.round() as usize + 1 } else { (v.round() as usize).max(1) };
    let (col, row) = (i % cols, i / cols);
    let (bw, bd) = (BED_CENTER[0] * 2.0, BED_CENTER[1] * 2.0);
    (col as f64 * bw * 1.2, -(row as f64) * bd * 1.2)
}

pub fn write_bambu_3mf_plates(path: &Path, doc: &Document, plates: &[Vec<ExportObject>]) -> Res<()> {
    let objs: Vec<ExportObject> = plates.iter().flatten().cloned().collect();
    let plate_of: Vec<usize> = plates.iter().enumerate().flat_map(|(p, v)| std::iter::repeat_n(p, v.len())).collect();
    let objs = &objs[..];
    let fmap = filament_map(objs);
    let fils: Vec<&Filament> = fmap.keys().map(|&s| &doc.filaments[(s as usize).min(doc.filaments.len() - 1)]).collect();
    let cfg = bambu_project_config(&fils);
    let version = cfg["version"].as_str().unwrap_or("02.00.02.01").to_string();
    let f = std::fs::File::create(path).map_err(err)?;
    let mut z = zip::ZipWriter::new(f);
    let o = zip_opts();
    let w = |z: &mut zip::ZipWriter<std::fs::File>, name: &str, data: &[u8]| -> Res<()> {
        z.start_file(name, o).map_err(err)?;
        z.write_all(data).map_err(err)
    };
    w(&mut z, "[Content_Types].xml", br#"<?xml version="1.0" encoding="UTF-8"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
 <Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
 <Default Extension="model" ContentType="application/vnd.ms-package.3dmanufacturing-3dmodel+xml"/>
 <Default Extension="png" ContentType="image/png"/>
 <Default Extension="gcode" ContentType="text/x.gcode"/>
</Types>"#)?;
    w(&mut z, "_rels/.rels", br#"<?xml version="1.0" encoding="UTF-8"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
 <Relationship Target="/3D/3dmodel.model" Id="rel-1" Type="http://schemas.microsoft.com/3dmanufacturing/2013/01/3dmodel"/>
</Relationships>"#)?;

    let mut rels = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">\n");
    let mut main_objs = String::new();
    let mut build = String::new();
    let mut settings = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<config>\n");
    let plate_head = |p: usize| format!("  <plate>\n    <metadata key=\"plater_id\" value=\"{}\"/>\n    <metadata key=\"plater_name\" value=\"\"/>\n    <metadata key=\"locked\" value=\"false\"/>\n    <metadata key=\"filament_map_mode\" value=\"Auto For Flush\"/>\n", p + 1);
    let mut plate_xml: Vec<String> = (0..plates.len().max(1)).map(plate_head).collect();
    // volume ids: each part is its own mesh object inside the object's sub-model file
    let mut next_vol = 1usize;
    let vol_ids: Vec<Vec<usize>> = objs
        .iter()
        .map(|ob| {
            ob.parts
                .iter()
                .map(|_| {
                    next_vol += 1;
                    next_vol - 1
                })
                .collect()
        })
        .collect();
    let first_main = next_vol;
    for (k, ob) in objs.iter().enumerate() {
        let sub_file = k + 1;
        let main_id = first_main + k;
        let b = ob.mesh.bounds();
        let off = DVec3::new(b.center().x, b.center().y, b.min.z);
        let obj_dom_ext = fmap[&dominant(&ob.mesh)];
        let mut sub = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<model unit=\"millimeter\" xml:lang=\"en-US\" xmlns=\"http://schemas.microsoft.com/3dmanufacturing/core/2015/02\" xmlns:BambuStudio=\"http://schemas.bambulab.com/package/2021\" xmlns:p=\"http://schemas.microsoft.com/3dmanufacturing/production/2015/06\" requiredextensions=\"p\">\n <metadata name=\"BambuStudio:3mfVersion\">1</metadata>\n <resources>\n");
        let mut comps = String::new();
        let mut part_cfg = String::new();
        for (pi, (pname, pm)) in ob.parts.iter().enumerate() {
            let vid = vol_ids[k][pi];
            let dom_ext = fmap[&dominant(pm)];
            let colors = |i: usize| {
                let e = fmap[&pm.colors[i]];
                if e == dom_ext { String::new() } else { format!(" paint_color=\"{}\"", bambu_paint_code(e)) }
            };
            let _ = writeln!(sub, "  <object id=\"{vid}\" p:UUID=\"{:08x}-81cb-4c03-9d28-80fed5dfa1dc\" type=\"model\">", 0x10000 * vid);
            sub.push_str(&mesh_xml(pm, off, colors));
            sub.push_str("  </object>\n");
            let _ = writeln!(
                comps,
                "    <component p:path=\"/3D/Objects/object_{sub_file}.model\" objectid=\"{vid}\" p:UUID=\"{:08x}-b206-40ff-9872-83e8017abed1\" transform=\"1 0 0 0 1 0 0 0 1 0 0 0\"/>",
                (main_id << 16) + pi
            );
            let pn = xml_escape(pname);
            let _ = write!(
                part_cfg,
                "    <part id=\"{vid}\" subtype=\"normal_part\">\n      <metadata key=\"name\" value=\"{pn}\"/>\n      <metadata key=\"matrix\" value=\"1 0 0 0 0 1 0 0 0 0 1 0 0 0 0 1\"/>\n      <metadata key=\"source_object_id\" value=\"{k}\"/>\n      <metadata key=\"source_volume_id\" value=\"{pi}\"/>\n      <metadata key=\"extruder\" value=\"{dom_ext}\"/>\n      <mesh_stat face_count=\"{fc}\" edges_fixed=\"0\" degenerate_facets=\"0\" facets_removed=\"0\" facets_reversed=\"0\" backwards_edges=\"0\"/>\n    </part>\n",
                fc = pm.tris.len()
            );
        }
        sub.push_str(" </resources>\n <build/>\n</model>\n");
        w(&mut z, &format!("3D/Objects/object_{sub_file}.model"), sub.as_bytes())?;
        let _ = writeln!(rels, " <Relationship Target=\"/3D/Objects/object_{sub_file}.model\" Id=\"rel-{sub_file}\" Type=\"http://schemas.microsoft.com/3dmanufacturing/2013/01/3dmodel\"/>");
        let _ = writeln!(
            main_objs,
            "  <object id=\"{main_id}\" p:UUID=\"{:08x}-61cb-4c03-9d28-80fed5dfa1dc\" type=\"model\">\n   <components>\n{comps}   </components>\n  </object>",
            main_id
        );
        let _ = writeln!(
            build,
            "  <item objectid=\"{main_id}\" p:UUID=\"{:08x}-b1ec-4553-aec9-835e5b724bb4\" transform=\"1 0 0 0 1 0 0 0 1 {} {} {}\" printable=\"1\"/>",
            main_id,
            fmt_f(off.x + BED_CENTER[0] + bambu_plate_origin(plate_of[k], plates.len()).0),
            fmt_f(off.y + BED_CENTER[1] + bambu_plate_origin(plate_of[k], plates.len()).1),
            fmt_f(off.z)
        );
        let name = xml_escape(&ob.name);
        let fc: usize = ob.parts.iter().map(|p| p.1.tris.len()).sum();
        let _ = write!(
            settings,
            "  <object id=\"{main_id}\">\n    <metadata key=\"name\" value=\"{name}\"/>\n    <metadata key=\"extruder\" value=\"{obj_dom_ext}\"/>\n    <metadata face_count=\"{fc}\"/>\n{part_cfg}  </object>\n"
        );
        let _ = write!(
            plate_xml[plate_of[k]],
            "    <model_instance>\n      <metadata key=\"object_id\" value=\"{main_id}\"/>\n      <metadata key=\"instance_id\" value=\"0\"/>\n      <metadata key=\"identify_id\" value=\"{}\"/>\n    </model_instance>\n",
            100 + k
        );
    }
    rels.push_str("</Relationships>\n");
    for mut p in plate_xml {
        p.push_str("  </plate>\n");
        settings.push_str(&p);
    }
    settings.push_str("</config>\n");
    let date = "2026-01-01";
    let main = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<model unit=\"millimeter\" xml:lang=\"en-US\" xmlns=\"http://schemas.microsoft.com/3dmanufacturing/core/2015/02\" xmlns:BambuStudio=\"http://schemas.bambulab.com/package/2021\" xmlns:p=\"http://schemas.microsoft.com/3dmanufacturing/production/2015/06\" requiredextensions=\"p\">\n <metadata name=\"Application\">BambuStudio-{version}</metadata>\n <metadata name=\"BambuStudio:3mfVersion\">1</metadata>\n <metadata name=\"CreationDate\">{date}</metadata>\n <metadata name=\"Designer\">RoboForge</metadata>\n <metadata name=\"Title\"></metadata>\n <resources>\n{main_objs} </resources>\n <build p:UUID=\"2c7c17d8-22b5-4d84-8835-1976022ea369\">\n{build} </build>\n</model>\n"
    );
    w(&mut z, "3D/3dmodel.model", main.as_bytes())?;
    w(&mut z, "3D/_rels/3dmodel.model.rels", rels.as_bytes())?;
    w(&mut z, "Metadata/model_settings.config", settings.as_bytes())?;
    w(&mut z, "Metadata/project_settings.config", serde_json::to_string_pretty(&cfg).map_err(err)?.as_bytes())?;
    w(&mut z, "Metadata/slice_info.config", format!("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<config>\n  <header>\n    <header_item key=\"X-BBL-Client-Type\" value=\"slicer\"/>\n    <header_item key=\"X-BBL-Client-Version\" value=\"{version}\"/>\n  </header>\n</config>\n").as_bytes())?;
    z.finish().map_err(err)?;
    Ok(())
}

/// Standard 3MF with the Materials extension colours (PrusaSlicer, OrcaSlicer, Cura,
/// Windows 3D Viewer, and Bambu Studio's colour-import dialog all read this).
pub fn write_generic_3mf(path: &Path, doc: &Document, objs: &[ExportObject]) -> Res<()> {
    let fmap = filament_map(objs);
    let f = std::fs::File::create(path).map_err(err)?;
    let mut z = zip::ZipWriter::new(f);
    let o = zip_opts();
    z.start_file("[Content_Types].xml", o).map_err(err)?;
    z.write_all(br#"<?xml version="1.0" encoding="UTF-8"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
 <Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
 <Default Extension="model" ContentType="application/vnd.ms-package.3dmanufacturing-3dmodel+xml"/>
</Types>"#).map_err(err)?;
    z.start_file("_rels/.rels", o).map_err(err)?;
    z.write_all(br#"<?xml version="1.0" encoding="UTF-8"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
 <Relationship Target="/3D/3dmodel.model" Id="rel0" Type="http://schemas.microsoft.com/3dmanufacturing/2013/01/3dmodel"/>
</Relationships>"#).map_err(err)?;
    let mut s = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<model unit=\"millimeter\" xml:lang=\"en-US\" xmlns=\"http://schemas.microsoft.com/3dmanufacturing/core/2015/02\">\n <metadata name=\"Application\">RoboForge</metadata>\n <resources>\n  <basematerials id=\"1\">\n");
    let order: Vec<u8> = fmap.keys().copied().collect();
    for &slot in &order {
        let fl = &doc.filaments[(slot as usize).min(doc.filaments.len() - 1)];
        let _ = writeln!(s, "   <base name=\"{}\" displaycolor=\"{}FF\"/>", xml_escape(&fl.name), fl.hex());
    }
    s.push_str("  </basematerials>\n");
    let idx_of: HashMap<u8, usize> = order.iter().enumerate().map(|(i, &c)| (c, i)).collect();
    for (k, ob) in objs.iter().enumerate() {
        let dom = idx_of[&dominant(&ob.mesh)];
        let _ = writeln!(s, "  <object id=\"{}\" name=\"{}\" type=\"model\" pid=\"1\" pindex=\"{}\">", k + 2, xml_escape(&ob.name), dom);
        let b = ob.mesh.bounds();
        let off = DVec3::new(b.center().x, b.center().y, b.min.z);
        s.push_str(&mesh_xml(&ob.mesh, off, |i| format!(" pid=\"1\" p1=\"{}\"", idx_of[&ob.mesh.colors[i]])));
        s.push_str("  </object>\n");
    }
    s.push_str(" </resources>\n <build>\n");
    for (k, ob) in objs.iter().enumerate() {
        let b = ob.mesh.bounds();
        let _ = writeln!(
            s,
            "  <item objectid=\"{}\" transform=\"1 0 0 0 1 0 0 0 1 {} {} {}\"/>",
            k + 2,
            fmt_f(b.center().x + BED_CENTER[0]),
            fmt_f(b.center().y + BED_CENTER[1]),
            fmt_f(b.min.z)
        );
    }
    s.push_str(" </build>\n</model>\n");
    z.start_file("3D/3dmodel.model", o).map_err(err)?;
    z.write_all(s.as_bytes()).map_err(err)?;
    z.finish().map_err(err)?;
    Ok(())
}

pub fn write_stl(path: &Path, objs: &[ExportObject]) -> Res<()> {
    let total: usize = objs.iter().map(|o| o.mesh.tris.len()).sum();
    let mut buf = Vec::with_capacity(84 + total * 50);
    let mut hdr = [0u8; 80];
    let h = b"RoboForge binary STL";
    hdr[..h.len()].copy_from_slice(h);
    buf.extend_from_slice(&hdr);
    buf.extend_from_slice(&(total as u32).to_le_bytes());
    for o in objs {
        for t in 0..o.mesh.tris.len() {
            let (n, _) = o.mesh.tri_normal_area(t);
            for v in std::iter::once(n).chain(o.mesh.tri_points(t)) {
                for c in v.to_array() {
                    buf.extend_from_slice(&(c as f32).to_le_bytes());
                }
            }
            buf.extend_from_slice(&[0, 0]);
        }
    }
    std::fs::write(path, buf).map_err(err)
}

pub fn write_obj(path: &Path, doc: &Document, objs: &[ExportObject]) -> Res<()> {
    let mtl_path = path.with_extension("mtl");
    let mtl_name = mtl_path.file_name().unwrap().to_string_lossy().to_string();
    let mut mtl = String::new();
    for (i, f) in doc.filaments.iter().enumerate() {
        let _ = writeln!(
            mtl,
            "newmtl filament_{}\nKd {:.4} {:.4} {:.4}\n",
            i + 1,
            f.color[0] as f64 / 255.0,
            f.color[1] as f64 / 255.0,
            f.color[2] as f64 / 255.0
        );
    }
    let mut s = format!("# RoboForge\nmtllib {mtl_name}\n");
    let mut base = 1;
    for o in objs {
        let _ = writeln!(s, "o {}", o.name.replace(' ', "_"));
        for v in &o.mesh.verts {
            let _ = writeln!(s, "v {} {} {}", fmt_f(v.x), fmt_f(v.y), fmt_f(v.z));
        }
        let mut cur = NO_COLOR;
        for (t, &c) in o.mesh.tris.iter().zip(&o.mesh.colors) {
            if c != cur {
                let _ = writeln!(s, "usemtl filament_{}", c as usize + 1);
                cur = c;
            }
            let _ = writeln!(s, "f {} {} {}", t[0] as usize + base, t[1] as usize + base, t[2] as usize + base);
        }
        base += o.mesh.verts.len();
    }
    std::fs::write(&mtl_path, mtl).map_err(err)?;
    std::fs::write(path, s).map_err(err)
}

// ------------------------------------------------------------------ import

/// An imported object: mesh with colours as indices into `colors` (RGB) or NO_COLOR.
pub struct Imported {
    pub name: String,
    pub mesh: Mesh,
    /// colour from a colour scan (texture or vertex colours), indexed like `mesh` before welding
    pub scan: Option<crate::scancolor::Source>,
}

pub struct ImportResult {
    pub objects: Vec<Imported>,
    pub colors: Vec<[u8; 3]>,
}

/// PLY meshes (ASCII or binary), as 3D scanners like Revopoint's export them.
/// Only positions and faces are read; polygons are split into triangles.
pub fn read_ply(data: &[u8]) -> Res<Mesh> {
    read_ply_full(data, None).map(|r| r.0)
}

/// PLY with any colour it carries: vertex colours, face colours, or texture coordinates
/// plus a texture image named in a "comment TextureFile" line (looked for in `dir`).
pub fn read_ply_full(data: &[u8], dir: Option<&Path>) -> Res<(Mesh, crate::scancolor::Source)> {
    // header
    let end = data.windows(10).position(|w| w == b"end_header").ok_or("Not a PLY file (no header)")?;
    let mut body = end + 10;
    while body < data.len() && data[body] != b'\n' {
        body += 1;
    }
    body += 1;
    let header = String::from_utf8_lossy(&data[..end]).to_string();
    #[derive(Clone)]
    struct Prop {
        name: String,
        ty: String,
        list: Option<(String, String)>,
    }
    struct Elem {
        name: String,
        count: usize,
        props: Vec<Prop>,
    }
    let mut format = String::new();
    let mut elems: Vec<Elem> = vec![];
    let mut texture_file: Option<String> = None;
    for line in header.lines() {
        let w: Vec<&str> = line.split_whitespace().collect();
        if (w.first() == Some(&"comment") || w.first() == Some(&"obj_info")) && w.get(1).map(|x| x.eq_ignore_ascii_case("texturefile")).unwrap_or(false) {
            texture_file = Some(w[2..].join(" "));
        }
        match w.first().copied() {
            Some("format") => format = w.get(1).unwrap_or(&"").to_string(),
            Some("element") if w.len() >= 3 => elems.push(Elem { name: w[1].to_string(), count: w[2].parse().map_err(|_| "Bad PLY element count")?, props: vec![] }),
            Some("property") => {
                let e = elems.last_mut().ok_or("PLY property before any element")?;
                if w.get(1) == Some(&"list") && w.len() >= 5 {
                    e.props.push(Prop { name: w[4].to_string(), ty: String::new(), list: Some((w[2].to_string(), w[3].to_string())) });
                } else if w.len() >= 3 {
                    e.props.push(Prop { name: w[2].to_string(), ty: w[1].to_string(), list: None });
                }
            }
            _ => {}
        }
    }
    let size = |t: &str| -> usize {
        match t {
            "char" | "uchar" | "int8" | "uint8" => 1,
            "short" | "ushort" | "int16" | "uint16" => 2,
            "int" | "uint" | "float" | "int32" | "uint32" | "float32" => 4,
            "double" | "float64" => 8,
            _ => 4,
        }
    };
    let ascii = format == "ascii";
    let big = format == "binary_big_endian";
    let mut m = Mesh::new();
    let mut pos = body;
    let mut words = if ascii { String::from_utf8_lossy(&data[body..]).split_whitespace().map(|s| s.to_string()).collect::<Vec<_>>() } else { vec![] }.into_iter();
    let read_bin = |t: &str, pos: &mut usize| -> Res<f64> {
        let n = size(t);
        if *pos + n > data.len() {
            return Err("The PLY file ends early".into());
        }
        let mut b = [0u8; 8];
        b[..n].copy_from_slice(&data[*pos..*pos + n]);
        if big {
            b[..n].reverse();
        }
        *pos += n;
        Ok(match t {
            "char" | "int8" => b[0] as i8 as f64,
            "uchar" | "uint8" => b[0] as f64,
            "short" | "int16" => i16::from_le_bytes([b[0], b[1]]) as f64,
            "ushort" | "uint16" => u16::from_le_bytes([b[0], b[1]]) as f64,
            "int" | "int32" => i32::from_le_bytes([b[0], b[1], b[2], b[3]]) as f64,
            "uint" | "uint32" => u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as f64,
            "float" | "float32" => f32::from_le_bytes([b[0], b[1], b[2], b[3]]) as f64,
            "double" | "float64" => f64::from_le_bytes(b),
            _ => 0.0,
        })
    };
    let mut faces = 0usize;
    let mut vrgb: Vec<[f32; 3]> = vec![];
    let mut has_vrgb = false;
    let mut src = crate::scancolor::Source::default();
    let scale_of = |t: &str| -> f32 { if t.starts_with("float") || t == "double" { 1.0 } else if t.contains("short") || t.contains("16") { 1.0 / 65535.0 } else { 1.0 / 255.0 } };
    for e in &elems {
        for _ in 0..e.count {
            let mut p = DVec3::ZERO;
            let mut poly: Vec<u32> = vec![];
            let mut rgb = [f32::NAN; 3];
            let mut tex: Vec<f64> = vec![];
            for pr in &e.props {
                if let Some((ct, it)) = &pr.list {
                    let n = if ascii { words.next().and_then(|w| w.parse::<f64>().ok()).ok_or("Bad PLY list")? } else { read_bin(ct, &mut pos)? } as usize;
                    let mut vals = Vec::with_capacity(n);
                    for _ in 0..n {
                        vals.push(if ascii { words.next().and_then(|w| w.parse::<f64>().ok()).ok_or("Bad PLY list value")? } else { read_bin(it, &mut pos)? });
                    }
                    if e.name == "face" && (pr.name == "vertex_indices" || pr.name == "vertex_index") {
                        poly = vals.into_iter().map(|v| v as u32).collect();
                    } else if e.name == "face" && pr.name == "texcoord" {
                        tex = vals;
                    }
                } else {
                    let v = if ascii { words.next().and_then(|w| w.parse::<f64>().ok()).ok_or("Bad PLY value")? } else { read_bin(&pr.ty, &mut pos)? };
                    match pr.name.as_str() {
                        "x" if e.name == "vertex" => p.x = v,
                        "y" if e.name == "vertex" => p.y = v,
                        "z" if e.name == "vertex" => p.z = v,
                        "red" | "r" | "diffuse_red" => rgb[0] = v as f32 * scale_of(&pr.ty),
                        "green" | "g" | "diffuse_green" => rgb[1] = v as f32 * scale_of(&pr.ty),
                        "blue" | "b" | "diffuse_blue" => rgb[2] = v as f32 * scale_of(&pr.ty),
                        _ => {}
                    }
                }
            }
            if e.name == "vertex" {
                m.add_vert(p);
                let ok = rgb.iter().all(|c| !c.is_nan());
                has_vrgb |= ok;
                vrgb.push(if ok { rgb } else { [0.8, 0.8, 0.8] });
            } else if e.name == "face" && poly.len() >= 3 {
                faces += 1;
                let frgb = if rgb.iter().all(|c| !c.is_nan()) { Some(rgb) } else { None };
                let uv = |k: usize| glam::DVec2::new(tex.get(2 * k).copied().unwrap_or(0.0), tex.get(2 * k + 1).copied().unwrap_or(0.0));
                for k in 1..poly.len() - 1 {
                    let (a, b, c) = (poly[0], poly[k], poly[k + 1]);
                    if (a as usize) < m.verts.len() && (b as usize) < m.verts.len() && (c as usize) < m.verts.len() {
                        m.add_tri(a, b, c);
                        src.tri_rgb.push(frgb);
                        src.tri_uv.push(if tex.len() >= 2 * poly.len() { Some((0, [uv(0), uv(k), uv(k + 1)])) } else { None });
                    }
                }
            }
        }
    }
    if faces == 0 {
        return Err("This PLY is a point cloud with no surface. In Revo Scan, mesh the scan first and export the mesh (the …_mesh.ply file, or STL).".into());
    }
    if has_vrgb {
        src.vert_rgb = Some(vrgb);
    }
    if src.tri_uv.iter().any(|u| u.is_some()) {
        match texture_file.as_ref().and_then(|f| dir.map(|d| d.join(f))).and_then(|p| image::open(p).ok()) {
            Some(img) => src.images.push(img.to_rgb8()),
            None => src.tri_uv.iter_mut().for_each(|u| *u = None),
        }
    }
    Ok((m, src))
}

/// glTF / GLB models (as museums and Sketchfab share scans), with their colour: base-colour
/// texture, vertex colours or flat material colours. glTF is in metres with Y up; RoboForge
/// works in millimetres with Z up.
pub fn read_gltf(path: &Path) -> Res<ImportResult> {
    let (doc, buffers, images) = gltf::import(path).map_err(|e| {
        let t = e.to_string();
        if t.to_lowercase().contains("draco") {
            "This glTF is Draco-compressed, which RoboForge can't read yet. Download the OBJ version instead (or an uncompressed GLB).".to_string()
        } else {
            format!("Couldn't read the glTF file: {t}")
        }
    })?;
    if doc.extensions_required().any(|x| x.contains("draco")) {
        return Err("This glTF is Draco-compressed, which RoboForge can't read yet. Download the OBJ version instead (or an uncompressed GLB).".into());
    }
    let to_rgb = |img: &gltf::image::Data| -> Option<image::RgbImage> {
        use gltf::image::Format as F;
        let (w, h) = (img.width, img.height);
        let px = &img.pixels;
        let step = match img.format {
            F::R8G8B8 => 3,
            F::R8G8B8A8 => 4,
            F::R8 => 1,
            F::R8G8 => 2,
            _ => return None,
        };
        Some(image::RgbImage::from_fn(w, h, |x, y| {
            let i = ((y * w + x) as usize) * step;
            if step >= 3 {
                image::Rgb([px[i], px[i + 1], px[i + 2]])
            } else {
                image::Rgb([px[i], px[i], px[i]])
            }
        }))
    };
    let mut img_map: Vec<Option<usize>> = vec![None; images.len()];
    let mut scan = crate::scancolor::Source::default();
    for (i, d) in images.iter().enumerate() {
        if let Some(im) = to_rgb(d) {
            scan.images.push(im);
            img_map[i] = Some(scan.images.len() - 1);
        }
    }
    let mut m = Mesh::new();
    let mut vrgb: Vec<[f32; 3]> = vec![];
    let mut has_vrgb = false;
    // nodes with their world transforms
    let mut stack: Vec<(gltf::Node, glam::DMat4)> = vec![];
    let scene = doc.default_scene().or_else(|| doc.scenes().next());
    match &scene {
        Some(sc) => {
            for n in sc.nodes() {
                stack.push((n, glam::DMat4::IDENTITY));
            }
        }
        None => {
            for n in doc.nodes() {
                stack.push((n, glam::DMat4::IDENTITY));
            }
        }
    }
    // Y up, metres -> Z up, millimetres
    let to_rf = glam::DMat4::from_cols_array(&[1000.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1000.0, 0.0, 0.0, -1000.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0]);
    while let Some((node, parent)) = stack.pop() {
        let local = glam::DMat4::from_cols_array_2d(&node.transform().matrix().map(|c| c.map(|v| v as f64)));
        let world = parent * local;
        for child in node.children() {
            stack.push((child, world));
        }
        let Some(mesh) = node.mesh() else { continue };
        let xf = to_rf * world;
        for prim in mesh.primitives() {
            if prim.mode() != gltf::mesh::Mode::Triangles {
                continue;
            }
            let reader = prim.reader(|b| Some(&buffers[b.index()]));
            let Some(pos) = reader.read_positions() else { continue };
            let base = m.verts.len() as u32;
            let pos: Vec<[f32; 3]> = pos.collect();
            let mat = prim.material();
            let pbr = mat.pbr_metallic_roughness();
            let factor = pbr.base_color_factor();
            let tex = pbr.base_color_texture();
            let uvs: Option<Vec<[f32; 2]>> = tex.as_ref().and_then(|t| reader.read_tex_coords(t.tex_coord()).map(|r| r.into_f32().collect()));
            let img = tex.as_ref().and_then(|t| img_map.get(t.texture().source().index()).copied().flatten());
            let cols: Option<Vec<[f32; 3]>> = reader.read_colors(0).map(|c| c.into_rgb_f32().collect());
            for (k, p) in pos.iter().enumerate() {
                let v = xf.transform_point3(DVec3::new(p[0] as f64, p[1] as f64, p[2] as f64));
                m.add_vert(v);
                match &cols {
                    Some(c) => {
                        has_vrgb = true;
                        // vertex colours are stored linear; turn them back into sRGB
                        let s = |x: f32| if x <= 0.0031308 { x * 12.92 } else { 1.055 * x.powf(1.0 / 2.4) - 0.055 };
                        let c = c[k];
                        vrgb.push([s(c[0] * factor[0]), s(c[1] * factor[1]), s(c[2] * factor[2])]);
                    }
                    None => vrgb.push([factor[0], factor[1], factor[2]]),
                }
            }
            let idx: Vec<u32> = match reader.read_indices() {
                Some(i) => i.into_u32().collect(),
                None => (0..pos.len() as u32).collect(),
            };
            let flat = if img.is_none() && cols.is_none() {
                let s = |x: f32| if x <= 0.0031308 { x * 12.92 } else { 1.055 * x.powf(1.0 / 2.4) - 0.055 };
                Some([s(factor[0]), s(factor[1]), s(factor[2])])
            } else {
                None
            };
            // flip the winding if the transform mirrors
            let mirrored = xf.determinant() < 0.0;
            for t in idx.chunks(3) {
                if t.len() < 3 {
                    continue;
                }
                let (a, b, c) = (base + t[0], base + t[1], base + t[2]);
                if mirrored {
                    m.add_tri(a, c, b);
                } else {
                    m.add_tri(a, b, c);
                }
                let uv = match (&uvs, img) {
                    (Some(u), Some(im)) => {
                        // glTF puts v = 0 at the top of the image
                        let g = |i: u32| glam::DVec2::new(u[i as usize][0] as f64, 1.0 - u[i as usize][1] as f64);
                        Some((im, if mirrored { [g(t[0]), g(t[2]), g(t[1])] } else { [g(t[0]), g(t[1]), g(t[2])] }))
                    }
                    _ => None,
                };
                scan.tri_uv.push(uv);
                scan.tri_rgb.push(flat);
            }
        }
    }
    if m.tris.is_empty() {
        return Err("The glTF file has no triangle meshes.".into());
    }
    if has_vrgb {
        scan.vert_rgb = Some(vrgb);
    }
    let coloured = scan.tri_uv.iter().any(|u| u.is_some()) || has_vrgb || {
        // several different flat colours count as colour too
        let mut seen: Vec<[u8; 3]> = vec![];
        for c in scan.tri_rgb.iter().flatten() {
            let u = crate::scancolor::to_u8(*c);
            if !seen.contains(&u) {
                seen.push(u);
            }
        }
        seen.len() > 1
    };
    let name = path.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
    Ok(ImportResult { objects: vec![Imported { name, mesh: m, scan: if coloured { Some(scan) } else { None } }], colors: vec![] })
}

pub fn read_stl(data: &[u8]) -> Res<Mesh> {
    let mut m = Mesh::new();
    let is_ascii = data.starts_with(b"solid") && {
        let head = String::from_utf8_lossy(&data[..data.len().min(1024)]);
        head.contains("facet")
    };
    if is_ascii {
        let text = String::from_utf8_lossy(data);
        let mut cur: Vec<DVec3> = Vec::new();
        for line in text.lines() {
            let mut it = line.split_whitespace();
            if it.next() == Some("vertex") {
                let v: Vec<f64> = it.filter_map(|x| x.parse().ok()).collect();
                if v.len() == 3 {
                    cur.push(DVec3::new(v[0], v[1], v[2]));
                }
                if cur.len() == 3 {
                    let a = m.add_vert(cur[0]);
                    let b = m.add_vert(cur[1]);
                    let c = m.add_vert(cur[2]);
                    m.add_tri(a, b, c);
                    cur.clear();
                }
            }
        }
    } else {
        if data.len() < 84 {
            return Err("STL file is too short".into());
        }
        let n = u32::from_le_bytes(data[80..84].try_into().unwrap()) as usize;
        if data.len() < 84 + n * 50 {
            return Err("STL file is truncated".into());
        }
        for i in 0..n {
            let o = 84 + i * 50 + 12;
            let f = |k: usize| f32::from_le_bytes(data[o + k * 4..o + k * 4 + 4].try_into().unwrap()) as f64;
            let a = m.add_vert(DVec3::new(f(0), f(1), f(2)));
            let b = m.add_vert(DVec3::new(f(3), f(4), f(5)));
            let c = m.add_vert(DVec3::new(f(6), f(7), f(8)));
            m.add_tri(a, b, c);
        }
    }
    m.weld(1e-5);
    Ok(m)
}

pub fn read_obj(path: &Path) -> Res<ImportResult> {
    let text = std::fs::read_to_string(path).map_err(err)?;
    let mut mtl_colors: HashMap<String, [u8; 3]> = HashMap::new();
    let mut mtl_tex: HashMap<String, usize> = HashMap::new();
    let mut scan = crate::scancolor::Source::default();
    for line in text.lines() {
        if let Some(rest) = line.strip_prefix("mtllib ") {
            if let Ok(mt) = std::fs::read_to_string(path.with_file_name(rest.trim())) {
                let mut cur = String::new();
                for l in mt.lines() {
                    let p: Vec<&str> = l.split_whitespace().collect();
                    match p.as_slice() {
                        ["newmtl", name, ..] => cur = name.to_string(),
                        ["map_Kd", ..] => {
                            // the file name is the last word (options like -s may come first)
                            let f = p[p.len() - 1];
                            if let Ok(img) = image::open(path.with_file_name(f)) {
                                scan.images.push(img.to_rgb8());
                                mtl_tex.insert(cur.clone(), scan.images.len() - 1);
                            }
                        }
                        ["Kd", r, g, b, ..] => {
                            let c = |x: &str| (x.parse::<f64>().unwrap_or(0.8).clamp(0.0, 1.0) * 255.0).round() as u8;
                            mtl_colors.insert(cur.clone(), [c(r), c(g), c(b)]);
                        }
                        _ => {}
                    }
                }
            }
        }
    }
    let mut m = Mesh::new();
    let mut colors: Vec<[u8; 3]> = Vec::new();
    let mut cur = NO_COLOR;
    let mut cur_tex: Option<usize> = None;
    let mut cur_kd: Option<[f32; 3]> = None;
    let mut vts: Vec<glam::DVec2> = vec![];
    let mut vrgb: Vec<[f32; 3]> = vec![];
    let mut has_vrgb = false;
    for line in text.lines() {
        let p: Vec<&str> = line.split_whitespace().collect();
        match p.first().copied() {
            Some("v") if p.len() >= 4 => {
                let f = |i: usize| p[i].parse::<f64>().unwrap_or(0.0);
                m.add_vert(DVec3::new(f(1), f(2), f(3)));
                // some scanners put a colour after the position: v x y z r g b
                if p.len() >= 7 {
                    has_vrgb = true;
                    vrgb.push([f(4) as f32, f(5) as f32, f(6) as f32]);
                } else {
                    vrgb.push([0.8, 0.8, 0.8]);
                }
            }
            Some("vt") if p.len() >= 3 => {
                let f = |i: usize| p[i].parse::<f64>().unwrap_or(0.0);
                vts.push(glam::DVec2::new(f(1), f(2)));
            }
            Some("usemtl") if p.len() >= 2 => {
                cur_tex = mtl_tex.get(p[1]).copied();
                cur_kd = mtl_colors.get(p[1]).map(|c| crate::scancolor::from_u8(*c));
                cur = match mtl_colors.get(p[1]) {
                    Some(c) => {
                        let idx = colors.iter().position(|x| x == c).unwrap_or_else(|| {
                            colors.push(*c);
                            colors.len() - 1
                        });
                        idx.min(250) as u8
                    }
                    None => NO_COLOR,
                };
            }
            Some("f") if p.len() >= 4 => {
                let nv = m.verts.len() as i64;
                let nt = vts.len() as i64;
                let idx: Vec<u32> = p[1..]
                    .iter()
                    .filter_map(|s| s.split('/').next()?.parse::<i64>().ok())
                    .map(|i| if i < 0 { (nv + i) as u32 } else { (i - 1) as u32 })
                    .collect();
                let tix: Vec<Option<usize>> = p[1..]
                    .iter()
                    .map(|s| s.split('/').nth(1).and_then(|t| t.parse::<i64>().ok()).map(|i| if i < 0 { (nt + i) as usize } else { (i - 1) as usize }))
                    .collect();
                for k in 1..idx.len().saturating_sub(1) {
                    m.add_tri(idx[0], idx[k], idx[k + 1]);
                    *m.colors.last_mut().unwrap() = cur;
                    let uv = match (cur_tex, tix[0], tix[k], tix[k + 1]) {
                        (Some(img), Some(a), Some(b), Some(c)) if a < vts.len() && b < vts.len() && c < vts.len() => Some((img, [vts[a], vts[b], vts[c]])),
                        _ => None,
                    };
                    scan.tri_uv.push(uv);
                    scan.tri_rgb.push(cur_kd);
                }
            }
            _ => {}
        }
    }
    if has_vrgb {
        scan.vert_rgb = Some(vrgb);
    }
    // only a real colour scan (texture or vertex colours) goes through the colour tools;
    // plain material colours keep working as before
    let scan = if scan.images.is_empty() && scan.vert_rgb.is_none() {
        m.weld(1e-5);
        None
    } else {
        scan.tri_rgb = vec![None; m.tris.len()];
        Some(scan)
    };
    let name = path.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
    Ok(ImportResult { objects: vec![Imported { name, mesh: m, scan }], colors })
}

fn parse_color(s: &str) -> Option<[u8; 3]> {
    let h = s.trim().trim_start_matches('#');
    if h.len() < 6 {
        return None;
    }
    let p = |i: usize| u8::from_str_radix(&h[i..i + 2], 16).ok();
    Some([p(0)?, p(2)?, p(4)?])
}

fn parse_transform(s: &str) -> DMat4 {
    let v: Vec<f64> = s.split_whitespace().filter_map(|x| x.parse().ok()).collect();
    if v.len() != 12 {
        return DMat4::IDENTITY;
    }
    DMat4::from_cols_array(&[v[0], v[1], v[2], 0.0, v[3], v[4], v[5], 0.0, v[6], v[7], v[8], 0.0, v[9], v[10], v[11], 1.0])
}

#[derive(Default, Clone)]
struct ModelObj {
    name: String,
    mesh: Option<Mesh>,
    tri_color: Vec<Option<[u8; 3]>>,
    tri_paint: Vec<Option<u32>>,
    obj_color: Option<[u8; 3]>,
    components: Vec<(String, String, DMat4)>, // (path, id, transform)
}

#[derive(Default)]
struct ModelFile {
    objects: HashMap<String, ModelObj>,
    groups: HashMap<String, Vec<[u8; 3]>>,
    build: Vec<(String, DMat4)>,
}

fn parse_model(xml: &str, cur_path: &str) -> Res<ModelFile> {
    use quick_xml::events::Event;
    let mut r = quick_xml::Reader::from_str(xml);
    let mut mf = ModelFile::default();
    let mut cur_obj: Option<(String, ModelObj)> = None;
    let mut cur_group: Option<String> = None;
    let attrs = |e: &quick_xml::events::BytesStart| -> HashMap<String, String> {
        e.attributes()
            .flatten()
            .map(|a| {
                let k = a.key.as_ref().to_string();
                let k = k.rsplit(':').next().unwrap().to_string();
                (k, a.normalized_value(quick_xml::XmlVersion::Implicit1_0).map(|v| v.to_string()).unwrap_or_default())
            })
            .collect()
    };
    loop {
        match r.read_event() {
            Ok(Event::Start(e)) | Ok(Event::Empty(e)) => {
                let name = e.local_name().as_ref().to_string();
                let a = attrs(&e);
                match name.as_str() {
                    "object" => {
                        let mut o = ModelObj { name: a.get("name").cloned().unwrap_or_default(), ..Default::default() };
                        if let (Some(pid), Some(pi)) = (a.get("pid"), a.get("pindex")) {
                            o.obj_color = mf.groups.get(pid).and_then(|g| g.get(pi.parse::<usize>().unwrap_or(0)).copied());
                        } else if let Some(pid) = a.get("pid") {
                            o.obj_color = mf.groups.get(pid).and_then(|g| g.first().copied());
                        }
                        cur_obj = Some((a.get("id").cloned().unwrap_or_default(), o));
                    }
                    "basematerials" | "colorgroup" => {
                        let id = a.get("id").cloned().unwrap_or_default();
                        mf.groups.insert(id.clone(), vec![]);
                        cur_group = Some(id);
                    }
                    "base" | "color" => {
                        if let Some(g) = &cur_group {
                            let c = a.get("displaycolor").or(a.get("color")).and_then(|s| parse_color(s)).unwrap_or([200, 200, 200]);
                            mf.groups.get_mut(g).unwrap().push(c);
                        }
                    }
                    "mesh" => {
                        if let Some((_, o)) = &mut cur_obj {
                            o.mesh = Some(Mesh::new());
                        }
                    }
                    "vertex" => {
                        if let Some((_, o)) = &mut cur_obj {
                            let f = |k: &str| a.get(k).and_then(|v| v.parse::<f64>().ok()).unwrap_or(0.0);
                            o.mesh.as_mut().unwrap().add_vert(DVec3::new(f("x"), f("y"), f("z")));
                        }
                    }
                    "triangle" => {
                        if let Some((_, o)) = &mut cur_obj {
                            let g = |k: &str| a.get(k).and_then(|v| v.parse::<u32>().ok()).unwrap_or(0);
                            o.mesh.as_mut().unwrap().add_tri(g("v1"), g("v2"), g("v3"));
                            let col = a.get("pid").and_then(|pid| {
                                let idx = a.get("p1").and_then(|v| v.parse::<usize>().ok()).unwrap_or(0);
                                mf.groups.get(pid).and_then(|g| g.get(idx).copied())
                            });
                            o.tri_color.push(col);
                            o.tri_paint.push(
                                a.get("paint_color").or(a.get("mmu_segmentation")).and_then(|s| decode_bambu_paint(s)).filter(|&n| n > 0),
                            );
                        }
                    }
                    "component" => {
                        if let Some((_, o)) = &mut cur_obj {
                            let path = a.get("path").cloned().unwrap_or_else(|| cur_path.to_string());
                            o.components.push((
                                path,
                                a.get("objectid").cloned().unwrap_or_default(),
                                a.get("transform").map(|t| parse_transform(t)).unwrap_or(DMat4::IDENTITY),
                            ));
                        }
                    }
                    "item" => {
                        mf.build.push((
                            a.get("objectid").cloned().unwrap_or_default(),
                            a.get("transform").map(|t| parse_transform(t)).unwrap_or(DMat4::IDENTITY),
                        ));
                    }
                    _ => {}
                }
            }
            Ok(Event::End(e)) => {
                let name = e.local_name().as_ref().to_string();
                if name == "object" {
                    if let Some((id, o)) = cur_obj.take() {
                        mf.objects.insert(id, o);
                    }
                } else if name == "basematerials" || name == "colorgroup" {
                    cur_group = None;
                }
            }
            Ok(Event::Eof) => break,
            Err(e) => return Err(format!("3MF XML error: {e}")),
            _ => {}
        }
    }
    Ok(mf)
}

pub fn read_3mf<R: Read + Seek>(reader: R) -> Res<ImportResult> {
    let mut z = zip::ZipArchive::new(reader).map_err(err)?;
    let mut files: HashMap<String, ModelFile> = HashMap::new();
    let names: Vec<String> = z.file_names().map(|s| s.to_string()).collect();
    let mut filament_colors: Vec<[u8; 3]> = Vec::new();
    let mut obj_settings: HashMap<String, (String, Option<u32>)> = HashMap::new();
    let mut part_ext: HashMap<String, u32> = HashMap::new();
    for n in &names {
        if n.ends_with(".model") {
            let mut s = String::new();
            z.by_name(n).map_err(err)?.read_to_string(&mut s).map_err(err)?;
            let key = format!("/{}", n.trim_start_matches('/'));
            files.insert(key.clone(), parse_model(&s, &key)?);
        }
        if n.ends_with("model_settings.config") {
            let mut s = String::new();
            z.by_name(n).map_err(err)?.read_to_string(&mut s).map_err(err)?;
            let (o, p) = parse_model_settings_full(&s);
            obj_settings = o;
            part_ext = p;
        }
        if n.ends_with("project_settings.config") {
            let mut s = String::new();
            z.by_name(n).map_err(err)?.read_to_string(&mut s).map_err(err)?;
            if let Ok(v) = serde_json::from_str::<Value>(&s) {
                if let Some(arr) = v["filament_colour"].as_array() {
                    filament_colors = arr.iter().filter_map(|c| c.as_str().and_then(parse_color)).collect();
                }
            }
        }
    }
    let root_key = files.keys().find(|k| k.ends_with("3D/3dmodel.model")).cloned().ok_or("no 3D/3dmodel.model in file")?;
    let mut colors: Vec<[u8; 3]> = filament_colors.clone();
    let color_idx = |c: [u8; 3], colors: &mut Vec<[u8; 3]>| -> u8 {
        if let Some(i) = colors.iter().position(|x| *x == c) {
            return i as u8;
        }
        colors.push(c);
        (colors.len() - 1).min(250) as u8
    };
    fn gather(
        files: &HashMap<String, ModelFile>,
        path: &str,
        id: &str,
        xf: DMat4,
        inherited: Option<[u8; 3]>,
        out: &mut Vec<(Mesh, Vec<Option<[u8; 3]>>, Vec<Option<u32>>, Option<[u8; 3]>)>,
        depth: u32,
        part_col: &dyn Fn(&str) -> Option<[u8; 3]>,
    ) {
        if depth > 16 {
            return;
        }
        let Some(f) = files.get(path) else { return };
        let Some(o) = f.objects.get(id) else { return };
        let col = o.obj_color.or(inherited);
        if let Some(m) = &o.mesh {
            out.push((m.transformed(&xf), o.tri_color.clone(), o.tri_paint.clone(), col));
        }
        for (p, cid, t) in &o.components {
            gather(files, p, cid, xf * *t, part_col(cid).or(col), out, depth + 1, part_col);
        }
    }
    let root = &files[&root_key];
    let mut objects = Vec::new();
    for (i, (id, xf)) in root.build.iter().enumerate() {
        let mut parts = Vec::new();
        let ext_color = obj_settings
            .get(id)
            .and_then(|(_, e)| *e)
            .and_then(|e| filament_colors.get((e as usize).wrapping_sub(1)).copied());
        let part_col = |cid: &str| part_ext.get(cid).and_then(|&e| filament_colors.get((e as usize).wrapping_sub(1)).copied());
        gather(&files, &root_key, id, *xf, ext_color, &mut parts, 0, &part_col);
        let mut mesh = Mesh::new();
        for (mut m, tc, tp, oc) in parts {
            for t in 0..m.tris.len() {
                let c = if let Some(Some(e)) = tp.get(t) {
                    let e = *e as usize;
                    if e >= 1 && e <= filament_colors.len() { Some(filament_colors[e - 1]) } else { None }
                } else {
                    tc.get(t).copied().flatten()
                };
                m.colors[t] = match c.or(oc) {
                    Some(c) => color_idx(c, &mut colors),
                    None => NO_COLOR,
                };
            }
            mesh.append(&m);
        }
        mesh.weld(1e-6);
        let name = obj_settings
            .get(id)
            .map(|x| x.0.clone())
            .or(root.objects.get(id).map(|o| o.name.clone()))
            .filter(|s| !s.is_empty())
            .unwrap_or(format!("Object {}", i + 1));
        objects.push(Imported { name, mesh, scan: None });
    }
    Ok(ImportResult { objects, colors })
}

/// object id -> (name, extruder) from Bambu's Metadata/model_settings.config
/// (object id -> (name, extruder), part/volume id -> extruder)
fn parse_model_settings_full(xml: &str) -> (HashMap<String, (String, Option<u32>)>, HashMap<String, u32>) {
    let mut parts: HashMap<String, u32> = HashMap::new();
    let mut cur_part: Option<String> = None;
    use quick_xml::events::Event;
    let mut r = quick_xml::Reader::from_str(xml);
    let mut out = HashMap::new();
    let mut cur: Option<String> = None;
    let mut depth_in_part = false;
    loop {
        match r.read_event() {
            Ok(Event::Start(e)) | Ok(Event::Empty(e)) => {
                let name = e.local_name().as_ref().to_string();
                let get = |k: &str| {
                    e.attributes().flatten().find(|a| a.key.as_ref() == k).and_then(|a| a.normalized_value(quick_xml::XmlVersion::Implicit1_0).ok().map(|v| v.to_string()))
                };
                match name.as_str() {
                    "object" => {
                        let id = get("id").unwrap_or_default();
                        out.insert(id.clone(), (String::new(), None));
                        cur = Some(id);
                    }
                    "part" => {
                        depth_in_part = true;
                        cur_part = get("id");
                    }
                    "metadata" if depth_in_part => {
                        if let (Some(pid), Some(k), Some(v)) = (&cur_part, get("key"), get("value")) {
                            if k == "extruder" {
                                if let Ok(e) = v.parse() {
                                    parts.insert(pid.clone(), e);
                                }
                            }
                        }
                    }
                    "metadata" if !depth_in_part => {
                        if let (Some(id), Some(k), Some(v)) = (&cur, get("key"), get("value")) {
                            let ent = out.get_mut(id).unwrap();
                            if k == "name" {
                                ent.0 = v;
                            } else if k == "extruder" {
                                ent.1 = v.parse().ok();
                            }
                        }
                    }
                    _ => {}
                }
            }
            Ok(Event::End(e)) => {
                let name = e.local_name().as_ref().to_string();
                if name == "part" {
                    depth_in_part = false;
                } else if name == "object" {
                    cur = None;
                }
            }
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
    }
    (out, parts)
}

pub fn import_file(path: &Path) -> Res<ImportResult> {
    let ext = path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    match ext.as_str() {
        "stl" => {
            let data = std::fs::read(path).map_err(err)?;
            let name = path.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
            Ok(ImportResult { objects: vec![Imported { name, mesh: read_stl(&data)?, scan: None }], colors: vec![] })
        }
        "obj" => read_obj(path),
        "ply" => {
            let data = std::fs::read(path).map_err(err)?;
            let name = path.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
            let (mesh, scan) = read_ply_full(&data, path.parent())?;
            Ok(ImportResult { objects: vec![Imported { name, mesh, scan: if scan.is_empty() { None } else { Some(scan) } }], colors: vec![] })
        }
        "3mf" => read_3mf(std::fs::File::open(path).map_err(err)?),
        "glb" | "gltf" => read_gltf(path),
        _ => Err(format!("Unsupported file type: .{ext} (use STL, OBJ, PLY, GLB/glTF or 3MF)")),
    }
}

// ------------------------------------------------------------------ project files

pub fn save_project(path: &Path, doc: &Document) -> Res<()> {
    let f = std::fs::File::create(path).map_err(err)?;
    let mut z = zip::ZipWriter::new(f);
    z.start_file("document.json", zip_opts()).map_err(err)?;
    serde_json::to_writer(&mut z, doc).map_err(err)?;
    z.finish().map_err(err)?;
    Ok(())
}

pub fn load_project(path: &Path) -> Res<Document> {
    let f = std::fs::File::open(path).map_err(err)?;
    let mut z = zip::ZipArchive::new(f).map_err(err)?;
    let mut s = String::new();
    z.by_name("document.json").map_err(err)?.read_to_string(&mut s).map_err(err)?;
    serde_json::from_str(&s).map_err(err)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plates_export_and_switch() {
        use crate::scene::{Kind, MeshCache, Object};
        use crate::shapes::Shape;
        let mut doc = Document::default();
        let cube = |id| Object::new(id, "Box", Kind::Shape(Shape::Box { radius: 0.0, steps: 1 }), DVec3::splat(20.0));
        doc.objects = vec![cube(1), cube(2)];
        doc.next_id = 4;
        let p = doc.add_plate();
        assert_eq!(p, 1);
        doc.move_to_plate(&[2], 1);
        assert_eq!(doc.objects.len(), 1);
        doc.switch_plate(1);
        assert_eq!(doc.objects[0].id, 2);
        doc.objects.push(cube(3));
        doc.switch_plate(0);
        assert_eq!(doc.all_objects().count(), 3);
        assert_eq!(doc.plate_doc(1).objects.len(), 2);
        // save / load keeps plates
        let back: Document = serde_json::from_str(&serde_json::to_string(&doc).unwrap()).unwrap();
        assert_eq!(back.plates[1].len(), 2);

        let mut cache = MeshCache::default();
        let plates: Vec<_> = (0..2).map(|k| collect_export(&doc.plate_doc(k), &mut cache)).collect();
        let path = std::env::temp_dir().join("roboforge_plates_test.3mf");
        write_bambu_3mf_plates(&path, &doc, &plates).unwrap();
        let mut z = zip::ZipArchive::new(std::fs::File::open(&path).unwrap()).unwrap();
        let mut cfg = String::new();
        std::io::Read::read_to_string(&mut z.by_name("Metadata/model_settings.config").unwrap(), &mut cfg).unwrap();
        assert!(cfg.contains("<metadata key=\"plater_id\" value=\"1\"/>"));
        assert!(cfg.contains("<metadata key=\"plater_id\" value=\"2\"/>"));
        assert_eq!(cfg.matches("<model_instance>").count(), 3);
        let mut model = String::new();
        std::io::Read::read_to_string(&mut z.by_name("3D/3dmodel.model").unwrap(), &mut model).unwrap();
        // the plate-2 items sit one plate width (+ gap) to the right
        assert!(model.contains(" 561 ") || model.contains(" 561."), "{}", &model[model.find("<build").unwrap()..]);
        assert_eq!(bambu_plate_origin(1, 2), (396.0, 0.0));
        assert_eq!(bambu_plate_origin(2, 3), (0.0, -384.0));
        assert_eq!(bambu_plate_origin(3, 4), (396.0, -384.0));
    }

    #[test]
    fn paint_codes_match_bambu() {
        assert_eq!(bambu_paint_code(1), "4");
        assert_eq!(bambu_paint_code(2), "8");
        assert_eq!(bambu_paint_code(3), "0C");
        assert_eq!(bambu_paint_code(4), "1C");
        assert_eq!(bambu_paint_code(16), "DC");
        assert_eq!(bambu_paint_code(18), "0FC");
        for e in 1..40 {
            assert_eq!(decode_bambu_paint(&bambu_paint_code(e)), Some(e));
        }
    }

    #[test]
    fn config_shapes() {
        let f = crate::scene::default_filaments();
        let refs: Vec<&Filament> = f.iter().take(3).collect();
        let c = bambu_project_config(&refs);
        assert_eq!(c["filament_colour"].as_array().unwrap().len(), 3);
        assert_eq!(c["filament_settings_id"].as_array().unwrap().len(), 3);
        assert_eq!(c["flush_volumes_matrix"].as_array().unwrap().len(), 18);
        assert_eq!(c["nozzle_temperature"].as_array().unwrap().len(), 9);
        assert_eq!(c["printer_settings_id"], "Bambu Lab H2C 0.4 nozzle");
    }

    #[test]
    fn each_filament_gets_its_own_preset() {
        let mut f = crate::scene::default_filaments();
        f[1].material = "Bambu PETG HF".into();
        f[2].material = "PLA".into(); // old designs
        let refs: Vec<&Filament> = f.iter().take(3).collect();
        let c = bambu_project_config(&refs);
        let ids = c["filament_settings_id"].as_array().unwrap();
        assert_eq!(ids[0], "Bambu PLA Basic @BBL H2C");
        assert_eq!(ids[1], "Bambu PETG HF @BBL H2C");
        assert_eq!(ids[2], "Bambu PLA Basic @BBL H2C");
        assert_eq!(c["filament_type"][1], "PETG");
        assert_eq!(c["filament_type"][0], "PLA");
        // nozzle temperature is per variant: 3 per filament
        let t = c["nozzle_temperature"].as_array().unwrap();
        let pla: i64 = t[0].as_str().unwrap().parse().unwrap();
        let petg: i64 = t[3].as_str().unwrap().parse().unwrap();
        assert!(petg > pla, "{pla} {petg}");
    }
}

#[cfg(test)]
mod ply_tests {
    #[test]
    fn reads_ascii_and_binary_ply() {
        let ascii = b"ply\nformat ascii 1.0\nelement vertex 4\nproperty float x\nproperty float y\nproperty float z\nproperty uchar red\nelement face 1\nproperty list uchar int vertex_indices\nend_header\n0 0 0 255\n1 0 0 255\n1 1 0 255\n0 1 0 255\n4 0 1 2 3\n";
        let m = super::read_ply(ascii).unwrap();
        assert_eq!(m.verts.len(), 4);
        assert_eq!(m.tris.len(), 2);
        let mut bin = b"ply\nformat binary_little_endian 1.0\nelement vertex 3\nproperty float x\nproperty float y\nproperty float z\nelement face 1\nproperty list uchar uint vertex_indices\nend_header\n".to_vec();
        for v in [[0f32, 0.0, 0.0], [2.0, 0.0, 0.0], [0.0, 3.0, 0.0]] {
            for c in v {
                bin.extend(c.to_le_bytes());
            }
        }
        bin.push(3);
        for i in [0u32, 1, 2] {
            bin.extend(i.to_le_bytes());
        }
        let m = super::read_ply(&bin).unwrap();
        assert_eq!(m.tris.len(), 1);
        assert_eq!(m.verts[2].y, 3.0);
        let cloud = b"ply\nformat ascii 1.0\nelement vertex 1\nproperty float x\nproperty float y\nproperty float z\nend_header\n0 0 0\n";
        assert!(super::read_ply(cloud).is_err());
    }
}

#[cfg(test)]
mod obj_texture_tests {
    #[test]
    fn textured_obj_brings_its_colours() {
        let dir = std::env::temp_dir().join(format!("rf_objtex_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let img = image::RgbImage::from_fn(8, 8, |x, _| if x < 4 { image::Rgb([200, 20, 20]) } else { image::Rgb([20, 20, 200]) });
        img.save(dir.join("scan_tex.png")).unwrap();
        std::fs::write(dir.join("scan.mtl"), "newmtl m0\nKd 1 1 1\nmap_Kd scan_tex.png\n").unwrap();
        std::fs::write(
            dir.join("scan.obj"),
            "mtllib scan.mtl\nv 0 0 0\nv 10 0 0\nv 10 10 0\nv 0 10 0\nvt 0 0\nvt 1 0\nvt 1 1\nvt 0 1\nusemtl m0\nf 1/1 2/2 3/3\nf 1/1 3/3 4/4\n",
        )
        .unwrap();
        let r = super::import_file(&dir.join("scan.obj")).unwrap();
        let ob = &r.objects[0];
        let src = ob.scan.as_ref().expect("texture read");
        assert_eq!(src.images.len(), 1);
        assert!(src.tri_uv.iter().all(|u| u.is_some()));
        let mut fil = crate::scene::Document::default().filaments;
        let (m, sc) = crate::scancolor::import(&ob.mesh, src, 4, &mut fil);
        assert!(m.tris.len() > 2);
        assert_eq!(sc.palette.colors.len(), 2, "{:?}", sc.palette.colors);
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[cfg(test)]
mod gltf_tests {
    #[test]
    fn glb_with_texture_imports_in_mm_with_colour() {
        let p = std::env::temp_dir().join(format!("rf_glb_{}.glb", std::process::id()));
        std::fs::write(&p, include_bytes!("../tests/testcube.glb")).unwrap();
        let r = super::import_file(&p).unwrap();
        let ob = &r.objects[0];
        let b = ob.mesh.bounds();
        assert!((b.size().x - 100.0).abs() < 0.01 && (b.size().z - 100.0).abs() < 0.01, "{:?}", b);
        let src = ob.scan.as_ref().expect("texture colour");
        let mut fil = crate::scene::Document::default().filaments;
        let (_, sc) = crate::scancolor::import(&ob.mesh, src, 4, &mut fil);
        assert_eq!(sc.palette.colors.len(), 2, "{:?}", sc.palette.colors);
        let _ = std::fs::remove_file(&p);
    }
}
