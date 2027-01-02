//! The assembly of a frame for a step: the blocks of the view in their order (the board's own reads, other packs'
//! sections through the port `board.section`, any other read, words and programs), the reader's layout, the render
//! under the cap, and the kept row.

use super::pin_lines::{self, PinLine};
use super::view::View;
use super::view::sources::{self, Read};
use super::{Call, done, explain, kept, layout_rows, legacy_shape, pins, start, unreadable, view};
use crate::delta::{Base, FrameKind, Snapshot};
use crate::forms::{
    BlockSeen, BlockState, BuildArgs, BuildCall, CellValue, Cut, Delta, Frame, FrameAnswer,
    FrameLine, FrameMore, FrameSection, Part, RenderSeen, RowsCut, SectionAnswer,
    SectionLayoutState, SectionRequest, SectionView, Select, SizedBy, TypedRow, WhyOmitted,
};
use crate::frame::{
    self, BudgetRequest, CollapseRank, FrameInput, Header, RenderRules, Section, SectionPolicy,
    Settled, SettledSection, SettledView, SplitRender,
};
use crate::layout::{self, FoldSummary, Layout, SectionFold};
use crate::{keys, kinds, outside, port, reads};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::schedule::ArgSource;
use core_pack_api::decls::setting::Value;
use core_pack_api::definition::{self, BlockSource, Placement, PlannedBlock, Query};
use core_pack_api::rows::store::{Batch, RowKey};
use core_pack_api::{Answer, PortAnswer, PortCall};
use std::collections::{BTreeMap, BTreeSet};

/// Ceilings in code on what a caller or a filler can hand in.
pub const MESSAGE_MAX_BYTES: usize = 64 * 1024;
pub const ANSWER_MAX_BYTES: usize = 1024 * 1024;
pub const CELLS_PER_ROW_MAX: usize = 16;
pub const VERBS_PER_ROW_MAX: usize = 8;
pub const COUNTS_MAX: usize = 8;
/// The rows of a section that `board.rows.section` does not name.
pub const ROWS_DEFAULT: usize = 16;
/// The most bytes of one text cell in a row: the row ceiling less a kibibyte for the row's other tokens. A longer
/// text shows as a preview (the old task label's rule, `crates/oneiron/src/context_board/frame.rs`).
pub const TEXT_CELL_MAX_BYTES: usize = frame::MAX_ROW_BYTES - 1024;
/// The most bytes of the `you:` line.
const YOU_MAX_BYTES: usize = 480;
/// The room of the longest `you:` line in a frame: its bytes and its line feed, as the board counts tokens.
const YOU_RESERVE_TOKENS: usize = (YOU_MAX_BYTES + 1).div_ceil(4);
/// The room of the fixed lines the part after a prefix opens with: its envelope and the legend.
const TAIL_FIXED_TOKENS: usize = 64;
/// What a prefix leaves the part after it: that part's fixed lines and the longest `you:` line. A bound in code that
/// reads nothing of the frame, so what the prefix may take is the same whichever forks come and go.
const TAIL_RESERVE_TOKENS: usize = TAIL_FIXED_TOKENS + YOU_RESERVE_TOKENS;
/// The most times the budget is revised for the line that names its cut.
const CUT_LINE_ROUNDS: usize = 4;

pub(crate) const PURPOSE_TEXT: Purpose = Purpose::new("board.frame.text");
const PURPOSE_HANDLE: Purpose = Purpose::new("board.row.handle");

/// The count of a text's tokens. The old engine counted with an outside tokenizer; a count for every pack is the
/// core's to give (the request BOARD-N1). Until then: four bytes to a token, rounded up.
pub fn count_tokens(text: &str) -> usize {
    frame::tokens_for_bytes(text.len())
}

fn handle(row: &RowKey) -> String {
    Id::of(PURPOSE_HANDLE, &[row.table.as_str().as_bytes(), &row.key]).short()
}

/// One line before the render: its text, and the row it shows.
struct Line {
    text: String,
    row: Option<RowKey>,
    version: Option<Id>,
    verbs: Vec<Name>,
    pinned: bool,
}

/// One section before the render.
struct Drafted {
    key: String,
    heading: String,
    part: Part,
    total: u64,
    policy: SectionPolicy,
    lines: Vec<Line>,
    /// Rows the build read whose line is over the row ceiling: the section shows its count rows in their place.
    undrawn: Vec<RowKey>,
    count_rows: Vec<String>,
    summary: Option<FoldSummary>,
    of: OfBlock,
}

/// What a section has from the block of the view it is drawn of.
#[derive(Default)]
struct OfBlock {
    /// The block's number in the plan.
    block: usize,
    size: Option<usize>,
    whole_tokens: usize,
    folded: bool,
    prefix: bool,
    /// The block is none of the shipped reads: it stands in a frame with no row of its own.
    authored: bool,
    /// The rows it was made from beside those its lines name.
    behind: Vec<RowKey>,
    /// The pins its lines are, one a line; none of any other section.
    pins: Vec<PinLine>,
}

impl Drafted {
    /// How many of its pins carry fewer of their words than their reader asks for, for want of room.
    fn shortened(&self) -> usize {
        let pins = self.of.pins.iter();
        pins.filter(|pin| pin.is_shortened()).count()
    }

    /// The section to lay out, kept to its block's own size or folded as its block says, and the tokens it counts
    /// shown whole.
    fn section(&mut self, rules: &RenderRules<'_>, attention_rows: usize) -> Option<Section> {
        let section = self.whole(rules)?;
        self.of.whole_tokens = section.full_view_tokens(rules);
        if self.of.folded {
            let counted = FoldSummary::total(self.lines.len());
            let summary = self.summary.as_ref().unwrap_or(&counted);
            let fold = SectionFold::default();
            let line = layout::fold_line(&self.key, summary, &fold, None, attention_rows);
            return Some(section.folded(line, &[]));
        }
        let fitted = self.of.size.map(|size| section.fitted(size, rules));
        Some(fitted.unwrap_or(section))
    }

    fn whole(&self, rules: &RenderRules<'_>) -> Option<Section> {
        let rows = |pinned: bool| self.lines.iter().filter(move |line| line.pinned == pinned);
        // A section with a row over the ceiling is not refused: it renders its count rows (the old frame, FIX 9757).
        let (detail, keys) = if self.undrawn.is_empty() {
            rows(false).map(|line| (line.text.clone(), line.row.clone())).unzip()
        } else {
            (self.count_rows.clone(), vec![None; self.count_rows.len()])
        };
        let section = Section::new(self.heading.clone(), rows(true).map(|line| line.text.clone()).collect(), detail, self.count_rows.clone(), self.policy, rules).ok()?.with_row_keys(keys);
        Some(match &self.summary {
            Some(summary) => section.with_fold_summary(summary.clone()),
            None => section,
        })
    }
}

