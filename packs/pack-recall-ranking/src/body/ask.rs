//! A ranked ask resolves scope, effort and budget before the first read.
//! The plan runner owns ranking and packing. Only rows admitted here reach either.

use super::plan_of::{ChosenBy, plan_of};
use super::run_plan::Ask;
#[cfg(test)]
pub(super) use super::run_plan::packing::{cut_to_reader_budget, serve_in_budget};
use super::{Keys, refused, settings};
use crate::effort_plan::NowAnchor;
use crate::empty_reply::{DroppedFor, EmptyReason, empty_hint};
use crate::forms::{AskArgs, Clock, Cut, CutWhy, Empty, Mark, Read, Reply, Served};
use crate::forms::{ServedAs, ServedText, StoredVector, TimeWindow, Why};
use crate::match_rank::{ScorePart, matched_by_question};
use crate::plan::{self, PlanRan, Span};
use crate::reply_presentation::{AskedEffort, CALL_DEADLINE_MS, DEFAULT_DEADLINE_MS, reply_form_from_name, resolve_effort_and_deadline};
use crate::time_score::{
    ALPHA_BASE, ALPHA_RANGE, ALPHA_TAU_SECS, AnchorClock, DEFAULT_SIGMA_SECS,
    RECENCY_DECAY_TAU_SECS, RowClocks, TEMPORAL_FLOOR, TimeScoring, proximity_weights,
    scoped_word_read_limit, score_by_time, sort_time_scores,
};
use crate::time_score::{TimeScore, effective_range_width, window_radius};
use crate::turn_fold::{AskedKinds, FoldMode, Folded, MESSAGE, TURN, rows_holding_distinct_results};
use crate::words;
use core_pack_api::base::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::document::{DocumentId, Version};
use crate::claim_decay::{AgingPolicies, access_factor};
use core_pack_api::rows::memory::{
    ApprovalState, BeliefState, ClaimBody, EntityBody, EntityId, Filter, Query, RecordBody,
    TABLE_CLAIM, TABLE_ENTITY, TABLE_RECORD,
};
use core_pack_api::rows::memory::{ByClocks, Seen, WriterClass, claim_key, occurred_of};
use core_pack_api::rows::scope::{Moment, Place, Window};
use core_pack_api::rows::store::{Row, RowKey, View};
use core_pack_api::{ActContext, CoreCalls};
use std::cell::{LazyCell, RefCell};
use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet, HashMap};

/// Input ceilings protect memory independently of plan and profile settings.
pub const QUESTION_BYTES_AT_MOST: usize = 1 << 20;
pub const VECTOR_DIMENSIONS_AT_MOST: usize = 1 << 16;
pub const KINDS_AT_MOST: usize = 1 << 10;
pub const SEEDS_AT_MOST: usize = 1 << 10;
pub const PLACES_AT_MOST: usize = 1 << 10;
/// Maximum over-read when message folding or kind filters leave too few results.
pub const PER_SCAN_CAP_FACTOR: usize = 4;
/// Per-table ceiling for time-window reads, in key order.
pub const TIME_READ_ROWS_AT_MOST: usize = 8_192;

/// Continue skips served rows and rows too long for the entire budget.
/// A row displaced by earlier results remains eligible.
pub struct Skip(pub BTreeSet<RowKey>);

pub(super) type Hits = Vec<(RowKey, Row, f32)>;

#[derive(PartialEq)]
pub(super) struct List {
    pub(super) name: String,
    /// `None`: a whole ranked search, or another pack's read.
    pub(super) read: Option<Read>,
    /// The active binding fingerprint supplied by a vector leg, if any.
    pub(super) binding: Option<Id>,
    pub(super) weight: f64,
    /// A turn-only leg may find a turn via messages but cannot serve them directly.
    pub(super) turns_only: bool,
}

impl List {
    /// Sources, ranked searches and external reads count as direct hits.
    pub(super) fn answers(&self) -> bool {
        matches!(self.read, None | Some(Read::Words | Read::Sources))
    }
}

/// Recent filler rows have no corresponding leg or blend weight.
pub(super) const NOW: usize = usize::MAX;

impl Ask<'_> {
    /// An embedder may name the space only when the vector leg runs. Look up that
    /// space, not just the one (if any) the caller handed in with the question.
    pub(super) fn calibrated_floors(
        &self,
        space: &str,
        lists: &[List],
    ) -> Option<crate::evidence_floors::EvidenceFloors> {
        let probe = super::calibrate::stored(self.view, space)?;
        let mut active = lists.iter().filter_map(|list| list.binding);
        let measured = LazyCell::new(|| probe.binding.fingerprint());
        active.all(|id| id == *measured).then_some(probe.floors)
    }
}

pub(super) struct Candidate {
    pub(super) row: Row,
    pub(super) finds: Vec<(usize, f32)>,
    /// A span belongs to the original row. A turn cannot inherit its message’s span.
    pub(super) spans: BTreeMap<usize, Span>,
}

impl Candidate {
    pub(super) fn of(row: Row) -> Candidate {
        Candidate { row, finds: Vec::new(), spans: BTreeMap::new() }
    }

    pub(super) fn span(&self) -> Option<Span> {
        let held = |at: &usize| self.finds.iter().any(|(list, _)| list == at);
        self.spans.iter().find(|(at, _)| held(at)).map(|(_, span)| *span)
    }

    /// Any direct hit supersedes a recency-only score.
    pub(super) fn find(&mut self, list: usize, score: f32) {
        if self.is_near_now() && list != NOW {
            self.finds.clear();
        }
        match self.finds.iter_mut().find(|(at, _)| *at == list) {
            Some(held) => held.1 = score,
            None => self.finds.push((list, score)),
        }
    }

