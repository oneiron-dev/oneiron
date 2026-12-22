//! Composes one binary install with both zsh and fish startup `PATH` contributions.
//!
//! Delegates shell updates and previews directly to [`crate::init_zsh_path::main`] and
//! [`crate::init_fish_path::main`] without editing either shell module and without spawning
//! `zsh`, `fish`, or any child process.

use std::ffi::{OsStr, OsString};
use std::fs::{self, File};
use std::io::{self, Read};
use std::path::{Component, Path, PathBuf};
use std::process::ExitCode;

const MARKER: &[u8] = b"# oneiron PATH";
const ZSHRC_NAME: &str = ".zshrc";
const DEFAULT_CONFIG_DIR: &str = ".config";
const FISH_DIR: &str = "fish";
const CONF_D_DIR: &str = "conf.d";
const MANAGED_FISH_FILE: &str = "oneiron.fish";
const BIN_DIR: &str = "bin";

/// Installs once into `to` and applies (or previews) both zsh and fish `PATH` contributions.
pub(super) fn run(to: &str, from: Option<&str>, no_shell_changes: bool) -> ExitCode {
    let engine_home = match resolve_engine_home(to) {
        Ok(path) => path,
        Err(message) => {
            eprintln!("host init: {message}");
            return ExitCode::FAILURE;
        }
    };
    let plan = match preflight(&engine_home, no_shell_changes) {
        Ok(plan) => plan,
        Err(message) => {
            eprintln!("host init: {message}");
            return ExitCode::FAILURE;
        }
    };
    let installed = match super::install(Path::new(to), from) {
        Ok(path) => path,
        Err(error) => {
            eprintln!("host init: {error:#}");
            return ExitCode::FAILURE;
        }
    };
    if !no_shell_changes {
        println!("{}", installed.display());
    }
    apply_shells(&engine_home, plan)
}

enum ShellPlan {
    Preview,
    ZshOnly,
    Both,
}

fn apply_shells(engine_home: &str, plan: ShellPlan) -> ExitCode {
    let args: Vec<&str> = if matches!(plan, ShellPlan::Preview) {
        vec!["--to", engine_home, "--no-shell-changes"]
    } else {
        vec!["--to", engine_home]
    };
    let zsh_code = crate::init_zsh_path::main("oneiron", &args);
    if zsh_code != ExitCode::SUCCESS || matches!(plan, ShellPlan::ZshOnly) {
        return zsh_code;
    }
    let _suppress_path = SuppressPath::new();
    crate::init_fish_path::main("oneiron", &args)
}

/// Temporarily clears `PATH` while delegating to `init_fish_path::main` so an earlier `oneiron`
/// on incoming `PATH` emits only one warning across both shells.
struct SuppressPath {
    saved: Option<OsString>,
}

impl SuppressPath {
    #[allow(unsafe_code)] // single-threaded host init CLI: temporarily clears PATH to avoid a duplicate warning
    fn new() -> Self {
        let saved = std::env::var_os("PATH");
        if saved.is_some() {
            // SAFETY: `host init --shells` runs directly from the single-threaded CLI entrypoint
            // before any threads exist, and `Drop` restores `PATH` immediately after the call.
            unsafe {
                std::env::remove_var("PATH");
            }
        }
        Self { saved }
    }
}

impl Drop for SuppressPath {
    #[allow(unsafe_code)] // single-threaded host init CLI: restores PATH saved by SuppressPath::new
    fn drop(&mut self) {
        if let Some(value) = self.saved.take() {
            // SAFETY: restores the value removed by `SuppressPath::new` on the same single thread.
            unsafe {
                std::env::set_var("PATH", value);
            }
        }
    }
}

pub(super) fn resolve_engine_home(to: &str) -> Result<String, String> {
    if to.is_empty() {
        return Err("empty destination".to_string());
    }
    let path = Path::new(to);
    if path.is_absolute() {
        return Ok(to.to_string());
    }
    let abs = std::path::absolute(path)
        .map_err(|err| format!("cannot resolve destination {to}: {err}"))?;
    abs.into_os_string()
        .into_string()
        .map_err(|_| "engine home is not valid UTF-8".to_string())
}

fn preflight(engine_home: &str, no_shell_changes: bool) -> Result<ShellPlan, String> {
    preflight_with_env(
        std::env::var_os("HOME"),
        std::env::var_os("ZDOTDIR"),
        std::env::var_os("XDG_CONFIG_HOME"),
        engine_home,
        no_shell_changes,
    )
}

