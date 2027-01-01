//! The one managed line in .zshrc. Preserve every other byte, including non-UTF-8 content.

use super::super::paths::{Home, clean_absolute_path};
use super::{MARKER, Startup};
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

pub(super) fn line(bin: &str) -> String {
    let quoted = zsh_single_quote(bin);
    format!("{SNIPPET_PREFIX}{quoted}{SNIPPET_SUFFIX}")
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

pub(super) fn updated(existing: Option<&[u8]>, line: &str) -> Result<Option<Vec<u8>>, String> {
    let existing = existing.unwrap_or_default();
    let range = managed_span(existing)?.unwrap_or(existing.len()..existing.len());
    let mut out = Vec::with_capacity(existing.len() + line.len() + 2);
    out.extend_from_slice(&existing[..range.start]);
    if !out.is_empty() && !out.ends_with(b"\n") {
        out.push(b'\n');
    }
    out.extend_from_slice(line.as_bytes());
    out.push(b'\n');
    out.extend_from_slice(&existing[range.end..]);
    Ok((out != existing).then_some(out))
}
