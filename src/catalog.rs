use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// One template the hub owns: a fish file, where its output goes, and the
/// command that restarts the thing being themed.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Template {
    pub input_path: String,
    /// A template may write several files at once; qt5ct and qt6ct share one.
    #[serde(default)]
    pub output_path: PathList,
    #[serde(default)]
    pub post_hook: Option<String>,
    /// The switch is here and nowhere else. A shell's own template list does
    /// not authorize this one.
    #[serde(default = "enabled_by_default")]
    pub enabled: bool,
}

fn enabled_by_default() -> bool {
    true
}

/// Written as a bare string when there is one destination, as a list when a
/// template has several.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(untagged)]
pub enum PathList {
    One(String),
    Many(Vec<String>),
}

impl Default for PathList {
    fn default() -> Self {
        PathList::One(String::new())
    }
}

impl PathList {
    pub fn paths(&self) -> &[String] {
        match self {
            PathList::One(one) => std::slice::from_ref(one),
            PathList::Many(many) => many,
        }
    }

    pub fn from_vec(mut paths: Vec<String>) -> PathList {
        if paths.len() == 1 {
            PathList::One(paths.remove(0))
        } else {
            PathList::Many(paths)
        }
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Catalog {
    #[serde(default)]
    pub templates: BTreeMap<String, Template>,
}

pub fn path() -> PathBuf {
    crate::config::path()
        .parent()
        .map(|dir| dir.join("templates.toml"))
        .unwrap_or_else(|| PathBuf::from("templates.toml"))
}

/// An absent catalog is an empty one; `dch paint` then says so instead of
/// failing a hook that only wanted to deliver a palette.
pub fn load() -> Result<Catalog, String> {
    let path = path();
    if !path.is_file() {
        return Ok(Catalog::default());
    }
    read(&path)
}

pub fn read(path: &Path) -> Result<Catalog, String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    toml::from_str::<Catalog>(&text)
        .map_err(|e| format!("{}: malformed catalog: {e}", path.display()))
}

pub fn write(catalog: &Catalog) -> Result<PathBuf, String> {
    let path = path();
    write_to(&path, catalog)?;
    Ok(path)
}

pub fn write_to(path: &Path, catalog: &Catalog) -> Result<(), String> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    }
    let body = toml::to_string_pretty(catalog).map_err(|e| e.to_string())?;
    crate::store::write_file(path, &body)
}

impl Catalog {
    pub fn add(&mut self, id: &str, template: Template) -> bool {
        self.templates.insert(id.to_string(), template).is_none()
    }

    pub fn remove(&mut self, id: &str) -> bool {
        self.templates.remove(id).is_some()
    }

    pub fn set_enabled(&mut self, id: &str, enabled: bool) -> Result<(), String> {
        if !self.templates.contains_key(id) {
            return Err(unknown(id, &self.templates));
        }
        self.templates.get_mut(id).unwrap().enabled = enabled;
        Ok(())
    }

    /// Every enabled template, in id order.
    pub fn enabled(&self) -> Vec<(&String, &Template)> {
        self.templates
            .iter()
            .filter(|(_, template)| template.enabled)
            .collect()
    }

    /// The config matugen needs to render exactly these templates, with every
    /// path already absolute. matugen is used as a renderer only: this config
    /// never names a wallpaper and never sets one, and it carries no hooks -
    /// matugen starts those one at a time through the login shell, which costs
    /// more than the work they do.
    pub fn matugen_config(&self, ids: &[&String]) -> String {
        let mut body = String::from("[config]\nversion_check = false\n\n");
        for id in ids {
            let Some(template) = self.templates.get(*id) else {
                continue;
            };
            let input = toml_string(&expand(template.input_path.as_str()).display().to_string());
            let outputs: Vec<String> = template
                .output_path
                .paths()
                .iter()
                .map(|raw| expand(raw).display().to_string())
                .collect();
            // matugen 4 renders only the last entry of an output_path array.
            // One template entry per destination is the only shape that writes
            // all of them.
            let many = outputs.len() > 1;
            for (n, output) in outputs.iter().enumerate() {
                let name = if many {
                    quote(&format!("{id}-{}", n + 1))
                } else {
                    quote(id)
                };
                body.push_str(&format!("[templates.{name}]\n"));
                body.push_str(&format!("input_path = {input}\n"));
                body.push_str(&format!("output_path = {}\n", toml_string(output)));
                body.push('\n');
            }
        }
        body
    }

