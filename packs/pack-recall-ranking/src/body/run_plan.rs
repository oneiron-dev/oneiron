//! The one runner of a plan (`crate::plan`), an effort's own, one the caller handed in or a saved one. A round makes its
//! legs in order (`arms`) and joins what they find to the set, folds the messages into their turns, asks its process
//! (`program_step` where that is logic), does the operations it answers in order, and goes where `next` says.
//!
//! What no plan has a word for stands here: every read goes through the act's view and the status gate, a row is
//! served once, a number past a ceiling of the code is lowered to it, and past the deadline no leg starts.

mod operations;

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

/// Ceiling of the code on how often the programs of one plan are asked (rule 5: it keeps the process alive). Each has
/// its own fuel, but a search with no deadline has nothing else that ends a program that always goes again.
const PROGRAM_ROUNDS_AT_MOST: u32 = 1 << 7;

/// How many rows an ask is read for at first, where the reader's budget alone cuts them.
pub(super) const ROWS_AT_FIRST: usize = 20;

/// What `NotRun` calls the process of a round.
pub(super) const PROCESS: &str = "process";

/// What the vault's own embedder made of the words it was asked for, each asked once: the vector and its space, or
/// nothing.
pub(super) type Embedded = RefCell<HashMap<String, Option<(Vec<f32>, Id)>>>;

/// What a plan is run over: the act, and the ask with every word it names read.
pub(super) struct Ask<'a> {
    pub(super) cx: &'a ActContext,
    pub(super) view: &'a dyn View,
    pub(super) core: &'a dyn CoreCalls,
    pub(super) args: &'a AskArgs,
    pub(super) keys: &'a Keys,
    pub(super) effort: Effort,
    pub(super) form: Option<ReplyForm>,
    /// In milliseconds; `None`: the act has no deadline.
    pub(super) deadline: Option<u64>,
    /// The deadline its caller named, where the core holds its reads to it: it binds the act to its end. An effort's own
    /// only keeps a further leg from being made.
    pub(super) named_deadline: Option<u64>,
    /// The reader's budget in force, in tokens; 0: no cut.
    pub(super) budget: u64,
    /// The longest a row's words are served whole, in tokens; 0: whole rows.
    pub(super) longest: usize,
    /// The kinds asked (old `memory/recall/selection.rs`): a list that names turns and not messages also reads
    /// messages, to come back as their turns (`filter_kinds`).
    pub(super) kinds: AskedKinds,
    pub(super) filter_kinds: Vec<Name>,
    /// Only rows inside one of these places; empty: wherever the asker reads. A whole search that is one leg has those its
    /// leg and its ask both name.
    pub(super) inside: &'a [Place],
    /// The places each read is told of before it counts or scores, so that a row outside them is as one the vault does not
    /// hold: those of the ask, or of an arm asked by itself. What a leg names besides is a choice among what was found.
    pub(super) counts_inside: &'a [Place],
    /// Only rows whose own fields hold each of these; empty, as in every `recall.ask`: whatever they hold. A whole search
    /// that is one leg may name some.
    pub(super) fields: &'a BTreeMap<String, String>,
    /// The rows a step already served, passed over by key.
    pub(super) passed_over: BTreeSet<RowKey>,
    /// Shared with every search made inside this one.
    pub(super) embedded: &'a Embedded,
}

/// A reply, and the rows of its `cut` each longer than the reader's WHOLE budget.
pub(super) type Answered = (Reply, BTreeSet<RowKey>);

