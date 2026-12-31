//! The ARMS: the reads a leg of a plan names (`crate::plan::Leg::read`). This pack's own six are functions of the body
//! (`Own`), over the view of the ask; any other name is a read of another pack, asked as the ASKER
//! (`CoreCalls::read_as_viewer`) and never under this pack's Grant. Here too each of the six answers as the verb it is
//! ([`arm`]).
//!
//! What an arm hands in is keys and scores, and no key opens a row: each is read again through the act's own view, and
//! one the view does not give is dropped with no word and no count (`Run::read_again`).

mod mrl;

use super::ask::{
    Gated, Hits, PER_SCAN_CAP_FACTOR, PLACES_AT_MOST, check_ceilings, check_places,
    first_of_window, holds_enough, holds_fields, is_late, is_own, kinds_asked, kinds_read,
    millis_left, nearest_of_window, passes_status_gate, read_until_enough, rows_of_window, turn_of,
    turn_to_fold_into, words_of,
};
use super::run_plan::{Ask, Run};
use super::walk::{self, Walk};
use super::{Keys, refused};
use crate::effort_plan::Effort;
use crate::forms::{ArmAsked, ArmFinds, ArmRow, ArmRows, AskArgs, Clock, CutWhy, Read};
use crate::forms::{TimeWindow, Why};
use crate::plan::{self, Leg, Span};
use crate::shown_more::InSpace;
use crate::time_score::{MAX_SEARCH_LIMIT, fusion_fetch_limit, scoped_word_read_limit};
use crate::turn_fold::{AskedKinds, MESSAGE};
use crate::{arms, words};
use core_pack_api::base::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::memory::{Filter, Query, TABLE_CLAIM, TABLE_ENTITY, TABLE_RECORD};
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::{Row, RowKey, View};
use core_pack_api::{ActContext, ActInput, CoreCalls};
use serde::Serialize;
use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

// The words only one of this body's own arms understands (`Leg::with`).
/// Of the walk: how many links it goes.
const LINKS: &str = "links";
/// Of a vector read: width of the prefix and the number to rescore in full.
const FAST_DIMS: &str = "fast_dims";
const SHORTLIST_K: &str = "shortlist_k";
/// The active ProbeBindingKey's fingerprint, if the caller knows it.
const BINDING: &str = "binding";
/// Of the read by time: `first`, the earliest rows of its window in place of the nearest.
const TAKE: &str = "take";
const FIRST: &str = "first";
/// Of a whole ranked search: the effort whose plan it is made by, and the reader's budget it is cut to, in tokens.
const EFFORT: &str = "effort";
const TOKENS: &str = "tokens";

/// The Gate's word for a name that no verb of the vault has.
const NO_SUCH_VERB: Name = Name::new("gate.no_such_verb");

/// The arms that are this pack's own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Own {
    Words,
    Vector,
    Time,
    Walk,
    Sources,
    Ranked,
}

impl Own {
    /// The arm of this name; `None`: another pack's read.
    pub(super) fn of(name: &Name) -> Option<Own> {
        let own = [
            (arms::WORDS, Own::Words),
            (arms::VECTOR, Own::Vector),
            (arms::TIME, Own::Time),
            (arms::WALK, Own::Walk),
            (arms::SOURCES, Own::Sources),
            (arms::RANKED, Own::Ranked),
        ];
        own.into_iter()
            .find_map(|(arm, own)| (arm == *name).then_some(own))
    }

    /// What a reply calls its read; `None`: it makes several, each named by itself.
    pub(super) fn read(self) -> Option<Read> {
        match self {
            Own::Words => Some(Read::Words),
            Own::Vector => Some(Read::Vector),
            Own::Time => Some(Read::Time),
            Own::Walk => Some(Read::Walk),
            Own::Sources => Some(Read::Sources),
            Own::Ranked => None,
        }
    }

    /// Whether it starts from rows, the best found so far where nobody names one.
    pub(super) fn starts_from_rows(self) -> bool {
        matches!(self, Own::Walk | Own::Sources)
    }
}

fn binding_id(value: &str) -> Option<Id> {
    Id::from_stored(&core_pack_api::base::hex::decode_vec(value)?)
}

pub(super) fn active_binding(leg: &Leg) -> Option<Id> {
    if leg.read != arms::VECTOR {
        return None;
    }
    binding_id(leg.with.get(BINDING)?)
}