    pub(super) fn is_near_now(&self) -> bool {
        self.finds.first().is_some_and(|(at, _)| *at == NOW)
    }

    pub(super) fn first(&self) -> Option<(usize, f32)> {
        self.finds.iter().copied().filter(|(_, score)| *score > 0.0).min_by_key(|(at, _)| *at)
    }

    pub(super) fn best(&self, lists: &[List], read: Read) -> f32 {
        self.best_of(lists, |list| list.read == Some(read))
    }

    pub(super) fn answered(&self, lists: &[List]) -> f32 {
        self.best_of(lists, List::answers)
    }

    fn best_of(&self, lists: &[List], of: impl Fn(&List) -> bool) -> f32 {
        let theirs = self.finds.iter().filter(|(at, _)| lists.get(*at).is_some_and(&of));
        theirs.map(|(_, score)| *score).reduce(f32::max).unwrap_or(0.0)
    }

    /// Only explicit time windows count as matches. Recency fillers have no list.
    pub(super) fn matched(&self, lists: &[List]) -> bool {
        let parts = [
            (ScorePart::Words, self.answered(lists)),
            (ScorePart::Vector, self.best(lists, Read::Vector)),
            (ScorePart::Time, self.best(lists, Read::Time)),
            (ScorePart::Graph, self.best(lists, Read::Walk)),
        ];
        matched_by_question(&parts, true)
    }
}

pub fn ask(cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, args: &AskArgs, skip: Option<Skip>) -> Result<Reply, Refusal> {
    let chosen_by = ChosenBy::Setting;
    ask_with_rows_past_budget(cx, view, core, args, skip, &chosen_by).map(|(reply, _)| reply)
}

/// Continue needs a separate set of rows too large to fit even on an empty page.
pub(super) fn ask_with_rows_past_budget(
    cx: &ActContext,
    view: &dyn View,
    core: &dyn CoreCalls,
    args: &AskArgs,
    skip: Option<Skip>,
    chosen_by: &ChosenBy,
) -> Result<(Reply, BTreeSet<RowKey>), Refusal> {
    check_ceilings(args)?;
    check_required_places(core, &args.required_places)?;
    let keys = Keys::read(&cx.settings);
    let asked = args.effort.as_deref().map(asked_effort).transpose()?;
    let form = match &args.form {
        None => None,
        Some(word) => Some(reply_form_from_name(word).ok_or_else(|| refused(words::UNKNOWN_FORM, format!("no form is named {word:?}: {}", crate::reply_presentation::REPLY_FORM_NAMES.join(", "))))?),
    };
    // A caller or frame deadline cuts the current read and the reply. The effort’s
    // own deadline only prevents starting another read after the first.
    let (effort, deadline) = resolve_effort_and_deadline(asked, args.deadline_ms, keys.effort_default, CALL_DEADLINE_MS, DEFAULT_DEADLINE_MS)
        .map_err(|_| refused(words::INPUT_REFUSED, "a deadline of 0 ms: no read could answer by it; name 1 ms or more, or none for the default"))?;
    let named_deadline = core.reads_end_by(args.deadline_ms);
    let Some(effective_places) =
        effective_places_asked(&args.required_places, &args.inside, cx)?
    else {
        let text = form.map(|form| super::render::rows_in_form(form, &[], &[]));
        return Ok((
            Reply {
                mark: Mark::Full,
                effort: effort.name().into(),
                text,
                empty: Some(empty_of(EmptyReason::NoData, None)),
                ..Reply::default()
            },
            BTreeSet::new(),
        ));
    };
    let (plan, mut ran) = plan_of(view, core, args, (&keys, effort), chosen_by)?;
    // A disabled reader profile wins even over an explicit token budget.
    let Some(profile) = keys.reader_tokens(args.reader.as_deref()) else {
        let reply = Reply {
            mark: Mark::Skipped,
            why: vec![Why::SkippedByProfile],
            effort: effort.name().into(),
            empty: Some(empty_of(EmptyReason::SkippedByReader, None)),
            ..Reply::default()
        };
        return Ok((reply, BTreeSet::new()));
    };
    let budget = args.reader_tokens.unwrap_or(profile);
    keys.floors()?;
    let kinds = kinds_asked(&args.kinds);
    let embedded = RefCell::default();
    let inside = effective_places.as_ref();
    let asked = Ask {
        cx,
        view,
        core,
        args,
        keys: &keys,
        effort,
        form,
        deadline: named_deadline.or(deadline),
        named_deadline,
        budget,
        longest: keys.passage_tokens,
        filter_kinds: kinds_read(&args.kinds, &kinds),
        kinds,
        inside,
        counts_inside: inside,
        fields: &BTreeMap::new(),
        passed_over: skip.map(|s| s.0).unwrap_or_default(),
        embedded: &embedded,
    };
    let by_plan = match &plan {
        Some(plan) => asked.run(plan, ran.as_mut())?,
        None => None,
    };
    let (mut reply, past_budget) = match by_plan {
        Some(answered) => answered,
        // An unavailable plan falls back to the effort’s built-in plan.
        None => asked.run(plan::of_effort(effort), None)?.ok_or_else(|| refused(words::STEP_NOT_RUN, "the effort's own plan holds a program"))?,
    };
    // The absence of an exact hit is a search result, not a skipped operation.
    let missing = |ran: &PlanRan| ran.not_run.iter().any(|step| step.word != words::NO_EXACT_HIT);
    if reply.mark == Mark::Full && ran.as_ref().is_some_and(missing) {
        reply.mark = Mark::Degraded;
    }
    let version = ran.as_ref().and_then(|ran| ran.version.as_ref());
    reply.plan_version = version.and_then(|version| Id::from_stored(&version.row.key));
    reply.plan = ran;
    Ok((reply, past_budget))
}

