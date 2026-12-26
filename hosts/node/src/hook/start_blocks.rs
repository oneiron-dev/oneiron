//! THE BLOCKS OF A START (row start-reads-asks-and-charter-as-blocks): what a start shows of the person's open asks and
//! of conduct and the personal note, and how much it may carry, are the blocks and the fields of the board's start view
//! (`presets/start.json` of the context board), which a reader edits for itself with `board.layout.set`.
//!
//! Where the board is in force a start asks it for that view, once and beside its other reads ([`peek`]): the board
//! resolves the view for the person, puts each block's question as the person and says why all is as it is. A start
//! decides nothing of that again. It shows each answer in the view's order, keeps of its rows what the block's own
//! fields say, fits all of it once with the rest, and notes in its receipt the pin of the plan and what became of each
//! block ([`ViewUsed`]). With no board, and at a door whose board gives no plan, the view is the one this program
//! ships, read as data: a start makes the same lines, and nothing is installed or written for it.
//!
//! The questions of the shipped view a start always puts itself too ([`question`]). It cannot know before it is
//! answered whether there is a board, and a door shows the person who asks it what it shows no pack: an ask that waits
//! for a power, or for a price. So a block that asks such a question shows the start's own answer, and one whose
//! question its reader wrote shows the board's.
//!
//! [`asks`] makes the lines of the open asks, [`charter`] those of the charter. The words of a block, and what its
//! program said, are shown quoted. A block whose read none of these makes lines of is said to be not shown.

use super::frame::{Frame, Unit};
use super::stream::{self, Answers};
use super::{Hook, Part, Unread, one_line};
use crate::door;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::decls::setting::{Source, Value as Said};
use core_pack_api::definition::{
    BlockId, BlockSource, DefinitionDigest, Layer, Layers, Made, Origin, PlannedBlock, Query, Room,
    SaidAt, SortKey, ViewPlan, resolve,
};
use core_pack_api::rows::scope::Moment;
use pack_context_board::forms::{
    self, BlockSeen, BlockState, BuildArgs, BuildCall, Derivation, Select, SizedBy, ViewAsked,
    WhyOmitted,
};
use pack_context_board::{keys, kinds, presets, verbs};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet};
use std::mem::discriminant;
use std::sync::LazyLock;
use std::time::{SystemTime, UNIX_EPOCH};

pub(super) mod asks;
pub(super) mod charter;

/// The start view as this program ships it.
static SHIPPED: LazyLock<ViewPlan> = LazyLock::new(|| {
    let layers = Layers {
        preset: Some(Made::alone(presets::shipped(&kinds::START_VIEW))),
        ..Layers::default()
    };
    let plan = resolve(&layers, &Room::default(), &|_| Ok(None));
    plan.expect("the start view this program ships resolves")
});

/// The blocks whose questions a start puts itself, and the label of each answer.
static DIRECT: [(&str, &str); 3] = [
    ("asks", "start.asks"),
    ("conduct", "start.conduct"),
    ("charter", "start.charter"),
];

/// The question of the block `id` as the view ships it.
fn shipped(id: &str) -> Option<&'static Query> {
    let mut blocks = SHIPPED.blocks.iter();
    let block = blocks.find(|block| block.path.last().is_some_and(|last| last.0 == id))?;
    match &block.source {
        BlockSource::Query(query) => Some(query),
        BlockSource::Text(_) | BlockSource::Program(_) => None,
    }
}

/// The question of the block `id` as the view ships it, for a start to put itself: its label, its verb and its
/// arguments.
pub(super) fn question(id: &str) -> Option<(&'static str, &'static str, String)> {
    let (_, label) = DIRECT.iter().find(|(block, _)| *block == id)?;
    let query = shipped(id)?;
    let args = match query.read.as_str() {
        charter::READ => charter::written(&charter::list_args(query)?),
        _ if query.args.is_empty() => "null".to_owned(),
        _ => return None,
    };
    Some((*label, query.read.as_str(), args))
}

