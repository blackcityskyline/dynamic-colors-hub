use std::collections::BTreeMap;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

/// One participant's producer-side entry: the file it writes when it extracts,
/// and the format that file is in.
#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct Producer {
    /// `noctalia`, `noctalia-flat`, `matugen`, `capsule` or `dux`: which reader the file needs.
    pub format: String,
    /// The palette file the producer writes on a wallpaper change.
    #[serde(default)]
    pub file: String,
    /// The engine named in the claim. Provenance is mandatory, so a producer
    /// without an engine is a config error, not a default.
    #[serde(default)]
    pub engine: Option<String>,
}

/// What `dch apply` does for one participant when the command line says less.
/// A participant reads a palette file and re-draws its own interface; applying
/// templates is the hub's job, so nothing is configured here for that.
#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct Participant {
    /// Where that shell actually reads colors from. Every shell can only read
    /// its palette from its own config, so this is not the hub's tree.
    #[serde(default)]
    pub dir: Option<String>,
    /// Whether to ask the shell to re-read its own interface.
    #[serde(default)]
    pub reload: bool,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct Config {
    #[serde(default)]
    pub producers: BTreeMap<String, Producer>,
    #[serde(default)]
    pub participants: BTreeMap<String, Participant>,
}

pub fn path() -> PathBuf {
    let base = match std::env::var_os("XDG_CONFIG_HOME") {
        Some(v) if !v.is_empty() => PathBuf::from(v),
        _ => PathBuf::from(std::env::var_os("HOME").expect("HOME is not set")).join(".config"),
    };
    base.join("dch").join("config.json")
}

/// No file is not an error: every verb still works with explicit flags.
/// One process answers one hook, so the file is read once and reused; nothing
/// in a command writes it.
pub fn load() -> Result<Config, String> {
    static CACHE: std::sync::OnceLock<Config> = std::sync::OnceLock::new();
    if let Some(config) = CACHE.get() {
        return Ok(config.clone());
    }
    let path = path();
    let config = if path.is_file() {
        read(&path)?
    } else {
        Config::default()
    };
    let _ = CACHE.set(config.clone());
    Ok(config)
}

pub fn read(path: &std::path::Path) -> Result<Config, String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    serde_json::from_str(&text).map_err(|e| format!("{}: malformed config: {e}", path.display()))
}

impl Config {
    pub fn producer(&self, name: &str) -> Result<Producer, String> {
        let found = self.producers.get(name).ok_or_else(|| {
            format!(
                "{} has no producer {name}; configured: {}",
                path().display(),
                if self.producers.is_empty() {
                    "none".to_string()
                } else {
                    self.producers
                        .keys()
                        .cloned()
                        .collect::<Vec<_>>()
                        .join(", ")
                }
            )
        })?;
        if found.engine.is_none() {
            return Err(format!(
                "producer {name} has no engine: a claim must record how it extracted"
            ));
        }
        if found.file.is_empty() {
            return Err(format!("producer {name} has no file to read"));
        }
        Ok(found.clone())
    }

    pub fn participant(&self, name: &str) -> Participant {
        self.participants.get(name).cloned().unwrap_or_default()
    }
}

/// `~` is what people write in a config; the rest of the hub only ever sees
/// absolute paths.
pub fn expand(raw: &str) -> PathBuf {
    if let Some(home) = std::env::var_os("HOME") {
        if raw == "~" {
            return PathBuf::from(home);
        }
        if let Some(rest) = raw.strip_prefix("~/") {
            return PathBuf::from(home).join(rest);
        }
        return PathBuf::from(raw.replace("$HOME", &home.to_string_lossy()));
    }
    PathBuf::from(raw)
}
