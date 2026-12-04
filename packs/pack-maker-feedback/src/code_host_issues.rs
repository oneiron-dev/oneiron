// PORTED FROM crates/oneiron/src/feedback/triage/github.rs @ fc850abbb26 (lines 28-88, 164-222), with
// crates/oneiron/src/feedback/triage/source_state.rs (lines 1-73), the fault of
// crates/oneiron/src/feedback/triage/source.rs (lines 12-22) and the records of
// crates/oneiron-records/src/feedback/triage/github.rs and crates/oneiron-verb-wire/src/feedback/triage/github.rs
//! A maker's issues read at a code host. A source is bound to one exact repository, `github:<owner>/<repo>`, with
//! no default; a revision of an item is told by its update time and the digest of its canonical bytes. A page is
//! landed only when it is the source's and was read from the continuation the source still holds; the walk moves
//! to the page's next link or, on the last page, back to the first under a new generation.

use core_pack_api::base::fingerprint::{Id, Purpose};
use serde::{Deserialize, Serialize};

/// The prefix of a code host source's name.
pub const CODE_HOST_SOURCE_PREFIX: &str = "github:";
/// Ceiling on the items of one page (the host's page is at most 100).
pub const MAX_PAGE_ITEMS: usize = 1000;

const REVISION_DIGEST: Purpose = Purpose::new("feedback.code_host.revision.v1");

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum IssueKind {
    Issue,
    /// The listing's entry carries a `pull_request` key.
    PullRequest,
}

/// One issue or pull request at one revision, every field the triage keeps; its canonical encoding (named
/// MessagePack) is the bytes its evidence keeps.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct IssueRevision {
    /// The source it was bound under: `github:<owner>/<repo>`.
    pub repo: String,
    pub id: u64,
    pub node_id: String,
    pub number: u64,
    pub html_url: String,
    pub title: String,
    pub body: Option<String>,
    /// `open` or `closed`, as the source names it.
    pub state: String,
    /// When the source last changed it, as the source names it.
    pub updated_at: String,
    pub kind: IssueKind,
}

/// An item's name and revision in a source.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SourceRef {
    pub source: String,
    pub id: String,
    /// `<updated_at>/<digest of the canonical bytes>`.
    pub revision: String,
}

/// Where a walk of a source stands.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SweepContinuation {
    /// One more each time a walk reaches the last page.
    pub generation: u64,
    /// The next page, as the last page's `Link: rel="next"` named it; `None`: the walk starts at the first page.
    pub next: Option<String>,
    /// The ETag the last page carried: evidence of the listing, never an item's revision.
    pub etag: Option<String>,
}

/// What a source answered in place of a page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SourceFault<K> {
    pub kind: K,
    /// The HTTP status, when the source answered.
    pub status: Option<u16>,
    /// The retry time the source named, when it named one.
    pub retry_after: Option<u64>,
}

/// Why a page was refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PageRefused {
    /// The source is no `github:<owner>/<repo>`, or an item is another source's.
    NotTheSource,
    /// Over [`MAX_PAGE_ITEMS`].
    TooManyItems,
    /// The generation would pass the largest number.
    GenerationOverflow,
}

/// Whether `source` names exactly one repository: `github:<owner>/<repo>`, both parts non-empty, no third part.
#[must_use]
pub fn is_code_host_source(source: &str) -> bool {
    source
        .strip_prefix(CODE_HOST_SOURCE_PREFIX)
        .and_then(|repo| repo.split_once('/'))
        .is_some_and(|(owner, name)| !owner.is_empty() && !name.is_empty() && !name.contains('/'))
}

/// An item's name and revision, and its canonical bytes.
#[must_use]
pub fn issue_revision(issue: &IssueRevision) -> (SourceRef, Vec<u8>) {
    // A struct of strings, numbers and a closed enum always encodes.
    let bytes = rmp_serde::to_vec_named(issue).unwrap_or_default();
    let digest = Id::of(REVISION_DIGEST, &[&bytes]).to_hex();
    let source_ref = SourceRef {
        source: issue.repo.clone(),
        id: issue.id.to_string(),
        revision: format!("{}/{digest}", issue.updated_at),
    };
    (source_ref, bytes)
}

/// The continuation after a page read from `read` lands, and whether the walk completed (the page was the last).
/// Refused when the page is not the source's; the caller first checks [`page_is_current`].
pub fn continuation_after_page(
    source: &str,
    items: &[IssueRevision],
    read: Option<&SweepContinuation>,
    next: Option<String>,
    etag: Option<String>,
) -> Result<(SweepContinuation, bool), PageRefused> {
    if items.len() > MAX_PAGE_ITEMS {
        return Err(PageRefused::TooManyItems);
    }
    if !is_code_host_source(source) || items.iter().any(|item| item.repo != source) {
        return Err(PageRefused::NotTheSource);
    }
    let mut generation = read.map_or(0, |read| read.generation);
    let completed = next.is_none();
    if completed {
        generation = generation.checked_add(1).ok_or(PageRefused::GenerationOverflow)?;
    }
    Ok((SweepContinuation { generation, next, etag }, completed))
}

/// A page lands only when it was read from the continuation the source still holds: another walk moved it since,
/// and this page writes nothing.
#[must_use]
pub fn page_is_current(held: Option<&SweepContinuation>, read: Option<&SweepContinuation>) -> bool {
    held == read
}