    /// The hooks these templates want run after the render, in catalog order,
    /// with the mode already substituted. One entry per template, however many
    /// files it writes: a hook starts the application, not the file.
    pub fn hooks(&self, ids: &[&String], mode: &str) -> Vec<(String, String)> {
        ids.iter()
            .filter_map(|id| {
                let template = self.templates.get(*id)?;
                let hook = template.post_hook.as_ref()?;
                Some(((*id).clone(), hook_for(hook, mode)))
            })
            .collect()
    }
}

/// noctalia templates pass the mode to their apply scripts; matugen does not
/// render hook strings, so the hub substitutes it.
fn hook_for(hook: &str, mode: &str) -> String {
    hook.replace("{{ mode }}", mode).replace("{{mode}}", mode)
}

/// `$XDG_CONFIG_HOME`, `~/` and `$HOME` are what people write in catalogs.
/// Everything past this point is an absolute path.
pub fn expand(raw: &str) -> PathBuf {
    let mut text = raw.to_string();
    for (name, fallback) in [
        ("XDG_CONFIG_HOME", ".config"),
        ("XDG_DATA_HOME", ".local/share"),
        ("XDG_STATE_HOME", ".local/state"),
        ("XDG_CACHE_HOME", ".cache"),
    ] {
        let value = std::env::var(name).unwrap_or_else(|_| {
            std::env::var("HOME")
                .map(|home| format!("{home}/{fallback}"))
                .unwrap_or_default()
        });
        text = text.replace(&format!("${name}"), &value);
    }
    crate::config::expand(&text)
}

/// `{{ config_dir }}` in a manifest means the directory that manifest lives
/// in, which is fixed, so it is resolved once at import.
fn config_dir_for(manifest: &Path) -> String {
    manifest
        .parent()
        .map(|dir| dir.display().to_string())
        .unwrap_or_default()
}

fn unknown(id: &str, templates: &BTreeMap<String, Template>) -> String {
    format!(
        "no template {id} in {}; it has: {}",
        path().display(),
        if templates.is_empty() {
            "none".to_string()
        } else {
            templates.keys().cloned().collect::<Vec<_>>().join(", ")
        }
    )
}

fn quote(id: &str) -> String {
    // TOML table keys with anything outside a bare-key charset need quoting.
    if id
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
    {
        id.to_string()
    } else {
        toml_string(id)
    }
}

/// A TOML basic string. Rust's `Debug` is not one: it writes `\u{...}`, which
/// TOML does not accept. Paths and hooks are user data, so quote properly.
fn toml_string(value: &str) -> String {
    toml::Value::String(value.to_string()).to_string()
}

/// What one noctalia-shaped manifest contributes: ids, absolute paths, hooks.
#[derive(Debug)]
pub struct Imported {
    pub id: String,
    pub template: Template,
    pub notes: Vec<String>,
}

/// noctalia's and dux's catalogs are the same three fields, so importing one is
/// a translation of paths and placeholders, not a rewrite. Fields that only
/// noctalia's own runner understands are reported, never silently dropped.
pub fn import(manifest: &Path) -> Result<Vec<Imported>, String> {
    let text =
        std::fs::read_to_string(manifest).map_err(|e| format!("{}: {e}", manifest.display()))?;
    let value: toml::Value = toml::from_str(&text)
        .map_err(|e| format!("{}: malformed catalog: {e}", manifest.display()))?;
    let dir = config_dir_for(manifest);
    let mut imported = Vec::new();

    // A catalog file says [templates.<id>]; a settings fragment says
    // [theme.templates.user.<id>]. Both are noctalia's own shape for the same
    // three fields, so both import.
    let table = ["templates", "theme.templates.user"]
        .iter()
        .find_map(|dotted| lookup(&value, dotted))
        .ok_or_else(|| {
            format!(
                "{} has no [templates] or [theme.templates.user] table, so it declares nothing to import",
                manifest.display()
            )
        })?;

    for (id, entry) in table {
        let mut notes = Vec::new();
        let mut template = Template {
            input_path: String::new(),
            output_path: PathList::One(String::new()),
            post_hook: None,
            enabled: true,
        };

        let inputs = match path_field(entry, "input_path") {
            Some(paths) => paths,
            None => match dynamic_field(entry, "input_path_dynamic") {
                Some(command) => match resolve_dynamic(manifest, &command, "input_path") {
                    Ok(paths) => paths,
                    Err(e) => {
                        notes.push(e);
                        Vec::new()
                    }
                },
                None => {
                    notes.push("no input path; skipped".to_string());
                    Vec::new()
                }
            },
        };
        if inputs.len() != 1 {
            notes.push(format!(
                "{} input paths: noctalia picks one per mode, this catalog holds one",
                inputs.len()
            ));
        }
        template.input_path = inputs
            .first()
            .map(|input| resolve_input(manifest, input))
            .unwrap_or_default();

        let outputs = match path_field(entry, "output_path") {
            Some(paths) => paths,
            None => match dynamic_field(entry, "output_path_dynamic") {
                Some(command) => match resolve_dynamic(manifest, &command, "output_path") {
                    Ok(paths) => paths,
                    Err(e) => {
                        notes.push(e);
                        Vec::new()
                    }
                },
                None => Vec::new(),
            },
        };
        if outputs.is_empty() {
            notes.push("no output path; skipped".to_string());
        }
        template.output_path = PathList::from_vec(
            outputs
                .iter()
                .map(|output| {
                    expand(&substitute(output, &dir, None))
                        .display()
                        .to_string()
                })
                .collect(),
        );

        template.post_hook =
            hook_field(entry, "post_hook").map(|hook| substitute(&hook, &dir, None));
        for field in ["undo_hook", "post_action", "hook_async", "input_path_modes"] {
            if entry.get(field).is_some() {
                notes.push(format!("{field} is noctalia-only and is not carried"));
            }
        }

        if !template.input_path.is_empty() && !Path::new(&template.input_path).is_file() {
            notes.push(format!("{} is not a file", template.input_path));
        }
        if template.input_path.is_empty() || outputs.is_empty() {
            imported.push(Imported {
                id: id.clone(),
                template,
                notes,
            });
            continue;
        }

        imported.push(Imported {
            id: id.clone(),
            template,
            notes,
        });
    }

    imported.sort_by(|a, b| a.id.cmp(&b.id));
    Ok(imported)
}