/// Whether the text of a row is escaped, as quoted data. An unreadable value reads as the strictest: it is.
fn fenced(call: &Call<'_>) -> bool {
    let fenced = call.cx.settings.get(&keys::OUTSIDE_TEXT_FENCED_AS_DATA);
    fenced.and_then(Value::as_bool).unwrap_or(true)
}

/// What one build is drawn by, read once from its view and the act's Settings.
struct Settings {
    shares: BTreeMap<String, u32>,
    rows: BTreeMap<String, usize>,
    order: Vec<CollapseRank>,
    fenced: bool,
    attention_rows: usize,
    recall_deadline_ms: u64,
}

impl Settings {
    fn read(call: &Call<'_>, view: &View) -> Settings {
        let shipped = |key: &Name| legacy_shape::shipped_value(key);
        // A value of the wrong type, which an author can write, reads as what was shipped.
        let int = |zone: &str, key: &Name| {
            let said = view.value(zone).and_then(Value::as_int);
            said.or_else(|| shipped(key).as_int()).unwrap_or_default()
        };
        let ints = |zone: &str| -> BTreeMap<String, i64> {
            let map = view.value(zone).and_then(Value::as_map).into_iter().flatten();
            map.filter_map(|(name, value)| Some((name.clone(), value.as_int()?)))
                .collect()
        };
        let order = |value: &Value| -> Option<Vec<CollapseRank>> {
            let names = value.as_list()?.iter();
            let ranks = names.filter_map(|name| CollapseRank::parse(name.as_text()?));
            Some(ranks.collect())
        };
        let listed = view.value("collapse_order").and_then(order);
        let shares = ints("budget.section").into_iter();
        let rows = ints("rows.section").into_iter();
        let attention = int("fold.attention_rows", &keys::FOLD_ATTENTION_ROWS);
        let millis = |key: &Name, default| {
            call.cx.settings.get(key).and_then(Value::as_int).unwrap_or(default)
        };
        let rank_ms = millis(&keys::START_RANK_MS, 5_000);
        let deadline_ms = millis(&keys::START_DEADLINE_MS, 10_000);
        Settings {
            shares: shares
                .map(|(name, share)| (name, share.clamp(0, 100) as u32))
                .collect(),
            rows: rows
                .map(|(name, rows)| (name, usize::try_from(rows).unwrap_or(0)))
                .collect(),
            order: listed
                .or_else(|| order(&shipped(&keys::COLLAPSE_ORDER)))
                .unwrap_or_default(),
            fenced: fenced(call),
            attention_rows: usize::try_from(attention).unwrap_or(0),
            recall_deadline_ms: rank_ms.min(deadline_ms).max(1) as u64,
        }
    }
    fn rows_of(&self, section: &str) -> usize {
        self.rows.get(section).copied().unwrap_or(ROWS_DEFAULT)
    }
}

/// The reader's pins: a pinned section, never collapsed and never cut, of at most the `most` lines its block asks for.
/// Each line has the words of the row it pins, as many of them as the reader's Setting says.
fn pins_section(call: &Call<'_>, most: Option<usize>) -> Option<Drafted> {
    let shown = pins::shown(call);
    let total = shown.len();
    let asked = pin_lines::asked(call);
    let (mut lines, mut of) = (Vec::new(), OfBlock::default());
    for (pin, row) in shown.into_iter().take(most.unwrap_or(total)) {
        let (line, from) = PinLine::of(call, handle(&pin.row), (&pin, &row), asked);
        let line = line.within_the_row_ceiling();
        lines.push(Line {
            text: line.text(),
            version: Some(row.version()),
            row: Some(pin.row),
            verbs: line.verbs(),
            pinned: true,
        });
        of.behind.extend(from);
        of.pins.push(line);
    }
    (total > 0).then(|| Drafted { key: "pins".into(), heading: "PINS".into(), part: Part::State, total: total as u64, policy: SectionPolicy { pinned: true, rank: None }, lines, undrawn: Vec::new(), count_rows: Vec::new(), summary: None, of })
}

/// The line of the reader's pin on `row` as a frame would have it now, with all of the row's words.
pub(super) fn whole_pin(call: &Call<'_>, row: &RowKey) -> Option<FrameLine> {
    let mut shown = pins::shown(call).into_iter();
    let (pin, stands) = shown.find(|(pin, _)| pin.row == *row)?;
    let (line, _) = PinLine::of(call, handle(row), (&pin, &stands), usize::MAX);
    let text = line.text();
    Some(FrameLine {
        row: Some(pin.row),
        version: Some(stands.version()),
        text: if fenced(call) { frame::escape_text(&text) } else { text },
        verbs: line.verbs(),
        pinned: true,
    })
}

/// Cuts the longest words of a frame's pins until their lines count more than `less` tokens fewer, and draws those
/// lines again. False: no pin has a word left.
fn shorten_pins(drafted: &mut [Drafted], sections: &mut [Section], less: usize, rules: &RenderRules<'_>) -> bool {
    let pins = drafted.iter_mut().flat_map(|draft| &mut draft.of.pins);
    if !pin_lines::shorten(&mut pins.collect::<Vec<_>>(), less, rules) {
        return false;
    }
    for (draft, section) in drafted.iter_mut().zip(sections) {
        if draft.of.pins.is_empty() {
            continue;
        }
        for (line, pin) in draft.lines.iter_mut().zip(&draft.of.pins) {
            (line.text, line.verbs) = (pin.text(), pin.verbs());
        }
        section.set_pinned_rows(draft.lines.iter().map(|line| line.text.clone()).collect());
    }
    true
}

/// The worlds the reader's scope reaches, as the Gate made it for this act: a world the reader may not see is in
/// no sight, so it has no line, no label and no count here.
fn worlds_section(call: &Call<'_>, shown: usize) -> Option<Drafted> {
    let mut sights: BTreeMap<Id, usize> = BTreeMap::new();
    for sight in &call.cx.scope.sights {
        *sights.entry(sight.place.world).or_default() += 1;
    }
    let total = sights.len();
    let mut lines: Vec<Line> = sights.iter().take(shown).map(|(world, sights)| Line { text: format!("{} sights={sights}", world.short()), row: None, version: None, verbs: Vec::new(), pinned: false }).collect();
    if total > shown {
        lines.push(Line { text: format!("+{} more", total - shown), row: None, version: None, verbs: Vec::new(), pinned: false });
    }
    (total > 0).then(|| Drafted { key: "worlds".into(), heading: "WORLDS".into(), part: Part::State, total: total as u64, policy: SectionPolicy { pinned: false, rank: Some(CollapseRank::Worlds) }, lines, undrawn: Vec::new(), count_rows: vec![format!("count: {total}")], summary: Some(FoldSummary::total(total)), of: OfBlock::default() })
}

