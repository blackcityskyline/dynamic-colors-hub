use std::collections::BTreeMap;
use std::path::PathBuf;

use dch::palette::{Base16, Mode, Palette, Source, Swatch, SUPPORTED_VERSION};
use dch::store;

/// Values captured from ~/.config/noctalia/palettes/skwd-wall.json.
fn fixture() -> Palette {
    let mut roles = BTreeMap::new();
    for (role, dark, light) in [
        ("on_primary", "#68000b", "#ffffff"),
        ("on_surface", "#fedad7", "#291615"),
        ("primary", "#ffb3ae", "#bb001d"),
        ("surface", "#200e0d", "#fff8f7"),
    ] {
        roles.insert(role.to_string(), swatch(dark, light));
    }

    let mut dark_side = BTreeMap::new();
    let mut light_side = BTreeMap::new();
    for (slot, dark, light) in [
        ("base00", "#5e3f3c", "#ffdad7"),
        ("base07", "#fedad7", "#291615"),
        ("base08", "#ffb4ab", "#ba1a1a"),
        ("base0A", "#ffb3ae", "#b02c2e"),
        ("base0F", "#ffb877", "#8a4c00"),
    ] {
        dark_side.insert(slot.to_string(), dark.to_string());
        light_side.insert(slot.to_string(), light.to_string());
    }

    Palette {
        version: SUPPORTED_VERSION,
        seq: 7,
        hash: String::new(),
        mode: Mode::Dark,
        source: Source {
            producer: "skwd".into(),
            engine: "skwd-iris".into(),
            wallpaper: Some("/wallpapers/cube_prod.webp".into()),
            output: Some("LVDS-1".into()),
            claimed_at: None,
        },
        roles,
        base16: Base16 {
            dark: Some(dark_side),
            light: Some(light_side),
        },
    }
}

fn swatch(dark: &str, light: &str) -> Swatch {
    Swatch {
        dark: dark.into(),
        light: light.into(),
    }
}

fn source(producer: &str, engine: &str) -> Source {
    Source {
        producer: producer.into(),
        engine: engine.into(),
        wallpaper: None,
        output: None,
        claimed_at: None,
    }
}

fn temp_palette_path(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("dch-test-{}-{}", std::process::id(), tag));
    let _ = std::fs::remove_dir_all(&dir);
    dir.join("palette.json")
}

#[test]
fn noctalia_default_mirrors_the_active_mode() {
    let palette = fixture();
    let out = palette.to_noctalia();
    assert_eq!(out["colors"]["primary"]["default"]["color"], "#ffb3ae");
    assert_eq!(out["colors"]["primary"]["dark"]["color"], "#ffb3ae");
    assert_eq!(out["colors"]["primary"]["light"]["color"], "#bb001d");
    assert_eq!(out["is_dark_mode"], true);
    assert_eq!(out["base16"]["base00"], "#5e3f3c");
}

#[test]
fn flipping_the_mode_moves_default_but_not_the_hash() {
    let mut palette = fixture();
    palette.hash = palette.compute_hash();
    let before = palette.hash.clone();

    palette.mode = Mode::Light;
    assert_eq!(
        palette.to_noctalia()["colors"]["primary"]["default"]["color"],
        "#bb001d"
    );
    assert_eq!(palette.to_noctalia()["base16"]["base00"], "#ffdad7");
    assert_eq!(palette.hash, before, "mode is not a color change");
}

#[test]
fn dux_flattens_roles_per_mode_and_numbers_dank16_by_slot() {
    let out = fixture().to_dux();
    assert_eq!(out["mode"], "dark");
    assert_eq!(out["colors"]["dark"]["primary"], "#ffb3ae");
    assert_eq!(out["colors"]["light"]["primary"], "#bb001d");

    assert_eq!(out["dank16"]["color0"]["dark"], "#5e3f3c");
    assert_eq!(out["dank16"]["color7"]["dark"], "#fedad7");
    assert_eq!(out["dank16"]["color8"]["dark"], "#ffb4ab");
    assert_eq!(out["dank16"]["color10"]["dark"], "#ffb3ae");
    assert_eq!(out["dank16"]["color15"]["default"], "#ffb877");
    assert_eq!(out["dank16"]["color15"]["light"], "#8a4c00");
}