impl Ask<'_> {
    /// Runs `plan` to its reply; what the reply is to say of the plan goes to `ran`. `None`: the plan came to a program
    /// that did not run, or that found nothing holding what was asked for to the letter, which `ran` names.
    pub(super) fn run(
        &self,
        plan: &Plan,
        ran: Option<&mut PlanRan>,
    ) -> Result<Option<Answered>, Refusal> {
        Run::of(self, Some(plan), ran).rounds(plan)
    }

    /// How many tokens a pack that `said` so many itself cuts the rows to; 0: no cut. The caller's number wins over the
    /// plan's, which never passes the budget in force.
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

    /// Whether an ask that no number of rows cuts is read in steps, each deeper, until the reader's budget is full
    /// (`Run::goes_deeper`), or once, to the ceiling of the code: with no budget to fill, every step before the ceiling
    /// is read for nothing. One that `says_0` wants each leg made for so many rows: it goes in steps only where its
    /// caller or the Setting names the budget, and where a deeper step makes all of its legs again. A leg by itself, and
    /// a plan whose end is not known or holds for no more rows, are read as for the first step, unless 0 is said.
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
    /// The row as it is served, once the reader's budget took it, and whether its text is all of its words.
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

/// The place of each row of a list in it, from 0. A message's is its turn's too, for the turn takes in what was found of
/// it (`fold_into_turns`).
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

/// One run of one plan: the set as it stands, and what the reply will say of how it came to stand so.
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
    /// How many rows a read is to find.
    pub(super) read_wanted: usize,
    /// Something was read: from here on the deadline holds.
    pub(super) begun: bool,
    /// The deadline passed while the question of a leg of this round was embedded, and that leg was not made.
    pub(super) late: bool,
    /// The words asked with: the ask's, then those its legs say of their own. A passage bears on them.
    pub(super) words: Vec<String>,
    /// The space of the vectors the legs read by.
    pub(super) space: Option<Id>,
    /// Somebody asked by words, a vector, a window or a seed.
    pub(super) question_named: bool,
    pub(super) asks_what_held: bool,
    /// The lists of the blend, one for the legs of one name.
    pub(super) lists: Vec<List>,
    /// The place of each row in each of them, from 0. Kept only where the logic of a step is told of it.
    pub(super) ranks: Option<Vec<HashMap<RowKey, u32>>>,
    pub(super) set: BTreeMap<RowKey, Candidate>,
    /// The order the set was last given; a row found since has no place in it yet.
    pub(super) placed: Option<Vec<Placed>>,
    /// An operation took rows out of `placed`: the set is what still has a place.
    narrowed: bool,
    /// Over how many stretches of time the rows were spread; `None`: the caller asked for no spread.
    spread: Option<u32>,
    /// The order the set stands in was cut to the rows asked.
    cut_to_rows: bool,
    packed: bool,
    by_time: bool,
    /// The most rows that stood in an order.
    ranked: usize,
    /// The rows the floors withheld, each once, however many rounds found it.
    withheld: BTreeSet<RowKey>,
    dropped: Option<DroppedFor>,
    /// The claims the status gate kept out of every read, each with its reason.
    pub(super) gated: BTreeMap<RowKey, Gated>,
    cuts: Vec<Cut>,
    past_budget: BTreeSet<RowKey>,
    pub(super) why: Vec<Why>,
    /// The ceilings the legs met, each with the round and the name of the leg that met it, in the order they were met:
    /// `why` says them once the reply is made (`tell_ceilings`).
    ceilings: Vec<(u32, String, Why)>,
    pub(super) reads: Vec<ReadMade>,
    /// Per-run immutable-view caches eliminating redundant CRDT folds, `sources_of` lookups, and
    /// `word_corpus_stats` scans across rounds, `rows_shown`, `Order::fits`, `links`, and `make_ready`.
    words_cache: RefCell<HashMap<RowKey, (String, Option<Version>)>>,
    sources_cache: RefCell<HashMap<RowKey, SourcesOf>>,
    corpus_stats_cache: RefCell<HashMap<Vec<String>, Option<WordCorpusStats>>>,
}

