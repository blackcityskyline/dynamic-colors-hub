use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use dch::{
    catalog, config,
    palette::{Mode, Palette, Source},
    store,
};

mod participants;

const USAGE: &str = "\
dch - dynamic colors hub

The hub owns three things: the palette, the templates, and the scripts that
apply them. A shell keeps only its own interface, so nothing but dch re-themes
an application.

Short forms read ~/.config/dch/config.json; flags win over it.

  dch status [--mode dark|light] [--path PALETTE]
        who is the authority, is the palette intact, how many templates are on

  dch publish NAME
  dch publish <noctalia|capsule|dux> FILE --producer NAME --engine NAME
        [--wallpaper PATH] [--output NAME] [--path PALETTE]
        claim authority: store that palette as the current one

  dch apply [<noctalia|capsule|dux|skwd>] [--mode dark|light] [--path PALETTE]
        [--dir DIR] [--reload] [--force]
        hand the palette to a participant in the shape it reads natively. dux
        also receives the claimed wallpaper, which it reports to its greeter.
        No participant named means every one in config.json: this is the line a
        shell hook calls.

  dch claim <dux|skwd|noctalia> [--wallpaper PATH] [--output NAME]
        the line a wallpaper hook calls. When the participant moved the
        wallpaper, claim it and re-theme; when the event is the hub feeding
        that same wallpaper back, do nothing. skwd and noctalia also use this
        on start: a restore of an older wallpaper syncs to the authority
        instead of claiming it. dux's DankHooks pass the event name as argv[1],
        so `dch onWallpaperChanged PATH` and `dch onDankHooksStarted STATE` are
        accepted aliases.

  dch paint [<id>...] [--force]
        render the templates and run their scripts. Enabled ones by default.
        The engine is matugen, used as a renderer: it is fed the hub's palette
        and never told to look at a wallpaper.

  dch template
        list templates: on or off, what each reads and writes
  dch template on <id>...
  dch template off <id>...
        the switch. Nothing else decides whether a template runs.
  dch template add <id> <input> <output>... [--post-hook COMMAND]
  dch template remove <id>
  dch template import <catalog.toml>
        read a noctalia-shaped catalog in; relative paths resolve against the
        catalog's own directory

  dch render <noctalia|capsule|noctalia-custom|noctalia-tokens|dux|dux-theme|canonical>
        [--role NAME] [--mode dark|light] [--path PALETTE]
        print the palette in a participant's own format
  dch import <noctalia|dux> FILE --producer NAME --engine NAME
        [--wallpaper PATH] [--output NAME]
        read a participant's palette file and print the canonical palette

  ~/.config/dch/config.json
    { \"producers\": { \"skwd\": { \"format\": \"capsule\", \"file\": \"~/.cache/skwd-wall-v2/scheme.json\",
                                 \"engine\": \"skwd-iris\" } },
      \"participants\": { \"noctalia\": { \"dir\": \"~/.config/noctalia/palettes\", \"reload\": true } } }
  ~/.config/dch/templates.toml
    [templates.fish]
    input_path = \"~/dev/me/noctalia-user-templates/user-templates/fish-colors.fish\"
    output_path = \"~/.config/fish/colors.fish\"
    post_hook = \"\"
    enabled = true
";

/// Set when the binary is invoked as a DankHooks target: template chatter
/// must not become an on-screen toast.
static QUIET_HOOK: AtomicBool = AtomicBool::new(false);

#[derive(Default, Clone)]
struct Parsed {
    command: String,
    operands: Vec<String>,
    path: Option<PathBuf>,
    dir: Option<PathBuf>,
    producer: Option<String>,
    engine: Option<String>,
    wallpaper: Option<String>,
    output: Option<String>,
    role: Option<String>,
    mode: Option<Mode>,
    post_hook: Option<String>,
    force: bool,
    reload: bool,
}

const VALUE_FLAGS: &[&str] = &[
    "path",
    "dir",
    "producer",
    "engine",
    "wallpaper",
    "output",
    "role",
    "post-hook",
    "mode",
];

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|a| a == "-h" || a == "--help") {
        out(USAGE.to_string());
        return;
    }
    let parsed = match parse(&args) {
        Ok(parsed) => parsed,
        Err(e) => fail(&e, 2),
    };
    QUIET_HOOK.store(
        matches!(
            parsed.command.as_str(),
            "onWallpaperChanged" | "onDankHooksStarted"
        ),
        Ordering::Relaxed,
    );

    let result = match parsed.command.as_str() {
        "status" => status_of(&parsed),
        "render" => parsed
            .operands
            .first()
            .ok_or("render needs a target format".to_string())
            .and_then(|target| {
                read_canonical(&parsed).and_then(|palette| render(&palette, target, &parsed))
            }),
        "import" => import(&parsed),
        "publish" => publish(&parsed),
        "apply" => apply(&parsed),
        "claim" => claim(&parsed),
        // DankHooks runs the configured path as `exec PATH event value`, so the
        // binary itself can be the hook. These aliases are that contract, not
        // a second command set.
        "onWallpaperChanged" => hook_dux(&parsed, "claim"),
        "onDankHooksStarted" => hook_dux(&parsed, "apply"),
        "paint" => paint(&parsed),
        "template" => template(&parsed),
        other => {
            eprint!("{USAGE}");
            if other.is_empty() {
                fail("no command given", 2)
            }
            fail(&format!("unknown command: {other}"), 2)
        }
    };

    match result {
        Ok(out) => {
            if QUIET_HOOK.load(Ordering::Relaxed) {
                if !out.is_empty() {
                    append_hook_log(&out);
                }
            } else if !out.is_empty() {
                self::out(out);
            }
        }
        Err(e) => fail(&e, 1),
    }
}

