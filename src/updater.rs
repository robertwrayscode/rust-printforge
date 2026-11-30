//! Updating RoboForge in place from its GitHub Releases.
//!
//! Every passing build of main is published as a release named `v<version>` with a Windows
//! zip (`RoboForge/RoboForge.exe`) and a Mac zip (`RoboForge.app`). The app checks the
//! latest release, downloads the zip for this computer, unpacks it next to the running copy
//! and swaps it in; the new version runs after a restart.

use std::path::{Path, PathBuf};
use std::time::Duration;

const LATEST: &str = "https://api.github.com/repos/robertwrayscode/rust-printforge/releases/latest";
pub const RELEASES_PAGE: &str = "https://github.com/robertwrayscode/rust-printforge/releases";

#[derive(Clone, Debug)]
pub struct Release {
    pub version: String,
    /// what's new (the changelog section)
    pub notes: String,
    /// download for this computer
    pub url: String,
    pub size: u64,
}

pub fn current() -> String {
    // ROBOFORGE_PRETEND_VERSION lets the update bar be tried out from a newer build
    std::env::var("ROBOFORGE_PRETEND_VERSION").unwrap_or_else(|_| env!("CARGO_PKG_VERSION").to_string())
}

/// "1.24.0" -> [1, 24, 0]
fn parts(v: &str) -> Vec<u64> {
    v.trim_start_matches('v').split(['.', '-']).map(|p| p.parse().unwrap_or(0)).collect()
}

/// Is version `a` newer than `b`?
pub fn newer(a: &str, b: &str) -> bool {
    let (x, y) = (parts(a), parts(b));
    for i in 0..x.len().max(y.len()) {
        let (p, q) = (x.get(i).copied().unwrap_or(0), y.get(i).copied().unwrap_or(0));
        if p != q {
            return p > q;
        }
    }
    false
}

/// The name of the download that suits this computer.
fn asset_suffix() -> Option<&'static str> {
    if std::env::var_os("ROBOFORGE_PRETEND_VERSION").is_some() && !cfg!(windows) && !cfg!(target_os = "macos") {
        // trying out the update bar on Linux: look for the Windows download
        return Some("windows-x64.zip");
    }
    if cfg!(windows) {
        Some("windows-x64.zip")
    } else if cfg!(target_os = "macos") {
        Some("macos-universal.zip")
    } else {
        None
    }
}

fn agent(secs: u64) -> ureq::Agent {
    ureq::Agent::config_builder().tls_config(ureq::tls::TlsConfig::builder().root_certs(ureq::tls::RootCerts::PlatformVerifier).build()).timeout_global(Some(Duration::from_secs(secs))).http_status_as_error(false).build().new_agent()
}

/// The latest release, if it's newer than this copy and has a download for this computer.
pub fn check() -> Result<Option<Release>, String> {
    let mut resp = agent(20)
        .get(LATEST)
        .header("User-Agent", "RoboForge updater")
        .header("Accept", "application/vnd.github+json")
        .call()
        .map_err(|e| format!("Couldn't reach GitHub to check for updates ({e})."))?;
    let code = resp.status().as_u16();
    if code == 404 {
        return Ok(None);
    }
    if code >= 400 {
        return Err(format!("GitHub answered {code} when checking for updates. Try again later."));
    }
    let body = resp.body_mut().read_to_string().map_err(|e| e.to_string())?;
    parse_latest(&body, &current())
}

fn parse_latest(body: &str, have: &str) -> Result<Option<Release>, String> {
    let j: serde_json::Value = serde_json::from_str(body).map_err(|e| format!("Couldn't read the update information: {e}"))?;
    let version = j["tag_name"].as_str().unwrap_or("").trim_start_matches('v').to_string();
    if version.is_empty() || !newer(&version, have) {
        return Ok(None);
    }
    let Some(suffix) = asset_suffix() else { return Ok(None) };
    let asset = j["assets"].as_array().and_then(|a| a.iter().find(|x| x["name"].as_str().map(|n| n.ends_with(suffix)).unwrap_or(false)));
    let Some(asset) = asset else { return Ok(None) };
    Ok(Some(Release {
        version,
        notes: j["body"].as_str().unwrap_or("").trim().to_string(),
        url: asset["browser_download_url"].as_str().unwrap_or("").to_string(),
        size: asset["size"].as_u64().unwrap_or(0),
    }))
}