/// Require every target before reading content. Refuse uniformly without echoing IDs.
pub(super) fn check_required_places(
    core: &dyn CoreCalls,
    required_places: &[Place],
) -> Result<(), Refusal> {
    if !required_places.is_empty()
        && !required_places.iter().all(|p| core.readers_cover_place(p))
    {
        return Err(Refusal::new(
            Name::new("grant.missing_power"),
            "this reader may not read a required target place",
        ));
    }
    Ok(())
}

/// Required places override the frame default. An explicit inside list narrows them.
/// None means disjoint. An empty slice would authorize an unscoped read.
pub(super) fn effective_places_asked<'p>(
    required_places: &'p [Place],
    inside: &'p [Place],
    cx: &'p ActContext,
) -> Result<Option<Cow<'p, [Place]>>, Refusal> {
    if required_places.is_empty() {
        let frame = inside.is_empty() && settings::inside_frame(&cx.settings);
        let places = if frame { std::slice::from_ref(&cx.place) } else { inside };
        return Ok(Some(Cow::Borrowed(places)));
    }
    if inside.is_empty() {
        let mut unique = Vec::with_capacity(required_places.len());
        let mut seen = BTreeSet::new();
        for &place in required_places {
            if seen.insert(place) {
                unique.push(place);
            }
        }
        return Ok(Some(Cow::Owned(unique)));
    }
    let mut shared = Vec::new();
    let mut seen = BTreeSet::new();
    for r in required_places {
        for i in inside {
            if let Some(met) = r.stricter(i)
                && seen.insert(met)
            {
                shared.push(met);
                if shared.len() > PLACES_AT_MOST {
                    return over("the places named", PLACES_AT_MOST);
                }
            }
        }
    }
    Ok((!shared.is_empty()).then_some(Cow::Owned(shared)))
}

pub(super) fn asked_effort(word: &str) -> Result<AskedEffort, Refusal> {
    let why = || format!("no effort is named {word:?}: light, medium, high, xhigh, max or call");
    AskedEffort::from_name(word).ok_or_else(|| refused(words::UNKNOWN_EFFORT, why()))
}

/// Whether a row is of this pack's own kinds. A saved plan is how a question is searched and no answer to one: it is a
/// candidate of no ask, whatever read comes to it.
pub(super) fn is_own(row: &Row) -> bool {
    row.kind.is_under(&crate::PACK)
}

/// Read past the pack’s own records so saved plans and questions cannot fill a page.
fn read_past_own(limit: usize, read: impl Fn(usize) -> Vec<Seen>) -> Vec<Seen> {
    let mut deep = limit;
    loop {
        let mut found = read(deep);
        let full = deep != 0 && found.len() >= deep;
        found.retain(|seen| !is_own(&seen.row));
        if !full || found.len() >= limit {
            if limit != 0 {
                found.truncate(limit);
            }
            return found;
        }
        deep = deep.saturating_mul(2);
    }
}

pub(super) fn kinds_asked(named: &[Name]) -> AskedKinds {
    AskedKinds::new((!named.is_empty()).then(|| named.iter().map(|kind| kind.as_str().to_owned()).collect()))
}

pub(super) fn kinds_read(named: &[Name], asked: &AskedKinds) -> Vec<Name> {
    let mut kinds = named.to_vec();
    if asked.fold_mode() == FoldMode::TurnsOnly {
        kinds.push(Name::new(MESSAGE));
    }
    kinds
}

/// Zero requests all rows up to the same hard ceiling.
pub(super) fn rows_under_ceiling(requested: u32, list_depth: usize) -> (usize, bool) {
    let requested = requested as usize;
    let wanted = if requested == 0 { usize::MAX } else { requested };
    let rows = scoped_word_read_limit(wanted, list_depth);
    (rows, requested == 0 || requested > rows)
}

/// What the act has left of its deadline, in milliseconds: with none no bound, and the whole of it under a core that
/// measures no time.
pub(super) fn millis_left(core: &dyn CoreCalls, deadline: Option<u64>) -> u64 {
    let Some(deadline_ms) = deadline else { return u64::MAX };
    deadline_ms.saturating_sub(core.act_spent_micros().unwrap_or(0) / 1_000)
}

pub(super) fn past_deadline(core: &dyn CoreCalls, deadline: Option<u64>, why: &mut Vec<Why>) -> bool {
    late_and_named(core, deadline, 0, why)
}

/// What the core and the door still need once a reply is made, to write the act down and to send the rows: some 4 ms
/// behind an ask over ten thousand turns.
pub(super) const TO_ANSWER_MS: u64 = 4;

/// Whether the act has no more left to its deadline than the milliseconds `needed`. One that has not spent a whole
/// millisecond is late only for a deadline of 0.
pub(super) fn is_late(core: &dyn CoreCalls, deadline: Option<u64>, needed: u64) -> bool {
    let Some(deadline_ms) = deadline else { return false };
    core.act_spent_micros().is_ok_and(|spent| match spent / 1_000 {
        0 => deadline_ms == 0,
        spent => spent.saturating_add(needed) >= deadline_ms,
    })
}

pub(super) fn late_and_named(
    core: &dyn CoreCalls,
    deadline: Option<u64>,
    needed: u64,
    why: &mut Vec<Why>,
) -> bool {
    let late = is_late(core, deadline, needed);
    let named = deadline.map(|deadline_ms| Why::Deadline { deadline_ms });
    if let Some(named) = named.filter(|named| late && !why.contains(named)) {
        why.push(named);
    }
    late
}

