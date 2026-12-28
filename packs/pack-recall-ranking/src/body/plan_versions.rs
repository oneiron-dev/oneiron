//! The saved plans: `recall.plan.save` and `recall.plan.get`, and the version an ask runs by where somebody names one.
//!
//! One record of the kind `recall.plan` is one version: its text is the plan as JSON. Its id is made from the plan's id
//! and that text, so a version's id names one record and no other, on every machine, and a record that no longer reads as
//! it was saved is no version. Beside the records stand rows of the pack's own, which hold ids and numbers and no word of
//! a plan: one at each version's id, which goes with its record, and one at the plan's id, which says the newest. Saves
//! made apart on two machines all stand; of the plan's row the one written later stands on both.

use super::ask::asked_effort;
use super::plan_of::check_plan;
use super::refused;
use crate::declaration::plan_kind;
use crate::effort_plan::Effort;
use crate::forms::{Kept, PlanGetArgs, PlanSaveArgs, PlanSaved, PlanSeen, Plans, VersionNamed};
use crate::plan::{Plan, of_effort, price, shipped};
use crate::reply_presentation::AskedEffort;
use crate::{PLAN_PURPOSE, PLAN_VERSION_PURPOSE, kinds, words};
use core_pack_api::base::fingerprint::file_hash;
use core_pack_api::base::register::Refusal;
use core_pack_api::base::{Id, hex};
use core_pack_api::rows::memory::{
    NewRecord, RecordBody, RecordId, Source, WriteContext, Writer, WriterClass, record_key,
};
use core_pack_api::rows::scope::level;
use core_pack_api::rows::store::{Batch, Draft, Expected, KindDecl, Row, RowKey, View};
use core_pack_api::{ActContext, Answer, CoreCalls};
use forms_experiment_loop::VersionHash;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// A row of the index: at a plan's id its newest version, at a version's id that version.
#[derive(PartialEq, Serialize, Deserialize)]
struct Indexed {
    plan: Id,
    version: Id,
    /// What people call the version by.
    number: u32,
    /// The highest number a version of the plan had when the row was written.
    last: u32,
}

/// One version of a saved plan, as the act is given it.
pub(super) struct Found {
    pub(super) plan: Plan,
    /// The plan as its record holds it.
    pub(super) text: String,
    pub(super) kept: Kept,
}

/// The version an id names: a plan's id its newest, a version's exactly that one. One row of the index is read and one
/// record, the record through the act's own view. Never saved, erased and not shown are one answer.
pub(super) fn find(view: &dyn View, core: &dyn CoreCalls, id: Id) -> Result<Found, Refusal> {
    let read = || {
        let (indexed, _) = indexed(view, id)?;
        let row = record_key(RecordId(indexed.version));
        let record = core.memory().read_row(view, &row)?;
        let text = record.read::<RecordBody>()?.text;
        let version = named(indexed, file_hash(text.as_bytes()));
        let as_saved = version_of(version.plan, &text) == version.version;
        let (by, at) = (record.stamp.who, record.stamp.when);
        as_saved.then_some((text, Kept { version, by, at }))
    };
    let (text, kept) = read().ok_or_else(|| no_such_plan(&id.to_hex()))?;
    let plan = serde_json::from_str(&text).map_err(|_| {
        let why = format!("{} is a plan this build does not read", id.to_hex());
        refused(words::PLAN_UNFIT, why)
    })?;
    Ok(Found { plan, text, kept })
}

/// Entries with this prefix name shipped plans, never ids in the saved-plan index.
pub(super) const SHIPPED_PREFIX: &str = "shipped:";

/// A saved entry: `<plan id>` names the newest version, `<plan id>/<version id>` that one.
pub(super) fn of_entry(
    view: &dyn View,
    core: &dyn CoreCalls,
    entry: &str,
) -> Result<Found, Refusal> {
    let id = |text: &str| Id::from_stored(&hex::decode_vec(text)?);
    let ids = match entry.split_once('/') {
        Some((plan, version)) => id(plan).zip(id(version).map(Some)),
        None => id(entry).map(|plan| (plan, None)),
    };
    let (plan, version) = ids.ok_or_else(|| no_such_plan(entry))?;
    of_plan(view, core, plan, version)
}

