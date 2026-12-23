//! `recall.step`: one step of an agent's own loop. The handle is the caller's own data (the question it asked and
//! how many rows it was served); it gives no power: every step reads again through the act's view, so a row the
//! reader lost since is not served, and a forged handle reaches nothing a fresh ask would not.

use super::ask::{Skip, ask_with_rows_past_budget, cut_of_the_gate, status_gate, times_of};
use super::ask::{empty_of, passes_status_gate, places_asked, words_of};
use super::plan_of::{ChosenBy, OfSetting, plan_handed_in};
use super::plan_versions::find;
use super::run_plan::ROWS_AT_FIRST;
use super::{Keys, refused};
use crate::document_ladder::{LadderRef, parse_ladder_ref};
use crate::empty_reply::empty_reason;
use crate::forms::{AskArgs, CutWhy, Mark, Read, Reply, Served, Step, StepArgs, Why};
use crate::forms::{ReadMade, TimeWindow, ends_in_a_tail, read_tail};
use crate::plan::{Plan, PlanAsked};
use crate::words;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::base::{Id, hex};
use core_pack_api::rows::memory::{TABLE_CLAIM, TABLE_ENTITY, TABLE_RECORD};
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::{Row, RowKey, View};
use std::collections::{BTreeMap, BTreeSet};
use core_pack_api::{ActContext, CoreCalls};
use serde::Deserialize;

/// Ceiling of the code on a handle's bytes (rule 5).
pub const HANDLE_BYTES_AT_MOST: usize = 1 << 21;

/// What a handle holds: the ask and the rows passed over for good: each row served so far, and each row longer than
/// the reader's whole budget on its own. A row the budget cut only because the rows ranked above it filled the budget
/// is not passed over: the next step offers it again, in its rank order.
#[derive(Deserialize)]
struct Handle {
    #[serde(with = "AskWithoutItsTail")]
    ask: AskArgs,
    passed_over: BTreeSet<RowKey>,
    /// The tail of the ask, the handle's own tail here: the handle of an ask that says nothing in it is what it was
    /// before an ask had one.
    #[serde(default, deserialize_with = "read_tail")]
    spread_stretches: Option<u32>,
    /// A saved plan is held as the version the search ran by, so the steps after it stay on that one.
    #[serde(default, deserialize_with = "read_tail")]
    plan: Option<PlanAsked>,
    /// Where the caller named no plan: what `recall.effort.plans` chose for the search, held for the steps after it.
    /// `None`: the effort's own plan made it.
    #[serde(default, deserialize_with = "read_tail")]
    of_setting: Option<OfSetting>,
    /// The last field of the ask's tail, which came after `of_setting`.
    #[serde(default, deserialize_with = "read_tail")]
    inside: Vec<Place>,
}

ends_in_a_tail!(Handle { ask, passed_over } then spread_stretches, plan, of_setting, inside);

/// An ask where more bytes follow it: a tail is read only at the end of all.
#[derive(Deserialize)]
#[serde(remote = "AskArgs")]
struct AskWithoutItsTail {
    question: String,
    vector: Option<Vec<f32>>,
    vector_space: Option<Id>,
    kinds: Vec<Name>,
    seeds: Vec<RowKey>,
    window: Option<TimeWindow>,
    effort: Option<String>,
    rows: Option<u32>,
    reader: Option<String>,
    reader_tokens: Option<u64>,
    deadline_ms: Option<u64>,
    form: Option<String>,
    #[serde(skip)]
    spread_stretches: Option<u32>,
    #[serde(skip)]
    plan: Option<PlanAsked>,
    #[serde(skip)]
    inside: Vec<Place>,
}

impl Handle {
    /// The ask hands its tail to the handle: what is left of it is written as its twelve fields and no byte more.
    fn of(
        mut ask: AskArgs,
        passed_over: BTreeSet<RowKey>,
        of_setting: Option<OfSetting>,
    ) -> Handle {
        let (spread_stretches, plan) = (ask.spread_stretches.take(), ask.plan.take());
        let inside = std::mem::take(&mut ask.inside);
        Handle { ask, passed_over, spread_stretches, plan, of_setting, inside }
    }

    /// The ask, whole again, the rows passed over, and who chose its plan where its caller named none.
    fn opened(self) -> (AskArgs, BTreeSet<RowKey>, ChosenBy) {
        let Handle { ask, passed_over, spread_stretches, plan, of_setting, inside } = self;
        let ask = AskArgs { spread_stretches, plan, inside, ..ask };
        (ask, passed_over, ChosenBy::Search(of_setting))
    }
}

