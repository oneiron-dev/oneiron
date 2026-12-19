//! Fish startup `PATH` integration for `<program> host init fish`.
//!
//! Owns one managed file `fish/conf.d/oneiron.fish` under `XDG_CONFIG_HOME` (when nonempty and
//! absolute) or `$HOME/.config`, starting with `# oneiron PATH`. Operates only on user files
//! under `HOME`, never creates `<engine-home>` or its `bin` directory, and never spawns a
//! subprocess or invokes `oneiron`.

use std::ffi::{OsStr, OsString};
use std::fs::{File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Component, Path, PathBuf};
use std::process::ExitCode;
use std::sync::atomic::{AtomicU64, Ordering};

const MARKER_LINE: &[u8] = b"# oneiron PATH";
const DEFAULT_CONFIG_DIR: &str = ".config";
const FISH_DIR: &str = "fish";
const CONF_D_DIR: &str = "conf.d";
const MANAGED_FILE_NAME: &str = "oneiron.fish";
const DEFAULT_ENGINE_DIR: &str = ".oneiron";
const BIN_DIR: &str = "bin";
const COMMAND_NAME: &str = "oneiron";
const STAGE_ATTEMPTS: usize = 128;

static STAGE_SEQ: AtomicU64 = AtomicU64::new(0);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Options<'a> {
    engine_home: Option<&'a str>,
    no_shell_changes: bool,
}

#[derive(Debug)]
enum FishTarget {
    Absent,
    Present {
        conf_d_canon: PathBuf,
        target_display: PathBuf,
    },
}

#[derive(Debug)]
struct ValidatedPaths {
    home_canon: PathBuf,
    fish_target: FishTarget,
    bin_display: String,
    bin_canon: PathBuf,
}

#[derive(Debug, PartialEq, Eq)]
struct ManagedSnippet(String);

impl ManagedSnippet {
    fn for_bin(paths: &ValidatedPaths) -> Self {
        let quoted = fish_single_quote(&paths.bin_display);
        Self(format!(
            concat!(
                "# oneiron PATH\n",
                "begin\n",
                "    set -l d {quoted}\n",
                "    set -l p \"$d\"\n",
                "    set -l e\n",
                "    for e in $PATH\n",
                "        if test \"x$e\" != \"x$d\"\n",
                "            set -a p \"$e\"\n",
                "        end\n",
                "    end\n",
                "    set -gx PATH $p\n",
                "end\n",
            ),
            quoted = quoted,
        ))
    }

    fn as_str(&self) -> &str {
        &self.0
    }

    fn as_bytes(&self) -> &[u8] {
        self.0.as_bytes()
    }
}

#[derive(Debug, PartialEq, Eq)]
enum Outcome {
    Preview(String),
    Installed(PathBuf),
    NoOp,
}

#[derive(Debug, PartialEq, Eq)]
enum EditPlan {
    Unchanged,
    Write(Vec<u8>),
}

struct ExistingTarget {
    bytes: Vec<u8>,
    #[cfg(unix)]
    mode: u32,
    #[cfg(unix)]
    id: (u64, u64),
}

struct Staged {
    path: PathBuf,
    armed: bool,
}

impl Staged {
    fn new(path: PathBuf) -> Self {
        Self { path, armed: true }
    }