/// A plan's newest version, or the version named where it is one of that plan.
fn of_plan(
    view: &dyn View,
    core: &dyn CoreCalls,
    plan: Id,
    version: Option<Id>,
) -> Result<Found, Refusal> {
    let found = find(view, core, version.unwrap_or(plan))?;
    let of = &found.kept.version;
    match version {
        Some(version) if (of.plan, of.version) != (plan, version) => {
            Err(no_such_plan(&version.to_hex()))
        }
        _ => Ok(found),
    }
}

/// The version of a plan whose text has this hash.
pub(super) fn of_hash(
    view: &dyn View,
    core: &dyn CoreCalls,
    plan: Id,
    hash: &VersionHash,
) -> Result<Found, Refusal> {
    let rows = view.scan(&kinds::TABLE_PLAN_INDEX, &[]).into_iter();
    let mut versions = rows.filter_map(|(key, row)| {
        let at: Indexed = row.read_in_form().ok()?;
        let of_plan = at.plan == plan && key == at.version.to_stored();
        of_plan.then(|| find(view, core, at.version).ok()).flatten()
    });
    let found = versions.find(|found| found.kept.version.hash == *hash);
    found.ok_or_else(|| no_such_plan(&hex::encode(hash)))
}

/// `recall.plan.save`. A version is written once: a plan saved again as a version of it already stands moves only which
/// one is the newest.
pub(super) fn save(
    cx: &ActContext,
    view: &dyn View,
    core: &dyn CoreCalls,
    args: PlanSaveArgs,
) -> Result<Answer, Refusal> {
    check_plan(&args.plan)?;
    let text = text_of(&args.plan)?;
    // Another version is saved where its plan is kept: the power to save at one place reaches no plan of another.
    let here = |id: Id| {
        let newest = indexed(view, id).filter(|(at, row)| at.plan == id && row.place == cx.place);
        newest.ok_or_else(|| no_such_plan(&id.to_hex()))
    };
    let before = args.id.map(here).transpose()?;
    let of_this_act = || Id::of(PLAN_PURPOSE, &[&cx.act.to_stored()]);
    let plan = args.id.unwrap_or_else(of_this_act);
    let version = version_of(plan, &text);
    let hash = file_hash(text.as_bytes());
    let last = before.as_ref().map_or(0, |(newest, _)| newest.last);
    // Whether the version stands is read off the index: who saves a plan may hold no power to read its record.
    let (number, batch) = match indexed(view, version) {
        Some((stands, _)) => (stands.number, Batch::new()),
        None => {
            let number = last.saturating_add(1);
            let own = Indexed {
                plan,
                version,
                number,
                last: number,
            };
            let origin = origin_of(plan, &text).to_vec();
            let (_, record) = put_own(cx, view, core, &plan_kind(), text, Vec::new(), origin)?;
            let row = put_indexed(cx, version, Expected::Absent, &own)?;
            (number, record.and(row))
        }
    };
    let newest = Indexed {
        plan,
        version,
        number,
        last: last.max(number),
    };
    let batch = match before {
        Some((before, _)) if before == newest => batch,
        before => {
            let stands = |(_, row): (Indexed, Row)| Expected::Version(row.version());
            let is = before.map_or(Expected::Absent, stands);
            batch.and(put_indexed(cx, plan, is, &newest)?)
        }
    };
    let saved = named(newest, hash);
    let price = price(&args.plan);
    answer(&PlanSaved { saved, price }, batch)
}

/// `recall.plan.get`.
pub(super) fn get(
    cx: &ActContext,
    view: &dyn View,
    core: &dyn CoreCalls,
    args: &PlanGetArgs,
) -> Result<Answer, Refusal> {
    let seen = |found: Found| PlanSeen {
        price: price(&found.plan),
        plan: found.plan,
        kept: Some(found.kept),
    };
    let plans = match args {
        PlanGetArgs::Here => {
            let rows = view.scan(&kinds::TABLE_PLAN_INDEX, &[]).into_iter();
            let here = rows.filter(|(_, row)| row.place == cx.place);
            let plans = here.filter_map(|(key, row)| {
                let Indexed { plan, .. } = row.read_in_form().ok()?;
                (key == plan.to_stored()).then_some(plan)
            });
            let found = plans.filter_map(|plan| find(view, core, plan).ok());
            found.map(seen).collect()
        }
        PlanGetArgs::Saved { plan, version } => vec![seen(of_plan(view, core, *plan, *version)?)],
        PlanGetArgs::Effort(word) => {
            let plan = match shipped(word) {
                Some(plan) => plan,
                None => of_effort(match asked_effort(word)? {
                    AskedEffort::Level(effort) => effort,
                    AskedEffort::Call => Effort::Light,
                }),
            };
            vec![PlanSeen {
                plan: plan.clone(),
                price: price(plan),
                kept: None,
            }]
        }
    };
    answer(&Plans { plans }, Batch::new())
}

