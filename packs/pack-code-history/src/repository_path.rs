// PORTED FROM crates/oneiron/src/code_symbol/validate.rs @ fc850abbb26
//! The rules of a repository-relative path and of a short text field (lines 152 to 199 of the old file):
//! the one place the pure parts check them.

use crate::code_refusal::CodeRefusal;

/// The longest repository path, in bytes (a bound of the forms' decoders, not a Setting: brief 9).
pub const REPOSITORY_PATH_MAX_BYTES: usize = 4096;
/// The longest symbol name, in bytes.
pub const SYMBOL_NAME_MAX_BYTES: usize = 1024;

/// Refuses a path that is not a normalised, repository-relative path: empty or longer than
/// [`REPOSITORY_PATH_MAX_BYTES`], with leading or trailing whitespace, with a control character, absolute,
/// with a backslash, or with an empty, `.` or `..` segment.
///
/// # Errors
/// [`CodeRefusal::InvalidSource`] naming the broken rule.
pub fn check_repository_path(path: &str) -> Result<(), CodeRefusal> {
    if path.is_empty() || path.len() > REPOSITORY_PATH_MAX_BYTES {
        return Err(CodeRefusal::InvalidSource("file path"));
    }
    if path.trim() != path {
        return Err(CodeRefusal::InvalidSource(
            "text fields must not have leading or trailing whitespace",
        ));
    }
    if path.chars().any(char::is_control) {
        return Err(CodeRefusal::InvalidSource(
            "text fields must not contain control characters",
        ));
    }
    if path.starts_with('/') || path.contains('\\') {
        return Err(CodeRefusal::InvalidSource("file path must be repository-relative"));
    }
    if path.split('/').any(|part| part.is_empty() || part == "." || part == "..") {
        return Err(CodeRefusal::InvalidSource(
            "file path must be normalized and cannot contain . or .. segments",
        ));
    }
    Ok(())
}

/// Refuses a text field that is empty, longer than `max_bytes`, trimmed differently, or holds a control
/// character. `field` names the field in the refusal.
///
/// # Errors
/// [`CodeRefusal::InvalidSource`].
pub fn check_text_field(text: &str, max_bytes: usize, field: &'static str) -> Result<(), CodeRefusal> {
    if text.is_empty() || text.len() > max_bytes {
        return Err(CodeRefusal::InvalidSource(field));
    }
    if text.trim() != text {
        return Err(CodeRefusal::InvalidSource(
            "text fields must not have leading or trailing whitespace",
        ));
    }
    if text.chars().any(char::is_control) {
        return Err(CodeRefusal::InvalidSource(
            "text fields must not contain control characters",
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A path is normalised before it is a key (the invariant of the dropped `SN/validation.rs`).
    #[test]
    fn a_path_is_normalised_and_relative_before_it_is_a_key() {
        for good in ["src/lib.rs", "a", "dir/sub/file.txt", "x.y/z"] {
            assert_eq!(check_repository_path(good), Ok(()), "{good}");
        }
        let too_long = "a".repeat(REPOSITORY_PATH_MAX_BYTES + 1);
        for bad in [
            "", " src/lib.rs", "src/lib.rs ", "/abs", "a\\b", "a//b", "./a", "a/../b", "a/.", "a/\u{7}b",
            "a/b/", too_long.as_str(),
        ] {
            assert!(check_repository_path(bad).is_err(), "{bad:?} must be refused");
        }
        assert_eq!(check_repository_path(&"a".repeat(REPOSITORY_PATH_MAX_BYTES)), Ok(()));
    }

    #[test]
    fn a_text_field_is_bounded_trimmed_and_printable() {
        assert_eq!(check_text_field("name", 4, "symbol name"), Ok(()));
        assert_eq!(check_text_field("names", 4, "symbol name"), Err(CodeRefusal::InvalidSource("symbol name")));
        assert!(check_text_field("", 4, "f").is_err());
        assert!(check_text_field(" a", 4, "f").is_err());
        assert!(check_text_field("a\tb", 4, "f").is_err());
    }
}
