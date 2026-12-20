//! Update policy: reading, writing, pinning, unpinning, and selecting whether an update may
//! install immediately, wait for `--now`, or must be refused read-only.

use super::place;
use serde_json::{Map, Value, json};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

pub(super) const MODE_FILE: &str = "update-mode.json";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Prior {
    Automatic,
    OnPress,
}

impl Prior {
    fn as_str(self) -> &'static str {
        match self {
            Prior::Automatic => "automatic",
            Prior::OnPress => "on-press",
        }
    }

    fn mode(self) -> Mode {
        match self {
            Prior::Automatic => Mode::Automatic,
            Prior::OnPress => Mode::OnPress,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Mode {
    Automatic,
    OnPress,
    Pinned { version: String, before: Prior },
}

impl Mode {
    pub(super) fn name(&self) -> &'static str {
        match self {
            Mode::Automatic => "automatic",
            Mode::OnPress => "on-press",
            Mode::Pinned { .. } => "pinned",
        }
    }

    pub(super) fn pinned_version(&self) -> Option<&str> {
        match self {
            Mode::Pinned { version, .. } => Some(version),
            _ => None,
        }
    }

    fn prior(&self) -> Prior {
        match self {
            Mode::Automatic => Prior::Automatic,
            Mode::OnPress => Prior::OnPress,
            Mode::Pinned { before, .. } => *before,
        }
    }
}

/// The update placement allowed by the stored policy before any install or waiting write runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Selection {
    Automatic,
    OnPress,
}

pub(super) enum ModeError {
    BadUsage(String),
    Failed(String),
}

enum Stored {
    Absent,
    Valid(Mode),
    /// The bytes were read but hold no valid mode: only `--mode` and `--unpin` replace them.
    Damaged(String),
    /// Reading the file failed for a reason other than its absence: every command that reads
    /// it fails and leaves it as it is.
    ReadError(String),
}

pub(super) fn home_error() -> String {
    "HOME is not set or is empty; cannot find the engine home".to_string()
}

/// `$HOME/.oneiron`.
pub(super) fn engine_home() -> Result<PathBuf, String> {
    let home = std::env::var_os("HOME")
        .filter(|value| !value.is_empty())
        .ok_or_else(home_error)?;
    Ok(PathBuf::from(home).join(".oneiron"))
}

fn mode_path() -> Result<PathBuf, String> {
    Ok(engine_home()?.join(MODE_FILE))
}

/// Checks the stored mode before any install or waiting write (including `--now`).
/// An absent file means `Automatic`; a pin, damaged bytes, or an unreadable mode file refuse
/// strictly read-only without mutating anything on disk.
pub(super) fn select(engine: &Path) -> Result<Selection, String> {
    match read_stored(&engine.join(MODE_FILE)) {
        Stored::Absent => Ok(Selection::Automatic),
        Stored::Valid(Mode::Pinned { version, .. }) => {
            Err(format!("update is pinned to version {version}"))
        }
        Stored::Valid(Mode::Automatic) => Ok(Selection::Automatic),
        Stored::Valid(Mode::OnPress) => Ok(Selection::OnPress),
        Stored::Damaged(message) | Stored::ReadError(message) => Err(message),
    }
}

/// Reads the stored mode for `--status`. Refuses a dangling engine link, damaged bytes, or
/// unreadable mode file.
pub(super) fn read_for_status(engine: &Path) -> Result<(PathBuf, Mode), String> {
    // A dangling engine link would otherwise look like an absent mode file.
    if engine.is_symlink() && !engine.is_dir() {
        return Err(format!("not a directory {}", engine.display()));
    }
    let path = engine.join(MODE_FILE);
    let mode = match read_stored(&path) {
        Stored::Absent => Mode::Automatic,
        Stored::Valid(mode) => mode,
        Stored::Damaged(message) | Stored::ReadError(message) => return Err(message),
    };
    Ok((path, mode))
}

pub(super) fn set_mode(value: &str) -> Result<Mode, ModeError> {
    let mode = match value {
        "automatic" => Mode::Automatic,
        "on-press" => Mode::OnPress,
        _ => return Err(ModeError::BadUsage(format!("unknown update mode: {value}"))),
    };
    let path = mode_path().map_err(ModeError::Failed)?;
    write_mode(&path, &mode, ensure_mode_dir).map_err(ModeError::Failed)?;
    Ok(mode)
}

pub(super) fn pin() -> Result<String, String> {
    let path = mode_path()?;
    let before = match read_stored(&path) {
        Stored::Absent => Prior::Automatic,
        Stored::Valid(mode) => mode.prior(),
        Stored::Damaged(message) | Stored::ReadError(message) => return Err(message),
    };
    let version = env!("CARGO_PKG_VERSION").to_string();
    let mode = Mode::Pinned {
        version: version.clone(),
        before,
    };
    write_mode(&path, &mode, place::ensure_dir)?;
    Ok(version)
}