fn preflight_with_env(
    home_raw: Option<OsString>,
    zdotdir_raw: Option<OsString>,
    xdg_raw: Option<OsString>,
    engine_home: &str,
    no_shell_changes: bool,
) -> Result<ShellPlan, String> {
    let (home_display, home_canon) = validate_home(home_raw)?;
    let engine_canon = validate_engine_bin(&home_display, &home_canon, engine_home)?;
    let zshrc = preflight_zsh(&home_display, &home_canon, zdotdir_raw, no_shell_changes)?;
    let (fish_file, fish_present) =
        preflight_fish(&home_display, &home_canon, xdg_raw, no_shell_changes)?;
    for target in [zshrc, fish_file] {
        if engine_canon.starts_with(&target) || Path::new(engine_home).starts_with(&target) {
            return Err(format!(
                "destination conflicts with startup file {}",
                target.display()
            ));
        }
    }

    // Installing into the fish directory can create it, but that must not opt in to fish setup.
    Ok(if no_shell_changes {
        ShellPlan::Preview
    } else if fish_present {
        ShellPlan::Both
    } else {
        ShellPlan::ZshOnly
    })
}

pub(super) fn validate_home(raw: Option<OsString>) -> Result<(PathBuf, PathBuf), String> {
    let value = raw
        .filter(|v| !v.is_empty())
        .ok_or_else(|| "HOME is not set or is empty".to_string())?;
    let home_display = clean_absolute_path(Path::new(&value), "HOME")?;
    let meta = fs::metadata(&home_display)
        .map_err(|err| format!("HOME {} is not accessible: {err}", home_display.display()))?;
    if !meta.is_dir() {
        return Err(format!(
            "HOME {} is not a directory",
            home_display.display()
        ));
    }
    let home_canon = fs::canonicalize(&home_display)
        .map_err(|err| format!("cannot resolve HOME {}: {err}", home_display.display()))?;
    let canon_text = home_canon
        .to_str()
        .ok_or_else(|| "resolved HOME is not valid UTF-8".to_string())?;
    check_no_line_breaks(canon_text, "HOME")?;
    Ok((home_display, home_canon))
}

fn validate_engine_bin(
    home_display: &Path,
    home_canon: &Path,
    engine_home: &str,
) -> Result<PathBuf, String> {
    let engine_clean = clean_absolute_path(Path::new(engine_home), "engine home")?;
    let engine_canon = resolve_in_home(home_canon, &engine_clean, "engine home")?;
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
        .ok_or_else(|| "bin directory path is not valid UTF-8".to_string())?;
    check_bin_entry(bin_display)?;
    let bin_canon_text = bin_canon
        .to_str()
        .ok_or_else(|| "resolved bin directory path is not valid UTF-8".to_string())?;
    check_bin_entry(bin_canon_text)?;
    Ok(engine_canon)
}

