use std::path::{Path, PathBuf};

use dch::catalog::{self, Catalog, PathList, Template};

fn temp_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("dch-catalog-{}-{tag}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn template(input: &str, outputs: &[&str], enabled: bool) -> Template {
    Template {
        input_path: input.to_string(),
        output_path: PathList::from_vec(
            outputs.iter().map(|o| o.to_string()).collect::<Vec<_>>(),
        ),
        post_hook: None,
        enabled,
    }
}

/// The config matugen was built to read, checked against the live binary in
/// the contract tests rather than against a guess of its schema.
#[test]
fn matugen_config_names_paths_as_absolute_and_disabled_as_absent() {
    let mut catalog = Catalog::default();
    catalog.add("fish", template("~/tpl/fish.fish", &["~/fish/colors.fish"], true));
    catalog.add("off-one", template("~/tpl/x", &["~/x"], false));

    let ids: Vec<&String> = catalog.enabled().iter().map(|(id, _)| *id).collect();
    let body = catalog.matugen_config(&ids, "dark");

    assert!(body.starts_with("[config]\n"), "matugen requires the table");
    assert!(body.contains("[templates.fish]\n"));
    assert!(
        !body.contains("off-one"),
        "a disabled template is not handed to the engine at all"
    );
    assert!(
        body.contains("input_path = \"/"),
        "tilde never reaches matugen: {body}"
    );
    assert!(!body.contains("~/"), "paths must be absolute: {body}");
}

#[test]
fn one_template_writing_two_files_keeps_both_outputs() {
    let mut catalog = Catalog::default();
    let mut qt = template("qt.tpl", &["~/qt5/a", "~/qt6/a"], true);
    qt.post_hook = Some("bash apply.sh".into());
    catalog.add("qt", qt);

    let ids: Vec<&String> = catalog.enabled().iter().map(|(id, _)| *id).collect();
    let body = catalog.matugen_config(&ids, "dark");
    assert!(
        !body.contains("output_path = ["),
        "matugen 4 writes only the last path of an array: {body}"
    );
    assert!(body.contains("output_path = \"/"), "absolute paths: {body}");
    assert_eq!(
        body.matches("input_path =").count(),
        2,
        "every destination needs its own template entry: {body}"
    );
    assert_eq!(
        body.matches("post_hook =").count(),
        1,
        "the hook runs once, not once per destination: {body}"
    );
}

#[test]
fn the_hub_substitutes_the_mode_into_hooks_because_matugen_does_not() {
    let mut catalog = Catalog::default();
    let mut fish = template("in", &["out"], true);
    fish.post_hook = Some("bash apply.sh {{ mode }}".into());
    catalog.add("fish", fish);

    let ids: Vec<&String> = catalog.enabled().iter().map(|(id, _)| *id).collect();
    let body = catalog.matugen_config(&ids, "light");
    assert!(
        body.contains("apply.sh light"),
        "the mode is resolved before the hook is handed over: {body}"
    );
}