/// Whether what a leg says in words only its read understands is understood, where the read is this body's own. What it
/// says to another pack's is that pack's to judge.
pub(super) fn own_words_hold(leg: &Leg) -> Result<(), String> {
    let Some(own) = Own::of(&leg.read) else {
        return Ok(());
    };
    for (word, value) in &leg.with {
        let (holds, what) = match (own, word.as_str()) {
            (Own::Vector, BINDING) => (binding_id(value).is_some(), "a binding fingerprint in hex"),
            (Own::Vector, FAST_DIMS | SHORTLIST_K) => {
                (value.parse::<usize>().is_ok(), "a whole number")
            }
            (Own::Walk, LINKS) => (value.parse::<u32>().is_ok(), "a whole number"),
            (Own::Ranked, TOKENS) => (value.parse::<u64>().is_ok(), "a whole number"),
            (Own::Ranked, EFFORT) => (
                Effort::from_name(value).is_some(),
                "light, medium, high, xhigh or max",
            ),
            (Own::Time, TAKE) => (value == FIRST, "first"),
            _ => return Err(format!("{} understands no word {word:?}", leg.read)),
        };
        if !holds {
            return Err(format!("{word} is {what}, not {value:?}"));
        }
    }
    Ok(())
}

/// What a read verb answers the asker, for arguments of its own form, told in its frame what is left of the deadline the
/// ask's caller named. `Err`: the word it was refused with; a name no verb of the vault has is a step that is not run.
pub(super) fn asked_as_viewer<T: Serialize>(
    asked: &Ask,
    verb: &Name,
    args: &T,
) -> Result<Vec<u8>, Name> {
    let (core, named) = (asked.core, asked.named_deadline);
    let frame = ActInput {
        args: postcard::to_allocvec(args).map_err(|_| words::STEP_NOT_RUN)?,
        deadline_ms: named.map(|_| millis_left(core, named)),
        ..ActInput::default()
    };
    match core.read_as_viewer(verb, &frame.encode()) {
        Ok(read) => Ok(read.output),
        Err(refusal) if refusal.word == NO_SUCH_VERB => Err(words::STEP_NOT_RUN),
        Err(refusal) => Err(refusal.word),
    }
}

/// One of the pack's own arms asked as a verb: as a leg of a plan makes it, over the view of its own act. Where the
/// vault's reader budget is `none` no search is made by this door either.
pub(super) fn arm(
    cx: &ActContext,
    view: &dyn View,
    core: &dyn CoreCalls,
    read: &Name,
    asked: ArmAsked,
) -> Result<ArmRows, Refusal> {
    let leg = Leg {
        seeds: asked.seeds.clone(),
        rows: asked.rows,
        with: asked.with,
        ..Leg::from(read.clone())
    };
    let args = AskArgs {
        question: asked.question,
        vector: asked.vector,
        vector_space: asked.vector_space,
        kinds: asked.kinds,
        seeds: asked.seeds,
        window: asked.window,
        ..AskArgs::default()
    };
    check_ceilings(&args)?;
    check_places(&asked.inside)?;
    own_words_hold(&leg).map_err(|why| refused(words::INPUT_REFUSED, why))?;
    let keys = Keys::read(&cx.settings);
    let Some(budget) = keys.reader_tokens(None) else {
        return Ok(ArmRows::default());
    };
    let (kinds, embedded) = (kinds_asked(&args.kinds), RefCell::default());
    let named_deadline = core.reads_end_by(None);
    let ask = Ask {
        cx,
        view,
        core,
        args: &args,
        keys: &keys,
        effort: keys.effort_default,
        form: None,
        // It is one leg, and the first leg is made whatever the act has spent: a deadline in the frame ends its reads.
        deadline: named_deadline,
        named_deadline,
        budget,
        longest: keys.passage_tokens,
        filter_kinds: kinds_read(&args.kinds, &kinds),
        kinds,
        inside: &asked.inside,
        counts_inside: &asked.inside,
        fields: &BTreeMap::new(),
        passed_over: BTreeSet::new(),
        embedded: &embedded,
    };
    let found = match Run::of(&ask, None, None).make(&leg, None, &[])? {
        Made::Found(found) => found,
        Made::Nothing | Made::NotRun(_) => Listed::default(),
    };
    let rows = found.rows.into_iter();
    Ok(ArmRows {
        rows: rows.map(|(key, _, score)| ArmRow { key, score }).collect(),
        stopped_at_limit: found.stopped || is_late(core, named_deadline, 0),
    })
}

/// What became of a leg.
pub(super) enum Made {
    Found(Listed),
    /// It needs what the ask does not hold (words, a vector, a window), and is not made.
    Nothing,
    /// Another pack's read that was refused, or that answered no rows of an arm: with this word.
    NotRun(Name),
}

/// What one leg found: its rows, best first, and whether it stopped at a limit, so that there may be more.
#[derive(Default)]
pub(super) struct Listed {
    pub(super) rows: Hits,
    pub(super) stopped: bool,
    /// How many of the keys an arm handed in would have answered a row the leg is asked from.
    of_seeds: usize,
    /// Of each row the part of its text its arm says it found it by, where that is a part of it.
    pub(super) spans: HashMap<RowKey, Span>,
    /// The arm said of a row a part that is none of its text.
    pub(super) unfit: bool,
}