/// A text cell as a quoted leaf of at most [`TEXT_CELL_MAX_BYTES`]: a longer text is cut to a preview at a
/// character boundary and ended with an ellipsis, so one long cell of outside text never takes its row, and with
/// it its section, out of the frame.
fn text_leaf(words: &str) -> String {
    let mut quoted = frame::quoted_leaf(words);
    let mut room = TEXT_CELL_MAX_BYTES - 2;
    while quoted.len() > TEXT_CELL_MAX_BYTES {
        quoted = frame::quoted_leaf(&frame::one_line_prefix(words, room));
        room = room.saturating_sub(quoted.len().saturating_sub(TEXT_CELL_MAX_BYTES).max(1));
    }
    quoted
}

/// One typed row as a line: the row's handle, each cell as `label=value`, then the verbs. `None`: a cell or a
/// verb breaks the port's rules, and the whole section is left out. The row ceiling is the caller's to check.
fn drawn(call: &Call<'_>, filler: &Name, row: &TypedRow) -> Option<String> {
    if row.cells.len() > CELLS_PER_ROW_MAX || row.verbs.len() > VERBS_PER_ROW_MAX || row.verbs.iter().any(|verb| !verb.is_under(filler) || verb == filler) {
        return None;
    }
    let mut text = handle(&row.key);
    for cell in &row.cells {
        if !layout::is_section_key(&cell.label) {
            return None;
        }
        let value = match &cell.value {
            CellValue::Text(words) => text_leaf(words),
            CellValue::Int(number) => number.to_string(),
            CellValue::Flag(flag) => flag.to_string(),
            CellValue::At(moment) => moment.0.to_string(),
            // Another row is named only when the caller's view gives it.
            CellValue::Row(other) => match call.view.get(other) {
                Some(_) => handle(other),
                None => continue,
            },
            CellValue::Person(person) => person.short(),
            CellValue::Word(word) => word.as_str().to_owned(),
        };
        text.push_str(&format!(" {}={value}", cell.label));
    }
    if !row.verbs.is_empty() {
        text.push_str(&format!(" verbs={}", row.verbs.iter().map(Name::as_str).collect::<Vec<_>>().join(",")));
    }
    Some(text)
}

/// The section of ONE other pack, asked through the port. `Ok(None)`: the reader has nothing in it. `Err`: the
/// filler is absent, off, held or refused, or its answer breaks the port's rules: the section is left out.
fn filled_section(call: &Call<'_>, filler: &Name, request: &SectionRequest) -> Result<Option<Drafted>, ()> {
    let to = PortCall::new(port::SECTION, port::FILL).filled_by(filler.clone());
    let PortAnswer::Answered(bytes) = call.core.call_port(&to, &postcard::to_allocvec(request).expect("plain data"), None) else { return Err(()) };
    if bytes.len() > ANSWER_MAX_BYTES {
        return Err(());
    }
    let answer: SectionAnswer = postcard::from_bytes(&bytes).map_err(|_| ())?;
    if answer.counts.len() > COUNTS_MAX
        || answer.counts.iter().any(|count| !layout::is_section_key(&count.label))
    {
        return Err(());
    }
    let mut lines = Vec::new();
    for row in answer.rows.iter().take(request.rows_max as usize) {
        let text = drawn(call, filler, row).ok_or(())?;
        // The row through the caller's own view: one it does not give has no line, and its stamp is the core's.
        let Some(stored) = call.view.get(&row.key) else { continue };
        lines.push(Line { text, row: Some(row.key.clone()), version: Some(stored.version()), verbs: row.verbs.clone(), pinned: row.pinned });
    }
    // A row still over the ceiling after its previews: no line of the section is drawn, its counts are.
    let undrawn: Vec<RowKey> = if lines.iter().any(|line| line.text.len() > frame::MAX_ROW_BYTES) { lines.drain(..).filter_map(|line| line.row).collect() } else { Vec::new() };
    if lines.is_empty() && undrawn.is_empty() && answer.total == 0 {
        return Ok(None);
    }
    let total = answer.total as usize;
    let summary = answer
        .counts
        .iter()
        .fold(FoldSummary::total(total), |summary, count| {
            summary.count_rows(
                count.label.clone(),
                count.count as usize,
                count
                    .rows
                    .iter()
                    .filter(|row| call.view.get(row).is_some())
                    .map(handle)
                    .collect(),
            )
        });
    let key = filler.as_str().to_owned();
    Ok(Some(Drafted { heading: key.to_uppercase(), key, part: request.part, total: answer.total, policy: SectionPolicy { pinned: false, rank: Some(CollapseRank::OtherPacks) }, lines, undrawn, count_rows: vec![format!("count: {total}")], summary: Some(summary), of: OfBlock::default() }))
}

/// The line that names what the cap cost a frame: the steps of the collapse that were taken, the rows cut below a
/// pinned floor by section, the pins that were shortened, shares that were scaled, a floor that is over the cap. No line
/// when nothing was cut.
fn cut_line(settled: &frame::Decision, drafted: &[Drafted], shares_scaled: bool) -> Vec<String> {
    let mut said: Vec<String> = settled.applied.iter().map(|rank| format!("collapsed {}", rank.as_str())).collect();
    let cuts = drafted.iter().zip(&settled.rows_cut);
    for (draft, cut) in cuts {
        let rows = cut + draft.undrawn.len();
        if rows > 0 {
            said.push(format!("{rows} rows of {} cut", draft.key));
        }
    }
    for draft in drafted {
        let texts = draft.shortened();
        said.extend((texts > 0).then(|| format!("{texts} texts of {} shortened", draft.key)));
    }
    said.extend(shares_scaled.then(|| "shares scaled to the cap".to_owned()));
    said.extend(settled.floor_exceeds_cap.then(|| "the pinned floor is over the cap".to_owned()));
    if said.is_empty() { Vec::new() } else { vec![format!("cut: {}", said.join(" · "))] }
}

