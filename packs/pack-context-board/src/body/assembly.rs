//! The assembly of a frame for a step: the board's own sections (pins, worlds), ONE other pack's section through
//! the port `board.section`, the reader's layout, the render under the cap, and the kept row.

use super::{Call, done, kept, layout_rows, pins, unreadable};
use crate::delta::{Base, FrameKind, Snapshot};
use crate::forms::{BuildArgs, CellValue, Cut, Delta, Frame, FrameLine, FrameSection, Part, RowsCut, SectionAnswer, SectionLayoutState, SectionRequest, SectionView, TypedRow};
use crate::frame::{self, BudgetRequest, CollapseRank, FrameInput, Header, RenderRules, Section, SectionPolicy, Settled, SettledView};
use crate::layout::{self, FoldSummary, Layout};
use crate::{keys, port};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::store::{Batch, RowKey};
use core_pack_api::{Answer, PortAnswer, PortCall};
use std::collections::{BTreeMap, BTreeSet};

/// Ceilings in code on what a caller or a filler can hand in.
pub const MESSAGE_MAX_BYTES: usize = 64 * 1024;
pub const ANSWER_MAX_BYTES: usize = 1024 * 1024;
pub const ROWS_MAX: usize = 1000;
pub const CELLS_PER_ROW_MAX: usize = 16;
pub const VERBS_PER_ROW_MAX: usize = 8;
pub const COUNTS_MAX: usize = 8;
/// The most rows that need attention the board reads of one count, and the ceiling of `board.fold.attention_rows`.
pub const ATTENTION_ROWS_MAX: usize = 64;
/// The rows of a section that `board.rows.section` does not name.
pub const ROWS_DEFAULT: usize = 16;
/// The most bytes of one text cell in a row: the row ceiling less a kibibyte for the row's other tokens. A longer
/// text shows as a preview (the old task label's rule, `crates/oneiron/src/context_board/frame.rs`).
pub const TEXT_CELL_MAX_BYTES: usize = frame::MAX_ROW_BYTES - 1024;
/// The most times a frame is rendered again for the line that names its cut.
const CUT_LINE_ROUNDS: usize = 4;

const PURPOSE_TEXT: Purpose = Purpose::new("board.frame.text");
const PURPOSE_HANDLE: Purpose = Purpose::new("board.row.handle");

/// The count of a text's tokens. The old engine counted with an outside tokenizer; a count for every pack is the
/// core's to give (the request BOARD-N1). Until then: four bytes to a token, rounded up.
pub fn count_tokens(text: &str) -> usize {
    text.len().div_ceil(4)
}

/// The short handle a line shows for a row.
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
}

impl Drafted {
    fn section(&self, rules: &RenderRules<'_>) -> Option<Section> {
        let rows = |pinned: bool| self.lines.iter().filter(move |line| line.pinned == pinned);
        // A section with a row over the ceiling is not refused: it renders its count rows (the old frame, FIX 9757).
        let (detail, keys) = if self.undrawn.is_empty() { (rows(false).map(|line| line.text.clone()).collect(), rows(false).map(|line| line.row.clone()).collect()) } else { (self.count_rows.clone(), vec![None; self.count_rows.len()]) };
        let section = Section::new(self.heading.clone(), rows(true).map(|line| line.text.clone()).collect(), detail, self.count_rows.clone(), self.policy, rules).ok()?.with_row_keys(keys);
        Some(match &self.summary {
            Some(summary) => section.with_fold_summary(summary.clone()),
            None => section,
        })
    }
}

/// The settings of one build, read once from the act's values.
struct Settings {
    total: usize,
    shares: BTreeMap<String, u32>,
    rows: BTreeMap<String, usize>,
    order: Vec<CollapseRank>,
    fenced: bool,
    attention_rows: usize,
}