/// One leg as it is made: what it says, and how far it reads.
struct Reading<'l> {
    leg: &'l Leg,
    /// The kinds it names for itself; `None`: the ask's.
    own_kinds: Option<&'l AskedKinds>,
    /// The places it hands rows on from ([`places_of`]).
    inside: Option<Vec<Place>>,
    /// How many rows it hands on at most, where it says so.
    said: Option<usize>,
    /// How many rows it is to find, and the most it reads.
    wanted: usize,
    limit: usize,
    /// The rows it is asked from. It never answers one of them.
    seeds: BTreeSet<RowKey>,
}

/// What a leg says, else what its ask does.
fn else_the_asks<'x, T>(of_leg: &'x [T], of_ask: &'x [T]) -> &'x [T] {
    if of_leg.is_empty() { of_ask } else { of_leg }
}

/// The places a leg and its ask both name, each as far as the two share it; where one names none, the other's (none by
/// either: everywhere). `None`: they share nothing, and no row is in both.
fn places_of(of_leg: &[Place], of_ask: &[Place]) -> Result<Option<Vec<Place>>, Refusal> {
    if of_leg.is_empty() || of_ask.is_empty() {
        return Ok(Some(else_the_asks(of_leg, of_ask).to_vec()));
    }
    let with_the_asks = |place: &Place| {
        let place = *place;
        of_ask.iter().filter_map(move |asked| place.stricter(asked))
    };
    let shared = of_leg.iter().flat_map(with_the_asks);
    let shared: Vec<Place> = shared.take(PLACES_AT_MOST + 1).collect();
    check_places(&shared)?;
    Ok((!shared.is_empty()).then_some(shared))
}

impl Reading<'_> {
    /// Whether the leg may hand a row on: it is no row of this pack's own, it is of a kind, inside a place and with the
    /// fields that the leg and its ask both name, it is by a writer the ask names (`Ask::wants_find`), and it would answer
    /// none of those the leg is asked from.
    fn admits(&self, asked: &Ask, key: &RowKey, row: &Row) -> bool {
        let kind = row.kind.as_str();
        let inside = self.inside.as_ref();
        !is_own(row)
            && asked.kinds.admits(kind)
            && self.own_kinds.is_none_or(|kinds| kinds.admits(kind))
            && inside.is_some_and(|places| row.place.is_inside_one_of(places))
            && holds_fields(key, row, &self.leg.fields)
            && holds_fields(key, row, asked.fields)
            && asked.wants_find(key, row, self.kinds(asked))
            && !self.answers_a_seed(asked, key, row)
    }

    /// Whether a row handed on would answer one of those the leg is asked from: it is one, or a message the ask folds
    /// into one (`turn_to_fold_into`). The fold goes by the kinds, the places, the fields and the writers of the ask,
    /// whatever the leg names.
    fn answers_a_seed(&self, asked: &Ask, key: &RowKey, row: &Row) -> bool {
        if self.seeds.contains(key) {
            return true;
        }
        if self.seeds.is_empty() || row.kind.as_str() != MESSAGE {
            return false;
        }
        // The row of its turn is read only where that turn is a seed.
        let turn = turn_of(key, row).filter(|turn| self.seeds.contains(turn));
        turn.is_some_and(|turn| turn_to_fold_into(asked, &turn, &mut BTreeMap::new()).is_some())
    }

    fn kinds<'r>(&'r self, asked: &'r Ask) -> &'r AskedKinds {
        self.own_kinds.unwrap_or(&asked.kinds)
    }

    /// What the read of a table is told of the same. A read keeps to one place, so there is one for each of several, and
    /// no row outside them takes the room of one inside; none where no row is to be handed on.
    fn filters(&self, asked: &Ask) -> Vec<Filter> {
        let of_kinds = Filter {
            kinds: match self.own_kinds {
                Some(kinds) => kinds_read(&self.leg.kinds, kinds),
                None => asked.filter_kinds.clone(),
            },
            ..Filter::default()
        };
        match self.inside.as_deref() {
            None => Vec::new(),
            Some([]) => vec![of_kinds],
            Some(places) => {
                let inside = |place: &Place| Filter {
                    inside: Some(*place),
                    ..of_kinds.clone()
                };
                places.iter().map(inside).collect()
            }
        }
    }
}

