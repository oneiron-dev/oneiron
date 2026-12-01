// PORTED FROM crates/oneiron/src/origin/smart_http/paths.rs @ fc850abbb26
//! A served repository's name and its folder's name (`validate_repo_name` is the store half's,
//! `crates/oneiron-store/src/origin/smart_http/paths.rs`). A name that resolves to no folder is a miss, never an
//! implicit `git init`; resolving the folder, and refusing one that escapes the serving root, is the organ's host's.

/// The longest repository name.
pub const REPO_NAME_MAX_BYTES: usize = 100;
/// The suffix of a served repository's folder.
pub const REPO_DIR_SUFFIX: &str = ".git";

/// Why a repository name was refused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RepoNameRefusal(pub &'static str);

/// A name of 1 to 100 bytes of `[A-Za-z0-9._-]` that does not start with a dot.
pub fn check_repo_name(name: &str) -> Result<(), RepoNameRefusal> {
    if name.is_empty() || name.len() > REPO_NAME_MAX_BYTES {
        return Err(RepoNameRefusal("origin repo name must be non-empty and at most 100 bytes"));
    }
    if name.starts_with('.') {
        return Err(RepoNameRefusal("origin repo name must not start with a dot"));
    }
    if !name.bytes().all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'-')) {
        return Err(RepoNameRefusal("origin repo name must be [A-Za-z0-9._-]"));
    }
    Ok(())
}

/// The folder name of a served repository: `<name>.git`, after the name's check.
pub fn repo_dir_name(name: &str) -> Result<String, RepoNameRefusal> {
    check_repo_name(name)?;
    Ok(format!("{name}{REPO_DIR_SUFFIX}"))
}

/// The repository name of a folder name, when it is one a served repository may have.
#[must_use]
pub fn repo_name_of_dir(dir_name: &str) -> Option<&str> {
    dir_name.strip_suffix(REPO_DIR_SUFFIX).filter(|name| check_repo_name(name).is_ok())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_repo_name_is_bounded_plain_and_never_a_dot_name() {
        assert_eq!(repo_dir_name("demo-1.x").unwrap(), "demo-1.x.git");
        for bad in ["", ".hidden", "a/b", "a b", "..", &"a".repeat(REPO_NAME_MAX_BYTES + 1)] {
            assert!(check_repo_name(bad).is_err(), "{bad}");
        }
        assert_eq!(repo_name_of_dir("demo.git"), Some("demo"));
        assert_eq!(repo_name_of_dir("../x.git"), None);
        assert_eq!(repo_name_of_dir("demo"), None);
    }
}