pub(super) fn answer<T: Serialize>(output: &T, batch: Batch) -> Result<Answer, Refusal> {
    let output = postcard::to_allocvec(output).map_err(|e| {
        let why = format!("the answer does not encode: {e}");
        refused(words::INPUT_REFUSED, why)
    })?;
    Ok(Answer {
        output,
        batch,
        ..Answer::default()
    })
}

pub(super) fn no_such_plan(named: &str) -> Refusal {
    let why = format!(
        "{named:?} names no saved plan that is given here: never saved, erased, not shown or kept elsewhere"
    );
    refused(words::NO_SUCH_PLAN, why)
}

fn named(indexed: Indexed, hash: VersionHash) -> VersionNamed {
    VersionNamed {
        plan: indexed.plan,
        version: indexed.version,
        number: indexed.number,
        row: record_key(RecordId(indexed.version)),
        hash,
    }
}

/// The plan as its record holds it. A number JSON has no text for would come back as another plan.
fn text_of(plan: &Plan) -> Result<String, Refusal> {
    let comes_back =
        |text: &String| serde_json::from_str::<Plan>(text).is_ok_and(|read| read == *plan);
    let text = serde_json::to_string(plan).ok().filter(comes_back);
    text.ok_or_else(|| {
        let why = "the plan holds a number that JSON has no text for";
        refused(words::PLAN_UNFIT, why)
    })
}

/// What the record of a version is made from: its plan's id and its text, under a purpose of its own.
fn origin_of(plan: Id, text: &str) -> [u8; 33] {
    Id::of(PLAN_VERSION_PURPOSE, &[&plan.to_stored(), text.as_bytes()]).to_stored()
}

/// The id of the version of `plan` that reads `text`: the id Memory gives the record made from it.
fn version_of(plan: Id, text: &str) -> Id {
    RecordId::of(&[kinds::PLAN.as_str().as_bytes(), &origin_of(plan, text)]).0
}

/// Puts one record of a kind of this pack's own, at the place of the act.
pub(super) fn put_own(
    cx: &ActContext,
    view: &dyn View,
    core: &dyn CoreCalls,
    kind: &KindDecl,
    text: String,
    written_from: Vec<RowKey>,
    origin: Vec<u8>,
) -> Result<(RowKey, Batch), Refusal> {
    let memory = core.memory();
    let outside = Writer {
        id: cx.actor.id,
        class: WriterClass::Outside,
    };
    let by = WriteContext {
        writer: memory.writer().unwrap_or(outside),
        at: cx.at,
    };
    let new = NewRecord {
        place: cx.place,
        origin,
        text,
        fields: BTreeMap::new(),
        source: match by.writer.class {
            WriterClass::Human => Source::UserStated,
            WriterClass::Agent => Source::Generated,
            _ => Source::Imported,
        },
        level: level::PRIVATE,
        written_from,
        occurred: None,
    };
    let (id, batch) = memory.put_record(view, kind, &by, new)?;
    Ok((record_key(id), batch))
}

fn index_key(id: Id) -> RowKey {
    RowKey::by_id(kinds::TABLE_PLAN_INDEX, id)
}

/// The row of the index at `id`, read, and as it stands.
fn indexed(view: &dyn View, id: Id) -> Option<(Indexed, Row)> {
    let row = view.get(&index_key(id))?;
    Some((row.read_in_form().ok()?, row))
}

/// A row of the index at `id`, over what `is` says stands there.
fn put_indexed(cx: &ActContext, id: Id, is: Expected, indexed: &Indexed) -> Result<Batch, Refusal> {
    let key = index_key(id);
    let row = Draft::in_form(key.clone(), kinds::PLAN_INDEX, cx.place, indexed).map_err(|e| {
        let why = format!("the plan's row does not encode: {e:?}");
        refused(words::INPUT_REFUSED, why)
    })?;
    Ok(Batch::new().expect(key, is).put(row))
}
