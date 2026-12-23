//! The one runner of a plan (`crate::plan`), an effort's own or one the caller wrote. A round makes its legs in order
//! and joins what they find to the set, folds the messages into their turns, asks its process, does the operations it
//! answers in order, and goes where `next` says.
//!
//! What no plan has a word for stands here: every read goes through the act's view and the status gate, a row is
//! served once, a number past a ceiling of the code is lowered to it, and past the deadline no leg starts.

mod operations;

use super::ask::{
    Candidate, Gated, Hits, List, PER_SCAN_CAP_FACTOR, cut_of_the_gate, empty_of, fold_into_turns,
    kinds_asked, kinds_read, millis_left, past_deadline, read_by_window, read_until_enough,
    rows_under_ceiling, said_of,
};
use super::plan_of::own_read;
use super::walk::{self, Walk};
use super::{Keys, render};
use crate::effort_plan::Effort;
use crate::empty_reply::{DroppedFor, EmptyReason, empty_reason};
use crate::forms::{AskArgs, Clock, Cut, Mark, Read, ReadMade, Reply, Served, ServedText, Why};
use crate::plan::{self, Decision, Leg, LegMade, Next, NotRun, Plan, PlanRan, Process};
use crate::reply_presentation::ReplyForm;
use crate::time_score::{fusion_fetch_limit, scoped_word_read_limit};
use crate::turn_fold::{AskedKinds, FoldMode, MESSAGE};
use crate::words;
use core_pack_api::base::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::memory::{Filter, Query};
use core_pack_api::rows::scope::Moment;
use core_pack_api::rows::store::{Row, RowKey, View};
use core_pack_api::{ActContext, CoreCalls};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

/// The word of a walk's own that says how many links it goes (`Leg::with`).
pub(super) const LINKS: &str = "links";
/// What `NotRun` calls the process of a round.
const PROCESS: &str = "process";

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
    /// The reader's budget in force, in tokens; 0: no cut.
    pub(super) budget: u64,
    /// The kinds asked (old `memory/recall/selection.rs`): a list that names turns and not messages also reads
    /// messages, to come back as their turns (`filter_kinds`).
    pub(super) kinds: AskedKinds,
    pub(super) filter_kinds: Vec<Name>,
    /// The rows a step already served, passed over by key.
    pub(super) passed_over: BTreeSet<RowKey>,
}

/// A reply, and the rows of its `cut` each longer than the reader's WHOLE budget.
pub(super) type Answered = (Reply, BTreeSet<RowKey>);

impl Ask<'_> {
    /// Runs `plan` to its reply; what the reply is to say of the plan goes to `ran`. `None`: the plan came to a
    /// process this body does not run, which `ran` names.
    pub(super) fn run(
        &self,
        plan: &Plan,
        ran: Option<&mut PlanRan>,
    ) -> Result<Option<Answered>, Refusal> {
        // The caller's rows under the ceiling of the code: 0 (no cut) and a number past it serve at most the ceiling,
        // and a reply that meets it says so.
        let said = self.args.rows.or(plan.rows());
        let depth = self.keys.list_depth;
        let (rows, lowered) = rows_under_ceiling(said.unwrap_or(self.keys.rows_default), depth);
        let (question, window) = (self.args.question.trim(), self.args.window);
        Run {
            asked: self,
            ran,
            rows,
            lowered,
            // A step's rows already served are read again to be passed over: the read stays under the same ceiling.
            read_wanted: rows.saturating_add(self.passed_over.len()),
            words: vec![question],
            embedded: HashMap::new(),
            late: false,
            space: self.args.vector_space,
            question_named: !question.is_empty() || self.args.vector.is_some(),
            // A window on the clock of when a thing happened asks for what held then: that its time is over closes
            // no claim.
            asks_what_held: window.is_some_and(|window| window.clock != Clock::Learned),
            lists: Vec::new(),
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
            reads: Vec::new(),
        }
        .rounds(plan)
    }

    /// Over how many stretches of time the caller has the rows spread, where it does.
    fn stretches(&self) -> Option<u32> {
        let said = self.args.spread_stretches;
        said.filter(|stretches| *stretches > 0)
    }

    /// How many links a walk goes: what its leg says, else what the effort's own plan says, else one.
    fn links(&self, leg: &Leg) -> u32 {
        let said = |leg: &Leg| leg.with.get(LINKS)?.parse().ok();
        let of_effort = || {
            let own = plan::of_effort(self.effort).rounds.iter();
            own.flat_map(|round| &round.gather).find_map(said)
        };
        said(leg).or_else(of_effort).unwrap_or(1)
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
            served: None,
        }
    }
}

