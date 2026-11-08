use std::path::PathBuf;

use dch::config;

fn write_config(body: &str, tag: &str) -> PathBuf {
    let path = std::env::temp_dir().join(format!("dch-config-{}-{}.json", std::process::id(), tag));
    std::fs::write(&path, body).unwrap();
    path
}

#[test]
fn a_producer_alias_carries_format_file_and_engine() {
    let path = write_config(
        r#"{ "producers": { "skwd": { "format": "capsule",
              "file": "/live/skwd.json", "engine": "skwd-iris" } } }"#,
        "alias",
    );
    let config = config::read(&path).unwrap();
    let producer = config.producer("skwd").unwrap();

    assert_eq!(producer.format, "capsule");
    assert_eq!(producer.engine.as_deref(), Some("skwd-iris"));
    assert_eq!(producer.file, "/live/skwd.json");
    std::fs::remove_file(&path).unwrap();
}

#[test]
fn a_producer_that_cannot_be_audited_is_refused() {
    let path = write_config(
        r#"{ "producers": { "ghost": { "format": "capsule", "file": "/x.json" },
                            "hollow": { "format": "capsule", "engine": "e" } } }"#,
        "audit",
    );
    let config = config::read(&path).unwrap();

    // No engine: nobody can say how the colors were extracted.
    assert!(config.producer("ghost").unwrap_err().contains("no engine"));
    // No file: there is nothing to claim from.
    assert!(config.producer("hollow").unwrap_err().contains("no file"));
    assert!(config
        .producer("typo")
        .unwrap_err()
        .contains("configured: ghost, hollow"));
    std::fs::remove_file(&path).unwrap();
}

#[test]
fn a_participant_without_an_entry_gets_the_hub_defaults() {
    let path = write_config(
        r#"{ "participants": { "noctalia": { "dir": "/shell/palettes", "reload": true } } }"#,
        "participant",
    );
    let config = config::read(&path).unwrap();

    let noctalia = config.participant("noctalia");
    assert_eq!(noctalia.dir.as_deref(), Some("/shell/palettes"));
    assert!(noctalia.reload);

    let unknown = config.participant("capsule");
    assert_eq!(unknown.dir, None);
    assert!(!unknown.reload);
    std::fs::remove_file(&path).unwrap();
}

#[test]
fn home_relative_paths_expand_and_absolute_ones_do_not() {
    let home = std::env::var_os("HOME").map(PathBuf::from).unwrap();
    assert_eq!(config::expand("~/.config/dch"), home.join(".config/dch"));
    assert_eq!(config::expand("~"), home);
    assert_eq!(config::expand("$HOME/x"), home.join("x"));
    assert_eq!(
        config::expand("/live/skwd.json"),
        PathBuf::from("/live/skwd.json")
    );
    assert_eq!(config::expand("relative"), PathBuf::from("relative"));
}