impl Settings {
    fn read(call: &Call<'_>) -> Settings {
        let value = |key: &Name| call.cx.settings.get(key);
        let ints = |key: &Name| -> BTreeMap<String, i64> { value(key).and_then(Value::as_map).map(|map| map.iter().filter_map(|(name, value)| Some((name.clone(), value.as_int()?))).collect()).unwrap_or_default() };
        let listed: Option<Vec<CollapseRank>> = value(&keys::COLLAPSE_ORDER).and_then(Value::as_list).map(|list| list.iter().filter_map(|name| CollapseRank::parse(name.as_text()?)).collect());
        Settings {
            total: value(&keys::BUDGET_TOTAL).and_then(Value::as_int).map_or(crate::declaration::BUDGET_TOTAL_TOKENS as usize, |total| total.clamp(0, i64::from(u32::MAX)) as usize),
            shares: ints(&keys::BUDGET_SECTION).into_iter().map(|(name, share)| (name, share.clamp(0, 100) as u32)).collect(),
            rows: ints(&keys::ROWS_SECTION).into_iter().map(|(name, rows)| (name, (rows.max(0) as usize).min(ROWS_MAX))).collect(),
            order: listed.unwrap_or_else(|| frame::COLLAPSE_ORDER.to_vec()),
            // An unreadable value reads as the strictest: fenced.
            fenced: value(&keys::OUTSIDE_TEXT_FENCED_AS_DATA).and_then(Value::as_bool).unwrap_or(true),
            attention_rows: value(&keys::FOLD_ATTENTION_ROWS).and_then(Value::as_int).map_or(crate::declaration::FOLD_ATTENTION_ROWS as usize, |rows| rows.clamp(0, ATTENTION_ROWS_MAX as i64) as usize),
        }
    }
    fn rows_of(&self, section: &str) -> usize {
        self.rows.get(section).copied().unwrap_or(ROWS_DEFAULT)
    }
}

/// The reader's pins: a pinned section, never collapsed and never cut.
fn pins_section(call: &Call<'_>) -> Option<Drafted> {
    let lines: Vec<Line> = pins::shown(call).into_iter().map(|(pin, row)| Line { text: format!("{} reason={}", handle(&pin.row), frame::quoted_leaf(&pin.reason)), version: Some(row.version()), row: Some(pin.row), verbs: Vec::new(), pinned: true }).collect();
    (!lines.is_empty()).then(|| Drafted { key: "pins".into(), heading: "PINS".into(), part: Part::State, total: lines.len() as u64, policy: SectionPolicy { pinned: true, rank: None }, lines, undrawn: Vec::new(), count_rows: Vec::new(), summary: None })
}

/// The worlds the reader's scope reaches, as the Gate made it for this act: a world the reader may not see is in
/// no sight, so it has no line, no label and no count here.
fn worlds_section(call: &Call<'_>, settings: &Settings) -> Option<Drafted> {
    let mut sights: BTreeMap<Id, usize> = BTreeMap::new();
    for sight in &call.cx.scope.sights {
        *sights.entry(sight.place.world).or_default() += 1;
    }
    let total = sights.len();
    let shown = settings.rows_of("worlds");
    let mut lines: Vec<Line> = sights.iter().take(shown).map(|(world, sights)| Line { text: format!("{} sights={sights}", world.short()), row: None, version: None, verbs: Vec::new(), pinned: false }).collect();
    if total > shown {
        lines.push(Line { text: format!("+{} more", total - shown), row: None, version: None, verbs: Vec::new(), pinned: false });
    }
    (total > 0).then(|| Drafted { key: "worlds".into(), heading: "WORLDS".into(), part: Part::State, total: total as u64, policy: SectionPolicy { pinned: false, rank: Some(CollapseRank::Worlds) }, lines, undrawn: Vec::new(), count_rows: vec![format!("count: {total}")], summary: Some(FoldSummary::total(total)) })
}