    fn rename_to(mut self, dest: &Path) -> Result<(), String> {
        std::fs::rename(&self.path, dest)
            .map_err(|err| format!("cannot replace {}: {err}", dest.display()))?;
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

/// Runs `<program> host init fish [--to <engine-home>] [--no-shell-changes]`.
pub(crate) fn main(program: &str, args: &[&str]) -> ExitCode {
    let Ok(options) = parse_options(args) else {
        return usage(program);
    };
    match run(options) {
        Ok(Outcome::Preview(snippet)) => {
            if let Err(err) = io::stdout().write_all(snippet.as_bytes()) {
                eprintln!("cannot write preview: {err}");
                return ExitCode::from(1);
            }
            ExitCode::SUCCESS
        }
        Ok(Outcome::Installed(path)) => {
            println!("{}", path.display());
            ExitCode::SUCCESS
        }
        Ok(Outcome::NoOp) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("{message}");
            ExitCode::from(1)
        }
    }
}

fn usage(program: &str) -> ExitCode {
    eprintln!("usage: {program} host init fish [--to <engine-home>] [--no-shell-changes]");
    ExitCode::from(2)
}

fn is_option_flag(word: &str) -> bool {
    matches!(word, "--to" | "--no-shell-changes")
}

fn parse_options<'a>(args: &[&'a str]) -> Result<Options<'a>, ()> {
    match args {
        [] => Ok(Options {
            engine_home: None,
            no_shell_changes: false,
        }),
        ["--no-shell-changes"] => Ok(Options {
            engine_home: None,
            no_shell_changes: true,
        }),
        ["--to", value] if !is_option_flag(value) => Ok(Options {
            engine_home: Some(value),
            no_shell_changes: false,
        }),
        ["--to", value, "--no-shell-changes"] | ["--no-shell-changes", "--to", value]
            if !is_option_flag(value) =>
        {
            Ok(Options {
                engine_home: Some(value),
                no_shell_changes: true,
            })
        }
        _ => Err(()),
    }
}

fn run(options: Options<'_>) -> Result<Outcome, String> {
    let paths = validate_paths(
        std::env::var_os("HOME"),
        std::env::var_os("XDG_CONFIG_HOME"),
        options.engine_home,
    )?;
    let snippet = ManagedSnippet::for_bin(&paths);
    let path_var = std::env::var_os("PATH");
    let cwd = std::env::current_dir().ok();
    let shadowed = find_shadowed_oneiron(
        path_var.as_deref(),
        cwd.as_deref(),
        Path::new(&paths.bin_display),
        &paths.bin_canon,
    );
    let outcome = apply_or_preview(&paths, &snippet, options.no_shell_changes)?;
    if let Some(other) = shadowed {
        eprintln!(
            "warning: another oneiron is first on PATH: {}",
            other.display()
        );
    }
    Ok(outcome)
}

fn apply_or_preview(
    paths: &ValidatedPaths,
    snippet: &ManagedSnippet,
    no_shell_changes: bool,
) -> Result<Outcome, String> {
    if no_shell_changes {
        return Ok(Outcome::Preview(snippet.as_str().to_string()));
    }
    match &paths.fish_target {
        FishTarget::Absent => Ok(Outcome::NoOp),
        FishTarget::Present {
            conf_d_canon,
            target_display,
        } => {
            let conf_d = ensure_conf_d_dir(&paths.home_canon, conf_d_canon)?;
            apply_fish_plan(&conf_d.join(MANAGED_FILE_NAME), snippet)?;
            Ok(Outcome::Installed(target_display.clone()))
        }
    }
}

fn validate_paths(
    home_raw: Option<OsString>,
    xdg_raw: Option<OsString>,
    engine_home_arg: Option<&str>,
) -> Result<ValidatedPaths, String> {
    let (home_display, home_canon) = validate_home(home_raw)?;
    let fish_target = validate_fish_target(&home_display, &home_canon, xdg_raw)?;
    let (bin_display, bin_canon) =
        validate_engine_bin(&home_display, &home_canon, engine_home_arg)?;
    Ok(ValidatedPaths {
        home_canon,
        fish_target,
        bin_display,
        bin_canon,
    })
}

