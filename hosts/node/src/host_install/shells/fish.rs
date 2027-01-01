//! Fish sources one managed file from conf.d. A missing fish configuration
//! directory means the user has not opted in, even if installation would create it.

use super::super::paths::{Home, clean_absolute_path};
use super::{MARKER, Startup, edit::EditPlan};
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

#[derive(Debug, PartialEq, Eq)]
pub(super) struct ManagedSnippet(pub(super) String);

impl ManagedSnippet {
    pub(super) fn for_bin(bin: &str) -> Self {
        let quoted = fish_single_quote(bin);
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

    fn as_bytes(&self) -> &[u8] {
        self.0.as_bytes()
    }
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

pub(super) fn plan_fish_edit(
    existing: Option<&[u8]>,
    snippet: &ManagedSnippet,
) -> Result<EditPlan, String> {
    if let Some(bytes) = existing {
        check_marked(bytes)?;
        if bytes == snippet.as_bytes() {
            return Ok(EditPlan::Unchanged);
        }
    }
    Ok(EditPlan::Write(snippet.as_bytes().to_vec()))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A path stands in the snippet as text, whatever letters of the shell are in it.
    #[test]
    fn fish_single_quote_escapes_backslashes_and_single_quotes() {
        for (path, quoted) in [
            ("/tmp/o'brien", r"'/tmp/o\'brien'"),
            (r"/tmp/a\b\'c", r"'/tmp/a\\b\\\'c'"),
            (
                "/tmp/$HOME/\"q\"/(echo x)/`y`",
                "'/tmp/$HOME/\"q\"/(echo x)/`y`'",
            ),
        ] {
            assert_eq!(fish_single_quote(path), quoted);
        }
    }

    /// The file is the engine's own when its first line is the marker, alone; the engine writes that one and no other.
    #[test]
    fn plan_fish_edit_handles_create_idempotence_retarget_and_unmarked_refusal() {
        let snippet = ManagedSnippet("# oneiron PATH\nset -gx PATH /b $PATH\n".to_string());
        let write = Ok(EditPlan::Write(snippet.as_bytes().to_vec()));
        assert_eq!(plan_fish_edit(None, &snippet), write);
        assert_eq!(
            plan_fish_edit(Some(snippet.as_bytes()), &snippet),
            Ok(EditPlan::Unchanged)
        );
        for ours in [
            "# oneiron PATH\nold\n",
            "# oneiron PATH",
            "# oneiron PATH\r\nold\r\n",
        ] {
            assert_eq!(
                plan_fish_edit(Some(ours.as_bytes()), &snippet),
                write,
                "{ours:?}"
            );
        }
        for theirs in [
            "",
            "\n# oneiron PATH\n",
            " # oneiron PATH\n",
            "# oneiron PATH \n",
            "# oneiron PATH helper\n",
            "# oneiron path\n",
            "# other\n# oneiron PATH\n",
            "set -gx FOO 1\n",
        ] {
            assert!(
                plan_fish_edit(Some(theirs.as_bytes()), &snippet).is_err(),
                "{theirs:?}"
            );
        }
    }
}
