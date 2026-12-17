//! The installation update mode, kept in one file in the engine home:
//! `$HOME/.oneiron/update-mode.json`.
//!
//! `<program> host update` sets, pins, unpins and reports that mode. An absent
//! file means `automatic`. A damaged file is never silently read as
//! `automatic`: only `--mode` and `--unpin` replace it.

use serde_json::{Map, Value, json};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Prior {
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

#[derive(Clone)]
enum Mode {
    Automatic,
    OnPress,
    Pinned { version: String, before: Prior },
}

impl Mode {
    fn name(&self) -> &'static str {
        match self {
            Mode::Automatic => "automatic",
            Mode::OnPress => "on-press",
            Mode::Pinned { .. } => "pinned",
        }
    }

    fn pinned_version(&self) -> Option<&str> {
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

enum Stored {
    Absent,
    Valid(Mode),
    /// The bytes were read but hold no valid mode: only `--mode` and `--unpin` replace them.
    Damaged(String),
    /// Reading the file failed for a reason other than its absence: every command that reads
    /// it fails and leaves it as it is.
    ReadError(String),
}

/// Runs `<program> host update` on the words after `host update`.
pub fn main(args: &[&str]) -> ExitCode {
    match args {
        ["--mode", value] => set_mode(value),
        ["--pin"] => pin(),
        ["--unpin"] => unpin(),
        ["--status"] => status(false),
        ["--status", "--json"] => status(true),
        ["--json", "--status"] => status(true),
        ["--now"] => now(),
        _ => usage(),
    }
}

fn usage() -> ExitCode {
    eprintln!("usage: host update --mode automatic|on-press | --pin | --unpin");
    eprintln!("usage: host update --status [--json] | --now");
    ExitCode::from(2)
}

fn fail(message: String) -> ExitCode {
    eprintln!("{message}");
    ExitCode::from(1)
}

fn set_mode(value: &str) -> ExitCode {
    let mode = match value {
        "automatic" => Mode::Automatic,
        "on-press" => Mode::OnPress,
        _ => {
            eprintln!("unknown update mode: {value}");
            return ExitCode::from(2);
        }
    };
    let Ok(path) = mode_path() else {
        return fail(home_error());
    };
    let message = format!("update mode set to {}", mode.name());
    finish_write(&path, &mode, message)
}

fn pin() -> ExitCode {
    let Ok(path) = mode_path() else {
        return fail(home_error());
    };
    let before = match read_stored(&path) {
        Stored::Absent => Prior::Automatic,
        Stored::Valid(mode) => mode.prior(),
        Stored::Damaged(message) | Stored::ReadError(message) => return fail(message),
    };
    let version = env!("CARGO_PKG_VERSION").to_string();
    let message = format!("update mode pinned to version {version}");
    let mode = Mode::Pinned { version, before };
    finish_write(&path, &mode, message)
}

fn unpin() -> ExitCode {
    let Ok(path) = mode_path() else {
        return fail(home_error());
    };
    let mode = match read_stored(&path) {
        Stored::Absent => Mode::Automatic,
        Stored::Valid(Mode::Pinned { before, .. }) => before.mode(),
        Stored::Valid(mode) => mode,
        Stored::Damaged(_) => Mode::Automatic,
        Stored::ReadError(message) => return fail(message),
    };
    let message = format!("update mode unpinned to {}", mode.name());
    finish_write(&path, &mode, message)
}

fn status(as_json: bool) -> ExitCode {
    let Ok(path) = mode_path() else {
        return fail(home_error());
    };
    let mode = match read_stored(&path) {
        Stored::Absent => Mode::Automatic,
        Stored::Valid(mode) => mode,
        Stored::Damaged(message) | Stored::ReadError(message) => return fail(message),
    };
    if as_json {
        print_status_json(&path, &mode);
    } else {
        print_status(&mode);
    }
    ExitCode::SUCCESS
}

fn now() -> ExitCode {
    let Ok(path) = mode_path() else {
        return fail(home_error());
    };
    let mode = match read_stored(&path) {
        Stored::Absent => Mode::Automatic,
        Stored::Valid(mode) => mode,
        Stored::Damaged(message) | Stored::ReadError(message) => return fail(message),
    };
    if let Some(version) = mode.pinned_version() {
        return fail(format!("update is pinned to version {version}"));
    }
    println!("no waiting update is present");
    ExitCode::SUCCESS
}

fn print_status(mode: &Mode) {
    match mode.pinned_version() {
        Some(version) => {
            println!("update mode: pinned (pinned version {version})");
        }
        None => println!("update mode: {}", mode.name()),
    }
}

fn print_status_json(path: &Path, mode: &Mode) {
    let pinned = match mode.pinned_version() {
        Some(version) => Value::String(version.to_string()),
        None => Value::Null,
    };
    let value = json!({
        "mode": mode.name(),
        "installed_version": env!("CARGO_PKG_VERSION"),
        "pinned_version": pinned,
        "path": path.display().to_string(),
    });
    println!("{value}");
}

fn finish_write(path: &Path, mode: &Mode, message: String) -> ExitCode {
    match write_mode(path, mode) {
        Ok(()) => {
            println!("{message}");
            ExitCode::SUCCESS
        }
        Err(message) => fail(message),
    }
}

fn home_error() -> String {
    "HOME is not set or is empty; cannot find the engine home".to_string()
}

fn mode_path() -> Result<PathBuf, String> {
    let home = std::env::var_os("HOME")
        .filter(|value| !value.is_empty())
        .ok_or_else(home_error)?;
    let path = PathBuf::from(home)
        .join(".oneiron")
        .join("update-mode.json");
    Ok(path)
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
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Stored::Absent,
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

fn write_mode(path: &Path, mode: &Mode) -> Result<(), String> {
    let dir = path
        .parent()
        .ok_or_else(|| "update mode file has no parent folder".to_string())?;
    ensure_dir(dir)?;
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

#[cfg(unix)]
fn ensure_dir(dir: &Path) -> Result<(), String> {
    use std::os::unix::fs::{DirBuilderExt, PermissionsExt};

    let mut builder = std::fs::DirBuilder::new();
    builder.recursive(true);
    builder.mode(0o700);
    builder
        .create(dir)
        .map_err(|error| format!("cannot create engine home {}: {error}", dir.display()))?;
    let permissions = std::fs::Permissions::from_mode(0o700);
    std::fs::set_permissions(dir, permissions)
        .map_err(|error| format!("cannot set engine home mode {}: {error}", dir.display()))
}

#[cfg(not(unix))]
fn ensure_dir(dir: &Path) -> Result<(), String> {
    std::fs::create_dir_all(dir)
        .map_err(|error| format!("cannot create engine home {}: {error}", dir.display()))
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