fn validate_home(raw: Option<OsString>) -> Result<(PathBuf, PathBuf), String> {
    let value = raw
        .filter(|v| !v.is_empty())
        .ok_or_else(|| "HOME is not set or is empty".to_string())?;
    let home_display = clean_absolute_path(Path::new(&value), "HOME")?;
    let meta = std::fs::metadata(&home_display)
        .map_err(|err| format!("HOME {} is not accessible: {err}", home_display.display()))?;
    if !meta.is_dir() {
        return Err(format!(
            "HOME {} is not a directory",
            home_display.display()
        ));
    }
    let home_canon = std::fs::canonicalize(&home_display)
        .map_err(|err| format!("cannot resolve HOME {}: {err}", home_display.display()))?;
    let canon_text = home_canon
        .to_str()
        .ok_or_else(|| "resolved HOME is not valid UTF-8".to_string())?;
    check_no_line_breaks(canon_text, "HOME")?;
    Ok((home_display, home_canon))
}

fn validate_fish_target(
    home_display: &Path,
    home_canon: &Path,
    xdg_raw: Option<OsString>,
) -> Result<FishTarget, String> {
    let (config_clean, label) = match xdg_raw.filter(|v| Path::new(v).is_absolute()) {
        Some(value) => (
            clean_absolute_path(Path::new(&value), "XDG_CONFIG_HOME")?,
            "XDG_CONFIG_HOME",
        ),
        None => (home_display.join(DEFAULT_CONFIG_DIR), "config directory"),
    };
    let config_canon = resolve_in_home(home_canon, &config_clean, label)?;
    let fish_raw = config_canon.join(FISH_DIR);
    match std::fs::symlink_metadata(&fish_raw) {
        Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(FishTarget::Absent),
        Err(err) => {
            return Err(format!(
                "cannot inspect fish config directory {}: {err}",
                fish_raw.display()
            ));
        }
        Ok(_) => {}
    }
    let fish_canon = resolve_in_home(home_canon, &fish_raw, "fish config directory")?;
    let conf_d_raw = fish_canon.join(CONF_D_DIR);
    let conf_d_canon = resolve_in_home(home_canon, &conf_d_raw, "fish conf.d directory")?;
    let rel = conf_d_canon.strip_prefix(home_canon).map_err(|_| {
        format!(
            "fish conf.d directory {} must stay inside HOME {}",
            conf_d_raw.display(),
            home_display.display()
        )
    })?;
    let target_display = home_display.join(rel).join(MANAGED_FILE_NAME);
    let target_text = target_display
        .to_str()
        .ok_or_else(|| "startup target path is not valid UTF-8".to_string())?;
    check_no_line_breaks(target_text, "startup target path")?;
    Ok(FishTarget::Present {
        conf_d_canon,
        target_display,
    })
}

fn validate_engine_bin(
    home_display: &Path,
    home_canon: &Path,
    engine_home_arg: Option<&str>,
) -> Result<(String, PathBuf), String> {
    let engine_clean = match engine_home_arg {
        Some("") => return Err("engine home must not be empty".to_string()),
        Some(raw) => clean_absolute_path(Path::new(raw), "engine home")?,
        None => home_display.join(DEFAULT_ENGINE_DIR),
    };
    resolve_in_home(home_canon, &engine_clean, "engine home")?;
    let bin_raw = engine_clean.join(BIN_DIR);
    let bin_canon = resolve_in_home(home_canon, &bin_raw, "bin directory")?;
    let rel = bin_canon.strip_prefix(home_canon).map_err(|_| {
        format!(
            "bin directory {} must stay inside HOME {}",
            bin_raw.display(),
            home_display.display()
        )
    })?;
    let bin_display_path = home_display.join(rel);
    let bin_display = bin_display_path
        .to_str()
        .ok_or_else(|| "bin directory path is not valid UTF-8".to_string())?
        .to_string();
    check_bin_entry(&bin_display)?;
    let bin_canon_text = bin_canon
        .to_str()
        .ok_or_else(|| "resolved bin directory path is not valid UTF-8".to_string())?;
    check_bin_entry(bin_canon_text)?;
    Ok((bin_display, bin_canon))
}

