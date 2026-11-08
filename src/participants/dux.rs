//! dux reads its colors from `dms-colors.json`, which DMS generates, and
//! shows the wallpaper through `dms ipc`. This file is that one shell.

use std::fs;
use std::path::PathBuf;
use std::process::Command;
use std::time::SystemTime;

use dch::{config, palette::Palette, store};

use super::Observation;
use crate::{pretty, value_for, Parsed};

pub fn observe(parsed: &Parsed, canonical: Option<&Palette>) -> Result<Observation, String> {
    let wallpaper = match parsed
        .wallpaper
        .clone()
        .or_else(|| parsed.operands.get(1).cloned())
    {
        Some(path) => Some(path),
        None => match Command::new("dms")
            .args(["ipc", "call", "wallpaper", "get"])
            .output()
        {
            Ok(out) if out.status.success() => {
                let path = String::from_utf8_lossy(&out.stdout).trim().to_string();
                if path.is_empty() {
                    None
                } else {
                    Some(path)
                }
            }
            _ => None,
        },
    };
    // The wallpaper event fires before DMS writes session.json, so its
    // mtime is still the previous change. The event itself is now: wait
    // for dms-colors.json to be written after it, never before.
    let applied_at = Some(SystemTime::now());
    let output = parsed
        .output
        .clone()
        .or_else(|| canonical.and_then(|c| c.source.output.clone()));
    Ok((wallpaper, output, applied_at))
}

/// Hand the claim's wallpaper to dux. `wallpaper set` calls
/// `SessionData.setWallpaper`, which persists the path and makes dux generate
/// colors from the image. Dux stays on its dynamic theme, so the hub then
/// overwrites dux's own colors file with the canonical palette: that is what
/// makes dux a consumer even while its engine runs for its own claims.
pub fn sync_wallpaper(palette: &Palette) -> Vec<String> {
    let mut log = Vec::new();
    let mut set_now = false;
    if let Some(raw) = &palette.source.wallpaper {
        let wallpaper = config::expand(raw).display().to_string();
        match Command::new("dms")
            .args(["ipc", "call", "wallpaper", "get"])
            .output()
        {
            Ok(out) if out.status.success() => {
                let current = String::from_utf8_lossy(&out.stdout).trim().to_string();
                if current == wallpaper {
                    log.push(format!("wallpaper  already {wallpaper}"));
                } else {
                    match Command::new("dms")
                        .args(["ipc", "call", "wallpaper", "set", &wallpaper])
                        .output()
                    {
                        Ok(out) if out.status.success() => {
                            let text = String::from_utf8_lossy(&out.stdout);
                            let text = text.trim();
                            if text.starts_with("SUCCESS") {
                                log.push(format!("wallpaper  {wallpaper}"));
                                set_now = true;
                            } else {
                                log.push(format!("wallpaper  ERROR: {text}"));
                            }
                        }
                        Ok(out) => log.push(format!(
                            "wallpaper  ERROR: {}",
                            String::from_utf8_lossy(&out.stderr).trim()
                        )),
                        Err(e) => log.push(format!("wallpaper  ERROR: dms: {e}")),
                    }
                }
            }
            _ => log.push("wallpaper  skipped: dms is not reachable".into()),
        }
    }

    // Dux writes dms-colors.json when it finishes generating. Writing the
    // canonical palette before that would be undone by the worker.
    if set_now {
        wait_colors_after_feed();
    }
    log.extend(feed_colors(palette));
    log
}

fn wait_colors_after_feed() {
    let Some(session) = session_path() else {
        return;
    };
    let Some(colors) = colors_path() else {
        return;
    };
    let started = fs::metadata(&session).and_then(|m| m.modified()).ok();
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(15);
    while std::time::Instant::now() < deadline {
        let colors_at = fs::metadata(&colors).and_then(|m| m.modified()).ok();
        if let (Some(started), Some(colors_at)) = (started, colors_at) {
            if colors_at >= started {
                return;
            }
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
}

/// Write the canonical palette into the file dux generates, retrying briefly:
/// a worker that started before the write can still land after it.
fn feed_colors(palette: &Palette) -> Vec<String> {
    let Some(path) = feed_path() else {
        return Vec::new();
    };
    let body = match value_for(palette, "dux").and_then(pretty) {
        Ok(body) => body,
        Err(e) => return vec![format!("colors     ERROR: {e}")],
    };
    let mut log = Vec::new();
    for attempt in 0..4 {
        let current = fs::read_to_string(&path).unwrap_or_default();
        if current == body {
            if attempt == 0 {
                log.push(format!("colors     already {}", path.display()));
            }
            return log;
        }
        if let Err(e) = store::write_file(&path, &body) {
            log.push(format!("colors     ERROR: {e}"));
            return log;
        }
        if attempt == 0 {
            log.push(format!("colors     {}", path.display()));
        }
        std::thread::sleep(std::time::Duration::from_millis(500));
    }
    if fs::read_to_string(&path)
        .map(|s| s == body)
        .unwrap_or(false)
    {
        log
    } else {
        log.push(format!(
            "colors     ERROR: {} was rewritten by dms",
            path.display()
        ));
        log
    }
}

fn cache_dir() -> PathBuf {
    match std::env::var_os("XDG_CACHE_HOME") {
        Some(v) if !v.is_empty() => PathBuf::from(v),
        _ => PathBuf::from(std::env::var_os("HOME").expect("HOME is not set")).join(".cache"),
    }
}

fn colors_path() -> Option<PathBuf> {
    // The producer entry is the single place the dux file is named.
    config::load()
        .ok()
        .and_then(|c| c.producer("dux").ok())
        .map(|p| config::expand(&p.file))
}

fn session_path() -> Option<PathBuf> {
    let state = match std::env::var_os("XDG_STATE_HOME") {
        Some(v) if !v.is_empty() => PathBuf::from(v),
        _ => PathBuf::from(std::env::var_os("HOME")?).join(".local/state"),
    };
    Some(state.join("dms").join("session.json"))
}

fn feed_path() -> Option<PathBuf> {
    colors_path().or_else(|| Some(cache_dir().join("dms").join("dms-colors.json")))
}