fn layout_state(layout: &Layout, section: &str) -> SectionLayoutState {
    let (fold, filter) = (layout.fold(section), layout.filter(section));
    SectionLayoutState { folded: fold.is_some(), keep: fold.map(|fold| fold.keep.clone()).unwrap_or_default(), who: filter.and_then(|filter| filter.who.clone()), status: filter.map(|filter| filter.status.clone()).unwrap_or_default() }
}

/// A frame's lines by key, as a delta is made from them.
fn snapshot(frame: &Frame) -> Snapshot {
    let mut rows = BTreeMap::new();
    for section in &frame.sections {
        for (index, line) in section.lines.iter().enumerate() {
            let line_key = line.row.as_ref().map_or_else(|| index.to_string(), handle);
            rows.insert(format!("{}/{}/{line_key}", section.key, section.part as u8), line.text.clone());
        }
    }
    Snapshot { epoch: 0, keyframe: frame.state_text.clone(), rows }
}

/// What a block's sections are asked with.
struct Asked<'a> {
    args: &'a BuildArgs,
    settings: &'a Settings,
    layout: &'a Layout,
    cap: usize,
}

/// A block's own name, the last of its path.
fn id_of(block: &PlannedBlock) -> &str {
    block.path.last().map_or("", |id| id.0.as_str())
}

/// The pack a block asks its section of: the one it names, or the one the call names.
fn filler_of(query: &Query, args: &BuildArgs) -> Option<Name> {
    match query.args.as_slice() {
        [ArgSource::Literal(name)] => postcard::from_bytes(name).ok(),
        _ => args.filler.clone(),
    }
}

/// The sections of another pack a block asks for: of the state, and in a query part the one of that part too.
fn filled(call: &Call<'_>, query: &Query, asked: &Asked<'_>, cut: &mut Cut) -> Result<Vec<Drafted>, WhyOmitted> {
    let Asked { args, settings, layout, cap } = asked;
    let filler = filler_of(query, args).ok_or(WhyOmitted::NoFiller)?;
    let key = filler.as_str();
    let most = query.rows.map_or_else(
        || settings.rows_of(key),
        |rows| usize::try_from(rows).unwrap_or(usize::MAX),
    );
    let parts: &[Part] = if args.part == Part::Query {
        &[Part::State, Part::Query]
    } else {
        &[Part::State]
    };
    let mut drafted = Vec::new();
    let mut nothing = WhyOmitted::Nothing;
    for part in parts {
        let rows_max = u32::try_from(layout.row_allotment(key, *cap, most)).unwrap_or(u32::MAX);
        let budget_tokens = layout.share_tokens(key, *cap).unwrap_or(*cap) as u32;
        let message = if *part == Part::Query { args.message.clone() } else { None };
        match filled_section(call, &filler, &SectionRequest { part: *part, message, budget_tokens, rows_max, after: None, layout: layout_state(layout, key) }) {
            Ok(section) => drafted.extend(section),
            Err(()) => {
                nothing = WhyOmitted::NoSection;
                left_out(cut, key);
            }
        }
    }
    if drafted.is_empty() { Err(nothing) } else { Ok(drafted) }
}

/// Names a section the frame has not, once.
fn left_out(cut: &mut Cut, key: &str) {
    if !cut.sections_left_out.iter().any(|left| left == key) {
        cut.sections_left_out.push(key.to_owned());
    }
}

const MEMORIES: &str = "memories";
const RECALL_ASK: Name = Name::new("recall.ask");

/// Recall is a query of the frame itself, after the view's blocks. Record the read in
/// the explanation, but not the caller's message in the kept plan.
fn memories_block() -> PlannedBlock {
    PlannedBlock {
        path: vec![MEMORIES.into()],
        source: BlockSource::Query(Query {
            read: RECALL_ASK,
            args: Vec::new(),
            filter: Vec::new(),
            rows: None,
            sort: Vec::new(),
        }),
        folded: false,
        placement: Placement::Tail,
        when: definition::When::Always,
        size: Default::default(),
        reasons: BTreeMap::new(),
    }
}

/// Ask as the frame's reader at this place. Keep recall's order and passages, but
/// take visibility and the version of each row from the board's own view.
fn memories_section(
    call: &Call<'_>,
    asked: &Asked<'_>,
    question: &str,
) -> Result<Drafted, WhyOmitted> {
    let most = asked.settings.rows_of(MEMORIES);
    let rows = asked.layout.row_allotment(MEMORIES, asked.cap, most);
    let tokens = asked
        .layout
        .share_tokens(MEMORIES, asked.cap)
        .unwrap_or(asked.cap);
    // Zero means unbounded to recall, not an empty allotment.
    if rows == 0 || tokens == 0 {
        return Err(WhyOmitted::Nothing);
    }
    let args = forms_recall_ranking::AskArgs {
        question: question.to_owned(),
        inside: vec![call.cx.place],
        rows: Some(u32::try_from(rows).unwrap_or(u32::MAX)),
        reader_tokens: Some(tokens as u64),
        deadline_ms: Some(asked.settings.recall_deadline_ms),
        ..Default::default()
    };
    let input = postcard::to_allocvec(&args).expect("plain data");
    let read = sources::asked(call, &RECALL_ASK, input)?;
    let reply: forms_recall_ranking::Reply =
        postcard::from_bytes(&read.output).map_err(|_| WhyOmitted::Unreadable)?;
    let lines: Vec<Line> = reply
        .rows
        .into_iter()
        .take(rows)
        .filter_map(|row| {
            let stored = call.view.get(&row.key)?;
            Some(Line {
                text: format!("{} text={}", handle(&row.key), text_leaf(&row.text)),
                row: Some(row.key),
                version: Some(stored.version()),
                verbs: Vec::new(),
                pinned: false,
            })
        })
        .collect();
    let total = lines.len();
    if total == 0 {
        return Err(WhyOmitted::Nothing);
    }
    Ok(Drafted {
        key: MEMORIES.into(),
        heading: "MEMORIES".into(),
        part: Part::Query,
        total: total as u64,
        policy: SectionPolicy {
            pinned: false,
            rank: Some(CollapseRank::MemorySnippets),
        },
        lines,
        undrawn: Vec::new(),
        count_rows: vec![format!("count: {total}")],
        summary: Some(FoldSummary::total(total)),
        of: OfBlock::default(),
    })
}

fn omitted(record: &mut BlockSeen, why: WhyOmitted, cut: &mut Cut) {
    if matches!(why, WhyOmitted::Refused(_) | WhyOmitted::Unreadable) {
        left_out(cut, id_of(&record.planned));
    }
    record.state = BlockState::Omitted(why);
}

