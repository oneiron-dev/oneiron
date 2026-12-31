//! `recall.ask`: one ranked search over the rows the act's view gives (the design's 3.8, steps 1 to 7, as far as
//! the core's reads go today). Here stands what an ask is held to before anything is read (the ceilings, the words it
//! names, its deadline) and what a plan is run with: the reads of the core, the status gate, the fold of messages into
//! turns, a served row, the cut to the reader's budget with a row too long to serve whole served as its passage
//! (`passage`). `plan_of` says which plan the ask runs by, `run_plan` runs it, and `arms` makes its legs.

use super::plan_of::{ChosenBy, plan_of};
use super::run_plan::{Ask, Placed};
use super::step::reference_of;
use super::{Keys, refused};
use crate::effort_plan::NowAnchor;
use crate::empty_reply::{DroppedFor, EmptyReason, empty_hint};
use crate::forms::{AskArgs, Clock, Cut, CutWhy, Empty, Mark, Part, Read, Reply, Served, Signal};
use crate::forms::{ServedAs, ServedText, StoredVector, TimeWindow, Why};
use crate::match_rank::{ScorePart, matched_by_question};
use crate::passage::{Asked, tokens_within};
use crate::plan::{self, PlanRan, Span};
use crate::reply_presentation::{AskedEffort, CALL_DEADLINE_MS, DEFAULT_DEADLINE_MS, reply_form_from_name, resolve_effort_and_deadline};
use crate::time_score::{
    ALPHA_BASE, ALPHA_RANGE, ALPHA_TAU_SECS, AnchorClock, DEFAULT_SIGMA_SECS,
    RECENCY_DECAY_TAU_SECS, RowClocks, TEMPORAL_FLOOR, TimeScoring, proximity_weights,
    scoped_word_read_limit, score_by_time, sort_time_scores,
};
use crate::time_score::{TimeScore, effective_range_width, window_radius};
use crate::budget_cut::{critical_claim, critical_field, select_critical_first};
use crate::turn_fold::{AskedKinds, FoldMode, Folded, MESSAGE, TURN, fold_messages_into_turns, rows_holding_distinct_results};
use crate::words;
use core_pack_api::base::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::document::{DocumentId, Version};
use crate::claim_decay::{AgingPolicies, access_factor};
use core_pack_api::rows::memory::{
    ApprovalState, BeliefState, ClaimBody, EntityBody, EntityId, Filter, Query, RecordBody,
    SourcesOf, TABLE_CLAIM, TABLE_ENTITY, TABLE_RECORD,
};
use core_pack_api::rows::memory::{ByClocks, Seen, WriterClass, claim_key, occurred_of};
use core_pack_api::rows::scope::{Moment, Place, Window};
use core_pack_api::rows::store::{Row, RowKey, View};
use core_pack_api::{ActContext, CoreCalls};
use std::cell::{LazyCell, RefCell};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

/// Ceilings of the code on what a caller hands in (rule 5: they keep the process alive; they are no policy).
pub const QUESTION_BYTES_AT_MOST: usize = 1 << 20;
pub const VECTOR_DIMENSIONS_AT_MOST: usize = 1 << 16;
pub const KINDS_AT_MOST: usize = 1 << 10;
pub const SEEDS_AT_MOST: usize = 1 << 10;
/// The places an ask, or a leg of a plan, names.
pub const PLACES_AT_MOST: usize = 1 << 10;
/// How far a read is asked again, doubled, when the kinds asked for left too few rows: up to its first limit times
/// this (the fold cap of the old word read: old `crates/oneiron/src/pipeline/execution/channels/text.rs` 568 to 571,
/// `PER_SCAN_CAP_FACTOR` of `pipeline/types.rs`).
pub const PER_SCAN_CAP_FACTOR: usize = 4;
/// The rows the read by time takes from each table at most (old `pipeline/types.rs` `MAX_TEMPORAL_SEEK_BUFFER`): a
/// window that holds more is read this far, in key order, and the reply says so.
pub const TIME_READ_ROWS_AT_MOST: usize = 8_192;

/// What a step hands down: the rows already served and the rows longer than the reader's whole budget, passed over by
/// key. A row the budget cut for want of room was not served: it is offered again, in its place, before the rows not
/// yet ranked so high.
pub struct Skip(pub BTreeSet<RowKey>);

/// What one read hands on: each row with its raw score, best first.
pub(super) type Hits = Vec<(RowKey, Row, f32)>;

