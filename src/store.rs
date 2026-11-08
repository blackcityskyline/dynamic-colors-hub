use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};

use crate::palette::{Palette, SUPPORTED_VERSION};

pub const FILE_NAME: &str = "palette.json";
pub const LOCK_NAME: &str = "palette.lock";

pub fn state_dir() -> PathBuf {
    let base = match std::env::var_os("XDG_STATE_HOME") {
        Some(v) if !v.is_empty() => PathBuf::from(v),
        _ => {
            let home = std::env::var_os("HOME").expect("HOME is not set");
            PathBuf::from(home).join(".local/state")
        }
    };
    base.join("dch")
}

pub fn palette_path() -> PathBuf {
    state_dir().join(FILE_NAME)
}

/// Where an adapter puts the artifact a shell reads. Default is the hub's own
/// tree; `--dir` points it at a shell's palette directory when that shell can
/// only read colors from its own config.
pub fn applied_dir(shell: &str) -> PathBuf {
    state_dir().join("applied").join(shell)
}

pub fn read(path: &Path) -> Result<Palette, String> {
    let text = fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let palette: Palette = serde_json::from_str(&text)
        .map_err(|e| format!("{}: malformed palette: {e}", path.display()))?;
    if palette.version != SUPPORTED_VERSION {
        return Err(format!(
            "{}: palette version {} is not readable by this build (expects {})",
            path.display(),
            palette.version,
            SUPPORTED_VERSION
        ));
    }
    Ok(palette)
}

pub fn write(path: &Path, palette: &Palette) -> Result<(), String> {
    let body = serde_json::to_string_pretty(palette).map_err(|e| e.to_string())?;
    write_file(path, &body)
}

/// The same publish for an adapter artifact: lock the directory, write beside
/// the target, rename over it. A shell watching its palette file must never
/// read a half-written one.
pub fn write_file(path: &Path, body: &str) -> Result<(), String> {
    let dir = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;

    let _lock = Lock::acquire(&dir.join(LOCK_NAME))?;
    let name = path
        .file_name()
        .ok_or_else(|| format!("{} has no file name", path.display()))?
        .to_string_lossy()
        .into_owned();
    let tmp = dir.join(format!("{name}.dch-tmp"));
    // The artifact outlives the process: sync before the rename, or a power
    // loss can leave the new name pointing at nothing.
    let mut file = File::create(&tmp).map_err(|e| format!("{}: {e}", tmp.display()))?;
    file.write_all(body.as_bytes())
        .map_err(|e| format!("{}: {e}", tmp.display()))?;
    file.sync_all()
        .map_err(|e| format!("{}: {e}", tmp.display()))?;
    drop(file);
    fs::rename(&tmp, path).map_err(|e| format!("{}: {e}", path.display()))?;
    Ok(())
}

/// Advisory lock shared by every writer, held until dropped.
pub struct Lock(File);

impl Lock {
    pub fn acquire(path: &Path) -> Result<Self, String> {
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(path)
            .map_err(|e| format!("{}: {e}", path.display()))?;
        file.lock()
            .map_err(|e| format!("{}: {e}", path.display()))?;
        Ok(Self(file))
    }
}

impl Drop for Lock {
    fn drop(&mut self) {
        // A process that dies while holding it is released by the kernel.
        let _ = self.0.unlock();
    }
}
