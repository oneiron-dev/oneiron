// PORTED FROM crates/oneiron-server/src/embedder/local/model_manager/revision.rs @ fc850abbb26
//! A transform that already names a commit keeps serving its original weights
//! when the hub's branch or tag moves. An operator's folder has no hub commit.
//! Only pinned-file GETs are available, so an unresolved ref cannot be fetched.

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
    core_pack_api::base::hex::is_lower_hex(revision, Some(40))
}

/// One plain segment: not only dots; letters, digits, `.`, `_`, `-` only.
pub(crate) fn is_plain_segment(segment: &str) -> bool {
    segment.len() <= NAME_BYTES_AT_MOST
        && segment.bytes().any(|byte| byte != b'.')
        && segment.bytes().all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'-'))
}

pub(crate) fn is_plain_repo(repo: &str) -> bool {
    repo.split_once('/').is_some_and(|(org, name)| is_plain_segment(org) && is_plain_segment(name))
}

pub(crate) fn is_plain_path(path: &str) -> bool {
    path.split('/').all(is_plain_segment)
}

pub fn check_plain_repo_and_revision(repo: &str, revision: &str) -> Result<(), RevisionRefusal> {
    if is_plain_repo(repo) && is_plain_segment(revision) { Ok(()) } else { Err(RevisionRefusal::NotPlain) }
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