/// A hook pipes this into a logger that can disappear mid-run. A broken pipe
/// is a finished job, not a panic.
fn out(body: String) {
    use std::io::Write;
    let _ = writeln!(std::io::stdout(), "{body}");
}

fn parse(args: &[String]) -> Result<Parsed, String> {
    let mut parsed = Parsed::default();
    let mut iter = args.iter();
    while let Some(arg) = iter.next() {
        if let Some(flag) = arg.strip_prefix("--") {
            match flag {
                "force" => {
                    parsed.force = true;
                    continue;
                }
                "reload" => {
                    parsed.reload = true;
                    continue;
                }
                _ => {}
            }
            // Check the name before taking the next argument, or a typo eats
            // the operand that follows it.
            if !VALUE_FLAGS.contains(&flag) {
                return Err(format!("unknown option: --{flag}"));
            }
            let value = iter
                .next()
                .ok_or_else(|| format!("--{flag} needs a value"))?;
            match flag {
                "path" => parsed.path = Some(PathBuf::from(value)),
                "dir" => parsed.dir = Some(PathBuf::from(value)),
                "producer" => parsed.producer = Some(value.clone()),
                "engine" => parsed.engine = Some(value.clone()),
                "wallpaper" => parsed.wallpaper = Some(value.clone()),
                "output" => parsed.output = Some(value.clone()),
                "role" => parsed.role = Some(value.clone()),
                "post-hook" => parsed.post_hook = Some(value.clone()),
                "mode" => {
                    parsed.mode =
                        Some(Mode::parse(value).ok_or_else(|| format!("unknown mode: {value}"))?)
                }
                other => return Err(format!("unknown option: --{other}")),
            }
            continue;
        }
        if parsed.command.is_empty() {
            parsed.command = arg.clone();
        } else {
            parsed.operands.push(arg.clone());
        }
    }
    Ok(parsed)
}

fn read_canonical(parsed: &Parsed) -> Result<Palette, String> {
    let path = parsed.path.clone().unwrap_or_else(store::palette_path);
    store::read(&path)
}

fn status_of(parsed: &Parsed) -> Result<String, String> {
    let palette = read_canonical(parsed)?;
    let mut text = status(&palette, parsed.mode);
    let loaded = catalog::load()?;
    let (on, total) = (loaded.enabled().len(), loaded.templates.len());
    text.push_str(&format!(
        "\ntemplates   {on} of {total} enabled ({})",
        catalog::path().display()
    ));
    Ok(text)
}

fn status(palette: &Palette, mode: Option<Mode>) -> String {
    let mode = mode.unwrap_or(palette.mode);
    let mode_str = mode.as_str();
    let mut lines = vec![
        format!("producer    {}", palette.source.producer),
        format!("engine      {}", palette.source.engine),
    ];
    if let Some(wallpaper) = &palette.source.wallpaper {
        lines.push(format!("wallpaper   {wallpaper}"));
    }
    if let Some(output) = &palette.source.output {
        lines.push(format!("output      {output}"));
    }
    lines.push(format!("mode        {}", palette.mode.as_str()));
    lines.push(format!("seq         {}", palette.seq));
    lines.push(format!("roles       {}", palette.roles.len()));
    lines.push(format!(
        "base16      {}",
        if palette.base16.active(mode).is_some() {
            format!("present for {mode_str}")
        } else {
            format!("MISSING for {mode_str}; terminal is not renderable in this mode")
        }
    ));
    lines.push(if palette.hash_matches() {
        format!("hash        {}", palette.hash)
    } else {
        format!(
            "hash        MISMATCH: recorded {}, recomputed {}",
            palette.hash,
            palette.compute_hash()
        )
    });
    lines.join("\n")
}