#[test]
fn noctalia_custom_palette_is_mode_keyed_with_camel_roles() {
    let out = fixture().to_noctalia_custom();

    assert_eq!(out["dark"]["mPrimary"], "#ffb3ae");
    assert_eq!(out["light"]["mPrimary"], "#bb001d");
    assert_eq!(out["dark"]["mSurface"], "#200e0d");
    assert_eq!(out["dark"]["mOnSurface"], "#fedad7");
    assert_eq!(
        out.get("colors"),
        None,
        "the shell palette is not the template palette"
    );
    assert_eq!(
        out["dark"].as_object().unwrap().len(),
        5,
        "the roles the fixture carries, plus the terminal noctalia requires"
    );
}

#[test]
fn noctalia_custom_terminal_falls_back_to_base16() {
    let out = fixture().to_noctalia_custom();

    // noctalia rejects the whole file when a mode has no terminal object, so a
    // producer that publishes only base16 still gets one.
    assert_eq!(out["dark"]["terminal"]["normal"]["black"], "#5e3f3c");
    assert_eq!(out["dark"]["terminal"]["normal"]["red"], "#ffb4ab");
    assert_eq!(out["light"]["terminal"]["normal"]["red"], "#ba1a1a");
    assert_eq!(
        out["dark"]["terminal"]["normal"]["yellow"], "#ffb3ae",
        "base0A is the yellow in base16, not the eighth ANSI slot"
    );
    assert_eq!(
        out["dark"]["terminal"]["bright"].get("yellow"),
        None,
        "a slot the producer did not publish stays absent"
    );
}

#[test]
fn noctalia_terminal_block_is_built_from_its_own_roles() {
    let mut palette = fixture();
    for (role, dark, light) in [
        ("terminal_background", "#131315", "#fcf8fb"),
        ("terminal_foreground", "#e5e1e4", "#1c1b1e"),
        ("terminal_normal_red", "#ffb4ab", "#ba1a1a"),
        ("terminal_bright_red", "#ff7a70", "#8f0009"),
    ] {
        palette.roles.insert(role.to_string(), swatch(dark, light));
    }

    let out = palette.to_noctalia_custom();
    assert_eq!(out["dark"]["terminal"]["background"], "#131315");
    assert_eq!(out["dark"]["terminal"]["normal"]["red"], "#ffb4ab");
    assert_eq!(out["dark"]["terminal"]["bright"]["red"], "#ff7a70");
    assert_eq!(out["light"]["terminal"]["normal"]["red"], "#ba1a1a");
    assert_eq!(
        out["dark"]["terminal"]["normal"].get("green"),
        None,
        "an unpublished slot stays absent instead of wearing a neighbour's color"
    );
}

#[test]
fn noctalia_tokens_are_flat_hex_for_every_role_in_both_modes() {
    let palette = fixture();
    let out = palette.to_noctalia_tokens();

    assert_eq!(out["dark"]["primary"], "#ffb3ae");
    assert_eq!(out["light"]["primary"], "#bb001d");
    for mode in ["dark", "light"] {
        assert_eq!(
            out[mode].as_object().unwrap().len(),
            palette.roles.len(),
            "a role the map omits makes noctalia fall back to its stock palette \
             without saying so"
        );
    }
    assert_eq!(out["dark"].get("base16"), None, "tokens are roles only");
}

#[test]
fn dux_theme_file_is_mode_keyed_flat_roles() {
    let out = fixture().to_dux_theme();

    assert_eq!(out["dark"]["primary"], "#ffb3ae");
    assert_eq!(out["light"]["primary"], "#bb001d");
    assert_eq!(out["dark"]["surfaceText"], "#fedad7");
    assert_eq!(out["dark"]["primaryText"], "#68000b");
    assert_eq!(
        out["dark"].get("on_surface"),
        None,
        "a raw matugen role name binds to nothing in dux and silently falls back"
    );
    assert_eq!(out.get("mode"), None, "custom theme files carry no mode");
    assert_eq!(out.get("dank16"), None);
}