/// The section of a block of an author's own: its rows drawn as any other row is, or its lines. It has no rank, so the
/// board's own sections collapse before a line of it is cut.
fn authored(call: &Call<'_>, block: &PlannedBlock, read: Read, outside: bool) -> Result<Drafted, WhyOmitted> {
    let id = id_of(block);
    let line = |text: String| Line {
        text,
        row: None,
        version: None,
        verbs: Vec::new(),
        pinned: false,
    };
    let mut lines = Vec::new();
    for row in &read.rows {
        let Some(stored) = call.view.get(&row.key) else { continue };
        let owner = Name::new("board");
        let text = drawn(call, &owner, row).ok_or(WhyOmitted::Unreadable)?;
        let (row, version) = (Some(row.key.clone()), Some(stored.version()));
        lines.push(Line { row, version, ..line(text) });
    }
    // The words a program made of what it read are data, as a cell of a row is; an author's own are not.
    let words = read.text.iter().filter(|words| !words.trim().is_empty());
    lines.extend(words.map(|words| line(if outside { text_leaf(words) } else { words.clone() })));
    if lines.is_empty() {
        return Err(WhyOmitted::Nothing);
    }
    let policy = SectionPolicy { pinned: false, rank: None };
    // The one line of a folded block counts the rows it holds and does not give too.
    let given = read.rows.len() + read.text.len();
    let held = usize::try_from(read.total).unwrap_or(usize::MAX);
    let summary = Some(FoldSummary::total(lines.len() + held.saturating_sub(given)));
    let of = OfBlock { authored: true, behind: read.behind, ..OfBlock::default() };
    let (key, heading) = (id.to_lowercase(), id.to_uppercase());
    Ok(Drafted { key, heading, part: Part::State, total: read.total, policy, lines, undrawn: Vec::new(), count_rows: Vec::new(), summary, of })
}

/// The sections one block of the view draws, or why it draws none.
fn draft(call: &Call<'_>, block: &PlannedBlock, asked: &Asked<'_>, cut: &mut Cut) -> Result<Vec<Drafted>, WhyOmitted> {
    let own = |drafted: Option<Drafted>| {
        drafted
            .map(|drafted| vec![drafted])
            .ok_or(WhyOmitted::Nothing)
    };
    let query = match &block.source {
        BlockSource::Query(query) => query,
        BlockSource::Program(program) => {
            let read = sources::program(call, id_of(block), program)?;
            return authored(call, block, read, true).map(|drafted| vec![drafted]);
        }
        BlockSource::Text(words) => {
            let text: Vec<String> = words.lines().map(str::to_owned).collect();
            let read = Read { total: text.len() as u64, text, ..Read::default() };
            return authored(call, block, read, false).map(|drafted| vec![drafted]);
        }
    };
    let said = query.rows.map(|rows| usize::try_from(rows).unwrap_or(usize::MAX));
    if query.read == reads::PINS {
        own(pins_section(call, said))
    } else if query.read == reads::WORLDS {
        // As of any section: more where the reader's own layout gives it a share.
        let most = said.unwrap_or_else(|| asked.settings.rows_of("worlds"));
        let shown = asked.layout.row_allotment("worlds", asked.cap, most);
        own(worlds_section(call, shown))
    } else if query.read == reads::SECTION {
        filled(call, query, asked, cut)
    } else {
        let most = asked.settings.rows_of(&id_of(block).to_lowercase());
        let read = sources::query(call, query, most)?;
        authored(call, block, read, false).map(|drafted| vec![drafted])
    }
}

/// The `you:` line of a frame. It is the frame's LIVE line: what it says after the reader's name changes as forks come
/// and go, so it is what gives way where the part of the frame it stands in is full ([`drawn_to_fit`]).
struct YouLine {
    text: String,
    /// The bytes of its start that name the reader: the line is never cut into them.
    who: usize,
}

impl YouLine {
    /// Where the line may end: after the reader's name, and after each character that follows it.
    fn ends(&self) -> Vec<usize> {
        let after = self.text.char_indices().map(|(at, _)| at).chain([self.text.len()]);
        after.filter(|at| *at >= self.who).collect()
    }
}

/// Who the frame is for: the principal, and the forks it runs now as the dispatcher tells that reader. Where it is told
/// of none (no dispatcher, no power to ask it, no fork), the run the act is made in; outside a run and with no fork
/// there is no such line.
fn render_you_line(call: &Call<'_>) -> Option<YouLine> {
    let principal = call.cx.for_whom.id;
    // `ForksListArgs` and `ForksListed` of `agent-dispatch`, by their fields in order: this pack names no form of it.
    let unfiltered = (None::<()>, None::<()>, None::<u32>);
    let brief = (principal, false, unfiltered, true, None::<(Id, u64)>);
    let read = sources::asked(call, &outside::DISPATCH_FORKS_LIST, sources::encoded(&brief));
    let forks = read.ok().and_then(|read| {
        let listed = postcard::from_bytes::<(Vec<()>, u32, Option<String>)>(&read.output);
        listed.ok()?.2
    });
    let run = || call.core.agent_run().map(|run| run.id).or_else(|| call.child_run());
    let who = format!("you: {}", principal.short());
    let mut line = match forks {
        Some(forks) => format!("{who} · forks: {forks}"),
        None => format!("{who} (run={})", run()?.short()),
    };
    // It is one line whatever its filler says: a line more would stand in the frame as the board's own word.
    line.retain(|c| !c.is_control());
    line.truncate(line.floor_char_boundary(YOU_MAX_BYTES));
    Some(YouLine { who: who.len().min(line.len()), text: line })
}

/// One part of a frame, ready to draw once the pinned floor fits or cannot shrink further.
struct PlannedText {
    plan: frame::FramePlan,
    changes: Vec<String>,
    decision: frame::Decision,
}

impl PlannedText {
    fn new(
        header: &Header,
        you: Option<&str>,
        sections: &[Section],
        drafted: &[Drafted],
        shares_scaled: bool,
        request: BudgetRequest,
        rules: &RenderRules<'_>,
    ) -> Self {
        let parts: Vec<_> = drafted.iter().map(|draft| draft.part).collect();
        let input = FrameInput {
            header,
            sections,
            you,
            changes: &[],
        };
        let plan = frame::FramePlan::new(&input, Some(&parts), request, rules);
        // The line naming the cut is inside the cap. Only its length changes between rounds.
        let mut changes = Vec::new();
        let mut decision = plan.settle(&changes, rules);
        for _ in 0..CUT_LINE_ROUNDS {
            let said = cut_line(&decision, drafted, shares_scaled);
            if said == changes {
                break;
            }
            changes = said;
            decision = plan.settle(&changes, rules);
        }
        Self {
            plan,
            changes,
            decision,
        }
    }