fn render(palette: &Palette, target: &str, parsed: &Parsed) -> Result<String, String> {
    let mut palette = palette.clone();
    if let Some(mode) = parsed.mode {
        palette.mode = mode;
    }

    if let Some(role) = &parsed.role {
        let Some(swatch) = palette.roles.get(role) else {
            eprintln!("dch: role {role} is not in the palette; nothing is invented for it");
            out("{}".to_string());
            std::process::exit(2);
        };
        return pretty(serde_json::json!({
            "mode": palette.mode.as_str(),
            "colors": {
                role: {
                    "dark": { "color": swatch.dark },
                    "light": { "color": swatch.light },
                    "default": { "color": swatch.active(palette.mode) }
                }
            }
        }));
    }

    let value = value_for(&palette, target)?;
    if palette.base16.active(palette.mode).is_none() {
        eprintln!(
            "dch: base16 is missing for mode {}; terminal colors are not rendered",
            palette.mode.as_str()
        );
    }
    pretty(value)
}

fn value_for(palette: &Palette, target: &str) -> Result<serde_json::Value, String> {
    match target {
        "noctalia" | "capsule" => Ok(palette.to_noctalia()),
        "noctalia-custom" => Ok(palette.to_noctalia_custom()),
        "noctalia-tokens" => Ok(palette.to_noctalia_tokens()),
        "dux" => Ok(palette.to_dux()),
        "dux-theme" => Ok(palette.to_dux_theme()),
        "skwd" => Ok(palette.to_skwd_scheme()),
        "skwd-colors" => Ok(palette.to_skwd_colors()),
        "canonical" => serde_json::to_value(palette).map_err(|e| e.to_string()),
        other => Err(format!("unknown target: {other}")),
    }
}

/// Provenance is mandatory: a palette nobody can attribute cannot be audited.
fn source_from(parsed: &Parsed) -> Result<Source, String> {
    Ok(Source {
        producer: parsed
            .producer
            .clone()
            .ok_or("--producer is required: the palette must record who made it")?,
        engine: parsed
            .engine
            .clone()
            .ok_or("--engine is required: the palette must record how it was extracted")?,
        wallpaper: parsed.wallpaper.clone(),
        output: parsed.output.clone(),
        claimed_at: None,
    })
}

/// The two verbs that read a participant's file differ only in whether the
/// result is printed or stored. `dch publish skwd` is the same call with the
/// producer taken from config.json.
fn produce(parsed: &Parsed, fallback_mode: Mode) -> Result<Palette, String> {
    let (format, file, source) = match parsed.operands.len() {
        2 => (
            parsed.operands[0].clone(),
            parsed.operands[1].clone(),
            source_from(parsed)?,
        ),
        1 => {
            let name = &parsed.operands[0];
            let producer = config::load()?.producer(name)?;
            let source = Source {
                producer: name.clone(),
                engine: producer.engine.clone().unwrap_or_default(),
                wallpaper: parsed.wallpaper.clone(),
                output: parsed.output.clone(),
                claimed_at: None,
            };
            (producer.format, file_of(&producer.file), source)
        }
        _ => return Err("needs a producer name, or a format and a file".into()),
    };

    let text = std::fs::read_to_string(&file).map_err(|e| format!("{file}: {e}"))?;
    let value: serde_json::Value =
        serde_json::from_str(&text).map_err(|e| format!("{file}: malformed JSON: {e}"))?;
    match format.as_str() {
        "noctalia" | "capsule" => Palette::from_noctalia(&value, source),
        "noctalia-flat" => Palette::from_noctalia_flat(&value, source, fallback_mode),
        "matugen" => Palette::from_matugen(&value, source),
        "dux" => Palette::from_dux(&value, source),
        other => Err(format!("unknown palette format: {other}")),
    }
}

fn file_of(raw: &str) -> String {
    config::expand(raw).display().to_string()
}

fn current_mode(path: &Path) -> Mode {
    store::read(path)
        .map(|palette| palette.mode)
        .unwrap_or(Mode::Dark)
}

fn import(parsed: &Parsed) -> Result<String, String> {
    let fallback = current_mode(&store::palette_path());
    pretty(serde_json::to_value(produce(parsed, fallback)?).map_err(|e| e.to_string())?)
}

