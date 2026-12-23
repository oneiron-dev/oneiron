//! `recall.ask`: one ranked search over the rows the act's view gives (the design's 3.8, steps 1 to 7, as far as
//! the core's reads go today). The word read and the vector read are made apart, so each keeps its own raw score
//! for the floors; from medium effort up the walk of the graph (`walk`) adds the rows linked to the seeds; their lists
//! are blended by the old linear-log blend (`linear_blend`), rows the question did not match go below those it did,
//! and the reply is cut to the rows asked, a row too long to serve whole served as its passage (`passage`).

use super::step::reference_of;
use super::walk::{self, Walk};
use super::{Keys, refused, render};
use crate::effort_plan::{EffortProfile, NowAnchor, plan_reads};
use crate::empty_reply::{DroppedFor, EmptyReason, check_rows_distinct, empty_hint, empty_reason};
use crate::evidence_floors::{ANOMALOUS_REPEAT_RUN, AbstainQuestion, MIN_VECTOR_SCORE_GAP_RATIO, RawScore, ScoreSource, SpaceEvidence, reply_abstains};
use crate::forms::{AskArgs, Clock, Cut, CutWhy, Empty, Mark, ModelStage, Part, Read, ReadMade, Reply, Served, Signal, Why};
use crate::forms::{ServedAs, ServedText, TimeWindow};
use crate::match_rank::{MatchRow, ScorePart, matched_by_question, rank_unmatched_below_matches};
use crate::passage::{Asked, tokens_within};
use crate::reply_presentation::{AskedEffort, CALL_DEADLINE_MS, DEFAULT_DEADLINE_MS, reply_form_from_name, resolve_effort_and_deadline};
use crate::time_score::{ALPHA_BASE, ALPHA_RANGE, ALPHA_TAU_SECS, AnchorClock, DEFAULT_SIGMA_SECS, RECENCY_DECAY_TAU_SECS, RowClocks, TEMPORAL_FLOOR, TimeScoring, fusion_fetch_limit, proximity_weights, scoped_word_read_limit, score_by_time, sort_time_scores};
use crate::time_score::{TimeScore, effective_range_width, window_radius};
use crate::time_spread::spread_over_time;
use crate::budget_cut::select_critical_first;
use crate::turn_fold::{AskedKinds, FoldMode, Folded, MESSAGE, TURN, fold_messages_into_turns, rows_holding_distinct_results};
use crate::words;
use crate::blend_signals::recency;
use crate::linear_blend::{candidates_from_ranked_lists, linear_log_blend};
use core_pack_api::base::Id;
use core_pack_api::base::register::{Name, Refusal};
use crate::claim_decay::{AgingPolicies, access_factor};
use core_pack_api::rows::memory::{
    ApprovalState, BeliefState, ClaimBody, EntityBody, EntityId, Filter, Query, RecordBody,
    TABLE_CLAIM, TABLE_ENTITY, TABLE_RECORD,
};
use core_pack_api::rows::memory::{ByClocks, Seen};
use core_pack_api::rows::scope::{Moment, Place, Window};
use core_pack_api::rows::store::{Row, RowKey, View};
use core_pack_api::{ActContext, CoreCalls};
use std::cell::LazyCell;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

/// Ceilings of the code on what a caller hands in (rule 5: they keep the process alive; they are no policy).
pub const QUESTION_BYTES_AT_MOST: usize = 1 << 20;
pub const VECTOR_DIMENSIONS_AT_MOST: usize = 1 << 16;
pub const KINDS_AT_MOST: usize = 1 << 10;
pub const SEEDS_AT_MOST: usize = 1 << 10;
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

/// One candidate as the blend sees it.
struct Candidate {
    row: Row,
    words: f32,
    vector: f32,
    time: f32,
    /// The walk's weight of the entity the row is or is about; 0 where the walk did not come.
    walk: f32,
}

impl Candidate {
    fn of(row: Row) -> Candidate {
        Candidate { row, words: 0.0, vector: 0.0, time: 0.0, walk: 0.0 }
    }

    /// What each read gave the row.
    fn parts(&self) -> [(ScorePart, f32); 4] {
        [
            (ScorePart::Words, self.words),
            (ScorePart::Vector, self.vector),
            (ScorePart::Time, self.time),
            (ScorePart::Graph, self.walk),
        ]
    }
}

pub fn ask(cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, args: &AskArgs, skip: Option<Skip>) -> Result<Reply, Refusal> {
    ask_with_rows_past_budget(cx, view, core, args, skip).map(|(reply, _)| reply)
}