impl Ask<'_> {
    /// Count only as far as the first extra visible key. Each table read already returns
    /// distinct keys; only a union of places needs to account for overlap.
    fn corpus_exceeds(&self, arm: &ArmAsked, mut remaining: usize) -> bool {
        let mut places: BTreeSet<_> = arm.inside.iter().copied().map(Some).collect();
        if places.is_empty() {
            places.insert(None);
        }
        let mut filter = Filter {
            kinds: arm.kinds.clone(),
            ..Default::default()
        };
        let memory = self.core.memory();
        for table in [TABLE_RECORD, TABLE_CLAIM, TABLE_ENTITY] {
            let mut seen = HashSet::new();
            let mut count = 0;
            for &place in &places {
                filter.inside = place;
                let rows = memory.read_rows(self.view, &table, &filter, remaining + 1);
                count = if places.len() == 1 {
                    rows.len()
                } else {
                    seen.extend(rows.into_iter().map(|row| row.key));
                    seen.len()
                };
                if count > remaining {
                    return true;
                }
            }
            remaining -= count;
        }
        false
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

    /// The vector of the ask's own words, and the space it lies in where that is said: the caller's, else the one the
    /// vault's own embedder makes of them, where one is bound.
    pub(super) fn vector(&self) -> Option<InSpace> {
        if let Some(vector) = &self.args.vector {
            return Some((vector.clone(), self.args.vector_space));
        }
        let words = self.args.question.trim();
        let made = if words.is_empty() {
            None
        } else {
            self.embed(words)
        };
        made.map(|(vector, space)| (vector, Some(space)))
    }

    /// What the vault's own embedder makes of these words, asked for them once in an ask. The wait for it takes at most
    /// half of what the deadline leaves, so that whatever comes after it has its time.
    fn embed(&self, words: &str) -> Option<(Vec<f32>, Id)> {
        let held = self.embedded.borrow().get(words).cloned();
        held.unwrap_or_else(|| {
            let within = millis_left(self.core, self.deadline) / 2;
            let made = self.core.question_vector(words, within);
            self.embedded
                .borrow_mut()
                .insert(words.into(), made.clone());
            made
        })
    }
}

/// The corpus cut in graph and physics precedes the time window, scoring and seed exclusion.
/// Only these three inputs vary its membership or limit on the run's immutable view.
pub(super) type CorpusScope = (Vec<Name>, Vec<Place>, usize);