/// What the door answered the very question of `query`, where a start put it itself.
fn direct<'a>(query: &Query, answers: &'a Answers<'_>) -> Option<&'a Result<Value, String>> {
    let same = |own: &'static Query| (&own.read, &own.args) == (&query.read, &query.args);
    let (_, label) = DIRECT
        .iter()
        .find(|(id, _)| shipped(id).is_some_and(same))?;
    answers.get(label)
}

// ---------------------------------------------------------------------------------------------
// The view, asked of the board
// ---------------------------------------------------------------------------------------------

const RUN: Purpose = Purpose::new("host.hook.start_view");

/// The start view of the one who asks, its questions put, and why it is as it is. The edits made before `opened` are in
/// it: asked for the same moment again it is the same view, whatever was edited since.
pub fn asked(opened: Moment) -> BuildCall {
    // No frame is kept of a start: nothing reads by this run and step.
    let run = Id::of(RUN, &[]);
    BuildCall {
        plain: BuildArgs {
            run,
            step: run,
            turn: None,
            part: forms::Part::State,
            message: None,
            budget_tokens: None,
            base: None,
            filler: None,
        },
        view: Some(ViewAsked {
            select: Select::Start,
            explain: true,
            opened: Some(opened),
            ..ViewAsked::default()
        }),
    }
}

static PEEK: Name = verbs::FRAME_PEEK;

/// The same as a call of a start's first request, its label the verb.
pub(super) fn peek(opened: Moment) -> (&'static str, &'static str, String) {
    let args = json!(asked(opened)).to_string();
    (PEEK.as_str(), PEEK.as_str(), args)
}

/// This moment, as the board counts it.
pub(super) fn now() -> Moment {
    let since = SystemTime::now().duration_since(UNIX_EPOCH);
    let since = since.unwrap_or_default().as_millis();
    Moment(u64::try_from(since).unwrap_or(u64::MAX))
}

/// What the board answered: each question with its answer, the values, and why the view is as it is.
struct Plan {
    slots: Vec<Slot>,
    values: Values,
    why: Derivation,
}

#[derive(Deserialize)]
struct Slot {
    block: BlockId,
    state: BlockState,
    /// The answer as its read's own form writes it; a list of its bytes, from a door that does not write it out.
    output: Value,
}

impl Plan {
    fn of(output: &Value) -> Result<Plan, String> {
        let view = &output["view"];
        let read = || -> serde_json::Result<Plan> {
            Ok(Plan {
                slots: Vec::deserialize(&view["start"]["slots"])?,
                values: Values::deserialize(&view["start"])?,
                why: Derivation::deserialize(&view["derivation"])?,
            })
        };
        let plan = read().map_err(|e| e.to_string())?;
        let slots = plan.slots.iter().map(|slot| Some(&slot.block));
        let blocks = plan.why.blocks.iter();
        if !slots.eq(blocks.map(|seen| seen.planned.path.last())) {
            return Err("its answers are not of its blocks".to_owned());
        }
        Ok(plan)
    }

    /// Who said the value in `zone`, as a read of the Setting it was (`key`) names it: the place that set it by that
    /// name or the preset; else the layer of the view.
    fn source(&self, zone: &str, key: &Name) -> Value {
        let mut values = self.why.values.iter();
        let value = values.find(|value| value.path == [BlockId::from(zone)]);
        let Some(Origin::Said(SaidAt { layer, cut, .. })) = value.map(|value| &value.reason.from)
        else {
            return json!(Source::Default);
        };
        let mut scoped = self.why.scoped.iter();
        match scoped.find(|set| &set.key == key && Some(&set.cut) == cut.as_ref()) {
            Some(set) => json!(Source::Row(set.by.place)),
            None if *layer == Layer::Preset => json!(Source::Default),
            None => json!(layer),
        }
    }
}

// ---------------------------------------------------------------------------------------------
// How much a start may carry
// ---------------------------------------------------------------------------------------------

/// The zone of the view each value stands in, and the name it had as a Setting.
static FIELDS: [(&str, Name); 5] = [
    ("count", keys::START_COUNT),
    ("bytes", keys::START_BYTES),
    ("fit", keys::START_FIT),
    ("ranking", keys::START_RANKING),
    ("labels_min", keys::START_LABELS_MIN),
];

