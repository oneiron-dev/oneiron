//! Run a built-in, supplied or saved plan over one immutable view.
//! A later round can add evidence for a row, but the reply serves it only once.

mod operations;
pub(super) mod packing;

use super::arms::{CorpusScope, Listed, Made, Own};
use super::ask::{
    Candidate, Gated, Hits, List, PER_SCAN_CAP_FACTOR, TIME_READ_ROWS_AT_MOST, TO_ANSWER_MS,
    cut_of_the_gate, document_versions_of, empty_of, fold_into_turns, is_by, kinds_asked,
    late_and_named, past_deadline, rows_under_ceiling, said_of, said_of_cuts, turn_of,
    turn_to_fold_into, vectors_of, words_and_document_version_of,
};
use super::{Keys, render};
use crate::effort_plan::Effort;
use crate::empty_reply::{DroppedFor, EmptyReason, empty_reason};
use crate::forms::{AskArgs, Clock, Cut, Mark, Read, ReadMade, Reply, Served, ServedText, Why};
use crate::plan::{
    self, Decision, Leg, LegMade, Next, NotRun, Operation, Plan, PlanRan, Process, ProgramStep,
    ShownMore, Span,
};
use crate::reply_presentation::ReplyForm;
use crate::time_score::MAX_SEARCH_LIMIT;
use crate::turn_fold::{AskedKinds, FoldMode, MESSAGE};
use crate::words;
use core_pack_api::base::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::document::Version;
use core_pack_api::rows::memory::{SourcesOf, WordCorpusStats, WriterClass};
use core_pack_api::rows::scope::{Moment, Place};
use core_pack_api::rows::store::{Row, RowKey, View};
use core_pack_api::{ActContext, CoreCalls};
use std::borrow::Cow;
use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

/// Bound programs that always continue, even on a search without a deadline.
const PROGRAM_ROUNDS_AT_MOST: u32 = 1 << 7;

pub(super) const ROWS_AT_FIRST: usize = 20;

pub(super) const PROCESS: &str = "process";

/// Share embedding results, including misses, across nested searches.
pub(super) type Embedded = RefCell<HashMap<String, Option<(Vec<f32>, Id)>>>;

pub(super) struct Ask<'a> {
    pub(super) cx: &'a ActContext,
    pub(super) view: &'a dyn View,
    pub(super) core: &'a dyn CoreCalls,
    pub(super) args: &'a AskArgs,
    pub(super) keys: &'a Keys<'a>,
    pub(super) effort: Effort,
    pub(super) form: Option<ReplyForm>,
    pub(super) deadline: Option<u64>,
    /// A named deadline binds the entire act. An effort deadline only gates later legs.
    pub(super) named_deadline: Option<u64>,
    /// The reader's budget in force, in tokens; 0: no cut.
    pub(super) budget: u64,
    /// The longest a row's words are served whole, in tokens; 0: whole rows.
    pub(super) longest: usize,
    /// Turn-only searches must also retrieve messages that can fold into turns.
    pub(super) kinds: AskedKinds,
    pub(super) filter_kinds: Vec<Name>,
    /// Empty includes every place visible through the act’s view.
    pub(super) inside: &'a [Place],
    /// Push caller scope below counts and scoring. A leg’s extra scope only filters hits.
    pub(super) counts_inside: &'a [Place],
    /// Extra fields apply to a ranked leg, never to its outer ask.
    pub(super) fields: &'a BTreeMap<String, String>,
    pub(super) passed_over: BTreeSet<RowKey>,
    pub(super) embedded: &'a Embedded,
}

/// A reply and the rows that cannot fit even an empty page.
pub(super) type Answered = (Reply, BTreeSet<RowKey>);

