//! A report with words on its way to a maker: `feedback.route`, `feedback.preview`, `feedback.bundle.read` and
//! `feedback.bundle.drop`. A bundle is a record of Memory's written once from its issue: the exact bytes a send
//! carries. The state of its send is a row of the pack's own under the record's key.

use super::maker::binding_of;
use super::neighbours::{IssueSeen, IssueState, issue_shown, route_of_subject};
use super::{
    FeedbackBody, bundle_record_key, delivery_key, done, encode, id_of_text, id_text, write_context,
};
use crate::bundle_codec::{
    BundleEncoding, BundleRefused, FeedbackBundle, FeedbackCategory, FeedbackPlatform,
    FeedbackProposal, bundle_digest, encode_bundle,
};
use crate::declaration::VERSION;
use crate::forms::{
    BundleRef, BundleSeen, DeliveryMoved, DeliveryState, FilterState, IssueRef, PreviewArgs,
    Previewed, RouteSeen, Routed, SentWhat,
};
use crate::report_route::{ReportDisclosure, ReportRoute, report_disclosure};
use crate::{kinds, purposes, words};
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::memory::{
    NewRecord, RecordBody, RecordId, Source, TABLE_ENTITY, WriterClass,
};
use core_pack_api::rows::scope::{Moment, level};
use core_pack_api::rows::store::{Batch, Draft, Expected, Row, RowKey, View};
use core_pack_api::{ActContext, Answer, CoreCalls};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// The state of one record's send: ids, a digest, a state and moments. No word of content, no address.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct DeliveryRow {
    pub record: Id,
    pub what: SentWhat,
    pub maker: Id,
    /// The digest of the exact bytes: what a send's caller names and the outcome is settled for.
    pub digest: String,
    pub state: DeliveryState,
    /// How many sends were journalled for it.
    pub sends: u32,
    /// The act and the request number of the send whose outcome is not told yet.
    pub sent_under: Option<(Id, u32)>,
    /// Whether the journalled send went to the code host: the proof of its taking is read by that wire's rule,
    /// whatever the maker is bound to when the outcome is told.
    pub to_the_code_host: bool,
    /// The word a failed send ended in.
    pub failed_with: Option<Name>,
    /// Who kept it: the one who may drop it, beside an Owner.
    pub kept_by: Id,
    /// Whose words it carries (the issue's reporter); none for a row with no words.
    pub words_of: Option<Id>,
    pub at: Moment,
}

/// The field of a bundle's record that holds the mark of the report's words it was made from.
pub(super) const ISSUE_WORDS: &str = "issue_words";

/// The mark of a report's words as they stand: its note and its proposed fix. A bundle keeps the mark of the
/// words it was made from (the filter may have changed the bytes, so the bytes do not say); a send reads the
/// report again and compares.
pub(super) fn words_mark(issue: &IssueSeen) -> String {
    let (problem, fix) = issue
        .fix
        .as_ref()
        .map_or(("", ""), |fix| (fix.problem.as_str(), fix.fix.as_str()));
    Id::of(
        purposes::ISSUE_WORDS,
        &[issue.note.as_bytes(), problem.as_bytes(), fix.as_bytes()],
    )
    .to_hex()
}

pub(super) fn bundle_refused(why: BundleRefused) -> Refusal {
    Refusal::new(
        words::BUNDLE_REFUSED,
        format!("the bundle is refused by its own rules: {why:?}"),
    )
}

fn no_such_bundle() -> Refusal {
    Refusal::new(
        words::NO_SUCH_BUNDLE,
        "no bundle with that id is shown here",
    )
}

/// The delivery row of a record inside the call's place; a row out of reach is answered as one that is not there.
pub(super) fn delivery_of(
    cx: &ActContext,
    view: &dyn View,
    record: Id,
) -> Result<(Row, DeliveryRow), Refusal> {
    let row = view
        .get(&delivery_key(&bundle_record_key(record)))
        .filter(|row| row.kind == kinds::DELIVERY && row.place.is_inside(&cx.place));
    row.and_then(|row| {
        row.read_in_form::<DeliveryRow>()
            .ok()
            .map(|read| (row, read))
    })
    .ok_or_else(no_such_bundle)
}

/// The record of a bundle as the act's view gives it, with its exact bytes.
pub(super) fn bundle_of(
    view: &dyn View,
    core: &dyn CoreCalls,
    bundle: Id,
) -> Result<(Row, RecordBody, Vec<u8>), Refusal> {
    let row = core
        .memory()
        .read_row(view, &bundle_record_key(bundle))
        .filter(|row| row.kind == kinds::BUNDLE)
        .ok_or_else(no_such_bundle)?;
    let record: RecordBody = row.read().ok_or_else(no_such_bundle)?;
    let bytes = STANDARD
        .decode(&record.text)
        .map_err(|_| no_such_bundle())?;
    Ok((row, record, bytes))
}

