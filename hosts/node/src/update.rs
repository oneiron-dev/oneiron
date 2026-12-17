//! The installation update mode, kept in one file in the engine home:
//! `$HOME/.oneiron/update-mode.json`.
//!
//! `<program> host update` sets, pins, unpins and reports that mode. An absent
//! file means `automatic`. A damaged file is never silently read as
//! `automatic`: only `--mode` and `--unpin` replace it.
//!
//! [`offer_verified`] offers this idle installation an executable already selected and trusted,
//! as that mode says: `automatic` makes it the command `$HOME/.oneiron/bin/oneiron`, `on-press`
//! keeps it waiting in `$HOME/.oneiron/update-waiting` until `host update --now` installs it,
//! and a pin refuses it.

use serde_json::{Map, Value, json};
use std::fs::File;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

const MODE_FILE: &str = "update-mode.json";
/// The folder of the installed command, in the engine home.
const BIN_DIR: &str = "bin";
/// The folder of the update that waits for `--now`, in the engine home.
const WAITING_DIR: &str = "update-waiting";
/// The name of the command, installed in [`BIN_DIR`] and waiting in [`WAITING_DIR`].
const COMMAND: &str = "oneiron";
/// Beside the waiting command: `{"version": ...}`, the version it is.
const WAITING_VERSION: &str = "version.json";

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
    let Ok(engine) = engine_home() else {
        return fail(home_error());
    };
    let path = engine.join(MODE_FILE);
    let mode = match read_stored(&path) {
        Stored::Absent => Mode::Automatic,
        Stored::Valid(mode) => mode,
        Stored::Damaged(message) | Stored::ReadError(message) => return fail(message),
    };
    let waiting = match waiting_version(&engine.join(WAITING_DIR)) {
        Ok(waiting) => waiting,
        Err(error) => return fail(error.to_string()),
    };
    if as_json {
        print_status_json(&path, &mode, waiting.as_deref());
    } else {
        print_status(&mode, waiting.as_deref());
    }
    ExitCode::SUCCESS
}

fn now() -> ExitCode {
    let Ok(engine) = engine_home() else {
        return fail(home_error());
    };
    if let Err(message) = unpinned_mode(&engine.join(MODE_FILE)) {
        return fail(message);
    }
    match press(&engine) {
        Ok(Some(version)) => println!("installed waiting update: {version}"),
        Ok(None) => println!("no waiting update is present"),
        Err(error) => return fail(error.to_string()),
    }
    ExitCode::SUCCESS
}

fn print_status(mode: &Mode, waiting: Option<&str>) {
    match mode.pinned_version() {
        Some(version) => {
            println!("update mode: pinned (pinned version {version})");
        }
        None => println!("update mode: {}", mode.name()),
    }
    if let Some(version) = waiting {
        println!("waiting update: {version}");
    }
}

fn print_status_json(path: &Path, mode: &Mode, waiting: Option<&str>) {
    let pinned = match mode.pinned_version() {
        Some(version) => Value::String(version.to_string()),
        None => Value::Null,
    };
    let value = json!({
        "mode": mode.name(),
        "installed_version": env!("CARGO_PKG_VERSION"),
        "pinned_version": pinned,
        "waiting_version": waiting,
        "path": path.display().to_string(),
    });
    println!("{value}");
}

/// Offers this idle installation `executable`, a release of `version` already selected and
/// trusted, as the stored update mode says. Absent or `automatic`: it becomes the command
/// `$HOME/.oneiron/bin/oneiron` (a whole copy staged in that folder and renamed over the
/// command), and no update is left waiting. `on-press`: a user-only copy waits in
/// `$HOME/.oneiron/update-waiting`, in place of any update that waited before, until
/// `host update --now` installs it; it is not run. A pin, a damaged mode file and one that
/// cannot be read refuse it and change nothing. The mode file is never written, and
/// `executable` is only read.
pub fn offer_verified(version: &str, executable: &std::path::Path) -> std::io::Result<()> {
    let engine = engine_home().map_err(io::Error::other)?;
    let mode = unpinned_mode(&engine.join(MODE_FILE)).map_err(io::Error::other)?;
    let source = open_executable(executable)?;
    match mode {
        Prior::Automatic => {
            install(&engine, source)?;
            clear_waiting(&engine.join(WAITING_DIR))
        }
        Prior::OnPress => keep_waiting(&engine, version, source),
    }
}

/// The stored mode when an update may go through it: an absent file is `automatic`; a pin
/// (named in its message), a damaged file and a file that cannot be read are refused.
fn unpinned_mode(path: &Path) -> Result<Prior, String> {
    match read_stored(path) {
        Stored::Absent => Ok(Prior::Automatic),
        Stored::Valid(Mode::Pinned { version, .. }) => {
            Err(format!("update is pinned to version {version}"))
        }
        Stored::Valid(mode) => Ok(mode.prior()),
        Stored::Damaged(message) | Stored::ReadError(message) => Err(message),
    }
}

/// `--now`: installs the update waiting in the engine home, when one is, then clears it; the
/// version installed, or `None` when no update waits.
fn press(engine: &Path) -> io::Result<Option<String>> {
    let dir = engine.join(WAITING_DIR);
    let Some(version) = waiting_version(&dir)? else {
        return Ok(None);
    };
    install(engine, open_executable(&dir.join(COMMAND))?)?;
    clear_waiting(&dir)?;
    Ok(Some(version))
}