/// The ask, and the rows of its `cut` each longer than the reader's WHOLE budget (where rows are served as passages, of
/// which not one word fits it): no later step under that budget can serve them. A row cut only because the rows ranked
/// above it filled the budget is not among them.
pub(super) fn ask_with_rows_past_budget(cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, args: &AskArgs, skip: Option<Skip>) -> Result<(Reply, BTreeSet<RowKey>), Refusal> {
    check_ceilings(args)?;
    let keys = Keys::read(&cx.settings);
    let asked = match &args.effort {
        None => None,
        Some(word) => Some(AskedEffort::from_name(word).ok_or_else(|| refused(words::UNKNOWN_EFFORT, format!("no effort is named {word:?}: light, medium, high, xhigh, max or call")))?),
    };
    let form = match &args.form {
        None => None,
        Some(word) => Some(reply_form_from_name(word).ok_or_else(|| refused(words::UNKNOWN_FORM, format!("no form is named {word:?}: {}", crate::reply_presentation::REPLY_FORM_NAMES.join(", "))))?),
    };
    // The deadline is resolved and a zero refused; it cuts the plan by the time the act has spent
    // (`CoreCalls::act_spent_micros`, whole milliseconds): past it, no read after the first is made and the reply is
    // `partial`. The core gives an act no deadline of its own, so a deadline shorter than the first read is met only
    // after it (RANK-N2's other half). The deadline keys are not declared yet: today's values stand in code.
    let (effort, deadline) = resolve_effort_and_deadline(asked, args.deadline_ms, keys.effort_default, CALL_DEADLINE_MS, DEFAULT_DEADLINE_MS)
        .map_err(|_| refused(words::INPUT_REFUSED, "a deadline of 0 ms: no read could answer by it; name 1 ms or more, or none for the default"))?;
    // `recall.reader_budget` is `none`: no ranked search, no run, whatever number the caller names (the Owner's
    // Setting says skip). Else the caller's number wins over the Setting's.
    let Some(tokens) = keys.reader_tokens(args.reader.as_deref()).map(|budget| args.reader_tokens.unwrap_or(budget)) else {
        return Ok((Reply { mark: Mark::Skipped, why: vec![Why::SkippedByProfile], effort: effort.name().into(), empty: Some(empty_of(EmptyReason::SkippedByReader, None)), ..Reply::default() }, BTreeSet::new()));
    };
    // The caller's rows under the ceiling of the code (old `MAX_SEARCH_LIMIT`, or the list depth where deeper): 0 (no
    // cut) and a number past it serve at most the ceiling, and a reply that meets it says so.
    let requested = args.rows.unwrap_or(keys.rows_default) as usize;
    let rows_wanted = scoped_word_read_limit(if requested == 0 { usize::MAX } else { requested }, keys.list_depth);
    let rows_lowered = requested == 0 || requested > rows_wanted;
    // `recall.effort.profiles` is not declared: today's table stands in code. Of its numbers `walk_depth` alone changes
    // a read the body makes today.
    let profile = EffortProfile::today(effort);
    let now_secs = cx.at.0 / 1000;
    let plan = plan_reads(effort, profile, args.window.is_some(), now_secs, rows_wanted);

    let mut why = Vec::new();
    let mut reads = Vec::new();
    let mut found: BTreeMap<RowKey, Candidate> = BTreeMap::new();
    // The claims the status gate kept out of every read, each with its reason (`status_gate`).
    let mut gated: BTreeMap<RowKey, Gated> = BTreeMap::new();
    // The kinds asked (old `memory/recall/selection.rs`): a list that names turns and not messages also reads
    // messages, to come back as their turns.
    let asked_kinds = AskedKinds::new((!args.kinds.is_empty()).then(|| args.kinds.iter().map(|kind| kind.as_str().to_owned()).collect()));
    let wants = |row: &Row| asked_kinds.admits(row.kind.as_str());
    let mut filter_kinds = args.kinds.clone();
    if asked_kinds.fold_mode() == FoldMode::TurnsOnly {
        filter_kinds.push(core_pack_api::base::register::Name::new(MESSAGE));
    }
    // A step's rows already served are read again to be passed over: the read stays under the same ceiling.
    let passed_over = skip.map(|s| s.0).unwrap_or_default();
    let read_wanted = rows_wanted.saturating_add(passed_over.len());
    let limit = fusion_fetch_limit(scoped_word_read_limit(read_wanted, keys.list_depth), keys.list_depth);
    // Rows to spread over time are read as many times as deep as there are stretches, up to the fold cap: the rows of
    // one crowded stretch do not fill a read alone.
    let spread = args.spread_stretches.filter(|stretches| *stretches > 0);
    let deeper = spread.map_or(1, |most| (most as usize).min(PER_SCAN_CAP_FACTOR));
    let limit = scoped_word_read_limit(limit.saturating_mul(deeper), keys.list_depth);
    // The word read's best rows, as many as the reply may serve: what the walk starts from when the caller names no
    // seed. The rows a Continue passes over stay among them, so it walks from the rows its ask walked from.
    let mut best: Vec<RowKey> = Vec::new();

    // (2) The first reads: words, then the vector, each asked again doubled while the kinds asked for left too few.
    let question = args.question.trim();
    if !question.is_empty() {
        let hits = read_until_enough(core, view, Query { words: Some(question.to_owned()), limit, ..Query::default() }, read_wanted, (&asked_kinds, &wants), &mut gated, (Read::Words, &mut why));
        reads.push(ReadMade { read: Read::Words, hits: hits.len() as u32 });
        if plan.seed_walk_depth.is_some() && args.seeds.is_empty() {
            best.extend(hits.iter().take(rows_wanted).map(|((key, _), _)| key.clone()));
        }
        for (row, score) in hits {
            found.entry(row.0).or_insert_with(|| Candidate::of(row.1)).words = score;
        }
    }
    // A caller that hands no vector has its question embedded by the vault's own embedder, where one is bound. The
    // wait for it takes at most half of what the deadline leaves, so that the reads after it have their time.
    let embedded = match &args.vector {
        None if !question.is_empty() => core.question_vector(question, millis_left(core, deadline) / 2),
        _ => None,
    };
    let (vector, vector_space) = match embedded {
        Some((vector, space)) => (Some(vector), Some(space)),
        None => (args.vector.clone(), args.vector_space),
    };
    let has_vector = vector.is_some();
    if let Some(vector) = vector
        && (reads.is_empty() || !past_deadline(core, deadline, &mut why))
    {
        let query = Query { vector: Some(vector), vector_space, limit, ..Query::default() };
        let hits = read_until_enough(core, view, query, read_wanted, (&asked_kinds, &wants), &mut gated, (Read::Vector, &mut why));
        reads.push(ReadMade { read: Read::Vector, hits: hits.len() as u32 });
        for (row, score) in hits {
            found.entry(row.0).or_insert_with(|| Candidate::of(row.1)).vector = score;
        }
    }
    // (3) The read by time: the rows whose clocks meet the window the caller named. With none named, the effort's
    // anchor of now is read after the floors, once the room the matches leave is known.
    let mut time_is_question = false;
    let cut_by_deadline = !reads.is_empty() && past_deadline(core, deadline, &mut why);
    if let Some(window) = args.window.filter(|_| !cut_by_deadline) {
        time_is_question = true;
        let hits = read_by_window(
            core,
            view,
            window,
            cx.at.0,
            &filter_kinds,
            &wants,
            limit,
            &mut gated,
            &mut why,
        );
        reads.push(ReadMade {
            read: Read::Time,
            hits: hits.len() as u32,
        });
        for (key, row, score) in hits {
            found
                .entry(key)
                .or_insert_with(|| Candidate::of(row))
                .time = score;
        }
    }
    // The walk of the graph (medium and up), as many links deep as the effort's profile says.
    if let Some(links) = plan.seed_walk_depth
        && (reads.is_empty() || !past_deadline(core, deadline, &mut why))
    {
        let filter = Filter { kinds: filter_kinds.clone(), ..Filter::default() };
        let seeds = walk::seeds(core, view, &args.seeds, best);
        let walk = Walk { links, filter, wants: &wants, limit };
        let hits = walk.rows_from(core, view, &seeds, &mut gated, &mut why);
        reads.push(ReadMade { read: Read::Walk, hits: hits.len() as u32 });
        for (key, row, weight) in hits {
            found.entry(key).or_insert_with(|| Candidate::of(row)).walk = weight;
        }
    }
    // No model stage is started: a nested call that refuses where it would be held is not in the core (G41), so
    // a stage that could ask is not started (CHOICE[RANK-1]: a ranked search does not wait for a person).
    if plan.rerank_block.is_some() {
        why.push(Why::StageNotStarted { stage: ModelStage::Rerank, why: "a call that would not wait for an ask is not in the core (G41)".into() });
    }

    // A message hit folds into its turn before the floors and the blend, so one reply never holds both.
    fold_into_turns(core, view, &mut found, &asked_kinds, &mut gated);

    // (6, first) The floors, before any blend: a malformed question, or vector scores all under their floors with
    // no word hit, abstain. A row found only by the vector under its weak floor is withheld and counted.
    // Old `reply_abstains`, whole: each candidate's raw scores by the read that gave them, the question's text
    // checked first, the floors of the question's space keyed by kind where the key names that space.
    let space = vector_space.map(|id| id.to_hex()).unwrap_or_default();
    let candidates: Vec<RowKey> = found.keys().cloned().collect();
    let raw_scores: HashMap<RowKey, Vec<RawScore>> = found
        .iter()
        .map(|(key, c)| {
            let reads = [(ScoreSource::Words, c.words), (ScoreSource::Vector, c.vector)];
            (key.clone(), reads.into_iter().filter(|(_, score)| *score > 0.0).map(|(source, score)| RawScore { source, score }).collect())
        })
        .collect();
    let abstain_question = AbstainQuestion {
        text: (!question.is_empty()).then_some(question),
        has_vector,
        space: &space,
        anomalous_repeat_run: ANOMALOUS_REPEAT_RUN,
        min_gap_ratio: MIN_VECTOR_SCORE_GAP_RATIO,
    };
    let kinds_of: HashMap<&RowKey, &str> = found.iter().map(|(key, c)| (key, c.row.kind.as_str())).collect();
    if reply_abstains(&candidates, &raw_scores, &SpaceEvidence::default(), abstain_question, &keys.floors, |key| kinds_of.get(key).copied()) {
        let cut = cut_of_the_gate(gated);
        // A ceiling a read met is named after the reason of the mark.
        let why = std::iter::once(Why::NoEvidence).chain(why.into_iter().filter(|why| matches!(why, Why::ReadCeiling { .. }))).collect();
        return Ok((Reply { mark: Mark::Abstained, why, effort: effort.name().into(), reads, cut, run: None, empty: Some(empty_of(EmptyReason::BelowThreshold, None)), ..Reply::default() }, BTreeSet::new()));
    }
    let mut withheld = 0_u32;
    found.retain(|_, c| {
        let floor = keys.floors.resolve(&space, Some(c.row.kind.as_str())).floor;
        let weak = c.words <= 0.0 && c.time <= 0.0 && c.vector < floor;
        // A row the walk came to stays by its links; a vector score under the floor is no evidence there either, so
        // the question did not match the row.
        if weak && c.walk > 0.0 {
            c.vector = 0.0;
            return true;
        }
        withheld += u32::from(weak);
        !weak
    });
    let matched = |c: &Candidate| matched_by_question(&c.parts(), time_is_question);

    // (3, with no window named) The effort's anchor of now: the rows nearest now take the room the rows found leave,
    // below every one of them, from the worlds the matches stand in: which rows they are does not hang on where the ask
    // is made from. A question that nothing more matches is not answered with them, whatever the walk found; an ask that
    // names no question and no seed to walk from is, from every world.
    let left = found
        .keys()
        .filter(|key| !passed_over.contains(*key))
        .count();
    let room = rows_wanted.saturating_sub(left);
    let mut matches = found.iter().filter(|(_, c)| matched(c));
    let worlds: BTreeSet<_> = matches.clone().map(|(_, c)| c.row.place.world).collect();
    let more_match = matches.any(|(key, _)| !passed_over.contains(key));
    let seeded = plan.seed_walk_depth.is_some() && !args.seeds.is_empty();
    let question_named = !question.is_empty() || args.vector.is_some() || seeded;
    let mut near: Vec<(RowKey, Candidate)> = Vec::new();
    if let Some(anchor) = plan.now_anchor
        && room > 0
        && (more_match || !question_named)
        && (reads.is_empty() || !past_deadline(core, deadline, &mut why))
    {
        let mut places: Vec<Option<Place>> = worlds
            .into_iter()
            .map(|world| Some(Place::whole_world(world)))
            .collect();
        if places.is_empty() {
            places.push(None);
        }
        let mut hits = read_near_now(
            core,
            view,
            anchor,
            &places,
            &filter_kinds,
            read_wanted,
            &keys.aging,
        );
        hits.retain(|_, c| wants(&c.row));
        reads.push(ReadMade {
            read: Read::Time,
            hits: hits.len() as u32,
        });
        fold_into_turns(core, view, &mut hits, &asked_kinds, &mut BTreeMap::new());
        near = hits
            .into_iter()
            .filter(|(key, _)| !found.contains_key(key) && !passed_over.contains(key))
            .collect();
        // Equal scores (a second is one moment to them): the last written first.
        near.sort_by(|(_, a), (_, b)| {
            b.time
                .total_cmp(&a.time)
                .then_with(|| b.row.stamp.when.cmp(&a.row.stamp.when))
        });
        near.truncate(room);
    }

    // (4) The blend (old `oneiron-retrieval` `fusion.rs`, `linear_blend`): each read's list z-scored against its own
    // top `recall.fusion.list_depth` rows, a row a list missed at that list's lowest z; recency by the kind's
    // half-life as one of the four modulators; the weights of `recall.blend.w`; a claim's access factor by its aging
    // class (`claim_decay`, `recall.decay.access`). Salience, confidence and gravity stay neutral (NOTES.md).
    let mut lists: Vec<Vec<(&RowKey, f32)>> = [|c: &Candidate| c.words, |c: &Candidate| c.vector, |c: &Candidate| c.time]
        .iter()
        .map(|score_of| found.iter().map(|(key, c)| (key, score_of(c))).filter(|(_, score)| *score > 0.0).collect())
        .collect();
    // The walk's list holds the rows the question did not match: the walk orders those among themselves and never
    // the matches. A match the walk did not come to (a record has no entity, a seed is no find) would take the
    // list's lowest z and sink below a weaker match that has links.
    let linked = found.iter().filter(|(_, c)| c.walk > 0.0 && !matched(c));
    lists.push(linked.map(|(key, c)| (key, c.walk)).collect());
    let recency_of = |row: &Row| {
        let half_life = keys.half_life_days(row.kind.as_str());
        recency(now_secs, row.stamp.when.0 / 1000, half_life)
    };
    // A window on the clock of when a thing happened asks for what held then: that its time is over closes no claim.
    let asks_what_held = args
        .window
        .is_some_and(|window| window.clock != Clock::Learned);
    let mut inputs = candidates_from_ranked_lists(&lists, &[], keys.list_depth);
    for input in &mut inputs {
        let row = &found[input.id].row;
        input.recency = recency_of(row);
        input.access_factor = decay_of(input.id, row, asks_what_held, now_secs, &keys.aging);
    }
    let relevance: HashMap<&RowKey, (f64, f64)> = inputs.iter().map(|input| (input.id, (input.relevance, input.recency))).collect();
    let blended = linear_log_blend(&inputs, keys.blend_weights);
    let mut ranked: Vec<(RowKey, &Candidate, (f64, f64), f32)> = blended
        .into_iter()
        .map(|(key, score)| (key.clone(), &found[key], relevance[key], score))
        .collect();
    // The rows nearest now stand beside the blend, by their time alone: they move no score of a row found, and none of
    // them scores above one.
    let considered = ranked.len();
    let lowest = ranked
        .iter()
        .map(|(_, _, _, score)| *score)
        .fold(f32::INFINITY, f32::min);
    ranked.extend(near.iter().map(|(key, c)| {
        let signals = (0.0, recency_of(&c.row));
        (key.clone(), c, signals, c.time.min(lowest))
    }));
    // Rows the question did not match rank below those it did (FIX 22182), while the order is the blend's.
    let mut order: Vec<MatchRow<usize>> = ranked
        .iter()
        .enumerate()
        .map(|(index, (_, c, _, score))| MatchRow {
            row: index,
            score: *score,
            matched: matched(c),
            named_entity: false,
        })
        .collect();
    rank_unmatched_below_matches(&mut order, true);

    // The spread over time, on the caller's word only. The rows a step passes over had their turns.
    let spread = spread.map(|most| spread_matches(&mut order, &ranked, args.window, most));

    // (6) Rows and references agree: each key is served once.
    let keys_in_order: Vec<&RowKey> = order.iter().map(|m| &ranked[m.row].0).collect();
    check_rows_distinct(keys_in_order.iter()).map_err(|_| refused(words::INPUT_REFUSED, "a row was ranked twice"))?;

    // (7) The cut to the rows asked (passing over those a step already served), and the reply.
    let mut served = Vec::new();
    let mut cut = cut_of_the_gate(gated);
    for m in order.iter() {
        let (key, c, signals, _) = &ranked[m.row];
        if passed_over.contains(key) {
            continue;
        }
        if served.len() >= rows_wanted && rows_wanted != 0 {
            cut.push(Cut { key: key.clone(), why: CutWhy::Rows });
            continue;
        }
        served.push(served_row(core, view, key, c, *signals, m));
    }
    // The reader's budget in o200k_base tokens (0: no cut), critical rows offered first. A budget that cut every
    // row served none of those that matched: the reply is `degraded`, empty for `filter_matched_none` with the ported
    // hint for a budget cut, and names each row in `cut`; the frozen form has no Why value of its own for it.
    let mut dropped = None;
    let longest = keys.passage_tokens;
    let (budget_cut, past_budget, texts) =
        serve_in_budget(&mut served, tokens, longest, question);
    if served.is_empty() && !budget_cut.is_empty() {
        dropped = Some(DroppedFor::TokenBudget);
    }
    cut.extend(budget_cut);
    if rows_lowered && considered >= passed_over.len().saturating_add(rows_wanted) {
        why.push(Why::RowsCeiling { at_most: rows_wanted as u32 });
    }
    let empty =
        empty_reason(!served.is_empty(), None, order.len()).map(|reason| empty_of(reason, dropped));
    let mark = match () {
        _ if why.iter().any(|why| matches!(why, Why::Deadline { .. })) => Mark::Partial,
        _ if why.is_empty() && dropped.is_none() => Mark::Full,
        _ => Mark::Degraded,
    };
    let text = form.map(|form| render::rows_in_form(form, &served, &texts)).transpose()?;
    let served_as = said_of(texts, spread);
    Ok((Reply { mark, why, effort: effort.name().into(), rows: served, cut, withheld_by_floor: withheld, empty, reads, run: None, text, handle: None, served_as }, past_budget))
}