impl<'a> Run<'a> {
    /// A run that has read nothing yet. `plan`: the one it is to go by; `None`: it makes one leg and no more.
    pub(super) fn of(
        asked: &'a Ask<'a>,
        plan: Option<&Plan>,
        ran: Option<&'a mut PlanRan>,
    ) -> Run<'a> {
        // The caller's rows under the ceiling of the code: 0 (no cut) and a number past it serve at most the ceiling,
        // and a reply that meets it says so. Where no number cuts them the reader's budget does (`goes_deeper`).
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
            // A step's rows already served are read again to be passed over: the read stays under the same ceiling.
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
            corpus_stats_cache: RefCell::new(HashMap::new()),
        }
    }

    /// Reads `words_of` at most once per `RowKey` for this run's immutable view and passes a borrow
    /// to `use_words`, avoiding both duplicate CRDT document folds and unnecessary full-text clones.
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

    /// Owned copy of `words_of` served from this run's cache.
    pub(super) fn words_of_cached(&self, key: &RowKey, row: &Row) -> String {
        self.with_words_cached(key, row, str::to_owned)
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

    /// Reads `word_corpus_stats` at most once per term list for this run's immutable view and `counts_inside`.
    pub(super) fn corpus_stats_cached(&self, terms: Vec<String>) -> Option<WordCorpusStats> {
        if let Some(cached) = self.corpus_stats_cache.borrow().get(&terms) {
            return cached.clone();
        }
        let stats = self.asked.core.memory().word_corpus_stats(
            self.asked.view,
            &[],
            self.asked.counts_inside,
            &terms,
        );
        self.corpus_stats_cache
            .borrow_mut()
            .insert(terms, stats.clone());
        stats
    }

    fn rounds(mut self, plan: &Plan) -> Result<Option<Answered>, Refusal> {
        // The legs a decision asked for in place of its next round's own, and whether a program decided it.
        let mut instead: (Option<Vec<Leg>>, bool) = (None, false);
        let mut at = 0;
        // After the last round, the last again.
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
            // Past the deadline what was gathered goes through the operations of the effort's own plan.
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
                    // To the reply this is one round more: a row withheld before may be found again.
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
            // What stopped short in this round is no leg of the next.
            self.stopped.clear();
            self.rest.clear();
        }
        self.finish(at).map(Some)
    }

    /// Where the reader's budget alone cuts the rows and those served leave it room: the legs that stopped with more to
    /// find, to be made again deeper, and their decision done anew over every row found. `None`: the budget is full,
    /// nothing stopped short, or the ceiling of the code is met.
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
        // The set stays whole: the rows a step passes over are of it.
        self.narrowed = false;
        self.go_again();
        Some(legs)
    }

    /// How many rows the next deeper read is for.
    fn deeper(&self) -> usize {
        let read = self.rows.max(self.asked.keys.list_depth);
        let deeper = read.saturating_mul(PER_SCAN_CAP_FACTOR);
        deeper.min(MAX_SEARCH_LIMIT)
    }

    /// Whether the round is being made again, deeper.
    fn is_deeper(&self) -> bool {
        self.by_budget && self.rows > ROWS_AT_FIRST
    }

    /// What the program of a round decided, shown so many of the first `characters` of each row's text (`None`: all of
    /// them) and whatever `more` its step names. `Err`: the word it is named by in the reply, for which the effort's own
    /// plan answers.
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

    /// Whether the act has spent its deadline; the first leg is made whatever it has spent.
    pub(super) fn out_of_time(&mut self) -> bool {
        self.begun && self.past_deadline()
    }

    pub(super) fn past_deadline(&mut self) -> bool {
        past_deadline(self.asked.core, self.asked.deadline, &mut self.why)
    }

    /// Whether this reply comes too late to be with its caller by the deadline it named, which `why` then says.
    fn too_late(&mut self) -> bool {
        let (core, named) = (self.asked.core, self.asked.named_deadline);
        late_and_named(core, named, TO_ANSWER_MS, &mut self.why)
    }

    fn not_run(&mut self, round: u32, step: &str, word: Name) {
        let deeper = self.is_deeper();
        if let Some(ran) = &mut self.ran {
            let step = step.into();
            let not_run = NotRun { round, step, word };
            // What a leg made again deeper says again is said once.
            if !deeper || !ran.not_run.contains(&not_run) {
                ran.not_run.push(not_run);
            }
        }
    }

    /// Makes the legs of a round, in order, and joins what each finds to the set. `false`: the deadline was past
    /// before one of them, or once its question was embedded: it was not made, nor any after it but a first read.
    fn gather(&mut self, round: u32, legs: &[Leg], of_a_program: bool) -> Result<bool, Refusal> {
        let unseeded = |leg: &Leg| {
            leg.seeds.is_empty() && Own::of(&leg.read).is_some_and(Own::starts_from_rows)
        };
        let from_best = self.asked.args.seeds.is_empty() && legs.iter().any(unseeded);
        // What a walk starts from when nobody names a seed: the best rows of the set as the round before left it, and
        // the word read's best rows, as many as the reply may serve. The rows a Continue passes over stay among them,
        // so it walks from the rows its ask walked from.
        let mut best: Vec<RowKey> = Vec::new();
        if from_best {
            // A walk made again starts from the rows that match alone: those it brought itself would take it a link
            // further than its plan says.
            let seeds =
                |placed: &&Placed| !self.is_deeper() || self.set[&placed.key].matched(&self.lists);
            let placed = self.placed.iter().flatten().filter(seeds);
            best.extend(placed.take(self.rows).map(|placed| placed.key.clone()));
        }
        for leg in legs {
            if self.out_of_time() {
                return Ok(false);
            }
            // The reply never repeats a name a program gave: that may hold what the program read. Of its leg it says the
            // read, and of a read the vault does not have, that a step of the program was not run.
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

    /// Keeps the ceilings a leg met, those `why` holds from `told` on, as that leg's own. Made again, a leg says anew what
    /// stopped it, and nothing of what stopped another. The ceiling of a window stands: a window is not read again.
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

    /// Says in `why` the ceilings the legs met, before the rest and each once.
    fn tell_ceilings(&mut self) {
        let met = std::mem::take(&mut self.ceilings).into_iter();
        let rest = std::mem::take(&mut self.why);
        for why in met.map(|(.., why)| why).chain(rest) {
            if !self.why.contains(&why) {
                self.why.push(why);
            }
        }
    }

    /// Joins the rows a leg found to the set, under the list of its name.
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

    /// A message hit folds into its turn before any operation, so one reply never holds both.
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

    /// Another round starts from the set as it stands: the rows it finds join it, and it is cut and served anew.
    fn go_again(&mut self) {
        let mut placed = self.take_placed();
        for placed in &mut placed {
            placed.served = None;
        }
        self.placed = Some(placed);
        self.settle();
        (self.cut_to_rows, self.packed) = (false, false);
    }

    /// Puts the set as it stands under the rows asked and the reader's budget, whatever the plan said of them.
    fn serve(&mut self) {
        if !self.cut_to_rows {
            self.cut(None, true);
        }
        if !self.packed {
            self.pack(None, true);
        }
    }

    /// The reply over the set as it stands.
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
            // Reading them took its time, too.
            self.too_late();
        }
        let mut cut = cut_of_the_gate(self.gated);
        cut.extend(self.cuts.into_iter().map(|cut| (cut, None)));
        // A row cut or withheld may be found again. The reply tells of it once: where it is served, in this step or in
        // one before it, else in `cut`, else in the count of the withheld. After one round alone a withheld row is found
        // again only as one of the rows nearest now, and stays counted, as the efforts have always counted it.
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

    /// Nothing bears on the question: no row is served, and the rows the floors withheld are counted. Of reads the deadline
    /// cut nobody knows that they hold no evidence: that reply is `partial`. That deadline, or a ceiling a read met, is
    /// named after the reason of the mark.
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