/// One list of the blend: what the legs of one name found, in whatever round each was made.
#[derive(PartialEq)]
pub(super) struct List {
    pub(super) name: String,
    /// `None`: a whole ranked search, or another pack's read.
    pub(super) read: Option<Read>,
    /// The active binding fingerprint supplied by a vector leg, if any.
    pub(super) binding: Option<Id>,
    /// What its scores count for in the blend: 1, but where the leg says otherwise.
    pub(super) weight: f64,
    /// Its leg names turns and not messages: a message counts for it as its turn or not at all.
    pub(super) turns_only: bool,
}

impl List {
    /// Whether a row it holds is a hit of the question by itself, as one of the words is: the rows seeds were written
    /// from, those of a whole ranked search and those of another pack's read are.
    pub(super) fn answers(&self) -> bool {
        matches!(self.read, None | Some(Read::Words | Read::Sources))
    }
}

/// The place, among the lists of a run, of the rows nearest now: no leg found them, so it is no list of the blend.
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

/// One row of the set, with what each leg that found it gave it.
pub(super) struct Candidate {
    pub(super) row: Row,
    /// Its raw score in each list that holds it, by the list's place in the run.
    pub(super) finds: Vec<(usize, f32)>,
    /// The part of its own text each list whose arm says one found it by. A message that folds into its turn hands it
    /// none: a part of the one is no part of the other.
    pub(super) spans: BTreeMap<usize, Span>,
}

impl Candidate {
    pub(super) fn of(row: Row) -> Candidate {
        Candidate { row, finds: Vec::new(), spans: BTreeMap::new() }
    }

    /// The part of its text it was found by: that of the first list that says one, of those that hold it.
    pub(super) fn span(&self) -> Option<Span> {
        let held = |at: &usize| self.finds.iter().any(|(list, _)| list == at);
        self.spans.iter().find(|(at, _)| held(at)).map(|(_, span)| *span)
    }

    /// Takes in the score a list gives it, in place of one that list gave before. A row a leg finds is no longer one
    /// that only stands near now.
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

    /// The first list that scores it above zero, and that score.
    pub(super) fn first(&self) -> Option<(usize, f32)> {
        self.finds.iter().copied().filter(|(_, score)| *score > 0.0).min_by_key(|(at, _)| *at)
    }

    /// The best score the legs of one read gave it; 0 where none of them found it.
    pub(super) fn best(&self, lists: &[List], read: Read) -> f32 {
        self.best_of(lists, |list| list.read == Some(read))
    }

    /// The best score of the lists whose rows are hits by themselves ([`List::answers`]).
    pub(super) fn answered(&self, lists: &[List]) -> f32 {
        self.best_of(lists, List::answers)
    }

    fn best_of(&self, lists: &[List], of: impl Fn(&List) -> bool) -> f32 {
        let theirs = self.finds.iter().filter(|(at, _)| lists.get(*at).is_some_and(&of));
        theirs.map(|(_, score)| *score).reduce(f32::max).unwrap_or(0.0)
    }

