//! What a decision does with the set, one operation after another (`crate::plan::Operation`), and the order the set
//! stands in between them.

use super::{PROCESS, Placed, Run};
use crate::blend_signals::recency;
use crate::body::ask::{
    BudgetRows, Candidate, TO_ANSWER_MS, as_they_occurred, cut_to_span, decay_of, fold_into_turns,
    is_critical, is_late, read_near_now, rows_under_ceiling, serve_in_budget, served_row_with,
};
use crate::effort_plan::NowAnchor;
use crate::empty_reply::DroppedFor;
use crate::evidence_floors::{
    ANOMALOUS_REPEAT_RUN, AbstainQuestion, MIN_VECTOR_SCORE_GAP_RATIO, RawScore, ScoreSource,
    SpaceEvidence, reply_abstains, text_is_anomalous,
};
use crate::forms::{Clock, Cut, CutWhy, ModelStage, Read, ReadMade, Served, ServedText, Why};
use crate::linear_blend::{BlendWeights, candidates_from_weighted_lists, linear_log_blend};
use crate::match_rank::{MatchRow, rank_unmatched_below_matches};
use crate::plan::{Operation, Ranked};
use crate::time_score::MAX_SEARCH_LIMIT;
use crate::time_spread::spread_over_time;
use crate::words;
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::memory::occurred_of;
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::{Row, RowKey};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