pub(super) fn check_ceilings(args: &AskArgs) -> Result<(), Refusal> {
    if args.vector.as_ref().is_some_and(|v| v.len() > VECTOR_DIMENSIONS_AT_MOST) {
        return over("the vector's dimensions", VECTOR_DIMENSIONS_AT_MOST);
    }
    check_places(&args.inside)?;
    check_places(&args.required_places)?;
    if args.writer_classes.as_ref().is_some_and(|classes| classes.len() > KINDS_AT_MOST) {
        return over("the writer classes named", KINDS_AT_MOST);
    }
    check_named(&args.question, &args.kinds, &args.seeds)
}

pub(super) fn check_named(question: &str, kinds: &[Name], seeds: &[RowKey]) -> Result<(), Refusal> {
    if question.len() > QUESTION_BYTES_AT_MOST {
        return over("the question's bytes", QUESTION_BYTES_AT_MOST);
    }
    if kinds.len() > KINDS_AT_MOST {
        return over("the kinds named", KINDS_AT_MOST);
    }
    if seeds.len() > SEEDS_AT_MOST {
        return over("the seeds named", SEEDS_AT_MOST);
    }
    Ok(())
}

pub(super) fn check_places(places: &[Place]) -> Result<(), Refusal> {
    if places.len() > PLACES_AT_MOST {
        return over("the places named", PLACES_AT_MOST);
    }
    Ok(())
}

pub(super) fn over<T>(what: &str, ceiling: usize) -> Result<T, Refusal> {
    Err(refused(words::INPUT_REFUSED, format!("{what} passes the ceiling of {ceiling}")))
}

/// Retry a full page only when it contains too few distinct admitted results.
/// A deadline can truncate a retry below the previous page. Keep the longer one.
pub(super) fn read_until_enough(
    search: &Ask,
    mut query: Query,
    wanted: usize,
    (asked, wants): (&AskedKinds, &dyn Fn(&RowKey, &Row) -> bool),
    gated: &mut BTreeMap<RowKey, Gated>,
    (read, why): (Read, &mut Vec<Why>),
) -> (Hits, bool) {
    let (core, deadline) = (search.core, search.named_deadline);
    let fold_cap = search.reads_at_most(query.limit);
    let mut kept = Hits::new();
    loop {
        let found = core.memory().plain_search(search.view, &query);
        let full = query.limit != 0 && found.len() >= query.limit;
        let more: Hits = found
            .into_iter()
            .filter(|f| wants(&f.hit.row, &f.row) && passes_status_gate(&f.hit.row, &f.row, gated))
            .map(|f| (f.hit.row, f.row, f.hit.score))
            .collect();
        if more.len() >= kept.len() {
            kept = more;
        }
        if !full || holds_enough(&kept, wanted, asked) || is_late(core, deadline, 0) {
            return (kept, full);
        }
        if query.limit >= fold_cap {
            why.push(Why::ReadCeiling { read, at_most: u32::try_from(query.limit).unwrap_or(u32::MAX) });
            return (kept, full);
        }
        query.limit = query.limit.saturating_mul(2).min(fold_cap);
    }
}

/// Several message hits for the same turn count once toward the read limit.
/// The turn's own visibility is checked separately before actually folding.
pub(super) fn holds_enough(kept: &[(RowKey, Row, f32)], wanted: usize, asked: &AskedKinds) -> bool {
    let turns_only = asked.fold_mode() == FoldMode::TurnsOnly;
    let turns: HashMap<_, _> = kept.iter()
        .filter(|(_, row, _)| row.kind.as_str() == MESSAGE)
        .map(|(key, row, _)| (key, turn_of(key, row).filter(|_| asked.admits(TURN))))
        .collect();
    let rows: Vec<_> = kept.iter().map(|(key, _, _)| key).collect();
    rows_holding_distinct_results(&rows, wanted, |key| match turns.get(key) {
        Some(Some(turn)) => Folded::Turn(turn),
        Some(None) if turns_only => Folded::Dropped,
        _ => Folded::Itself,
    }).is_some()
}

/// Only records and claims have an occurrence clock. Either takes the union
/// with learned-time reads, deduplicated by key.
pub(super) fn rows_of_window(
    core: &dyn CoreCalls,
    view: &dyn View,
    window: TimeWindow,
    within: &Filter,
    wants: &dyn Fn(&RowKey, &Row) -> bool,
    gated: &mut BTreeMap<RowKey, Gated>,
    why: &mut Vec<Why>,
) -> BTreeMap<RowKey, Row> {
    let asked = moments_of(window);
    let by_write = [TABLE_RECORD, TABLE_ENTITY, TABLE_CLAIM].map(|table| (table, asked, None));
    let by_hold =
        |written: Window| [TABLE_CLAIM, TABLE_RECORD].map(|table| (table, written, Some(asked)));
    let reads = match window.clock {
        Clock::Learned => by_write.to_vec(),
        Clock::Occurred => by_hold(Window::ALWAYS).to_vec(),
        Clock::Both => by_hold(asked).to_vec(),
        Clock::Either => by_write
            .into_iter()
            .chain(by_hold(Window::ALWAYS))
            .collect(),
    };
    let mut rows: BTreeMap<RowKey, Row> = BTreeMap::new();
    for (table, written, holds) in reads {
        let filter = Filter {
            written,
            ..within.clone()
        };
        let clocks = ByClocks {
            holds,
            last_written_first: false,
        };
        let read = read_past_own(TIME_READ_ROWS_AT_MOST, |most| match holds {
            None => core.memory().read_rows(view, &table, &filter, most),
            Some(_) => core
                .memory()
                .read_by_clocks(view, &table, &filter, &clocks, most),
        });
        if read.len() >= TIME_READ_ROWS_AT_MOST {
            name_ceiling_of_time(why);
        }
        let kept = read.into_iter().filter(|seen| {
            wants(&seen.key, &seen.row) && passes_status_gate(&seen.key, &seen.row, gated)
        });
        rows.extend(kept.map(|seen| (seen.key, seen.row)));
    }
    rows
}

