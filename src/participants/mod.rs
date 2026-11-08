//! One module per participant: how to read the wallpaper it is showing,
//! hand it the palette, and ask it to repaint. `main.rs` owns the order;
//! these modules own the shell.

pub mod dux;
pub mod noctalia;
pub mod skwd;

use std::process::Command;
use std::time::SystemTime;

use dch::palette::Palette;

use crate::Parsed;

/// The wallpaper a participant is showing right now, the output it is on, and
/// when the participant last applied it.
pub type Observation = (Option<String>, Option<String>, Option<SystemTime>);

/// Ask the participant itself. Each shell answers from its own source: noctalia
/// from its event env and `msg`, dux from DMS, skwd from `outputs.json`.
pub fn observe(
    shell: &str,
    parsed: &Parsed,
    canonical: Option<&Palette>,
) -> Result<Observation, String> {
    match shell {
        "noctalia" => noctalia::observe(parsed, canonical),
        "dux" => dux::observe(parsed, canonical),
        _ => skwd::observe(shell, parsed, canonical),
    }
}

/// What each participant reads, and under which name. A participant's own
/// interface is its only consumer of these files; templates never live here.
pub fn artifacts(shell: &str) -> Result<Vec<(&'static str, &'static str)>, String> {
    match shell {
        "noctalia" => Ok(vec![("noctalia-custom", "dch.json")]),
        "capsule" => Ok(vec![("capsule", "dch.json")]),
        "dux" => Ok(vec![("dux-theme", "dch-theme.json")]),
        "skwd" => Ok(vec![
            ("skwd", "scheme.json"),
            ("skwd-colors", "skwd-colors.json"),
            ("skwd-colors", "colors.json"),
        ]),
        other => Err(format!("unknown participant: {other}")),
    }
}

/// Only verbs checked on this machine. A participant without one still gets
/// its file, so a socket that is down cannot lose the palette.
pub fn reload(shell: &str) -> Result<Vec<String>, String> {
    match shell {
        "noctalia" => {
            // config-reload re-reads settings but not the palette file; naming
            // the custom palette is what makes noctalia repaint from it.
            let out = Command::new("noctalia")
                .args(["msg", "color-scheme-set", "custom", "dch"])
                .output()
                .map_err(|e| format!("noctalia: {e}"))?;
            if !out.status.success() {
                let stderr = String::from_utf8_lossy(&out.stderr);
                // A shell that is not running has nothing to reload; its
                // start hook reads the artifact when it boots.
                if stderr.contains("not running") {
                    return Ok(vec!["reload skipped: noctalia is not running".into()]);
                }
                return Err(format!(
                    "noctalia msg color-scheme-set custom dch exited with {}: {}",
                    out.status.code().unwrap_or(-1),
                    stderr.trim()
                ));
            }
            Ok(vec!["reloaded   noctalia".into()])
        }
        other => Err(format!(
            "{other} has no reload verb dch has verified; its artifact is written, \
             trigger its own re-theme entry point"
        )),
    }
}
