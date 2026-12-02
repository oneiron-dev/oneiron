// PORTED FROM crates/oneiron/src/checkout/env_blueprint/values.rs @ fc850abbb26
//! The typed texts of a blueprint (a step's id, a path or glob inside the repository, an environment key, the name of
//! a kept secret) and the one containment grammar they share. A check takes a text and answers why it is refused.

use serde::{Deserialize, Serialize};

use crate::blueprint::{BlueprintError, BlueprintResult};

/// The repository's root for [`RepoRelativePath`]: exactly `.`.
const REPO_RELATIVE_ROOT: &str = ".";

/// The id of one step, unique over `init` and `maintenance` together.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct StepId(pub(crate) String);

impl StepId {
    /// Not empty, and no NUL or ASCII control byte (`< 0x20`, `0x7F`).
    pub fn parse(value: impl Into<String>) -> BlueprintResult<Self> {
        let value = value.into();
        check_step_id(&value).map_err(invalid_value("step_id"))?;
        Ok(Self(value))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// A path inside the repository, `/` between its parts. Refused: empty, absolute, a Windows drive, NUL or a control
/// byte, a backslash, a `/` first or last, an empty part, a `.` or `..` part. The root `.` is the one exception;
/// nothing is normalised.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct RepoRelativePath(pub(crate) String);

impl RepoRelativePath {
    pub fn parse(value: impl Into<String>) -> BlueprintResult<Self> {
        let value = value.into();
        check_repo_relative_path(&value).map_err(invalid_value("repo_relative_path"))?;
        Ok(Self(value))
    }

    /// The repository's root, written `.`.
    pub fn root() -> Self {
        Self(REPO_RELATIVE_ROOT.to_owned())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// A glob inside the repository: the path's grammar exactly, without the root exception. `*`, `?` and `**` stay
/// plain bytes for the reader of knowledge; nothing is expanded here.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct RepoRelativeGlob(pub(crate) String);

impl RepoRelativeGlob {
    pub fn parse(value: impl Into<String>) -> BlueprintResult<Self> {
        let value = value.into();
        check_repo_relative_glob(&value).map_err(invalid_value("repo_relative_glob"))?;
        Ok(Self(value))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// The name of one environment variable: `[A-Za-z_][A-Za-z0-9_]*`.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct EnvKey(pub(crate) String);

impl EnvKey {
    pub fn parse(value: impl Into<String>) -> BlueprintResult<Self> {
        let value = value.into();
        check_env_key(&value).map_err(invalid_value("env_key"))?;
        Ok(Self(value))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// The NAME of a kept secret, never its value: not empty, no NUL or control byte. Nothing here resolves it; the
/// runner is handed the value by the core where the step runs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct SecretName(pub(crate) String);

impl SecretName {
    pub fn parse(value: impl Into<String>) -> BlueprintResult<Self> {
        let value = value.into();
        check_secret_name(&value).map_err(invalid_value("secret_name"))?;
        Ok(Self(value))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// Maps a check's reason onto the closed error kind; the refused text is never echoed.
pub(crate) fn invalid_value(kind: &'static str) -> impl Fn(&'static str) -> BlueprintError {
    move |reason| BlueprintError::InvalidValue { kind, reason }
}

/// A check chosen at run time by the input's variant.
pub(crate) type ValueCheck = fn(&str) -> Result<(), &'static str>;

/// Not empty, and no NUL or ASCII control byte: every identifier an author writes passes this before the detector,
/// so a refused id is never echoed with its control bytes.
fn check_printable_identifier(value: &str) -> Result<(), &'static str> {
    if value.is_empty() {
        return Err("must not be empty");
    }
    if value.bytes().any(|byte| byte < 0x20 || byte == 0x7F) {
        return Err("must not contain NUL or ASCII control bytes");
    }
    Ok(())
}

pub(crate) fn check_step_id(value: &str) -> Result<(), &'static str> {
    check_printable_identifier(value)
}

pub(crate) fn check_secret_name(value: &str) -> Result<(), &'static str> {
    check_printable_identifier(value)
}

pub(crate) fn check_knowledge_source_id(value: &str) -> Result<(), &'static str> {
    check_printable_identifier(value)
}

pub(crate) fn check_repo_relative_path(value: &str) -> Result<(), &'static str> {
    if value == REPO_RELATIVE_ROOT {
        return Ok(());
    }
    check_repo_relative_segments(value)
}

pub(crate) fn check_repo_relative_glob(value: &str) -> Result<(), &'static str> {
    check_repo_relative_segments(value)
}

/// The containment grammar shared by paths and globs, in the old order of its refusals. `*`, `?` and `**` are plain
/// bytes here: this contains a walk out of the repository, it matches nothing.
fn check_repo_relative_segments(value: &str) -> Result<(), &'static str> {
    if value.is_empty() {
        return Err("must not be empty");
    }
    if value.bytes().any(|byte| byte < 0x20 || byte == 0x7F) {
        return Err("must not contain NUL or ASCII control bytes");
    }
    if value.contains('\\') {
        return Err("must not contain a backslash separator");
    }
    if value.starts_with('/') {
        return Err("must be repository-relative, not absolute");
    }
    if value.ends_with('/') {
        return Err("must not end with a separator");
    }
    if has_windows_drive_prefix(value) {
        return Err("must not use a Windows drive prefix");
    }
    for segment in value.split('/') {
        if segment.is_empty() {
            return Err("must not contain an empty segment");
        }
        if segment == "." || segment == ".." {
            return Err("must not contain a `.` or `..` segment");
        }
    }
    Ok(())
}

fn has_windows_drive_prefix(value: &str) -> bool {
    let bytes = value.as_bytes();
    bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':'
}

pub(crate) fn check_env_key(value: &str) -> Result<(), &'static str> {
    let mut bytes = value.bytes();
    let Some(first) = bytes.next() else {
        return Err("must not be empty");
    };
    if !(first.is_ascii_alphabetic() || first == b'_') {
        return Err("must start with an ASCII letter or underscore");
    }
    if !bytes.all(is_env_key_byte) {
        return Err("must contain only ASCII letters, digits, or underscores");
    }
    Ok(())
}

pub(crate) fn is_env_key_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'_'
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_path_or_glob_that_walks_out_of_the_repository_is_refused() {
        for bad in ["", "/etc", "etc/", "a//b", "./a", "a/../b", "..", "C:/x", "a\\b", "a\0b", "a\x7fb"] {
            assert!(check_repo_relative_path(bad).is_err(), "path {bad:?}");
            assert!(check_repo_relative_glob(bad).is_err(), "glob {bad:?}");
        }
        assert!(check_repo_relative_path(".").is_ok());
        assert!(check_repo_relative_glob(".").is_err(), "the root exception is the path's alone");
        for good in ["src", "docs/design.md", "**/*.md", "a/b?/c"] {
            assert!(check_repo_relative_path(good).is_ok() && check_repo_relative_glob(good).is_ok(), "{good:?}");
        }
        assert_eq!(RepoRelativePath::root().as_str(), ".");
    }

    #[test]
    fn an_env_key_and_an_identifier_keep_their_grammar() {
        for good in ["PATH", "_X", "a1_b"] {
            assert!(EnvKey::parse(good).is_ok(), "{good:?}");
        }
        for bad in ["", "1BAD", "BAD-KEY", "A B"] {
            assert!(EnvKey::parse(bad).is_err(), "{bad:?}");
        }
        assert!(StepId::parse("setup step").is_ok());
        assert!(StepId::parse("").is_err() && StepId::parse("a\nb").is_err());
        assert!(SecretName::parse("ci-token").is_ok() && SecretName::parse("a\x7f").is_err());
        let refused = StepId::parse("bad\u{1}id").unwrap_err();
        assert!(!format!("{refused}").contains("bad"), "a refused value is not echoed");
    }
}