fn name_ceiling_of_time(why: &mut Vec<Why>) {
    let at_most = TIME_READ_ROWS_AT_MOST as u32;
    let ceiling = Why::ReadCeiling { read: Read::Time, at_most };
    if !why.contains(&ceiling) {
        why.push(ceiling);
    }
}

fn moments_of(window: TimeWindow) -> Window {
    Window {
        from: window.from_ms.map(Moment),
        until: window.until_ms.map(Moment),
    }
}

/// When time is the only signal, records with an occurrence timestamp exchange
/// places in chronological order while the scores stay attached to the ranks.
pub(super) fn nearest_of_window(
    mut rows: BTreeMap<RowKey, Row>,
    window: TimeWindow,
    now_ms: u64,
    limit: usize,
    nothing_else: bool,
) -> Hits {
    let clock = match window.clock {
        Clock::Learned => AnchorClock::Learned,
        Clock::Occurred => AnchorClock::Occurred,
        Clock::Both => AnchorClock::Both,
        Clock::Either => AnchorClock::Either,
    };
    let now = now_ms / 1000;
    let anchor = (
        window.from_ms.unwrap_or(0) / 1000,
        window.until_ms.map_or(now, |until| until / 1000),
    );
    let scoring = time_scoring(clock, anchor, anchor, DEFAULT_SIGMA_SECS, now);
    let mut scores: Vec<TimeScore<(Moment, RowKey)>> = rows
        .iter()
        .map(|(key, row)| time_score(key, row, &scoring))
        .collect();
    sort_time_scores(&mut scores);
    let mut order: Vec<usize> = (0..scores.len()).collect();
    if nothing_else {
        as_they_occurred(&mut order, |at| {
            let (_, key) = &scores[at].row;
            (key, &rows[key])
        });
    }
    let nearest = order.into_iter().zip(&scores).take(limit);
    let nearest = nearest.filter_map(|(at, place)| {
        let (key, row) = rows.remove_entry(&scores[at].row.1)?;
        Some((key, row, place.score))
    });
    nearest.collect()
}

/// The earliest leg checks the time itself, not just overlap with the window.
pub(super) fn first_of_window(
    rows: BTreeMap<RowKey, Row>,
    window: TimeWindow,
    limit: usize,
) -> Hits {
    let timed = rows.into_iter().map(|(key, row)| {
        let (occurred, learned) = times_of(&key, &row);
        let occurred = occurred.filter(|_| window.clock != Clock::Learned);
        (occurred.unwrap_or(learned), key, row)
    });
    let within = moments_of(window);
    let timed = timed.filter(|(at, ..)| within.contains(*at));
    let mut timed: Vec<(Moment, RowKey, Row)> = timed.collect();
    // A write is told to the millisecond and no finer (RANK-N5): two of one millisecond stay in the order of their keys.
    timed.sort_by_key(|(at, _, row)| (*at, row.stamp.when));
    timed.truncate(limit);
    let placed = timed.into_iter().zip(1_u16..);
    placed.map(|((_, key, row), place)| (key, row, 1.0 / f32::from(place))).collect()
}

/// Recent rows only fill unused places. A rejected claim disappears without a cut
/// because the question never matched it. At maximum effort both clocks must qualify.
pub(super) fn read_near_now(
    asked: &Ask,
    anchor: NowAnchor,
    places: &[Option<Place>],
    limit: usize,
    why: &mut Vec<Why>,
) -> (BTreeMap<RowKey, Candidate>, bool) {
    let (clock, at, learned, sigma) = match anchor {
        NowAnchor::EitherClock { at, sigma_secs, .. } => {
            (AnchorClock::Either, at, (at, at), sigma_secs)
        }
        NowAnchor::BothClocks {
            at,
            learned,
            sigma_secs,
            ..
        } => (AnchorClock::Both, at, learned, sigma_secs),
    };
    let radius = window_radius(effective_range_width(at, at), sigma);
    let moment = |secs: u64| Some(Moment(secs.saturating_mul(1_000)));
    let near = Window {
        from: moment(at.saturating_sub(radius)),
        until: moment(at.saturating_add(radius)),
    };
    let mut last_written = |inside, table: Name, written: Window, holds: Option<Window>| {
        if table == TABLE_CLAIM && !asked.fields.is_empty() {
            return Vec::new();
        }
        let filter = Filter {
            kinds: asked.filter_kinds.clone(),
            inside,
            written,
        };
        let clocks = ByClocks {
            holds,
            last_written_first: true,
        };
        let memory = asked.core.memory();
        let mut at_most = limit;
        loop {
            let mut seen = read_past_own(at_most, |most| {
                memory.read_by_clocks(asked.view, &table, &filter, &clocks, most)
            });
            let full = seen.len() >= at_most;
            seen.retain(|Seen { key, row }| {
                holds_fields(key, row, asked.fields) && asked.wants_find(key, row, &asked.kinds)
            });
            let late = || is_late(asked.core, asked.named_deadline, 0);
            if !full || seen.len() >= limit || late() {
                seen.truncate(limit);
                return seen;
            }
            if at_most >= TIME_READ_ROWS_AT_MOST {
                name_ceiling_of_time(why);
                return seen;
            }
            at_most = at_most.saturating_mul(2).min(TIME_READ_ROWS_AT_MOST);
        }
    };
    let mut stopped = false;
    let mut seen = Vec::new();
    let mut take = |read: Vec<Seen>| {
        stopped |= read.len() >= limit;
        seen.extend(read);
    };
    for &inside in places {
        let always = Window::ALWAYS;
        take(last_written(inside, TABLE_CLAIM, always, Some(near)));
        if clock == AnchorClock::Either {
            for table in [TABLE_RECORD, TABLE_ENTITY, TABLE_CLAIM] {
                take(last_written(inside, table, near, None));
            }
        } else {
            take(last_written(inside, TABLE_RECORD, always, Some(near)));
        }
    }
    let scoring = time_scoring(clock, (at, at), learned, sigma, at);
    let near = seen
        .into_iter()
        .filter(|seen| status_gate(&seen.key, &seen.row).is_none())
        .map(|Seen { key, row }| {
            let decay = decay_of(&key, &row, false, at, &asked.keys.aging);
            let finds = vec![(NOW, time_score(&key, &row, &scoring).score * decay)];
            (key, Candidate { finds, ..Candidate::of(row) })
        })
        .filter(|(_, c)| c.first().is_some())
        .collect();
    (near, stopped)
}

