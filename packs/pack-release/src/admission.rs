use crate::filing::{Filing, ResultKind};
use crate::requirements::{REQUIRED, required};
use crate::rows::{Detail, HEAD, current, detail_key, head_key};
use core_pack_api::base::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::grant::Holder;
use core_pack_api::rows::memory::{RecordId, record_key};
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::{Batch, Draft, Expected, View};
use core_pack_api::{ActContext, Answer};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Pair {
    pub request: Id,
    pub revision: Id,
}

/// Coverage is about this manifest at this place, not whether its required parts are present.
pub fn covered(place: Place, filing: &Filing) -> bool {
    filing.verdict.result == ResultKind::Clean
        && filing
            .manifest
            .digest_at(place)
            .is_some_and(|digest| digest == filing.verdict.manifest)
}

/// Not permission: the joined body must call `core.expect_grants(&proposal.under)?`
/// before returning the answer, even when the list is empty.
#[derive(Clone, Debug, PartialEq, Eq)]
#[must_use]
pub struct Proposal {
    pub under: Vec<Id>,
    pub answer: Answer,
}

fn refuse(word: &'static str, why: &'static str) -> Refusal {
    Refusal::new(Name::new(word), why)
}

fn check_evidence(cx: &ActContext, detail: &Detail) -> Result<(), Refusal> {
    let names = cx
        .settings
        .get(&REQUIRED)
        .and_then(|value| required(cx.place, value))
        .ok_or_else(|| {
            refuse(
                "release.policy",
                "Configure release.required for this place.",
            )
        })?;
    if names != detail.required {
        return Err(refuse(
            "release.stale",
            "Requirements have changed; refile under the current policy.",
        ));
    }

    let filing = &detail.filing;
    let parts: BTreeSet<_> = filing
        .manifest
        .parts
        .iter()
        .map(|part| &part.name)
        .collect();
    if names.iter().any(|name| !parts.contains(name)) {
        return Err(refuse(
            "release.parts",
            "The filing is incomplete; refile with all required parts.",
        ));
    }
    if !filing.well_formed_at(cx.place) {
        return Err(refuse(
            "release.invalid",
            "The evidence is malformed; correct it and refile.",
        ));
    }
    if !covered(cx.place, filing) {
        return Err(refuse(
            "release.verdict",
            "No clean verdict covers this filing; review the checks and refile.",
        ));
    }
    Ok(())
}

/// Propose readiness only for the revision visible at this entry. The Gate must
/// still find the same fence and both pieces of evidence when it commits.
pub fn prepare(cx: &ActContext, view: &dyn View, pair: Pair) -> Result<Proposal, Refusal> {
    let mut candidate = current(view, cx.place, pair.request).ok_or_else(|| {
        refuse(
            "release.missing",
            "No current filing is visible; review the request and place.",
        )
    })?;
    if candidate.head.ready_by.is_some() {
        return Err(refuse(
            "release.closed",
            "This request is already ready; use a new request.",
        ));
    }
    if candidate.head.revision != pair.revision {
        return Err(refuse(
            "release.stale",
            "The filing has changed; review the current revision.",
        ));
    }
    let manifest = &candidate.detail.filing.manifest;
    if cx.actor != Holder::person(manifest.publisher) || cx.for_whom != cx.actor {
        return Err(refuse(
            "release.publisher",
            "Review the publisher: the named person must act for themselves.",
        ));
    }
    check_evidence(cx, &candidate.detail)?;

    candidate.head.ready_by = Some(cx.actor.id);
    let key = head_key(cx.place, pair.request);
    let draft = Draft::in_form(key.clone(), HEAD, cx.place, &candidate.head)
        .expect("a revision and an optional person id encode");
    let batch = Batch::new()
        .expect(key, Expected::Version(candidate.head_row.version()))
        .expect(
            record_key(RecordId(pair.revision)),
            Expected::Version(candidate.record_row.version()),
        )
        .expect(
            detail_key(pair.revision),
            Expected::Version(candidate.detail_row.version()),
        )
        .put(draft);
    let answer = Answer {
        output: postcard::to_allocvec(&pair).expect("a pair of ids encodes"),
        batch,
        ends_in: Some(Name::new("release.ready")),
        ..Answer::default()
    };
    Ok(Proposal {
        under: candidate.detail.filing.manifest.under,
        answer,
    })
}