impl Run<'_> {
    /// A full result page and a cut corpus set the same bit. Before v4 treats an absent hit as
    /// negative evidence, look one key past the corpus cap, once per scope, under the asker's sight.
    fn check_corpus(&mut self, read: &Name, arm: &ArmAsked) -> Result<(), Refusal> {
        let Some(checked) = &mut self.synth_corpora else {
            return Ok(());
        };
        if !read.is_under(&Name::new("recall_physics.arm"))
            && !read.is_under(&Name::new("recall_graph.arm"))
        {
            return Ok(());
        }
        let max_corpus = arm
            .with
            .get("max_corpus")
            .and_then(|n| n.parse::<i64>().ok())
            .unwrap_or(2_048)
            .clamp(1, 4_096) as usize;
        if !checked.insert((arm.kinds.clone(), arm.inside.clone(), max_corpus)) {
            return Ok(());
        }
        if self.asked.corpus_exceeds(arm, max_corpus) {
            let why = format!(
                "program_synth_v4: scope exceeds {read} max_corpus={max_corpus}; \
                 narrow the scope or use unicode_v3"
            );
            return Err(refused(words::PLAN_UNFIT, why));
        }
        Ok(())
    }

    /// Makes one leg. `own_kinds`: the kinds it names for itself. `best`: the rows a leg starts from where nobody names
    /// one.
    pub(super) fn make(
        &mut self,
        leg: &Leg,
        own_kinds: Option<&AskedKinds>,
        best: &[RowKey],
    ) -> Result<Made, Refusal> {
        let reading = self.reading(leg, own_kinds)?;
        let found = match Own::of(&leg.read) {
            Some(Own::Words) => self.by_words(&reading),
            Some(Own::Vector) => self.by_vector(&reading),
            Some(Own::Time) => self.by_time(&reading),
            Some(Own::Walk) => Some(self.by_walk(&reading, best)),
            Some(Own::Sources) => Some(self.by_sources(&reading, best)),
            Some(Own::Ranked) => Some(self.by_rank(&reading)?),
            None => match self.by_another(&reading)? {
                Made::Found(found) => Some(found),
                other => return Ok(other),
            },
        };
        let Some(mut found) = found else {
            return Ok(Made::Nothing);
        };
        if let Some(at_most) = reading.said {
            found.stopped |= found.rows.len() > at_most;
            found.rows.truncate(at_most);
        }
        Ok(Made::Found(found))
    }

    fn reading<'l>(
        &self,
        leg: &'l Leg,
        own_kinds: Option<&'l AskedKinds>,
    ) -> Result<Reading<'l>, Refusal> {
        let said = leg.rows.map(|rows| rows as usize).filter(|rows| *rows != 0);
        let wanted = said.unwrap_or(self.read_wanted);
        let depth = self.asked.keys.list_depth;
        // Rows to spread over time are read as many times as deep as there are stretches, up to the fold cap: the rows
        // of one crowded stretch do not fill a read alone. A leg that says its own number reads by that.
        let stretches = self.asked.stretches().filter(|_| said.is_none());
        let deeper = stretches.map_or(1, |most| (most as usize).min(PER_SCAN_CAP_FACTOR));
        let limit = fusion_fetch_limit(scoped_word_read_limit(wanted, depth), depth);
        let limit = scoped_word_read_limit(limit.saturating_mul(deeper), depth);
        // Where a leg names no seed the ask's are its own, but for a read that looks from no row.
        let from_rows = match Own::of(&leg.read) {
            Some(Own::Words | Own::Vector) => false,
            Some(Own::Time) => leg.with.contains_key(TAKE),
            Some(Own::Walk | Own::Sources | Own::Ranked) | None => true,
        };
        let of_the_ask = if from_rows {
            self.asked.args.seeds.as_slice()
        } else {
            &[]
        };
        let seeds = else_the_asks(&leg.seeds, of_the_ask);
        Ok(Reading {
            leg,
            own_kinds,
            inside: places_of(&leg.inside, self.asked.inside)?,
            said,
            wanted,
            limit,
            seeds: seeds.iter().cloned().collect(),
        })
    }

    /// The words a leg asks by: its own, else the ask's. `None`: there are none.
    fn question_of(&mut self, leg: &Leg) -> Option<String> {
        let of_the_ask = &self.asked.args.question;
        let words = leg.question.as_ref().unwrap_or(of_the_ask).trim();
        if words.is_empty() {
            return None;
        }
        self.question_named = true;
        if !self.words.iter().any(|held| held == words) {
            self.words.push(words.to_owned());
        }
        Some(words.to_owned())
    }

    /// The vector a leg reads by: the caller's, which is of the ask's own words and of no leg's; where the caller hands
    /// none, the one the vault's own embedder makes of the words the leg asks by, where one is bound. So all vectors of
    /// an ask are of one space. A wait for it that took all the deadline left leaves the round `late`.
    fn vector_of(&mut self, leg: &Leg) -> Option<Vec<f32>> {
        let asked = self.asked;
        let words = self.question_of(leg);
        if let Some(vector) = &asked.args.vector {
            return leg.question.is_none().then(|| vector.clone());
        }
        let made = asked.embed(&words?);
        // An act's first read is made whatever it has spent, by a vector that came late too.
        let late = (made.is_none() || self.begun) && self.past_deadline();
        self.late |= late;
        let (vector, space) = made.filter(|_| !late)?;
        self.space = Some(space);
        Some(vector)
    }

    /// The window a leg reads in: its own, else the ask's. One on the clock of when a thing happened asks for what held
    /// then.
    fn window_of(&mut self, leg: &Leg) -> Option<TimeWindow> {
        let window = leg.window.or(self.asked.args.window)?;
        self.question_named = true;
        self.asks_what_held |= window.clock != Clock::Learned;
        Some(window)
    }

    /// The rows a leg starts from: its seeds, else the ask's, those of them the reader is given inside the places asked;
    /// where nobody names one, the `best` found so far.
    fn seeds_of(&mut self, leg: &Leg, best: &[RowKey]) -> Vec<RowKey> {
        let asked = self.asked;
        let named = else_the_asks(&leg.seeds, &asked.args.seeds);
        self.question_named |= !named.is_empty();
        let (deadline, inside) = (asked.named_deadline, asked.counts_inside);
        let best = best.to_vec();
        walk::seeds(asked.core, asked.view, deadline, inside, named, best)
    }

    fn by_words(&mut self, reading: &Reading) -> Option<Listed> {
        let query = Query {
            words: Some(self.question_of(reading.leg)?),
            limit: reading.limit,
            ..Query::default()
        };
        Some(self.by_index(reading, Read::Words, query))
    }

    fn by_vector(&mut self, reading: &Reading) -> Option<Listed> {
        let vector = self.vector_of(reading.leg)?;
        let size = |word: &str| reading.leg.with.get(word)?.parse::<usize>().ok();
        let fast_dims = size(FAST_DIMS).unwrap_or_default();
        if fast_dims > 0 && fast_dims < vector.len() {
            let shortlist_k = size(SHORTLIST_K).unwrap_or(reading.limit);
            if shortlist_k > 0 {
                return Some(self.by_mrl(reading, vector, fast_dims, shortlist_k));
            }
        }
        let query = Query {
            vector: Some(vector),
            vector_space: self.space,
            limit: reading.limit,
            ..Query::default()
        };
        Some(self.by_index(reading, Read::Vector, query))
    }

    /// The index is told the ask's own places, so that no row outside them counts or scores; the places of a leg are a
    /// choice among what it found.
    fn by_index(&mut self, reading: &Reading, read: Read, query: Query) -> Listed {
        let asked = self.asked;
        if reading.inside.is_none() {
            return Listed::default();
        }
        let query = Query {
            inside: asked.counts_inside.to_vec(),
            ..query
        };
        let wants = |key: &RowKey, row: &Row| reading.admits(asked, key, row);
        let (rows, stopped) = read_until_enough(
            asked,
            query,
            reading.wanted,
            (reading.kinds(asked), &wants),
            &mut self.gated,
            (read, &mut self.why),
        );
        Listed {
            rows,
            stopped,
            ..Listed::default()
        }
    }

    /// The rows whose clocks meet the window: the nearest, or, where the leg says so, the earliest. Of the records of the
    /// ask's own window, while nothing else ranks them, the first to occur (`asks_only_when`). Without a window the rows
    /// nearest now are an operation's (`nearest_now`), once the room the matches leave is known. A window is read once:
    /// made again deeper, the leg hands on the next of the rows it left.
    fn by_time(&mut self, reading: &Reading) -> Option<Listed> {
        let window = self.window_of(reading.leg)?;
        let asked = self.asked;
        let (name, limit) = (reading.leg.name(), reading.limit);
        if let Some(mut rows) = self.rest.remove(name) {
            let rest = rows.split_off(limit.min(rows.len()));
            let stopped = !rest.is_empty();
            self.rest.insert(name.into(), rest);
            return Some(Listed {
                rows,
                stopped,
                ..Listed::default()
            });
        }
        let wants = |key: &RowKey, row: &Row| reading.admits(asked, key, row);
        let mut rows = BTreeMap::new();
        for within in reading.filters(asked) {
            rows.append(&mut rows_of_window(
                asked.core,
                asked.view,
                window,
                &within,
                &wants,
                &mut self.gated,
                &mut self.why,
            ));
        }
        let stopped = rows.len() > limit;
        let most = if self.by_budget {
            MAX_SEARCH_LIMIT
        } else {
            limit
        };
        let mut rows = if reading.leg.with.contains_key(TAKE) {
            first_of_window(rows, window, most)
        } else {
            let nothing_else = reading.leg.window.is_none() && self.asks_only_when();
            nearest_of_window(rows, window, asked.cx.at.0, most, nothing_else)
        };
        if self.by_budget {
            let rest = rows.split_off(limit.min(rows.len()));
            self.rest.insert(name.into(), rest);
        }
        Some(Listed {
            rows,
            stopped,
            ..Listed::default()
        })
    }

    fn by_walk(&mut self, reading: &Reading, best: &[RowKey]) -> Listed {
        let seeds = self.seeds_of(reading.leg, best);
        let asked = self.asked;
        let filters = reading.filters(asked);
        if filters.is_empty() {
            return Listed::default();
        }
        let walk = Walk {
            links: asked.links(reading.leg),
            inside: asked.counts_inside,
            filters,
            wants: &|key: &RowKey, row: &Row| reading.admits(asked, key, row),
            limit: reading.limit,
            read_at_most: asked.reads_at_most(reading.limit),
            deadline: asked.named_deadline,
        };
        let (gated, why) = (&mut self.gated, &mut self.why);
        let rows = walk.rows_from(asked.core, asked.view, &seeds, gated, why);
        let stopped = rows.len() >= reading.limit;
        Listed {
            rows,
            stopped,
            ..Listed::default()
        }
    }

    /// The rows the seeds were written from, as far as the reader is given them, those behind most of the seeds first.
    /// Past the deadline no further seed is asked for its own.
    fn by_sources(&mut self, reading: &Reading, best: &[RowKey]) -> Listed {
        let seeds = self.seeds_of(reading.leg, best);
        let asked = self.asked;
        let mut behind: Vec<(RowKey, f32)> = Vec::new();
        let mut places: HashMap<RowKey, usize> = HashMap::new();
        let mut seen_seeds: HashSet<&RowKey> = HashSet::new();
        let late = || is_late(asked.core, asked.named_deadline, 0);
        for seed in seeds.iter().take_while(|_| !late()) {
            if !seen_seeds.insert(seed) {
                continue;
            }
            let sources = asked.core.memory().sources_of(asked.view, seed);
            for source in sources.unwrap_or_default().shown {
                let at = *places.entry(source).or_insert_with_key(|source| {
                    behind.push((source.clone(), 0.0));
                    behind.len() - 1
                });
                behind[at].1 += 1.0;
            }
        }
        behind.sort_by(|(_, a), (_, b)| b.total_cmp(a));
        let named = behind.into_iter().map(|(key, score)| (key, score, None));
        self.read_again(reading, usize::MAX, named)
    }

    /// A whole ranked search at an effort's own plan, as one list: the rows `recall.ask` would serve for what the leg
    /// asks, in their order. What it read, and what kept a claim out of it, the reply says as of its own reads.
    fn by_rank(&mut self, reading: &Reading) -> Result<Listed, Refusal> {
        let (asked, leg) = (self.asked, reading.leg);
        let said = |word: &str| leg.with.get(word).map(String::as_str);
        let effort = said(EFFORT)
            .and_then(Effort::from_name)
            .unwrap_or(asked.effort);
        // A list has no reader: where the leg names no budget every row is handed on, and no passage is made.
        let tokens = said(TOKENS).and_then(|tokens| tokens.parse::<u64>().ok());
        let tokens = tokens.unwrap_or(0);
        let args = AskArgs {
            question: self.question_of(leg).unwrap_or_default(),
            vector: self.vector_handed_in(leg),
            vector_space: asked.args.vector_space,
            kinds: else_the_asks(&leg.kinds, &asked.args.kinds).to_vec(),
            seeds: else_the_asks(&leg.seeds, &asked.args.seeds).to_vec(),
            window: self.window_of(leg),
            rows: Some(u32::try_from(reading.wanted).unwrap_or(u32::MAX)),
            writer_classes: asked.args.writer_classes.clone(),
            ..AskArgs::default()
        };
        let kinds = kinds_asked(&args.kinds);
        let Some(inside) = &reading.inside else {
            return Ok(Listed::default());
        };
        let search = Ask {
            cx: asked.cx,
            view: asked.view,
            core: asked.core,
            args: &args,
            keys: asked.keys,
            effort,
            form: None,
            deadline: asked.deadline,
            named_deadline: asked.named_deadline,
            budget: tokens,
            longest: if tokens == 0 { 0 } else { asked.longest },
            filter_kinds: kinds_read(&args.kinds, &kinds),
            kinds,
            inside,
            counts_inside: asked.counts_inside,
            fields: &leg.fields,
            passed_over: reading.seeds.clone(),
            embedded: asked.embedded,
        };
        let Some((found, _)) = search.run(plan::of_effort(effort), None)? else {
            return Ok(Listed::default());
        };
        self.reads.extend(found.reads);
        for why in found.why {
            // Of its own rows and its own evidence the list says all there is to say.
            let of_the_list = matches!(why, Why::NoEvidence | Why::RowsCeiling { .. });
            if !of_the_list && !self.why.contains(&why) {
                self.why.push(why);
            }
        }
        let mut stopped = false;
        // Of each row cut, in the same order, the claim that replaced it.
        let mut replaced_by = found.replaced_by.unwrap_or_default().into_iter();
        for cut in found.cut {
            let by = replaced_by.next().flatten();
            match cut.why {
                CutWhy::Rows | CutWhy::ReaderBudget => stopped = true,
                CutWhy::Replaced | CutWhy::Withdrawn | CutWhy::NotApproved => {
                    self.gated.insert(cut.key, Gated::Cut(cut.why, by));
                }
            }
        }
        let named = found.rows.into_iter().map(|row| (row.key, row.score, None));
        let found = self.read_again(reading, usize::MAX, named);
        Ok(Listed { stopped, ..found })
    }

    /// Another pack's arm, asked as the asker. Where it says it stopped at the rows asked, and too few of those it named
    /// are the asker's to be served, it is asked again for twice as many, up to the fold cap, as an index is
    /// (`read_until_enough`). It is told the seeds and knows of no fold: what it names that would answer one takes no
    /// place of the rows asked, nor of the cap. A short page has exhausted the arm's own window.
    fn by_another(&mut self, reading: &Reading) -> Result<Made, Refusal> {
        let (asked, leg) = (self.asked, reading.leg);
        let vector = self.vector_handed_in(leg);
        let mut arm = ArmAsked {
            question: self.question_of(leg).unwrap_or_default(),
            vector_space: asked.args.vector_space.filter(|_| vector.is_some()),
            vector,
            kinds: else_the_asks(&leg.kinds, &asked.args.kinds).to_vec(),
            inside: reading.inside.clone().unwrap_or_default(),
            seeds: else_the_asks(&leg.seeds, &asked.args.seeds).to_vec(),
            window: self.window_of(leg),
            rows: None,
            with: leg.with.clone(),
        };
        if reading.inside.is_none() {
            return Ok(Made::Found(Listed::default()));
        }
        let mut most = reading.limit.min(reading.said.unwrap_or(usize::MAX));
        let fold_cap = asked.reads_at_most(most);
        let mut kept: Option<Listed> = None;
        loop {
            arm.rows = u32::try_from(most).ok();
            let answer = asked_as_viewer(asked, &leg.read, &arm);
            let handed = match answer.and_then(|answer| read_exactly(&answer)) {
                Ok(handed) => handed,
                // It gave rows, and no more of them: those stand.
                Err(word) => return Ok(kept.map_or(Made::NotRun(word), Made::Found)),
            };
            if handed.stopped_at_limit {
                self.check_corpus(&leg.read, &arm)?;
            }
            let full_page = handed.rows.len() >= most;
            let spans = handed.spans.into_iter().flatten();
            let spans = spans.chain(std::iter::repeat(None));
            let named = handed.rows.into_iter().zip(spans);
            let named = named.map(|(row, span)| (row.key, row.score, span));
            let mut found = self.read_again(reading, most, named);
            found.stopped = handed.stopped_at_limit && full_page;
            let enough = holds_enough(&found.rows, reading.wanted, reading.kinds(asked));
            let at_the_cap = most.saturating_sub(found.of_seeds) >= fold_cap;
            if !found.stopped || enough || at_the_cap || self.past_deadline() {
                return Ok(Made::Found(found));
            }
            kept = Some(found);
            most = most.saturating_mul(2);
        }
    }

    /// The vector the caller handed in, for a leg that asks by the ask's own words.
    fn vector_handed_in(&self, leg: &Leg) -> Option<Vec<f32>> {
        let handed_in = self.asked.args.vector.as_ref();
        handed_in.filter(|_| leg.question.is_none()).cloned()
    }

    /// The rows behind the keys an arm hands in, each key once and in its order: read again through the act's own view,
    /// then held to what the leg asks (`Reading::admits`) and to the status gate. A key the view does not give, for
    /// whatever reason, is dropped, and nothing says so: nor of a span said of it, for a span is looked at only once its
    /// row is one to hand on. No more than `most` are looked at, past those that would answer a seed.
    fn read_again(
        &mut self,
        reading: &Reading,
        most: usize,
        named: impl IntoIterator<Item = (RowKey, f32, Option<Span>)>,
    ) -> Listed {
        let asked = self.asked;
        let served = [TABLE_RECORD, TABLE_ENTITY, TABLE_CLAIM];
        let mut met = HashSet::new();
        let mut found = Listed::default();
        for (at, (key, score, span)) in named.into_iter().enumerate() {
            if at >= most.saturating_add(found.of_seeds) {
                break;
            }
            let is_a_find = score.is_finite() && score > 0.0 && served.contains(&key.table);
            if !is_a_find || !met.insert(key.clone()) {
                continue;
            }
            let Some(row) = asked.core.memory().read_row(asked.view, &key) else {
                continue;
            };
            let handed_on = reading.admits(asked, &key, &row)
                && passes_status_gate(&key, &row, &mut self.gated);
            if !handed_on {
                found.of_seeds += usize::from(reading.answers_a_seed(asked, &key, &row));
                continue;
            }
            if let Some(span) = span {
                let words = words_of(asked.core, asked.view, &key, &row);
                if span.of(&words).is_some() {
                    found.spans.insert(key.clone(), span);
                } else {
                    found.unfit = true;
                }
            }
            found.rows.push((key, row, score));
        }
        found
    }
}