fn time_scoring(
    clock: AnchorClock,
    anchor: (u64, u64),
    learned_anchor: (u64, u64),
    sigma: u64,
    now: u64,
) -> TimeScoring {
    let (alpha, _) = proximity_weights(now, anchor.1, ALPHA_BASE, ALPHA_RANGE, ALPHA_TAU_SECS);
    TimeScoring {
        clock,
        anchor,
        learned_anchor,
        sigma,
        now,
        temporal_floor: TEMPORAL_FLOOR,
        recency_decay_tau_secs: RECENCY_DECAY_TAU_SECS,
        alpha,
    }
}

/// Equal scores break ties by write time and key.
fn time_score(key: &RowKey, row: &Row, scoring: &TimeScoring) -> TimeScore<(Moment, RowKey)> {
    let learned_at = row.stamp.when.0 / 1000;
    let by_write = (row.stamp.when, key.clone());
    let Some(holds) = occurred_of(&key.table, row) else {
        let clocks = RowClocks {
            occurred_start: learned_at,
            occurred_end: learned_at,
            learned_at,
        };
        return score_by_time(
            by_write,
            clocks,
            &TimeScoring {
                clock: AnchorClock::Learned,
                ..*scoring
            },
        );
    };
    let occurred_start = holds.from.map_or(0, |from| from.0 / 1000);
    let occurred_end = holds.until.map_or(u64::MAX, |until| until.0 / 1000);
    score_by_time(
        by_write,
        RowClocks {
            occurred_start,
            occurred_end,
            learned_at,
        },
        scoring,
    )
}

pub(super) fn fields_of(key: &RowKey, row: &Row) -> BTreeMap<String, String> {
    if key.table == TABLE_ENTITY {
        return row.read::<EntityBody>().map(|entity| entity.fields).unwrap_or_default();
    }
    if key.table == TABLE_RECORD {
        return row.read::<RecordBody>().map(|record| record.fields).unwrap_or_default();
    }
    BTreeMap::new()
}

pub(super) fn holds_fields(key: &RowKey, row: &Row, fields: &BTreeMap<String, String>) -> bool {
    if fields.is_empty() {
        return true;
    }
    let held = fields_of(key, row);
    fields.iter().all(|(field, value)| held.get(field) == Some(value))
}

/// Sort only the slots occupied by records carrying occurrence times.
pub(super) fn as_they_occurred<'r>(
    order: &mut [usize],
    row: impl Fn(usize) -> (&'r RowKey, &'r Row),
) {
    let mut places: Vec<usize> = Vec::new();
    let mut records: Vec<(Moment, Moment, &RowKey, usize)> = Vec::new();
    for (place, &at) in order.iter().enumerate() {
        let (key, row) = row(at);
        if key.table == TABLE_RECORD
            && let (Some(occurred), learned) = times_of(key, row)
        {
            places.push(place);
            records.push((occurred, learned, key, at));
        }
    }
    records.sort();
    for (place, (.., at)) in places.into_iter().zip(records) {
        order[place] = at;
    }
}

pub(super) fn times_of(key: &RowKey, row: &Row) -> (Option<Moment>, Moment) {
    (
        occurred_of(&key.table, row).and_then(|holds| holds.from.or(holds.until)),
        row.stamp.when,
    )
}

/// A historical question may recover a claim whose validity window has closed.
pub(super) fn decay_of(
    key: &RowKey,
    row: &Row,
    asks_what_held: bool,
    now_secs: u64,
    aging: &AgingPolicies,
) -> f32 {
    let claim = (key.table == TABLE_CLAIM).then(|| row.read::<ClaimBody>());
    let Some(claim) = claim.flatten() else {
        return 1.0;
    };
    let closed = claim.belief != BeliefState::Believed;
    let held_until = claim
        .holds
        .until
        .filter(|_| !asks_what_held)
        .map(|until| until.0 / 1000);
    access_factor(
        claim.predicate.as_str(),
        closed,
        held_until,
        row.stamp.when.0 / 1000,
        now_secs,
        aging,
    )
}

pub(super) enum Gated {
    /// A named cut can also point to the replacing claim.
    Cut(CutWhy, Option<RowKey>),
    /// Malformed claims are omitted without a key, count or refusal.
    Unreadable,
}