/// Who said each value, by the name it had as a Setting.
type Sources = BTreeMap<&'static str, Value>;

/// How much a start may carry, as its view says it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Values {
    pub count: i64,
    pub bytes: i64,
    pub fit: Said,
    pub ranking: Said,
    pub labels_min: i64,
}

impl Values {
    /// Each value as `said` gives it by the name it had. One it does not give, or gives as another type, is as the view
    /// ships it.
    fn of(said: impl Fn(&str) -> Option<Said>) -> Values {
        let value = |field: usize| {
            let (zone, key) = &FIELDS[field];
            let mut values = SHIPPED.values.iter();
            let shipped = values.find(|value| value.path == [BlockId::from(*zone)]);
            let shipped = &shipped.expect("the start view ships each value").value;
            let said = said(key.as_str());
            let said = said.filter(|said| discriminant(said) == discriminant(shipped));
            said.unwrap_or_else(|| shipped.clone())
        };
        let number = |field| value(field).as_int().unwrap_or_default();
        Values {
            count: number(0),
            bytes: number(1),
            fit: value(2),
            ranking: value(3),
            labels_min: number(4),
        }
    }

    /// As the view ships them.
    pub fn shipped() -> Values {
        Values::of(|_| None)
    }

    /// How many a start recalls. Zero is a number: none. A number below it is none, and what the view ships holds.
    pub fn count(&self) -> usize {
        let count = |values: &Values| usize::try_from(values.count);
        let count = count(self).or_else(|_| count(&Values::shipped()));
        count.unwrap_or_default()
    }

    /// The most bytes a start prints. Zero would leave no room to say even that: what the view ships holds.
    pub fn byte_limit(&self) -> usize {
        let limit = |values: &Values| {
            usize::try_from(values.bytes)
                .ok()
                .filter(|bytes| *bytes > 0)
        };
        let limit = limit(self).or_else(|| limit(&Values::shipped()));
        limit.unwrap_or(usize::MAX)
    }
}

/// The values as a board that gives no plan holds them: under the names they had as Settings, asked together in one
/// request more, within the start's deadline.
fn held_by_name(hook: &Hook) -> (Values, Sources) {
    const READ: &str = "setting.read";
    let names = FIELDS.iter().map(|(_, key)| key.as_str());
    let asked: Vec<(&str, String)> = names.map(|key| (key, json!(key).to_string())).collect();
    let mut held: Sources = BTreeMap::new();
    if let Ok(told) = hook.told(asked.len()) {
        let calls = asked.iter().zip(&told);
        let params = calls.clone();
        let params = params.map(|((_, args), told)| hook.params(READ, args, Some(told)));
        let answers = door::ask_calls(&hook.door, &params.collect::<Vec<_>>());
        for (((key, args), told), answer) in calls.zip(answers.unwrap_or_default()) {
            if let Ok(answer) = hook.answered(READ, args, told, answer) {
                held.insert(*key, answer["output"].clone());
            }
        }
    }
    let values = Values::of(|key| Said::deserialize(&held.get(key)?["value"]).ok());
    for setting in held.values_mut() {
        *setting = setting["source"].clone();
    }
    (values, held)
}

// ---------------------------------------------------------------------------------------------
// What a receipt keeps of the view
// ---------------------------------------------------------------------------------------------

/// The view a start was made by, as its receipt keeps it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ViewUsed {
    /// The pin of the board's plan: the fingerprint of all it was resolved from and came to.
    pub pin: DefinitionDigest,
    /// The moment it was asked for ([`asked`]).
    pub opened: Moment,
    pub values: Values,
    /// What became of each block, in the view's order.
    pub blocks: Vec<BlockUsed>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BlockUsed {
    pub block: BlockId,
    pub read: Option<Name>,
    pub state: BlockState,
    /// The rows its read answered, and those of them it keeps.
    pub rows: usize,
    pub kept: usize,
    /// What the start printed of it, in its order, and what found no room: named as the receipt's `state` names it.
    /// What it keeps and neither names was told by an earlier start and has not changed.
    pub shown: Vec<String>,
    pub cut: Vec<String>,
    /// The lines and the bytes printed of it.
    pub lines: usize,
    pub bytes: usize,
}