    fn draw(self, sections: &[Section], rules: &RenderRules<'_>) -> SplitRender {
        SplitRender::split(
            self.plan
                .draw(sections, &self.changes, rules, &self.decision),
        )
    }
}

/// The prefix, where the view has one, and the rest. Each gets one render.
struct Texts {
    head: Option<SplitRender>,
    tail: SplitRender,
}

impl Texts {
    fn settled(&self) -> impl Iterator<Item = &Settled> {
        self.head
            .iter()
            .chain([&self.tail])
            .map(|text| &text.render.settled)
    }
    fn tokens(&self) -> usize {
        self.settled().map(|settled| settled.rendered_tokens).sum()
    }
}

/// Shortens the words of these pins, where the pins alone are over `cap`, until they are not.
fn pins_within(drafted: &mut [Drafted], sections: &mut [Section], cap: usize, rules: &RenderRules<'_>) {
    let pins = drafted.iter().flat_map(|draft| &draft.of.pins);
    let alone = pin_lines::tokens(pins, usize::MAX, rules);
    if alone > cap {
        shorten_pins(drafted, sections, alone - cap - 1, rules);
    }
}

/// The prefix of a frame, settled before anything after it is planned and with no `you:` line. It reads the cap and
/// its own sections, and nothing of what stands after it: so a fork that comes or goes, which changes the `you:` line,
/// changes no byte of the prefix, and a model's cache of it holds. It has first claim on the cap, less the room it
/// leaves the part after it ([`TAIL_RESERVE_TOKENS`]; half of a cap too small for both). Within that room its other
/// rows give way first, then the longest words of its OWN pins.
fn settled_head(
    header: &Header,
    drafted: &mut [Drafted],
    sections: &mut [Section],
    request: BudgetRequest,
    rules: &RenderRules<'_>,
) -> PlannedText {
    let planned = |drafted: &[Drafted], sections: &[Section], request| {
        PlannedText::new(header, None, sections, drafted, false, request, rules)
    };
    let cap = frame::resolve_budget(request).cap_tokens;
    let head_cap = cap.saturating_sub(TAIL_RESERVE_TOKENS.min(cap / 2));
    pins_within(drafted, sections, head_cap, rules);
    // A prefix that leaves that room under the whole cap stands as it is drawn under it.
    let whole = planned(drafted, sections, request);
    if whole.decision.rendered_tokens <= head_cap {
        return whole;
    }
    let kept_to = BudgetRequest {
        default_tokens: head_cap,
        caller_limit_tokens: None,
    };
    loop {
        let head = planned(drafted, sections, kept_to);
        let spent = head.decision.rendered_tokens;
        if spent <= head_cap {
            return head;
        }
        if !shorten_pins(drafted, sections, spent - head_cap, rules) {
            // What of the prefix never goes is more than that room: it stands under the whole cap, as short as it is.
            return planned(drafted, sections, request);
        }
    }
}

/// The words of the pins are of the pinned floor: every other section gives way first. If
/// the floor is still over the cap, shorten the longest words, never remove a pin's line.
///
/// A frame with a prefix is two texts under one cap. The prefix is settled first and then stands ([`settled_head`]).
/// The part after it takes what is left, and where that is too little it alone gives way, in this order: its rows
/// (the plan's collapse and cut); what the `you:` line says after the reader's name, from its end; the longest words
/// of the pins AFTER the prefix; the `you:` line. So the length of the live line never reaches a pin of the prefix.
fn drawn_to_fit(
    header: &Header,
    mut you: Option<YouLine>,
    drafted: &mut [Drafted],
    sections: &mut [Section],
    shares_scaled: bool,
    request: BudgetRequest,
    rules: &RenderRules<'_>,
) -> Texts {
    let cap = frame::resolve_budget(request).cap_tokens;
    let ahead = drafted.iter().take_while(|draft| draft.of.prefix).count();
    let (drafted_ahead, drafted) = drafted.split_at_mut(ahead);
    let (sections_ahead, sections) = sections.split_at_mut(ahead);
    let head = (ahead > 0).then(|| settled_head(header, drafted_ahead, sections_ahead, request, rules));
    let spent = head
        .as_ref()
        .map_or(0, |head| head.decision.rendered_tokens);
    let rest = if head.is_some() {
        BudgetRequest {
            default_tokens: cap.saturating_sub(spent),
            caller_limit_tokens: None,
        }
    } else {
        request
    };
    pins_within(drafted, sections, cap.saturating_sub(spent), rules);
    let planned = |you: Option<&str>, drafted: &[Drafted], sections: &[Section]| {
        PlannedText::new(header, you, sections, drafted, shares_scaled, rest, rules)
    };
    let over = |tail: &PlannedText| (spent + tail.decision.rendered_tokens).saturating_sub(cap);
    let mut tail = planned(you.as_ref().map(|you| you.text.as_str()), drafted, sections);
    if over(&tail) > 0 && let Some(line) = &mut you {
        // The longest of the line that fits, and never less than the reader's name.
        let ends = line.ends();
        let (mut fits, mut too_long) = (0, ends.len() - 1);
        let mut shortest = planned(Some(&line.text[..ends[0]]), drafted, sections);
        if over(&shortest) == 0 {
            while too_long - fits > 1 {
                let middle = fits + (too_long - fits) / 2;
                let tried = planned(Some(&line.text[..ends[middle]]), drafted, sections);
                if over(&tried) == 0 {
                    (fits, shortest) = (middle, tried);
                } else {
                    too_long = middle;
                }
            }
        }
        line.text.truncate(ends[fits]);
        tail = shortest;
    }
    loop {
        let more = over(&tail);
        if more == 0 {
            break;
        }
        if !shorten_pins(drafted, sections, more, rules) {
            // No pin after the prefix has a word left: the line goes, and what is left is as short as it can be.
            if you.take().is_none() {
                break;
            }
        }
        tail = planned(you.as_ref().map(|you| you.text.as_str()), drafted, sections);
    }
    Texts {
        head: head.map(|head| head.draw(sections_ahead, rules)),
        tail: tail.draw(sections, rules),
    }
}