impl Ask<'_> {
    pub(super) fn run(
        &self,
        plan: &Plan,
        ran: Option<&mut PlanRan>,
    ) -> Result<Option<Answered>, Refusal> {
        Run::of(self, Some(plan), ran).rounds(plan)
    }

    /// A caller’s budget overrides a plan. Zero means no cut.
    fn tokens(&self, said: Option<u64>) -> u64 {
        let said = said.filter(|said| *said != 0 && self.args.reader_tokens.is_none());
        match (said, self.budget) {
            (Some(said), 0) => said,
            (Some(said), budget) => said.min(budget),
            (None, budget) => budget,
        }
    }

    /// Whether a decision may be done anew over more rows than it was made for. An order is of those very rows, and so
    /// is a number it cuts them to, unless the caller says one in its place; 0 is no number.
    fn holds_for_more(&self, operations: &[Operation]) -> bool {
        let caller_says = self.args.rows.is_some();
        let of_these_rows = |operation: &Operation| match operation {
            Operation::Order { .. } => true,
            Operation::Cut { rows } => !caller_says && rows.is_some_and(|rows| rows != 0),
            _ => false,
        };
        !operations.iter().any(of_these_rows)
    }

    /// Repeated reads pay off only when packing can stop early. Explicit zero
    /// requests the full read unless a named budget bounds a replayable single round.
    fn goes_in_steps(&self, plan: Option<&Plan>, says_0: bool) -> bool {
        let end = plan.and_then(Plan::end).map(|end| &end.operations);
        let Some(end) = end.filter(|end| self.holds_for_more(end)) else {
            return !says_0;
        };
        let packs = |operation: &Operation| match operation {
            Operation::Pack { tokens } => self.tokens(*tokens) != 0,
            _ => false,
        };
        let is_cut = self.budget != 0 || end.iter().any(packs);
        let named = self.args.reader_tokens.is_some() || self.keys.budget_named;
        let one_round = plan.is_some_and(|plan| plan.rounds.len() == 1);
        is_cut && (!says_0 || named && one_round)
    }

    /// Over how many stretches of time the caller has the rows spread, where it does.
    pub(super) fn stretches(&self) -> Option<u32> {
        let said = self.args.spread_stretches;
        said.filter(|stretches| *stretches > 0)
    }

    /// The classes of the writers whose rows alone are asked for; none: whoever wrote them.
    pub(super) fn writers(&self) -> &[WriterClass] {
        self.args.writer_classes.as_deref().unwrap_or_default()
    }

    /// Whether the row at `key` is by a writer the ask names.
    pub(super) fn wants_writer(&self, key: &RowKey) -> bool {
        is_by(self.writers(), self.core, self.view, key)
    }

    /// Whether what a read found may be served for the writers the ask names. A message is served as its turn where it
    /// folds into that (`turn_to_fold_into`: one of them wrote the turn, and it stands inside the places asked), else as
    /// itself, but where `kinds`, those of its leg, or those of the ask name turns and no messages.
    pub(super) fn wants_find(&self, key: &RowKey, row: &Row, kinds: &AskedKinds) -> bool {
        if self.writers().is_empty() || row.kind.as_str() != MESSAGE {
            return self.wants_writer(key);
        }
        let folds = |turn: RowKey| turn_to_fold_into(self, &turn, &mut BTreeMap::new()).is_some();
        let of_turns = |kinds: &AskedKinds| kinds.fold_mode() == FoldMode::TurnsOnly;
        let as_itself = !of_turns(&self.kinds) && !of_turns(kinds);
        turn_of(key, row).is_some_and(folds) || as_itself && self.wants_writer(key)
    }

    /// How many rows a read that first takes `limit` goes through at most, with those it passes over: the fold cap. Where
    /// the ask names writers it is as many as a read by time takes: nearly all there are may be others'.
    pub(super) fn reads_at_most(&self, limit: usize) -> usize {
        let fold_cap = limit.saturating_mul(PER_SCAN_CAP_FACTOR);
        if self.writers().is_empty() {
            fold_cap
        } else {
            fold_cap.max(TIME_READ_ROWS_AT_MOST)
        }
    }
}

/// A row in its place in the order, with what the reply says of it there.
pub(super) struct Placed {
    pub(super) key: RowKey,
    pub(super) score: f32,
    /// Its relevance and its recency; `None`: no blend scored it.
    pub(super) signals: Option<(f64, f64)>,
    /// The moment `ByTime` puts it at, where an order says one.
    at: Option<u64>,
    /// The part of its text an order says to serve, in place of the one an arm found it by; `Some(None)`: what it says is
    /// none, and the passage rule serves the row.
    span: Option<Option<Span>>,
    served: Option<(Served, ServedText)>,
}