/// One run of one plan: the set as it stands, and what the reply will say of how it came to stand so.
struct Run<'a> {
    asked: &'a Ask<'a>,
    /// What the reply says of a plan the caller handed in; `None`: an effort's own, of which it says nothing.
    ran: Option<&'a mut PlanRan>,
    /// How many rows the reply serves at most, and whether the ceiling of the code lowered it to that.
    rows: usize,
    lowered: bool,
    /// How many rows a read is to find.
    read_wanted: usize,
    /// The words asked with: the ask's, then those its legs say of their own. A passage bears on them.
    words: Vec<&'a str>,
    /// What the vault's own embedder made of the words it was asked for, each asked once.
    embedded: HashMap<&'a str, Option<(Vec<f32>, Id)>>,
    /// The deadline passed while the question of a leg of this round was embedded, and that leg was not made.
    late: bool,
    /// The space of the vectors the legs read by.
    space: Option<Id>,
    /// Somebody asked by words, a vector, a window or a seed.
    question_named: bool,
    asks_what_held: bool,
    /// The lists of the blend, one for the legs of one name.
    lists: Vec<List<'a>>,
    set: BTreeMap<RowKey, Candidate>,
    /// The order the set was last given; a row found since has no place in it yet.
    placed: Option<Vec<Placed>>,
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
    gated: BTreeMap<RowKey, Gated>,
    cuts: Vec<Cut>,
    past_budget: BTreeSet<RowKey>,
    why: Vec<Why>,
    reads: Vec<ReadMade>,
}

impl<'a> Run<'a> {
    fn rounds(mut self, plan: &'a Plan) -> Result<Option<Answered>, Refusal> {
        let mut instead: Option<&[Leg]> = None;
        let mut at = 0;
        // After the last round, the last again.
        while let Some(round) = plan.rounds.get(at).or(plan.rounds.last()) {
            at += 1;
            let n = u32::try_from(at).unwrap_or(u32::MAX);
            let legs = instead.take().unwrap_or(&round.gather);
            let decision = match &round.process {
                Process::Fixed(decision) => {
                    // Past the deadline with nothing read yet, the plan goes on to the act's first read.
                    let goes_on = self.gather(n, legs)
                        || self.reads.is_empty() && matches!(decision.next, Next::Again { .. });
                    goes_on.then_some(decision)
                }
                Process::Program(_) if self.out_of_time() => None,
                Process::Program(_) => {
                    self.not_run(n, PROCESS);
                    return Ok(None);
                }
            };
            self.fold();
            // Past the deadline what was gathered goes through the operations of the effort's own plan.
            let ends = || plan::of_effort(self.asked.effort).end();
            let Some(Decision { operations, next }) = decision.or_else(ends) else {
                break;
            };
            let last = !matches!(next, Next::Again { .. });
            if self.operate(operations, last)? || *next == Next::Nothing {
                return Ok(Some(self.abstained()));
            }
            let Next::Again { gather } = next else { break };
            instead = gather.as_deref();
            self.go_again();
        }
        self.finish(at).map(Some)
    }

    /// Whether the act has spent its deadline; the first leg is made whatever it has spent.
    fn out_of_time(&mut self) -> bool {
        !self.reads.is_empty() && past_deadline(self.asked.core, self.asked.deadline, &mut self.why)
    }

    fn not_run(&mut self, round: u32, step: &str) {
        if let Some(ran) = &mut self.ran {
            ran.not_run.push(NotRun {
                round,
                step: step.into(),
                word: words::STEP_NOT_RUN,
            });
        }
    }

    /// Makes the legs of a round, in order, and joins what each finds to the set. `false`: the deadline was past
    /// before one of them, or once its question was embedded: it was not made, nor any after it but a first read.
    fn gather(&mut self, round: u32, legs: &'a [Leg]) -> bool {
        let unseeded = |leg: &Leg| own_read(&leg.read) == Some(Read::Walk) && leg.seeds.is_empty();
        let from_best = self.asked.args.seeds.is_empty() && legs.iter().any(unseeded);
        // What a walk starts from when nobody names a seed: the best rows of the set as the round before left it, and
        // the word read's best rows, as many as the reply may serve. The rows a Continue passes over stay among them,
        // so it walks from the rows its ask walked from.
        let mut best: Vec<RowKey> = Vec::new();
        if from_best {
            let placed = self.placed.iter().flatten().take(self.rows);
            best.extend(placed.map(|placed| placed.key.clone()));
        }
        for leg in legs {
            if self.out_of_time() {
                return false;
            }
            let Some(read) = own_read(&leg.read) else {
                self.not_run(round, leg.name());
                continue;
            };
            let own_kinds = (!leg.kinds.is_empty()).then(|| kinds_asked(&leg.kinds));
            let Some(found) = self.make(leg, read, own_kinds.as_ref(), &best) else {
                continue;
            };
            let hits = found.len() as u32;
            self.reads.push(ReadMade { read, hits });
            if let Some(ran) = &mut self.ran {
                let leg = leg.name().into();
                ran.legs.push(LegMade { round, leg, hits });
            }
            if from_best && read == Read::Words {
                best.extend(found.iter().take(self.rows).map(|(key, _, _)| key.clone()));
            }
            let turns_only =
                own_kinds.is_some_and(|kinds| kinds.fold_mode() == FoldMode::TurnsOnly);
            let list = List {
                name: leg.name(),
                read,
                weight: f64::from(leg.weight.unwrap_or(1000)) / 1000.0,
                turns_only,
            };
            let held = self.lists.iter().position(|held| *held == list);
            let at = held.unwrap_or(self.lists.len());
            if held.is_none() {
                self.lists.push(list);
            }
            for (key, row, score) in found {
                let candidate = self.set.entry(key).or_insert_with(|| Candidate::of(row));
                candidate.find(at, score);
            }
        }
        !std::mem::take(&mut self.late)
    }