fn clean_absolute_path(raw: &Path, label: &str) -> Result<PathBuf, String> {
    let text = raw
        .to_str()
        .ok_or_else(|| format!("{label} is not valid UTF-8"))?;
    if text.is_empty() {
        return Err(format!("{label} must not be empty"));
    }
    check_no_line_breaks(text, label)?;
    if !raw.is_absolute() {
        return Err(format!("{label} must be an absolute path: {text}"));
    }
    let mut clean = PathBuf::new();
    for comp in raw.components() {
        match comp {
            Component::ParentDir => {
                return Err(format!("{label} must not contain parent traversal: {text}"));
            }
            Component::CurDir => {}
            other => clean.push(other.as_os_str()),
        }
    }
    Ok(clean)
}

fn check_no_line_breaks(text: &str, label: &str) -> Result<(), String> {
    if text.contains('\n') || text.contains('\r') || text.contains('\0') {
        return Err(format!("{label} must not contain line breaks or NUL"));
    }
    Ok(())
}

fn check_bin_entry(text: &str) -> Result<(), String> {
    check_no_line_breaks(text, "bin PATH entry")?;
    if text.contains(':') {
        return Err(format!("bin PATH entry must not contain ':': {text}"));
    }
    Ok(())
}

/// Resolves the deepest existing prefix of `clean` (via `symlink_metadata` + `canonicalize`),
/// checks that it is a directory, reattaches any nonexistent tail, and verifies containment
/// inside `home_canon`.
fn resolve_in_home(home_canon: &Path, clean: &Path, label: &str) -> Result<PathBuf, String> {
    let (prefix, tail) = deepest_existing_prefix(clean, label)?;
    let canon_prefix = std::fs::canonicalize(prefix)
        .map_err(|err| format!("cannot resolve {label} {}: {err}", prefix.display()))?;
    let meta = std::fs::metadata(&canon_prefix)
        .map_err(|err| format!("cannot inspect {label} {}: {err}", canon_prefix.display()))?;
    if !meta.is_dir() {
        return Err(format!("{label} {} is not a directory", clean.display()));
    }
    let mut resolved = canon_prefix;
    for part in tail.into_iter().rev() {
        resolved.push(part);
    }
    if !resolved.starts_with(home_canon) {
        return Err(format!("{label} {} must stay inside HOME", clean.display()));
    }
    Ok(resolved)
}

fn deepest_existing_prefix<'a>(
    clean: &'a Path,
    label: &str,
) -> Result<(&'a Path, Vec<&'a OsStr>), String> {
    let mut prefix = clean;
    let mut tail = Vec::new();
    loop {
        match std::fs::symlink_metadata(prefix) {
            Ok(_) => return Ok((prefix, tail)),
            Err(err) if err.kind() == io::ErrorKind::NotFound => {
                let name = prefix
                    .file_name()
                    .ok_or_else(|| format!("cannot resolve {label}: {}", clean.display()))?;
                tail.push(name);
                prefix = prefix
                    .parent()
                    .ok_or_else(|| format!("cannot resolve {label}: {}", clean.display()))?;
            }
            Err(err) => {
                return Err(format!(
                    "cannot inspect {label} {}: {err}",
                    prefix.display()
                ));
            }
        }
    }
}

fn ensure_conf_d_dir(home_canon: &Path, conf_d: &Path) -> Result<PathBuf, String> {
    match std::fs::symlink_metadata(conf_d) {
        Ok(_) => return resolve_in_home(home_canon, conf_d, "fish conf.d directory"),
        Err(err) if err.kind() == io::ErrorKind::NotFound => {}
        Err(err) => {
            return Err(format!(
                "cannot inspect fish conf.d directory {}: {err}",
                conf_d.display()
            ));
        }
    }
    match std::fs::create_dir(conf_d) {
        Ok(()) => {}
        Err(err) if err.kind() == io::ErrorKind::AlreadyExists => {}
        Err(err) => {
            return Err(format!(
                "cannot create fish conf.d directory {}: {err}",
                conf_d.display()
            ));
        }
    }
    verify_existing_dir_in_home(home_canon, conf_d, "fish conf.d directory")
}