fn publish(parsed: &Parsed) -> Result<String, String> {
    let path = parsed.path.clone().unwrap_or_else(store::palette_path);
    // Only a missing artifact starts a new chain. A malformed one is refused
    // loudly instead of being overwritten with seq 1.
    let current = if path.exists() {
        Some(store::read(&path)?)
    } else {
        None
    };
    let fallback = current
        .as_ref()
        .map(|palette| palette.mode)
        .unwrap_or(Mode::Dark);
    let mut palette = produce(parsed, fallback)?;
    // A producer file without a mode (noctalia's flat output) keeps the mode
    // the hub is already in; the palette carries both sides either way.
    if let Some(mode) = parsed.mode {
        palette.mode = mode;
    }
    // A claim outranks what is stored even when the colors match: the wallpaper
    // moved, and seq is the only record that it moved.
    palette.seq = current.map(|palette| palette.seq + 1).unwrap_or(1);
    palette.source.claimed_at = Some(
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|since| since.as_secs())
            .unwrap_or_default(),
    );
    palette.hash = palette.compute_hash();
    store::write(&path, &palette)?;
    Ok(format!(
        "published  {}\nproducer   {} ({})\nseq        {}\nroles      {}\nhash       {}",
        path.display(),
        palette.source.producer,
        palette.source.engine,
        palette.seq,
        palette.roles.len(),
        palette.hash
    ))
}

/// The hook entry point. One command, called on a wallpaper event and on a
/// participant start: it decides whether the event is a claim or an effect,
/// and only a claim writes a new palette.
fn claim(parsed: &Parsed) -> Result<String, String> {
    let shell = parsed
        .operands
        .first()
        .ok_or("claim needs a participant: dux, skwd or noctalia")?
        .clone();
    if shell != "dux" && shell != "skwd" && shell != "noctalia" {
        return Err(format!("claim knows dux, skwd and noctalia, not {shell}"));
    }

    // Two hooks can fire for one wallpaper change (the authority's and the
    // fed participant's). Serialize them so the second sees the new authority.
    let _guard = store::Lock::acquire(&store::state_dir().join("claim.lock"))?;

    let canonical = store::read(&store::palette_path()).ok();
    let config = config::load()?;
    let producer = config.producer(&shell)?;
    let (wallpaper, output, applied_at) =
        participants::observe(&shell, parsed, canonical.as_ref())?;
    let Some(wallpaper) = wallpaper else {
        return Ok(format!(
            "claim {shell}: no wallpaper to read; nothing claimed"
        ));
    };
    let explicit = parsed.wallpaper.is_some() || participants::noctalia::event_path().is_some();

    if let Some(current) = &canonical {
        if current.source.wallpaper.as_deref() == Some(wallpaper.as_str()) {
            if shell == "skwd" {
                // A daemon restore or the hub feeding this same wallpaper back.
                // The daemon may finish its theme pass after this hook; give it
                // time, then make sure its files are still the hub's.
                std::thread::sleep(std::time::Duration::from_millis(1200));
                return heal_skwd(parsed);
            }
            if shell == "noctalia" {
                // Same wallpaper is no reason to trust the shell's artifact:
                // a cold start with the authority's wallpaper must still get
                // the canonical palette. apply is a no-op when it matches.
                return apply_named("noctalia", parsed);
            }
            return Ok(format!(
                "claim {shell}: {wallpaper} is already the authority; event is an effect"
            ));
        }

        if shell == "skwd" && participants::skwd::restored_old(&wallpaper) {
            // skwd came back showing the wallpaper it already had. Do not claim
            // it: sync skwd to whoever moved the wallpaper while it was off.
            std::thread::sleep(std::time::Duration::from_millis(300));
            return heal_skwd(parsed);
        }

        // noctalia fires wallpaper_changed for its own persisted wallpaper on
        // start. No event path (or the path the hub last fed) is a restore:
        // sync it to the authority instead of stealing it.
        if shell == "noctalia"
            && (!explicit
                || participants::noctalia::recorded()
                    .map(|last| last == wallpaper)
                    .unwrap_or(true))
        {
            return apply_named("noctalia", parsed);
        }
    }

    if shell == "noctalia" {
        // Noctalia's own generator produces the palette for its wallpaper
        // change; the hub only reads the result.
        participants::noctalia::produce(&wallpaper)?;
        participants::noctalia::record_wallpaper(&wallpaper);
    } else {
        // The producer writes its palette after the wallpaper changes. Claiming
        // before that would publish the previous wallpaper's colors.
        wait_palette_fresh(&config::expand(&producer.file), applied_at)?;
    }

    let mut claim = parsed.clone();
    claim.command = "publish".into();
    claim.operands = vec![shell.clone()];
    claim.producer = None;
    claim.engine = None;
    claim.wallpaper = Some(wallpaper.clone());
    claim.output = output.clone();
    claim.mode = canonical.as_ref().map(|current| current.mode);
    let published = publish(&claim)?;

    let mut apply_all = parsed.clone();
    apply_all.command = "apply".into();
    apply_all.operands = Vec::new();
    let applied = apply(&apply_all)?;
    Ok(format!("{published}\n{applied}"))
}