#[test]
fn a_catalog_roundtrips_through_its_own_file() {
    let dir = temp_dir("roundtrip");
    let path = dir.join("templates.toml");
    let mut catalog = Catalog::default();
    catalog.add("fish", template("~/in.fish", &["~/out.fish"], true));
    catalog.add("mpv", template("~/in.conf", &["~/out.conf"], false));
    catalog::write_to(&path, &catalog).unwrap();

    let read = catalog::read(&path).unwrap();
    assert_eq!(read.templates.len(), 2);
    assert!(read.templates["fish"].enabled);
    assert!(
        !read.templates["mpv"].enabled,
        "off stays off across a save"
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_switch_is_the_only_thing_deciding_what_painting_runs() {
    let mut catalog = Catalog::default();
    catalog.add("fish", template("in", &["out"], true));
    catalog.add("mpv", template("in", &["out"], true));

    catalog.set_enabled("mpv", false).unwrap();
    let names: Vec<&str> = catalog
        .enabled()
        .iter()
        .map(|(id, _)| id.as_str())
        .collect();
    assert_eq!(names, vec!["fish"]);

    let err = catalog.set_enabled("nope", true).unwrap_err();
    assert!(err.contains("no template nope"), "unexpected: {err}");
    assert!(err.contains("fish, mpv"), "the list must be shown: {err}");
}

/// noctalia's built-in catalog, its community manifests and its settings
/// fragment are three spellings of the same three fields. Import has to speak
/// all three, because that is where the existing work lives.
#[test]
fn a_noctalia_catalog_imports_with_paths_resolved_to_the_manifest() {
    let dir = temp_dir("import");
    std::fs::write(dir.join("x.tpl"), "body").unwrap();
    let manifest = dir.join("builtin.toml");
    std::fs::write(
        &manifest,
        r#"[templates.x]
input_path = "./x.tpl"
output_path = ["$XDG_STATE_HOME/a", "$XDG_STATE_HOME/b"]
post_hook = "bash '{{ config_dir }}/apply.sh'"
undo_hook = "bash '{{ config_dir }}/undo.sh'"
"#,
    )
    .unwrap();

    let imported = catalog::import(&manifest).unwrap();
    assert_eq!(imported.len(), 1);
    let entry = &imported[0];
    assert_eq!(entry.id, "x");
    assert_eq!(entry.template.input_path, dir.join("x.tpl").display().to_string());
    assert_eq!(entry.template.output_path.paths().len(), 2);
    assert!(
        entry.template.output_path.paths()[0].starts_with('/'),
        "env vars are resolved at import: {}",
        entry.template.output_path.paths()[0]
    );
    let hook = entry.template.post_hook.as_ref().unwrap();
    assert_eq!(hook, &format!("bash '{}/apply.sh'", dir.display()));
    assert!(
        entry
            .notes
            .iter()
            .any(|note| note.contains("undo_hook is noctalia-only")),
        "a dropped field is reported: {:?}",
        entry.notes
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_settings_fragment_imports_the_user_templates_from_it() {
    let dir = temp_dir("settings-shape");
    std::fs::write(dir.join("y.tpl"), "body").unwrap();
    let manifest = dir.join("user-templates.toml");
    std::fs::write(
        &manifest,
        &format!(
            "[theme.templates.user.y]\ninput_path = \"{}\"\noutput_path = \"{}/out\"\n",
            dir.join("y.tpl").display(),
            dir.display()
        ),
    )
    .unwrap();

    let imported = catalog::import(&manifest).unwrap();
    assert_eq!(imported[0].id, "y");
    assert!(imported[0].template.enabled, "an import arrives on");

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_dynamic_path_is_resolved_once_and_stored_as_a_literal() {
    let dir = temp_dir("dynamic");
    let manifest = dir.join("dyn.toml");
    std::fs::write(dir.join("body.tpl"), "body").unwrap();
    std::fs::write(
        &manifest,
        &format!(
            "[templates.d]\ninput_path_dynamic = \"echo {}\"\noutput_path_dynamic = \"echo {}/out\"\n",
            dir.join("body.tpl").display(),
            dir.display()
        ),
    )
    .unwrap();

    let imported = catalog::import(&manifest).unwrap();
    assert_eq!(imported[0].template.input_path, dir.join("body.tpl").display().to_string());
    assert_eq!(
        imported[0].template.output_path.paths()[0],
        dir.join("out").display().to_string()
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_dynamic_output_that_prints_several_lines_is_several_destinations() {
    let dir = temp_dir("dynamic-many");
    let manifest = dir.join("dyn.toml");
    std::fs::write(dir.join("body.tpl"), "body").unwrap();
    std::fs::write(
        &manifest,
        &format!(
            "[templates.d]\ninput_path = \"{}\"\noutput_path_dynamic = \"printf '%s\\n%s\\n' {}/one {}/two\"\n",
            dir.join("body.tpl").display(),
            dir.display(),
            dir.display()
        ),
    )
    .unwrap();

    let imported = catalog::import(&manifest).unwrap();
    assert_eq!(
        imported[0].template.output_path.paths(),
        &[
            dir.join("one").display().to_string(),
            dir.join("two").display().to_string(),
        ],
        "one path per line, not one path with newlines in it"
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn an_entry_whose_dynamic_path_prints_nothing_is_skipped_not_stored() {
    let dir = temp_dir("dynamic-empty");
    let manifest = dir.join("dyn.toml");
    std::fs::write(&manifest, "[templates.d]\ninput_path_dynamic = \"true\"\noutput_path = \"out\"\n").unwrap();

    let imported = catalog::import(&manifest).unwrap();
    assert!(
        imported[0].template.input_path.is_empty(),
        "no path, so nothing usable was imported"
    );
    assert!(
        imported[0]
            .notes
            .iter()
            .any(|note| note.contains("printed no path")),
        "the reason is stated: {:?}",
        imported[0].notes
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_catalog_that_declares_nothing_says_so() {
    let dir = temp_dir("empty-manifest");
    let manifest = dir.join("nothing.toml");
    std::fs::write(&manifest, "[other]\nkey = 1\n").unwrap();

    let err = catalog::import(&manifest).unwrap_err();
    assert!(err.contains("declares nothing to import"), "unexpected: {err}");

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn tilde_and_xdg_variables_expand_and_nothing_else_is_claimed() {
    let home = std::env::var("HOME").unwrap();
    assert_eq!(
        catalog::expand("~/.config/fish/colors.fish"),
        Path::new(&home).join(".config/fish/colors.fish")
    );
    assert_eq!(
        catalog::expand("$XDG_CONFIG_HOME/dch/templates.toml").file_name().unwrap(),
        "templates.toml"
    );
    assert_eq!(catalog::expand("/etc/passwd"), PathBuf::from("/etc/passwd"));
}
