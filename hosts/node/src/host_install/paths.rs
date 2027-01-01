//! An installation may spell HOME through a symlink. Check containment on the resolved
//! paths and use the original spelling when publishing a PATH entry.

use std::ffi::{OsStr, OsString};
use std::fs;
use std::io;
use std::path::{Component, Path, PathBuf};

pub(super) const ENGINE_HOME: &str = ".oneiron";

pub(super) struct Home {
    pub(super) spelled: PathBuf,
    pub(super) real: PathBuf,
}

pub(super) struct Engine {
    pub(super) real: PathBuf,
    pub(super) bin: String,
    canonical_bin: PathBuf,
}

impl Home {
    pub(super) fn read(raw: Option<OsString>) -> Result<Self, String> {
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
        Ok(Self {
            spelled: home_display,
            real: home_canon,
        })
    }

    pub(super) fn engine(&self, named: Option<&str>) -> Result<Engine, String> {
        let engine = match named {
            Some(raw) => clean_absolute_path(Path::new(raw), "engine home")?,
            None => self.spelled.join(ENGINE_HOME),
        };
        let real = self.resolve(&engine, "engine home")?;
        let named_bin = engine.join("bin");
        let canonical_bin = self.resolve(&named_bin, "bin directory")?;
        let display = self.display(&canonical_bin, &named_bin, "bin directory")?;
        let bin = display
            .into_os_string()
            .into_string()
            .map_err(|_| "bin directory path is not valid UTF-8".to_string())?;
        check_bin_entry(&bin)?;
        check_bin_entry(
            canonical_bin
                .to_str()
                .ok_or_else(|| "resolved bin directory path is not valid UTF-8".to_string())?,
        )?;
        Ok(Engine {
            real,
            bin,
            canonical_bin,
        })
    }

    pub(super) fn display(
        &self,
        real: &Path,
        named: &Path,
        label: &str,
    ) -> Result<PathBuf, String> {
        let inside = real.strip_prefix(&self.real).map_err(|_| {
            format!(
                "{label} {} must stay inside HOME {}",
                named.display(),
                self.spelled.display()
            )
        })?;
        Ok(self.spelled.join(inside))
    }

    pub(super) fn resolve(&self, clean: &Path, label: &str) -> Result<PathBuf, String> {
        // A future directory may be missing, but any existing symlink must resolve today.
        let mut prefix = clean;
        loop {
            match fs::symlink_metadata(prefix) {
                Ok(_) => break,
                Err(err) if err.kind() == io::ErrorKind::NotFound => {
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
        self.resolve_from(prefix, clean, label)
    }

    pub(super) fn resolve_from(
        &self,
        prefix: &Path,
        clean: &Path,
        label: &str,
    ) -> Result<PathBuf, String> {
        let mut resolved = prefix
            .canonicalize()
            .map_err(|err| format!("cannot resolve {label} {}: {err}", prefix.display()))?;
        let meta = fs::metadata(&resolved)
            .map_err(|err| format!("cannot inspect {label} {}: {err}", resolved.display()))?;
        if !meta.is_dir() {
            return Err(format!("{label} {} is not a directory", clean.display()));
        }
        if prefix != clean {
            let tail = clean
                .strip_prefix(prefix)
                .map_err(|_| format!("cannot resolve {label}: {}", clean.display()))?;
            resolved.push(tail);
        }
        if !resolved.starts_with(&self.real) {
            return Err(format!("{label} {} must stay inside HOME", clean.display()));
        }
        Ok(resolved)
    }
}

impl Engine {
    pub(super) fn shadowed(&self, path: &OsStr) -> Option<PathBuf> {
        if path.is_empty() {
            return None;
        }
        let cwd = std::env::current_dir().ok();
        let target = Path::new(&self.bin).join("oneiron");
        let real = self.canonical_bin.join("oneiron");
        let found = std::env::split_paths(path)
            .filter_map(|dir| {
                if dir.is_absolute() {
                    Some(dir)
                } else {
                    cwd.as_ref().map(|cwd| cwd.join(dir))
                }
            })
            .map(|dir| dir.join("oneiron"))
            .find(|candidate| is_executable_file(candidate))?;
        let clean = normalize_found_path(&found);
        if clean == target || clean == real {
            return None;
        }
        if let Ok(candidate) = found.canonicalize()
            && (candidate == real || real.canonicalize().is_ok_and(|target| candidate == target))
        {
            return None;
        }
        Some(clean)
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

pub(super) fn check_no_line_breaks(text: &str, label: &str) -> Result<(), String> {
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