fn apply_named(shell: &str, parsed: &Parsed) -> Result<String, String> {
    let mut request = parsed.clone();
    request.command = "apply".into();
    request.operands = vec![shell.to_string()];
    apply(&request)
}

/// A DankHooks invocation: argv[1] is the event name, argv[2] the value. The
/// value is the wallpaper for `onWallpaperChanged`; the start event ignores it.
fn hook_dux(parsed: &Parsed, verb: &str) -> Result<String, String> {
    let mut request = parsed.clone();
    request.command = verb.into();
    request.operands = vec!["dux".into()];
    if verb == "claim" && request.wallpaper.is_none() {
        request.wallpaper = parsed.operands.first().cloned();
    }
    match verb {
        "claim" => claim(&request),
        _ => apply(&request),
    }
}

/// A daemon that restores or re-themes after the hook can land on top of the
/// files the hub just wrote. Apply once more after it settles: the content
/// check makes the second pass a no-op unless something got overwritten. The
/// same-wallpaper path arrives before skwd's theme pass, so wait for that pass
/// first or the heal runs against the previous scheme and the daemon wins.
fn heal_skwd(parsed: &Parsed) -> Result<String, String> {
    let participant = config::load()?.participant("skwd");
    let dir = participant
        .dir
        .as_deref()
        .map(config::expand)
        .unwrap_or_else(|| store::applied_dir("skwd"));
    participants::skwd::wait_theme_pass(&dir, &dir.join("outputs.json"));
    let first = apply_named("skwd", parsed)?;
    std::thread::sleep(std::time::Duration::from_millis(1200));
    let second = apply_named("skwd", parsed)?;
    Ok(format!("{first}\n{second}"))
}

