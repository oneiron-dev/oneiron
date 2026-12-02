//! The one refusal of the pure parts: which form was refused and the rule that refused it.

use std::fmt;

/// A value the pure parts refused. The text names the rule, never the refused bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CodeRefusal {
    /// A source text, a path or a symbol name that breaks a rule of the symbol manifest.
    InvalidSource(&'static str),
    /// A mode, a path or an entry of a tree or snapshot that breaks a rule.
    InvalidTree(&'static str),
    /// A conflict value or a resolution that breaks a rule of its closed set of keys.
    InvalidConflict(&'static str),
    /// A code locator (commit, path, content hash, span) that breaks a rule.
    InvalidLocator(&'static str),
}

impl fmt::Display for CodeRefusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            CodeRefusal::InvalidSource(rule) => write!(f, "invalid code source: {rule}"),
            CodeRefusal::InvalidTree(rule) => write!(f, "invalid code tree: {rule}"),
            CodeRefusal::InvalidConflict(rule) => write!(f, "invalid code conflict: {rule}"),
            CodeRefusal::InvalidLocator(rule) => write!(f, "invalid code locator: {rule}"),
        }
    }
}

impl std::error::Error for CodeRefusal {}