fn verify_existing_dir_in_home(
    home_canon: &Path,
    path: &Path,
    label: &str,
) -> Result<PathBuf, String> {
    let canon = std::fs::canonicalize(path)
        .map_err(|err| format!("cannot resolve {label} {}: {err}", path.display()))?;
    let meta = std::fs::metadata(&canon)
        .map_err(|err| format!("cannot inspect {label} {}: {err}", canon.display()))?;
    if !meta.is_dir() {
        return Err(format!("{label} {} is not a directory", path.display()));
    }
    if !canon.starts_with(home_canon) {
        return Err(format!("{label} {} must stay inside HOME", path.display()));
    }
    Ok(canon)
}

/// Single-quotes `value` for fish. Inside fish single quotes, only `\` and `'` act as escapes,
/// so escaping both keeps every character strictly as literal data.
fn fish_single_quote(value: &str) -> String {
    let mut out = String::with_capacity(value.len() + 2);
    out.push('\'');
    for ch in value.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '\'' => out.push_str("\\'"),
            other => out.push(other),
        }
    }
    out.push('\'');
    out
}

fn starts_with_marker_line(bytes: &[u8]) -> bool {
    let first = match bytes.iter().position(|&b| b == b'\n') {
        Some(end) => {
            let line = &bytes[..end];
            line.strip_suffix(b"\r").unwrap_or(line)
        }
        None => bytes,
    };
    first == MARKER_LINE
}

fn plan_fish_edit(existing: Option<&[u8]>, snippet: &ManagedSnippet) -> Result<EditPlan, String> {
    let desired = snippet.as_bytes();
    let Some(existing) = existing else {
        return Ok(EditPlan::Write(desired.to_vec()));
    };
    if !starts_with_marker_line(existing) {
        return Err(
            "refusing to overwrite startup file: does not start with `# oneiron PATH`".to_string(),
        );
    }
    if existing == desired {
        Ok(EditPlan::Unchanged)
    } else {
        Ok(EditPlan::Write(desired.to_vec()))
    }
}

fn apply_fish_plan(target: &Path, snippet: &ManagedSnippet) -> Result<(), String> {
    let existing = read_regular_target(target)?;
    let plan = plan_fish_edit(existing.as_ref().map(|e| e.bytes.as_slice()), snippet)?;
    match plan {
        EditPlan::Unchanged => Ok(()),
        EditPlan::Write(bytes) => write_staged_atomic(target, &bytes, existing.as_ref()),
    }
}

fn read_regular_target(path: &Path) -> Result<Option<ExistingTarget>, String> {
    let meta = match std::fs::symlink_metadata(path) {
        Ok(meta) => meta,
        Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(err) => return Err(format!("cannot inspect {}: {err}", path.display())),
    };
    ensure_regular_non_symlink(path, &meta)?;
    let mut file =
        File::open(path).map_err(|err| format!("cannot read {}: {err}", path.display()))?;
    let opened_meta = file
        .metadata()
        .map_err(|err| format!("cannot inspect opened {}: {err}", path.display()))?;
    if !opened_meta.is_file() {
        return Err(format!(
            "refusing non-regular startup target {}",
            path.display()
        ));
    }
    #[cfg(unix)]
    let (mode, id) = {
        use std::os::unix::fs::{MetadataExt, PermissionsExt};
        let expected_id = (meta.dev(), meta.ino());
        let actual_id = (opened_meta.dev(), opened_meta.ino());
        if expected_id != actual_id {
            return Err(format!(
                "startup target {} changed while reading",
                path.display()
            ));
        }
        (meta.permissions().mode() & 0o777, expected_id)
    };
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes)
        .map_err(|err| format!("cannot read {}: {err}", path.display()))?;
    Ok(Some(ExistingTarget {
        bytes,
        #[cfg(unix)]
        mode,
        #[cfg(unix)]
        id,
    }))
}

