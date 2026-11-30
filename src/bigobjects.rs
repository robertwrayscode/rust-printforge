//! The "Big objects" shelf: free sample models to try Big print with (downloaded the first
//! time they're used), plus the user's own big scans, each kept in its own folder with its
//! texture files so the colour comes along.

use std::path::{Path, PathBuf};
use std::time::Duration;

pub struct Builtin {
    pub key: &'static str,
    pub name: &'static str,
    pub url: &'static str,
    /// longest side to scale it to when added (mm)
    pub size_mm: f64,
    pub credit: &'static str,
    pub thumb: &'static [u8],
}

const KHRONOS: &str = "https://raw.githubusercontent.com/KhronosGroup/glTF-Sample-Assets/main/Models/";

pub const BUILTIN: &[Builtin] = &[
    Builtin { key: "avocado", name: "Giant avocado", url: "Avocado/glTF-Binary/Avocado.glb", size_mm: 400.0, credit: "Avocado by Microsoft, CC0 (Khronos glTF sample models)", thumb: include_bytes!("../assets/bigobjects/avocado.png") },
    Builtin { key: "barramundifish", name: "Barramundi fish", url: "BarramundiFish/glTF-Binary/BarramundiFish.glb", size_mm: 700.0, credit: "Barramundi Fish by Microsoft, CC0 (Khronos glTF sample models)", thumb: include_bytes!("../assets/bigobjects/barramundifish.png") },
    Builtin { key: "waterbottle", name: "Water bottle", url: "WaterBottle/glTF-Binary/WaterBottle.glb", size_mm: 500.0, credit: "Water Bottle by Microsoft, CC0 (Khronos glTF sample models)", thumb: include_bytes!("../assets/bigobjects/waterbottle.png") },
    Builtin { key: "lantern", name: "Street lantern", url: "Lantern/glTF-Binary/Lantern.glb", size_mm: 900.0, credit: "Lantern by sbtron and Frank Galligan, CC0 (Khronos glTF sample models)", thumb: include_bytes!("../assets/bigobjects/lantern.png") },
];

pub fn folder() -> Option<PathBuf> {
    let d = crate::settings::dir()?.join("Big objects");
    std::fs::create_dir_all(&d).ok()?;
    Some(d)
}

/// Where a sample model is kept once downloaded.
pub fn builtin_path(i: usize) -> Option<PathBuf> {
    let b = BUILTIN.get(i)?;
    Some(folder()?.join(format!("_{}", b.key)).join(format!("{}.glb", b.key)))
}

pub fn builtin_cached(i: usize) -> Option<PathBuf> {
    builtin_path(i).filter(|p| p.exists())
}

/// Download a sample model (once) and return its file.
pub fn fetch_builtin(i: usize) -> Result<PathBuf, String> {
    let b = BUILTIN.get(i).ok_or("No such model")?;
    let p = builtin_path(i).ok_or("Couldn't find the settings folder")?;
    if p.exists() {
        return Ok(p);
    }
    let agent = ureq::Agent::config_builder().tls_config(ureq::tls::TlsConfig::builder().root_certs(ureq::tls::RootCerts::PlatformVerifier).build()).timeout_global(Some(Duration::from_secs(300))).http_status_as_error(false).build().new_agent();
    let mut resp = agent.get(&format!("{KHRONOS}{}", b.url)).header("User-Agent", "RoboForge 3D designer").call().map_err(|e| format!("Couldn't download {}: {e}", b.name))?;
    if resp.status().as_u16() >= 400 {
        return Err(format!("Couldn't download {} (the site answered {}).", b.name, resp.status().as_u16()));
    }
    let bytes = resp.body_mut().with_config().limit(200 * 1024 * 1024).read_to_vec().map_err(|e| format!("Download failed: {e}"))?;
    if !bytes.starts_with(b"glTF") {
        return Err(format!("The download for {} wasn't a model file.", b.name));
    }
    std::fs::create_dir_all(p.parent().unwrap()).map_err(|e| e.to_string())?;
    std::fs::write(&p, bytes).map_err(|e| e.to_string())?;
    Ok(p)
}

/// One of the user's own big objects.
#[derive(Clone, Debug)]
pub struct Item {
    pub name: String,
    pub dir: PathBuf,
    pub file: PathBuf,
}

impl Item {
    pub fn thumb_path(&self) -> PathBuf {
        self.dir.join("thumb.png")
    }
}

const MODEL_EXTS: [&str; 6] = ["glb", "gltf", "obj", "ply", "stl", "3mf"];

fn is_model(p: &Path) -> bool {
    p.extension().map(|e| MODEL_EXTS.contains(&e.to_string_lossy().to_lowercase().as_str())).unwrap_or(false)
}

/// The user's big objects, newest first.
pub fn list() -> Vec<Item> {
    let Some(root) = folder() else { return vec![] };
    let mut out: Vec<(std::time::SystemTime, Item)> = vec![];
    for e in std::fs::read_dir(&root).into_iter().flatten().flatten() {
        let dir = e.path();
        let name = e.file_name().to_string_lossy().to_string();
        if !dir.is_dir() || name.starts_with('_') {
            continue;
        }
        let Some(file) = main_model(&dir) else { continue };
        let t = e.metadata().and_then(|m| m.modified()).unwrap_or(std::time::UNIX_EPOCH);
        out.push((t, Item { name, dir, file }));
    }
    out.sort_by(|a, b| b.0.cmp(&a.0));
    out.into_iter().map(|x| x.1).collect()
}