impl Run<'_> {
    /// Does the operations of a round's decision in order. `true`: nothing is left that bears on the question, and the
    /// reply abstains.
    pub(super) fn operate(
        &mut self,
        round: u32,
        operations: &[Operation],
        last: bool,
    ) -> Result<bool, Refusal> {
        (self.by_time, self.more_near) = (false, false);
        // No model stage is started: a nested call that refuses where it would be held is not in the core (G41), so
        // a stage that could ask is not started (CHOICE[RANK-1]: a ranked search does not wait for a person).
        if operations
            .iter()
            .any(|operation| matches!(operation, Operation::Rerank { .. }))
        {
            let why = "a call that would not wait for an ask is not in the core (G41)".into();
            let not_started = Why::StageNotStarted {
                stage: ModelStage::Rerank,
                why,
            };
            if !self.why.contains(&not_started) {
                self.why.push(not_started);
            }
        }
        for operation in operations {
            match operation {
                Operation::Floors => {
                    if self.floors_abstain()? {
                        return Ok(true);
                    }
                }
                Operation::NearestNow { both_clocks } => {
                    let goes_on = last && self.asked.holds_for_more(operations);
                    self.nearest_now(*both_clocks, last, goes_on);
                }
                Operation::Blend { weights } => self.blend(weights)?,
                Operation::Rerank { .. } => {}
                Operation::Order { rows } => {
                    if !self.order(rows) {
                        self.not_run(round, PROCESS, words::SPAN_UNFIT);
                    }
                }
                Operation::Cut { rows } => self.cut(*rows, last),
                Operation::Pack { tokens } => self.pack(*tokens, last),
                Operation::ByTime => self.by_time = true,
            }
        }
        Ok(false)
    }

    /// The floors, before any blend: a malformed question, or vector scores all under their floors with no word hit,
    /// abstain (`true`). A row found only by the vector under its weak floor is withheld and counted; where the floors
    /// abstain every row of the set is, and where the question is malformed none.
    /// Old `reply_abstains`, whole: each candidate's raw scores by the read that gave them, the text of the question and
    /// of the legs' own checked first, the floors of the vectors' space keyed by kind where the key names that space.
    /// With no setting or matching calibration a score withholds nothing.
    fn floors_abstain(&mut self) -> Result<bool, Refusal> {
        self.settle();
        let (set, lists) = (&mut self.set, &self.lists);
        let space = self.space.map(|id| id.to_hex()).unwrap_or_default();
        let settings = self.asked.keys.floors()?;
        let floors = settings.with_probe(&space, || self.asked.calibrated_floors(&space, lists));
        let words = self.words.join(" ");
        let text = words.trim();
        let question = AbstainQuestion {
            text: (!text.is_empty()).then_some(text),
            has_vector: lists.iter().any(|list| list.read == Some(Read::Vector)),
            space: &space,
            anomalous_repeat_run: ANOMALOUS_REPEAT_RUN,
            min_gap_ratio: MIN_VECTOR_SCORE_GAP_RATIO,
        };
        let raw_scores = |c: &Candidate| -> Vec<RawScore> {
            let raw = |&(at, score): &(usize, f32)| {
                let list = lists.get(at).filter(|_| score > 0.0)?;
                let source = match list.read {
                    _ if list.answers() => ScoreSource::Words,
                    Some(Read::Vector) => ScoreSource::Vector,
                    _ => return None,
                };
                Some(RawScore { source, score })
            };
            c.finds.iter().filter_map(raw).collect()
        };
        let candidates: Vec<&RowKey> = set.keys().collect();
        let raw: HashMap<&RowKey, Vec<RawScore>> =
            set.iter().map(|(key, c)| (key, raw_scores(c))).collect();
        let kind_of = |key: &&RowKey| set.get(*key).map(|c| c.row.kind.as_str());
        let evidence = SpaceEvidence::default();
        if reply_abstains(&candidates, &raw, &evidence, question, &floors, kind_of) {
            // A malformed question abstains by its text, whatever the reads found: no floor held a row back.
            let malformed = question
                .text
                .is_some_and(|text| text_is_anomalous(text, question.anomalous_repeat_run));
            if !malformed {
                self.withheld.extend(candidates.into_iter().cloned());
            }
            return Ok(true);
        }
        let withheld = &mut self.withheld;
        set.retain(|key, c| {
            if c.is_near_now() {
                return true;
            }
            let pair = floors.resolve(&space, Some(c.row.kind.as_str()));
            let by = |read| c.best(lists, read);
            let unmatched = c.answered(lists) <= 0.0 && by(Read::Time) <= 0.0;
            let weak = unmatched && pair.is_some_and(|pair| by(Read::Vector) < pair.floor);
            // A row the walk came to stays by its links; a vector score under the floor is no evidence there either,
            // so the question did not match the row.
            if weak && by(Read::Walk) > 0.0 {
                let of = |at: usize| lists.get(at).and_then(|list| list.read);
                let of_vector = |at: usize| of(at) == Some(Read::Vector);
                c.finds.retain(|(at, _)| !of_vector(*at));
                return true;
            }
            if weak {
                withheld.insert(key.clone());
            }
            !weak
        });
        self.drop_places();
        Ok(false)
    }

    /// With no window named, the effort's anchor of now: the rows nearest now take the room the rows found leave,
    /// below every one of them, from the worlds the matches stand in: which rows they are does not hang on where the
    /// ask is made from. A question that nothing more matches is not answered with them, whatever the walk found; an
    /// ask that names no question and no seed to walk from is, from every world.
    ///
    /// Where the reader's budget alone cuts the rows, the `last` decision reads at once as many as the next deeper read
    /// is for, if it reads them at all: this read goes through the core's tables to their ends however few rows it is to
    /// find, so making it twice would cost more than the rows. Where the rows found may fill that budget by themselves
    /// and the ask `goes_on` to a deeper step if they do not, they are packed first, and this read waits for that step.
    fn nearest_now(&mut self, both_clocks: bool, last: bool, goes_on: bool) {
        let asked = self.asked;
        // Past the deadline the rows a pass before took in stay.
        if asked.args.window.is_some() || self.is_deeper() && self.out_of_time() {
            return;
        }
        self.settle();
        self.set.retain(|_, c| !c.is_near_now());
        self.drop_places();
        let more = |key: &RowKey| !asked.passed_over.contains(key);
        let left = self.set.keys().filter(|key| more(key)).count();
        let at_first = self.by_budget && last && !self.is_deeper();
        let rows = if at_first { self.deeper() } else { self.rows };
        let at_most = (left as u64).saturating_mul(asked.longest as u64);
        let may_fill = asked.budget != 0 && at_most >= asked.budget;
        let packed_first = at_first && goes_on && !self.packed && may_fill;
        let room = match left < self.rows && !packed_first {
            true => rows - left,
            false => 0,
        };
        let lists = &self.lists;
        let mut matches = self.set.iter().filter(|(_, c)| c.matched(lists));
        let worlds: BTreeSet<_> = matches.clone().map(|(_, c)| c.row.place.world).collect();
        let more_match = matches.any(|(key, _)| more(key));
        let asks_now = more_match || !self.question_named;
        self.more_near = room == 0 && asks_now;
        if room == 0 || !asks_now || self.out_of_time() {
            return;
        }
        let whole_world = |world| Some(Place::whole_world(world));
        let mut places: Vec<Option<Place>> = if asked.inside.is_empty() {
            worlds.into_iter().map(whole_world).collect()
        } else {
            // A search that looks in some places alone finds these there too.
            let there = |place: &&Place| worlds.is_empty() || worlds.contains(&place.world);
            asked
                .inside
                .iter()
                .filter(there)
                .copied()
                .map(Some)
                .collect()
        };
        if places.is_empty() && asked.inside.is_empty() {
            places.push(None);
        }
        let anchor = NowAnchor::of(both_clocks, asked.cx.at.0 / 1000, rows);
        let limit = rows.saturating_add(asked.passed_over.len());
        let (mut near, stopped) = read_near_now(asked, anchor, &places, limit, &mut self.why);
        near.retain(|_, c| asked.kinds.admits(c.row.kind.as_str()));
        self.begun = true;
        self.near_read_for = rows;
        self.reads.push(ReadMade {
            read: Read::Time,
            hits: near.len() as u32,
        });
        fold_into_turns(asked, &mut near, &mut BTreeMap::new());
        near.retain(|key, _| !self.set.contains_key(key) && more(key));
        self.more_near = stopped || near.len() > room;
        let nearest = as_found(near.iter()).into_iter().take(room);
        let nearest: Vec<RowKey> = nearest.map(|(key, _, _, _)| key.clone()).collect();
        // A set packed before is packed again with them. It is not cut again, which would spread it anew over time:
        // they take no more than the room under the rows asked.
        self.packed &= nearest.is_empty();
        self.set
            .extend(nearest.iter().filter_map(|key| near.remove_entry(key)));
    }

    /// The blend (old `oneiron-retrieval` `fusion.rs`, `linear_blend`): each leg's list z-scored against its own top
    /// `recall.fusion.list_depth` rows, a row a list missed at that list's lowest z; recency by the kind's half-life
    /// as one of the four modulators; the weights of `recall.blend.w`, but for those `said` here; a claim's access
    /// factor by its aging class (`claim_decay`, `recall.decay.access`). Salience, confidence and gravity stay neutral
    /// (NOTES.md). A row no list holds has no place.
    fn blend(&mut self, said: &BTreeMap<String, u32>) -> Result<(), Refusal> {
        self.settle();
        let (keys, now) = (self.asked.keys, self.asked.cx.at.0 / 1000);
        let (set, legs) = (&self.set, &self.lists);
        let mut lists: Vec<Vec<(&RowKey, f32)>> = vec![Vec::new(); legs.len()];
        for (key, c) in set {
            for &(at, score) in c.finds.iter().filter(|(_, score)| *score > 0.0) {
                // The walk's list holds the rows the question did not match: the walk orders those among themselves
                // and never the matches. A match the walk did not come to (a record has no entity, a seed is no find)
                // would take the list's lowest z and sink below a weaker match that has links.
                let of = legs.get(at);
                if of.is_some_and(|list| list.read != Some(Read::Walk) || !c.matched(legs)) {
                    lists[at].push((key, score));
                }
            }
        }
        let recency_of = |row: &Row| {
            let half_life = keys.half_life_days(row.kind.as_str());
            recency(now, row.stamp.when.0 / 1000, half_life)
        };
        let weights: Vec<f64> = legs.iter().map(|list| list.weight).collect();
        let mut inputs = candidates_from_weighted_lists(&lists, &weights, &[], keys.list_depth);
        for input in &mut inputs {
            let row = &set[input.id].row;
            input.recency = recency_of(row);
            input.access_factor = decay_of(input.id, row, self.asks_what_held, now, &keys.aging);
        }
        let signals: HashMap<&RowKey, (f64, f64)> = inputs
            .iter()
            .map(|input| (input.id, (input.relevance, input.recency)))
            .collect();
        let blended = linear_log_blend(&inputs, weights_of(said, keys.blend_weights));
        // Each with whether the question matched it.
        let mut ranked: Vec<(Placed, bool)> = blended
            .into_iter()
            .map(|(key, score)| {
                let placed = Placed::new(key, score, Some(signals[key]));
                (placed, set[key].matched(legs))
            })
            .collect();
        // The rows nearest now stand beside the blend, by their time alone: they move no score of a row found, and
        // none of them scores above one.
        let scores = ranked.iter().map(|(placed, _)| placed.score);
        let lowest = scores.fold(f32::INFINITY, f32::min);
        let near = as_found(set.iter().filter(|(_, c)| c.is_near_now()));
        ranked.extend(near.into_iter().map(|(key, c, _, time)| {
            let signals = (0.0, recency_of(&c.row));
            (Placed::new(key, time.min(lowest), Some(signals)), false)
        }));
        // Rows the question did not match rank below those it did (FIX 22182), while the order is the blend's.
        let mut order: Vec<MatchRow<usize>> = ranked
            .iter()
            .enumerate()
            .map(|(row, (placed, matched))| MatchRow {
                row,
                score: placed.score,
                matched: *matched,
                named_entity: false,
            })
            .collect();
        rank_unmatched_below_matches(&mut order, true);
        if self.asks_only_when() {
            // Each place keeps the score the blend gave it.
            let mut rows: Vec<usize> = order.iter().map(|m| m.row).collect();
            as_they_occurred(&mut rows, |row| {
                let key = &ranked[row].0.key;
                (key, &set[key].row)
            });
            for (place, row) in order.iter_mut().zip(rows) {
                place.row = row;
            }
        }
        let mut ranked: Vec<Option<Placed>> = ranked.into_iter().map(|(p, _)| Some(p)).collect();
        let placed = order.iter().filter_map(|m| {
            let placed = ranked[m.row].take()?;
            Some(Placed {
                score: m.score,
                ..placed
            })
        });
        let placed: Vec<Placed> = placed.collect();
        self.narrowed = placed.len() < set.len();
        self.placed = Some(placed);
        (self.cut_to_rows, self.packed) = (false, false);
        Ok(())
    }

    /// Whether the ask names a window on the clock of when a thing happened and no read but the one by time has found a
    /// row. Nothing then ranks the records of the window but when each was written, so they stand as they occurred.
    pub(in crate::body) fn asks_only_when(&self) -> bool {
        let by_time = |at: usize| {
            let list = self.lists.get(at);
            list.is_some_and(|list| list.read == Some(Read::Time))
        };
        let by_time_alone = |c: &Candidate| c.finds.iter().all(|(at, _)| by_time(*at));
        let window = self.asked.args.window;
        window.is_some_and(|window| window.clock == Clock::Occurred)
            && self.set.values().all(by_time_alone)
    }

    /// The order a program gives: a row is named by its number, from 0, in the order the set stands in. A row it leaves
    /// out is not served; a number no row has, or one named before, places nothing. `false`: it said of a row a part that
    /// is none of its text.
    fn order(&mut self, rows: &[Ranked]) -> bool {
        let standing = self.take_placed();
        let mut standing: Vec<Option<Placed>> = standing.into_iter().map(Some).collect();
        let (mut all_fit, mut packed) = (true, self.packed);
        let placed: Vec<Placed> = rows
            .iter()
            .filter_map(|ranked| {
                let placed = standing.get_mut(ranked.row as usize)?.take()?;
                let said = ranked.span.map(Some);
                let span = said.map(|span| {
                    span.filter(|span| {
                        self.set.get(&placed.key).is_some_and(|c| {
                            self.with_words_cached(&placed.key, &c.row, |words| {
                                span.of(words).is_some()
                            })
                        })
                    })
                });
                all_fit &= span == said;
                // A row the budget took before stands as it was taken, unless another part of it is said now.
                let as_before = span == placed.span;
                packed &= as_before;
                let score = ranked.score;
                let scored = |(row, text)| (Served { score, ..row }, text);
                let served = placed.served.filter(|_| as_before).map(scored);
                Some(Placed {
                    score,
                    at: ranked.at,
                    span,
                    served,
                    ..placed
                })
            })
            .collect();
        self.placed = Some(placed);
        self.packed = packed;
        self.narrowed = true;
        self.cut_to_rows = false;
        all_fit
    }

    /// The cut to the rows asked, or, where the reader's budget alone cuts them, to the ceiling of the code. The caller's
    /// number wins over the plan's. The last decision spreads the rows over time first, where the caller asks for it, and
    /// passes over the rows a step already served; a decision before it does neither, so that a Continue goes the way its
    /// ask went.
    pub(super) fn cut(&mut self, said: Option<u32>, last: bool) {
        let said = said.filter(|_| self.asked.args.rows.is_none());
        let depth = self.asked.keys.list_depth;
        let at_most = if self.by_budget {
            MAX_SEARCH_LIMIT
        } else {
            self.rows
        };
        let in_force = (at_most, self.lowered);
        let (rows, lowered) = said.map_or(in_force, |said| rows_under_ceiling(said, depth));
        let mut placed = self.take_placed();
        let near = |placed: &Placed| self.set.get(&placed.key).is_some_and(|c| c.is_near_now());
        if last && lowered {
            let found = placed.iter().filter(|placed| !near(placed)).count();
            let at_most = rows as u32;
            let ceiling = Why::RowsCeiling { at_most };
            let met = found >= self.asked.passed_over.len().saturating_add(rows);
            if met && !self.why.contains(&ceiling) {
                self.why.push(ceiling);
            }
        }
        if last {
            if !self.cut_to_rows {
                placed = self.spread(placed);
            }
            self.pass_over(&mut placed);
        }
        let past = placed.split_off(rows.min(placed.len()));
        self.cuts
            .extend(past.into_iter().map(|Placed { key, .. }| Cut {
                key,
                why: CutWhy::Rows,
            }));
        self.placed = Some(placed);
        self.narrowed = true;
        self.cut_to_rows = true;
    }

    /// The spread over time, on the caller's word only: the rows that match give their best in turn, one for each stretch
    /// (`time_spread`). The rows below them stay there; where none matches, all take turns. The rows a step passes over
    /// had their turns.
    fn spread(&mut self, placed: Vec<Placed>) -> Vec<Placed> {
        let Some(most) = self.asked.stretches() else {
            return placed;
        };
        let (set, lists) = (&self.set, &self.lists);
        let matched = |placed: &Placed| set[&placed.key].matched(lists);
        let (mut turns, mut below): (Vec<Placed>, Vec<Placed>) =
            placed.into_iter().partition(matched);
        if turns.is_empty() {
            std::mem::swap(&mut turns, &mut below);
        }
        let clocks = |placed: &Placed| {
            let row = &set[&placed.key].row;
            (occurred_of(&placed.key.table, row), row.stamp.when)
        };
        let clocks: Vec<_> = turns.iter().map(clocks).collect();
        let (order, stretches) = spread_over_time(&clocks, self.asked.args.window, most);
        self.spread = Some(stretches);
        let mut turns: Vec<Option<Placed>> = turns.into_iter().map(Some).collect();
        let in_turn = order.into_iter().filter_map(|row| turns[row].take());
        in_turn.chain(below).collect()
    }

    /// The reader's budget in o200k_base tokens (0: no cut), critical rows offered first; a row of which an order or an arm
    /// said a part is served as that part and counts as much, any other longer than `recall.passage_tokens`, or than the
    /// whole budget, as its passage. The caller's number wins over the plan's, which never passes the budget in force. A
    /// budget that cut every row served none of those that matched: the reply is `degraded`, empty for
    /// `filter_matched_none` with the ported hint for a budget cut, and names each row in `cut`; the frozen form has no Why
    /// value of its own for it.
    ///
    /// Where the budget alone cuts the rows, as many are made ready to serve at a time as passages have room in what is
    /// left of it, and one more, until one finds no room and no passage has any either: a part said of a row may be
    /// longer than a passage. The rest are cut unread, and those nearest now, which the question did not ask for, are not
    /// named: there may be hundreds. Whole rows are all offered, for a later, shorter one may still fit.
    pub(super) fn pack(&mut self, said: Option<u64>, last: bool) {
        let asked = self.asked;
        let tokens = asked.tokens(said);
        let mut waiting = self.take_placed();
        if last {
            self.pass_over(&mut waiting);
        }
        let offered = !waiting.is_empty();
        let longest = asked.longest;
        let question = self.words.join(" ");
        let late = || is_late(asked.core, asked.named_deadline, TO_ANSWER_MS);
        let uncut = self.uncut;
        let at_a_time = |left: u64| match left.checked_div(longest as u64) {
            Some(fit) if uncut => {
                usize::try_from(fit).map_or(usize::MAX, |fit| fit.saturating_add(1))
            }
            _ => usize::MAX,
        };
        let mut left = if tokens == 0 { u64::MAX } else { tokens };
        // A later batch cannot reclaim tokens. Include every critical candidate in the
        // first offer without changing rank order or reading any documents to classify them.
        let mut count = at_a_time(left);
        let mut ready = BudgetRows::default();
        if tokens != 0 {
            for (index, placed) in waiting.iter().enumerate() {
                let key = &placed.key;
                if self.set.get(key).is_some_and(|c| is_critical(key, &c.row)) {
                    count = count.max(index + 1);
                    ready.critical.insert(key.clone());
                }
            }
        }
        let mut packed: Vec<Placed> = Vec::new();
        self.full = false;
        while !waiting.is_empty() && !self.full {
            let rest = waiting.split_off(count.min(waiting.len()));
            let mut placed = std::mem::replace(&mut waiting, rest);
            ready.parts = self.make_ready(&mut placed);
            let served = placed.iter_mut().filter_map(|placed| placed.served.take());
            let mut served: Vec<Served> = served.map(|(row, _)| row).collect();
            let room = (tokens, &mut left);
            let (cut, longer, texts) = serve_in_budget(
                &mut served,
                room,
                longest,
                &question,
                std::mem::take(&mut ready),
                &late,
            );
            count = at_a_time(left);
            let no_room = cut.iter().any(|cut| !longer.contains(&cut.key));
            self.full = no_room && (longest == 0 || left < longest as u64);
            self.cuts.extend(cut);
            self.past_budget.extend(longer);
            let mut served = served.into_iter().zip(texts).peekable();
            placed.retain_mut(|placed| {
                placed.served = served.next_if(|(row, _)| row.key == placed.key);
                placed.served.is_some()
            });
            packed.append(&mut placed);
        }
        // Where nothing was left to serve, what an earlier pack cut is still why.
        if offered {
            self.dropped = packed.is_empty().then_some(DroppedFor::TokenBudget);
        }
        let near = |placed: &Placed| self.set.get(&placed.key).is_some_and(|c| c.is_near_now());
        waiting.retain(|placed| !near(placed));
        self.cuts
            .extend(waiting.into_iter().map(|Placed { key, .. }| Cut {
                key,
                why: CutWhy::ReaderBudget,
            }));
        self.narrowed = true;
        self.placed = Some(packed);
        self.packed = true;
    }

    /// Makes rows ready to serve, each with all its words or cut to the part of them an order or an arm said, and tells of
    /// each such part whether it is all of them.
    fn make_ready(&self, rows: &mut [Placed]) -> HashMap<RowKey, ServedText> {
        let mut parts = HashMap::new();
        for placed in rows {
            let candidate = self.set.get(&placed.key);
            let of_an_arm = || candidate.and_then(Candidate::span);
            let span = placed.span.unwrap_or_else(of_an_arm);
            // A row packed before as a passage, or as a part of its words, is packed again from its whole words.
            if span.is_none() && matches!(placed.served, Some((_, ServedText::Whole))) {
                continue;
            }
            placed.served = candidate.map(|c| {
                let sources = self.sources_of_cached(&placed.key);
                let text = self.words_of_cached(&placed.key, &c.row);
                let mut served = served_row_with(placed, c, &self.lists, sources, text);
                let part = span.and_then(|span| cut_to_span(&mut served, span));
                parts.extend(part.map(|part| (placed.key.clone(), part)));
                (served, ServedText::Whole)
            });
        }
        parts
    }

    /// Takes the set out in the order it stands in: as it was last placed, then each row found since, as it was found.
    pub(in crate::body) fn take_placed(&mut self) -> Vec<Placed> {
        let mut placed = self.placed.take().unwrap_or_default();
        if !self.narrowed && placed.len() < self.set.len() {
            let held: HashSet<&RowKey> = placed.iter().map(|placed| &placed.key).collect();
            let found = as_found(self.set.iter().filter(|(key, _)| !held.contains(key)));
            let found = found
                .into_iter()
                .map(|(key, _, _, score)| Placed::new(key, score, None));
            placed.extend(found);
            self.packed = false;
        }
        self.ranked = self.ranked.max(placed.len());
        placed
    }

    /// Leaves out the rows a step already served.
    fn pass_over(&mut self, placed: &mut Vec<Placed>) {
        let passed_over = &self.asked.passed_over;
        if !passed_over.is_empty() {
            placed.retain(|placed| !passed_over.contains(&placed.key));
            self.narrowed = true;
        }
    }

    /// Leaves in the set only the rows that still have a place, once an operation took some out.
    pub(super) fn settle(&mut self) {
        if std::mem::take(&mut self.narrowed) {
            let placed: HashSet<&RowKey> = self
                .placed
                .iter()
                .flatten()
                .map(|placed| &placed.key)
                .collect();
            self.set.retain(|key, _| placed.contains(key));
        }
    }

    /// Takes the rows that left the set out of its order.
    pub(super) fn drop_places(&mut self) {
        if let Some(placed) = &mut self.placed {
            placed.retain(|placed| self.set.contains_key(&placed.key));
        }
    }
}

