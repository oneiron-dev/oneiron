//! Fish sources one managed file from conf.d. A missing fish configuration
//! directory means the user has not opted in, even if installation would create it.

use super::super::paths::{Home, clean_absolute_path};
use super::{MARKER, Startup};
use std::ffi::OsString;
use std::io;
use std::path::{Path, PathBuf};

const FILE: &str = "oneiron.fish";

pub(super) fn target(home: &Home, raw: Option<OsString>) -> Result<Startup, String> {
    let (config, label) = match raw.filter(|v| Path::new(v).is_absolute()) {
        Some(dir) => (
            clean_absolute_path(Path::new(&dir), "XDG_CONFIG_HOME")?,
            "XDG_CONFIG_HOME",
        ),
        None => (home.spelled.join(".config"), "config directory"),
    };
    let fish = home.resolve(&config, label)?.join("fish");
    match std::fs::symlink_metadata(&fish) {
        Err(err) if err.kind() == io::ErrorKind::NotFound => {
            return Ok(Startup {
                path: fish.join("conf.d").join(FILE),
                display: None,
            });
        }
        Err(err) => {
            return Err(format!(
                "cannot inspect fish config directory {}: {err}",
                fish.display()
            ));
        }
        Ok(_) => {}
    }
    let conf_d = home.resolve(&fish, "fish config directory")?.join("conf.d");
    let resolved = home.resolve(&conf_d, "fish conf.d directory")?;
    let display = home
        .display(&resolved, &conf_d, "fish conf.d directory")?
        .join(FILE);
    let target = Startup {
        display: Some(display),
        path: resolved.join(FILE),
    };
    target.check_display()?;
    Ok(target)
}

pub(super) fn snippet(bin: &str) -> String {
    let quoted = fish_single_quote(bin);
    format!(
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
    )
}

pub(super) fn writable_target(home: &Home, target: &Path) -> Result<PathBuf, String> {
    let conf_d = target.parent().ok_or_else(|| {
        format!(
            "startup target {} has no parent directory",
            target.display()
        )
    })?;
    match std::fs::symlink_metadata(conf_d) {
        Ok(_) => {
            return home
                .resolve(conf_d, "fish conf.d directory")
                .map(|path| path.join(FILE));
        }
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
    home.resolve_from(conf_d, conf_d, "fish conf.d directory")
        .map(|path| path.join(FILE))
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

pub(super) fn check_marked(bytes: &[u8]) -> Result<(), String> {
    let first = match bytes.iter().position(|&b| b == b'\n') {
        Some(end) => bytes[..end].strip_suffix(b"\r").unwrap_or(&bytes[..end]),
        None => bytes,
    };
    if first != MARKER {
        return Err(
            "refusing to overwrite startup file: does not start with `# oneiron PATH`".to_string(),
        );
    }
    Ok(())
}

pub(super) fn updated(existing: Option<&[u8]>, snippet: &str) -> Result<Option<Vec<u8>>, String> {
    if let Some(bytes) = existing {
        check_marked(bytes)?;
        if bytes == snippet.as_bytes() {
            return Ok(None);
        }
    }
    Ok(Some(snippet.as_bytes().to_vec()))
}