/// An answer that is the bytes of an [`ArmFinds`] and no byte more; its spans, where it says any, are one for each row.
fn read_exactly(answer: &[u8]) -> Result<ArmFinds, Name> {
    let (found, more): (ArmFinds, _) =
        postcard::take_from_bytes(answer).map_err(|_| words::STEP_NOT_RUN)?;
    let one_each = |spans: &Vec<Option<Span>>| spans.len() == found.rows.len();
    let holds = more.is_empty() && found.spans.as_ref().is_none_or(one_each);
    holds.then_some(found).ok_or(words::STEP_NOT_RUN)
}

#[test]
fn by_sources_deduplicates_repeated_seeds() {
    use core_gate::core_body::part_a::memory::{PUT_RECORD, PutRecordInput};
    use core_pack_api::rows::memory::Source;
    use core_pack_api::rows::scope::level;
    use proofs_host::{Build, Vault, log_place};

    let build = Build::default().with_pack(crate::declaration(), crate::body());
    let mut vault = Vault::open(build);
    vault.install(&crate::declaration());
    let here = log_place();
    let single = vault.keep_record("one seed", here);
    let shared = vault.keep_record("two seeds", here);
    let sources = [&single, &shared, &shared];
    let [a, b, c]: [RowKey; 3] = sources.map(|source| {
        let note = PutRecordInput {
            kind: core_memory::shapes::KIND_RECORD,
            text: "note".into(),
            fields: BTreeMap::new(),
            source: Source::Inferred,
            level: level::PRIVATE,
            written_from: vec![source.clone()],
            origin: Vec::new(),
            occurred: None,
        };
        vault.owner_at(PUT_RECORD, &note, here)
    });

    // Counting `a` twice would tie the sources and put the first one ahead of the shared one.
    let args = ArmAsked {
        seeds: vec![a.clone(), b, a, c],
        ..ArmAsked::default()
    };
    let found: ArmRows = vault.owner_at(arms::SOURCES, &args, here);
    let ranked: Vec<_> = found.rows.into_iter().map(|r| (r.key, r.score)).collect();
    assert_eq!(ranked, [(shared, 2.0), (single, 1.0)]);
}