#[test]
fn hash_ignores_provenance_and_covers_colors() {
    let mut palette = fixture();
    let hash = palette.compute_hash();

    palette.source.producer = "noctalia".into();
    palette.source.engine = "native".into();
    palette.seq = 99;
    assert_eq!(
        palette.compute_hash(),
        hash,
        "who produced it is not a color"
    );

    palette.roles.get_mut("primary").unwrap().dark = "#000000".into();
    assert_ne!(palette.compute_hash(), hash);
}

#[test]
fn a_noctalia_palette_imports_roles_but_only_the_mode_it_published() {
    let palette = fixture();
    let round = Palette::from_noctalia(&palette.to_noctalia(), palette.source.clone()).unwrap();

    assert_eq!(round.roles, palette.roles);
    assert_eq!(round.base16.dark, palette.base16.dark);
    assert_eq!(
        round.base16.light, None,
        "a noctalia file carries one mode; the unread side stays unread instead \
         of being filled from the other one"
    );
    assert_ne!(round.hash, palette.compute_hash());

    // Importing what that palette exports again is stable.
    let again = Palette::from_noctalia(&round.to_noctalia(), round.source.clone()).unwrap();
    assert_eq!(again.hash, round.hash);
}

#[test]
fn a_dux_palette_imports_back_to_the_same_hash() {
    let palette = fixture();
    let round = Palette::from_dux(&palette.to_dux(), palette.source.clone()).unwrap();

    assert_eq!(round.hash, palette.compute_hash());
    assert_eq!(round.roles, palette.roles);
    assert_eq!(round.base16.dark, palette.base16.dark);
}

#[test]
fn a_noctalia_flat_palette_rebuilds_base16_from_its_terminal_roles() {
    let value = serde_json::json!({
        "dark": {
            "primary": "#b9c3ff",
            "terminal_normal_red": "#ff0000",
            "terminal_bright_white": "#ffffff"
        },
        "light": {
            "primary": "#505b92",
            "terminal_normal_red": "#aa0000",
            "terminal_bright_white": "#dddddd"
        }
    });
    let source = Source {
        producer: "noctalia".into(),
        engine: "noctalia-m3".into(),
        wallpaper: Some("/wallpapers/x.webp".into()),
        output: None,
        claimed_at: None,
    };
    let palette = Palette::from_noctalia_flat(&value, source, Mode::Dark).unwrap();

    assert_eq!(palette.base16.dark.as_ref().unwrap()["base01"], "#ff0000");
    assert_eq!(palette.base16.light.as_ref().unwrap()["base01"], "#aa0000");
    assert_eq!(palette.base16.dark.as_ref().unwrap()["base0F"], "#ffffff");
}

#[test]
fn a_role_with_an_empty_side_renders_the_active_color_on_both_sides() {
    let mut palette = fixture();
    palette.roles.insert(
        "terminal_normal_red".into(),
        Swatch {
            dark: "#ff0000".into(),
            light: String::new(),
        },
    );
    palette.mode = Mode::Dark;

    let colors = &palette.to_renderer()["colors"];
    assert_eq!(colors["terminal_normal_red"]["light"]["color"], "#ff0000");
    assert_eq!(colors["terminal_normal_red"]["dark"]["color"], "#ff0000");
}

#[test]
fn noctalia_custom_hover_falls_back_to_tertiary() {
    let mut palette = fixture();
    palette
        .roles
        .insert("tertiary".into(), swatch("#aa88ff", "#442266"));
    palette
        .roles
        .insert("on_tertiary".into(), swatch("#101010", "#ffffff"));

    let out = palette.to_noctalia_custom();
    assert_eq!(out["dark"]["mHover"], "#aa88ff");
    assert_eq!(out["dark"]["mOnHover"], "#101010");
}