/// Exclude withdrawn, replaced, unapproved and unreadable claims before
/// applying any floor or limit. Rejected rows must not consume a slot.
pub(super) fn status_gate(key: &RowKey, row: &Row) -> Option<Gated> {
    if key.table != TABLE_CLAIM {
        return None;
    }
    let Some(claim) = row.read::<ClaimBody>() else { return Some(Gated::Unreadable) };
    match (claim.belief, claim.approval) {
        (BeliefState::Replaced, _) => {
            // The word of the claim itself, which the reader was given: whether the other stands is not looked up.
            let by = claim.replaced_by.map(|by| claim_key(claim.subject, by));
            Some(Gated::Cut(CutWhy::Replaced, by))
        }
        (BeliefState::Withdrawn, _) => Some(Gated::Cut(CutWhy::Withdrawn, None)),
        (BeliefState::Believed, ApprovalState::Approved) => None,
        (BeliefState::Believed, _) => Some(Gated::Cut(CutWhy::NotApproved, None)),
    }
}

pub(super) fn passes_status_gate(
    key: &RowKey,
    row: &Row,
    gated: &mut BTreeMap<RowKey, Gated>,
) -> bool {
    let Some(gate) = status_gate(key, row) else { return true };
    gated.insert(key.clone(), gate);
    false
}

pub(super) type CutBy = (Cut, Option<RowKey>);

pub(super) fn cut_of_the_gate(gated: BTreeMap<RowKey, Gated>) -> Vec<CutBy> {
    gated
        .into_iter()
        .filter_map(|(key, gate)| match gate {
            Gated::Cut(why, by) => Some((Cut { key, why }, by)),
            Gated::Unreadable => None,
        })
        .collect()
}

/// The two lists of a reply that tell of the rows cut: `Reply::cut`, and beside it `Reply::replaced_by`, which is not
/// written where no row of it names a claim that replaced it.
pub(super) fn said_of_cuts(cuts: Vec<CutBy>) -> (Vec<Cut>, Option<Vec<Option<RowKey>>>) {
    let (cut, by): (Vec<Cut>, Vec<Option<RowKey>>) = cuts.into_iter().unzip();
    let says = by.iter().any(Option::is_some);
    (cut, says.then_some(by))
}

/// Whether the row at `key` is by a writer of one of `classes`, as the core tells it of a row the asker is given; no class
/// named: whoever wrote it, and nothing is asked.
pub(super) fn is_by(
    classes: &[WriterClass],
    core: &dyn CoreCalls,
    view: &dyn View,
    key: &RowKey,
) -> bool {
    let of_them = |class: WriterClass| classes.contains(&class);
    classes.is_empty() || core.row_writer_class(view, key).is_some_and(of_them)
}

/// The vector the vault keeps of each of the rows served, for a caller who `asked` for them, read through the act's own
/// view; of no other row is one read. `None`: they were not asked for, or no row is served.
pub(super) fn vectors_of(
    asked: Option<bool>,
    core: &dyn CoreCalls,
    view: &dyn View,
    rows: &[Served],
) -> Option<Vec<Option<StoredVector>>> {
    let stored = |row: &Served| {
        let (vector, space) = core.memory().stored_vector(view, &row.key)?;
        Some(StoredVector { vector, space })
    };
    let asked = asked == Some(true) && !rows.is_empty();
    asked.then(|| rows.iter().map(stored).collect())
}

/// Align the heads with the final row order. Allocate the tail only at the first visible head.
pub(super) fn document_versions_of(
    rows: &[Served],
    mut version_of: impl FnMut(&RowKey) -> Option<Version>,
) -> Option<Vec<Option<Version>>> {
    let mut versions = None;
    for (at, row) in rows.iter().enumerate() {
        if row.key.table == TABLE_ENTITY
            && let Some(version) = version_of(&row.key)
        {
            versions.get_or_insert_with(|| vec![None; rows.len()])[at] = Some(version);
        }
    }
    versions
}

/// A turn inherits positive scores, never a message's span. A message can
/// stand alone only if the search admits both its kind and its writer.
pub(super) fn fold_into_turns(
    asked: &Ask,
    found: &mut BTreeMap<RowKey, Candidate>,
    gated: &mut BTreeMap<RowKey, Gated>,
) {
    let messages: Vec<_> = found.iter()
        .filter(|(_, candidate)| candidate.row.kind.as_str() == MESSAGE)
        .map(|(key, candidate)| (key.clone(), turn_of(key, &candidate.row)))
        .collect();
    let turns_only = asked.kinds.fold_mode() == FoldMode::TurnsOnly;
    for (key, turn) in messages {
        let admitted = turn.and_then(|key| {
            let row = turn_to_fold_into(asked, &key, gated)?;
            Some((key, row))
        });
        let Some((turn_key, row)) = admitted else {
            if turns_only || !asked.wants_writer(&key) {
                found.remove(&key);
            }
            continue;
        };
        let message = found.remove(&key).expect("message from this search");
        let turn = found.entry(turn_key).or_insert_with(|| Candidate::of(row));
        for (list, score) in message.finds {
            if score > 0.0 && !turn.finds.iter().any(|&(at, prior)| at == list && prior >= score) {
                turn.find(list, score);
            }
        }
    }
}

pub(super) fn turn_to_fold_into(
    asked: &Ask,
    key: &RowKey,
    gated: &mut BTreeMap<RowKey, Gated>,
) -> Option<Row> {
    let turn = asked.core.memory().read_row(asked.view, key)?;
    let is_admitted = turn.kind.as_str() == TURN
        && asked.kinds.admits(TURN)
        && turn.place.is_inside_one_of(asked.inside)
        && holds_fields(key, &turn, asked.fields)
        && asked.wants_writer(key);
    (is_admitted && passes_status_gate(key, &turn, gated)).then_some(turn)
}