/// Makes `source` the command `$HOME/.oneiron/bin/oneiron`: a whole copy is staged in that
/// folder and renamed over the command, so the command is the old one or the new one, never a
/// part of one, and the old one stays when staging fails.
fn install(engine: &Path, source: File) -> io::Result<()> {
    let bin = engine.join(BIN_DIR);
    make_dirs(engine, &bin)?;
    let command = bin.join(COMMAND);
    stage(&command, 0o755, source)?.rename_to(&command)
}

/// Keeps `source` waiting in `$HOME/.oneiron/update-waiting` (user-only) as a user-only copy,
/// with its version beside it, in place of any update that waited before. Both are staged
/// first, so a failed staging keeps what waited; then the superseded copy is removed before
/// the new version is renamed in, and the new copy last: a waiting copy is never shown under
/// another copy's version.
fn keep_waiting(engine: &Path, version: &str, source: File) -> io::Result<()> {
    let dir = engine.join(WAITING_DIR);
    make_dirs(engine, &dir)?;
    let (command, label) = (dir.join(COMMAND), dir.join(WAITING_VERSION));
    let text = format!("{}\n", json!({ "version": version }));
    let staged_label = stage(&label, 0o600, text.as_bytes())?;
    let staged = stage(&command, 0o700, source)?;
    remove_present(&command)?;
    staged_label.rename_to(&label)?;
    staged.rename_to(&command)
}

/// The version of the update waiting in `dir`, or `None` when no copy waits there. A copy
/// whose version cannot be read or parsed is an error, never "no update waiting".
fn waiting_version(dir: &Path) -> io::Result<Option<String>> {
    let command = dir.join(COMMAND);
    match std::fs::symlink_metadata(&command) {
        Ok(_) => {}
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(at(&command, "cannot read waiting update", error)),
    }
    let path = dir.join(WAITING_VERSION);
    let bytes = std::fs::read(&path)
        .map_err(|error| at(&path, "cannot read waiting update version", error))?;
    let version = serde_json::from_slice::<Value>(&bytes)
        .ok()
        .and_then(|value| value.get("version")?.as_str().map(str::to_string));
    match version {
        Some(version) => Ok(Some(version)),
        None => Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!("cannot parse waiting update version {}", path.display()),
        )),
    }
}

/// Clears the waiting update. Its copy goes first: a version left alone by a failure reads as
/// no update waiting.
fn clear_waiting(dir: &Path) -> io::Result<()> {
    remove_present(&dir.join(COMMAND))?;
    remove_present(&dir.join(WAITING_VERSION))
}

fn open_executable(path: &Path) -> io::Result<File> {
    File::open(path).map_err(|error| at(path, "cannot read executable", error))
}

fn make_dirs(engine: &Path, dir: &Path) -> io::Result<()> {
    ensure_dir(engine)
        .and_then(|()| ensure_dir(dir))
        .map_err(io::Error::other)
}

/// A file staged beside the file it is to replace. Dropped before it is renamed into place, it
/// is removed; after the rename, nothing is left at its path to remove.
struct Staged(PathBuf);

impl Staged {
    fn rename_to(self, dest: &Path) -> io::Result<()> {
        std::fs::rename(&self.0, dest).map_err(|error| at(dest, "cannot replace", error))
    }
}

impl Drop for Staged {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

/// A whole copy of `source` with `mode`, synced to disk, in a new file beside `dest`; nothing
/// is left behind when it fails.
fn stage(dest: &Path, mode: u32, mut source: impl Read) -> io::Result<Staged> {
    let name = dest.file_name().unwrap_or_default().to_string_lossy();
    let staged = Staged(dest.with_file_name(format!(".{name}.staged-{}", std::process::id())));
    let _ = std::fs::remove_file(&staged.0);
    write_new(&staged.0, mode, &mut source)
        .map_err(|error| at(&staged.0, "cannot stage", error))?;
    Ok(staged)
}

fn write_new(path: &Path, mode: u32, source: &mut impl Read) -> io::Result<()> {
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, mode);
    let mut file = options.open(path)?;
    io::copy(source, &mut file)?;
    set_permission_bits(&file, mode)?;
    file.sync_all()
}

fn remove_present(path: &Path) -> io::Result<()> {
    match std::fs::remove_file(path) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => {
            Err(at(path, "cannot remove", error))
        }
        _ => Ok(()),
    }
}

fn at(path: &Path, what: &str, error: io::Error) -> io::Error {
    io::Error::new(error.kind(), format!("{what} {}: {error}", path.display()))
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

/// `$HOME/.oneiron`.
fn engine_home() -> Result<PathBuf, String> {
    let home = std::env::var_os("HOME")
        .filter(|value| !value.is_empty())
        .ok_or_else(home_error)?;
    Ok(PathBuf::from(home).join(".oneiron"))
}

fn mode_path() -> Result<PathBuf, String> {
    Ok(engine_home()?.join(MODE_FILE))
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

#[cfg(unix)]
fn set_permission_bits(file: &File, mode: u32) -> io::Result<()> {
    use std::os::unix::fs::PermissionsExt;

    file.set_permissions(std::fs::Permissions::from_mode(mode))
}

#[cfg(not(unix))]
fn set_permission_bits(_file: &File, _mode: u32) -> io::Result<()> {
    Ok(())
}
