//! What the body reads of other packs, each through that pack's declared read verb as a nested call under the
//! caller's own powers. The forms are copies of the published names pages (a port and a form are names, not Rust
//! items); the tests compare them with the real packs byte for byte.

use super::maker_of_hub;
use crate::forms::RouteSeen;
use crate::words;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::scope::Moment;
use core_pack_api::{ActInput, CoreCalls, InnerCall};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

// NAMES[self-heal]: `heal.issues.list` and its forms, as the names page of `self-heal` spells them.
const ISSUES_LIST: Name = Name::new("heal.issues.list");

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum IssueCategory {
    Tool,
    Permission,
    Context,
    Environment,
    Other,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum IssueState {
    Open,
    Withdrawn,
    NoFault,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProposedFix {
    pub problem: String,
    pub fix: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct IssuesArgs {
    pub subject: Option<String>,
    pub state: Option<IssueState>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct IssueSeen {
    pub issue: Id,
    pub category: IssueCategory,
    pub subject: String,
    pub note: String,
    pub fix: Option<ProposedFix>,
    pub refs: Vec<String>,
    pub reporter: Id,
    pub state: IssueState,
    pub follows: Option<Id>,
    pub task: Option<Id>,
    pub try_id: Option<Id>,
    pub filed_at: Moment,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Issues {
    pub issues: Vec<IssueSeen>,
}

// NAMES[hubs]: `hubs.origin` and its forms, as the names page of `hubs` spells them.
const HUBS_ORIGIN: Name = Name::new("hubs.origin");

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PackageArgs {
    pub content_hash: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum HubPin {
    Semver(String),
    Tag(String),
    Commit(String),
    ContentHash(String),
    None,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OriginRow {
    pub content_hash: String,
    pub hub: Id,
    pub ref_string: String,
    pub pin: HubPin,
    pub revision: String,
}

fn framed<T: Serialize>(args: &T) -> Vec<u8> {
    ActInput { args: postcard::to_allocvec(args).expect("an input form encodes: every field is plain data"), ..ActInput::default() }.encode()
}

/// The issue of that id as self-heal shows it to this act's caller at the call's place. One word for an issue
/// that is not there and one the caller is not shown.
pub(super) fn issue_shown(core: &dyn CoreCalls, issue: Id) -> Result<IssueSeen, Refusal> {
    let none = || Refusal::new(words::NO_SUCH_ISSUE, "no issue with that id is shown here");
    match core.call_verb(&ISSUES_LIST, &framed(&IssuesArgs { subject: None, state: None })) {
        InnerCall::Done(bytes) => postcard::from_bytes::<Issues>(&bytes).ok().and_then(|read| read.issues.into_iter().find(|seen| seen.issue == issue)).ok_or_else(none),
        InnerCall::Refused(refusal) => Err(refusal),
        // A read neither waits nor loses its answer; anything else shows no issue.
        InnerCall::Held(_) | InnerCall::DoneNotAtHand(_) => Err(none()),
    }
}

/// The content hash a subject names: 64 lower-case hex characters, with or without the old prefix `skill:`.
pub(super) fn subject_hash(subject: &str) -> Option<&str> {
    let subject = subject.strip_prefix("skill:").unwrap_or(subject);
    (subject.len() == 64 && subject.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))).then_some(subject)
}

/// Where a report about a subject goes: to the ONE maker its origins name; with none, or with two, it stays
/// local (the old rule: exactly one publisher, else no route). The maker comes from where the thing came from,
/// never from the report's words or the caller's say. A subject no hub names, and a vault without the hubs pack,
/// have no maker.
pub(super) fn route_of_subject(core: &dyn CoreCalls, subject: &str, is_bound: impl Fn(Id) -> bool) -> RouteSeen {
    let Some(content_hash) = subject_hash(subject) else { return RouteSeen::Local };
    let origins = match core.call_verb(&HUBS_ORIGIN, &framed(&PackageArgs { content_hash: content_hash.to_string() })) {
        InnerCall::Done(bytes) => postcard::from_bytes::<Vec<OriginRow>>(&bytes).unwrap_or_default(),
        InnerCall::Held(_) | InnerCall::DoneNotAtHand(_) | InnerCall::Refused(_) => Vec::new(),
    };
    let hubs: BTreeSet<Id> = origins.iter().map(|origin| origin.hub).collect();
    match (hubs.len(), hubs.into_iter().next()) {
        (1, Some(hub)) => RouteSeen::Maker { maker: maker_of_hub(hub), hub, bound: is_bound(maker_of_hub(hub)) },
        _ => RouteSeen::Local,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_subject_names_a_package_only_by_its_whole_hash() {
        let hash = "ab".repeat(32);
        assert_eq!(subject_hash(&hash), Some(hash.as_str()));
        assert_eq!(subject_hash(&format!("skill:{hash}")), Some(hash.as_str()));
        for other in ["", "skill:", "a-skill", &hash[1..], &hash.to_uppercase(), &format!("{hash}0")] {
            assert_eq!(subject_hash(other), None, "{other}");
        }
    }

    proptest::proptest! {
        /// Whatever the subject: it names a package only as 64 lower-case hex characters, with or without the
        /// old prefix; nothing else is ever asked of the hubs pack.
        #[test]
        fn only_a_whole_lower_case_hash_is_asked_of_the_hubs(subject in "(skill:)?[0-9a-fA-Fg:]{60,68}") {
            let bare = subject.strip_prefix("skill:").unwrap_or(&subject);
            let whole = bare.len() == 64 && bare.chars().all(|c| c.is_ascii_digit() || ('a'..='f').contains(&c));
            proptest::prop_assert_eq!(subject_hash(&subject), whole.then_some(bare));
        }
    }
}