impl ViewUsed {
    /// Whether the board still gives this very plan: `output` is what it answers now, asked for the same moment.
    pub fn stands(&self, output: &Value) -> bool {
        let now = Plan::of(output);
        now.is_ok_and(|now| (now.why.digest, now.values) == (self.pin, self.values.clone()))
    }
}

thread_local! {
    // Like the names in model_start, the final layout belongs to this one
    // hook thread. A refit replaces it. A receipt visits units in fit order.
    static LAYOUT: std::cell::RefCell<(Vec<usize>, bool)> =
        const { std::cell::RefCell::new((Vec::new(), false)) };
}

pub(super) fn fitted(sizes: Vec<usize>, conduct: bool) {
    LAYOUT.set((sizes, conduct));
}

pub(super) fn conduct_shown() -> bool {
    LAYOUT.with_borrow(|layout| layout.1)
}

/// A unit of a start after its fit: the block it was made of, its key, its lines, and its bytes where it is printed.
pub(super) struct Fitted {
    pub block: Option<usize>,
    pub key: String,
    pub lines: usize,
    pub bytes: Option<usize>,
}

// ---------------------------------------------------------------------------------------------
// The view as a start is made by it
// ---------------------------------------------------------------------------------------------

/// The view one start is made by: its blocks with their answers, in order, and how much it may carry.
pub(super) struct View {
    pub values: Values,
    pub sources: Sources,
    /// The person its questions were answered to.
    pub reader: Value,
    blocks: Vec<Block>,
    framing: String,
    /// The pin of the board's plan and the moment it was asked for; `None`: this is the view this program ships.
    plan: Option<(DefinitionDigest, Moment)>,
}

fn framing(values: &[core_pack_api::definition::PlannedValue]) -> String {
    let value = values
        .iter()
        .chain(&SHIPPED.values)
        .find(|v| v.path == [BlockId::from("conduct_framing")]);
    value
        .and_then(|v| v.value.as_text())
        .unwrap_or_default()
        .to_owned()
}

impl View {
    /// The view of this start, from the answers of its first request, whose peek named the moment `opened`.
    pub fn read(hook: &Hook, answers: &Answers<'_>, opened: Moment) -> View {
        let person = |label: &str| {
            let answer = answers.get(label)?.as_ref().ok()?;
            let id = answer.pointer("/receipt/actor/id")?;
            Some(id.clone()).filter(|id| !id.is_null())
        };
        let labels = DIRECT.iter().map(|(_, label)| *label);
        let mut readers = labels.chain([PEEK.as_str()]).filter_map(person);
        let reader = readers.next().unwrap_or_default();
        let (values, sources) = if stream::active(answers, "board") {
            let plan = match answers.get(PEEK.as_str()) {
                Some(Ok(answer)) => {
                    Plan::of(&answer["output"]).map_err(|why| format!("{PEEK}: {why}"))
                }
                Some(Err(why)) => Err(why.clone()),
                None => Err(format!("{PEEK}: not asked")),
            };
            match plan {
                Ok(plan) => return View::planned(plan, answers, reader, opened),
                Err(why) => {
                    let why = one_line(&why, 300);
                    eprintln!(
                        "oneiron hook: the start's blocks are as this program ships them: {why}"
                    );
                    held_by_name(hook)
                }
            }
        } else {
            (Values::shipped(), Sources::new())
        };
        let blocks = SHIPPED.blocks.iter();
        View {
            values,
            sources,
            reader,
            blocks: blocks.map(|block| Block::shipped(block, answers)).collect(),
            framing: framing(&[]),
            plan: None,
        }
    }