/// The turn of a message: its field `turn`, the turn's key bytes in lowercase hex (NAMES[talk]).
pub(super) fn turn_of(key: &RowKey, row: &Row) -> Option<RowKey> {
    let fields = if key.table == TABLE_ENTITY { row.read::<EntityBody>()?.fields } else { row.read::<RecordBody>()?.fields };
    Some(RowKey::new(TABLE_ENTITY, core_pack_api::base::hex::decode_vec(fields.get("turn")?)?))
}

/// Omit the optional wire tail for unspread whole rows.
pub(super) fn said_of(texts: Vec<ServedText>, spread_stretches: Option<u32>) -> Option<ServedAs> {
    let all_whole = texts.iter().all(|text| *text == ServedText::Whole);
    let says = !texts.is_empty() && (spread_stretches.is_some() || !all_whole);
    says.then_some(ServedAs { texts, spread_stretches })
}

/// Hidden and absent documents both leave only the visible entity label.
pub(super) fn words_of(core: &dyn CoreCalls, view: &dyn View, key: &RowKey, row: &Row) -> String {
    words_and_document_version_of(core, view, key, row).0
}

/// Keep the version from the very read that supplied the words, never the entity's stored pin.
pub(super) fn words_and_document_version_of(
    core: &dyn CoreCalls,
    view: &dyn View,
    key: &RowKey,
    row: &Row,
) -> (String, Option<Version>) {
    if key.table == TABLE_ENTITY {
        let Some(entity) = row.read::<EntityBody>() else {
            return (String::new(), None);
        };
        let Some(read) = Id::from_stored(&key.key)
            .and_then(|id| core.memory().read_at(view, DocumentId::head(EntityId(id)), None))
        else {
            return (entity.label, None);
        };
        let words = match (entity.label.is_empty(), read.text.is_empty()) {
            (_, true) => entity.label,
            (true, false) => read.text,
            (false, false) => format!("{}\n{}", entity.label, read.text),
        };
        let version = (!read.version.heads.is_empty()).then_some(read.version);
        return (words, version);
    }
    let words = if key.table == TABLE_RECORD {
        row.read::<RecordBody>().map(|r| r.text).unwrap_or_default()
    } else if key.table == TABLE_CLAIM {
        row.read::<ClaimBody>()
            .map(|c| format!("{} {}", c.predicate, c.value))
            .unwrap_or_default()
    } else {
        String::new()
    };
    (words, None)
}

pub(super) fn empty_of(reason: EmptyReason, dropped: Option<DroppedFor>) -> Empty {
    let name = match reason {
        EmptyReason::FilterMatchedNone => "filter_matched_none",
        EmptyReason::NoData => "no_data",
        EmptyReason::AllActivated => "all_activated",
        EmptyReason::BelowThreshold => "below_threshold",
        EmptyReason::SkippedByReader => "skipped_by_reader",
    };
    Empty { reason: name.into(), hint: empty_hint(reason, dropped).into() }
}

#[cfg(test)]
mod required_places_props {
    use super::*;
    use core_pack_api::base::fingerprint::Purpose;
    use core_pack_api::decls::grant::Holder;
    use core_pack_api::rows::scope::{Axis, ScopeValue};
    use proptest::prelude::*;

    fn test_id(tag: u8) -> Id {
        Id::of(Purpose::new("recall.required_places_prop"), &[&[tag]])
    }

    fn arb_axis() -> impl Strategy<Value = Axis> {
        prop_oneof![Just(Axis::Whole), (0u8..3).prop_map(|n| Axis::One(test_id(10 + n)))]
    }

    fn arb_place() -> impl Strategy<Value = Place> {
        ((0u8..2), arb_axis(), arb_axis(), arb_axis()).prop_map(|(w, f, r, p)| Place {
            world: test_id(w),
            facet: f,
            relationship: r,
            project: p,
        })
    }

    proptest! {
        #[test]
        fn effective_places_matches_set_intersection_and_never_widens(
            required in proptest::collection::vec(arb_place(), 1..6),
            inside in proptest::collection::vec(arb_place(), 0..6),
            frame in arb_place(),
            candidate in arb_place(),
            inside_frame_place in any::<bool>(),
        ) {
            use core_pack_api::decls::setting::Value;
            let policy = if inside_frame_place { "frame_place" } else { "everything" };
            let cx = ActContext {
                actor: Holder::person(test_id(42)),
                for_whom: Holder::person(test_id(42)),
                place: frame,
                settings: [(crate::keys::INSIDE_DEFAULT, Value::Text(policy.into()))].into(),
                at: Moment(1),
                act: test_id(99),
                scope: ScopeValue::nothing(test_id(99), Moment(1)),
            };
            let got = effective_places_asked(&required, &inside, &cx)
                .expect("small sets stay within ceiling");
            let expected_admits = candidate.is_inside_one_of(&required)
                && (inside.is_empty() || candidate.is_inside_one_of(&inside));
            match got {
                None => {
                    prop_assert!(!inside.is_empty());
                    prop_assert!(!expected_admits);
                }
                Some(places) => {
                    let unique: BTreeSet<Place> = places.iter().copied().collect();
                    prop_assert_eq!(
                        unique.len(),
                        places.len(),
                        "effective places are deduplicated"
                    );
                    prop_assert!(!places.is_empty());
                    prop_assert_eq!(candidate.is_inside_one_of(&places), expected_admits);
                    for p in places.iter() {
                        prop_assert!(p.is_inside_one_of(&required));
                        if !inside.is_empty() {
                            prop_assert!(p.is_inside_one_of(&inside));
                        }
                    }
                }
            }
        }
    }
}