pub(super) fn put_delivery(
    key: RowKey,
    row: &DeliveryRow,
    place: core_pack_api::rows::scope::Place,
    expected: Expected,
) -> Result<Batch, Refusal> {
    let draft = Draft::in_form(key.clone(), kinds::DELIVERY, place, row).map_err(|_| {
        Refusal::new(
            words::WRONG_STATE,
            "the state of the send does not write in its stored form",
        )
    })?;
    Ok(Batch::new().expect(key, expected).put(draft))
}

/// The issue, when it stands open. A report its reporter withdrew, or one closed as no fault, is not previewed
/// and not sent (the old route gave no payload for a rejected report or one whose disclosure was taken back).
pub(super) fn open_issue(core: &dyn CoreCalls, issue: Id) -> Result<IssueSeen, Refusal> {
    let seen = issue_shown(core, issue)?;
    if seen.state != IssueState::Open {
        return Err(Refusal::new(
            words::WRONG_STATE,
            "this report was withdrawn or closed as no fault: nothing of it is previewed or sent",
        ));
    }
    Ok(seen)
}

/// `feedback.route`: where a report about this issue goes.
pub(super) fn route(
    view: &dyn View,
    core: &dyn CoreCalls,
    args: IssueRef,
) -> Result<Answer, Refusal> {
    let issue = issue_shown(core, args.issue)?;
    let route = route_of_subject(core, &issue.subject, |maker| {
        binding_of(view, core, maker).is_some()
    });
    Ok(Answer {
        output: encode(&Routed {
            issue: args.issue,
            route,
        }),
        ..Answer::default()
    })
}

/// `feedback.preview`: the exact bytes of a report for its maker, kept as a bundle written from the issue.
// CHOICE[maker-4]: a preview has no life span; the old 3,600 seconds and its 60 seconds of clock skew are not carried.
pub(super) fn preview(
    body: &FeedbackBody,
    cx: &ActContext,
    view: &dyn View,
    core: &dyn CoreCalls,
    args: PreviewArgs,
) -> Result<Answer, Refusal> {
    let issue = open_issue(core, args.issue)?;
    let seen = route_of_subject(core, &issue.subject, |_| false);
    let route = match &seen {
        RouteSeen::Local => ReportRoute::OwnerInbox,
        RouteSeen::Maker { maker, .. } => ReportRoute::Maker {
            maker_ref: id_text(*maker),
        },
    };
    // A report with words for a maker waits for a yes to its bytes; one about the owner's own thing stays local.
    // (A report with no words is a signature, rung 3, which this build does not assemble.)
    let (RouteSeen::Maker { maker, hub, .. }, ReportDisclosure::NeedsApproval) =
        (seen, report_disclosure(&route, true))
    else {
        return Err(Refusal::new(
            words::LOCAL_REPORT,
            "the issue's subject came from no one maker: its report stays in the vault",
        ));
    };
    let made_from = words_mark(&issue);
    let category: FeedbackCategory =
        serde_json::from_value(serde_json::Value::String(args.category))
            .map_err(|_| bundle_refused(BundleRefused::InvalidField("category")))?;
    let bundle = FeedbackBundle {
        category,
        engine_version: format!("{}.{}.{}", VERSION.major, VERSION.minor, VERSION.patch),
        platform: FeedbackPlatform::of_this_build(),
        config: None,
        healer_diagnosis: None,
        user_note: Some(issue.note),
        proposal: issue.fix.map(|fix| FeedbackProposal {
            problem: fix.problem,
            fix: fix.fix,
        }),
    };
    // The filter reads every free text through the tag slot. Where it cannot run, the preview says so and keeps
    // the bytes as written: nothing leaves without a yes to exactly those bytes.
    let (bundle, filter) = match super::filter::filtered(cx, core, &bundle) {
        Ok(Some(filtered)) => (filtered, FilterState::Filtered),
        Ok(None) => (bundle, FilterState::NotFiltered),
        Err(held) => return Ok(Answer::waiting_on(held)),
    };
    let bytes = encode_bundle(&bundle, &|_| false).map_err(bundle_refused)?;
    let encoding = bundle.encoding();
    let digest = bundle_digest(encoding, &bytes);
    let fields = BTreeMap::from([
        ("issue".to_string(), id_text(args.issue)),
        ("maker".to_string(), id_text(maker)),
        ("hub".to_string(), id_text(hub)),
        ("encoding".to_string(), encoding.as_str().to_string()),
        ("digest".to_string(), digest.clone()),
        (
            "filter".to_string(),
            if filter == FilterState::Filtered {
                "filtered"
            } else {
                "not_filtered"
            }
            .to_string(),
        ),
        (ISSUE_WORDS.to_string(), made_from),
    ]);
    let origin = Id::of(
        purposes::BUNDLE,
        &[
            &args.issue.to_stored(),
            &maker.to_stored(),
            &cx.act.to_stored(),
        ],
    )
    .to_stored()
    .to_vec();
    // Written from the issue: the issue's erase takes the bundle, and the bundle is read by the issue's readers.
    let new = NewRecord {
        place: cx.place,
        text: STANDARD.encode(&bytes),
        fields,
        source: Source::Generated,
        level: level::PRIVATE,
        written_from: vec![RowKey::by_id(TABLE_ENTITY, args.issue)],
        origin,
        occurred: None,
    };
    let (RecordId(record), put) = core.memory().put_record(
        view,
        body.kind(&kinds::BUNDLE),
        &write_context(cx, core, WriterClass::Agent),
        new,
    )?;
    let row = DeliveryRow {
        record,
        what: SentWhat::Bundle,
        maker,
        digest: digest.clone(),
        state: DeliveryState::Previewed,
        sends: 0,
        sent_under: None,
        to_the_code_host: false,
        failed_with: None,
        kept_by: cx.actor.id,
        words_of: Some(issue.reporter),
        at: cx.at,
    };
    let batch = put.and(put_delivery(
        delivery_key(&bundle_record_key(record)),
        &row,
        cx.place,
        Expected::Absent,
    )?);
    done(
        &Previewed {
            bundle: record,
            maker,
            digest,
            bytes: bytes.len() as u64,
            filter,
        },
        batch,
    )
}