#[test]
fn a_matugen_palette_folds_lowercase_base16_slots_and_renders_terminals() {
    let value = serde_json::json!({
        "mode": "dark",
        "is_dark_mode": true,
        "colors": {
            "primary": {
                "dark": { "color": "#b9c3ff" },
                "light": { "color": "#505b92" },
                "default": { "color": "#b9c3ff" }
            }
        },
        "base16": {
            "base08": {
                "dark": { "color": "#ff0000" },
                "light": { "color": "#aa0000" }
            },
            "base0a": {
                "dark": { "color": "#ffff00" },
                "light": { "color": "#bbbb00" }
            }
        }
    });
    let source = Source {
        producer: "matugen".into(),
        engine: "matugen-m3".into(),
        wallpaper: Some("/wallpapers/x.webp".into()),
        output: None,
        claimed_at: None,
    };
    let palette = Palette::from_matugen(&value, source).unwrap();

    assert!(palette.base16.dark.as_ref().unwrap().contains_key("base0A"));
    assert_eq!(palette.base16.light.as_ref().unwrap()["base0A"], "#bbbb00");
    let renderer = palette.to_renderer();
    assert_eq!(
        renderer["colors"]["terminal_normal_red"]["dark"]["color"],
        "#ff0000"
    );
    assert_eq!(
        renderer["colors"]["terminal_normal_yellow"]["dark"]["color"],
        "#ffff00"
    );
}

#[test]
fn the_skwd_scheme_carries_only_roles_the_palette_has() {
    let palette = fixture();
    let out = palette.to_skwd_scheme();

    assert_eq!(
        out["colors"].as_object().unwrap().len(),
        palette.roles.len(),
        "the hub writes this file and may read it back as skwd's producer output"
    );
    assert!(out["dank16"]["color0"].is_object());
}

#[test]
fn write_then_read_roundtrips_and_leaves_no_temp() {
    let path = temp_palette_path("roundtrip");
    let mut palette = fixture();
    palette.hash = palette.compute_hash();

    store::write(&path, &palette).unwrap();
    let read = store::read(&path).unwrap();

    assert_eq!(read.mode, Mode::Dark);
    assert_eq!(read.roles["primary"].light, "#bb001d");
    assert_eq!(read.source.output.as_deref(), Some("LVDS-1"));
    assert!(read.hash_matches());
    assert!(!path.with_file_name("palette.json.dch-tmp").exists());
    assert!(path.with_file_name("palette.lock").exists());

    let _ = std::fs::remove_dir_all(path.parent().unwrap());
}

#[test]
fn a_newer_schema_version_is_refused_not_guessed() {
    let path = temp_palette_path("version");
    let mut palette = fixture();
    palette.version = SUPPORTED_VERSION + 1;
    store::write(&path, &palette).unwrap();

    let err = store::read(&path).unwrap_err();
    assert!(err.contains("version 2"), "unexpected error: {err}");

    let _ = std::fs::remove_dir_all(path.parent().unwrap());
}

#[test]
fn a_noctalia_flat_palette_keeps_the_mode_the_hub_is_in() {
    let value = serde_json::json!({
        "dark": { "primary": "#b9c3ff" },
        "light": { "primary": "#505b92" }
    });

    let palette =
        Palette::from_noctalia_flat(&value, source("noctalia", "noctalia-m3"), Mode::Light)
            .unwrap();

    assert_eq!(palette.mode, Mode::Light);
}

#[test]
fn a_non_string_color_is_refused_at_the_boundary() {
    let value = serde_json::json!({
        "mode": "dark",
        "colors": {
            "dark": { "primary": 123 },
            "light": { "primary": "#ffffff" }
        }
    });

    let err = Palette::from_dux(&value, source("dux", "dms-matugen")).unwrap_err();

    assert!(err.contains("dux role primary"), "unexpected error: {err}");
}

#[test]
fn a_color_that_is_not_hex_is_refused() {
    let value = serde_json::json!({
        "dark": { "primary": "red" },
        "light": { "primary": "#ffffff" }
    });

    let err = Palette::from_noctalia_flat(&value, source("noctalia", "noctalia-m3"), Mode::Dark)
        .unwrap_err();

    assert!(
        err.contains("not a #rrggbb color"),
        "unexpected error: {err}"
    );
}

#[test]
fn base16_slots_outside_base00_to_base0f_are_refused() {
    let noctalia = serde_json::json!({
        "mode": "dark",
        "colors": { "primary": { "dark": { "color": "#ffffff" }, "light": { "color": "#000000" } } },
        "base16": { "base10": "#ff0000" }
    });
    let err = Palette::from_noctalia(&noctalia, source("skwd", "skwd-iris")).unwrap_err();
    assert!(err.contains("base10"), "unexpected error: {err}");

    let matugen = serde_json::json!({
        "mode": "dark",
        "colors": { "primary": { "dark": { "color": "#ffffff" }, "light": { "color": "#000000" } } },
        "base16": { "baseFF": { "dark": { "color": "#ff0000" } } }
    });
    let err = Palette::from_matugen(&matugen, source("matugen", "matugen-m3")).unwrap_err();
    assert!(err.contains("baseFF"), "unexpected error: {err}");
}

