//! Zsh startup `PATH` integration for `<program> host init zsh`.
//!
//! Manages one complete line ending with `# oneiron PATH` in `$ZDOTDIR/.zshrc` (when `ZDOTDIR`
//! is nonempty) or `$HOME/.zshrc`. Operates only on user files under `HOME`, never creates the
//! engine `bin` directory, and never spawns a subprocess or invokes `oneiron`.

use std::ffi::{OsStr, OsString};
use std::fs::{File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Component, Path, PathBuf};
use std::process::ExitCode;
use std::sync::atomic::{AtomicU64, Ordering};

const MARKER: &[u8] = b"# oneiron PATH";
const ZSHRC_NAME: &str = ".zshrc";
const DEFAULT_ENGINE_DIR: &str = ".oneiron";
const BIN_DIR: &str = "bin";
const COMMAND_NAME: &str = "oneiron";
const STAGE_ATTEMPTS: usize = 128;

const SNIPPET_PREFIX: &str = "() { emulate -L zsh; local d=";
const SNIPPET_SUFFIX: &str = concat!(
    "; local -a p=(\"$d\"); local e; ",
    "if [[ -n \"${PATH-}\" ]]; then ",
    "for e in \"${path[@]}\"; do ",
    "if [[ \"$e\" != \"$d\" ]]; then p+=(\"$e\"); fi; ",
    "done; fi; ",
    "path=(\"${p[@]}\"); export PATH; } # oneiron PATH",
);

static STAGE_SEQ: AtomicU64 = AtomicU64::new(0);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Options<'a> {
    engine_home: Option<&'a str>,
    no_shell_changes: bool,
}

#[derive(Debug)]
struct ValidatedPaths {
    target_display: PathBuf,
    target_canon: PathBuf,
    bin_display: String,
    bin_canon: PathBuf,
}

#[derive(Debug, PartialEq, Eq)]
struct ManagedLine(String);

impl ManagedLine {
    fn for_bin(paths: &ValidatedPaths) -> Self {
        let quoted = zsh_single_quote(&paths.bin_display);
        Self(format!("{SNIPPET_PREFIX}{quoted}{SNIPPET_SUFFIX}"))
    }