/// A section as the frame shows it, and how many of its drafted lines that is.
fn shown_section(draft: &Drafted, settled: &SettledSection, laid: &Section, fenced: bool) -> (FrameSection, usize) {
    let by_text: BTreeMap<&str, &Line> = draft
        .lines
        .iter()
        .rev()
        .map(|line| (line.text.as_str(), line))
        .collect();
    let shown = |text: &String| if fenced { frame::escape_text(text) } else { text.clone() };
    let mut drawn = 0;
    let lines = settled.rows.iter().map(|text| match by_text.get(text.as_str()) {
        Some(line) => {
            drawn += 1;
            FrameLine {
                row: line.row.clone(),
                version: line.version,
                text: shown(text),
                verbs: line.verbs.clone(),
                pinned: line.pinned,
            }
        }
        None => FrameLine { row: None, version: None, text: shown(text), verbs: Vec::new(), pinned: false },
    }).collect();
    let view = match settled.view {
        _ if laid.is_folded() => SectionView::Folded,
        _ if !draft.undrawn.is_empty() => SectionView::Counts,
        SettledView::Full => SectionView::Full,
        SettledView::Counts => SectionView::Counts,
    };
    (FrameSection { key: draft.key.clone(), heading: laid.header_line(), part: draft.part, view, lines, total: draft.total }, drawn)
}

fn rows_of(draft: &Drafted) -> impl Iterator<Item = &RowKey> {
    let lines = draft.lines.iter().filter_map(|line| line.row.as_ref());
    lines.chain(&draft.undrawn).chain(&draft.of.behind)
}

/// Adds to what is recorded of a block one section it was shown as.
fn see(seen: &mut BlockSeen, draft: &Drafted, section: &FrameSection, drawn: usize, tokens: usize) {
    let count = |number: usize| u32::try_from(number).unwrap_or(u32::MAX);
    let sources: BTreeSet<&RowKey> = seen.sources.iter().chain(rows_of(draft)).collect();
    seen.sources = sources.into_iter().cloned().collect();
    seen.total += draft.total;
    seen.read += count(draft.lines.len() + draft.undrawn.len());
    seen.lines += count(section.lines.len());
    seen.whole_tokens += count(draft.of.whole_tokens);
    seen.tokens += count(tokens);
    let cut = draft.lines.len().saturating_sub(drawn) + draft.undrawn.len();
    seen.state = match (&seen.state, section.view) {
        (_, SectionView::Folded) => BlockState::Folded,
        (BlockState::Cut { lines }, _) => BlockState::Cut { lines: lines + count(cut) },
        (BlockState::Included | BlockState::Omitted(_), _) if cut > 0 => BlockState::Cut { lines: count(cut) },
        (BlockState::Omitted(_), _) => BlockState::Included,
        (state, _) => (*state).clone(),
    };
}