/// A cell's label, and a count's: a section key token.
fn is_token(label: &str) -> bool {
    layout::is_section_key(label)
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
        if !is_token(&cell.label) {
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
    if answer.counts.len() > COUNTS_MAX || answer.counts.iter().any(|count| !is_token(&count.label)) {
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
    let summary = answer.counts.iter().fold(FoldSummary::total(total), |summary, count| summary.count_rows(count.label.clone(), count.count as usize, count.rows.iter().take(ATTENTION_ROWS_MAX).filter(|row| call.view.get(row).is_some()).map(handle).collect()));
    let key = filler.as_str().to_owned();
    Ok(Some(Drafted { heading: key.to_uppercase(), key, part: request.part, total: answer.total, policy: SectionPolicy { pinned: false, rank: Some(CollapseRank::OtherPacks) }, lines, undrawn, count_rows: vec![format!("count: {total}")], summary: Some(summary) }))
}

/// The line that names what the cap cost a frame: the steps of the collapse that were taken, the rows cut below a
/// pinned floor by section, shares that were scaled, a floor that is over the cap. No line when nothing was cut.
fn cut_line(settled: &Settled, drafted: &[Drafted], shares_scaled: bool) -> Vec<String> {
    let mut said: Vec<String> = settled.applied.iter().map(|rank| format!("collapsed {}", rank.as_str())).collect();
    said.extend(drafted.iter().zip(&settled.sections).map(|(draft, section)| (draft, section.rows_cut + draft.undrawn.len())).filter(|(_, rows)| *rows > 0).map(|(draft, rows)| format!("{rows} rows of {} cut", draft.key)));
    said.extend(shares_scaled.then(|| "shares scaled to the cap".to_owned()));
    said.extend(settled.floor_exceeds_cap.then(|| "the pinned floor is over the cap".to_owned()));
    if said.is_empty() { Vec::new() } else { vec![format!("cut: {}", said.join(" · "))] }
}

/// What the layout asks of one section's filler.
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

/// `board.frame.build` (it keeps the frame) and `board.frame.peek` (it keeps nothing).
pub(crate) fn build(call: &Call<'_>, args: BuildArgs, keeps: bool) -> Result<Answer, Refusal> {
    if args.message.as_ref().is_some_and(|message| message.len() > MESSAGE_MAX_BYTES) {
        return Err(unreadable("a message of more than 65,536 bytes"));
    }
    let id = kept::id_of(call, args.run, args.step, args.part);
    // A repeat for the same step and part answers the frame that was kept and writes nothing: one row stands for
    // each part of a step. Past a fold nothing is built again: the step's record is its hash.
    if keeps && let Some((_, before)) = kept::find(call, args.run, id) {
        return if before.folded { Err(kept::beyond_fold()) } else { done(&before.frame, Batch::new()) };
    }
    let settings = Settings::read(call);
    let count = |text: &str| count_tokens(text);
    let rules = RenderRules { order: &settings.order, fenced_as_data: settings.fenced, count_tokens: &count };
    // The reader's own layout (with its waiting edits when this build applies them; a dispatch child has one from
    // its opening on), or the Owner's default for a reader who has set none; the Owner's override is laid over it
    // for the render and is never stored with it.
    let layout_row = layout_rows::row(call);
    let (stored_layout, applies) = match &layout_row {
        Some(row) => layout_rows::in_force(row, keeps, &args.turn),
        None => (layout_rows::of_setting(call.cx.settings.get(&keys::LAYOUT_DEFAULT)), false),
    };
    let rendered_under = layout_rows::rendered_under(stored_layout.clone(), &layout_rows::of_setting(call.cx.settings.get(&keys::LAYOUT_OVERRIDE)));
    // Both caps are at most what the answer's 32-bit counts hold.
    let request = BudgetRequest { default_tokens: settings.total, caller_limit_tokens: args.budget_tokens.map(|tokens| tokens as usize) };
    let cap = frame::resolve_budget(request).cap_tokens;

    // The shares of the Setting stand where the reader's own layout names none; past the cap they are scaled.
    let mut shares = settings.shares.clone();
    shares.extend(rendered_under.sections.iter().filter_map(|(key, section)| Some((key.clone(), u32::from(section.share_pct?)))));
    let (scaled, shares_scaled) = layout::scaled_shares(&shares);
    let mut layout = rendered_under;
    for (key, share) in scaled {
        layout.sections.entry(key).or_default().share_pct = Some(share);
    }

    let mut cut = Cut { shares_scaled, ..Cut::default() };
    let mut drafted: Vec<Drafted> = pins_section(call).into_iter().chain(worlds_section(call, &settings)).collect();
    if let Some(filler) = &args.filler {
        let key = filler.as_str();
        let parts: &[Part] = if args.part == Part::Query { &[Part::State, Part::Query] } else { &[Part::State] };
        for part in parts {
            let rows_max = layout.row_allotment(key, cap, settings.rows_of(key)).min(ROWS_MAX) as u32;
            let budget_tokens = layout.share_tokens(key, cap).unwrap_or(cap) as u32;
            let message = if *part == Part::Query { args.message.clone() } else { None };
            match filled_section(call, filler, &SectionRequest { part: *part, message, budget_tokens, rows_max, after: None, layout: layout_state(&layout, key) }) {
                Ok(section) => drafted.extend(section),
                Err(()) if !cut.sections_left_out.iter().any(|left| left == key) => cut.sections_left_out.push(key.to_owned()),
                Err(()) => {}
            }
        }
    }
    // NAMES[recall-ranking]: on the query part the MEMORIES section is the reply of `recall.ask`, each line with the
    // stamp the core holds. It is not built until the pack that ranks publishes the forms of that verb.
    // A section a rule of the frame refuses (a row over the ceiling) is left out, and the frame says so.
    let mut sections = Vec::new();
    drafted.retain(|draft| match draft.section(&rules) {
        Some(section) => {
            sections.push(section);
            true
        }
        None => {
            if !cut.sections_left_out.contains(&draft.key) {
                cut.sections_left_out.push(draft.key.clone());
            }
            false
        }
    });

    let laid = layout::apply_layout(&sections, &layout, cap, settings.attention_rows, &rules);
    let header = Header { epoch: 0, scope: call.cx.place.world.short() };
    let parts: Vec<Part> = drafted.iter().map(|draft| draft.part).collect();
    // The frame names what the cap cost in a line of its own under the legend, counted inside the cap: the render
    // runs again with the line it calls for, until the line says what the render did.
    let mut cut_lines: Vec<String> = Vec::new();
    let mut split = frame::render_split(&FrameInput { header: &header, sections: &laid.sections, you: None, changes: &cut_lines }, &parts, request, &rules);
    for _ in 0..CUT_LINE_ROUNDS {
        let said = cut_line(&split.render.settled, &drafted, shares_scaled);
        if said == cut_lines {
            break;
        }
        cut_lines = said;
        split = frame::render_split(&FrameInput { header: &header, sections: &laid.sections, you: None, changes: &cut_lines }, &parts, request, &rules);
    }

    let settled = &split.render.settled;
    cut.collapsed = settled.applied.iter().map(|rank| rank.as_str().to_owned()).collect();
    cut.floor_exceeds_cap = settled.floor_exceeds_cap;
    let mut frame_sections = Vec::new();
    for ((draft, settled), laid) in drafted.iter().zip(&settled.sections).zip(&laid.sections) {
        // Rows cut below a pinned floor, and rows read whose line is over the row ceiling.
        if settled.rows_cut + draft.undrawn.len() > 0 {
            cut.rows_cut.push(RowsCut { section: draft.key.clone(), rows: (settled.rows_cut + draft.undrawn.len()) as u32 });
        }
        let by_text: BTreeMap<&str, &Line> = draft.lines.iter().rev().map(|line| (line.text.as_str(), line)).collect();
        let shown = |text: &String| if settings.fenced { frame::escape_text(text) } else { text.clone() };
        let lines = settled.rows.iter().map(|text| match by_text.get(text.as_str()) {
            Some(line) => FrameLine { row: line.row.clone(), version: line.version, text: shown(text), verbs: line.verbs.clone(), pinned: line.pinned },
            None => FrameLine { row: None, version: None, text: shown(text), verbs: Vec::new(), pinned: false },
        });
        let view = match settled.view {
            _ if laid.is_folded() => SectionView::Folded,
            _ if !draft.undrawn.is_empty() => SectionView::Counts,
            SettledView::Full => SectionView::Full,
            SettledView::Counts => SectionView::Counts,
        };
        frame_sections.push(FrameSection { key: draft.key.clone(), heading: laid.header_line(), part: draft.part, view, lines: lines.collect(), total: draft.total });
    }

    let mut built = Frame {
        frame: keeps.then_some(id),
        none: false,
        sections: frame_sections,
        text_hash: Id::of(PURPOSE_TEXT, &[split.render.text.as_bytes()]),
        state_text: split.state,
        query_text: split.query,
        delta: None,
        budget_tokens: split.render.budget.cap_tokens as u32,
        rendered_tokens: settled.rendered_tokens as u32,
        cut,
    };
    // What this build was served: every row a drafted section holds, shown in the end or folded, collapsed or cut.
    let served: Vec<RowKey> = drafted.iter().flat_map(|draft| draft.lines.iter().filter_map(|line| line.row.clone()).chain(draft.undrawn.iter().cloned())).collect::<BTreeSet<_>>().into_iter().collect();
    if served.is_empty() {
        // Nothing to read: no frame, no row, and the step's record says `board.none`.
        let cut = Cut { sections_left_out: built.cut.sections_left_out, ..Cut::default() };
        let none = Frame { frame: None, none: true, sections: Vec::new(), state_text: String::new(), query_text: None, text_hash: Id::of(PURPOSE_TEXT, &[b""]), delta: None, rendered_tokens: 0, cut, ..built };
        return Ok(done(&none, Batch::new())?.ending_in(crate::words::NONE));
    }
    let mut batch = Batch::new();
    if keeps {
        let layout_before = if applies { layout_row.clone() } else { None };
        batch = kept::put(call, args.run, id, &kept::KeptFrame { turn: args.turn.clone(), folded: false, served, frame: built.clone(), layout_before })?;
        if applies {
            batch = batch.and(layout_rows::applied(call, stored_layout, &laid.fold_counts, id)?);
        }
    }
    // A delta against the base the caller named: a kept frame of the same reader and run that is not folded.
    if let Some(base) = args.base {
        let known = kept::find(call, args.run, base).filter(|(_, kept)| !kept.folded).map(|(_, kept)| snapshot(&kept.frame));
        let against = known.as_ref().map_or(Base::NotABase, Base::Known);
        if let FrameKind::Delta(lines) = snapshot(&built).frame_against(against).kind {
            built.delta = Some(Delta { base, lines });
        }
    }
    done(&built, batch)
}