    /// Whether the question matched it. A leg reads by time only where somebody named a window, which is a question;
    /// the rows nearest now are in no leg's list.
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

/// The ask, and the rows of its `cut` each longer than the reader's WHOLE budget (where rows are served as passages, of
/// which not one word fits it): no later step under that budget can serve them. A row cut only because the rows ranked
/// above it filled the budget is not among them. `chosen_by`: who chooses the plan where `args` names none.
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
    // The deadline is resolved and a zero refused; it cuts the plan by the time the act has spent
    // (`CoreCalls::act_spent_micros`, whole milliseconds): past it, no read after the first is made and the reply is
    // `partial`. One the caller names, here or in the act's frame (the sooner holds), binds the act to its end where the
    // core holds its reads to it (`CoreCalls::reads_end_by`): the read the core is making stops where it is and gives
    // what it found, no row is counted in tokens, and a reply too late to be with its caller by then says so. Where none
    // is named, the effort's own keeps a further read from being made and cuts nothing else. The deadline keys are not
    // declared yet: today's values stand in code.
    let (effort, deadline) = resolve_effort_and_deadline(asked, args.deadline_ms, keys.effort_default, CALL_DEADLINE_MS, DEFAULT_DEADLINE_MS)
        .map_err(|_| refused(words::INPUT_REFUSED, "a deadline of 0 ms: no read could answer by it; name 1 ms or more, or none for the default"))?;
    let named_deadline = core.reads_end_by(args.deadline_ms);
    let Some(effective_places) =
        effective_places_asked(&args.required_places, &args.inside, cx, &keys)?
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
    // `recall.reader_budget` is `none`: no ranked search, no run, whatever number the caller names (the Owner's
    // Setting says skip). Else the caller's number wins over the Setting's.
    let Some(budget) = keys.reader_tokens(args.reader.as_deref()).map(|budget| args.reader_tokens.unwrap_or(budget)) else {
        return Ok((Reply { mark: Mark::Skipped, why: vec![Why::SkippedByProfile], effort: effort.name().into(), empty: Some(empty_of(EmptyReason::SkippedByReader, None)), ..Reply::default() }, BTreeSet::new()));
    };
    // An entry of `recall.floor` that does not read is told before anything is searched, whatever the plan does.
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
        // Nobody's question goes unanswered because of a plan: where none is named or given, or a program of it did not
        // run or found nothing that holds what was asked for to the letter, the effort's own plan answers the whole ask.
        None => asked.run(plan::of_effort(effort), None)?.ok_or_else(|| refused(words::STEP_NOT_RUN, "the effort's own plan holds a program"))?,
    };
    // That nothing holds it to the letter is what the plan was to find out: no step of it is missing.
    let missing = |ran: &PlanRan| ran.not_run.iter().any(|step| step.word != words::NO_EXACT_HIT);
    if reply.mark == Mark::Full && ran.as_ref().is_some_and(missing) {
        reply.mark = Mark::Degraded;
    }
    // A version is named by the id of the record that holds it.
    let version = ran.as_ref().and_then(|ran| ran.version.as_ref());
    reply.plan_version = version.and_then(|version| Id::from_stored(&version.row.key));
    reply.plan = ran;
    Ok((reply, past_budget))
}

/// The places an ask is held to: those it `named`, else what `recall.inside_default` says, the place of its act or none,
/// which is wherever its asker reads.
pub(super) fn places_asked<'p>(named: &'p [Place], cx: &'p ActContext, keys: &Keys) -> &'p [Place] {
    if named.is_empty() && keys.inside_frame_place {
        return std::slice::from_ref(&cx.place);
    }
    named
}

/// Fail-closed authorization check for explicit `required_places` (strict `All` semantics).
/// Uniform refusal without echoing place IDs and before any Store content reads.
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

/// Effective search places combining opt-in `required_places` with `inside` and `recall.inside_default`.
/// - When `required_places` is empty, preserves `places_asked(inside, cx, keys)` unchanged.
/// - When `required_places` is non-empty and `inside` is empty, uses `required_places` directly
///   (deduplicated) without shrinking via `recall.inside_default = frame_place`.
/// - When both are non-empty, returns their deduplicated pairwise `Place::stricter` intersection,
///   or `Ok(None)` when disjoint.
pub(super) fn effective_places_asked<'p>(
    required_places: &'p [Place],
    inside: &'p [Place],
    cx: &'p ActContext,
    keys: &Keys,
) -> Result<Option<std::borrow::Cow<'p, [Place]>>, Refusal> {
    if required_places.is_empty() {
        return Ok(Some(std::borrow::Cow::Borrowed(places_asked(
            inside, cx, keys,
        ))));
    }
    if inside.is_empty() {
        let mut unique = Vec::with_capacity(required_places.len());
        let mut seen = BTreeSet::new();
        for &place in required_places {
            if seen.insert(place) {
                unique.push(place);
            }
        }
        return Ok(Some(std::borrow::Cow::Owned(unique)));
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
    Ok((!shared.is_empty()).then_some(std::borrow::Cow::Owned(shared)))
}

/// The effort a word asks for.
pub(super) fn asked_effort(word: &str) -> Result<AskedEffort, Refusal> {
    let why = || format!("no effort is named {word:?}: light, medium, high, xhigh, max or call");
    AskedEffort::from_name(word).ok_or_else(|| refused(words::UNKNOWN_EFFORT, why()))
}

/// Whether a row is of this pack's own kinds. A saved plan is how a question is searched and no answer to one: it is a
/// candidate of no ask, whatever read comes to it.
pub(super) fn is_own(row: &Row) -> bool {
    row.kind.is_under(&crate::PACK)
}

/// At most `limit` rows of a read (0: all), none of them this pack's own. A read that came back full with some of its own
/// among them is asked again, twice as deep, so that they take no other row's place in the cut; with none among them the
/// first read is the only one.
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

/// The kinds an ask or a leg names; none: every kind but the containers.
pub(super) fn kinds_asked(named: &[Name]) -> AskedKinds {
    AskedKinds::new((!named.is_empty()).then(|| named.iter().map(|kind| kind.as_str().to_owned()).collect()))
}