/// The source a handoff of an item still keeps, or, once the owner erased its evidence, the item's name alone.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case", deny_unknown_fields)]
pub enum HandoffSource<E> {
    Retained { source_ref: SourceRef, evidence: E },
    Erased { source: String, id: String, at: u64 },
}

impl<E> HandoffSource<E> {
    /// The source's name and the item's id.
    #[must_use]
    pub fn name(&self) -> (&str, &str) {
        match self {
            Self::Retained { source_ref, .. } => (&source_ref.source, &source_ref.id),
            Self::Erased { source, id, .. } => (source, id),
        }
    }

    /// A kept source matches only its exact revision; an erased one matches the item by name, so an erased
    /// revision is never taken in again as new.
    #[must_use]
    pub fn matches(&self, requested: &SourceRef) -> bool {
        match self {
            Self::Retained { source_ref, .. } => source_ref == requested,
            Self::Erased { source, id, .. } => *source == requested.source && *id == requested.id,
        }
    }

    /// The source after its evidence is erased at `at`: the name stays, the revision and the evidence go. An
    /// erased source stays as it was.
    #[must_use]
    pub fn erased(self, at: u64) -> Self {
        match self {
            Self::Retained { source_ref, .. } => Self::Erased { source: source_ref.source, id: source_ref.id, at },
            erased @ Self::Erased { .. } => erased,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SOURCE: &str = "github:example-org/example-repo";

    fn issue(repo: &str, updated_at: &str) -> IssueRevision {
        IssueRevision {
            repo: repo.to_owned(),
            id: 42,
            node_id: "node-42".to_owned(),
            number: 7,
            html_url: "https://example.com/issues/7".to_owned(),
            title: "It breaks".to_owned(),
            body: None,
            state: "open".to_owned(),
            updated_at: updated_at.to_owned(),
            kind: IssueKind::Issue,
        }
    }

    #[test]
    fn a_source_names_exactly_one_repository_with_no_default() {
        assert!(is_code_host_source(SOURCE));
        assert!(!is_code_host_source("github:"));
        assert!(!is_code_host_source("github:owner"));
        assert!(!is_code_host_source("github:owner/"));
        assert!(!is_code_host_source("github:/repo"));
        assert!(!is_code_host_source("github:owner/repo/extra"));
        assert!(!is_code_host_source("gitlab:owner/repo"));
    }

    #[test]
    fn a_revision_is_told_by_its_update_time_and_its_bytes() {
        let (first, bytes) = issue_revision(&issue(SOURCE, "2026-01-01T00:00:00Z"));
        assert_eq!(first.id, "42");
        assert!(first.revision.starts_with("2026-01-01T00:00:00Z/"));
        assert_eq!(rmp_serde::from_slice::<IssueRevision>(&bytes).ok(), Some(issue(SOURCE, "2026-01-01T00:00:00Z")));
        let mut retitled = issue(SOURCE, "2026-01-01T00:00:00Z");
        retitled.title = "It breaks badly".to_owned();
        assert_ne!(issue_revision(&retitled).0.revision, first.revision, "same time, other bytes");
        assert_ne!(issue_revision(&issue(SOURCE, "2026-01-02T00:00:00Z")).0.revision, first.revision);
    }

    #[test]
    fn a_page_with_another_sources_item_is_refused() {
        let items = [issue(SOURCE, "t"), issue("github:other/repo", "t")];
        assert_eq!(continuation_after_page(SOURCE, &items, None, None, None), Err(PageRefused::NotTheSource));
        assert_eq!(continuation_after_page("github:x", &[], None, None, None), Err(PageRefused::NotTheSource));
    }

    #[test]
    fn the_last_page_starts_a_new_generation_and_a_middle_page_keeps_it() {
        let read = SweepContinuation { generation: 3, next: Some("page-2".to_owned()), etag: None };
        let (middle, done) =
            continuation_after_page(SOURCE, &[], Some(&read), Some("page-3".to_owned()), Some("e".to_owned()))
                .expect("the source's page");
        assert_eq!((middle.generation, done, middle.next.as_deref()), (3, false, Some("page-3")));
        let (last, done) = continuation_after_page(SOURCE, &[], Some(&read), None, None).expect("the source's page");
        assert_eq!((last.generation, done, last.next), (4, true, None));
        let full = SweepContinuation { generation: u64::MAX, next: None, etag: None };
        assert_eq!(continuation_after_page(SOURCE, &[], Some(&full), None, None), Err(PageRefused::GenerationOverflow));
    }

    #[test]
    fn a_page_read_from_a_moved_continuation_is_stale() {
        let held = SweepContinuation { generation: 1, next: Some("p2".to_owned()), etag: None };
        assert!(page_is_current(Some(&held), Some(&held.clone())));
        assert!(!page_is_current(Some(&held), None));
        assert!(page_is_current(None, None));
    }

    #[test]
    fn an_erased_revision_keeps_its_name_and_still_matches_its_item() {
        let (source_ref, _) = issue_revision(&issue(SOURCE, "t1"));
        let kept = HandoffSource::Retained { source_ref: source_ref.clone(), evidence: 9_u32 };
        let (later, _) = issue_revision(&issue(SOURCE, "t2"));
        assert!(kept.matches(&source_ref) && !kept.matches(&later));
        let erased = kept.erased(100);
        assert_eq!(erased, HandoffSource::Erased { source: SOURCE.to_owned(), id: "42".to_owned(), at: 100 });
        assert!(erased.matches(&later), "an erased item is not taken in again by a newer revision");
        assert_eq!(erased.clone().erased(200), erased);
    }
}