pub fn step(cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, args: &StepArgs) -> Result<Reply, Refusal> {
    let handle = || -> Result<Handle, Refusal> {
        let bytes = args.handle.as_deref().ok_or_else(|| refused(words::NO_SUCH_HANDLE, "this step needs the handle of the last step"))?;
        if bytes.len() > HANDLE_BYTES_AT_MOST {
            return Err(refused(words::NO_SUCH_HANDLE, format!("a handle passes the ceiling of {HANDLE_BYTES_AT_MOST} bytes")));
        }
        postcard::from_bytes(bytes).map_err(|_| refused(words::NO_SUCH_HANDLE, "the handle does not read: start again with a search"))
    };
    let (asked, skip, chosen_by) = match &args.step {
        Step::Stop => return Ok(Reply { mark: Mark::Stopped, ..Reply::default() }),
        Step::Search(asked) => (asked.clone(), BTreeSet::new(), ChosenBy::Setting),
        Step::Continue => handle()?.opened(),
        Step::Widen => return widen(cx, view, core, handle()?),
        Step::Drill { row } => return drill(cx, view, core, row, handle()?),
        Step::Expand { reference } => {
            if let Some(row) = row_of(reference) {
                // The reference names the row by itself; a handle, where one is given, goes on with the loop.
                let h = args.handle.is_some().then(handle).transpose()?;
                return open_whole(view, core, &row, h);
            }
            let h = handle()?;
            let mut reply = Reply { mark: Mark::Degraded, why: vec![Why::ReadNotMade { read: Read::Ladder, need: "NEW".into() }], ..Reply::default() };
            reply.handle = Some(encode(&h)?);
            return Ok(reply);
        }
    };
    search(cx, view, core, asked, skip, chosen_by)
}

/// The ask, and in its reply the handle the next step goes on from.
fn search(
    cx: &ActContext,
    view: &dyn View,
    core: &dyn CoreCalls,
    mut asked: AskArgs,
    skip: BTreeSet<RowKey>,
    chosen_by: ChosenBy,
) -> Result<Reply, Refusal> {
    let mut passed_over = skip.clone();
    let (mut reply, longer_than_budget) =
        ask_with_rows_past_budget(cx, view, core, &asked, Some(Skip(skip)), &chosen_by)?;
    // Passed over for good: a row served, and a row longer than the reader's whole budget (no step under it serves
    // that row, so no Continue offers it without end). A row the budget cut because the rows ranked above it filled
    // the budget fits it: the next step offers it again, and over the steps every such row is served once.
    passed_over.extend(reply.rows.iter().map(|row| row.key.clone()));
    passed_over.extend(longer_than_budget);
    // The steps after this one stay on the version it ran by, whatever its plan's newest is by then.
    if let (Some(PlanAsked::Saved { plan, .. }), Some(version)) =
        (&mut asked.plan, reply.plan_version)
    {
        *plan = version;
    }
    let of_setting = match chosen_by {
        ChosenBy::Search(held) => held,
        ChosenBy::Setting if asked.plan.is_none() => OfSetting::told_by(&reply),
        ChosenBy::Setting => None,
    };
    reply.handle = Some(encode(&Handle::of(asked, passed_over, of_setting))?);
    Ok(reply)
}

/// The same question, wider: twice the rows its ask was served under (its own, its plan's, or `recall.rows.default`).
/// Twice no cut stays no cut, so where no number cut the rows, and where twice the number brings no more of them than it
/// let through because the reader's budget cuts them, the budget is doubled.
fn widen(
    cx: &ActContext,
    view: &dyn View,
    core: &dyn CoreCalls,
    h: Handle,
) -> Result<Reply, Refusal> {
    let (ask, passed_over, chosen_by) = h.opened();
    let of_saved = |version: &Id| Some(find(view, core, *version).ok()?.plan.rows());
    // The rows its plan says, where that is not the effort's own.
    let of_plan = match (&ask.plan, &chosen_by) {
        (Some(PlanAsked::Saved { plan, .. }), _) => of_saved(plan),
        (Some(_), _) => plan_handed_in(&ask).map(Plan::rows),
        (None, ChosenBy::Search(Some(OfSetting::Ran(version)))) => of_saved(version),
        (None, _) => None,
    };
    let keys = Keys::read(&cx.settings);
    let said = ask.rows.or(of_plan.flatten());
    let mut rows = said.unwrap_or(keys.rows_default);
    if rows == 0 && ask.rows.is_none() && of_plan.is_some() {
        // A plan may cut its rows on the way, and a program of it wherever it ends: only a number the caller says wins.
        rows = passed_over.len().max(ROWS_AT_FIRST) as u32;
    }
    let search = |ask: AskArgs| search(cx, view, core, ask, BTreeSet::new(), chosen_by.clone());
    let budget = ask
        .reader_tokens
        .or(keys.reader_tokens(ask.reader.as_deref()));
    let mut wider = ask;
    if rows != 0 {
        wider.rows = Some(rows.saturating_mul(2));
        let reply = search(wider.clone())?;
        let cut_by_budget = reply.cut.iter().any(|cut| cut.why == CutWhy::ReaderBudget);
        let more = reply.rows.len() > rows as usize;
        // Past the deadline nothing more is read.
        if more || !cut_by_budget || reply.mark == Mark::Partial {
            return Ok(reply);
        }
    }
    wider.reader_tokens = budget.map(|tokens| tokens.saturating_mul(2));
    search(wider)
}