/// The kinds a read is told: those named, and messages where they come back as the turns named.
pub(super) fn kinds_read(named: &[Name], asked: &AskedKinds) -> Vec<Name> {
    let mut kinds = named.to_vec();
    if asked.fold_mode() == FoldMode::TurnsOnly {
        kinds.push(Name::new(MESSAGE));
    }
    kinds
}

/// A number of rows under the ceiling of the code (old `MAX_SEARCH_LIMIT`, or the list depth where deeper), and whether
/// the ceiling lowered it: 0 is no cut.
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

/// Whether the act has spent its deadline, in the whole milliseconds the core measures; the first time, the reply
/// names it. A core that measures no time of an act cuts nothing.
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

/// [`is_late`]; the first time it is, the reply names the deadline.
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

/// The ceilings on what an ask names and a leg of its plan may name again.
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

/// The ceiling on the places an ask or a leg names.
pub(super) fn check_places(places: &[Place]) -> Result<(), Refusal> {
    if places.len() > PLACES_AT_MOST {
        return over("the places named", PLACES_AT_MOST);
    }
    Ok(())
}

pub(super) fn over<T>(what: &str, ceiling: usize) -> Result<T, Refusal> {
    Err(refused(words::INPUT_REFUSED, format!("{what} passes the ceiling of {ceiling}")))
}

/// One index read, asked again with twice the limit while it came back full and held fewer distinct results than
/// wanted (the old word read's rule: it asks again, doubled, until enough). Rows of other kinds are passed over
/// before they count, so they never fill the list (#10363); so are those of writers the ask does not name, and the
/// claims the status gate keeps out, which go to `gated`. Messages count as the turns they fold into (`holds_enough`).
/// It stops at the fold cap (`Ask::reads_at_most`); stopped there still short, it names the ceiling in `why`. Past the
/// deadline it is not asked again, and one cut on its way takes no row from the read before.
/// With the rows goes whether the index came back full: it may hold more.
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

/// Whether a read's rows hold `wanted` distinct results once its messages fold into their turns, each message's
/// turn taken from its field `turn` as `fold_into_turns` folds it (old `pipeline/execution/channels/text.rs` 501 to
/// 505 and 555 to 566: "several messages of one turn would otherwise fill it and keep later conversations out").
pub(super) fn holds_enough(kept: &[(RowKey, Row, f32)], wanted: usize, asked: &AskedKinds) -> bool {
    let mut ids: HashMap<RowKey, usize> = HashMap::new();
    let mut id_of = |key: &RowKey| {
        let next = ids.len();
        *ids.entry(key.clone()).or_insert(next)
    };
    let mut folds: HashMap<usize, Folded<usize>> = HashMap::new();
    let rows: Vec<usize> = kept
        .iter()
        .map(|(key, row, _)| {
            let at = id_of(key);
            if row.kind.as_str() == MESSAGE {
                let fold = match turn_of(key, row).filter(|_| asked.admits(TURN)) {
                    Some(turn) => Folded::Turn(id_of(&turn)),
                    None if asked.fold_mode() == FoldMode::TurnsOnly => Folded::Dropped,
                    None => Folded::Itself,
                };
                folds.insert(at, fold);
            }
            at
        })
        .collect();
    rows_holding_distinct_results(&rows, wanted, |at| folds.get(at).copied().unwrap_or(Folded::Itself)).is_some()
}

/// The rows of Memory's three content tables whose clocks meet the window.
/// Every row has the learned clock, its write. Only a claim that names a time it holds and a record that says when it
/// occurred have the occurred clock: so `Occurred` and `Both` read those alone, and `Either` reads what each clock finds.
/// Each read takes up to `TIME_READ_ROWS_AT_MOST` rows of its table in key order; one that fills it names the ceiling
/// in `why`.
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

/// A read of a table by time took as many rows as one may.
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

/// The `limit` rows of a window best by their time, scored as the old read by time scores them: `alpha × proximity +
/// (1 − alpha) × recency`, alpha by the age of the window's end (`proximity_weights`), ties by the distance from the
/// window's middle, then as the vault learned them, then by key. `nothing_else`: no other read found a row, so nothing
/// ranks the records of the window but when each was written; of those that say when they occurred it keeps the first
/// (`as_they_occurred`).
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

/// The `limit` earliest rows of a window: those whose time lies in it, the first of them first. The time of a row is the
/// one it occurred at, where it says one, else its write; a window on the learned clock goes by the write alone. Rows of
/// one moment stand as the vault learned them.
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