fn lookup<'a>(
    value: &'a toml::Value,
    dotted: &str,
) -> Option<&'a toml::map::Map<String, toml::Value>> {
    let mut found = value;
    for part in dotted.split('.') {
        found = found.get(part)?;
    }
    found.as_table()
}

fn path_field(entry: &toml::Value, field: &str) -> Option<Vec<String>> {
    match entry.get(field)? {
        toml::Value::String(one) => Some(vec![one.clone()]),
        toml::Value::Array(many) => Some(
            many.iter()
                .filter_map(|v| v.as_str().map(String::from))
                .collect(),
        ),
        _ => None,
    }
}

fn hook_field(entry: &toml::Value, field: &str) -> Option<String> {
    entry.get(field)?.as_str().map(String::from)
}

fn dynamic_field(entry: &toml::Value, field: &str) -> Option<String> {
    entry.get(field)?.as_str().map(String::from)
}

/// A dynamic path is whatever that script prints, so it is read once here and
/// stored as a literal. If the script later moves, import again.
fn resolve_dynamic(manifest: &Path, command: &str, field: &str) -> Result<Vec<String>, String> {
    let dir = config_dir_for(manifest);
    let command = substitute(command, &dir, None);
    let output = std::process::Command::new("sh")
        .arg("-c")
        .arg(&command)
        .output()
        .map_err(|e| format!("{field} {command}: {e}"))?;
    if !output.status.success() {
        return Err(format!(
            "{field}: {command} exited with {}",
            output.status.code().unwrap_or(-1)
        ));
    }
    let paths: Vec<String> = String::from_utf8_lossy(&output.stdout)
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(String::from)
        .collect();
    if paths.is_empty() {
        return Err(format!("{field}: {command} printed no path"));
    }
    Ok(paths)
}

/// `~` and `$XDG_*` resolve everywhere; a path still relative afterwards is
/// written against the manifest's own directory, which is what the built-in
/// and community catalogs assume.
fn resolve_input(manifest: &Path, raw: &str) -> String {
    let path = expand(&substitute(raw, &config_dir_for(manifest), None));
    if path.is_absolute() {
        return path.display().to_string();
    }
    match manifest.parent() {
        Some(dir) => join_normalized(dir, &path).display().to_string(),
        None => path.display().to_string(),
    }
}

/// `./x.tpl` joined blindly reads as `dir/./x.tpl`, which is the same file but
/// not the same string, and these strings end up in a catalog a person reads.
fn join_normalized(dir: &Path, raw: &Path) -> PathBuf {
    let mut out = dir.to_path_buf();
    for part in raw.components() {
        match part {
            std::path::Component::CurDir => {}
            std::path::Component::ParentDir => {
                out.pop();
            }
            other => out.push(other.as_os_str()),
        }
    }
    out
}

fn substitute(raw: &str, config_dir: &str, mode: Option<&str>) -> String {
    let mut text = raw
        .replace("{{ config_dir }}", config_dir)
        .replace("{{config_dir}}", config_dir);
    if let Some(mode) = mode {
        text = text.replace("{{ mode }}", mode).replace("{{mode}}", mode);
    }
    text
}