/// What names a row in a reply and opens it whole in a `Step::Expand`: its table and its key.
pub(super) fn reference_of(key: &RowKey) -> String {
    format!("{}/{}", key.table, hex::encode(&key.key))
}

/// The row a reference names ([`reference_of`]); `None`: it names no row of a table whose rows are served.
fn row_of(reference: &str) -> Option<RowKey> {
    let Ok(LadderRef::Row(row)) = parse_ladder_ref(reference) else { return None };
    let (table, key) = row.split_once('/')?;
    let mut served = [TABLE_RECORD, TABLE_ENTITY, TABLE_CLAIM].into_iter();
    Some(RowKey::new(served.find(|served| served.as_str() == table)?, hex::decode_vec(key)?))
}

/// One row with its whole words, as the reader is given them now, whatever its budget. A row that is erased, that never
/// was or that the reader is not shown is served as nothing, and the answer does not say which it is; a claim the status
/// gate keeps out goes to `cut`, as in a drill.
fn open_whole(view: &dyn View, core: &dyn CoreCalls, key: &RowKey, h: Option<Handle>) -> Result<Reply, Refusal> {
    let mut gated = BTreeMap::new();
    let row = core.memory().read_row(view, key);
    let row = row.filter(|row| passes_status_gate(key, row, &mut gated));
    let whole = |row: Row| Served {
        text: words_of(core, view, key, &row),
        ..unranked(view, core, key, &row)
    };
    let rows: Vec<Served> = row.map(whole).into_iter().collect();
    let cut = cut_of_the_gate(gated);
    let empty = empty_reason(!rows.is_empty(), None, cut.len());
    let empty = empty.map(|reason| empty_of(reason, None));
    let reads = vec![ReadMade { read: Read::Ladder, hits: rows.len() as u32 }];
    let handle = h.map(|h| encode(&h)).transpose()?;
    Ok(Reply { rows, cut, empty, reads, handle, ..Reply::default() })
}

/// A row read by its key and not ranked: no score, no part of one, and no words of it.
fn unranked(view: &dyn View, core: &dyn CoreCalls, key: &RowKey, row: &Row) -> Served {
    let of = core.memory().sources_of(view, key).unwrap_or_default();
    let (occurred, learned) = times_of(key, row);
    Served {
        key: key.clone(),
        version: row.version(),
        kind: row.kind.clone(),
        place: row.place,
        sources: of.shown,
        sources_not_shown: of.not_shown as u32,
        score: 0.0,
        parts: Vec::new(),
        text: String::new(),
        occurred,
        learned,
    }
}

/// The rows a row was written from, as the reader is shown them: each source the view gives, read through it. A
/// source claim the status gate keeps out is not served: it goes to `cut` with its reason, or, when its body does not
/// decode, is counted and named nowhere. A source outside the places the ask is held to ([`places_asked`]) is not served
/// and named nowhere either.
fn drill(cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, row: &RowKey, h: Handle) -> Result<Reply, Refusal> {
    let keys = Keys::read(&cx.settings);
    let inside = places_asked(&h.inside, cx, &keys);
    let memory = core.memory();
    let sources = memory.sources_of(view, row).unwrap_or_default();
    let mut gated = std::collections::BTreeMap::new();
    let rows: Vec<Served> = sources
        .shown
        .iter()
        .filter_map(|key| {
            let source = memory.read_row(view, key)?;
            if !source.place.is_inside_one_of(inside) {
                return None;
            }
            if let Some(gate) = status_gate(key, &source) {
                gated.insert(key.clone(), gate);
                return None;
            }
            Some(unranked(view, core, key, &source))
        })
        .collect();
    let reads = vec![crate::forms::ReadMade { read: Read::Sources, hits: rows.len() as u32 }];
    let cut = cut_of_the_gate(gated);
    Ok(Reply { effort: String::new(), rows, cut, reads, run: None, handle: Some(encode(&h)?), ..Reply::default() })
}

fn encode(h: &Handle) -> Result<Vec<u8>, Refusal> {
    postcard::to_allocvec(h).map_err(|e| refused(words::INPUT_REFUSED, format!("the handle does not encode: {e}")))
}