/// Spreads the ranked rows that match over time (`time_spread`): each stretch gives its best in its turn. The rows below
/// them stay there; where none matches, all take turns. Over how many stretches.
fn spread_matches(
    order: &mut Vec<MatchRow<usize>>,
    ranked: &[(RowKey, &Candidate, (f64, f64), f32)],
    window: Option<TimeWindow>,
    most: u32,
) -> u32 {
    let matching = order.partition_point(|m| m.matched);
    let below = order.split_off(if matching == 0 { order.len() } else { matching });
    let clocks = |m: &MatchRow<usize>| {
        let (key, c, _, _) = &ranked[m.row];
        (occurred(key, &c.row), c.row.stamp.when)
    };
    let clocks: Vec<_> = order.iter().map(clocks).collect();
    let (turns, stretches) = spread_over_time(&clocks, window, most);
    *order = turns.into_iter().map(|row| order[row]).chain(below).collect();
    stretches
}

/// What the act has left of its deadline, in milliseconds: with none no bound, and the whole of it under a core that
/// measures no time.
fn millis_left(core: &dyn CoreCalls, deadline: Option<u64>) -> u64 {
    let Some(deadline_ms) = deadline else { return u64::MAX };
    deadline_ms.saturating_sub(core.act_spent_micros().unwrap_or(0) / 1_000)
}