impl Placed {
    fn new(key: &RowKey, score: f32, signals: Option<(f64, f64)>) -> Placed {
        Placed {
            key: key.clone(),
            score,
            signals,
            at: None,
            span: None,
            served: None,
        }
    }
}

/// A message hit gives its turn the same rank.
fn ranks_of(found: &Hits) -> HashMap<RowKey, u32> {
    let mut ranks = HashMap::new();
    for (rank, (key, row, _)) in (0..).zip(found) {
        let message = row.kind.as_str() == MESSAGE;
        let turn = message.then(|| turn_of(key, row)).flatten();
        for key in std::iter::once(key.clone()).chain(turn) {
            ranks.entry(key).or_insert(rank);
        }
    }
    ranks
}

pub(super) struct Run<'a> {
    pub(super) asked: &'a Ask<'a>,
    /// What the reply says of a plan somebody named; `None`: an effort's own, of which it says nothing.
    ran: Option<&'a mut PlanRan>,
    /// How many rows the reply serves at most, and whether the ceiling of the code lowered it to that. Where the
    /// reader's budget alone cuts them, how many it is read for so far.
    rows: usize,
    lowered: bool,
    /// No number cuts the rows: they are served best first until the reader's budget is full.
    uncut: bool,
    /// They are read for in steps, too, until it is (`Ask::goes_in_steps`).
    pub(super) by_budget: bool,
    /// The last pack found a row no room in the budget, and none is left for a passage.
    full: bool,
    /// The legs of this round that stopped with more to find, and whether the read of the rows nearest now did.
    stopped: Vec<Leg>,
    more_near: bool,
    /// Scopes v4 checked for corpus truncation on this view, shared across both rounds.
    pub(super) synth_corpora: Option<BTreeSet<CorpusScope>>,
    /// For how many rows the rows nearest now were last read; 0: they were not.
    near_read_for: usize,
    /// What a leg by time left of its window, by the name of the leg: a window is read once.
    pub(super) rest: HashMap<String, Hits>,
    pub(super) read_wanted: usize,
    /// Something was read: from here on the deadline holds.
    pub(super) begun: bool,
    /// The deadline passed while the question of a leg of this round was embedded, and that leg was not made.
    pub(super) late: bool,
    /// The words asked with: the ask's, then those its legs say of their own. A passage bears on them.
    pub(super) words: Vec<String>,
    pub(super) space: Option<Id>,
    /// Somebody asked by words, a vector, a window or a seed.
    pub(super) question_named: bool,
    pub(super) asks_what_held: bool,
    pub(super) lists: Vec<List>,
    /// Only a program needs per-list ranks.
    pub(super) ranks: Option<Vec<HashMap<RowKey, u32>>>,
    pub(super) set: BTreeMap<RowKey, Candidate>,
    /// The order the set was last given; a row found since has no place in it yet.
    pub(super) placed: Option<Vec<Placed>>,
    /// An operation took rows out of `placed`: the set is what still has a place.
    narrowed: bool,
    spread: Option<u32>,
    cut_to_rows: bool,
    packed: bool,
    by_time: bool,
    ranked: usize,
    /// The rows the floors withheld, each once, however many rounds found it.
    withheld: BTreeSet<RowKey>,
    dropped: Option<DroppedFor>,
    pub(super) gated: BTreeMap<RowKey, Gated>,
    cuts: Vec<Cut>,
    past_budget: BTreeSet<RowKey>,
    pub(super) why: Vec<Why>,
    /// Retrying a leg replaces its ceilings without disturbing the order of other legs.
    ceilings: Vec<(u32, String, Why)>,
    pub(super) reads: Vec<ReadMade>,
    /// Valid only for this view. Deeper passes invalidate cached sources.
    words_cache: RefCell<HashMap<RowKey, (String, Option<Version>)>>,
    sources_cache: RefCell<HashMap<RowKey, SourcesOf>>,
    corpus_stats_cache: HashMap<Vec<String>, Option<WordCorpusStats>>,
}