    fn planned(plan: Plan, answers: &Answers<'_>, reader: Value, opened: Moment) -> View {
        let source =
            |(zone, key): &'static (&'static str, Name)| (key.as_str(), plan.source(zone, key));
        let sources = FIELDS.iter().map(source).collect();
        let slots = plan.slots.into_iter().zip(&plan.why.blocks);
        let mut blocks: Vec<_> = slots
            .map(|(slot, seen)| Block::planned(slot, seen, answers))
            .collect();
        // A board from before conduct may still give a plan. Preserve its pin and the
        // reader's selection of a personal note, but supply the missing question.
        if !blocks.iter().any(|block| block.id.0 == "conduct") {
            let at = blocks
                .iter()
                .position(Block::is_charter)
                .unwrap_or(blocks.len());
            let conduct = SHIPPED
                .blocks
                .iter()
                .find(|block| block.path.last() == Some(&BlockId::from("conduct")))
                .expect("the start view ships conduct");
            blocks.insert(at, Block::shipped(conduct, answers));
        }
        View {
            values: plan.values,
            sources,
            reader,
            blocks,
            framing: framing(&plan.why.values),
            plan: Some((plan.why.digest, opened)),
        }
    }

    /// Shows the asks and ordinary blocks. The standing texts have their own delivery policy.
    pub fn show(&mut self, page: &mut Page<'_>) {
        let mut shown = BTreeSet::new();
        for (at, block) in self.blocks.iter_mut().enumerate() {
            if block.id.0 == "conduct" {
                continue;
            }
            if block.reads() == Some(asks::READ) {
                asks::show(at, block, &mut shown, page);
            } else if !block.is_charter() {
                block.show(at, page);
            }
        }
    }

    /// The tokens each block may take that says a size of its own.
    pub fn rooms(&self) -> Vec<Option<usize>> {
        self.blocks.iter().map(|block| block.room).collect()
    }

    /// What the receipt keeps of the view: `units` are the start's, in the order they were fitted. `None` where no
    /// board gave a plan.
    pub fn used(&self, units: impl Iterator<Item = Fitted>) -> Option<ViewUsed> {
        let (pin, opened) = self.plan?;
        let mut blocks: Vec<BlockUsed> = self.blocks.iter().map(Block::used).collect();
        let mut sizes = LAYOUT
            .with_borrow_mut(|layout| std::mem::take(&mut layout.0))
            .into_iter();
        for unit in units {
            let bytes = unit.bytes.map(|bytes| sizes.next().unwrap_or(bytes));
            let Some(block) = unit.block.and_then(|at| blocks.get_mut(at)) else {
                continue;
            };
            if let Some(bytes) = bytes {
                block.shown.push(unit.key);
                block.lines += unit.lines;
                block.bytes += bytes;
                continue;
            }
            block.cut.push(unit.key);
            let lines = u32::try_from(unit.lines).unwrap_or(u32::MAX);
            let before = match block.state {
                BlockState::Cut { lines } => lines,
                _ => 0,
            };
            block.state = BlockState::Cut {
                lines: before.saturating_add(lines),
            };
        }
        let values = self.values.clone();
        Some(ViewUsed {
            pin,
            opened,
            values,
            blocks,
        })
    }
}

/// What a start has made so far, which the blocks add their lines to.
pub(super) struct Page<'p> {
    pub lines: &'p mut Vec<String>,
    pub parts: &'p mut Vec<Part>,
    pub unread: &'p mut Vec<Unread>,
    /// The one fit of the start, where a board is in force.
    pub board: Option<&'p mut Frame>,
}

impl Page<'_> {
    /// Adds `lines` of the block `at`: one unit of the fit, which `unit` makes of them.
    fn add(&mut self, at: usize, lines: Vec<String>, unit: impl FnOnce(&[String]) -> Unit) {
        if let Some(board) = &mut self.board {
            board.add(unit(&lines).of_block(at));
        }
        self.lines.extend(lines);
    }
}

// ---------------------------------------------------------------------------------------------
// One block
// ---------------------------------------------------------------------------------------------

/// What the source of a block gave.
enum Answer {
    /// What its read answered.
    Read(Value),
    /// Its own words, or what its program said.
    Words(String),
    /// It was not read: the call and its error, as a door says it.
    Unread(String),
    /// Nothing of it is for this start.
    Nothing,
}