pub(super) fn unpin() -> Result<Mode, String> {
    let path = mode_path()?;
    let mode = match read_stored(&path) {
        Stored::Absent => Mode::Automatic,
        Stored::Valid(Mode::Pinned { before, .. }) => before.mode(),
        Stored::Valid(mode) => mode,
        Stored::Damaged(_) => Mode::Automatic,
        Stored::ReadError(message) => return Err(message),
    };
    write_mode(&path, &mode, place::ensure_dir)?;
    Ok(mode)
}

fn read_stored(path: &Path) -> Stored {
    match std::fs::read(path) {
        Ok(bytes) => match parse_mode(&bytes) {
            Ok(mode) => Stored::Valid(mode),
            Err(reason) => {
                let message = format!("cannot parse update mode file {}: {reason}", path.display());
                Stored::Damaged(message)
            }
        },
        Err(error) if error.kind() == io::ErrorKind::NotFound => Stored::Absent,
        Err(error) => {
            let message = format!("cannot read update mode file {}: {error}", path.display());
            Stored::ReadError(message)
        }
    }
}

fn parse_mode(bytes: &[u8]) -> Result<Mode, String> {
    let value: Value =
        serde_json::from_slice(bytes).map_err(|error| format!("invalid JSON: {error}"))?;
    let object = value
        .as_object()
        .ok_or_else(|| "file is not a JSON object".to_string())?;
    let mode = object
        .get("mode")
        .and_then(Value::as_str)
        .ok_or_else(|| "missing or non-string mode".to_string())?;
    match mode {
        "automatic" => Ok(Mode::Automatic),
        "on-press" => Ok(Mode::OnPress),
        "pinned" => parse_pinned(object),
        other => Err(format!("unrecognized mode: {other}")),
    }
}

fn parse_pinned(object: &Map<String, Value>) -> Result<Mode, String> {
    let version = object
        .get("pinned_version")
        .and_then(Value::as_str)
        .filter(|version| !version.is_empty())
        .ok_or_else(|| "pinned mode is missing a non-empty pinned_version".to_string())?;
    let before = object
        .get("before_pin")
        .and_then(Value::as_str)
        .ok_or_else(|| "pinned mode is missing before_pin".to_string())?;
    let before = match before {
        "automatic" => Prior::Automatic,
        "on-press" => Prior::OnPress,
        other => {
            return Err(format!("invalid before_pin: {other}"));
        }
    };
    Ok(Mode::Pinned {
        version: version.to_string(),
        before,
    })
}

fn mode_json(mode: &Mode) -> String {
    let pinned = match mode.pinned_version() {
        Some(version) => Value::String(version.to_string()),
        None => Value::Null,
    };
    let before = match mode {
        Mode::Pinned { before, .. } => Value::String(before.as_str().to_string()),
        _ => Value::Null,
    };
    let value = json!({
        "mode": mode.name(),
        "pinned_version": pinned,
        "before_pin": before,
    });
    format!("{value}\n")
}

/// Only `--mode` may write through a directory link. Do not chmod its target or create it.
fn ensure_mode_dir(dir: &Path) -> io::Result<()> {
    if dir.is_symlink() && dir.is_dir() {
        return Ok(());
    }
    place::ensure_dir(dir)
}

fn write_mode(
    path: &Path,
    mode: &Mode,
    prepare: fn(&Path) -> io::Result<()>,
) -> Result<(), String> {
    let dir = path
        .parent()
        .ok_or_else(|| "update mode file has no parent folder".to_string())?;
    prepare(dir).map_err(|error| error.to_string())?;
    let temp_name = format!(".update-mode.json.tmp-{}", std::process::id());
    let temp = dir.join(temp_name);
    if let Err(message) = write_temp(&temp, &mode_json(mode)) {
        let _ = std::fs::remove_file(&temp);
        return Err(message);
    }
    match std::fs::rename(&temp, path) {
        Ok(()) => Ok(()),
        Err(error) => {
            let _ = std::fs::remove_file(&temp);
            Err(format!(
                "cannot write update mode file {}: {error}",
                path.display()
            ))
        }
    }
}

fn write_temp(path: &Path, text: &str) -> Result<(), String> {
    let _ = std::fs::remove_file(path);
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let mut file = options
        .open(path)
        .map_err(|error| format!("cannot create update mode file {}: {error}", path.display()))?;
    set_file_mode(&file)?;
    file.write_all(text.as_bytes())
        .map_err(|error| format!("cannot write update mode file {}: {error}", path.display()))?;
    file.sync_all()
        .map_err(|error| format!("cannot write update mode file {}: {error}", path.display()))
}

#[cfg(unix)]
fn set_file_mode(file: &std::fs::File) -> Result<(), String> {
    use std::os::unix::fs::PermissionsExt;

    let permissions = std::fs::Permissions::from_mode(0o600);
    file.set_permissions(permissions)
        .map_err(|error| format!("cannot set update mode file mode: {error}"))
}

#[cfg(not(unix))]
fn set_file_mode(_file: &std::fs::File) -> Result<(), String> {
    Ok(())
}
