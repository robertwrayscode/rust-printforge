//! Import a model straight from a web link: a direct STL/3MF/OBJ link, a zip of them,
//! or a Thingiverse "thing" page.

use std::io::Read;
use std::time::Duration;

/// Downloaded model files: (file name, bytes).
pub type Files = Vec<(String, Vec<u8>)>;

const MODEL_EXTS: [&str; 5] = ["stl", "3mf", "obj", "ply", "glb"];

/// Where to actually download from, for pages we know.
pub fn download_url(url: &str) -> Result<String, String> {
    let u = url.trim();
    if u.is_empty() {
        return Err("Paste a link first.".into());
    }
    let u = if u.starts_with("http://") || u.starts_with("https://") { u.to_string() } else { format!("https://{u}") };
    if let Some(i) = u.find("thing:") {
        let id: String = u[i + 6..].chars().take_while(|c| c.is_ascii_digit()).collect();
        if !id.is_empty() {
            return Ok(format!("https://www.thingiverse.com/thing:{id}/zip"));
        }
    }
    if u.contains("printables.com/model/") && !u.contains("files.printables.com") {
        return Err("Printables needs a sign-in to download from the model page. On the page, open Files, right-click a file's download button, choose Copy link, and paste that link here.".into());
    }
    if u.contains("makerworld.com") {
        return Err("MakerWorld only allows downloads after signing in. Download the file in your browser, then use File → Import.".into());
    }
    Ok(u)
}

fn kind_of(name: &str, bytes: &[u8]) -> Option<&'static str> {
    let lower = name.to_lowercase();
    for e in MODEL_EXTS {
        if lower.ends_with(&format!(".{e}")) {
            return Some(e);
        }
    }
    if bytes.starts_with(b"glTF") {
        return Some("glb");
    }
    if bytes.starts_with(b"ply") {
        return Some("ply");
    }
    if bytes.starts_with(b"PK") {
        return Some("zip");
    }
    if bytes.starts_with(b"solid") {
        return Some("stl");
    }
    if bytes.len() > 84 {
        let n = u32::from_le_bytes([bytes[80], bytes[81], bytes[82], bytes[83]]) as usize;
        if 84 + n * 50 == bytes.len() {
            return Some("stl");
        }
    }
    if bytes.starts_with(b"v ") || bytes.starts_with(b"# ") || bytes.windows(3).take(2000).any(|w| w == b"\nv ") {
        return Some("obj");
    }
    None
}

/// Model files inside a zip (a 3MF is itself a zip, so it's kept whole).
fn unzip(name: &str, bytes: Vec<u8>) -> Result<Files, String> {
    let mut z = zip::ZipArchive::new(std::io::Cursor::new(&bytes)).map_err(|e| format!("The download isn't a model or a zip: {e}"))?;
    if z.by_name("3D/3dmodel.model").is_ok() {
        let n = if name.to_lowercase().ends_with(".3mf") { name.to_string() } else { "model.3mf".to_string() };
        return Ok(vec![(n, bytes)]);
    }
    let mut out = vec![];
    for i in 0..z.len() {
        let mut f = z.by_index(i).map_err(|e| e.to_string())?;
        let fname = f.name().rsplit('/').next().unwrap_or("").to_string();
        let lower = fname.to_lowercase();
        if MODEL_EXTS.iter().any(|e| lower.ends_with(&format!(".{e}"))) && !f.is_dir() {
            let mut b = vec![];
            f.read_to_end(&mut b).map_err(|e| e.to_string())?;
            out.push((fname, b));
        }
    }
    if out.is_empty() {
        return Err("That zip has no STL, 3MF or OBJ files in it.".into());
    }
    Ok(out)
}

/// Download the model file(s) behind a link.
pub fn fetch(url: &str) -> Result<Files, String> {
    let dl = download_url(url)?;
    let agent = ureq::Agent::config_builder().timeout_global(Some(Duration::from_secs(120))).http_status_as_error(false).build().new_agent();
    let mut resp = agent
        .get(&dl)
        .header("User-Agent", "Mozilla/5.0 (RoboForge 3D designer)")
        .call()
        .map_err(|e| format!("Couldn't reach that link: {e}"))?;
    let status = resp.status().as_u16();
    if status == 401 || status == 403 {
        return Err("That site wants you to sign in before downloading. Download it in your browser, then use File → Import.".into());
    }
    if status >= 400 {
        return Err(format!("The site answered with an error ({status}). Check the link."));
    }
    let disp = resp.headers().get("content-disposition").and_then(|v| v.to_str().ok()).unwrap_or("").to_string();
    let bytes = resp.body_mut().with_config().limit(300 * 1024 * 1024).read_to_vec().map_err(|e| format!("Download failed: {e}"))?;
    let mut name = disp
        .split("filename=")
        .nth(1)
        .map(|s| s.trim_matches(|c| c == '"' || c == ';' || c == ' ').to_string())
        .unwrap_or_else(|| dl.split('?').next().unwrap_or("").rsplit('/').next().unwrap_or("model").to_string());
    if name.is_empty() {
        name = "model".into();
    }
    if bytes.starts_with(b"<!DOCTYPE") || bytes.starts_with(b"<html") || bytes.starts_with(b"<!doctype") {
        return Err("That link opens a web page, not a model file. Use the link from the file's download button.".into());
    }
    match kind_of(&name, &bytes) {
        Some("zip") => unzip(&name, bytes),
        Some(e) => {
            if !name.to_lowercase().ends_with(&format!(".{e}")) {
                name = format!("{name}.{e}");
            }
            Ok(vec![(name, bytes)])
        }
        None => Err("That download doesn't look like an STL, 3MF or OBJ file.".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn links() {
        assert_eq!(download_url("https://www.thingiverse.com/thing:1565405").unwrap(), "https://www.thingiverse.com/thing:1565405/zip");
        assert_eq!(download_url("thingiverse.com/thing:42/files").unwrap(), "https://www.thingiverse.com/thing:42/zip");
        assert!(download_url("https://www.printables.com/model/123-cat").is_err());
        assert_eq!(download_url("https://files.printables.com/media/prints/1/stl/cat.stl").unwrap(), "https://files.printables.com/media/prints/1/stl/cat.stl");
    }

    #[test]
    fn sniffing() {
        assert_eq!(kind_of("x", b"solid cube\n"), Some("stl"));
        let mut bin = vec![0u8; 84 + 50];
        bin[80] = 1;
        assert_eq!(kind_of("download", &bin), Some("stl"));
        assert_eq!(kind_of("a.OBJ", b"whatever"), Some("obj"));
    }
}
