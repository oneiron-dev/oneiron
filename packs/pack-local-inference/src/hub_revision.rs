// PORTED FROM crates/oneiron-server/src/embedder/local/model_manager/revision.rs @ fc850abbb26
//! One pin, one commit (old FIX 9489, FIX 10755, FIX 10757).
//!
//! A pinned revision may be a branch or a tag, which can move to other weights. Every file and the transform the vault
//! admits are bound to ONE commit. A transform that already names a commit loads that commit again with no request,
//! so a ref that moved keeps serving the weights the stored vectors came from. A full commit is used as it stands and
//! binds its transform as a ref that names it does. An operator's own folder is bound to no hub commit.
//!
//! NO REQUEST IS PLANNED HERE. The old code asked the hub once to resolve a ref (`/api/models/{repo}/revision/{ref}`)
//! and later warned when the ref had moved; the pack's request table holds one GET, a pinned file at a commit, so
//! that lookup is not ported: a ref that no pinned transform resolves is refused (a pin names its commit), and so is
//! every name that is not plain (`..` among them), an operator's folder's too: nothing reaches outside the pin.

/// Ceiling on a repository name or a revision taken from a pin row (a value the outside chose).
pub const NAME_BYTES_AT_MOST: usize = 256;

/// Why a revision could not be planned.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RevisionRefusal {
    /// The repository is not a plain `org/name`, or the revision is not one plain segment: letters, digits, `.`, `_`
    /// and `-` only, no segment of only dots, at most [`NAME_BYTES_AT_MOST`] bytes each.
    NotPlain,
    /// The revision is a ref no pinned transform resolves, and no request resolves one: a pin names a full commit.
    NotACommit,
}

/// What a load needs before any file is fetched.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RevisionPlan {
    /// A full commit, used as it stands.
    AsConfigured { commit: String },
    /// The commit came from the vault's pinned transform: no request.
    FromPin { requested: String, commit: String },
}

/// Whether `revision` is a full commit id: forty lowercase hex digits.
pub fn is_full_commit(revision: &str) -> bool {
    revision.len() == 40 && revision.bytes().all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

/// One plain segment: not only dots; letters, digits, `.`, `_`, `-` only.
pub(crate) fn is_plain_segment(segment: &str) -> bool {
    segment.len() <= NAME_BYTES_AT_MOST
        && segment.bytes().any(|byte| byte != b'.')
        && segment.bytes().all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'-'))
}

/// The old cache identity check: the repository is a plain `org/name` and the revision one plain segment, so neither
/// reaches past the hub's model route.
pub fn check_plain_repo_and_revision(repo: &str, revision: &str) -> Result<(), RevisionRefusal> {
    let repo_plain = repo.split_once('/').is_some_and(|(org, name)| is_plain_segment(org) && is_plain_segment(name));
    if repo_plain && is_plain_segment(revision) { Ok(()) } else { Err(RevisionRefusal::NotPlain) }
}

/// The commit a vault's pinned transform names: the `;revision=<commit>` a load bound into it, when that is a full
/// commit.
pub fn pinned_commit(transform: &str) -> Option<&str> {
    let (_, commit) = transform.rsplit_once(";revision=")?;
    is_full_commit(commit).then_some(commit)
}

/// `transform` bound to the commit the files come from (FIX 10755): one commit makes one transform however it is
/// pinned. An operator's folder, which no hub commit names, leaves it as it is.
pub fn bind_transform_to_commit(transform: &str, commit: &str, operator_folder: bool) -> String {
    if operator_folder { transform.to_owned() } else { format!("{transform};revision={commit}") }
}

/// The plan for one pinned model: the names must be plain, an operator's folder's too; a full commit as it stands;
/// else the commit the vault's pinned transform names (not for an operator's folder: no hub commit is invented for
/// it); else refused. Never a guess, never a request.
pub fn plan_revision(
    repo: &str,
    revision: &str,
    operator_folder: bool,
    pinned_transform: Option<&str>,
) -> Result<RevisionPlan, RevisionRefusal> {
    check_plain_repo_and_revision(repo, revision)?;
    if is_full_commit(revision) {
        return Ok(RevisionPlan::AsConfigured { commit: revision.to_owned() });
    }
    match pinned_transform.and_then(pinned_commit) {
        Some(commit) if !operator_folder => Ok(RevisionPlan::FromPin { requested: revision.to_owned(), commit: commit.to_owned() }),
        _ => Err(RevisionRefusal::NotACommit),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const COMMIT: &str = "0123456789abcdef0123456789abcdef01234567";

    #[test]
    fn a_path_outside_the_pin_a_ref_or_a_request_the_table_refuses_is_never_planned() {
        assert!(plan_revision("../../x", "main", true, None).is_err());
        assert!(plan_revision("../../x", COMMIT, false, None).is_err());
        assert!(plan_revision("org/model", "main", true, None).is_err(), "a ref is no commit");
        assert!(plan_revision("org/model", "main", false, None).is_err(), "the table holds no GET of a ref");
    }

    #[test]
    fn a_full_commit_is_forty_lowercase_hex_digits() {
        assert!(is_full_commit(COMMIT));
        assert!(!is_full_commit(&COMMIT.to_uppercase()));
        assert!(!is_full_commit(&COMMIT[..39]));
        assert!(!is_full_commit("main"));
    }

    #[test]
    fn fix_9489_a_ref_with_a_pinned_commit_loads_that_commit_with_no_request() {
        let transform = format!("qwen3;revision={COMMIT}");
        assert_eq!(
            plan_revision("org/model", "main", false, Some(&transform)),
            Ok(RevisionPlan::FromPin { requested: "main".into(), commit: COMMIT.into() })
        );
        // A pin that names no full commit is no pin, and no request resolves the ref: refused.
        assert_eq!(plan_revision("org/model", "main", false, Some("qwen3;revision=main")), Err(RevisionRefusal::NotACommit));
        // A full commit is used as it stands, for an operator's folder as for the hub; a ref of a folder takes no pin.
        assert_eq!(plan_revision("org/model", COMMIT, true, None), Ok(RevisionPlan::AsConfigured { commit: COMMIT.into() }));
        assert_eq!(plan_revision("org/model", "main", true, Some(&transform)), Err(RevisionRefusal::NotACommit));
    }

    #[test]
    fn fix_10755_one_commit_makes_one_transform_however_it_is_pinned() {
        let by_ref = bind_transform_to_commit("qwen3", COMMIT, false);
        assert_eq!(pinned_commit(&by_ref), Some(COMMIT));
        assert_eq!(bind_transform_to_commit("qwen3", COMMIT, true), "qwen3");
    }

    #[test]
    fn names_that_reach_past_the_hub_route_are_refused_before_any_request() {
        for (repo, revision) in [("org", "main"), ("org/..", "main"), ("org/m", ".."), ("org/m", "a/b"), ("o/m/x", "main")]
        {
            assert_eq!(plan_revision(repo, revision, false, None), Err(RevisionRefusal::NotPlain), "{repo} {revision}");
        }
        let long = "a".repeat(NAME_BYTES_AT_MOST + 1);
        assert_eq!(plan_revision("org/model", &long, false, None), Err(RevisionRefusal::NotPlain));
    }
}