fn ensure_regular_non_symlink(path: &Path, meta: &std::fs::Metadata) -> Result<(), String> {
    if meta.file_type().is_symlink() {
        return Err(format!(
            "refusing symlink startup target {}",
            path.display()
        ));
    }
    if !meta.file_type().is_file() {
        return Err(format!(
            "refusing non-regular startup target {}",
            path.display()
        ));
    }
    Ok(())
}

fn write_staged_atomic(
    target: &Path,
    bytes: &[u8],
    existing: Option<&ExistingTarget>,
) -> Result<(), String> {
    let (staged, mut file) = create_exclusive_temp(target)?;
    file.write_all(bytes)
        .map_err(|err| format!("cannot write {}: {err}", staged.path.display()))?;
    #[cfg(unix)]
    if let Some(existing) = existing {
        use std::os::unix::fs::PermissionsExt;
        file.set_permissions(std::fs::Permissions::from_mode(existing.mode))
            .map_err(|err| format!("cannot preserve mode on {}: {err}", target.display()))?;
    }
    file.sync_all()
        .map_err(|err| format!("cannot sync {}: {err}", staged.path.display()))?;
    drop(file);
    verify_target_unchanged(target, existing)?;
    staged.rename_to(target)
}

fn verify_target_unchanged(target: &Path, existing: Option<&ExistingTarget>) -> Result<(), String> {
    match (std::fs::symlink_metadata(target), existing) {
        (Err(err), None) if err.kind() == io::ErrorKind::NotFound => Ok(()),
        (Ok(_), None) => Err(format!(
            "startup target {} appeared during edit",
            target.display()
        )),
        (Err(err), Some(_)) => Err(format!(
            "startup target {} changed during edit: {err}",
            target.display()
        )),
        (Ok(meta), Some(_existing)) => {
            ensure_regular_non_symlink(target, &meta)?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::MetadataExt;
                if (meta.dev(), meta.ino()) != _existing.id {
                    return Err(format!(
                        "startup target {} changed during edit",
                        target.display()
                    ));
                }
            }
            Ok(())
        }
        (Err(err), None) => Err(format!("cannot inspect {}: {err}", target.display())),
    }
}

fn create_exclusive_temp(target: &Path) -> Result<(Staged, File), String> {
    let parent = target.parent().ok_or_else(|| {
        format!(
            "startup target {} has no parent directory",
            target.display()
        )
    })?;
    let pid = std::process::id();
    for _ in 0..STAGE_ATTEMPTS {
        let seq = STAGE_SEQ.fetch_add(1, Ordering::Relaxed);
        let nonce = random_nonce()?;
        let path = parent.join(format!(
            ".{MANAGED_FILE_NAME}.oneiron-tmp-{pid}-{seq}-{nonce:016x}"
        ));
        match OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(file) => return Ok((Staged::new(path), file)),
            Err(err) if err.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(err) => {
                return Err(format!(
                    "cannot stage temp file in {}: {err}",
                    parent.display()
                ));
            }
        }
    }
    Err(format!(
        "cannot stage temp file in {}: no free temporary name",
        parent.display()
    ))
}

fn random_nonce() -> Result<u64, String> {
    let mut bytes = [0u8; 8];
    getrandom::getrandom(&mut bytes).map_err(|err| format!("cannot generate nonce: {err}"))?;
    Ok(u64::from_le_bytes(bytes))
}

fn find_shadowed_oneiron(
    path_var: Option<&OsStr>,
    cwd: Option<&Path>,
    bin_display: &Path,
    bin_canon: &Path,
) -> Option<PathBuf> {
    let path_var = path_var.filter(|v| !v.is_empty())?;
    let target_display = bin_display.join(COMMAND_NAME);
    let target_canon = bin_canon.join(COMMAND_NAME);
    for entry in std::env::split_paths(path_var) {
        let Some(dir) = resolve_path_entry(entry, cwd) else {
            continue;
        };
        let candidate = dir.join(COMMAND_NAME);
        if !is_executable_file(&candidate) {
            continue;
        }
        if is_same_installation(&candidate, &target_display, &target_canon) {
            return None;
        }
        return Some(normalize_found_path(&candidate));
    }
    None
}