    /// The words a leg asks by: its own, else the ask's. `None`: there are none.
    fn question_of(&mut self, leg: &'a Leg) -> Option<&'a str> {
        let of_the_ask = &self.asked.args.question;
        let words = leg.question.as_deref().unwrap_or(of_the_ask).trim();
        if words.is_empty() {
            return None;
        }
        self.question_named = true;
        if !self.words.contains(&words) {
            self.words.push(words);
        }
        Some(words)
    }

    /// The vector a leg reads by: the caller's, which is of the ask's own words and of no leg's; where the caller hands
    /// none, the one the vault's own embedder makes of the words the leg asks by, where one is bound. So all vectors of
    /// an ask are of one space. The wait for it takes at most half of what the deadline leaves, so that the reads after
    /// it have their time; one that took all of it leaves the round `late`.
    fn vector_of(&mut self, leg: &'a Leg) -> Option<Vec<f32>> {
        let words = self.question_of(leg);
        if let Some(vector) = &self.asked.args.vector {
            return leg.question.is_none().then(|| vector.clone());
        }
        let (words, core, deadline) = (words?, self.asked.core, self.asked.deadline);
        let embed = || core.question_vector(words, millis_left(core, deadline) / 2);
        let made = self.embedded.entry(words).or_insert_with(embed).clone();
        // An act's first read is made whatever it has spent, by a vector that came late too.
        let late = (made.is_none() || !self.reads.is_empty())
            && past_deadline(core, deadline, &mut self.why);
        self.late |= late;
        let (vector, space) = made.filter(|_| !late)?;
        self.space = Some(space);
        Some(vector)
    }

    /// What one leg finds, best first; `None`: it needs what the ask does not hold (words, a vector, a window), and is
    /// not made.
    fn make(
        &mut self,
        leg: &'a Leg,
        read: Read,
        own_kinds: Option<&AskedKinds>,
        best: &[RowKey],
    ) -> Option<Hits> {
        let asked = self.asked;
        let (args, core, view) = (asked.args, asked.core, asked.view);
        let inside = |row: &Row| leg.inside.iter().any(|place| row.place.is_inside(place));
        let wants = |row: &Row| {
            let kind = row.kind.as_str();
            asked.kinds.admits(kind)
                && own_kinds.is_none_or(|kinds| kinds.admits(kind))
                && (leg.inside.is_empty() || inside(row))
        };
        let kinds = own_kinds.unwrap_or(&asked.kinds);
        let filter = || Filter {
            kinds: match own_kinds {
                Some(kinds) => kinds_read(&leg.kinds, kinds),
                None => asked.filter_kinds.clone(),
            },
            // One place narrows the read itself; of several, `wants` keeps the rows.
            inside: match leg.inside.as_slice() {
                [place] => Some(*place),
                _ => None,
            },
            ..Filter::default()
        };
        let said = leg.rows.map(|rows| rows as usize).filter(|rows| *rows != 0);
        let wanted = said.unwrap_or(self.read_wanted);
        let depth = asked.keys.list_depth;
        // Rows to spread over time are read as many times as deep as there are stretches, up to the fold cap: the rows
        // of one crowded stretch do not fill a read alone. A leg that says its own number reads by that.
        let stretches = asked.stretches().filter(|_| said.is_none());
        let deeper = stretches.map_or(1, |most| (most as usize).min(PER_SCAN_CAP_FACTOR));
        let limit = fusion_fetch_limit(scoped_word_read_limit(wanted, depth), depth);
        let limit = scoped_word_read_limit(limit.saturating_mul(deeper), depth);
        let mut found = match read {
            Read::Words => {
                let words = self.question_of(leg)?;
                let query = Query {
                    words: Some(words.to_owned()),
                    limit,
                    ..Query::default()
                };
                let why = (read, &mut self.why);
                read_until_enough(
                    core,
                    view,
                    query,
                    wanted,
                    (kinds, &wants),
                    &mut self.gated,
                    why,
                )
            }
            Read::Vector => {
                let vector = self.vector_of(leg)?;
                let query = Query {
                    vector: Some(vector),
                    vector_space: self.space,
                    limit,
                    ..Query::default()
                };
                let why = (read, &mut self.why);
                read_until_enough(
                    core,
                    view,
                    query,
                    wanted,
                    (kinds, &wants),
                    &mut self.gated,
                    why,
                )
            }
            // The rows whose clocks meet the window. Without one the rows nearest now are an operation's
            // (`nearest_now`), once the room the matches leave is known.
            Read::Time => {
                let window = leg.window.or(args.window)?;
                self.question_named = true;
                self.asks_what_held |= window.clock != Clock::Learned;
                let (now, gated, why) = (asked.cx.at.0, &mut self.gated, &mut self.why);
                read_by_window(
                    core,
                    view,
                    window,
                    now,
                    &filter(),
                    &wants,
                    limit,
                    gated,
                    why,
                )
            }
            Read::Walk => {
                let named = if leg.seeds.is_empty() {
                    &args.seeds
                } else {
                    &leg.seeds
                };
                self.question_named |= !named.is_empty();
                let seeds = walk::seeds(core, view, named, best.to_vec());
                let walk = Walk {
                    links: asked.links(leg),
                    filter: filter(),
                    wants: &wants,
                    limit,
                };
                walk.rows_from(core, view, &seeds, &mut self.gated, &mut self.why)
            }
            // No leg names the others (`own_read`).
            Read::Sounds | Read::Sources | Read::Ladder => return None,
        };
        found.truncate(said.unwrap_or(usize::MAX));
        Some(found)
    }

    /// A message hit folds into its turn before any operation, so one reply never holds both.
    fn fold(&mut self) {
        let asked = self.asked;
        fold_into_turns(
            asked.core,
            asked.view,
            &mut self.set,
            &asked.kinds,
            &mut self.gated,
        );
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

    /// The reply over the set as it stands, under the rows asked and the reader's budget whatever the plan said of them.
    fn finish(mut self, rounds: usize) -> Result<Answered, Refusal> {
        if !self.cut_to_rows {
            self.cut(None, true);
        }
        if !self.packed {
            self.pack(None, true);
        }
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
        let mut cut = cut_of_the_gate(self.gated);
        cut.extend(self.cuts);
        // A row cut or withheld may be found again. The reply tells of it once: where it is served, in this step or in
        // one before it, else in `cut`, else in the count of the withheld. After one round alone a withheld row is found
        // again only as one of the rows nearest now, and stays counted, as the efforts have always counted it.
        let before = &self.asked.passed_over;
        let mut named: HashSet<RowKey> = rows.iter().map(|row| row.key.clone()).collect();
        cut.retain(|cut| !before.contains(&cut.key) && named.insert(cut.key.clone()));
        let mut withheld = self.withheld;
        withheld.retain(|key| !before.contains(key) && (rounds == 1 || !named.contains(key)));
        let empty = empty_reason(!rows.is_empty(), None, self.ranked);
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
        let form = self.asked.form;
        let reply = Reply {
            mark,
            why: self.why,
            effort: self.asked.effort.name().into(),
            text: form
                .map(|form| render::rows_in_form(form, &rows, &texts))
                .transpose()?,
            served_as: said_of(texts, self.spread),
            rows,
            cut,
            withheld_by_floor: withheld.len() as u32,
            empty: empty.map(|reason| empty_of(reason, self.dropped)),
            reads: self.reads,
            ..Reply::default()
        };
        Ok((reply, self.past_budget))
    }

    /// Nothing bears on the question: no row is served. A ceiling a read met is named after the reason of the mark.
    fn abstained(self) -> Answered {
        let ceilings = self
            .why
            .into_iter()
            .filter(|why| matches!(why, Why::ReadCeiling { .. }));
        let reply = Reply {
            mark: Mark::Abstained,
            why: std::iter::once(Why::NoEvidence).chain(ceilings).collect(),
            effort: self.asked.effort.name().into(),
            reads: self.reads,
            cut: cut_of_the_gate(self.gated),
            empty: Some(empty_of(EmptyReason::BelowThreshold, None)),
            ..Reply::default()
        };
        (reply, BTreeSet::new())
    }
}
