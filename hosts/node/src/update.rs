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
use std::sync::atomic::{AtomicU64, Ordering};

const MODE_FILE: &str = "update-mode.json";
/// The folder of the installed command, in the engine home.
const BIN_DIR: &str = "bin";
/// The folder of the update that waits for `--now`, in the engine home.
const WAITING_DIR: &str = "update-waiting";
/// The name of the command, installed in [`BIN_DIR`] and waiting in [`WAITING_DIR`].
const COMMAND: &str = "oneiron";
/// Beside the waiting command: `{"version": ...}`, the version it is.
const WAITING_VERSION: &str = "version.json";
/// Number of distinct exclusive staging paths tried before failing on `AlreadyExists`.
const STAGE_ATTEMPTS: usize = 128;

static STAGE_SEQ: AtomicU64 = AtomicU64::new(0);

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
    finish_write(write_mode(&path, &mode, ensure_mode_dir), message)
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
    finish_write(write_mode(&path, &mode, ensure_dir), message)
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
    finish_write(write_mode(&path, &mode, ensure_dir), message)
}

fn status(as_json: bool) -> ExitCode {
    let Ok(engine) = engine_home() else {
        return fail(home_error());
    };
    // A dangling engine link would otherwise look like an absent mode file.
    if engine.is_symlink() && !engine.is_dir() {
        return fail(format!("not a directory {}", engine.display()));
    }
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
        Prior::Automatic => install_automatic(&engine, source),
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

/// `--now` installs the waiting release itself, not a newer automatic offer. Keep the
/// waiting files in place for a retry until the staged command has replaced the old one.
fn press(engine: &Path) -> io::Result<Option<String>> {
    let dir = engine.join(WAITING_DIR);
    let Some(version) = waiting_version(&dir)? else {
        return Ok(None);
    };
    let waiting = dir.join(COMMAND);
    let source = open_executable(&waiting)?;
    let (command, staged) = stage_install(engine, source)?;
    // Probe with our own temporary file: a read-only waiting folder must block installation.
    inspect_dir(&dir)?;
    drop(create_exclusive(&waiting, 0o600)?);
    staged.rename_to(&command)?;
    clear_waiting(&dir)?;
    Ok(Some(version))
}

/// Makes `source` the command `$HOME/.oneiron/bin/oneiron` and retires any waiting update before
/// committing the rename. Symlinks or non-directories at the engine home, `bin` or
/// `update-waiting` are refused before modifying the installed command.
fn install_automatic(engine: &Path, source: File) -> io::Result<()> {
    let waiting = engine.join(WAITING_DIR);
    inspect_dir(engine)?;
    inspect_dir(&waiting)?;
    let (command, staged) = stage_install(engine, source)?;
    clear_waiting(&waiting)?;
    staged.rename_to(&command)
}

/// Stages `source` beside `$HOME/.oneiron/bin/oneiron`, leaving the current command untouched
/// until the caller commits the rename.
fn stage_install(engine: &Path, source: File) -> io::Result<(PathBuf, Staged)> {
    let bin = engine.join(BIN_DIR);
    make_dirs(engine, &bin)?;
    let command = bin.join(COMMAND);
    let staged = stage(&command, 0o755, source)?;
    Ok((command, staged))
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

/// The version of the update waiting in `dir`, or `None` when no copy waits there. A symlink or
/// non-directory at `dir`, or a copy whose version cannot be read or parsed, is an error, never
/// "no update waiting".
fn waiting_version(dir: &Path) -> io::Result<Option<String>> {
    if !inspect_dir(dir)? {
        return Ok(None);
    }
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

/// Clears the waiting update without traversing a symlink at `dir`. Its copy goes first: a
/// version left alone by a failure reads as no update waiting.
fn clear_waiting(dir: &Path) -> io::Result<()> {
    if !inspect_dir(dir)? {
        return Ok(());
    }
    remove_present(&dir.join(COMMAND))?;
    remove_present(&dir.join(WAITING_VERSION))
}

/// Checks `dir` with `symlink_metadata`: `Ok(true)` when it is a real directory, `Ok(false)` when
/// absent, and `Err` when it is a symlink, a non-directory, or cannot be inspected.
fn inspect_dir(dir: &Path) -> io::Result<bool> {
    match std::fs::symlink_metadata(dir) {
        Ok(meta) if meta.file_type().is_symlink() => Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("refusing symlink directory {}", dir.display()),
        )),
        Ok(meta) if meta.is_dir() => Ok(true),
        Ok(_) => Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("not a directory {}", dir.display()),
        )),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(at(dir, "cannot inspect directory", error)),
    }
}

