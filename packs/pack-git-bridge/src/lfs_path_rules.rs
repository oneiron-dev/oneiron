// PORTED FROM crates/oneiron/src/origin/lfs/path_policy.rs @ fc850abbb26
//! Which large files a mirror must hold to build: ordered rules, each an exact repository path or a directory
//! prefix with its class; the first rule that matches decides; a path no rule matches is repository-large. A rule
//! never reads a byte count. The rules are the Setting `git.lfs.needed_to_build`; the path check of a rule is
//! `crates/oneiron-store/src/code_snapshot/validation.rs` (`validate_manifest_path`).

/// The class of a large file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LfsAssetClass {
    /// A large file the repository carries.
    RepositoryLarge,
    /// A file a build needs: a mirror must hold its bytes.
    BuildRequired,
}

/// The paths one rule names: one path, or every path under a directory at a `/` boundary (`vendor` matches
/// `vendor/lib.bin`, not `vendor` itself nor `vendor-other/lib.bin`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LfsPathMatch {
    Exact(String),
    Prefix(String),
}

/// One ordered rule.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LfsPathRule {
    pub path_match: LfsPathMatch,
    pub class: LfsAssetClass,
}

/// The longest path a rule names (a manifest path's bound).
pub const RULE_PATH_MAX_BYTES: usize = 4096;
/// Ceiling of rules in one list: it keeps the scan bounded and is no policy.
pub const RULES_CEILING: usize = 4096;

/// Why a rule list was refused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LfsPathRuleRefusal(pub &'static str);

impl LfsPathRule {
    fn text(&self) -> &str {
        match &self.path_match {
            LfsPathMatch::Exact(text) | LfsPathMatch::Prefix(text) => text,
        }
    }

    fn matches(&self, path: &[u8]) -> bool {
        let rule = self.text().as_bytes();
        match self.path_match {
            LfsPathMatch::Exact(_) => path == rule,
            LfsPathMatch::Prefix(_) => path.strip_prefix(rule).is_some_and(|rest| rest.first() == Some(&b'/')),
        }
    }
}

/// A normalized repository-relative path: non-empty, at most `RULE_PATH_MAX_BYTES`, no control character, not
/// absolute, no `\`, no empty, `.` or `..` segment.
pub fn check_rule_path(path: &str) -> Result<(), LfsPathRuleRefusal> {
    if path.is_empty() || path.len() > RULE_PATH_MAX_BYTES {
        return Err(LfsPathRuleRefusal("file path must be non-empty and at most 4096 bytes"));
    }
    if path.chars().any(char::is_control) {
        return Err(LfsPathRuleRefusal("text fields must not contain control characters"));
    }
    if path.starts_with('/') || path.contains('\\') {
        return Err(LfsPathRuleRefusal("file path must be repository-relative"));
    }
    if path.split('/').any(|part| part.is_empty() || part == "." || part == "..") {
        return Err(LfsPathRuleRefusal("file path must be normalized and cannot contain . or .. segments"));
    }
    Ok(())
}

/// Refuses a list with more than `RULES_CEILING` rules or a rule whose path is not normalized: the first refusal.
pub fn check_rules(rules: &[LfsPathRule]) -> Result<(), LfsPathRuleRefusal> {
    if rules.len() > RULES_CEILING {
        return Err(LfsPathRuleRefusal("rules pass RULES_CEILING"));
    }
    rules.iter().try_for_each(|rule| check_rule_path(rule.text()))
}

/// The class of `path` (git's path bytes): the first rule that matches, else repository-large.
#[must_use]
pub fn classify_lfs_path(rules: &[LfsPathRule], path: &[u8]) -> LfsAssetClass {
    rules.iter().find(|rule| rule.matches(path)).map_or(LfsAssetClass::RepositoryLarge, |rule| rule.class)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rule(path_match: LfsPathMatch, class: LfsAssetClass) -> LfsPathRule {
        LfsPathRule { path_match, class }
    }

    #[test]
    fn the_first_matching_rule_decides_and_no_match_is_repository_large() {
        let rules = vec![
            rule(LfsPathMatch::Exact("vendor/keep.bin".into()), LfsAssetClass::RepositoryLarge),
            rule(LfsPathMatch::Prefix("vendor".into()), LfsAssetClass::BuildRequired),
        ];
        assert_eq!(classify_lfs_path(&rules, b"vendor/keep.bin"), LfsAssetClass::RepositoryLarge);
        assert_eq!(classify_lfs_path(&rules, b"vendor/lib.bin"), LfsAssetClass::BuildRequired);
        assert_eq!(classify_lfs_path(&rules, b"vendor"), LfsAssetClass::RepositoryLarge, "a prefix is not its own path");
        assert_eq!(classify_lfs_path(&rules, b"vendor-other/lib.bin"), LfsAssetClass::RepositoryLarge);
        assert_eq!(classify_lfs_path(&[], b"a.bin"), LfsAssetClass::RepositoryLarge);
    }

    #[test]
    fn a_rule_path_that_is_not_normalized_is_refused() {
        for bad in ["", "/abs", "a\\b", "a//b", "./a", "a/..", "a/\u{1}", "a/"] {
            assert!(check_rule_path(bad).is_err(), "{bad:?}");
        }
        assert!(check_rule_path(&"a".repeat(RULE_PATH_MAX_BYTES + 1)).is_err());
        assert!(check_rules(&[rule(LfsPathMatch::Prefix("assets/models".into()), LfsAssetClass::BuildRequired)]).is_ok());
        let many = vec![rule(LfsPathMatch::Exact("a".into()), LfsAssetClass::BuildRequired); RULES_CEILING + 1];
        assert_eq!(check_rules(&many), Err(LfsPathRuleRefusal("rules pass RULES_CEILING")));
    }
}