/// The rows nearest now inside each of `places` (`None`: wherever the asker reads), for the effort's anchor of now,
/// each with its score by time (a claim's times its decay): the rows written within the anchor's radius
/// (`window_radius`: seven days) and the claims that say they hold within it, of each read the `limit` written last,
/// which are the nearest. A record is not asked for when it occurred: it was written after it did, so its write finds it.
/// At max effort both clocks must meet the anchor, the learned one from the start of time: only the claims that hold
/// within it are read, and the records that occurred within it. The question ranks none of them, so a claim the status
/// gate keeps out, or whose time is over, is left out and named nowhere. Where the ask names `fields` or writers, a read
/// is asked again for twice as many while too few of its rows hold them, up to the ceiling of a read by time, which is
/// then named in `why`, and not past the deadline. With the rows goes whether a read came back full: it may hold more.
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
        // A claim has no fields.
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

/// What the scores of one read by time share, with today's numbers; the clocks and windows in seconds.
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

/// One row's score in a read by time; rows that score alike stand by their write, then by their key. A row that names no
/// time it occurred has the learned clock alone.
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

/// The fields of a record or an entity; none for a row that has none.
pub(super) fn fields_of(key: &RowKey, row: &Row) -> BTreeMap<String, String> {
    if key.table == TABLE_ENTITY {
        return row.read::<EntityBody>().map(|entity| entity.fields).unwrap_or_default();
    }
    if key.table == TABLE_RECORD {
        return row.read::<RecordBody>().map(|record| record.fields).unwrap_or_default();
    }
    BTreeMap::new()
}

/// Whether a row's own fields hold each of `fields` with that very value. A row without one of them does not; where none
/// is named every row does.
pub(super) fn holds_fields(key: &RowKey, row: &Row, fields: &BTreeMap<String, String>) -> bool {
    if fields.is_empty() {
        return true;
    }
    let held = fields_of(key, row);
    fields.iter().all(|(field, value)| held.get(field) == Some(value))
}

/// Puts the records of `order` that say when they occurred in that order, the first of them first, those of one moment
/// as the vault learned them and then by their keys, into the places they hold among themselves. Every other row keeps
/// its place. So a conversation stands as it went, in whatever order it was put. `order` holds numbers of rows, and
/// `row` gives the row of a number.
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

/// A row's two times as a served row carries them: when what it says occurred (the moment a record says; the start of the
/// time a claim holds, or its end where it names no start), and when the vault wrote the version served.
pub(super) fn times_of(key: &RowKey, row: &Row) -> (Option<Moment>, Moment) {
    (
        occurred_of(&key.table, row).and_then(|holds| holds.from.or(holds.until)),
        row.stamp.when,
    )
}

/// The read-side decay of a claim, once, after the blend: closed is zero (a claim whose body does not decode never
/// comes this far: the status gate withheld it); 1 for any other row. A claim whose time is over is closed too, but
/// for a question that `asks_what_held`.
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

/// What the status gate makes of a claim it keeps out.
pub(super) enum Gated {
    /// Not served; its key goes to `cut` with this reason, and of a replaced claim with the key of the one that replaced
    /// it, where it names one.
    Cut(CutWhy, Option<RowKey>),
    /// Its body does not decode: not served, named nowhere and not counted in the reply (the frozen form has no
    /// field for it), and no read fails.
    Unreadable,
}

/// The status gate (old `crates/oneiron/src/pipeline/filters.rs` 23 to 156 and `claim/source_trust.rs`
/// `claim_surfaceable`): a claim the vault no longer believes (replaced or withdrawn) or has not approved is never
/// served. It is judged as each read hands it in, before any floor, blend or limit, so it takes no row's place. A
/// claim whose body does not decode is kept out too, fail-closed as the old gate (`filters.rs` 26 to 28): a row out
/// of the scope fails no read (#10363) and is not served. A row that is no claim passes (`None`).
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

/// A row cut, and the claim that replaced it, where it is a claim that says by which.
pub(super) type CutBy = (Cut, Option<RowKey>);

/// The keys the status gate names in `cut`, with their reasons; a claim it withheld unread is named nowhere.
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