fn preflight_zsh(
    home_display: &Path,
    home_canon: &Path,
    zdotdir_raw: Option<OsString>,
    no_shell_changes: bool,
) -> Result<PathBuf, String> {
    let (zdot_display, zdot_canon) = validate_zdotdir(home_display, home_canon, zdotdir_raw)?;
    let target_display = zdot_display.join(ZSHRC_NAME);
    let target_text = target_display
        .to_str()
        .ok_or_else(|| "startup target path is not valid UTF-8".to_string())?;
    check_no_line_breaks(target_text, "startup target path")?;
    let target = zdot_canon.join(ZSHRC_NAME);
    if !no_shell_changes
        && let Some(bytes) = read_existing_regular(&target)?
        && count_managed_zsh_lines(&bytes) > 1
    {
        return Err(
            "refusing to edit startup file: found multiple `# oneiron PATH` lines".to_string(),
        );
    }
    Ok(target)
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
    let canon = fs::canonicalize(&clean).map_err(|err| {
        format!(
            "ZDOTDIR {} does not exist or cannot be resolved: {err}",
            clean.display()
        )
    })?;
    let meta = fs::metadata(&canon)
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

fn preflight_fish(
    home_display: &Path,
    home_canon: &Path,
    xdg_raw: Option<OsString>,
    no_shell_changes: bool,
) -> Result<(PathBuf, bool), String> {
    let (config_clean, label) = match xdg_raw.filter(|v| Path::new(v).is_absolute()) {
        Some(value) => (
            clean_absolute_path(Path::new(&value), "XDG_CONFIG_HOME")?,
            "XDG_CONFIG_HOME",
        ),
        None => (home_display.join(DEFAULT_CONFIG_DIR), "config directory"),
    };
    let config_canon = resolve_in_home(home_canon, &config_clean, label)?;
    let fish_raw = config_canon.join(FISH_DIR);
    match fs::symlink_metadata(&fish_raw) {
        Err(err) if err.kind() == io::ErrorKind::NotFound => {
            return Ok((fish_raw.join(CONF_D_DIR).join(MANAGED_FISH_FILE), false));
        }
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
    let target_display = home_display.join(rel).join(MANAGED_FISH_FILE);
    let target_text = target_display
        .to_str()
        .ok_or_else(|| "startup target path is not valid UTF-8".to_string())?;
    check_no_line_breaks(target_text, "startup target path")?;
    let target = conf_d_canon.join(MANAGED_FISH_FILE);
    if !no_shell_changes
        && let Some(bytes) = read_existing_regular(&target)?
        && !starts_with_marker_line(&bytes)
    {
        return Err(
            "refusing to overwrite startup file: does not start with `# oneiron PATH`".to_string(),
        );
    }
    Ok((target, true))
}

pub(super) fn clean_absolute_path(raw: &Path, label: &str) -> Result<PathBuf, String> {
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

pub(super) fn resolve_in_home(
    home_canon: &Path,
    clean: &Path,
    label: &str,
) -> Result<PathBuf, String> {
    let (prefix, tail) = deepest_existing_prefix(clean, label)?;
    let canon_prefix = fs::canonicalize(prefix)
        .map_err(|err| format!("cannot resolve {label} {}: {err}", prefix.display()))?;
    let meta = fs::metadata(&canon_prefix)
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
        match fs::symlink_metadata(prefix) {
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

fn read_existing_regular(path: &Path) -> Result<Option<Vec<u8>>, String> {
    let meta = match fs::symlink_metadata(path) {
        Ok(meta) => meta,
        Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(err) => return Err(format!("cannot inspect {}: {err}", path.display())),
    };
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
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes)
        .map_err(|err| format!("cannot read {}: {err}", path.display()))?;
    Ok(Some(bytes))
}

fn count_managed_zsh_lines(bytes: &[u8]) -> usize {
    bytes
        .split(|&b| b == b'\n')
        .filter(|line| is_managed_zsh_line(line))
        .count()
}

fn is_managed_zsh_line(line_without_lf: &[u8]) -> bool {
    let line = line_without_lf
        .strip_suffix(b"\r")
        .unwrap_or(line_without_lf);
    let Some(before) = line.strip_suffix(MARKER) else {
        return false;
    };
    if !matches!(before.last(), Some(b' ' | b'\t')) {
        return false;
    }
    let trimmed = before
        .iter()
        .position(|b| !matches!(b, b' ' | b'\t'))
        .map(|start| &before[start..])
        .unwrap_or(&[]);
    !trimmed.is_empty() && !trimmed.starts_with(b"#")
}

fn starts_with_marker_line(bytes: &[u8]) -> bool {
    let first = match bytes.iter().position(|&b| b == b'\n') {
        Some(end) => bytes[..end].strip_suffix(b"\r").unwrap_or(&bytes[..end]),
        None => bytes,
    };
    first == MARKER
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolve_engine_home_rejects_empty_and_preserves_absolute() {
        assert!(resolve_engine_home("").is_err());
        assert_eq!(
            resolve_engine_home("/tmp/my engine").as_deref(),
            Ok("/tmp/my engine")
        );
    }

    #[test]
    fn preflight_validates_both_shells_and_allows_missing_fish_dir() {
        let root = tempfile::tempdir().unwrap();
        let home = root.path().join("user home");
        let zdotdir = home.join("zdot");
        let xdg = home.join("xdg");
        let engine = home.join("my engine");
        fs::create_dir_all(&zdotdir).unwrap();
        fs::create_dir_all(&xdg).unwrap();

        // Missing fish dir is valid.
        assert!(
            preflight_with_env(
                Some(home.as_os_str().to_os_string()),
                Some(zdotdir.as_os_str().to_os_string()),
                Some(xdg.as_os_str().to_os_string()),
                engine.to_str().unwrap(),
                false,
            )
            .is_ok()
        );

        // Unmarked oneiron.fish fails when writing, but succeeds for --no-shell-changes.
        let conf_d = xdg.join("fish").join("conf.d");
        fs::create_dir_all(&conf_d).unwrap();
        fs::write(conf_d.join("oneiron.fish"), b"set -gx CUSTOM 1\n").unwrap();
        assert!(
            preflight_with_env(
                Some(home.as_os_str().to_os_string()),
                Some(zdotdir.as_os_str().to_os_string()),
                Some(xdg.as_os_str().to_os_string()),
                engine.to_str().unwrap(),
                false,
            )
            .is_err()
        );
        assert!(
            preflight_with_env(
                Some(home.as_os_str().to_os_string()),
                Some(zdotdir.as_os_str().to_os_string()),
                Some(xdg.as_os_str().to_os_string()),
                engine.to_str().unwrap(),
                true,
            )
            .is_ok()
        );

        // Engine outside HOME is rejected.
        let outside = root.path().join("outside");
        assert!(
            preflight_with_env(
                Some(home.as_os_str().to_os_string()),
                Some(zdotdir.as_os_str().to_os_string()),
                Some(xdg.as_os_str().to_os_string()),
                outside.to_str().unwrap(),
                false,
            )
            .is_err()
        );
    }
}