/// Whether the act has spent its deadline, in the whole milliseconds the core measures; the first time, the reply
/// names it. A core that measures no time of an act cuts nothing.
fn past_deadline(core: &dyn CoreCalls, deadline: Option<u64>, why: &mut Vec<Why>) -> bool {
    let Some(deadline_ms) = deadline else { return false };
    let past = core.act_spent_micros().is_ok_and(|spent| spent / 1_000 >= deadline_ms);
    let named = Why::Deadline { deadline_ms };
    if past && !why.contains(&named) {
        why.push(named);
    }
    past
}

fn check_ceilings(args: &AskArgs) -> Result<(), Refusal> {
    let over = |what: &str, ceiling: usize| Err(refused(words::INPUT_REFUSED, format!("{what} passes the ceiling of {ceiling}")));
    if args.question.len() > QUESTION_BYTES_AT_MOST {
        return over("the question's bytes", QUESTION_BYTES_AT_MOST);
    }
    if args.vector.as_ref().is_some_and(|v| v.len() > VECTOR_DIMENSIONS_AT_MOST) {
        return over("the vector's dimensions", VECTOR_DIMENSIONS_AT_MOST);
    }
    if args.kinds.len() > KINDS_AT_MOST {
        return over("the kinds named", KINDS_AT_MOST);
    }
    if args.seeds.len() > SEEDS_AT_MOST {
        return over("the seeds named", SEEDS_AT_MOST);
    }
    Ok(())
}

