//! Apply one plan decision in order, preserving ranks between operations.

use super::{PROCESS, Placed, Run};
use crate::blend_signals::recency;
use crate::body::ask::{
    Candidate, as_they_occurred, decay_of, fold_into_turns, read_near_now, rows_under_ceiling,
};
use crate::effort_plan::NowAnchor;
use crate::evidence_floors::{
    ANOMALOUS_REPEAT_RUN, AbstainQuestion, MIN_VECTOR_SCORE_GAP_RATIO, RawScore, ScoreSource,
    SpaceEvidence, reply_abstains, text_is_anomalous,
};
use crate::forms::{Clock, Cut, CutWhy, ModelStage, Read, ReadMade, Served, Why};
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

    /// Apply evidence floors to raw scores before blending. Malformed questions
    /// abstain without counting rows. Missing calibration withholds nothing.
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
            // A walk can keep a linked row whose vector falls below its floor, but the vector
            // cannot count as a match.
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

    /// Only fill unused slots in worlds with matching evidence. A question with no
    /// matches must stay unanswered. With no question or seeds all worlds qualify.
    /// Time reads scan whole tables, so allow the next page’s worth in one pass.
    fn nearest_now(&mut self, both_clocks: bool, last: bool, goes_on: bool) {
        let asked = self.asked;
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
        // Repack to charge for additional rows. Repeating the cut would spread them over time a
        // second time.
        self.packed &= nearest.is_empty();
        self.set
            .extend(nearest.iter().filter_map(|key| near.remove_entry(key)));
    }

    /// Normalize each list against its own top scores. A missing hit takes that
    /// list’s lowest z-score. Recency and claim access then modulate the blend.
    fn blend(&mut self, said: &BTreeMap<String, u32>) -> Result<(), Refusal> {
        self.settle();
        let (keys, now) = (self.asked.keys, self.asked.cx.at.0 / 1000);
        let (set, legs) = (&self.set, &self.lists);
        let mut lists: Vec<Vec<(&RowKey, f32)>> = vec![Vec::new(); legs.len()];
        for (key, c) in set {
            for &(at, score) in c.finds.iter().filter(|(_, score)| *score > 0.0) {
                // Walk scores order nonmatches only. A seed or a record with no entity cannot have
                // a walk score and would otherwise receive the lowest z-score.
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
        let mut ranked: Vec<(Placed, bool)> = blended
            .into_iter()
            .map(|(key, score)| {
                let placed = Placed::new(key, score, Some(signals[key]));
                (placed, set[key].matched(legs))
            })
            .collect();
        // Recent fillers follow all scored hits in time order, leaving the blend unchanged.
        let scores = ranked.iter().map(|(placed, _)| placed.score);
        let lowest = scores.fold(f32::INFINITY, f32::min);
        let near = as_found(set.iter().filter(|(_, c)| c.is_near_now()));
        ranked.extend(near.into_iter().map(|(key, c, _, time)| {
            let signals = (0.0, recency_of(&c.row));
            (Placed::new(key, time.min(lowest), Some(signals)), false)
        }));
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

    /// Only an occurrence window with time as the sole successful read uses occurrence order.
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

    /// An order refers to the current zero-based positions. Ignore duplicates and
    /// unknown positions. Report any span that does not fit the visible text.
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

    /// Only the final cut applies spreading and skips already served rows.
    /// Earlier decisions must be identical on a Continue.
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

    /// Spread matching rows by time, falling back to all rows when nothing matched. Rows skipped by
    /// a Continue already had their turns.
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

    pub(super) fn pass_over(&mut self, placed: &mut Vec<Placed>) {
        let passed_over = &self.asked.passed_over;
        if !passed_over.is_empty() {
            placed.retain(|placed| !passed_over.contains(&placed.key));
            self.narrowed = true;
        }
    }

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

    pub(super) fn drop_places(&mut self) {
        if let Some(placed) = &mut self.placed {
            placed.retain(|placed| self.set.contains_key(&placed.key));
        }
    }
}

type AsFound<'s> = (&'s RowKey, &'s Candidate, usize, f32);

/// Order scored rows by first matching leg, then score and write time. Recent fillers come last.
fn as_found<'s>(rows: impl Iterator<Item = (&'s RowKey, &'s Candidate)>) -> Vec<AsFound<'s>> {
    let scored = |(key, c): (&'s RowKey, &'s Candidate)| c.first().map(|(at, s)| (key, c, at, s));
    let mut found: Vec<AsFound<'s>> = rows.filter_map(scored).collect();
    found.sort_by(|(_, a, a_at, a_score), (_, b, b_at, b_score)| {
        let by_score = a_at.cmp(b_at).then_with(|| b_score.total_cmp(a_score));
        by_score.then_with(|| b.row.stamp.when.cmp(&a.row.stamp.when))
    });
    found
}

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