fn resolve_path_entry(entry: PathBuf, cwd: Option<&Path>) -> Option<PathBuf> {
    if entry.as_os_str().is_empty() {
        cwd.map(Path::to_path_buf)
    } else if entry.is_absolute() {
        Some(entry)
    } else {
        cwd.map(|base| base.join(entry))
    }
}

fn is_executable_file(path: &Path) -> bool {
    let Ok(meta) = std::fs::metadata(path) else {
        return false;
    };
    if !meta.is_file() {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        meta.permissions().mode() & 0o111 != 0
    }
    #[cfg(not(unix))]
    {
        true
    }
}

fn is_same_installation(found: &Path, target_display: &Path, target_canon: &Path) -> bool {
    let clean = normalize_found_path(found);
    if clean == target_display || clean == target_canon {
        return true;
    }
    let Ok(found_canon) = std::fs::canonicalize(found) else {
        return false;
    };
    if found_canon == target_canon {
        return true;
    }
    std::fs::canonicalize(target_canon).is_ok_and(|target| found_canon == target)
}

fn normalize_found_path(path: &Path) -> PathBuf {
    let has_parent = path
        .components()
        .any(|comp| matches!(comp, Component::ParentDir));
    if has_parent {
        return std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    }
    let mut clean = PathBuf::new();
    for comp in path.components() {
        if !matches!(comp, Component::CurDir) {
            clean.push(comp.as_os_str());
        }
    }
    clean
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_options_accepts_both_orders_and_rejects_bad_syntax() {
        assert_eq!(
            parse_options(&[]),
            Ok(Options {
                engine_home: None,
                no_shell_changes: false,
            })
        );
        assert_eq!(
            parse_options(&["--to", "/tmp/a", "--no-shell-changes"]),
            Ok(Options {
                engine_home: Some("/tmp/a"),
                no_shell_changes: true,
            })
        );
        assert_eq!(
            parse_options(&["--no-shell-changes", "--to", "/tmp/a"]),
            Ok(Options {
                engine_home: Some("/tmp/a"),
                no_shell_changes: true,
            })
        );
        assert_eq!(
            parse_options(&["--to", ""]),
            Ok(Options {
                engine_home: Some(""),
                no_shell_changes: false,
            })
        );
        assert!(parse_options(&["--to"]).is_err());
        assert!(parse_options(&["--to", "--no-shell-changes"]).is_err());
        assert!(parse_options(&["--to", "/a", "--to", "/b"]).is_err());
        assert!(parse_options(&["--no-shell-changes", "--no-shell-changes"]).is_err());
        assert!(parse_options(&["--unknown"]).is_err());
        assert!(parse_options(&["extra"]).is_err());
    }

    #[test]
    fn fish_single_quote_escapes_backslashes_and_single_quotes() {
        assert_eq!(fish_single_quote("/tmp/a/bin"), "'/tmp/a/bin'");
        assert_eq!(
            fish_single_quote("/tmp/o'brien/bin"),
            "'/tmp/o\\'brien/bin'"
        );
        assert_eq!(
            fish_single_quote("/tmp/a\\b\\'c/bin"),
            "'/tmp/a\\\\b\\\\\\'c/bin'"
        );
        assert_eq!(
            fish_single_quote("/tmp/$HOME/\"q\"/(echo x)/`y`/bin"),
            "'/tmp/$HOME/\"q\"/(echo x)/`y`/bin'"
        );
    }

    #[test]
    fn marker_line_matcher_accepts_exact_first_line_only() {
        assert!(starts_with_marker_line(b"# oneiron PATH\nbegin\nend\n"));
        assert!(starts_with_marker_line(b"# oneiron PATH\n"));
        assert!(starts_with_marker_line(b"# oneiron PATH"));
        assert!(starts_with_marker_line(b"# oneiron PATH\r\nset -gx A 1\n"));

        assert!(!starts_with_marker_line(b""));
        assert!(!starts_with_marker_line(b"\n# oneiron PATH\n"));
        assert!(!starts_with_marker_line(b" # oneiron PATH\n"));
        assert!(!starts_with_marker_line(b"# oneiron PATH \n"));
        assert!(!starts_with_marker_line(b"# oneiron PATH helper\n"));
        assert!(!starts_with_marker_line(b"# oneiron path\n"));
        assert!(!starts_with_marker_line(b"# other\n# oneiron PATH\n"));
        assert!(!starts_with_marker_line(b"set -gx PATH /a $PATH\n"));
        assert!(!starts_with_marker_line(b"\xff\xfe# oneiron PATH\n"));
    }

    #[test]
    fn plan_fish_edit_handles_create_idempotence_retarget_and_unmarked_refusal() {
        let snippet1 = ManagedSnippet("# oneiron PATH\nset -gx PATH /a $PATH\n".to_string());
        let snippet2 = ManagedSnippet("# oneiron PATH\nset -gx PATH /b $PATH\n".to_string());

        assert_eq!(
            plan_fish_edit(None, &snippet1),
            Ok(EditPlan::Write(snippet1.as_bytes().to_vec()))
        );
        assert_eq!(
            plan_fish_edit(Some(snippet1.as_bytes()), &snippet1),
            Ok(EditPlan::Unchanged)
        );
        assert_eq!(
            plan_fish_edit(Some(snippet1.as_bytes()), &snippet2),
            Ok(EditPlan::Write(snippet2.as_bytes().to_vec()))
        );
        assert_eq!(
            plan_fish_edit(Some(b"# oneiron PATH\r\nold\r\n"), &snippet2),
            Ok(EditPlan::Write(snippet2.as_bytes().to_vec()))
        );
        assert!(plan_fish_edit(Some(b""), &snippet1).is_err());
        assert!(plan_fish_edit(Some(b"set -gx FOO 1\n"), &snippet1).is_err());
        assert!(plan_fish_edit(Some(b"# header\n# oneiron PATH\n"), &snippet1).is_err());
    }

    #[test]
    fn validate_fish_target_falls_back_on_empty_or_relative_xdg() {
        let root = tempfile::tempdir().unwrap();
        let home = root.path().join("home");
        let default_fish = home.join(".config").join("fish");
        let custom_xdg = home.join("custom-xdg");
        std::fs::create_dir_all(&default_fish).unwrap();
        std::fs::create_dir_all(custom_xdg.join("fish")).unwrap();
        let home_canon = std::fs::canonicalize(&home).unwrap();
        let expected_default = home
            .join(".config")
            .join("fish")
            .join("conf.d")
            .join("oneiron.fish");

        for raw in [
            None,
            Some(OsString::from("")),
            Some(OsString::from("relative/xdg")),
            Some(OsString::from("../outside")),
            Some(OsString::from(".")),
            Some(OsString::from("./cfg")),
        ] {
            let target = validate_fish_target(&home, &home_canon, raw).unwrap();
            let FishTarget::Present { target_display, .. } = target else {
                panic!("expected present default fish target");
            };
            assert_eq!(target_display, expected_default);
        }

        let explicit = validate_fish_target(
            &home,
            &home_canon,
            Some(custom_xdg.as_os_str().to_os_string()),
        )
        .unwrap();
        let FishTarget::Present { target_display, .. } = explicit else {
            panic!("expected present explicit fish target");
        };
        assert_eq!(
            target_display,
            custom_xdg.join("fish").join("conf.d").join("oneiron.fish")
        );

        let outside = root.path().join("outside");
        assert!(validate_fish_target(&home, &home_canon, Some(outside.into_os_string())).is_err());
        let trav = OsString::from(format!("{}/../outside", home.display()));
        assert!(validate_fish_target(&home, &home_canon, Some(trav)).is_err());
    }
}