/// One index read, asked again with twice the limit while it came back full and held fewer distinct results than
/// wanted (the old word read's rule: it asks again, doubled, until enough). Rows of other kinds are passed over
/// before they count, so they never fill the list (#10363); so are the claims the status gate keeps out, which go to
/// `gated`. Messages count as the turns they fold into (`holds_enough`).
/// It stops at the fold cap (its first limit times `PER_SCAN_CAP_FACTOR`); stopped there still short, it names the
/// ceiling in `why`.
fn read_until_enough(core: &dyn CoreCalls, view: &dyn View, mut query: Query, wanted: usize, (asked, wants): (&AskedKinds, &dyn Fn(&Row) -> bool), gated: &mut BTreeMap<RowKey, Gated>, (read, why): (Read, &mut Vec<Why>)) -> Vec<((RowKey, Row), f32)> {
    let fold_cap = query.limit.saturating_mul(PER_SCAN_CAP_FACTOR);
    loop {
        let found = core.memory().plain_search(view, &query);
        let full = query.limit != 0 && found.len() >= query.limit;
        let kept: Vec<((RowKey, Row), f32)> = found.into_iter().filter(|f| wants(&f.row)).filter(|f| passes_status_gate(&f.hit.row, &f.row, gated)).map(|f| ((f.hit.row, f.row), f.hit.score)).collect();
        if !full || holds_enough(&kept, wanted, asked) {
            return kept;
        }
        if query.limit >= fold_cap {
            why.push(Why::ReadCeiling { read, at_most: u32::try_from(query.limit).unwrap_or(u32::MAX) });
            return kept;
        }
        query.limit = query.limit.saturating_mul(2).min(fold_cap);
    }
}