/// The model file in a folder (the biggest one, if there are several).
fn main_model(dir: &Path) -> Option<PathBuf> {
    let mut best: Option<(u64, PathBuf)> = None;
    for e in walk(dir) {
        if is_model(&e) {
            let n = std::fs::metadata(&e).map(|m| m.len()).unwrap_or(0);
            if best.as_ref().map(|b| n > b.0).unwrap_or(true) {
                best = Some((n, e));
            }
        }
    }
    best.map(|b| b.1)
}

fn walk(dir: &Path) -> Vec<PathBuf> {
    let mut out = vec![];
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        for e in std::fs::read_dir(&d).into_iter().flatten().flatten() {
            let p = e.path();
            if p.is_dir() {
                stack.push(p);
            } else {
                out.push(p);
            }
        }
    }
    out
}

fn unique_dir(name: &str) -> Result<PathBuf, String> {
    let root = folder().ok_or("Couldn't find the settings folder")?;
    let clean: String = name.chars().map(|c| if c.is_alphanumeric() || c == ' ' || c == '-' || c == '_' { c } else { '_' }).collect();
    let clean = clean.trim().trim_start_matches('_').to_string();
    let clean = if clean.is_empty() { "Big object".to_string() } else { clean };
    let mut d = root.join(&clean);
    let mut n = 2;
    while d.exists() {
        d = root.join(format!("{clean} {n}"));
        n += 1;
    }
    std::fs::create_dir_all(&d).map_err(|e| e.to_string())?;
    Ok(d)
}

/// Add a model to the shelf: a zip (everything in it is kept, so textures come along), or a
/// model file plus the material and texture files it uses.
pub fn add(src: &Path) -> Result<Item, String> {
    let stem = src.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "Big object".into());
    let ext = src.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    let dir = unique_dir(&stem)?;
    let res = (|| -> Result<(), String> {
        if ext == "zip" {
            let f = std::fs::File::open(src).map_err(|e| e.to_string())?;
            let mut z = zip::ZipArchive::new(f).map_err(|e| format!("Couldn't open the zip: {e}"))?;
            for i in 0..z.len() {
                let mut e = z.by_index(i).map_err(|e| e.to_string())?;
                let Some(rel) = e.enclosed_name() else { continue };
                let out = dir.join(rel);
                if e.is_dir() {
                    std::fs::create_dir_all(&out).map_err(|e| e.to_string())?;
                    continue;
                }
                if let Some(p) = out.parent() {
                    std::fs::create_dir_all(p).map_err(|e| e.to_string())?;
                }
                let mut w = std::fs::File::create(&out).map_err(|e| e.to_string())?;
                std::io::copy(&mut e, &mut w).map_err(|e| e.to_string())?;
            }
        } else if is_model(src) {
            let parent = src.parent().unwrap_or(Path::new("."));
            let mut files = vec![src.to_path_buf()];
            if ext == "obj" {
                // its material files and the pictures they use
                let text = std::fs::read_to_string(src).unwrap_or_default();
                for l in text.lines().filter_map(|l| l.strip_prefix("mtllib ")) {
                    let mtl = parent.join(l.trim());
                    if let Ok(mt) = std::fs::read_to_string(&mtl) {
                        for m in mt.lines() {
                            let w: Vec<&str> = m.split_whitespace().collect();
                            if w.first().map(|x| x.starts_with("map_")).unwrap_or(false) && w.len() >= 2 {
                                files.push(parent.join(w[w.len() - 1]));
                            }
                        }
                    }
                    files.push(mtl);
                }
            } else if ext == "gltf" {
                // separate .bin and picture files sit beside a .gltf
                for e in std::fs::read_dir(parent).into_iter().flatten().flatten() {
                    let p = e.path();
                    let x = p.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
                    if ["bin", "png", "jpg", "jpeg"].contains(&x.as_str()) {
                        files.push(p);
                    }
                }
            } else if ext == "ply" {
                // a texture named in the header
                if let Ok(data) = std::fs::read(src) {
                    let head = String::from_utf8_lossy(&data[..data.len().min(4096)]).to_string();
                    for l in head.lines() {
                        let w: Vec<&str> = l.split_whitespace().collect();
                        if w.len() >= 3 && w[1].eq_ignore_ascii_case("texturefile") {
                            files.push(parent.join(w[2..].join(" ")));
                        }
                    }
                }
            }
            for f in files {
                if f.exists() {
                    let to = dir.join(f.file_name().unwrap_or_default());
                    std::fs::copy(&f, &to).map_err(|e| format!("Couldn't copy {}: {e}", f.display()))?;
                }
            }
        } else {
            return Err("Pick a zip, or a GLB, OBJ, PLY, STL or 3MF file.".into());
        }
        Ok(())
    })();
    if let Err(e) = res {
        let _ = std::fs::remove_dir_all(&dir);
        return Err(e);
    }
    let Some(file) = main_model(&dir) else {
        let _ = std::fs::remove_dir_all(&dir);
        return Err("There's no 3D model in that file.".into());
    };
    let name = dir.file_name().unwrap().to_string_lossy().to_string();
    Ok(Item { name, dir, file })
}

pub fn delete(it: &Item) -> Result<(), String> {
    std::fs::remove_dir_all(&it.dir).map_err(|e| e.to_string())
}

pub fn rename(it: &Item, new: &str) -> Result<Item, String> {
    let new = new.trim();
    if new.is_empty() || new.starts_with('_') || new.contains(['/', '\\']) {
        return Err("That name can't be used.".into());
    }
    let to = it.dir.parent().unwrap().join(new);
    if to.exists() {
        return Err(format!("There's already a big object called {new}."));
    }
    std::fs::rename(&it.dir, &to).map_err(|e| e.to_string())?;
    let file = to.join(it.file.strip_prefix(&it.dir).unwrap_or(&it.file));
    Ok(Item { name: new.to_string(), dir: to, file })
}