    fn as_str(&self) -> &str {
        &self.0
    }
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

/// Runs `<program> host init zsh [--to <engine-home>] [--no-shell-changes]`.
pub(crate) fn main(program: &str, args: &[&str]) -> ExitCode {
    let Ok(options) = parse_options(args) else {
        return usage(program);
    };
    match run(options) {
        Ok(output) => {
            println!("{output}");
            ExitCode::SUCCESS
        }
        Err(message) => {
            eprintln!("{message}");
            ExitCode::from(1)
        }
    }
}

fn usage(program: &str) -> ExitCode {
    eprintln!("usage: {program} host init zsh [--to <engine-home>] [--no-shell-changes]");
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

fn run(options: Options<'_>) -> Result<String, String> {
    let paths = validate_paths(
        std::env::var_os("HOME"),
        std::env::var_os("ZDOTDIR"),
        options.engine_home,
    )?;
    let line = ManagedLine::for_bin(&paths);
    let path_var = std::env::var_os("PATH");
    let cwd = std::env::current_dir().ok();
    let shadowed = find_shadowed_oneiron(
        path_var.as_deref(),
        cwd.as_deref(),
        Path::new(&paths.bin_display),
        &paths.bin_canon,
    );
    if !options.no_shell_changes {
        apply_zshrc_plan(&paths.target_canon, &line)?;
    }
    if let Some(other) = shadowed {
        eprintln!(
            "warning: another oneiron is first on PATH: {}",
            other.display()
        );
    }
    if options.no_shell_changes {
        Ok(line.as_str().to_string())
    } else {
        Ok(paths.target_display.display().to_string())
    }
}

fn validate_paths(
    home_raw: Option<OsString>,
    zdotdir_raw: Option<OsString>,
    engine_home_arg: Option<&str>,
) -> Result<ValidatedPaths, String> {
    let (home_display, home_canon) = validate_home(home_raw)?;
    let (zdot_display, zdot_canon) = validate_zdotdir(&home_display, &home_canon, zdotdir_raw)?;
    let (bin_display, bin_canon) =
        validate_engine_bin(&home_display, &home_canon, engine_home_arg)?;
    let target_display = zdot_display.join(ZSHRC_NAME);
    let target_canon = zdot_canon.join(ZSHRC_NAME);
    check_no_line_breaks(
        target_display
            .to_str()
            .ok_or_else(|| "startup target path is not valid UTF-8".to_string())?,
        "startup target path",
    )?;
    Ok(ValidatedPaths {
        target_display,
        target_canon,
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

fn validate_zdotdir(
    home_display: &Path,
    home_canon: &Path,
    raw: Option<OsString>,
) -> Result<(PathBuf, PathBuf), String> {
    let Some(value) = raw.filter(|v| !v.is_empty()) else {
        return Ok((home_display.to_path_buf(), home_canon.to_path_buf()));
    };
    let clean = clean_absolute_path(Path::new(&value), "ZDOTDIR")?;
    let canon = std::fs::canonicalize(&clean).map_err(|err| {
        format!(
            "ZDOTDIR {} does not exist or cannot be resolved: {err}",
            clean.display()
        )
    })?;
    let meta = std::fs::metadata(&canon)
        .map_err(|err| format!("cannot inspect ZDOTDIR {}: {err}", canon.display()))?;
    if !meta.is_dir() {
        return Err(format!("ZDOTDIR {} is not a directory", clean.display()));
    }
    let rel = canon.strip_prefix(home_canon).map_err(|_| {
        format!(
            "ZDOTDIR {} must stay inside HOME {}",
            clean.display(),
            home_display.display()
        )
    })?;
    let display = if rel.as_os_str().is_empty() {
        home_display.to_path_buf()
    } else {
        home_display.join(rel)
    };
    Ok((display, canon))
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

/// Single-quotes `value` for zsh without emitting adjacent `''` pairs (safe under both
/// default zsh and `setopt RC_QUOTES`).
fn zsh_single_quote(value: &str) -> String {
    if value.is_empty() {
        return "''".to_string();
    }
    let mut out = String::with_capacity(value.len() + 2);
    for (index, part) in value.split('\'').enumerate() {
        if index > 0 {
            out.push_str("\\'");
        }
        if !part.is_empty() {
            out.push('\'');
            out.push_str(part);
            out.push('\'');
        }
    }
    out
}

fn is_managed_line(line_without_lf: &[u8]) -> bool {
    let line = line_without_lf
        .strip_suffix(b"\r")
        .unwrap_or(line_without_lf);
    let Some(before) = line.strip_suffix(MARKER) else {
        return false;
    };
    if !matches!(before.last(), Some(b' ' | b'\t')) {
        return false;
    }
    let code = trim_ascii_hspace(before);
    !code.is_empty() && !code.starts_with(b"#")
}

fn trim_ascii_hspace(bytes: &[u8]) -> &[u8] {
    let is_non_hspace = |&b: &u8| !matches!(b, b' ' | b'\t');
    let Some(start) = bytes.iter().position(is_non_hspace) else {
        return &[];
    };
    let end = bytes.iter().rposition(is_non_hspace).unwrap_or(start);
    &bytes[start..=end]
}

fn find_managed_spans(bytes: &[u8]) -> Vec<(usize, usize)> {
    let mut spans = Vec::new();
    let mut start = 0;
    while start < bytes.len() {
        let (line_end, next) = match bytes[start..].iter().position(|&b| b == b'\n') {
            Some(rel) => (start + rel, start + rel + 1),
            None => (bytes.len(), bytes.len()),
        };
        if is_managed_line(&bytes[start..line_end]) {
            spans.push((start, next));
        }
        start = next;
    }
    spans
}

fn plan_zshrc_edit(existing: Option<&[u8]>, line: &ManagedLine) -> Result<EditPlan, String> {
    let snippet = line.as_str().as_bytes();
    let Some(existing) = existing else {
        let mut out = Vec::with_capacity(snippet.len() + 1);
        out.extend_from_slice(snippet);
        out.push(b'\n');
        return Ok(EditPlan::Write(out));
    };
    let spans = find_managed_spans(existing);
    match spans.as_slice() {
        [] => {
            let mut out = Vec::with_capacity(existing.len() + snippet.len() + 2);
            out.extend_from_slice(existing);
            if !out.is_empty() && !out.ends_with(b"\n") {
                out.push(b'\n');
            }
            out.extend_from_slice(snippet);
            out.push(b'\n');
            Ok(EditPlan::Write(out))
        }
        &[(start, end)] => {
            let mut out = Vec::with_capacity(existing.len() + snippet.len() + 1);
            out.extend_from_slice(&existing[..start]);
            out.extend_from_slice(snippet);
            out.push(b'\n');
            out.extend_from_slice(&existing[end..]);
            if out == existing {
                Ok(EditPlan::Unchanged)
            } else {
                Ok(EditPlan::Write(out))
            }
        }
        _ => {
            Err("refusing to edit startup file: found multiple `# oneiron PATH` lines".to_string())
        }
    }
}

fn apply_zshrc_plan(target: &Path, line: &ManagedLine) -> Result<(), String> {
    let existing = read_regular_target(target)?;
    let plan = plan_zshrc_edit(existing.as_ref().map(|e| e.bytes.as_slice()), line)?;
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
        let path = parent.join(format!(".zshrc.oneiron-tmp-{pid}-{seq}-{nonce:016x}"));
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
    fn zsh_single_quote_avoids_adjacent_quotes_and_preserves_data() {
        assert_eq!(zsh_single_quote("/tmp/a/bin"), "'/tmp/a/bin'");
        assert_eq!(
            zsh_single_quote("/tmp/o'brien/bin"),
            "'/tmp/o'\\''brien/bin'"
        );
        assert_eq!(zsh_single_quote("/tmp/a''b/bin"), "'/tmp/a'\\'\\''b/bin'");
        assert_eq!(
            zsh_single_quote("/tmp/$HOME/\"q\"/bin"),
            "'/tmp/$HOME/\"q\"/bin'"
        );
    }

    #[test]
    fn managed_line_matcher_rejects_lookalikes() {
        assert!(is_managed_line(b"export PATH=\"/a:$PATH\" # oneiron PATH"));
        assert!(is_managed_line(b"() { local d='/a#b'; } # oneiron PATH"));
        assert!(is_managed_line(b"cmd\t# oneiron PATH\r"));

        assert!(!is_managed_line(b"# oneiron PATH"));
        assert!(!is_managed_line(b"   # oneiron PATH"));
        assert!(!is_managed_line(b"# old: export PATH=x # oneiron PATH"));
        assert!(!is_managed_line(b"export A=1 # oneiron PATH helper"));
        assert!(!is_managed_line(b"export A=1 # oneiron path"));
        assert!(!is_managed_line(b"export A=1 # oneiron PATH "));
        assert!(!is_managed_line(b"echo foo# oneiron PATH"));
        assert!(!is_managed_line(
            b"export PATH=\"$HOME/.oneiron/bin:$PATH\""
        ));
        assert!(!is_managed_line(b"echo \"# oneiron PATH\""));
    }

    #[test]
    fn plan_zshrc_edit_handles_append_no_newline_retarget_idempotence_and_conflict() {
        let line1 = ManagedLine("cmd1 # oneiron PATH".to_string());
        let line2 = ManagedLine("cmd2 # oneiron PATH".to_string());

        assert_eq!(
            plan_zshrc_edit(None, &line1),
            Ok(EditPlan::Write(b"cmd1 # oneiron PATH\n".to_vec()))
        );
        assert_eq!(
            plan_zshrc_edit(Some(b""), &line1),
            Ok(EditPlan::Write(b"cmd1 # oneiron PATH\n".to_vec()))
        );
        assert_eq!(
            plan_zshrc_edit(Some(b"export A=1"), &line1),
            Ok(EditPlan::Write(
                b"export A=1\ncmd1 # oneiron PATH\n".to_vec()
            ))
        );
        assert_eq!(
            plan_zshrc_edit(Some(b"export A=1\n"), &line1),
            Ok(EditPlan::Write(
                b"export A=1\ncmd1 # oneiron PATH\n".to_vec()
            ))
        );
        assert_eq!(
            plan_zshrc_edit(Some(b"export A=1\ncmd1 # oneiron PATH\n"), &line1),
            Ok(EditPlan::Unchanged)
        );
        assert_eq!(
            plan_zshrc_edit(Some(b"export A=1\ncmd1 # oneiron PATH\nexport B=2"), &line2),
            Ok(EditPlan::Write(
                b"export A=1\ncmd2 # oneiron PATH\nexport B=2".to_vec()
            ))
        );
        assert_eq!(
            plan_zshrc_edit(Some(b"export A=1\ncmd1 # oneiron PATH"), &line2),
            Ok(EditPlan::Write(
                b"export A=1\ncmd2 # oneiron PATH\n".to_vec()
            ))
        );
        assert_eq!(
            plan_zshrc_edit(Some(b"# raw \xff\xfe bytes\n"), &line1),
            Ok(EditPlan::Write(
                b"# raw \xff\xfe bytes\ncmd1 # oneiron PATH\n".to_vec()
            ))
        );
        assert!(
            plan_zshrc_edit(Some(b"cmd1 # oneiron PATH\ncmd2 # oneiron PATH\n"), &line2).is_err()
        );
    }
}