/// One row as it was found: with the first leg's list that scored it, and the score there.
type AsFound<'s> = (&'s RowKey, &'s Candidate, usize, f32);

/// Rows of a set as they were found: by the first leg that found each, then by the score it gave, the last written
/// first; the rows nearest now last. A row no list scored is not among them.
fn as_found<'s>(rows: impl Iterator<Item = (&'s RowKey, &'s Candidate)>) -> Vec<AsFound<'s>> {
    let scored = |(key, c): (&'s RowKey, &'s Candidate)| c.first().map(|(at, s)| (key, c, at, s));
    let mut found: Vec<AsFound<'s>> = rows.filter_map(scored).collect();
    found.sort_by(|(_, a, a_at, a_score), (_, b, b_at, b_score)| {
        let by_score = a_at.cmp(b_at).then_with(|| b_score.total_cmp(a_score));
        by_score.then_with(|| b.row.stamp.when.cmp(&a.row.stamp.when))
    });
    found
}

/// The weights of `recall.blend.w`, but for those `said` in thousandths.
fn weights_of(said: &BTreeMap<String, u32>, in_force: BlendWeights) -> BlendWeights {
    let weight = |name: &str, in_force: f32| {
        said.get(name)
            .map_or(in_force, |thousandths| *thousandths as f32 / 1000.0)
    };
    BlendWeights {
        recency: weight("recency", in_force.recency),
        salience: weight("salience", in_force.salience),
        confidence: weight("confidence", in_force.confidence),
        gravity: weight("gravity", in_force.gravity),
        relevance: weight("relevance", in_force.relevance),
    }
}