/// A message hit folds into its turn (old `crates/oneiron/src/pipeline/execution/channels/turn_fold.rs`, by
/// `turn_fold`): the turn takes the message's place with the better score on each read; one reply never holds both. A
/// message whose turn the reader is not given, or the kinds, the places, the `fields` or the writers asked do not admit,
/// stands as itself; when the kinds asked name turns and not messages, or no writer asked for wrote it, it comes back as
/// its turn or not at all.
pub(super) fn fold_into_turns(
    asked: &Ask,
    found: &mut BTreeMap<RowKey, Candidate>,
    gated: &mut BTreeMap<RowKey, Gated>,
) {
    let mut keys: Vec<RowKey> = found.keys().cloned().collect();
    let mut place: HashMap<RowKey, usize> = keys.iter().cloned().enumerate().map(|(index, key)| (key, index)).collect();
    let mut turns: HashMap<usize, Row> = HashMap::new();
    let mut folds: HashMap<usize, Folded<usize>> = HashMap::new();
    for index in 0..found.len() {
        let message = &found[&keys[index]].row;
        if message.kind.as_str() != MESSAGE {
            continue;
        }
        let turn = turn_of(&keys[index], message).and_then(|key| {
            let turn = turn_to_fold_into(asked, &key, gated)?;
            Some((key, turn))
        });
        let fold = match turn {
            Some((key, turn)) => {
                let at = *place.entry(key.clone()).or_insert_with(|| {
                    keys.push(key);
                    keys.len() - 1
                });
                turns.entry(at).or_insert(turn);
                Folded::Turn(at)
            }
            None if asked.kinds.fold_mode() == FoldMode::TurnsOnly => Folded::Dropped,
            None if !asked.wants_writer(&keys[index]) => Folded::Dropped,
            None => Folded::Itself,
        };
        folds.insert(index, fold);
    }
    if folds.is_empty() {
        return;
    }
    let mut evidence: HashMap<usize, Vec<(usize, f32)>> = HashMap::new();
    let mut rows = Vec::with_capacity(found.len());
    for (index, c) in found.values().enumerate() {
        evidence.insert(index, c.finds.iter().copied().filter(|(_, score)| *score > 0.0).collect());
        rows.push((index, 0.0));
    }
    fold_messages_into_turns(&mut rows, &mut evidence, |index| folds.get(index).copied().unwrap_or(Folded::Itself));
    let mut before = std::mem::take(found);
    for (index, _) in rows {
        let key = keys[index].clone();
        let mut candidate = match (before.remove(&key), turns.remove(&index)) {
            (Some(candidate), _) => candidate,
            (None, Some(row)) => Candidate::of(row),
            (None, None) => continue,
        };
        for (list, score) in evidence.remove(&index).unwrap_or_default() {
            candidate.find(list, score);
        }
        found.insert(key, candidate);
    }
}

/// The row of the turn at `key`, where a message of it folds into it: the reader is given the turn, and the kinds, the
/// places, the `fields` and the writers asked admit it. The one rule of the fold, which a leg asks too before it hands a
/// message on (`Reading::answers_a_seed` of `arms`, `Ask::wants_find`).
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

/// Cuts the served rows to the reader's budget in o200k_base tokens of their words (the old count,
/// `oneiron-base/src/tokenizer.rs`): critical rows are offered first, then the rest, each in order; a row past what
/// is left goes to `cut` and a later, shorter row may still fit (`budget_cut::select_critical_first`). The kept
/// rows keep their order. It also returns the cut rows each longer than the whole budget on its own.
/// Once late, count bytes instead, as for an already chosen span. A row that fails this
/// conservative bound may still fit on the next step.
fn cut_to_reader_budget_until(
    served: &mut Vec<Served>,
    room: (u64, &mut u64),
    critical: &dyn Fn(&Served) -> bool,
    late: &dyn Fn() -> bool,
) -> (Vec<Cut>, BTreeSet<RowKey>) {
    let mut past_deadline = false;
    cut_by_cost(served, room, critical, |row, left| {
        if left == 0 {
            return row.text.is_empty().then_some(0);
        }
        past_deadline = past_deadline || late();
        if past_deadline {
            let bytes = row.text.len() as u64;
            return (bytes <= left).then_some(bytes);
        }
        Some(tokens_of(row))
    })
}

#[cfg(test)]
pub(super) fn cut_to_reader_budget(
    served: &mut Vec<Served>,
    tokens: u64,
    critical: &dyn Fn(&Served) -> bool,
) -> (Vec<Cut>, BTreeSet<RowKey>) {
    cut_to_reader_budget_until(served, (tokens, &mut { tokens }), critical, &|| false)
}

/// The tokens of a row's words as they stand in it.
fn tokens_of(row: &Served) -> u64 {
    tiktoken_rs::o200k_base_singleton().count_ordinary(&row.text) as u64
}

