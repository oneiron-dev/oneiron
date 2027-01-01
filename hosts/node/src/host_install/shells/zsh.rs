//! The one managed line in .zshrc. Preserve every other byte, including non-UTF-8 content.

use super::super::paths::{Home, clean_absolute_path};
use super::{MARKER, Startup, edit::EditPlan};
use std::ffi::OsString;
use std::path::Path;

const SNIPPET_PREFIX: &str = "() { emulate -L zsh; local d=";
const SNIPPET_SUFFIX: &str = concat!(
    "; local -a p=(\"$d\"); local e; ",
    "if [[ -n \"${PATH-}\" ]]; then ",
    "for e in \"${path[@]}\"; do ",
    "if [[ \"$e\" != \"$d\" ]]; then p+=(\"$e\"); fi; ",
    "done; fi; ",
    "path=(\"${p[@]}\"); export PATH; } # oneiron PATH",
);

pub(super) fn target(home: &Home, raw: Option<OsString>) -> Result<Startup, String> {
    let Some(value) = raw.filter(|s| !s.is_empty()) else {
        return Ok(Startup {
            path: home.real.join(".zshrc"),
            display: Some(home.spelled.join(".zshrc")),
        });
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

    let display = home.display(&canon, &clean, "ZDOTDIR")?.join(".zshrc");
    Ok(Startup {
        display: Some(display),
        path: canon.join(".zshrc"),
    })
}

#[derive(Debug, PartialEq, Eq)]
pub(super) struct ManagedLine(pub(super) String);

impl ManagedLine {
    pub(super) fn for_bin(bin: &str) -> Self {
        let quoted = zsh_single_quote(bin);
        Self(format!("{SNIPPET_PREFIX}{quoted}{SNIPPET_SUFFIX}"))
    }

    fn as_str(&self) -> &str {
        &self.0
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

pub(super) fn managed_span(bytes: &[u8]) -> Result<Option<std::ops::Range<usize>>, String> {
    let mut offset = 0;
    let mut span = None;
    for line in bytes.split_inclusive(|&b| b == b'\n') {
        let start = offset;
        offset += line.len();
        let content = line.strip_suffix(b"\n").unwrap_or(line);
        let content = content.strip_suffix(b"\r").unwrap_or(content);
        let Some(code) = content.strip_suffix(MARKER) else {
            continue;
        };
        let first = code.iter().find(|&&b| !matches!(b, b' ' | b'\t'));
        if !matches!(code.last(), Some(b' ' | b'\t')) || matches!(first, None | Some(b'#')) {
            continue;
        }
        if span.is_some() {
            return Err(
                "refusing to edit startup file: found multiple `# oneiron PATH` lines".to_string(),
            );
        }
        span = Some(start..offset);
    }
    Ok(span)
}

pub(super) fn plan_zshrc_edit(
    existing: Option<&[u8]>,
    line: &ManagedLine,
) -> Result<EditPlan, String> {
    let existing = existing.unwrap_or_default();
    let range = managed_span(existing)?.unwrap_or(existing.len()..existing.len());
    let mut out = Vec::with_capacity(existing.len() + line.0.len() + 2);
    out.extend_from_slice(&existing[..range.start]);
    if !out.is_empty() && !out.ends_with(b"\n") {
        out.push(b'\n');
    }
    out.extend_from_slice(line.as_str().as_bytes());
    out.push(b'\n');
    out.extend_from_slice(&existing[range.end..]);
    Ok(if out == existing {
        EditPlan::Unchanged
    } else {
        EditPlan::Write(out)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A path stands in the line as text, with no two quotes side by side (which RC_QUOTES reads as one).
    #[test]
    fn zsh_single_quote_avoids_adjacent_quotes_and_preserves_data() {
        for (path, quoted) in [
            ("/tmp/o'brien", r"'/tmp/o'\''brien'"),
            ("/tmp/a''b", r"'/tmp/a'\'\''b'"),
            ("/tmp/$HOME/\"q\"", "'/tmp/$HOME/\"q\"'"),
        ] {
            assert_eq!(zsh_single_quote(path), quoted);
        }
    }

    /// The engine's line is replaced where it stands, or put at the end; every other byte stays, and two such lines are
    /// the person's to settle.
    #[test]
    fn plan_zshrc_edit_handles_append_no_newline_retarget_idempotence_and_conflict() {
        let line = ManagedLine("new # oneiron PATH".to_string());
        let plan = |before: Option<&[u8]>| plan_zshrc_edit(before, &line);
        let new = "new # oneiron PATH\n";
        let write = |text: String| Ok(EditPlan::Write(text.into_bytes()));
        assert_eq!(plan(None), write(new.into()));
        assert_eq!(
            plan(Some(b"A=1\nnew # oneiron PATH\n")),
            Ok(EditPlan::Unchanged)
        );
        for ours in [
            "old # oneiron PATH\n",
            "() { local d='/a#b'; } # oneiron PATH\r\n",
            "old\t# oneiron PATH\n",
        ] {
            assert_eq!(
                plan(Some(format!("A=1\n{ours}B=2").as_bytes())),
                write(format!("A=1\n{new}B=2")),
                "{ours:?}"
            );
        }
        for theirs in [
            "",
            "A=1\n",
            "# oneiron PATH\n",
            "  # oneiron PATH\n",
            "# old: A=1 # oneiron PATH\n",
            "A=1 # oneiron PATH helper\n",
            "A=1 # oneiron path\n",
            "A=1 # oneiron PATH \n",
            "echo foo# oneiron PATH\n",
            "echo \"# oneiron PATH\"\n",
        ] {
            assert_eq!(
                plan(Some(theirs.as_bytes())),
                write(format!("{theirs}{new}")),
                "{theirs:?}"
            );
        }
        assert_eq!(plan(Some(b"A=1")), write(format!("A=1\n{new}")));
        assert_eq!(
            plan(Some(b"\xff\xfe\n")),
            Ok(EditPlan::Write([b"\xff\xfe\n", new.as_bytes()].concat()))
        );
        assert!(plan(Some(b"one # oneiron PATH\ntwo # oneiron PATH\n")).is_err());
    }
}