/// `feedback.bundle.read`: the bytes a send of this bundle carries, and where its send stands.
pub(super) fn read(
    cx: &ActContext,
    view: &dyn View,
    core: &dyn CoreCalls,
    args: BundleRef,
) -> Result<Answer, Refusal> {
    let (_, state) = delivery_of(cx, view, args.bundle)?;
    let (_, record, bytes) = bundle_of(view, core, args.bundle)?;
    let field = |name: &str| record.fields.get(name).cloned().unwrap_or_default();
    let issue = id_of_text(&field("issue")).ok_or_else(no_such_bundle)?;
    let encoding = BundleEncoding::from_token(&field("encoding")).map_err(bundle_refused)?;
    let filter = if field("filter") == "filtered" {
        FilterState::Filtered
    } else {
        FilterState::NotFiltered
    };
    let seen = BundleSeen {
        bundle: args.bundle,
        issue,
        maker: state.maker,
        encoding: encoding.as_str().to_string(),
        digest: state.digest,
        bytes,
        filter,
        state: state.state,
    };
    Ok(Answer {
        output: encode(&seen),
        ..Answer::default()
    })
}

/// `feedback.bundle.drop`: takes back a bundle that was not sent: its record and the state of its send are
/// deleted, so nothing of the preview stays. The one who kept it, or Owner access.

pub(super) fn delivery_of_with_key(
    cx: &ActContext,
    view: &dyn View,
    bundle: Id,
) -> Result<((RowKey, Id), DeliveryRow), Refusal> {
    let key = delivery_key(&bundle_record_key(bundle));
    let (row, stated) = delivery_of(cx, view, bundle)?;
    Ok(((key, row.version()), stated))
}

pub(super) fn drop_bundle(
    cx: &ActContext,
    view: &dyn View,
    core: &dyn CoreCalls,
    args: BundleRef,
) -> Result<Answer, Refusal> {
    let (_, row) = delivery_of(cx, view, args.bundle)?;
    if row.kept_by != cx.actor.id && !core.grant_basis().is_granted() {
        return Err(no_such_bundle());
    }
    if row.state != DeliveryState::Previewed {
        return Err(Refusal::new(
            words::WRONG_STATE,
            "only a bundle that was kept and not sent is dropped",
        ));
    }
    // The record's delete takes the state row under its key (the kind's `erased_with`).
    let batch = core.memory().delete_own_kind(
        view,
        &write_context(cx, core, WriterClass::Agent),
        &bundle_record_key(args.bundle),
    )?;
    done(
        &DeliveryMoved {
            bundle: args.bundle,
            state: DeliveryState::Dropped,
            sends: row.sends,
        },
        batch,
    )
}
