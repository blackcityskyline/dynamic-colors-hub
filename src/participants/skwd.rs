//! skwd-wall shows the wallpaper itself and reports it in `outputs.json`.
//! The hub places the image per output and feeds the scheme files.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use dch::{config, palette::Palette, store};

use super::Observation;
use crate::Parsed;

pub fn observe(
    shell: &str,
    parsed: &Parsed,
    canonical: Option<&Palette>,
) -> Result<Observation, String> {
    // skwd has no event payload, so it is read from its own output map.
    let participant = config::load()?.participant(shell);
    let dir = parsed
        .dir
        .clone()
        .or_else(|| participant.dir.as_deref().map(config::expand))
        .unwrap_or_else(|| store::applied_dir(shell));
    let outputs_path = dir.join("outputs.json");
    let outputs: serde_json::Value = fs::read_to_string(&outputs_path)
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default();
    let map = outputs.as_object();
    let output = parsed
        .output
        .clone()
        .or_else(|| canonical.and_then(|c| c.source.output.clone()))
        .or_else(|| match map {
            Some(map) if map.len() == 1 => map.keys().next().cloned(),
            _ => None,
        });
    let Some(output) = output else {
        return Ok((None, None, None));
    };
    let wallpaper = map
        .and_then(|map| map.get(&output))
        .and_then(|entry| entry.get("path"))
        .and_then(serde_json::Value::as_str)
        .map(str::to_string);
    let applied_at = fs::metadata(&outputs_path)
        .ok()
        .and_then(|m| m.modified().ok());
    Ok((wallpaper, Some(output), applied_at))
}

fn record_path() -> PathBuf {
    store::applied_dir("skwd").join("dch-wallpaper")
}

fn recorded() -> Option<String> {
    fs::read_to_string(record_path())
        .ok()
        .map(|text| text.trim().to_string())
        .filter(|text| !text.is_empty())
}

/// skwd rewrites outputs.json both when it applies a new wallpaper and when it
/// restores the old one on start, so mtime cannot tell them apart. The hub
/// records the last wallpaper it saw skwd showing; a restore reproduces it, a
/// user change does not. No record means the first real change: it is a claim.
pub fn restored_old(wallpaper: &str) -> bool {
    recorded().map(|last| last == wallpaper).unwrap_or(false)
}

fn record_wallpaper(wallpaper: &str) {
    let _ = store::write_file(&record_path(), wallpaper);
}

pub fn sync_wallpaper(palette: &Palette, dir: &Path) -> (Vec<String>, bool) {
    let Some(raw) = &palette.source.wallpaper else {
        return (Vec::new(), false);
    };
    let wallpaper = config::expand(raw).display().to_string();
    let outputs_path = dir.join("outputs.json");
    let outputs: serde_json::Value = fs::read_to_string(&outputs_path)
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default();
    let output = match &palette.source.output {
        Some(name) => name.clone(),
        None => match outputs.as_object() {
            Some(map) if map.len() == 1 => map.keys().next().cloned().unwrap_or_default(),
            _ => {
                return (
                    vec![format!(
                        "wallpaper  skipped: no --output to place {wallpaper} on skwd"
                    )],
                    false,
                )
            }
        },
    };
    let current = outputs
        .get(&output)
        .and_then(|entry| entry.get("path"))
        .and_then(serde_json::Value::as_str)
        .unwrap_or_default();
    if current == wallpaper {
        record_wallpaper(&wallpaper);
        return (vec![format!("wallpaper  already {wallpaper}")], false);
    }
    // A daemon that is not running would fail every retry; say so once instead
    // of spending the whole retry budget on it.
    let alive = Command::new("skwd-helm")
        .args(["current", "--json"])
        .output()
        .map(|out| out.status.success())
        .unwrap_or(false);
    if !alive {
        return (
            vec![format!(
                "wallpaper  skipped: skwd is not reachable, {wallpaper} not placed"
            )],
            false,
        );
    }
    // skwd's static renderer can refuse to come up ("did not become ready and
    // remain alive") while the output is still handing over, and the same apply
    // succeeds seconds later. Retry until the output reports the wallpaper, not
    // just until an exit code says success: the daemon can accept the command
    // and still show the old image.
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
    let mut error = String::new();
    loop {
        match Command::new("skwd-helm")
            .args(["apply", &wallpaper, "-o", &output])
            .output()
        {
            Ok(out) if out.status.success() => error.clear(),
            Ok(out) => error = String::from_utf8_lossy(&out.stderr).trim().to_string(),
            Err(e) => error = format!("skwd-helm: {e}"),
        }
        if settled(&outputs_path, &output, &wallpaper) {
            // The daemon writes outputs.json before it finishes the theme pass.
            // Wait for that pass, then the artifacts overwrite it.
            wait_theme_pass(dir, &outputs_path);
            record_wallpaper(&wallpaper);
            return (vec![format!("wallpaper  {wallpaper} ({output})")], true);
        }
        if std::time::Instant::now() >= deadline {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(900));
    }
    (
        vec![format!(
            "wallpaper  ERROR: skwd did not report {wallpaper} on {output}{}",
            if error.is_empty() {
                String::new()
            } else {
                format!(": {error}")
            }
        )],
        false,
    )
}

/// The wallpaper skwd's state file reports for one output.
fn reports(outputs_path: &Path, output: &str) -> Option<String> {
    fs::read_to_string(outputs_path)
        .ok()
        .and_then(|text| serde_json::from_str::<serde_json::Value>(&text).ok())
        .and_then(|value| {
            value
                .get(output)
                .and_then(|entry| entry.get("path"))
                .and_then(serde_json::Value::as_str)
                .map(str::to_string)
        })
}

/// Whether skwd really holds this wallpaper, not just wrote it optimistically.
/// A failed transition leaves the new path in outputs.json for a moment before
/// the daemon rolls it back, so one read can pass on a broken apply.
fn settled(outputs_path: &Path, output: &str, wallpaper: &str) -> bool {
    std::thread::sleep(std::time::Duration::from_millis(400));
    if reports(outputs_path, output).as_deref() != Some(wallpaper) {
        return false;
    }
    std::thread::sleep(std::time::Duration::from_millis(300));
    reports(outputs_path, output).as_deref() == Some(wallpaper)
}

/// Wait until skwd's theme stage has written the scheme for the apply that
/// just landed. outputs.json is written first; scheme.json after the theme
/// pass, with the new palette.
pub fn wait_theme_pass(dir: &Path, outputs_path: &Path) {
    let applied_at = fs::metadata(outputs_path).and_then(|m| m.modified()).ok();
    let scheme = dir.join("scheme.json");
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(15);
    while std::time::Instant::now() < deadline {
        let scheme_at = fs::metadata(&scheme).and_then(|m| m.modified()).ok();
        if let (Some(applied_at), Some(scheme_at)) = (applied_at, scheme_at) {
            if scheme_at >= applied_at {
                std::thread::sleep(std::time::Duration::from_millis(100));
                return;
            }
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
}
