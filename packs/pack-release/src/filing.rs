use crate::admission::Pair;
use crate::requirements::{REQUIRED, required};
use crate::rows::{DETAIL, Detail, HEAD, Head, RECORD, detail_key, head_key};
use core_pack_api::base::fingerprint::file_hash;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::base::{Id, Purpose, hex};
use core_pack_api::rows::memory::{
    KIND_ARCHIVE_MARK, KIND_LINEAGE, NewRecord, RecordId, Source, TABLE_RECORD, WriteContext,
    Writer, WriterClass, record_key,
};
use core_pack_api::rows::scope::{Place, level};
use core_pack_api::rows::store::{Draft, Expectation, Expected, KindDecl, ReaderRule, Shape, View};
use core_pack_api::{ActContext, Answer, CoreCalls};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Part {
    pub name: String,
    pub digest: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Manifest {
    pub request: Id,
    pub asker: Id,
    pub source: String,
    pub publisher: Id,
    /// The exact grant chain, including its order. Empty means no grants.
    pub under: Vec<Id>,
    pub target: String,
    pub audience: String,
    pub payload: String,
    pub parts: Vec<Part>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ResultKind {
    Clean,
    Hit,
    Unknown,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Verdict {
    pub manifest: String,
    pub result: ResultKind,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Filing {
    pub manifest: Manifest,
    pub verdict: Verdict,
}

const RECORD_ORIGIN: Purpose = Purpose::new("release.record_origin");
const RECORD_LABEL: &str = "release filing";

pub(crate) fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && name
            .bytes()
            .all(|b| matches!(b, b'a'..=b'z' | b'0'..=b'9' | b'_' | b'-'))
}

impl Manifest {
    /// Only the parts are unordered. Hash a sorted copy, not the verdict or the filing order.
    pub fn digest_at(&self, place: Place) -> Option<String> {
        for digest in [&self.source, &self.target, &self.audience, &self.payload] {
            hex::decode::<32>(digest)?;
        }
        for part in &self.parts {
            hex::decode::<32>(&part.digest)?;
            if !valid_name(&part.name) {
                return None;
            }
        }

        let mut canonical = self.clone();
        canonical.parts.sort_unstable_by(|a, b| a.name.cmp(&b.name));
        if canonical.parts.windows(2).any(|w| w[0].name == w[1].name) {
            return None;
        }
        let bytes = postcard::to_allocvec(&("release.manifest", place, canonical)).ok()?;
        Some(hex::encode(&file_hash(&bytes)))
    }
}

impl Filing {
    /// A verdict about another manifest is still evidence, but does not cover this filing.
    pub fn well_formed_at(&self, place: Place) -> bool {
        self.manifest.digest_at(place).is_some()
            && hex::decode::<32>(&self.verdict.manifest).is_some()
    }
}

fn refuse(word: &'static str, why: &'static str) -> Refusal {
    Refusal::new(Name::new(word), why)
}

fn record_kind() -> KindDecl {
    let mut record = KindDecl::new(RECORD, TABLE_RECORD, Shape::Record);
    record.erased_with = vec![DETAIL, KIND_LINEAGE, KIND_ARCHIVE_MARK];
    record
}

fn detail_kind() -> KindDecl {
    KindDecl::new(DETAIL, DETAIL, Shape::Table).read_by(ReaderRule::ReadersOfSources)
}

fn head_kind() -> KindDecl {
    KindDecl::new(HEAD, HEAD, Shape::Table).both_stand()
}

/// The three release kinds in declaration order: record, detail, and head.
pub fn kinds() -> Vec<KindDecl> {
    vec![record_kind(), detail_kind(), head_kind()]
}

fn write_context(cx: &ActContext, core: &dyn CoreCalls) -> (WriteContext, Source) {
    let writer = core.memory().writer().unwrap_or(Writer {
        id: cx.actor.id,
        class: WriterClass::Outside,
    });
    let source = match writer.class {
        WriterClass::Human => Source::UserStated,
        WriterClass::Agent => Source::Generated,
        _ => Source::ToolOutput,
    };
    (WriteContext { writer, at: cx.at }, source)
}

fn head_expectation(view: &dyn View, place: Place, request: Id) -> Result<Expected, Refusal> {
    let Some(row) = view.get(&head_key(place, request)) else {
        return Ok(Expected::Absent);
    };
    if row.kind != HEAD || row.place != place {
        return Err(refuse(
            "release.invalid",
            "The stored filing head is invalid; review it or use a new request.",
        ));
    }
    let head = row.read_in_form::<Head>().map_err(|_| {
        refuse(
            "release.invalid",
            "The stored filing head is unreadable; review it or use a new request.",
        )
    })?;
    if head.ready_by.is_some() {
        return Err(refuse(
            "release.closed",
            "This request is already ready; use a new request.",
        ));
    }
    Ok(Expected::Version(row.version()))
}

/// Propose one immutable filing revision and update the request fence in a single batch.
pub fn file(
    cx: &ActContext,
    view: &dyn View,
    core: &dyn CoreCalls,
    mut filing: Filing,
) -> Result<Answer, Refusal> {
    if !filing.well_formed_at(cx.place) {
        return Err(refuse(
            "release.invalid",
            "The filing evidence is malformed; correct it and refile.",
        ));
    }
    let required = cx
        .settings
        .get(&REQUIRED)
        .and_then(|value| required(cx.place, value))
        .ok_or_else(|| {
            refuse(
                "release.policy",
                "Configure release.required for this place.",
            )
        })?;
    let request = filing.manifest.request;
    let head_expected = head_expectation(view, cx.place, request)?;
    filing.manifest.parts.sort_by(|a, b| a.name.cmp(&b.name));

    let (write_cx, source) = write_context(cx, core);
    let origin = Id::of(RECORD_ORIGIN, &[&cx.act.to_stored()])
        .to_stored()
        .to_vec();
    let new_record = NewRecord {
        place: cx.place,
        text: RECORD_LABEL.into(),
        fields: BTreeMap::new(),
        source,
        level: level::PRIVATE,
        written_from: Vec::new(),
        origin,
        occurred: None,
    };
    let (RecordId(revision), record_batch) =
        core.memory()
            .put_record(view, &record_kind(), &write_cx, new_record)?;

    let detail_at = detail_key(revision);
    let detail = Detail { filing, required };
    let detail_draft = Draft::in_form(detail_at.clone(), DETAIL, cx.place, &detail)
        .expect("a filing and required names encode");
    let detail_batch = core.memory().put_table_row_in_batch(
        view,
        &detail_kind(),
        &write_cx,
        detail_draft,
        &[record_key(RecordId(revision))],
        &record_batch,
    )?;

    let mut batch = record_batch.and(detail_batch);
    let detail_absent = Expectation {
        key: detail_at,
        is: Expected::Absent,
    };
    if !batch.expects.contains(&detail_absent) {
        batch.expects.push(detail_absent);
    }

    let head_at = head_key(cx.place, request);
    let head = Head {
        revision,
        ready_by: None,
    };
    let head_draft = Draft::in_form(head_at.clone(), HEAD, cx.place, &head)
        .expect("a revision and optional person id encode");
    let batch = batch.expect(head_at, head_expected).put(head_draft);
    let pair = Pair { request, revision };
    Ok(Answer {
        output: postcard::to_allocvec(&pair).expect("a pair of ids encodes"),
        batch,
        ..Answer::default()
    })
}