/// Whether a read's rows hold `wanted` distinct results once its messages fold into their turns, each message's
/// turn taken from its field `turn` as `fold_into_turns` folds it (old `pipeline/execution/channels/text.rs` 501 to
/// 505 and 555 to 566: "several messages of one turn would otherwise fill it and keep later conversations out").
fn holds_enough(kept: &[((RowKey, Row), f32)], wanted: usize, asked: &AskedKinds) -> bool {
    let mut ids: HashMap<RowKey, usize> = HashMap::new();
    let mut id_of = |key: &RowKey| {
        let next = ids.len();
        *ids.entry(key.clone()).or_insert(next)
    };
    let mut folds: HashMap<usize, Folded<usize>> = HashMap::new();
    let rows: Vec<usize> = kept
        .iter()
        .map(|((key, row), _)| {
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

/// The rows of Memory's three content tables whose clocks meet the window, scored as the old read by time scores
/// them: `alpha × proximity + (1 − alpha) × recency`, alpha by the age of the window's end (`proximity_weights`), ties
/// by the distance from the window's middle, then by key; the best `limit` are kept.
/// Every row has the learned clock, its write. Only a claim that names a time it holds has the occurred clock: so
/// `Occurred` and `Both` read claims alone, and `Either` reads what each clock finds.
/// Each read takes up to `TIME_READ_ROWS_AT_MOST` rows of its table in key order; one that fills it names the ceiling
/// in `why`.
fn read_by_window(
    core: &dyn CoreCalls,
    view: &dyn View,
    window: TimeWindow,
    now_ms: u64,
    kinds: &[Name],
    wants: &dyn Fn(&Row) -> bool,
    limit: usize,
    gated: &mut BTreeMap<RowKey, Gated>,
    why: &mut Vec<Why>,
) -> Vec<(RowKey, Row, f32)> {
    let asked = Window {
        from: window.from_ms.map(Moment),
        until: window.until_ms.map(Moment),
    };
    let by_write = [TABLE_RECORD, TABLE_ENTITY, TABLE_CLAIM].map(|table| (table, asked, None));
    let by_hold = |written: Window| (TABLE_CLAIM, written, Some(asked));
    let (clock, reads) = match window.clock {
        Clock::Learned => (AnchorClock::Learned, by_write.to_vec()),
        Clock::Occurred => (AnchorClock::Occurred, vec![by_hold(Window::ALWAYS)]),
        Clock::Both => (AnchorClock::Both, vec![by_hold(asked)]),
        Clock::Either => (
            AnchorClock::Either,
            by_write
                .into_iter()
                .chain([by_hold(Window::ALWAYS)])
                .collect(),
        ),
    };
    let now = now_ms / 1000;
    let anchor = (
        window.from_ms.unwrap_or(0) / 1000,
        window.until_ms.map_or(now, |until| until / 1000),
    );
    let scoring = time_scoring(clock, anchor, anchor, DEFAULT_SIGMA_SECS, now);
    let mut rows: BTreeMap<RowKey, Row> = BTreeMap::new();
    for (table, written, holds) in reads {
        let filter = Filter {
            kinds: kinds.to_vec(),
            inside: None,
            written,
        };
        let read = match holds {
            None => core
                .memory()
                .read_rows(view, &table, &filter, TIME_READ_ROWS_AT_MOST),
            Some(_) => core.memory().read_by_clocks(
                view,
                &table,
                &filter,
                &ByClocks {
                    holds,
                    last_written_first: false,
                },
                TIME_READ_ROWS_AT_MOST,
            ),
        };
        let ceiling = Why::ReadCeiling { read: Read::Time, at_most: TIME_READ_ROWS_AT_MOST as u32 };
        if read.len() >= TIME_READ_ROWS_AT_MOST && !why.contains(&ceiling) {
            why.push(ceiling);
        }
        let kept = read
            .into_iter()
            .filter(|seen| wants(&seen.row) && passes_status_gate(&seen.key, &seen.row, gated));
        rows.extend(kept.map(|seen| (seen.key, seen.row)));
    }
    let mut scores: Vec<TimeScore<RowKey>> = rows
        .iter()
        .map(|(key, row)| time_score(key, row, &scoring))
        .collect();
    sort_time_scores(&mut scores);
    scores.truncate(limit);
    scores.into_iter().filter_map(|scored| rows.remove(&scored.row).map(|row| (scored.row, row, scored.score))).collect()
}

/// The rows nearest now inside each of `places` (`None`: wherever the asker reads), for the effort's anchor of now,
/// each with its score by time (a claim's times its decay): the rows written within the anchor's radius
/// (`window_radius`: seven days) and the claims that say they hold within it, of each read the `limit` written last,
/// which are the nearest. At max effort both clocks must meet the anchor, the learned one from the start of time: only
/// the claims that hold within it are read. The question ranks none of them, so a claim the status gate keeps out, or
/// whose time is over, is left out and named nowhere.
fn read_near_now(
    core: &dyn CoreCalls,
    view: &dyn View,
    anchor: NowAnchor,
    places: &[Option<Place>],
    kinds: &[Name],
    limit: usize,
    aging: &AgingPolicies,
) -> BTreeMap<RowKey, Candidate> {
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
    let last_written = |inside, table: Name, written: Window, holds: Option<Window>| {
        let filter = Filter {
            kinds: kinds.to_vec(),
            inside,
            written,
        };
        core.memory().read_by_clocks(
            view,
            &table,
            &filter,
            &ByClocks {
                holds,
                last_written_first: true,
            },
            limit,
        )
    };
    let mut seen = Vec::new();
    for &inside in places {
        let always = Window::ALWAYS;
        seen.extend(last_written(inside, TABLE_CLAIM, always, Some(near)));
        if clock == AnchorClock::Either {
            for table in [TABLE_RECORD, TABLE_ENTITY, TABLE_CLAIM] {
                seen.extend(last_written(inside, table, near, None));
            }
        }
    }
    let scoring = time_scoring(clock, (at, at), learned, sigma, at);
    seen.into_iter()
        .filter(|seen| status_gate(&seen.key, &seen.row).is_none())
        .map(|Seen { key, row }| {
            let time =
                time_score(&key, &row, &scoring).score * decay_of(&key, &row, false, at, aging);
            (
                key,
                Candidate {
                    time,
                    ..Candidate::of(row)
                },
            )
        })
        .filter(|(_, c)| c.time > 0.0)
        .collect()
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

/// One row's score in a read by time. A row that names no time it occurred has the learned clock alone.
fn time_score(key: &RowKey, row: &Row, scoring: &TimeScoring) -> TimeScore<RowKey> {
    let learned_at = row.stamp.when.0 / 1000;
    let Some(holds) = occurred(key, row) else {
        let clocks = RowClocks {
            occurred_start: learned_at,
            occurred_end: learned_at,
            learned_at,
        };
        return score_by_time(
            key.clone(),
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
        key.clone(),
        RowClocks {
            occurred_start,
            occurred_end,
            learned_at,
        },
        scoring,
    )
}

/// The occurred clock of a row: the time a claim says it holds. `None` for a claim that names none and for a row that
/// is no claim.
fn occurred(key: &RowKey, row: &Row) -> Option<Window> {
    (key.table == TABLE_CLAIM)
        .then(|| row.read::<ClaimBody>())??
        .dated()
}

/// A row's two times as a served row carries them: when what it says occurred (the start of the time a claim holds, or
/// its end where it names no start), and when the vault wrote the version served.
pub(super) fn times_of(key: &RowKey, row: &Row) -> (Option<Moment>, Moment) {
    (
        occurred(key, row).and_then(|holds| holds.from.or(holds.until)),
        row.stamp.when,
    )
}

/// The read-side decay of a claim, once, after the blend: closed is zero (a claim whose body does not decode never
/// comes this far: the status gate withheld it); 1 for any other row. A claim whose time is over is closed too, but
/// for a question that `asks_what_held`.
fn decay_of(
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
#[derive(Clone, Copy)]
pub(super) enum Gated {
    /// Not served; its key goes to `cut` with this reason.
    Cut(CutWhy),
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
        (BeliefState::Replaced, _) => Some(Gated::Cut(CutWhy::Replaced)),
        (BeliefState::Withdrawn, _) => Some(Gated::Cut(CutWhy::Withdrawn)),
        (BeliefState::Believed, ApprovalState::Approved) => None,
        (BeliefState::Believed, _) => Some(Gated::Cut(CutWhy::NotApproved)),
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

/// The keys the status gate names in `cut`, with their reasons; a claim it withheld unread is named nowhere.
pub(super) fn cut_of_the_gate(gated: BTreeMap<RowKey, Gated>) -> Vec<Cut> {
    gated
        .into_iter()
        .filter_map(|(key, gate)| match gate {
            Gated::Cut(why) => Some(Cut { key, why }),
            Gated::Unreadable => None,
        })
        .collect()
}

/// A message hit folds into its turn (old `crates/oneiron/src/pipeline/execution/channels/turn_fold.rs`, by
/// `turn_fold`): the turn takes the message's place with the better score on each read; one reply never holds both. A
/// message whose turn the reader is not given, or the kinds asked do not admit, stands as itself; when the kinds asked
/// name turns and not messages, it comes back as its turn or not at all.
fn fold_into_turns(core: &dyn CoreCalls, view: &dyn View, found: &mut BTreeMap<RowKey, Candidate>, asked: &AskedKinds, gated: &mut BTreeMap<RowKey, Gated>) {
    let mut keys: Vec<RowKey> = found.keys().cloned().collect();
    let mut place: HashMap<RowKey, usize> = keys.iter().cloned().enumerate().map(|(index, key)| (key, index)).collect();
    let mut turns: HashMap<usize, Row> = HashMap::new();
    let mut folds: HashMap<usize, Folded<usize>> = HashMap::new();
    for index in 0..found.len() {
        let message = &found[&keys[index]].row;
        if message.kind.as_str() != MESSAGE {
            continue;
        }
        let turn = turn_of(&keys[index], message)
            .and_then(|key| core.memory().read_row(view, &key).map(|turn| (key, turn)))
            .filter(|(key, turn)| turn.kind.as_str() == TURN && asked.admits(TURN) && passes_status_gate(key, turn, gated));
        let fold = match turn {
            Some((key, turn)) => {
                let at = *place.entry(key.clone()).or_insert_with(|| {
                    keys.push(key);
                    keys.len() - 1
                });
                turns.entry(at).or_insert(turn);
                Folded::Turn(at)
            }
            None if asked.fold_mode() == FoldMode::TurnsOnly => Folded::Dropped,
            None => Folded::Itself,
        };
        folds.insert(index, fold);
    }
    if folds.is_empty() {
        return;
    }
    let mut evidence: HashMap<usize, Vec<(ScorePart, f32)>> = HashMap::new();
    let mut rows = Vec::with_capacity(found.len());
    for (index, c) in found.values().enumerate() {
        evidence.insert(index, c.parts().into_iter().filter(|(_, score)| *score > 0.0).collect());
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
        for (part, score) in evidence.remove(&index).unwrap_or_default() {
            match part {
                ScorePart::Words => candidate.words = score,
                ScorePart::Vector => candidate.vector = score,
                ScorePart::Time => candidate.time = score,
                ScorePart::Graph => candidate.walk = score,
                _ => {}
            }
        }
        found.insert(key, candidate);
    }
}

/// The turn of a message: its field `turn`, the turn's key bytes in lowercase hex (NAMES[talk]).
fn turn_of(key: &RowKey, row: &Row) -> Option<RowKey> {
    let fields = if key.table == TABLE_ENTITY { row.read::<EntityBody>()?.fields } else { row.read::<RecordBody>()?.fields };
    Some(RowKey::new(TABLE_ENTITY, core_pack_api::base::hex::decode_vec(fields.get("turn")?)?))
}

/// Whether a served row is critical, offered first to the reader's budget (old `pipeline/criticality.rs`, FIX 9760:
/// a claim whose predicate the vault's policy names critical). No read of the core answers it today (a claim's stake
/// is not stored on it, RANK-N3): every row is ordinary until then.
fn is_critical(_row: &Served) -> bool {
    false
}

/// Cuts the served rows to the reader's budget in o200k_base tokens of their words (the old count,
/// `oneiron-base/src/tokenizer.rs`): critical rows are offered first, then the rest, each in order; a row past what
/// is left goes to `cut` and a later, shorter row may still fit (`budget_cut::select_critical_first`). The kept
/// rows keep their order. It also returns the cut rows each longer than the whole budget on its own.
pub(super) fn cut_to_reader_budget(served: &mut Vec<Served>, tokens: u64, critical: &dyn Fn(&Served) -> bool) -> (Vec<Cut>, BTreeSet<RowKey>) {
    cut_by_cost(served, tokens, critical, |row, _| Some(tokens_of(row)))
}

/// The tokens of a row's whole words.
fn tokens_of(row: &Served) -> u64 {
    tiktoken_rs::o200k_base_singleton().count_ordinary(&row.text) as u64
}

/// The served rows cut to the reader's budget (`tokens`; 0: no cut), which counts what is served of them: whole rows
/// where `longest` is 0, else a row too long as its passage ([`cut_with_passages`]). What was cut, which of it no step
/// under this budget can serve, and for each row still served whether its text is all of its words.
fn serve_in_budget(
    served: &mut Vec<Served>,
    tokens: u64,
    longest: usize,
    question: &str,
) -> (Vec<Cut>, BTreeSet<RowKey>, Vec<ServedText>) {
    let mut passages = HashMap::new();
    let (cut, past_budget) = match (longest, tokens) {
        (0, 0) => (Vec::new(), BTreeSet::new()),
        (0, _) => cut_to_reader_budget(served, tokens, &is_critical),
        _ => cut_with_passages(served, tokens, longest, question, &mut passages),
    };
    let whole_or_passage = |row: &mut Served| match passages.remove(&row.key) {
        None => ServedText::Whole,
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
fn said_of(texts: Vec<ServedText>, spread_stretches: Option<u32>) -> Option<ServedAs> {
    let all_whole = texts.iter().all(|text| *text == ServedText::Whole);
    let says = !texts.is_empty() && (spread_stretches.is_some() || !all_whole);
    says.then_some(ServedAs { texts, spread_stretches })
}

/// The cut of [`cut_to_reader_budget`] (`tokens` 0: no budget) where a row whose words are longer than `longest`, or than
/// the whole budget, is served as the passage of them that bears on the question, put in `passages` by the row's key. A
/// passage is made only for a row that is then served: one that finds no room for it now is cut with no look at its
/// words, and the next step offers it again. So the only row longer than the whole budget is one of which not one word
/// fits it; that one is offered whole.
fn cut_with_passages(
    served: &mut Vec<Served>,
    tokens: u64,
    longest: usize,
    question: &str,
    passages: &mut HashMap<RowKey, String>,
) -> (Vec<Cut>, BTreeSet<RowKey>) {
    let budget = if tokens == 0 { u64::MAX } else { tokens };
    let longest = longest.min(usize::try_from(budget).unwrap_or(usize::MAX));
    let asked = LazyCell::new(|| Asked::of(question));
    cut_by_cost(served, budget, &is_critical, |row, left| {
        // No token is shorter than a byte: with no budget to spend, a row so short is not counted.
        if tokens == 0 && row.text.len() <= longest {
            return Some(0);
        }
        if let Some(cost) = tokens_within(&row.text, longest) {
            return Some(cost as u64);
        }
        if left < longest as u64 {
            return None;
        }
        let (passage, cost) = asked.passage_of(&row.text, longest);
        if passage.is_empty() {
            return Some(tokens_of(row));
        }
        passages.insert(row.key.clone(), passage.to_owned());
        Some(cost as u64)
    })
}

/// The cut of the served rows to `tokens` by the cost of each, told what is left of them; no cost: no room for it now.
fn cut_by_cost(
    served: &mut Vec<Served>,
    tokens: u64,
    critical: &dyn Fn(&Served) -> bool,
    mut cost_of: impl FnMut(&Served, u64) -> Option<u64>,
) -> (Vec<Cut>, BTreeSet<RowKey>) {
    let before: Vec<RowKey> = served.iter().map(|row| row.key.clone()).collect();
    let mut left = tokens;
    let mut longer_than_budget = BTreeSet::new();
    select_critical_first(served, critical, |row| {
        let Some(cost) = cost_of(row, left) else { return false };
        let fits = cost <= left;
        if fits {
            left -= cost;
        } else if cost > tokens {
            longer_than_budget.insert(row.key.clone());
        }
        fits
    });
    let kept: HashSet<&RowKey> = served.iter().map(|row| &row.key).collect();
    (before.into_iter().filter(|key| !kept.contains(key)).map(|key| Cut { key, why: CutWhy::ReaderBudget }).collect(), longer_than_budget)
}

/// A served row: its key, version, kind, place, sources and words as the reader is given them.
fn served_row(core: &dyn CoreCalls, view: &dyn View, key: &RowKey, c: &Candidate, (relevance, recency): (f64, f64), m: &MatchRow<usize>) -> Served {
    let sources = core.memory().sources_of(view, key).unwrap_or_default();
    let mut parts = Vec::new();
    let raw = [(Signal::Words, c.words), (Signal::Vector, c.vector), (Signal::Walk, c.walk)];
    for (signal, value) in raw {
        if value > 0.0 {
            parts.push(Part { signal, value });
        }
    }
    parts.push(Part { signal: Signal::Fused, value: relevance as f32 });
    parts.push(Part { signal: Signal::Recency, value: recency as f32 });
    parts.push(Part { signal: Signal::Matched, value: if m.matched { 1.0 } else { 0.0 } });
    let (occurred, learned) = times_of(key, &c.row);
    Served {
        key: key.clone(),
        version: c.row.version(),
        kind: c.row.kind.clone(),
        place: c.row.place,
        sources: sources.shown,
        sources_not_shown: sources.not_shown as u32,
        score: m.score,
        parts,
        text: words_of(core, view, key, &c.row),
        occurred,
        learned,
    }
}

/// The words of a row of Memory's content tables, as the view gives them. An entity with a
/// document the reader is shown is served with its label and document body (cut to a matching
/// passage by `serve_in_budget` when long, and opened whole by `Step::Expand`); an entity without
/// a document (or whose document is not shown) stays its label.
pub(super) fn words_of(core: &dyn CoreCalls, view: &dyn View, key: &RowKey, row: &Row) -> String {
    if key.table == TABLE_RECORD {
        return row.read::<RecordBody>().map(|r| r.text).unwrap_or_default();
    }
    if key.table == TABLE_CLAIM {
        return row
            .read::<ClaimBody>()
            .map(|c| format!("{} {}", c.predicate, c.value))
            .unwrap_or_default();
    }
    if key.table == TABLE_ENTITY {
        let Some(entity) = row.read::<EntityBody>() else {
            return String::new();
        };
        let document = Id::from_stored(&key.key)
            .and_then(|id| core.memory().read_document(view, EntityId(id)))
            .filter(|text| !text.is_empty());
        return match (entity.label.is_empty(), document) {
            (false, Some(body)) => format!("{}\n{body}", entity.label),
            (true, Some(body)) => body,
            (_, None) => entity.label,
        };
    }
    String::new()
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