/// Wait until the producer file has been written for this wallpaper event.
/// A timeout is an error: publishing the previous wallpaper's colors is worse
/// than leaving the authority untouched and saying so in the hook output.
fn wait_palette_fresh(file: &Path, applied_at: Option<SystemTime>) -> Result<(), String> {
    let Some(applied_at) = applied_at else {
        return Ok(());
    };
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
    while std::time::Instant::now() < deadline {
        if fs::metadata(file)
            .and_then(|m| m.modified())
            .map(|at| at >= applied_at)
            .unwrap_or(false)
        {
            return Ok(());
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    Err(format!(
        "{} was not rewritten for this wallpaper change; not claiming stale colors",
        file.display()
    ))
}

fn apply(parsed: &Parsed) -> Result<String, String> {
    let palette = read_canonical(parsed)?;
    let all = parsed.operands.is_empty();
    let shells: Vec<String> = if all {
        config::load()?.participants.keys().cloned().collect()
    } else {
        parsed.operands.clone()
    };
    if shells.is_empty() {
        return Err(format!(
            "{} names no participants, so there is nothing to hand the palette to",
            config::path().display()
        ));
    }

    let mut log = Vec::new();
    for shell in &shells {
        log.extend(apply_one(shell, &palette, parsed)?);
    }
    // The hub applies the templates itself. A shell that was named on the
    // command line is being reconfigured, not repainted, so it stops there.
    if all {
        // A bare apply is a hook line: a palette with no templates to paint is
        // a valid state, not a failed hook. `dch paint` still refuses.
        log.extend(paint_with(&palette, &[], parsed.force, false)?);
    }
    Ok(log.join("\n"))
}

fn apply_one(shell: &str, palette: &Palette, parsed: &Parsed) -> Result<Vec<String>, String> {
    let bodies = participants::artifacts(shell)?;
    let mut palette = palette.clone();
    if let Some(mode) = parsed.mode {
        palette.mode = mode;
    }
    if palette.base16.active(palette.mode).is_none() {
        eprintln!(
            "dch: base16 is missing for mode {}; terminal colors are not written",
            palette.mode.as_str()
        );
    }

    let participant = config::load()?.participant(shell);
    let dir = parsed
        .dir
        .clone()
        .or_else(|| participant.dir.as_deref().map(config::expand))
        .unwrap_or_else(|| store::applied_dir(shell));
    let stamp = format!("{} {}", palette.hash, palette.mode.as_str());
    let stamp_path = dir.join("applied.stamp");

    // The stamp alone is not enough: a daemon that re-themes itself (skwd on a
    // restore, dux after generating) writes over these files. Content, not the
    // stamp, decides whether the artifact is still the hub's.
    let expected: Vec<(&'static str, &'static str, String)> = bodies
        .iter()
        .map(|(target, name)| {
            let body = pretty(value_for(&palette, target)?)?;
            Ok((*target, *name, body))
        })
        .collect::<Result<_, String>>()?;
    let complete = expected.iter().all(|(_, name, body)| {
        fs::read_to_string(dir.join(name))
            .map(|s| &s == body)
            .unwrap_or(false)
    });

    // The palette carries the wallpaper, and dux reports it to its greeter and
    // lockscreen. Check the live value every time: a stamp survives reboots,
    // so an unchanged stamp cannot prove dux still shows the right image.
    let mut log = Vec::new();
    let mut live_changed = false;
    if shell == "dux" {
        log.extend(participants::dux::sync_wallpaper(&palette));
    }
    if shell == "noctalia" {
        let (lines, changed) = participants::noctalia::sync_wallpaper(&palette);
        log.extend(lines);
        live_changed = changed;
    }
    if shell == "skwd" {
        let (lines, changed) = participants::skwd::sync_wallpaper(&palette, &dir);
        log.extend(lines);
        live_changed = changed;
    }

    if !parsed.force
        && !live_changed
        && complete
        && fs::read_to_string(&stamp_path)
            .map(|s| s == stamp)
            .unwrap_or(false)
    {
        // Idempotency is by hash and mode, never by mtime or seq.
        log.push(format!(
            "{shell}: already current ({}), {}",
            palette.hash,
            dir.display()
        ));
        return Ok(log);
    }

    for (_, name, body) in &expected {
        let file = dir.join(name);
        store::write_file(&file, body)?;
        log.push(format!("wrote      {}", file.display()));
    }
    store::write_file(&stamp_path, &stamp)?;

    if parsed.reload || participant.reload {
        log.extend(participants::reload(shell)?);
    }
    log.push(format!("applied    {shell}"));
    Ok(log)
}

fn paint(parsed: &Parsed) -> Result<String, String> {
    let mut palette = read_canonical(parsed)?;
    if let Some(mode) = parsed.mode {
        palette.mode = mode;
    }
    paint_with(&palette, &parsed.operands, parsed.force, true).map(|log| log.join("\n"))
}

/// Paint idempotency key. The selected ids are part of it: painting one
/// template must not make a later "paint everything" look done, or the other
/// templates never render.
fn paint_stamp(palette: &Palette, catalog_digest: &str, chosen: &[&String]) -> String {
    let selected: Vec<&str> = chosen.iter().map(|id| id.as_str()).collect();
    format!(
        "{} {} {catalog_digest} {}",
        palette.hash,
        palette.mode.as_str(),
        digest(&selected.join(","))
    )
}

/// Render the named templates, or every enabled one when none are named. The
/// stamp carries the palette hash, the mode, the catalog digest and the
/// selection, so enabling a template repaints and a subset paint stays a subset.
fn paint_with(
    palette: &Palette,
    ids: &[String],
    force: bool,
    strict: bool,
) -> Result<Vec<String>, String> {
    let loaded = catalog::load()?;
    if loaded.templates.is_empty() {
        if !strict {
            return Ok(vec![format!(
                "templates  none in {}; nothing painted",
                catalog::path().display()
            )]);
        }
        return Err(format!(
            "{} is empty: add one with `dch template add`, import one with `dch template import`",
            catalog::path().display()
        ));
    }
    let chosen: Vec<&String> = if ids.is_empty() {
        loaded.enabled().iter().map(|(id, _)| *id).collect()
    } else {
        ids.iter()
            .map(|id| {
                loaded
                    .templates
                    .get(id)
                    .map(|_| id)
                    .ok_or_else(|| format!("no template {id} in {}", catalog::path().display()))
            })
            .collect::<Result<Vec<_>, _>>()?
    };
    if chosen.is_empty() {
        if !strict {
            return Ok(vec![format!(
                "templates  none enabled; {} has {} of them off",
                catalog::path().display(),
                loaded.templates.len()
            )]);
        }
        return Err(format!(
            "no template is enabled; {} has {} of them off",
            catalog::path().display(),
            loaded.templates.len()
        ));
    }

    if palette.base16.active(palette.mode).is_none() {
        eprintln!(
            "dch: base16 is missing for mode {}; base16.* reads empty",
            palette.mode.as_str()
        );
    }

    let dir = store::state_dir();
    let stamp_path = dir.join("painted.stamp");
    let catalog_digest = digest(&toml::to_string_pretty(&loaded).map_err(|e| e.to_string())?);
    let stamp = paint_stamp(palette, &catalog_digest, &chosen);
    if !force
        && fs::read_to_string(&stamp_path)
            .map(|s| s == stamp)
            .unwrap_or(false)
    {
        return Ok(vec![format!("painted: already current ({})", palette.hash)]);
    }

    let palette_file = dir.join("matugen-palette.json");
    store::write_file(
        &palette_file,
        &serde_json::to_string_pretty(&palette.to_renderer()).map_err(|e| e.to_string())?,
    )?;
    let config_file = dir.join("matugen.toml");
    store::write_file(&config_file, &loaded.matugen_config(&chosen))?;

    run(
        "matugen",
        &[
            "-c".into(),
            config_file.display().to_string(),
            "json".into(),
            palette_file.display().to_string(),
        ],
    )?;
    run_hooks(&loaded, &chosen, palette.mode.as_str());
    store::write_file(&stamp_path, &stamp)?;
    Ok(vec![format!(
        "painted    {} template(s) with matugen ({})",
        chosen.len(),
        palette.mode.as_str()
    )])
}

/// Template hooks each configure one application and none of them reads
/// another's output, so they all run at once. Serially they were the whole
/// cost of a paint: a shell start per hook, forty times over.
fn run_hooks(loaded: &catalog::Catalog, chosen: &[&String], mode: &str) {
    let hooks = loaded.hooks(chosen, mode);
    let failures = std::thread::scope(|scope| {
        let handles: Vec<_> = hooks
            .iter()
            .map(|(id, hook)| scope.spawn(move || (id, run("sh", &["-c".into(), hook.clone()]))))
            .collect();
        handles
            .into_iter()
            .filter_map(|handle| match handle.join() {
                Ok((id, Err(error))) => Some(format!("{id}: {error}")),
                Ok((_, Ok(()))) => None,
                Err(_) => Some("hook panicked".to_string()),
            })
            .collect::<Vec<_>>()
    });
    for failure in failures {
        eprintln!("dch: hook failed: {failure}");
    }
}

/// The template interface: what is on, what is off, and the file behind it.
fn template(parsed: &Parsed) -> Result<String, String> {
    let verb = parsed.operands.first().cloned().unwrap_or_default();
    let mut loaded = catalog::load()?;

    if verb.is_empty() || verb == "list" {
        if loaded.templates.is_empty() {
            return Err(format!(
                "{} is empty: `dch template add <id> <input> <output>` or `dch template import <catalog.toml>`",
                catalog::path().display()
            ));
        }
        let mut lines = Vec::new();
        for (id, template) in &loaded.templates {
            let state = if template.enabled { "on " } else { "off" };
            let outputs = template.output_path.paths().join(", ");
            lines.push(format!("{state}  {id}"));
            lines.push(format!("      in   {}", template.input_path));
            lines.push(format!("      out  {outputs}"));
            if let Some(hook) = &template.post_hook {
                lines.push(format!("      hook {hook}"));
            }
        }
        return Ok(lines.join("\n"));
    }

    let path = catalog::path();
    match verb.as_str() {
        "on" | "off" => {
            let enabled = verb == "on";
            let ids = tail(&parsed.operands);
            if ids.is_empty() {
                return Err(format!("template {verb} needs at least one id"));
            }
            for id in &ids {
                loaded.set_enabled(id, enabled)?;
            }
            catalog::write(&loaded)?;
            Ok(format!(
                "{}  {} in {}",
                if enabled { "enabled" } else { "disabled" },
                ids.join(", "),
                path.display()
            ))
        }
        "add" => {
            let args = tail(&parsed.operands);
            if args.len() < 3 {
                return Err("template add needs <id> <input> <output>...".into());
            }
            let id = args[0].clone();
            let template = catalog::Template {
                input_path: args[1].clone(),
                output_path: catalog::PathList::from_vec(args[2..].to_vec()),
                post_hook: parsed.post_hook.clone(),
                enabled: true,
            };
            if !Path::new(&config::expand(&args[1])).is_file() {
                return Err(format!(
                    "{} is not a file; a template that reads nothing writes garbage",
                    args[1]
                ));
            }
            let fresh = loaded.add(&id, template);
            catalog::write(&loaded)?;
            Ok(format!(
                "{}       {id} in {}",
                if fresh { "added" } else { "updated" },
                path.display()
            ))
        }
        "remove" => {
            let ids = tail(&parsed.operands);
            if ids.is_empty() {
                return Err("template remove needs an id".into());
            }
            let mut removed = Vec::new();
            for id in &ids {
                if loaded.remove(id) {
                    removed.push(id.clone());
                }
            }
            if removed.is_empty() {
                return Err(format!("no template named {}", ids.join(", ")));
            }
            catalog::write(&loaded)?;
            Ok(format!("removed    {}", removed.join(", ")))
        }
        "import" => {
            let manifests = tail(&parsed.operands);
            if manifests.is_empty() {
                return Err("template import needs at least one catalog file".into());
            }
            let mut log = Vec::new();
            for raw in &manifests {
                let manifest = config::expand(raw);
                for entry in catalog::import(&manifest)? {
                    let paths = entry.template.output_path.paths();
                    let unusable = entry.template.input_path.is_empty()
                        || paths.is_empty()
                        || paths.iter().any(|path| path.is_empty());
                    if unusable {
                        log.push(format!(
                            "skipped    {}: {}",
                            entry.id,
                            entry.notes.join("; ")
                        ));
                        continue;
                    }
                    let fresh = loaded.add(&entry.id, entry.template);
                    let mut note = if fresh { "imported" } else { "already" }.to_string();
                    if !entry.notes.is_empty() {
                        note.push_str(&format!(" ({})", entry.notes.join("; ")));
                    }
                    log.push(format!("{note:11} {}", entry.id));
                }
            }
            catalog::write(&loaded)?;
            log.push(format!("catalog    {}", path.display()));
            Ok(log.join("\n"))
        }
        other => Err(format!(
            "unknown template verb: {other} (list, on, off, add, remove, import)"
        )),
    }
}

fn tail(operands: &[String]) -> Vec<String> {
    operands.iter().skip(1).cloned().collect()
}

fn run(program: &str, args: &[String]) -> Result<(), String> {
    let output = Command::new(program)
        .args(args)
        .output()
        .map_err(|e| format!("{program}: {e}"))?;
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    if QUIET_HOOK.load(Ordering::Relaxed) {
        // A hook's stderr becomes an on-screen toast in dux. Template hooks
        // chat there on success, so keep it in the log; a real failure is
        // returned below and still surfaces.
        let mut entry = format!("$ {program} {}\n", args.join(" "));
        entry.push_str(&stdout);
        entry.push_str(&stderr);
        append_hook_log(&entry);
    } else {
        print!("{stdout}");
        eprint!("{stderr}");
    }
    if !output.status.success() {
        let tail = stderr.trim();
        let suffix = if tail.is_empty() {
            String::new()
        } else {
            format!(": {tail}")
        };
        return Err(format!(
            "{program} {} exited with {}{suffix}",
            args.join(" "),
            output.status.code().unwrap_or(-1)
        ));
    }
    Ok(())
}

fn append_hook_log(text: &str) {
    use std::io::Write;
    let path = store::state_dir().join("claim.log");
    if let Ok(mut file) = fs::OpenOptions::new().create(true).append(true).open(&path) {
        let _ = file.write_all(text.as_bytes());
        if !text.ends_with('\n') {
            let _ = file.write_all(b"\n");
        }
    }
}

/// A digest short enough to read in a stamp file.
fn digest(text: &str) -> String {
    use sha2::{Digest, Sha256};
    let mut hasher = Sha256::new();
    hasher.update(text.as_bytes());
    let taken = hasher.finalize();
    taken
        .iter()
        .take(8)
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

fn pretty(value: serde_json::Value) -> Result<String, String> {
    serde_json::to_string_pretty(&value).map_err(|e| e.to_string())
}

fn fail(error: &str, code: i32) -> ! {
    eprintln!("dch: {error}");
    std::process::exit(code)
}

#[cfg(test)]
mod tests {
    use super::*;
    use dch::palette::Base16;

    fn palette() -> Palette {
        Palette {
            version: dch::palette::SUPPORTED_VERSION,
            seq: 1,
            hash: "sha256:0".into(),
            mode: Mode::Dark,
            source: Source {
                producer: "p".into(),
                engine: "e".into(),
                wallpaper: None,
                output: None,
                claimed_at: None,
            },
            roles: Default::default(),
            base16: Base16::default(),
        }
    }

    #[test]
    fn a_targeted_paint_stamp_does_not_cover_the_full_catalog() {
        let palette = palette();
        let a = "a".to_string();
        let b = "b".to_string();

        let one = paint_stamp(&palette, "catalog", &[&a]);
        let all = paint_stamp(&palette, "catalog", &[&a, &b]);

        assert_ne!(one, all, "a subset paint must not stamp the whole catalog");
        assert_eq!(one, paint_stamp(&palette, "catalog", &[&a]));
    }
}