impl<'a> Run<'a> {
    pub(super) fn of(
        asked: &'a Ask<'a>,
        plan: Option<&Plan>,
        ran: Option<&'a mut PlanRan>,
    ) -> Run<'a> {
        // Even an uncut request must respect the hard row ceiling.
        let said = asked.args.rows.or(plan.and_then(Plan::rows));
        let in_force = said.unwrap_or(asked.keys.rows_default);
        let uncut = in_force == 0;
        let by_budget = uncut && asked.goes_in_steps(plan, said.is_some());
        let (rows, lowered) = if by_budget {
            (ROWS_AT_FIRST, said.is_some())
        } else {
            rows_under_ceiling(in_force, asked.keys.list_depth)
        };
        let (question, window) = (asked.args.question.trim(), asked.args.window);
        let mut rounds = plan.iter().flat_map(|plan| &plan.rounds);
        let thinks = rounds.clone().any(|round| round.process.is_logic());
        let synth = rounds.any(|round| {
            matches!(&round.process, Process::Block(block) if block.name == crate::blocks::PROGRAM_SYNTH_V4)
        });
        Run {
            asked,
            ran,
            rows,
            lowered,
            uncut,
            by_budget,
            full: false,
            stopped: Vec::new(),
            synth_corpora: synth.then(BTreeSet::new),
            more_near: false,
            near_read_for: 0,
            rest: HashMap::new(),
            read_wanted: rows.saturating_add(asked.passed_over.len()),
            begun: false,
            late: false,
            words: vec![question.to_owned()],
            space: asked.args.vector_space,
            question_named: !question.is_empty() || asked.args.vector.is_some(),
            // A window on the clock of when a thing happened asks for what held then: that its time is over closes
            // no claim.
            asks_what_held: window.is_some_and(|window| window.clock != Clock::Learned),
            lists: Vec::new(),
            ranks: thinks.then(Vec::new),
            set: BTreeMap::new(),
            placed: None,
            narrowed: false,
            spread: None,
            cut_to_rows: false,
            packed: false,
            by_time: false,
            ranked: 0,
            withheld: BTreeSet::new(),
            dropped: None,
            gated: BTreeMap::new(),
            cuts: Vec::new(),
            past_budget: BTreeSet::new(),
            why: Vec::new(),
            ceilings: Vec::new(),
            reads: Vec::new(),
            words_cache: RefCell::new(HashMap::new()),
            sources_cache: RefCell::new(HashMap::new()),
            corpus_stats_cache: HashMap::new(),
        }
    }

    /// Borrow the cached document text for span validation and program input.
    pub(super) fn with_words_cached<R>(
        &self,
        key: &RowKey,
        row: &Row,
        use_words: impl FnOnce(&str) -> R,
    ) -> R {
        if let Some((text, _)) = self.words_cache.borrow().get(key) {
            return use_words(text);
        }
        let read = words_and_document_version_of(self.asked.core, self.asked.view, key, row);
        let out = use_words(&read.0);
        self.words_cache.borrow_mut().insert(key.clone(), read);
        out
    }

    /// Links and packing share one source read per row at the current search depth.
    pub(super) fn sources_of_cached(&self, key: &RowKey) -> SourcesOf {
        if let Some(cached) = self.sources_cache.borrow().get(key) {
            return cached.clone();
        }
        let sources = self
            .asked
            .core
            .memory()
            .sources_of(self.asked.view, key)
            .unwrap_or_default();
        self.sources_cache
            .borrow_mut()
            .insert(key.clone(), sources.clone());
        sources
    }

    /// The enclosing ask fixes the scope of every term count in this run.
    pub(super) fn corpus_stats_cached(&mut self, terms: Vec<String>) -> Option<&WordCorpusStats> {
        let asked = self.asked;
        self.corpus_stats_cache
            .entry(terms)
            .or_insert_with_key(|terms| {
                asked.core.memory().word_corpus_stats(asked.view, &[], asked.counts_inside, terms)
            })
            .as_ref()
    }

    fn rounds(mut self, plan: &Plan) -> Result<Option<Answered>, Refusal> {
        let mut instead: (Option<Vec<Leg>>, bool) = (None, false);
        let mut at = 0;
        while let Some(round) = plan.rounds.get(at).or(plan.rounds.last()) {
            at += 1;
            let n = u32::try_from(at).unwrap_or(u32::MAX);
            let (legs, of_a_program) = std::mem::take(&mut instead);
            let legs = legs.as_deref().unwrap_or(&round.gather);
            let in_time = self.gather(n, legs, of_a_program)?;
            self.fold();
            let decision = match &round.process {
                Process::Fixed(decision) => {
                    // Past the deadline with nothing read yet, the plan goes on to the act's first read.
                    let goes_on =
                        in_time || !self.begun && matches!(decision.next, Next::Again { .. });
                    goes_on.then_some(Ok(Cow::Borrowed(decision)))
                }
                // The first program is asked whatever the act has spent, as the first leg is made.
                _ if (self.begun || n > 1) && self.past_deadline() => None,
                Process::Program(program) => {
                    let decided = self.decide(n, program, None, &[]);
                    Some(decided.map(Cow::Owned))
                }
                Process::ProgramShown {
                    characters,
                    program,
                } => {
                    let decided = self.decide(n, program, Some(*characters), &[]);
                    Some(decided.map(Cow::Owned))
                }
                Process::ProgramShownMore {
                    characters,
                    more,
                    program,
                } => {
                    let decided = self.decide(n, program, *characters, more);
                    Some(decided.map(Cow::Owned))
                }
                Process::Block(block) => Some(self.ask_block(n, block).map(Cow::Owned)),
            };
            let decision = match decision.transpose() {
                Ok(decision) => decision,
                Err(word) => {
                    self.not_run(n, PROCESS, word);
                    return Ok(None);
                }
            };
            let ends = || plan::of_effort(self.asked.effort).end().map(Cow::Borrowed);
            let Some(decision) = decision.or_else(ends) else {
                break;
            };
            let last = !matches!(decision.next, Next::Again { .. });
            if self.operate(n, &decision.operations, last)? {
                return Ok(Some(self.abstained()));
            }
            if decision.next == Next::Nothing {
                self.withheld.extend(self.set.keys().cloned());
                return Ok(Some(self.abstained()));
            }
            let Next::Again { gather } = &decision.next else {
                while let Some(legs) = self.goes_deeper(&decision) {
                    at += 1;
                    self.gather(n, &legs, of_a_program)?;
                    self.fold();
                    if self.operate(n, &decision.operations, last)? {
                        return Ok(Some(self.abstained()));
                    }
                }
                break;
            };
            instead = (
                gather.clone(),
                gather.is_some() && round.process.is_program(),
            );
            self.go_again();
            self.stopped.clear();
            self.rest.clear();
        }
        self.finish(at).map(Some)
    }

    /// Replay only truncated legs, then repeat the decision over the combined set.
    fn goes_deeper(&mut self, decision: &Decision) -> Option<Vec<Leg>> {
        if !self.by_budget || !self.asked.holds_for_more(&decision.operations) {
            return None;
        }
        self.serve();
        if self.stopped.is_empty() {
            // No leg goes on, and to read the rows nearest now for as many as before would find the same.
            self.rows = self.rows.max(self.near_read_for);
        }
        let more = self.more_near || !self.stopped.is_empty();
        if self.full || !more || self.rows >= MAX_SEARCH_LIMIT || self.past_deadline() {
            return None;
        }
        // A deeper budget pass prepares every offered row anew, including its source list.
        // Text and corpus stats belong to the immutable view, not the depth of the search.
        self.sources_cache.get_mut().clear();
        self.rows = self.deeper();
        self.read_wanted = self.rows.saturating_add(self.asked.passed_over.len());
        let legs = std::mem::take(&mut self.stopped);
        self.narrowed = false;
        self.go_again();
        Some(legs)
    }

    fn deeper(&self) -> usize {
        let read = self.rows.max(self.asked.keys.list_depth);
        let deeper = read.saturating_mul(PER_SCAN_CAP_FACTOR);
        deeper.min(MAX_SEARCH_LIMIT)
    }

    fn is_deeper(&self) -> bool {
        self.by_budget && self.rows > ROWS_AT_FIRST
    }

    /// A missing exact hit and a failed program both fall back to the effort plan.
    fn decide(
        &mut self,
        round: u32,
        program: &ProgramStep,
        characters: Option<u32>,
        more: &[ShownMore],
    ) -> Result<Decision, Name> {
        if round > PROGRAM_ROUNDS_AT_MOST {
            return Err(words::STEP_NOT_RUN);
        }
        let decision = self.ask_program(round, program, characters, more)?;
        match decision.next {
            Next::NoExactHit => Err(words::NO_EXACT_HIT),
            _ => Ok(decision),
        }
    }

    /// The first leg always gets a chance to run.
    pub(super) fn out_of_time(&mut self) -> bool {
        self.begun && self.past_deadline()
    }

    pub(super) fn past_deadline(&mut self) -> bool {
        past_deadline(self.asked.core, self.asked.deadline, &mut self.why)
    }

    /// Reserve time for sending the reply under a caller-specified deadline.
    fn too_late(&mut self) -> bool {
        let (core, named) = (self.asked.core, self.asked.named_deadline);
        late_and_named(core, named, TO_ANSWER_MS, &mut self.why)
    }

    fn not_run(&mut self, round: u32, step: &str, word: Name) {
        let deeper = self.is_deeper();
        if let Some(ran) = &mut self.ran {
            let step = step.into();
            let not_run = NotRun { round, step, word };
            if !deeper || !ran.not_run.contains(&not_run) {
                ran.not_run.push(not_run);
            }
        }
    }

    /// A deadline stops subsequent legs, including a leg whose embedding finished late.
    fn gather(&mut self, round: u32, legs: &[Leg], of_a_program: bool) -> Result<bool, Refusal> {
        let unseeded = |leg: &Leg| {
            leg.seeds.is_empty() && Own::of(&leg.read).is_some_and(Own::starts_from_rows)
        };
        let from_best = self.asked.args.seeds.is_empty() && legs.iter().any(unseeded);
        // Implicit walk seeds include the best rows from the previous round and the leading word
        // hits. Continue must reuse the same seeds, including rows already served.
        let mut best: Vec<RowKey> = Vec::new();
        if from_best {
            // A retry must start from matches alone. Starting from its own neighbors would extend
            // the walk by another hop.
            let seeds =
                |placed: &&Placed| !self.is_deeper() || self.set[&placed.key].matched(&self.lists);
            let placed = self.placed.iter().flatten().filter(seeds);
            best.extend(placed.take(self.rows).map(|placed| placed.key.clone()));
        }
        for leg in legs {
            if self.out_of_time() {
                return Ok(false);
            }
            // Program-supplied leg names can contain private data. Report only the read or a
            // missing-step refusal.
            let name = if of_a_program {
                leg.read.as_str()
            } else {
                leg.name()
            };
            let own_kinds = (!leg.kinds.is_empty()).then(|| kinds_asked(&leg.kinds));
            let told = self.why.len();
            let found = match self.make(leg, own_kinds.as_ref(), &best)? {
                Made::Found(found) => found,
                Made::Nothing => continue,
                Made::NotRun(word) => {
                    let unknown = of_a_program && word == words::STEP_NOT_RUN;
                    self.not_run(round, if unknown { PROCESS } else { name }, word);
                    continue;
                }
            };
            self.keep_ceilings(round, leg, told);
            // From more of the best rows a leg may find more, too. One that says its own number of rows is done.
            let from_as_many = from_best && unseeded(leg) && best.len() >= self.rows;
            let says_rows = leg.rows.is_some_and(|rows| rows != 0);
            if self.by_budget && !says_rows && (found.stopped || from_as_many) {
                self.stopped.push(leg.clone());
            }
            self.begun = true;
            let hits = found.rows.len() as u32;
            let own = Own::of(&leg.read);
            let read = own.and_then(Own::read);
            self.reads.extend(read.map(|read| ReadMade { read, hits }));
            if let Some(ran) = &mut self.ran {
                let leg = name.into();
                ran.legs.push(LegMade { round, leg, hits });
            }
            if found.unfit {
                self.not_run(round, name, words::SPAN_UNFIT);
            }
            if from_best && own == Some(Own::Words) {
                let of_words = found.rows.iter().take(self.rows);
                best.extend(of_words.map(|(key, _, _)| key.clone()));
            }
            let turns_only =
                own_kinds.is_some_and(|kinds| kinds.fold_mode() == FoldMode::TurnsOnly);
            self.join(leg, turns_only, found);
        }
        Ok(!std::mem::take(&mut self.late))
    }

    /// Keep each ceiling with its originating round and leg until the final reply.
    fn keep_ceilings(&mut self, round: u32, leg: &Leg, told: usize) {
        self.ceilings.retain(|(n, name, why)| {
            let of_another = (*n, name.as_str()) != (round, leg.name());
            of_another || matches!(why, Why::ReadCeiling { read, .. } if *read == Read::Time)
        });
        let met = self
            .why
            .extract_if(told.., |why| matches!(why, Why::ReadCeiling { .. }));
        self.ceilings
            .extend(met.map(|why| (round, leg.name().into(), why)));
    }

    fn tell_ceilings(&mut self) {
        let met = std::mem::take(&mut self.ceilings).into_iter();
        let rest = std::mem::take(&mut self.why);
        for why in met.map(|(.., why)| why).chain(rest) {
            if !self.why.contains(&why) {
                self.why.push(why);
            }
        }
    }

    fn join(&mut self, leg: &Leg, turns_only: bool, found: Listed) {
        let list = List {
            name: leg.name().into(),
            read: Own::of(&leg.read).and_then(Own::read),
            binding: super::arms::active_binding(leg),
            weight: f64::from(leg.weight.unwrap_or(1000)) / 1000.0,
            turns_only,
        };
        let held = self.lists.iter().position(|held| *held == list);
        let at = held.unwrap_or(self.lists.len());
        if held.is_none() {
            self.lists.push(list);
        }
        if let Some(ranks) = &mut self.ranks {
            ranks.resize_with(self.lists.len(), HashMap::new);
            ranks[at].extend(ranks_of(&found.rows));
        }
        for (key, row, score) in found.rows {
            let span = found.spans.get(&key).map(|span| (at, *span));
            let candidate = self.set.entry(key).or_insert_with(|| Candidate::of(row));
            candidate.find(at, score);
            candidate.spans.remove(&at);
            candidate.spans.extend(span);
        }
    }

    fn fold(&mut self) {
        fold_into_turns(self.asked, &mut self.set, &mut self.gated);
        let lists = &self.lists;
        if lists.iter().any(|list| list.turns_only) {
            // A leg that names turns and not messages finds a message as its turn or not at all.
            let as_itself = |at: usize| lists.get(at).is_none_or(|list| !list.turns_only);
            self.set.retain(|_, c| {
                if c.row.kind.as_str() != MESSAGE {
                    return true;
                }
                c.finds.retain(|(at, _)| as_itself(*at));
                !c.finds.is_empty()
            });
        }
        self.drop_places();
    }

    fn go_again(&mut self) {
        let mut placed = self.take_placed();
        for placed in &mut placed {
            placed.served = None;
        }
        self.placed = Some(placed);
        self.settle();
        (self.cut_to_rows, self.packed) = (false, false);
    }

    fn serve(&mut self) {
        if !self.cut_to_rows {
            self.cut(None, true);
        }
        if !self.packed {
            self.pack(None, true);
        }
    }

    fn finish(mut self, rounds: usize) -> Result<Answered, Refusal> {
        self.serve();
        self.tell_ceilings();
        // The last look: a read cut on its way ends past the deadline, and so does this reply.
        self.too_late();
        let mut placed = self.placed.take().unwrap_or_default();
        if self.by_time {
            let time_of = |(row, _): &(Served, ServedText)| row.occurred.unwrap_or(row.learned);
            placed.sort_by_key(|placed| {
                let said = placed.at.map(Moment);
                said.or(placed.served.as_ref().map(time_of))
            });
        }
        let served = placed.into_iter().filter_map(|placed| placed.served);
        let (rows, texts): (Vec<Served>, Vec<ServedText>) = served.unzip();
        let words = self.words_cache.get_mut();
        let document_versions = document_versions_of(&rows, |key| words.get_mut(key)?.1.take());
        let at_most = MAX_SEARCH_LIMIT as u32;
        let ceiling = Why::RowsCeiling { at_most };
        if self.by_budget && rows.len() >= MAX_SEARCH_LIMIT && !self.why.contains(&ceiling) {
            self.why.push(ceiling);
        }
        let asked = self.asked;
        let vectors = vectors_of(asked.args.include_vectors, asked.core, asked.view, &rows);
        if vectors.is_some() {
            self.too_late();
        }
        let mut cut = cut_of_the_gate(self.gated);
        cut.extend(self.cuts.into_iter().map(|cut| (cut, None)));
        // A row may return in a later round. Count it once, preferring served over cut over
        // withheld. A single-round recent filler retains its original withholding count.
        let before = &self.asked.passed_over;
        let mut named: HashSet<RowKey> = rows.iter().map(|row| row.key.clone()).collect();
        cut.retain(|(cut, _)| !before.contains(&cut.key) && named.insert(cut.key.clone()));
        let (cut, replaced_by) = said_of_cuts(cut);
        let mut withheld = self.withheld;
        withheld.retain(|key| !before.contains(key) && (rounds == 1 || !named.contains(key)));
        let mark = match () {
            _ if self
                .why
                .iter()
                .any(|why| matches!(why, Why::Deadline { .. })) =>
            {
                Mark::Partial
            }
            _ if self.why.is_empty() && self.dropped.is_none() => Mark::Full,
            _ => Mark::Degraded,
        };
        let only_floor =
            self.ranked == 0 && cut.is_empty() && !withheld.is_empty() && mark != Mark::Partial;
        let empty = empty_reason(
            !rows.is_empty(),
            only_floor.then_some(EmptyReason::BelowThreshold),
            self.ranked,
        );
        let form = self.asked.form;
        let reply = Reply {
            mark,
            why: self.why,
            effort: self.asked.effort.name().into(),
            text: form.map(|form| render::rows_in_form(form, &rows, &texts)),
            served_as: said_of(texts, self.spread),
            rows,
            cut,
            withheld_by_floor: withheld.len() as u32,
            empty: empty.map(|reason| empty_of(reason, self.dropped)),
            reads: self.reads,
            replaced_by,
            vectors,
            document_versions,
            ..Reply::default()
        };
        Ok((reply, self.past_budget))
    }

    /// A deadline can hide evidence. Report partial instead of abstaining.
    fn abstained(mut self) -> Answered {
        self.tell_ceilings();
        let late = self.too_late();
        let (mark, reason) = match late {
            true => (Mark::Partial, None),
            false => (Mark::Abstained, Some(Why::NoEvidence)),
        };
        let empty = empty_reason(
            false,
            (!late).then_some(EmptyReason::BelowThreshold),
            self.ranked,
        );
        let told = self.why.into_iter().filter(|why| match why {
            Why::ReadCeiling { .. } => true,
            Why::Deadline { .. } => late,
            _ => false,
        });
        let (cut, replaced_by) = said_of_cuts(cut_of_the_gate(self.gated));
        // As in a reply that serves rows, one that a step before this one served is not counted.
        let withheld = self.withheld.difference(&self.asked.passed_over).count();
        let reply = Reply {
            mark,
            why: reason.into_iter().chain(told).collect(),
            effort: self.asked.effort.name().into(),
            reads: self.reads,
            cut,
            withheld_by_floor: withheld as u32,
            empty: empty.map(|reason| empty_of(reason, None)),
            replaced_by,
            ..Reply::default()
        };
        (reply, BTreeSet::new())
    }
}