/// `board.frame.build` (it keeps the frame) and `board.frame.peek` (it keeps nothing).
pub(crate) fn build(call: &Call<'_>, asked: BuildCall, keeps: bool) -> Result<Answer, Refusal> {
    let (args, of_view) = (asked.plain, asked.view);
    let knows_views = of_view.is_some();
    let asked = of_view.unwrap_or_default();
    if args.message.as_ref().is_some_and(|message| message.len() > MESSAGE_MAX_BYTES) {
        return Err(unreadable("a message of more than 65,536 bytes"));
    }
    if asked.select == Select::Start {
        if keeps {
            return Err(unreadable("a build of the start view, which a peek alone answers,"));
        }
        return start::plan(call, &args, &asked);
    }
    let answered = |frame: Frame, mut more: FrameMore, batch: Batch| {
        if !knows_views {
            return done(&kept::plain(frame, &more), batch);
        }
        if !asked.explain {
            more.derivation = None;
        }
        done(&FrameAnswer { plain: frame, view: Some(more) }, batch)
    };
    let id = kept::id_of(call, args.run, args.step, args.part);
    // A repeat for the same step and part answers the frame that was kept and writes nothing: one row stands for
    // each part of a step. Past a fold nothing is built again: the step's record is its hash.
    if keeps && let Some((before, view)) = kept::find(call, args.run, id) {
        return if before.folded {
            Err(kept::beyond_fold())
        } else {
            answered(before.frame, view.unwrap_or_default(), Batch::new())
        };
    }
    let layout_row = layout_rows::for_frame(call);
    let now = layout_rows::in_force(layout_row.as_ref(), keeps, &args.turn, asked.opened);
    let mut view = view::of(call, &kinds::TURN_VIEW, now.views, &asked)?;
    let settings = Settings::read(call, &view);
    let rules = RenderRules {
        order: &settings.order,
        fenced_as_data: settings.fenced,
        count_tokens: &count_tokens,
    };
    let mut layout = now.rendered_under(&view);
    let part = match args.part {
        Part::State => definition::Part::State,
        Part::Query => definition::Part::Query,
    };
    let turn = asked.turn.unwrap_or(1);
    let mut seen: Vec<_> = std::mem::take(&mut view.plan.blocks).into_iter().map(|block| {
        let mut record = explain::unseen(&view, block, &Read::default());
        if !sources::holds(call, &record.planned.when, turn, part) {
            record.state = BlockState::Omitted(WhyOmitted::NotNow);
        }
        record
    }).collect();
    let size = |block: &BlockSeen| match (&block.state, &block.sized_by) {
        (BlockState::Included, SizedBy::Own { .. }) => block.planned.size.tokens,
        _ => None,
    };
    let beside = seen.iter().filter_map(size).fold(0_u64, u64::saturating_add);
    let request = BudgetRequest {
        default_tokens: view.keep_to(beside, args.budget_tokens),
        caller_limit_tokens: args.budget_tokens.map(|tokens| tokens as usize),
    };
    let cap = frame::resolve_budget(request).cap_tokens;
    view.room.caller = args.budget_tokens;
    view.room.cap = cap as u32;

    // The shares of the view stand where the reader's own layout names none; past the cap they are scaled.
    let mut shares = settings.shares.clone();
    shares.extend(layout.sections.iter().filter_map(|(key, section)| Some((key.clone(), u32::from(section.share_pct?)))));
    let (scaled, shares_scaled) = layout::scaled_shares(&shares);
    for (key, share) in scaled {
        layout.sections.entry(key).or_default().share_pct = Some(share);
    }

    let mut cut = Cut { shares_scaled, ..Cut::default() };
    let mut drafted: Vec<Drafted> = Vec::new();
    let with = Asked { args: &args, settings: &settings, layout: &layout, cap };
    for (number, record) in seen.iter_mut().enumerate() {
        if !matches!(record.state, BlockState::Included) {
            continue;
        }
        let block = &record.planned;
        match draft(call, block, &with, &mut cut) {
            Ok(sections) => {
                let size = size(record).map(|size| usize::try_from(size).unwrap_or(usize::MAX));
                for mut section in sections {
                    section.of.block = number;
                    section.of.size = size;
                    section.of.folded = block.folded;
                    section.of.prefix = block.placement == Placement::Prefix;
                    drafted.push(section);
                }
            }
            Err(why) => omitted(record, why, &mut cut),
        }
    }
    if let (Part::Query, Some(question)) = (args.part, args.message.as_deref())
        && !question.trim().is_empty()
    {
        let mut record = explain::unseen(&view, memories_block(), &Read::default());
        match memories_section(call, &with, question) {
            Ok(mut section) => {
                section.of.block = seen.len();
                drafted.push(section);
            }
            Err(why) => omitted(&mut record, why, &mut cut),
        }
        seen.push(record);
    }
    // A section a rule of the frame refuses (a row over the ceiling) is left out, and the frame says so.
    let mut sections = Vec::with_capacity(drafted.len());
    drafted.retain_mut(|draft| match draft.section(&rules, settings.attention_rows) {
        Some(section) => {
            sections.push(section);
            true
        }
        None => {
            left_out(&mut cut, &draft.key);
            seen[draft.of.block].state = BlockState::Omitted(WhyOmitted::Unreadable);
            false
        }
    });

    let mut laid = layout::apply_layout(&sections, &layout, cap, settings.attention_rows, &rules);
    let header = Header { epoch: 0, scope: call.cx.place.world.short() };
    let you = render_you_line(call);
    let texts = drawn_to_fit(
        &header, you, &mut drafted, &mut laid.sections, shares_scaled, request, &rules,
    );

    cut.collapsed = texts
        .settled()
        .flat_map(|settled| &settled.applied)
        .map(|rank| rank.as_str().to_owned())
        .collect();
    cut.floor_exceeds_cap = texts.settled().any(|settled| settled.floor_exceeds_cap);
    let settled = texts.settled().flat_map(|settled| &settled.sections);
    let mut frame_sections = Vec::new();
    for ((draft, settled), laid) in drafted.iter().zip(settled).zip(&laid.sections) {
        // Rows cut below a pinned floor, rows read whose line is over the row ceiling, and pins that were shortened.
        let rows = settled.rows_cut + draft.undrawn.len() + draft.shortened();
        if rows > 0 {
            cut.rows_cut.push(RowsCut { section: draft.key.clone(), rows: rows as u32 });
        }
        let (section, drawn) = shown_section(draft, settled, laid, settings.fenced);
        // Block sizes count the original rows, before fencing, with a newline per row.
        let rows = settled.rows.iter().map(|row| 1 + row.len()).sum::<usize>();
        let tokens = frame::tokens_for_bytes(section.heading.len() + rows);
        see(&mut seen[draft.of.block], draft, &section, drawn, tokens);
        frame_sections.push(section);
    }

    let rendered_tokens = texts.tokens() as u32;
    let Texts { head, tail: split } = texts;
    let renders = 1 + u32::from(head.is_some());
    let tail_bytes = split.render.text.as_bytes();
    let text_hash = match &head {
        Some(head) => Id::of(PURPOSE_TEXT, &[head.state.as_bytes(), tail_bytes]),
        None => Id::of(PURPOSE_TEXT, &[tail_bytes]),
    };
    let prefix_text = head.map(|head| head.state).unwrap_or_default();
    let mut built = Frame {
        frame: keeps.then_some(id),
        none: false,
        sections: frame_sections,
        text_hash,
        state_text: split.state,
        query_text: split.query,
        delta: None,
        budget_tokens: cap as u32,
        rendered_tokens,
        cut,
    };
    // What this build was served: every row a drafted section holds, shown in the end or folded, collapsed or cut.
    let mut served: BTreeSet<RowKey> = drafted.iter().flat_map(rows_of).cloned().collect();
    if served.is_empty() && !drafted.iter().any(|draft| draft.of.authored) {
        // Nothing to read: no frame, no row, and the step's record says `board.none`.
        let cut = Cut { sections_left_out: built.cut.sections_left_out, ..Cut::default() };
        let text_hash = Id::of(PURPOSE_TEXT, &[b""]);
        let render = RenderSeen { renders, text_hash, tokens: 0, cut: cut.clone() };
        let sources = std::mem::take(&mut view.made_from);
        let derivation = Some(explain::derivation(call, &args, view, seen, render));
        let none = Frame {
            frame: None,
            none: true,
            sections: Vec::new(),
            state_text: String::new(),
            query_text: None,
            text_hash,
            delta: None,
            rendered_tokens: 0,
            cut,
            ..built
        };
        return Ok(answered(
            none,
            FrameMore {
                sources,
                derivation,
                ..FrameMore::default()
            },
            Batch::new(),
        )?
        .ending_in(crate::words::NONE));
    }
    // A view of the reader's own, a template and what a reference names are its sources too: an erase of one takes the
    // frame.
    served.extend(std::mem::take(&mut view.made_from));
    let render = RenderSeen {
        renders,
        text_hash: built.text_hash,
        tokens: built.rendered_tokens,
        cut: built.cut.clone(),
    };
    let derivation = Some(explain::derivation(call, &args, view, seen, render));
    let more = FrameMore { prefix_text, start: None, sources: served.into_iter().collect(), derivation };
    let mut batch = Batch::new();
    if keeps {
        let applied = now.applies.then(|| layout_rows::applied(call, now, &laid.fold_counts, id)).transpose()?;
        let layout_before = applied.as_ref().and(layout_row);
        batch = kept::put(
            call,
            args.run,
            id,
            kept::KeptFrame {
                turn: args.turn.clone(),
                folded: false,
                served: more.sources.clone(),
                frame: &built,
                layout_before,
            },
            &more,
        )?;
        batch = applied.into_iter().fold(batch, Batch::and);
    }
    // A delta against the base the caller named: a kept frame of the same reader and run that is not folded.
    if let Some(base) = args.base {
        let known = kept::find(call, args.run, base)
            .filter(|(kept, _)| !kept.folded)
            .map(|(kept, _)| snapshot(&kept.frame));
        let against = known.as_ref().map_or(Base::NotABase, Base::Known);
        if let FrameKind::Delta(lines) = snapshot(&built).frame_against(against).kind {
            built.delta = Some(Delta { base, lines });
        }
    }
    answered(built, more, batch)
}