/// What gets replaced: the .exe on Windows, the whole RoboForge.app on a Mac.
fn install_target() -> Result<PathBuf, String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let exe = exe.canonicalize().unwrap_or(exe);
    if cfg!(target_os = "macos") {
        // …/RoboForge.app/Contents/MacOS/RoboForge
        let app = exe.ancestors().nth(3).map(Path::to_path_buf).filter(|p| p.extension().map(|e| e == "app").unwrap_or(false));
        app.ok_or_else(|| "RoboForge isn't running from its .app, so it can't update itself. Download the new version from the Releases page instead.".to_string())
    } else {
        Ok(exe)
    }
}

/// Download and swap in `rel`. `progress(done, total)` reports the download.
pub fn install(rel: &Release, progress: &dyn Fn(u64, u64)) -> Result<(), String> {
    use std::io::Read;
    let target = install_target()?;
    let parent = target.parent().ok_or("No folder to update into.")?.to_path_buf();
    // unpack next to the running copy, so the final swap is a rename on the same drive
    let work = parent.join(format!(".roboforge-update-{}", rel.version));
    let _ = std::fs::remove_dir_all(&work);
    std::fs::create_dir_all(&work).map_err(|e| {
        format!("Couldn't write to {} to update ({e}). Move RoboForge to a folder you can write to, or download the new version from the Releases page.", parent.display())
    })?;
    let result = (|| -> Result<(), String> {
        let mut resp = agent(900).get(&rel.url).header("User-Agent", "RoboForge updater").call().map_err(|e| format!("Download failed: {e}"))?;
        if resp.status().as_u16() >= 400 {
            return Err(format!("Download failed (GitHub answered {}).", resp.status().as_u16()));
        }
        let mut body = resp.body_mut().with_config().limit(500 * 1024 * 1024).reader();
        let mut bytes = Vec::with_capacity(rel.size as usize);
        let mut buf = vec![0u8; 256 * 1024];
        loop {
            let n = body.read(&mut buf).map_err(|e| format!("Download failed: {e}"))?;
            if n == 0 {
                break;
            }
            bytes.extend_from_slice(&buf[..n]);
            progress(bytes.len() as u64, rel.size);
        }
        unzip(&bytes, &work)?;
        let new = if cfg!(target_os = "macos") { work.join("RoboForge.app") } else { work.join("RoboForge").join("RoboForge.exe") };
        if !new.exists() {
            return Err("The download didn't contain RoboForge.".into());
        }
        swap(&target, &new)
    })();
    let _ = std::fs::remove_dir_all(&work);
    result
}

fn unzip(bytes: &[u8], dir: &Path) -> Result<(), String> {
    let mut z = zip::ZipArchive::new(std::io::Cursor::new(bytes)).map_err(|e| format!("The download is damaged: {e}"))?;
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
        let mut f = std::fs::File::create(&out).map_err(|e| e.to_string())?;
        std::io::copy(&mut e, &mut f).map_err(|e| e.to_string())?;
        #[cfg(unix)]
        if let Some(mode) = e.unix_mode() {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(&out, std::fs::Permissions::from_mode(mode & 0o7777));
        }
    }
    Ok(())
}

/// The name the old copy is moved to while the new one takes its place.
fn old_name(target: &Path) -> PathBuf {
    let name = target.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    target.with_file_name(format!(".{name}.old"))
}