#[test]
fn a_dank16_slot_past_the_terminal_palette_is_refused() {
    let value = serde_json::json!({
        "mode": "dark",
        "colors": {
            "dark": { "primary": "#ffffff" },
            "light": { "primary": "#000000" }
        },
        "dank16": { "color16": { "dark": "#ff0000", "light": "#aa0000" } }
    });

    let err = Palette::from_dux(&value, source("dux", "dms-matugen")).unwrap_err();

    assert!(err.contains("color16"), "unexpected error: {err}");
}

#[test]
fn an_empty_base16_side_is_absent_not_a_color() {
    // dux and skwd write "" for the side a dark-only palette does not have.
    let value = serde_json::json!({
        "mode": "dark",
        "colors": {
            "dark": { "primary": "#ffffff" },
            "light": { "primary": "#000000" }
        },
        "dank16": { "color0": { "dark": "#0a0f12", "light": "" } }
    });

    let palette = Palette::from_dux(&value, source("dux", "dms-matugen")).unwrap();

    assert_eq!(palette.base16.dark.as_ref().unwrap()["base00"], "#0a0f12");
    assert!(!palette
        .base16
        .light
        .as_ref()
        .unwrap()
        .contains_key("base00"));
}

#[test]
fn the_skwd_colors_file_omits_a_role_instead_of_writing_null() {
    let mut palette = fixture();
    palette.roles.remove("outline");

    let colors = palette.to_skwd_colors();

    assert!(
        colors.get("outline").is_none(),
        "skwd must not receive a null colour: {colors}"
    );
    assert!(
        !colors.to_string().contains("null"),
        "no role may be invented as null: {colors}"
    );
    assert_eq!(
        colors["surface"],
        palette.roles["surface"].active(palette.mode)
    );
}

#[test]
fn an_unreadable_bright_white_falls_back_to_the_foreground() {
    let mut palette = fixture();
    for (role, hex) in [
        ("background", "#101417"),
        ("on_background", "#dfe3e8"),
        ("on_surface", "#dfe3e8"),
    ] {
        palette.roles.insert(role.into(), swatch(hex, hex));
    }
    let side = palette.base16.dark.as_mut().unwrap();
    side.insert("base05".into(), "#dfe3e8".into());
    side.insert("base07".into(), "#353a3e".into());

    let colors = &palette.to_renderer()["colors"];
    assert_eq!(
        colors["terminal_bright_white"]["dark"]["color"], "#dfe3e8",
        "skwd's dark surface in base07 must not become the terminal's white"
    );
    assert_eq!(colors["terminal_normal_white"]["dark"]["color"], "#dfe3e8");
}

#[test]
fn an_unreadable_bright_accent_falls_back_to_its_normal_colour() {
    let mut palette = fixture();
    for (role, hex) in [("background", "#101417"), ("on_background", "#dfe3e8")] {
        palette.roles.insert(role.into(), swatch(hex, hex));
    }
    let side = palette.base16.dark.as_mut().unwrap();
    side.insert("base01".into(), "#181c20".into());
    side.insert("base0B".into(), "#91ca91".into());

    let colors = &palette.to_renderer()["colors"];
    assert_eq!(colors["terminal_normal_green"]["dark"]["color"], "#91ca91");
    assert_eq!(colors["terminal_bright_green"]["dark"]["color"], "#91ca91");
}

#[test]
fn a_readable_bright_colour_is_left_alone() {
    let mut palette = fixture();
    for (role, hex) in [("background", "#101417"), ("on_background", "#dfe3e8")] {
        palette.roles.insert(role.into(), swatch(hex, hex));
    }
    palette
        .base16
        .dark
        .as_mut()
        .unwrap()
        .insert("base0F".into(), "#ca9e91".into());

    let colors = &palette.to_renderer()["colors"];
    assert_eq!(colors["terminal_bright_cyan"]["dark"]["color"], "#ca9e91");
}