/// Cuts a row to the part of its words that was said of it, and tells whether that is all of them. `None`: it is no part of
/// them, and the row stays as it was.
pub(super) fn cut_to_span(row: &mut Served, span: Span) -> Option<ServedText> {
    let part = span.of(&row.text)?;
    if part.len() == row.text.len() {
        return Some(ServedText::Whole);
    }
    row.text = part.to_owned();
    Some(ServedText::Passage { whole: reference_of(&row.key) })
}

/// Decide from the admitted row before replacing its words by a span or passage.
pub(super) fn is_critical(key: &RowKey, row: &Row) -> bool {
    if key.table == TABLE_CLAIM {
        return row
            .read::<ClaimBody>()
            .is_some_and(|claim| critical_claim(claim.predicate.as_str(), &claim.value));
    }
    fields_of(key, row)
        .iter()
        .any(|(name, value)| critical_field(name, value))
}

/// What the budget must know about the rows beyond the words being served.
#[derive(Default)]
pub(super) struct BudgetRows {
    pub(super) parts: HashMap<RowKey, ServedText>,
    pub(super) critical: HashSet<RowKey>,
}

impl BudgetRows {
    fn critical(&self, row: &Served) -> bool {
        self.critical.contains(&row.key)
    }
}

/// The served rows cut to the reader's budget (`tokens`; 0: no cut), which counts what is served of them: a row that is
/// one of `parts` as it is, cut to its span before ([`cut_to_span`]); of the others whole rows where `longest` is 0, else
/// a row too long as its passage ([`cut_with_passages`]), of what the rows served before them `left`. What was cut, which
/// of it no step under this budget can serve, and for each row still served whether its text is all of its words.
pub(super) fn serve_in_budget(
    served: &mut Vec<Served>,
    (tokens, left): (u64, &mut u64),
    longest: usize,
    question: &str,
    mut ready: BudgetRows,
    late: &dyn Fn() -> bool,
) -> (Vec<Cut>, BTreeSet<RowKey>, Vec<ServedText>) {
    let mut passages = HashMap::new();
    let (cut, past_budget) = match (longest, tokens) {
        (0, 0) => (Vec::new(), BTreeSet::new()),
        (0, _) => {
            let critical = |row: &Served| ready.critical(row);
            cut_to_reader_budget_until(served, (tokens, left), &critical, late)
        }
        _ => {
            let room = (tokens, left);
            cut_with_passages(served, room, longest, question, &ready, late, &mut passages)
        }
    };
    let whole_or_passage = |row: &mut Served| match passages.remove(&row.key) {
        None => ready.parts.remove(&row.key).unwrap_or(ServedText::Whole),
        Some(passage) => {
            row.text = passage;
            ServedText::Passage { whole: reference_of(&row.key) }
        }
    };
    let texts = served.iter_mut().map(whole_or_passage).collect();
    (cut, past_budget, texts)
}

/// What a reply says of how its rows are served: nothing where each is whole and they are not spread, so that such a
/// reply is the form without its tail.
pub(super) fn said_of(texts: Vec<ServedText>, spread_stretches: Option<u32>) -> Option<ServedAs> {
    let all_whole = texts.iter().all(|text| *text == ServedText::Whole);
    let says = !texts.is_empty() && (spread_stretches.is_some() || !all_whole);
    says.then_some(ServedAs { texts, spread_stretches })
}

