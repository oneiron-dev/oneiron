// PORTED FROM crates/oneiron-server/src/embedder/local/model_manager/revision.rs @ fc850abbb26
//! One hub ref, one commit (old FIX 9489, FIX 10755, FIX 10757).
//!
//! A pinned revision may be a branch or a tag, which can move to other weights. Before any file is fetched, the ref
//! is resolved once to the commit it names now, and every file and the transform the vault admits are bound to that
//! commit. A transform that already names a commit loads that commit again with no request, so a ref that moved keeps
//! serving the weights the stored vectors came from; the hub is asked only afterwards, and a move is a warning, never
//! a refusal. A full commit is used as it stands, with no request, and binds its transform as a ref that names it does.
//! An operator's own folder of files is taken as found, with no hub commit invented for it.
//!
//! The request itself, its timeouts and its retries are the spine's (a declared request); this module plans which
//! request, if any, is needed, and reads its answer.

/// The longest answer the ref lookup reads: the hub's model card for one revision, which lists its files.
pub const HUB_REVISION_ANSWER_AT_MOST: usize = 4 * 1024 * 1024;
/// Ceiling on a repository name or a revision taken from a pin row (a value the outside chose).
pub const NAME_BYTES_AT_MOST: usize = 256;

/// Why a revision could not be planned or read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RevisionRefusal {
    /// The repository is not a plain `org/name`, or the revision is not one plain segment: letters, digits, `.`, `_`
    /// and `-` only, no segment of only dots, at most [`NAME_BYTES_AT_MOST`] bytes each.
    NotPlain,
    /// The hub's answer is longer than [`HUB_REVISION_ANSWER_AT_MOST`].
    AnswerTooLong,
    /// The hub's answer is not JSON with a `sha` text.
    AnswerNamesNoCommit,
    /// The hub's answer names a `sha` that is not a full commit.
    AnswerNamesNoFullCommit,
}

/// What a load needs before any file is fetched.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RevisionPlan {
    /// The revision is used as it stands, with no request: a full commit, or an operator's folder.
    AsConfigured { commit: String },
    /// The commit came from the vault's pinned transform: no request now; check the ref off the load path later
    /// ([`ref_moved_warning`]).
    FromPin { requested: String, commit: String },
    /// Ask the hub once at this path (GET, no body); its answer is read by [`read_hub_revision_answer`].
    AskHub { path: String },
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

/// The plan for one pinned model, in the old order: an operator's folder or a full commit as it stands (no check, no
/// request); else the names must be plain; then the commit the vault's pinned transform names, with no request; else
/// one question to the hub. Never a guess.
pub fn plan_revision(
    repo: &str,
    revision: &str,
    operator_folder: bool,
    pinned_transform: Option<&str>,
) -> Result<RevisionPlan, RevisionRefusal> {
    if operator_folder || is_full_commit(revision) {
        return Ok(RevisionPlan::AsConfigured { commit: revision.to_owned() });
    }
    check_plain_repo_and_revision(repo, revision)?;
    if let Some(commit) = pinned_transform.and_then(pinned_commit) {
        return Ok(RevisionPlan::FromPin { requested: revision.to_owned(), commit: commit.to_owned() });
    }
    Ok(RevisionPlan::AskHub { path: hub_revision_path(repo, revision)? })
}

/// The hub's route for one ref, the names checked plain first.
pub fn hub_revision_path(repo: &str, revision: &str) -> Result<String, RevisionRefusal> {
    check_plain_repo_and_revision(repo, revision)?;
    Ok(format!("/api/models/{repo}/revision/{revision}"))
}

/// The commit the hub's answer names: at most [`HUB_REVISION_ANSWER_AT_MOST`] bytes, JSON with a `sha` that is a full
/// commit. The status is read by the caller first (anything but a success is a failed lookup).
pub fn read_hub_revision_answer(body: &[u8]) -> Result<String, RevisionRefusal> {
    if body.len() > HUB_REVISION_ANSWER_AT_MOST {
        return Err(RevisionRefusal::AnswerTooLong);
    }
    #[derive(serde::Deserialize)]
    struct Revision {
        sha: String,
    }
    let answer: Revision = serde_json::from_slice(body).map_err(|_| RevisionRefusal::AnswerNamesNoCommit)?;
    if is_full_commit(&answer.sha) { Ok(answer.sha) } else { Err(RevisionRefusal::AnswerNamesNoFullCommit) }
}

/// The owner's warning when a ref served from the vault's pin names another commit now; `None` when it still names
/// the one served. A lookup that failed is no warning: the pinned commit is served as before.
pub fn ref_moved_warning(repo: &str, requested: &str, serving: &str, now: &str) -> Option<String> {
    (now != serving).then(|| {
        format!(
            "{repo}@{requested} now names commit {now}; this vault keeps serving its pinned commit {serving}, and a \
             re-embed takes the new weights"
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const COMMIT: &str = "0123456789abcdef0123456789abcdef01234567";

    #[test]
    fn a_full_commit_is_forty_lowercase_hex_digits() {
        assert!(is_full_commit(COMMIT));
        assert!(!is_full_commit(&COMMIT.to_uppercase()));
        assert!(!is_full_commit(&COMMIT[..39]));
        assert!(!is_full_commit("main"));
    }

    #[test]
    fn a_full_commit_or_an_operator_folder_plans_no_request() {
        assert_eq!(
            plan_revision("org/model", COMMIT, false, None),
            Ok(RevisionPlan::AsConfigured { commit: COMMIT.into() })
        );
        // An operator's folder is taken as found, with no plain-name check (old `without_lookup`).
        assert_eq!(
            plan_revision("../../x", "main", true, None),
            Ok(RevisionPlan::AsConfigured { commit: "main".into() })
        );
    }

    #[test]
    fn fix_9489_a_ref_with_a_pinned_commit_loads_that_commit_with_no_request() {
        let transform = format!("qwen3;revision={COMMIT}");
        assert_eq!(
            plan_revision("org/model", "main", false, Some(&transform)),
            Ok(RevisionPlan::FromPin { requested: "main".into(), commit: COMMIT.into() })
        );
        // A pin that names no full commit is no pin: the hub is asked.
        assert_eq!(
            plan_revision("org/model", "main", false, Some("qwen3;revision=main")),
            Ok(RevisionPlan::AskHub { path: "/api/models/org/model/revision/main".into() })
        );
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

    #[test]
    fn the_hub_answer_must_name_a_full_commit_within_its_cap() {
        assert_eq!(read_hub_revision_answer(format!("{{\"sha\":\"{COMMIT}\",\"x\":1}}").as_bytes()), Ok(COMMIT.into()));
        assert_eq!(read_hub_revision_answer(b"{\"sha\":\"main\"}"), Err(RevisionRefusal::AnswerNamesNoFullCommit));
        assert_eq!(read_hub_revision_answer(b"{}"), Err(RevisionRefusal::AnswerNamesNoCommit));
        let long = vec![b' '; HUB_REVISION_ANSWER_AT_MOST + 1];
        assert_eq!(read_hub_revision_answer(&long), Err(RevisionRefusal::AnswerTooLong));
    }

    #[test]
    fn a_moved_ref_is_a_warning_and_never_a_refusal() {
        assert_eq!(ref_moved_warning("org/m", "main", COMMIT, COMMIT), None);
        let other = "f".repeat(40);
        assert!(ref_moved_warning("org/m", "main", COMMIT, &other).is_some_and(|w| w.contains(COMMIT)));
    }
}