impl Answer {
    /// What the start was answered itself, where it put the very question of `query`.
    fn own(query: &Query, answers: &Answers<'_>) -> Option<Answer> {
        Some(match direct(query, answers)? {
            Ok(answer) => Answer::Read(answer["output"].clone()),
            Err(why) => Answer::Unread(why.clone()),
        })
    }
}

/// One block of the view and what it gave.
struct Block {
    id: BlockId,
    source: BlockSource,
    folded: bool,
    /// The tokens it may take, where it says a size of its own.
    room: Option<usize>,
    state: BlockState,
    answer: Answer,
    /// The rows its read answered, and those of them it keeps.
    rows: usize,
    kept: usize,
}

impl Block {
    fn new(planned: &PlannedBlock, state: BlockState, answer: Answer) -> Block {
        Block {
            id: planned.path.last().cloned().unwrap_or(BlockId::WHOLE),
            source: planned.source.clone(),
            folded: planned.folded,
            room: None,
            state,
            answer,
            rows: 0,
            kept: 0,
        }
    }

    /// A block of the view this program ships.
    fn shipped(planned: &PlannedBlock, answers: &Answers<'_>) -> Block {
        let answer = match &planned.source {
            BlockSource::Query(query) => Answer::own(query, answers).unwrap_or(Answer::Nothing),
            BlockSource::Text(words) => Answer::Words(words.clone()),
            BlockSource::Program(_) => Answer::Nothing,
        };
        Block::new(planned, BlockState::Included, answer)
    }

    /// A block of the board's plan, with what stands in its slot.
    fn planned(slot: Slot, seen: &BlockSeen, answers: &Answers<'_>) -> Block {
        let query = match &seen.planned.source {
            BlockSource::Query(query) => Some(query),
            BlockSource::Text(_) | BlockSource::Program(_) => None,
        };
        let read = query.map_or("its program", |query| query.read.as_str());
        let own = query.and_then(|query| Answer::own(query, answers));
        let answer = match (&slot.state, own) {
            (BlockState::Omitted(WhyOmitted::NotNow | WhyOmitted::Nothing), _) => Answer::Nothing,
            (_, Some(own)) => own,
            (BlockState::Omitted(WhyOmitted::Refused(word)), None) => {
                Answer::Unread(format!("{read}: refused ({word})"))
            }
            (BlockState::Omitted(_), None) => Answer::Unread(format!("{read}: it does not read")),
            _ if query.is_none() => Answer::Words(words(&slot.output)),
            _ if left_as_bytes(&slot.output) => {
                Answer::Unread(format!("{read}: the door does not write its answer out"))
            }
            _ => Answer::Read(slot.output),
        };
        let state = match (&answer, slot.state) {
            (Answer::Read(_) | Answer::Words(_), _) => BlockState::Included,
            (
                Answer::Unread(_),
                BlockState::Included | BlockState::Folded | BlockState::Cut { .. },
            ) => BlockState::Omitted(WhyOmitted::Unreadable),
            (Answer::Unread(_) | Answer::Nothing, state) => state,
        };
        let own = matches!(seen.sized_by, SizedBy::Own { .. });
        let tokens = seen.planned.size.tokens.filter(|_| own);
        Block {
            room: tokens.map(|tokens| usize::try_from(tokens).unwrap_or(usize::MAX)),
            ..Block::new(&seen.planned, state, answer)
        }
    }

    fn query(&self) -> Option<&Query> {
        match &self.source {
            BlockSource::Query(query) => Some(query),
            BlockSource::Text(_) | BlockSource::Program(_) => None,
        }
    }

    fn reads(&self) -> Option<&str> {
        self.query().map(|query| query.read.as_str())
    }

    /// True for the block that shows the charter: there is one, by its id, as a start keeps one mark of what it
    /// delivered whole.
    fn is_charter(&self) -> bool {
        self.id.0 == charter::BLOCK && self.reads() == Some(charter::READ)
    }