fn open_executable(path: &Path) -> io::Result<File> {
    File::open(path).map_err(|error| at(path, "cannot read executable", error))
}

fn make_dirs(engine: &Path, dir: &Path) -> io::Result<()> {
    ensure_dir(engine)?;
    ensure_dir(dir)
}

/// A file created exclusively beside the file it is to replace. Dropped before it is renamed into
/// place, it is removed; after the rename succeeds, cleanup is disarmed.
struct Staged {
    path: PathBuf,
    armed: bool,
}

impl Staged {
    fn new(path: PathBuf) -> Self {
        Self { path, armed: true }
    }

    fn rename_to(mut self, dest: &Path) -> io::Result<()> {
        std::fs::rename(&self.path, dest).map_err(|error| at(dest, "cannot replace", error))?;
        self.armed = false;
        Ok(())
    }
}

impl Drop for Staged {
    fn drop(&mut self) {
        if self.armed {
            let _ = std::fs::remove_file(&self.path);
        }
    }
}

/// A whole copy of `source` with `mode`, synced to disk, in a brand-new exclusive file beside
/// `dest`; nothing is left behind when it fails, and no pre-existing path is unlinked.
fn stage(dest: &Path, mode: u32, mut source: impl Read) -> io::Result<Staged> {
    let (staged, mut file) = create_exclusive(dest, mode)?;
    write_staged(&mut file, mode, &mut source)
        .map_err(|error| at(&staged.path, "cannot stage", error))?;
    Ok(staged)
}

fn create_exclusive(dest: &Path, mode: u32) -> io::Result<(Staged, File)> {
    let name = dest.file_name().unwrap_or_default().to_string_lossy();
    let pid = std::process::id();
    for _ in 0..STAGE_ATTEMPTS {
        let seq = STAGE_SEQ.fetch_add(1, Ordering::Relaxed);
        let nonce = random_nonce()?;
        let path = dest.with_file_name(format!(".{name}.staged-{pid}-{seq}-{nonce:016x}"));
        match open_new(&path, mode) {
            Ok(file) => return Ok((Staged::new(path), file)),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(at(&path, "cannot stage", error)),
        }
    }
    Err(at(
        dest,
        "cannot stage",
        io::Error::new(io::ErrorKind::AlreadyExists, "no free staging name"),
    ))
}

fn open_new(path: &Path, mode: u32) -> io::Result<File> {
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, mode);
    options.open(path)
}

fn random_nonce() -> io::Result<u64> {
    let mut bytes = [0u8; 8];
    getrandom::getrandom(&mut bytes).map_err(|error| io::Error::other(error.to_string()))?;
    Ok(u64::from_le_bytes(bytes))
}

fn write_staged(file: &mut File, mode: u32, source: &mut impl Read) -> io::Result<()> {
    io::copy(source, file)?;
    set_permission_bits(file, mode)?;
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

fn finish_write(result: Result<(), String>, message: String) -> ExitCode {
    match result {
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

/// Only `--mode` may write through a directory link. Do not chmod its target or create it.
fn ensure_mode_dir(dir: &Path) -> io::Result<()> {
    if dir.is_symlink() && dir.is_dir() {
        return Ok(());
    }
    ensure_dir(dir)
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

#[cfg(unix)]
fn ensure_dir(dir: &Path) -> io::Result<()> {
    use std::os::unix::fs::{DirBuilderExt, PermissionsExt};

    if !inspect_dir(dir)? {
        let mut builder = std::fs::DirBuilder::new();
        builder.recursive(true);
        builder.mode(0o700);
        builder
            .create(dir)
            .map_err(|error| at(dir, "cannot create engine home", error))?;
        inspect_dir(dir)?;
    }
    let permissions = std::fs::Permissions::from_mode(0o700);
    std::fs::set_permissions(dir, permissions)
        .map_err(|error| at(dir, "cannot set engine home mode", error))
}

#[cfg(not(unix))]
fn ensure_dir(dir: &Path) -> io::Result<()> {
    if !inspect_dir(dir)? {
        std::fs::create_dir_all(dir)
            .map_err(|error| at(dir, "cannot create engine home", error))?;
        inspect_dir(dir)?;
    }
    Ok(())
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
