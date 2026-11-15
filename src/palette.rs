use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use sha2::{Digest, Sha256};

pub const SUPPORTED_VERSION: u32 = 1;

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    Dark,
    Light,
}

impl Mode {
    pub fn as_str(self) -> &'static str {
        match self {
            Mode::Dark => "dark",
            Mode::Light => "light",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "dark" => Some(Mode::Dark),
            "light" => Some(Mode::Light),
            _ => None,
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq, Eq)]
pub struct Swatch {
    pub dark: String,
    pub light: String,
}

impl Swatch {
    pub fn active(&self, mode: Mode) -> &str {
        match mode {
            Mode::Dark => &self.dark,
            Mode::Light => &self.light,
        }
    }
}

/// Terminal slots. Producers are asked for both modes, but a noctalia palette
/// file only ever carries the mode it was generated for, so each side is
/// optional. An absent side is reported by the adapters, never filled in from
/// the other mode.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq, Eq)]
pub struct Base16 {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dark: Option<BTreeMap<String, String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub light: Option<BTreeMap<String, String>>,
}

impl Base16 {
    pub fn active(&self, mode: Mode) -> Option<&BTreeMap<String, String>> {
        match mode {
            Mode::Dark => self.dark.as_ref(),
            Mode::Light => self.light.as_ref(),
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Source {
    pub producer: String,
    pub engine: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wallpaper: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub claimed_at: Option<u64>,
}

/// The one palette. See docs/palette-contract.md.
#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Palette {
    pub version: u32,
    pub seq: u64,
    pub hash: String,
    pub mode: Mode,
    pub source: Source,
    pub roles: BTreeMap<String, Swatch>,
    pub base16: Base16,
}

impl Palette {
    /// Idempotency key. Covers colors only, so a mode flip or a re-claim of the
    /// same wallpaper is not mistaken for new colors.
    pub fn compute_hash(&self) -> String {
        let payload = serde_json::to_vec(&(&self.roles, &self.base16))
            .expect("palette colors are always serializable");
        let digest = Sha256::digest(payload);
        let mut hex = String::with_capacity(2 + digest.len() * 2);
        hex.push_str("sha256:");
        for byte in digest {
            hex.push_str(&format!("{byte:02x}"));
        }
        hex
    }

    pub fn hash_matches(&self) -> bool {
        self.hash == self.compute_hash()
    }

    pub fn active(&self, role: &str) -> Option<&str> {
        self.roles.get(role).map(|s| s.active(self.mode))
    }

    /// Terminal slots for the active mode. None when the authority never
    /// published that mode; adapters report it instead of substituting colors.
    pub fn active_base16(&self) -> Option<&BTreeMap<String, String>> {
        self.base16.active(self.mode)
    }

    /// The shape matugen is fed. It is `to_noctalia` plus the terminal roles a
    /// producer never published: templates address `colors.terminal_*` by
    /// name, and a renderer that cannot resolve one aborts the whole paint.
    /// Nothing here changes a stored palette or any other export.
    pub fn to_renderer(&self) -> Value {
        let mut out = self.to_noctalia();
        let Some(colors) = out.get_mut("colors").and_then(Value::as_object_mut) else {
            return out;
        };
        for (role, swatch) in self.terminal_roles() {
            let mut entry = Map::new();
            entry.insert("dark".into(), color_obj(&swatch.dark));
            entry.insert("light".into(), color_obj(&swatch.light));
            entry.insert("default".into(), color_obj(swatch.active(self.mode)));
            colors.entry(role).or_insert(Value::Object(entry));
        }
        // skwd publishes its ANSI ramp for one mode only (the other side is an
        // empty string). Templates address both sides, so a missing side
        // renders as the active mode's real color instead of aborting the
        // whole paint on `colors.<role>.light.hex`.
        for entry in colors.values_mut() {
            let Some(obj) = entry.as_object_mut() else {
                continue;
            };
            let fallback = obj
                .get("default")
                .and_then(|default| default.get("color"))
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            if fallback.is_empty() {
                continue;
            }
            for side in ["dark", "light"] {
                let empty = obj
                    .get(side)
                    .and_then(|obj| obj.get("color"))
                    .and_then(Value::as_str)
                    .map(str::is_empty)
                    .unwrap_or(true);
                if empty {
                    obj.insert(side.into(), color_obj(&fallback));
                }
            }
        }
        out
    }

    /// noctalia / capsule shape: colors.<role>.<mode>.color, with `default`
    /// mirroring the active mode. Templates read `default`.
    pub fn to_noctalia(&self) -> Value {
        let mut colors = Map::new();
        for (role, swatch) in &self.roles {
            let mut entry = Map::new();
            entry.insert("dark".into(), color_obj(&swatch.dark));
            entry.insert("light".into(), color_obj(&swatch.light));
            entry.insert("default".into(), color_obj(swatch.active(self.mode)));
            colors.insert(role.clone(), Value::Object(entry));
        }
        let mut out = Map::new();
        out.insert("mode".into(), Value::String(self.mode.as_str().into()));
        out.insert("is_dark_mode".into(), Value::Bool(self.mode == Mode::Dark));
        let base16 = self
            .active_base16()
            .map(|side| serde_json::to_value(side).unwrap())
            .unwrap_or_else(|| Value::Object(Map::new()));
        out.insert("base16".into(), base16);
        out.insert("colors".into(), Value::Object(colors));
        Value::Object(out)
    }

    /// dux shape: flat hex per mode, plus dank16.
    pub fn to_dux(&self) -> Value {
        let mut dark = Map::new();
        let mut light = Map::new();
        for (role, swatch) in &self.roles {
            dark.insert(role.clone(), Value::String(swatch.dark.clone()));
            light.insert(role.clone(), Value::String(swatch.light.clone()));
        }

        let mut dank16 = Map::new();
        for (slot, swatch) in self.base16_swatches() {
            let index = slot_index(&slot);
            let mut entry = Map::new();
            entry.insert("dark".into(), Value::String(swatch.dark.clone()));
            entry.insert("light".into(), Value::String(swatch.light.clone()));
            entry.insert(
                "default".into(),
                Value::String(swatch.active(self.mode).to_string()),
            );
            dank16.insert(format!("color{index}"), Value::Object(entry));
        }

        let mut out = Map::new();
        out.insert("mode".into(), Value::String(self.mode.as_str().into()));
        out.insert("dank16".into(), Value::Object(dank16));
        let mut colors = Map::new();
        colors.insert("dark".into(), Value::Object(dark));
        colors.insert("light".into(), Value::Object(light));
        out.insert("colors".into(), Value::Object(colors));
        Value::Object(out)
    }

    /// skwd-wall's scheme file: the canonical roles and base16 plus the
    /// `dank16` block its terminal integrations read. It is `to_noctalia`, not
    /// `to_renderer`: the hub writes this file and skwd writes it too, so the
    /// hub can read it back as the producer. Carrying synthesized roles would
    /// make that round trip look like new colors.
    pub fn to_skwd_scheme(&self) -> Value {
        let mut out = self.to_noctalia();
        if let Some(dank16) = self.to_dux().get("dank16").cloned() {
            if let Some(map) = out.as_object_mut() {
                map.insert("dank16".into(), dank16);
            }
        }
        out
    }

    /// skwd-wall's flat 9-colour file (`skwd-colors.json`, `colors.json`).
    /// A role the palette does not have is left out: a reader that sees `null`
    /// either paints nothing or invents a colour, and neither is in the palette.
    pub fn to_skwd_colors(&self) -> Value {
        let mut out = Map::new();
        for (key, role) in [
            ("background", "surface"),
            ("outline", "outline"),
            ("primary", "primary"),
            ("primaryText", "on_primary"),
            ("surface", "surface"),
            ("surfaceContainer", "surface_container"),
            ("surfaceText", "on_surface"),
            ("surfaceVariant", "surface_variant"),
            ("tertiary", "tertiary"),
        ] {
            if let Some(swatch) = self.roles.get(role) {
                out.insert(
                    key.into(),
                    Value::String(swatch.active(self.mode).to_string()),
                );
            }
        }
        Value::Object(out)
    }

    /// dux custom theme file: mode-keyed maps keyed by the role names Common/
    /// Theme.qml reads. A raw matugen role name (on_surface) binds to nothing
    /// and dux silently falls back, so the names are translated, not copied.
    pub fn to_dux_theme(&self) -> Value {
        let mut out = Map::new();
        for mode in [Mode::Dark, Mode::Light] {
            let mut side = Map::new();
            for (role, key) in DUX_THEME_ROLES {
                let Some(swatch) = self.roles.get(*role) else {
                    continue;
                };
                side.insert(
                    (*key).into(),
                    Value::String(swatch.active(mode).to_string()),
                );
            }
            out.insert(mode.as_str().into(), Value::Object(side));
        }
        Value::Object(out)
    }

    /// noctalia's own palette file: mode-keyed, camelCase `m*` keys plus the
    /// `terminal` block. Only roles the shell draws with; a role missing from
    /// the palette is left out rather than approximated.
    pub fn to_noctalia_custom(&self) -> Value {
        let mut out = Map::new();
        for mode in [Mode::Dark, Mode::Light] {
            let mut side = Map::new();
            for (snake, camel) in NOCTALIA_CUSTOM_ROLES {
                // noctalia requires mHover/mOnHover. A producer without those
                // roles (skwd, matugen) uses its tertiary pair, which is what
                // noctalia's own generator derives them from.
                let swatch = self.roles.get(*snake).or_else(|| match *snake {
                    "hover" => self.roles.get("tertiary"),
                    "on_hover" => self.roles.get("on_tertiary"),
                    _ => None,
                });
                let Some(swatch) = swatch else {
                    continue;
                };
                side.insert(
                    (*camel).into(),
                    Value::String(swatch.active(mode).to_string()),
                );
            }
            let terminals = self.terminal_roles();
            if let Some(terminal) = self.noctalia_terminal(mode, &terminals) {
                side.insert("terminal".into(), terminal);
            }
            out.insert(mode.as_str().into(), Value::Object(side));
        }
        Value::Object(out)
    }

    /// The 22 terminal roles. The ANSI ramp comes from `base16` through the
    /// base16-shell mapping; the six named roles come from the material roles.
    /// Consumers prefer a `terminal_*` role the palette already has, so this
    /// only fills what the producer did not publish. A palette with neither
    /// contributes nothing and a terminal template then fails in matugen,
    /// which is the honest answer.
    fn terminal_roles(&self) -> BTreeMap<String, Swatch> {
        let mut out = BTreeMap::new();
        for (ansi, slot) in ANSI_FROM_BASE16.iter().enumerate() {
            let dark = self.base16.dark.as_ref().and_then(|s| s.get(*slot));
            let light = self.base16.light.as_ref().and_then(|s| s.get(*slot));
            if dark.is_none() && light.is_none() {
                continue;
            }
            let prefix = if ansi < 8 {
                "terminal_normal"
            } else {
                "terminal_bright"
            };
            out.insert(
                format!("{prefix}_{}", TERMINAL_RAMP[ansi % 8]),
                Swatch {
                    dark: dark.cloned().unwrap_or_default(),
                    light: light.cloned().unwrap_or_default(),
                },
            );
        }
        for (role, from) in [
            ("terminal_background", "background"),
            ("terminal_foreground", "on_background"),
            ("terminal_cursor", "on_surface"),
            ("terminal_cursor_text", "background"),
            ("terminal_selection_bg", "surface_variant"),
            ("terminal_selection_fg", "on_surface_variant"),
        ] {
            if let Some(swatch) = self.roles.get(from) {
                out.insert(role.to_string(), swatch.clone());
            }
        }
        // A producer's base16 is a theme, not an ANSI ramp: skwd puts a dark
        // surface in base07, and base16-shell then hands it to bright white, so
        // every `ESC[97m` renders as dark grey on the terminal's own
        // background. Readability wins over fidelity for those slots only.
        repair_readable_ramp(&mut out, &self.roles);
        out
    }

    /// noctalia's terminal block, captured from
    /// ~/.config/noctalia/palettes/skwd-wall.json.
    ///
    /// `terminal_*` roles the palette published win; the rest come from the
    /// base16 ANSI mapping. noctalia's custom-palette parser rejects a file
    /// whose dark side has no terminal object, so a producer that only
    /// published base16 still gets a block.
    fn noctalia_terminal(&self, mode: Mode, extra: &BTreeMap<String, Swatch>) -> Option<Value> {
        let hex_of = |role: &str| -> Option<String> {
            self.roles
                .get(role)
                .or_else(|| extra.get(role))
                .map(|swatch| swatch.active(mode).to_string())
                .filter(|hex| !hex.is_empty())
        };
        let ramp = |prefix: &str| -> Map<String, Value> {
            let mut out = Map::new();
            for name in TERMINAL_RAMP {
                if let Some(hex) = hex_of(&format!("{prefix}_{name}")) {
                    out.insert((*name).into(), Value::String(hex));
                }
            }
            out
        };

        let mut out = Map::new();
        for (key, role) in [
            ("background", "terminal_background"),
            ("foreground", "terminal_foreground"),
            ("cursor", "terminal_cursor"),
            ("cursorText", "terminal_cursor_text"),
            ("selectionBg", "terminal_selection_bg"),
            ("selectionFg", "terminal_selection_fg"),
        ] {
            if let Some(hex) = hex_of(role) {
                out.insert((*key).into(), Value::String(hex));
            }
        }
        let normal = ramp("terminal_normal");
        let bright = ramp("terminal_bright");
        if out.is_empty() && normal.is_empty() && bright.is_empty() {
            return None;
        }
        out.insert("normal".into(), Value::Object(normal));
        out.insert("bright".into(), Value::Object(bright));
        Some(Value::Object(out))
    }

    /// noctalia token map for `noctalia theme --theme-json`: one flat hex per
    /// role, per mode. noctalia derives hex_stripped, rgb_csv and rgba itself,
    /// so this is the whole contract with its template renderer.
    ///
    /// It must carry every role. A role the map omits is not an error and not
    /// empty: noctalia quietly falls back to its stock palette, and the app
    /// ships a color that came from a wallpaper nobody is using.
    pub fn to_noctalia_tokens(&self) -> Value {
        let mut out = Map::new();
        for mode in [Mode::Dark, Mode::Light] {
            let mut side = Map::new();
            for (role, swatch) in &self.roles {
                side.insert(role.clone(), Value::String(swatch.active(mode).to_string()));
            }
            out.insert(mode.as_str().into(), Value::Object(side));
        }
        Value::Object(out)
    }

    /// Pairs the two optional base16 sides into per-slot swatches. A slot known
    /// to only one mode keeps an empty string for the other, which is why every
    /// adapter checks `active_base16` before rendering a terminal.
    fn base16_swatches(&self) -> BTreeMap<String, Swatch> {
        let mut slots: BTreeMap<String, Swatch> = BTreeMap::new();
        for (mode, side) in [
            (Mode::Dark, &self.base16.dark),
            (Mode::Light, &self.base16.light),
        ] {
            for (slot, hex) in side.iter().flatten() {
                let entry = slots.entry(slot.clone()).or_default();
                match mode {
                    Mode::Dark => entry.dark = hex.clone(),
                    Mode::Light => entry.light = hex.clone(),
                }
            }
        }
        slots
    }

    /// noctalia's custom palette file shape, mode-keyed with camelCase roles.
    pub fn from_noctalia(value: &Value, source: Source) -> Result<Self, String> {
        let mode = mode_of(value)?;
        let roles = roles_from_colors(value, "noctalia")?;

        let mut base16 = Base16::default();
        if let Some(flat) = value.get("base16").and_then(Value::as_object) {
            let mut side: BTreeMap<String, String> = BTreeMap::new();
            for (slot, hex) in flat {
                let hex = read_hex(hex, &format!("base16 slot {slot}"))?;
                if slot_index(slot) == usize::MAX {
                    return Err(format!("unexpected base16 slot name {slot}"));
                }
                side.insert(normalize_slot(slot), hex.to_string());
            }
            match mode {
                Mode::Dark => base16.dark = Some(side),
                Mode::Light => base16.light = Some(side),
            }
        }

        Self::assemble(mode, source, roles, base16)
    }

    /// noctalia's own `theme` output: `{dark: {role: hex}, light: {role: hex}}`.
    /// No `mode` and no `base16`; the active mode is the canonical palette's.
    pub fn from_noctalia_flat(value: &Value, source: Source, mode: Mode) -> Result<Self, String> {
        let read = |which: Mode| {
            value
                .get(which.as_str())
                .and_then(Value::as_object)
                .ok_or_else(|| format!("noctalia palette has no {} object", which.as_str()))
        };
        let (dark, light) = (read(Mode::Dark)?, read(Mode::Light)?);

        let mut roles = BTreeMap::new();
        for role in dark.keys().chain(light.keys()) {
            match (dark.get(role), light.get(role)) {
                (Some(d), Some(l)) => {
                    roles.insert(
                        role.clone(),
                        Swatch {
                            dark: read_hex(d, &format!("noctalia role {role} dark"))?.into(),
                            light: read_hex(l, &format!("noctalia role {role} light"))?.into(),
                        },
                    );
                }
                _ => return Err(format!("noctalia role {role} is present in only one mode")),
            }
        }

        let base16 = base16_from_terminal(&roles);
        Self::assemble(mode, source, roles, base16)
    }

    /// matugen's own `--json hex --dry-run` output: `colors` in the noctalia
    /// shape, plus base16 slots nested per mode. It is the carrier when the
    /// script uses matugen as the extractor.
    pub fn from_matugen(value: &Value, source: Source) -> Result<Self, String> {
        let mode = mode_of(value)?;
        let roles = roles_from_colors(value, "matugen")?;

        let mut base16 = Base16::default();
        if let Some(slots) = value.get("base16").and_then(Value::as_object) {
            for (slot, entry) in slots {
                let hex = |which: &str| -> Result<Option<&str>, String> {
                    read_hex_optional(
                        entry.get(which).and_then(|side| side.get("color")),
                        &format!("matugen base16 slot {slot} {which}"),
                    )
                };
                let (dark, light) = (hex("dark")?, hex("light")?);
                if dark.is_none() && light.is_none() {
                    return Err(format!("matugen base16 slot {slot} has no color"));
                }
                if slot_index(slot) == usize::MAX {
                    return Err(format!("unexpected base16 slot name {slot}"));
                }
                let slot = normalize_slot(slot);
                if let Some(dark) = dark {
                    base16
                        .dark
                        .get_or_insert_with(BTreeMap::new)
                        .insert(slot.clone(), dark.to_string());
                }
                if let Some(light) = light {
                    base16
                        .light
                        .get_or_insert_with(BTreeMap::new)
                        .insert(slot, light.to_string());
                }
            }
        }

        Self::assemble(mode, source, roles, base16)
    }

    /// dux colors file shape.
    pub fn from_dux(value: &Value, source: Source) -> Result<Self, String> {
        let mode = mode_of(value)?;
        let colors = value
            .get("colors")
            .and_then(Value::as_object)
            .ok_or("dux palette has no colors object")?;
        let read = |which: Mode| {
            colors
                .get(which.as_str())
                .and_then(Value::as_object)
                .cloned()
                .ok_or_else(|| format!("dux palette has no colors.{}", which.as_str()))
        };
        let (dark, light) = (read(Mode::Dark)?, read(Mode::Light)?);

        let mut roles = BTreeMap::new();
        for role in dark.keys().chain(light.keys()) {
            match (dark.get(role), light.get(role)) {
                (Some(d), Some(l)) => {
                    roles.insert(
                        role.clone(),
                        Swatch {
                            dark: read_hex(d, &format!("dux role {role} dark"))?.into(),
                            light: read_hex(l, &format!("dux role {role} light"))?.into(),
                        },
                    );
                }
                _ => return Err(format!("dux role {role} is present in only one mode")),
            };
        }

        let mut base16 = Base16::default();
        if let Some(dank16) = value.get("dank16").and_then(Value::as_object) {
            let mut dark_side: BTreeMap<String, String> = BTreeMap::new();
            let mut light_side: BTreeMap<String, String> = BTreeMap::new();
            for (name, entry) in dank16 {
                let Some(index) = name
                    .strip_prefix("color")
                    .and_then(|i| i.parse::<usize>().ok())
                else {
                    return Err(format!("unexpected dank16 slot name {name}"));
                };
                if index >= 16 {
                    return Err(format!("unexpected dank16 slot name {name}"));
                }
                let slot = format!("base{index:02X}");
                for (which, side) in [("dark", &mut dark_side), ("light", &mut light_side)] {
                    if let Some(hex) =
                        read_hex_optional(entry.get(which), &format!("dank16 {name} {which}"))?
                    {
                        side.insert(slot.clone(), hex.to_string());
                    }
                }
            }
            base16.dark = Some(dark_side);
            base16.light = Some(light_side);
        }

        Self::assemble(mode, source, roles, base16)
    }

    fn assemble(
        mode: Mode,
        source: Source,
        roles: BTreeMap<String, Swatch>,
        base16: Base16,
    ) -> Result<Self, String> {
        if roles.is_empty() {
            return Err("palette has no roles".into());
        }
        let mut palette = Palette {
            version: SUPPORTED_VERSION,
            seq: 0,
            hash: String::new(),
            mode,
            source,
            roles,
            base16,
        };
        palette.hash = palette.compute_hash();
        Ok(palette)
    }
}

/// Rebuild the 16 ANSI slots from noctalia's flat terminal roles so the
/// canonical palette keeps a base16 both modes can render, like every other
/// producer's palette.
fn base16_from_terminal(roles: &BTreeMap<String, Swatch>) -> Base16 {
    let mut base16 = Base16::default();
    for mode in [Mode::Dark, Mode::Light] {
        let mut side = BTreeMap::new();
        for (prefix, first) in [("terminal_normal", 0usize), ("terminal_bright", 8)] {
            for (step, name) in TERMINAL_RAMP.iter().enumerate() {
                let Some(swatch) = roles.get(&format!("{prefix}_{name}")) else {
                    continue;
                };
                let hex = swatch.active(mode);
                if !hex.is_empty() {
                    side.insert(format!("base{:02X}", first + step), hex.to_string());
                }
            }
        }
        if !side.is_empty() {
            match mode {
                Mode::Dark => base16.dark = Some(side),
                Mode::Light => base16.light = Some(side),
            }
        }
    }
    base16
}

/// The eight ANSI names, in the order noctalia writes them.
const TERMINAL_RAMP: &[&str] = &[
    "black", "red", "green", "yellow", "blue", "magenta", "cyan", "white",
];

/// A slot below this is unreadable text on the palette's own background.
const MIN_TERMINAL_CONTRAST: f64 = 3.0;

fn hex_luminance(hex: &str) -> Option<f64> {
    let hex = hex.trim_start_matches('#');
    if hex.len() != 6 || !hex.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    let channel = |index: usize| -> Option<f64> {
        let value = u8::from_str_radix(&hex[index..index + 2], 16).ok()? as f64 / 255.0;
        Some(if value <= 0.03928 {
            value / 12.92
        } else {
            ((value + 0.055) / 1.055).powf(2.4)
        })
    };
    Some(0.2126 * channel(0)? + 0.7152 * channel(2)? + 0.0722 * channel(4)?)
}

fn contrast_ratio(a: &str, b: &str) -> Option<f64> {
    let (a, b) = (hex_luminance(a)?, hex_luminance(b)?);
    let (high, low) = if a > b { (a, b) } else { (b, a) };
    Some((high + 0.05) / (low + 0.05))
}

/// ANSI slots are derived, not published, so an unreadable one is a rendering
/// bug and not the producer's intent. A bright slot falls back to the normal
/// colour of the same name (`base01` is a background shade, not a green), and
/// anything still unreadable falls back to the foreground. ANSI 0 stays dark on
/// purpose: it is the "black" the palette asked for.
fn repair_readable_ramp(ramp: &mut BTreeMap<String, Swatch>, roles: &BTreeMap<String, Swatch>) {
    let Some(background) = roles.get("background").or_else(|| roles.get("surface")) else {
        return;
    };
    let foreground = roles
        .get("on_background")
        .or_else(|| roles.get("on_surface"));

    for mode in [Mode::Dark, Mode::Light] {
        let bg = background.active(mode).to_string();
        let fg = foreground
            .map(|swatch| swatch.active(mode).to_string())
            .unwrap_or_default();

        for ansi in 1..16usize {
            let prefix = if ansi < 8 {
                "terminal_normal"
            } else {
                "terminal_bright"
            };
            let name = TERMINAL_RAMP[ansi % 8];
            let key = format!("{prefix}_{name}");
            let Some(current) = ramp.get(&key).map(|s| s.active(mode).to_string()) else {
                continue;
            };
            let Some(ratio) = contrast_ratio(&current, &bg) else {
                continue;
            };
            if ratio >= MIN_TERMINAL_CONTRAST {
                continue;
            }

            let normal_key = format!("terminal_normal_{name}");
            let normal = ramp
                .get(&normal_key)
                .map(|s| s.active(mode).to_string())
                .filter(|hex| contrast_ratio(hex, &bg).is_some_and(|r| r >= MIN_TERMINAL_CONTRAST));
            let fallback = if ansi < 8 {
                fg.clone()
            } else {
                normal.unwrap_or(fg.clone())
            };
            if contrast_ratio(&fallback, &bg).is_some_and(|r| r > ratio) {
                if let Some(swatch) = ramp.get_mut(&key) {
                    match mode {
                        Mode::Dark => swatch.dark = fallback,
                        Mode::Light => swatch.light = fallback,
                    }
                }
            }
        }
    }
}

/// ANSI 0..15 -> base16 slot, in base16-shell's mapping. base16 orders slots by
/// intent (base08 is the red), not by ANSI number: reading `base00..base0F` as
/// colors 0..15 puts a surface where the shell's red belongs.
const ANSI_FROM_BASE16: [&str; 16] = [
    "base00", "base08", "base0B", "base0A", "base0D", "base0E", "base0C", "base05", "base03",
    "base09", "base01", "base02", "base04", "base06", "base0F", "base07",
];

/// dux's theme object, read from ~/.config/dms.../Common/Theme.qml. Keys that
/// matugen spells differently are renamed; `softPrimaryContainer` is the key
/// Theme.qml honours for an exact container color.
const DUX_THEME_ROLES: &[(&str, &str)] = &[
    ("primary", "primary"),
    ("on_primary", "primaryText"),
    ("primary_container", "softPrimaryContainer"),
    ("on_primary_container", "onPrimaryContainer"),
    ("secondary", "secondary"),
    ("secondary_container", "secondaryContainer"),
    ("on_secondary_container", "onSecondaryContainer"),
    ("tertiary", "tertiary"),
    ("tertiary_container", "tertiaryContainer"),
    ("on_tertiary_container", "onTertiaryContainer"),
    ("surface", "surface"),
    ("on_surface", "surfaceText"),
    ("surface_variant", "surfaceVariant"),
    ("on_surface_variant", "surfaceVariantText"),
    ("surface_tint", "surfaceTint"),
    ("background", "background"),
    ("on_background", "backgroundText"),
    ("outline", "outline"),
    ("outline_variant", "outlineVariant"),
    ("surface_container_lowest", "surfaceContainerLowest"),
    ("surface_container_low", "surfaceContainerLow"),
    ("surface_container", "surfaceContainer"),
    ("surface_container_high", "surfaceContainerHigh"),
    ("surface_container_highest", "surfaceContainerHighest"),
    ("surface_bright", "surfaceBright"),
    ("surface_dim", "surfaceDim"),
    ("inverse_surface", "inverseSurface"),
    ("inverse_on_surface", "inverseOnSurface"),
    ("inverse_primary", "inversePrimary"),
    ("error", "error"),
    ("on_error", "errorText"),
    ("error_container", "errorContainer"),
    ("on_error_container", "errorContainerText"),
    ("scrim", "scrim"),
];

/// noctalia's shell palette keys, captured from
/// ~/.config/noctalia/palettes/skwd-wall.json.
const NOCTALIA_CUSTOM_ROLES: &[(&str, &str)] = &[
    ("error", "mError"),
    ("hover", "mHover"),
    ("on_error", "mOnError"),
    ("on_hover", "mOnHover"),
    ("on_primary", "mOnPrimary"),
    ("on_secondary", "mOnSecondary"),
    ("on_surface", "mOnSurface"),
    ("on_surface_variant", "mOnSurfaceVariant"),
    ("on_tertiary", "mOnTertiary"),
    ("outline", "mOutline"),
    ("primary", "mPrimary"),
    ("secondary", "mSecondary"),
    ("shadow", "mShadow"),
    ("surface", "mSurface"),
    ("surface_variant", "mSurfaceVariant"),
    ("tertiary", "mTertiary"),
];

fn mode_of(value: &Value) -> Result<Mode, String> {
    value
        .get("mode")
        .and_then(Value::as_str)
        .and_then(Mode::parse)
        .ok_or("palette has no usable mode field".into())
}

/// `base0A` -> 10. usize::MAX marks a slot name outside `base00..base0F`.
fn slot_index(slot: &str) -> usize {
    slot.strip_prefix("base")
        .and_then(|hex| usize::from_str_radix(hex, 16).ok())
        .filter(|index| *index < 16)
        .unwrap_or(usize::MAX)
}

/// Colors are hex strings at the boundary. A number or `"red"` is refused
/// instead of being stored or invented into a default.
fn read_hex<'a>(value: &'a Value, context: &str) -> Result<&'a str, String> {
    read_hex_optional(Some(value), context)?
        .ok_or_else(|| format!("{context} is empty; it needs a #rrggbb color"))
}