    /// The rows the block keeps of `rows`, in its order: those its filter passes, sorted as it says, as many as it asks.
    fn keeps<'r>(&self, rows: impl Iterator<Item = &'r Value>) -> Vec<&'r Value> {
        let Some(query) = self.query() else {
            return rows.collect();
        };
        let passes = |row: &&Value| {
            let mut tests = query.filter.iter();
            tests.all(|test| cell(row, &test.cell).is_some_and(|word| test.is.contains(&word)))
        };
        let mut kept: Vec<&Value> = rows.filter(passes).collect();
        for key in query.sort.iter().rev() {
            kept.sort_by(|a, b| order(a, b, key));
        }
        if let Some(rows) = query.rows {
            kept.truncate(usize::try_from(rows).unwrap_or(usize::MAX));
        }
        kept
    }

    /// Shows a block that is neither the asks nor the charter: its words or its program's, quoted. Such a block has no
    /// read that gives it again, and is shown at each start.
    fn show(&mut self, at: usize, page: &mut Page<'_>) {
        let name = format!("the block {} of your start view", one_line(&self.id.0, 100));
        let words = match &self.answer {
            Answer::Words(words) if !words.trim().is_empty() => words,
            Answer::Words(_) | Answer::Nothing => return,
            Answer::Unread(why) => return page.unread.push(Unread::of(name, why)),
            Answer::Read(_) => {
                let read = self.reads().unwrap_or_default();
                let why = format!("{read}: a start shows no answer of this read");
                self.state = BlockState::Omitted(WhyOmitted::Unreadable);
                return page.unread.push(Unread::of(name, &why));
            }
        };
        let count = words.lines().count();
        let mut lines = vec![format!("- {name} ({count} lines):")];
        if self.folded {
            lines = vec![format!("- {name} ({count} lines, folded)")];
        } else {
            lines.extend(words.lines().map(|line| format!("  | {line}")));
        }
        page.add(at, lines, |lines| {
            Unit::new("block", &self.id.0, lines, String::new())
        });
    }

    fn used(&self) -> BlockUsed {
        let folded = self.folded && self.state == BlockState::Included;
        let state = if folded {
            BlockState::Folded
        } else {
            self.state.clone()
        };
        BlockUsed {
            block: self.id.clone(),
            read: self.query().map(|query| query.read.clone()),
            state,
            rows: self.rows,
            kept: self.kept,
            shown: Vec::new(),
            cut: Vec::new(),
            lines: 0,
            bytes: 0,
        }
    }
}

/// True for an answer a door left as its bytes, one of before it wrote them out. No answer a start shows is a list of
/// numbers.
fn left_as_bytes(output: &Value) -> bool {
    let list = output.as_array().filter(|list| !list.is_empty());
    list.is_some_and(|list| list.iter().all(Value::is_u64))
}

/// The words of a block that is no question, as the door writes them or as their bytes.
fn words(output: &Value) -> String {
    if let Some(words) = output.as_str() {
        return words.to_owned();
    }
    let bytes = Vec::<u8>::deserialize(output).unwrap_or_default();
    String::from_utf8_lossy(&bytes).into_owned()
}

/// The word of a row's cell, as a filter names it; `None` where it has none.
fn cell(row: &Value, name: &str) -> Option<String> {
    match row.get(name)? {
        Value::Null => None,
        Value::String(word) => Some(word.clone()),
        other => Some(other.to_string()),
    }
}

/// Two rows in the order `by`: numbers as numbers and before words, words as words. A row without the cell stands last
/// whichever way it goes.
fn order(a: &Value, b: &Value, by: &SortKey) -> Ordering {
    let number = |row: &Value| {
        let cell = row.get(&by.cell)?;
        let whole = cell.as_i64().map(i128::from);
        whole.or_else(|| cell.as_u64().map(i128::from))
    };
    // A cell that is no number: false stands before true, so a number comes first.
    let key =
        |row: &Value| cell(row, &by.cell).map(|word| (number(row).is_none(), number(row), word));
    match (key(a), key(b)) {
        (Some(a), Some(b)) if by.descending => b.cmp(&a),
        (Some(a), Some(b)) => a.cmp(&b),
        (a, b) => a.is_none().cmp(&b.is_none()),
    }
}