fn swap(target: &Path, new: &Path) -> Result<(), String> {
    let old = old_name(target);
    let _ = std::fs::remove_dir_all(&old);
    let _ = std::fs::remove_file(&old);
    // a running .exe can be renamed (not deleted) on Windows; a running .app can be moved
    std::fs::rename(target, &old).map_err(|e| format!("Couldn't replace RoboForge ({e})."))?;
    if let Err(e) = std::fs::rename(new, target) {
        let _ = std::fs::rename(&old, target);
        return Err(format!("Couldn't put the new version in place ({e})."));
    }
    #[cfg(target_os = "macos")]
    {
        // downloaded by the app itself, so there's normally no quarantine flag; clear any
        let _ = std::process::Command::new("xattr").args(["-dr", "com.apple.quarantine"]).arg(target).status();
    }
    Ok(())
}

/// Start the newly installed copy, then quit this one.
pub fn restart() -> Result<(), String> {
    let target = install_target()?;
    if cfg!(target_os = "macos") {
        std::process::Command::new("open").arg("-n").arg(&target).spawn().map_err(|e| e.to_string())?;
    } else {
        std::process::Command::new(&target).spawn().map_err(|e| e.to_string())?;
    }
    std::process::exit(0);
}

/// Clear away the old copy left by the last update.
pub fn tidy_after_update() {
    if let Ok(t) = install_target() {
        let old = old_name(&t);
        let _ = std::fs::remove_dir_all(&old);
        let _ = std::fs::remove_file(&old);
    }
}

/// Whether to look for updates when RoboForge starts (on unless turned off).
pub fn auto_check() -> bool {
    crate::settings::get("update_check").first().map(|v| v != "off").unwrap_or(true)
}

pub fn set_auto_check(on: bool) {
    crate::settings::set("update_check", &[if on { "on" } else { "off" }.to_string()]);
}

/// A version the user chose to skip.
pub fn skipped() -> Option<String> {
    crate::settings::get("update_skip").first().cloned()
}

pub fn skip(v: &str) {
    crate::settings::set("update_skip", &[v.to_string()]);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_compare_by_number() {
        assert!(newer("1.25.0", "1.24.0"));
        assert!(newer("1.24.10", "1.24.9"));
        assert!(newer("v2.0", "1.99.99"));
        assert!(!newer("1.24.0", "1.24.0"));
        assert!(!newer("1.23.5", "1.24.0"));
    }

    #[test]
    fn reads_the_latest_release() {
        let body = r#"{"tag_name":"v9.1.0","body":"- New things","assets":[
            {"name":"RoboForge-9.1.0-windows-x64.zip","browser_download_url":"https://example.com/w.zip","size":10},
            {"name":"RoboForge-9.1.0-macos-universal.zip","browser_download_url":"https://example.com/m.zip","size":20}]}"#;
        let r = parse_latest(body, "1.24.0").unwrap();
        if asset_suffix().is_some() {
            let r = r.unwrap();
            assert_eq!(r.version, "9.1.0");
            assert_eq!(r.notes, "- New things");
            assert!(r.url.ends_with(if cfg!(windows) { "w.zip" } else { "m.zip" }));
        } else {
            assert!(r.is_none());
        }
        // nothing newer
        assert!(parse_latest(body, "9.1.0").unwrap().is_none());
    }

    #[test]
    fn unzips_and_swaps_in_place() {
        use std::io::Write;
        let tmp = std::env::temp_dir().join(format!("rf-upd-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();
        let mut buf = std::io::Cursor::new(vec![]);
        {
            let mut w = zip::ZipWriter::new(&mut buf);
            let o = zip::write::SimpleFileOptions::default().unix_permissions(0o755);
            w.start_file("RoboForge/RoboForge.exe", o).unwrap();
            w.write_all(b"new").unwrap();
            w.finish().unwrap();
        }
        let work = tmp.join("work");
        unzip(buf.get_ref(), &work).unwrap();
        let target = tmp.join("RoboForge.exe");
        std::fs::write(&target, b"old").unwrap();
        swap(&target, &work.join("RoboForge/RoboForge.exe")).unwrap();
        assert_eq!(std::fs::read(&target).unwrap(), b"new");
        assert_eq!(std::fs::read(old_name(&target)).unwrap(), b"old");
        let _ = std::fs::remove_dir_all(&tmp);
    }
}