/// A base16 side is optional, and both dux and skwd write `""` when a palette
/// only has one side. Empty means absent; anything else must be a real color.
fn read_hex_optional<'a>(
    value: Option<&'a Value>,
    context: &str,
) -> Result<Option<&'a str>, String> {
    let Some(value) = value else {
        return Ok(None);
    };
    let text = value
        .as_str()
        .ok_or_else(|| format!("{context} is not a string"))?;
    if text.is_empty() {
        return Ok(None);
    }
    if !is_hex(text) {
        return Err(format!("{context} is not a #rrggbb color: {text}"));
    }
    Ok(Some(text))
}

fn is_hex(text: &str) -> bool {
    text.len() == 7
        && text.starts_with('#')
        && text[1..].bytes().all(|byte| byte.is_ascii_hexdigit())
}

/// `colors.<role>.{dark,light}.color` - shared by noctalia and matugen.
fn roles_from_colors(value: &Value, label: &str) -> Result<BTreeMap<String, Swatch>, String> {
    let colors = value
        .get("colors")
        .and_then(Value::as_object)
        .ok_or_else(|| format!("{label} palette has no colors object"))?;
    let mut roles = BTreeMap::new();
    for (role, entry) in colors {
        let hex = |which: &str| -> Result<&str, String> {
            let value = entry
                .get(which)
                .and_then(|side| side.get("color"))
                .ok_or_else(|| format!("{label} role {role} lacks a {which} color"))?;
            read_hex(value, &format!("{label} role {role} {which}"))
        };
        roles.insert(
            role.clone(),
            Swatch {
                dark: hex("dark")?.into(),
                light: hex("light")?.into(),
            },
        );
    }
    Ok(roles)
}

/// Producer files disagree on hex case (`base0A` vs `base0a`); the canonical
/// palette uses uppercase so every lookup by name is stable.
fn normalize_slot(slot: &str) -> String {
    format!("base{:02X}", slot_index(slot))
}

fn color_obj(hex: &str) -> Value {
    let mut m = Map::new();
    m.insert("color".into(), Value::String(hex.to_string()));
    Value::Object(m)
}