/// As in [`cut_to_reader_budget_until`] (`tokens` 0: no budget), but a row longer than `longest`
/// or the whole budget is served as a passage bearing on the question, in `passages` by key. A
/// passage is made only for a row that is then served: one that finds no room for it now is cut with no look at its
/// words, and the next step offers it again. So the only row longer than the whole budget is one of which not one word
/// fits it, and that one is offered whole; or one of `parts`, which is never made shorter than what was said of it.
/// Once it is `late` no further row is counted in tokens: to count the long rows of one reply takes longer than all its
/// reads. Each byte counts for a token then, so a row is served as a shorter passage and never past the budget; one of
/// `parts` that so has no room is offered again by the next step.
fn cut_with_passages(
    served: &mut Vec<Served>,
    (tokens, left): (u64, &mut u64),
    longest: usize,
    question: &str,
    ready: &BudgetRows,
    late: &dyn Fn() -> bool,
    passages: &mut HashMap<RowKey, String>,
) -> (Vec<Cut>, BTreeSet<RowKey>) {
    let budget = if tokens == 0 { u64::MAX } else { tokens };
    let longest = longest.min(usize::try_from(budget).unwrap_or(usize::MAX));
    let asked = LazyCell::new(|| Asked::of(question));
    let critical = |row: &Served| ready.critical(row);
    cut_by_cost(served, (budget, left), &critical, |row, left| {
        let said = ready.parts.contains_key(&row.key);
        // No token is shorter than a byte: with no budget to spend, a row so short is not counted.
        if tokens == 0 && (said || row.text.len() <= longest) {
            return Some(0);
        }
        let late = late();
        if said {
            let bytes = Some(row.text.len() as u64).filter(|bytes| *bytes <= left);
            return if late { bytes } else { Some(tokens_of(row)) };
        }
        let whole = match late {
            true => Some(row.text.len()).filter(|bytes| *bytes <= longest),
            false => tokens_within(&row.text, longest),
        };
        if let Some(cost) = whole {
            return Some(cost as u64);
        }
        if left < longest as u64 {
            return None;
        }
        let (passage, cost) = match late {
            true => asked.passage_in_bytes(&row.text, longest),
            false => asked.passage_of(&row.text, longest),
        };
        if passage.is_empty() {
            return (!late).then(|| tokens_of(row));
        }
        passages.insert(row.key.clone(), passage.to_owned());
        Some(cost as u64)
    })
}

/// The cut of the served rows to what is `left` of `tokens` by the cost of each, told what is left before it; no cost: no
/// room for it now.
fn cut_by_cost(
    served: &mut Vec<Served>,
    (tokens, left): (u64, &mut u64),
    critical: &dyn Fn(&Served) -> bool,
    mut cost_of: impl FnMut(&Served, u64) -> Option<u64>,
) -> (Vec<Cut>, BTreeSet<RowKey>) {
    let before: Vec<RowKey> = served.iter().map(|row| row.key.clone()).collect();
    let mut longer_than_budget = BTreeSet::new();
    select_critical_first(served, critical, |row| {
        let Some(cost) = cost_of(row, *left) else { return false };
        let fits = cost <= *left;
        if fits {
            *left -= cost;
        } else if cost > tokens {
            longer_than_budget.insert(row.key.clone());
        }
        fits
    });
    let kept: HashSet<&RowKey> = served.iter().map(|row| &row.key).collect();
    (before.into_iter().filter(|key| !kept.contains(key)).map(|key| Cut { key, why: CutWhy::ReaderBudget }).collect(), longer_than_budget)
}

/// A served row built from pre-fetched `sources` and `text` so multi-stage runs avoid duplicate
/// `sources_of` lookups and CRDT document folds.
pub(super) fn served_row_with(
    placed: &Placed,
    c: &Candidate,
    lists: &[List],
    sources: SourcesOf,
    text: String,
) -> Served {
    let key = &placed.key;
    let mut parts = Vec::new();
    let raw = [
        (Signal::Words, Read::Words),
        (Signal::Vector, Read::Vector),
        (Signal::Walk, Read::Walk),
    ];
    for (signal, read) in raw {
        let value = c.best(lists, read);
        if value > 0.0 {
            parts.push(Part { signal, value });
        }
    }
    if let Some((relevance, recency)) = placed.signals {
        parts.push(Part { signal: Signal::Fused, value: relevance as f32 });
        parts.push(Part { signal: Signal::Recency, value: recency as f32 });
    }
    parts.push(Part { signal: Signal::Matched, value: if c.matched(lists) { 1.0 } else { 0.0 } });
    let (occurred, learned) = times_of(key, &c.row);
    Served {
        key: key.clone(),
        version: c.row.version(),
        kind: c.row.kind.clone(),
        place: c.row.place,
        sources: sources.shown,
        sources_not_shown: sources.not_shown as u32,
        score: placed.score,
        parts,
        text,
        occurred,
        learned,
    }
}

/// The words of a row of Memory's content tables, as the view gives them. An entity with a
/// document the reader is shown is served with its label and document body (cut to a matching
/// passage by `serve_in_budget` when long, and opened whole by `Step::Expand`); an entity without
/// a document (or whose document is not shown) stays its label.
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
            let cx = ActContext {
                actor: Holder::person(test_id(42)),
                for_whom: Holder::person(test_id(42)),
                place: frame,
                settings: Default::default(),
                at: Moment(1),
                act: test_id(99),
                scope: ScopeValue::nothing(test_id(99), Moment(1)),
            };
            let mut keys = Keys::read(&cx.settings);
            keys.inside_frame_place = inside_frame_place;

            let got = effective_places_asked(&required, &inside, &cx, &keys)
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
