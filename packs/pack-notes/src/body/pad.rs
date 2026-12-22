//! The scratchpad: one pad for each run, a note of the kind `scratchpad` that only its writer writes. Whoever reads
//! its place reads it, as every note that is not locked.
//! The mark stands in the line's head; the board shows the newest and the pinned lines whole and older ones as
//! titles (NOTE-I2).
// PORTED FROM crates/oneiron/src/context_board/scratchpad.rs (one pad for each run, FIX 9748; the lines' rules are `pad_lines`).

use super::note::{Note, PAD_KIND, ROW_KINDS, field, hex_of_id, id_of_hex, note_key, row_kind};
use super::{Act, by_rule, no_such_note, read, wrote};
use crate::forms::{Mark, PadLineArgs, PadMarkArgs, PadOpenArgs, PadRecallArgs, PadRecalled, PadState};
use crate::note_kinds::{Level, NoteOverrides};
use crate::pad_lines::{PadBoardCounts, PadLine, PadMark, PadRefusal, format_pad_line, pad_board_layout, pad_lines, pad_recall, parse_pad_line};
use crate::{keys, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::memory::{EntityId, Filter, Source, TABLE_ENTITY, WriterClass, entity_id};
use core_pack_api::rows::scope::{Moment, Place, Window};
use core_pack_api::rows::store::{Batch, RowKey};
use core_pack_api::Answer;
use serde::{Deserialize, Serialize};

fn pad_mark(mark: Option<Mark>) -> Option<PadMark> {
    mark.map(|mark| match mark {
        Mark::Keep => PadMark::Keep,
        Mark::Scratch => PadMark::Scratch,
    })
}

fn refusal(why: PadRefusal) -> Refusal {
    by_rule(match why {
        PadRefusal::LineEmpty => "a pad's line holds some text",
        PadRefusal::QueryUnusable => "a recall names at least one word, in at most 4096 bytes",
    })
}

/// The origin of the pad of one run of one writer at one place (the same run at another place is another pad).
fn pad_origin(writer: Id, place: &Place, run: Id) -> Vec<u8> {
    [b"pad/".as_slice(), &writer.to_stored(), &super::writes::place_bytes(place), &run.to_stored()].concat()
}

fn line_count(text: &str) -> u32 {
    u32::try_from(pad_lines(text).count()).unwrap_or(u32::MAX)
}

impl Act<'_> {
    /// The caller's own pad, open for a line: a pad of another, a note that is no pad and a sealed pad are refused.
    fn own_pad(&self, pad: Id) -> Result<(Note, Id, String), Refusal> {
        let note = self.note(pad)?;
        let run = note.body.fields.get(field::RUN).and_then(|hex| id_of_hex(hex));
        let (true, Some(run)) = (note.is_pad() && note.row.stamp.who == self.cx.actor.id, run) else { return Err(no_such_note()) };
        if self.sealed(note.id) {
            return Err(Refusal::new(words::SEALED, "the pad is sealed: its run ended"));
        }
        let text = self.memory().read_document(self.view, EntityId(note.id)).unwrap_or_default();
        Ok((note, run, text))
    }

    /// The pad with its whole text after a change, by Memory's move on the same entity.
    fn put_pad(&self, note: &Note, run: Id, text: String) -> Result<Answer, Refusal> {
        let lines = line_count(&text);
        let source = if self.writer().class == WriterClass::Human { Source::UserStated } else { Source::Generated };
        let (pad, batch) = self.put_note(&note.row.kind, pad_origin(self.cx.actor.id, &note.row.place, run), PAD_KIND, note.body.label.clone(), text, &note.tags(), &note.about(), &note.overrides(), Some(run), source, Vec::new())?;
        wrote(&PadState { pad, lines }, batch)
    }
}

/// `notes.pad.open`: the caller's own pad of one run, at the call's place. Opening it again answers the same pad.
// CHOICE[NOTE-5] the run is the caller's word, from the input: the act's context carries no run or wake, so nothing
// ties a pad to the caller's OWN wake (need NOTE-N11). Until then a pad is written by its writer alone: the run only
// names which of the writer's own pads, and lets nobody write in another's.
pub fn open(act: &Act, args: PadOpenArgs) -> Result<Answer, Refusal> {
    let origin = pad_origin(act.cx.actor.id, &act.cx.place, args.run);
    // The origin names the pad under either kind of row (the pad's level in force may have moved since it was opened).
    for stored_as in &ROW_KINDS {
        let EntityId(pad) = entity_id(stored_as, &origin);
        if act.memory().read_row(act.view, &note_key(pad)).is_some() {
            let text = act.memory().read_document(act.view, EntityId(pad)).unwrap_or_default();
            return wrote(&PadState { pad, lines: line_count(&text) }, Batch::new());
        }
        act.not_archived(pad)?;
    }
    let source = if act.writer().class == WriterClass::Human { Source::UserStated } else { Source::Generated };
    let title = format!("Scratchpad {}", &hex_of_id(&args.run)[2..10]);
    let pad_kind = act.kind_in_force(PAD_KIND, &act.cx.place);
    let writer_only = pad_kind.is_none_or(|pad| pad.level == Level::WriterOnly);
    let (pad, batch) = act.put_note(&row_kind(writer_only), origin, PAD_KIND, title, String::new(), &[], &[], &NoteOverrides::default(), Some(args.run), source, Vec::new())?;
    wrote(&PadState { pad, lines: 0 }, batch)
}

/// `notes.pad.line`: one more line, its mark in its head.
// COST: each line reads the pad's whole text and writes the whole document again (Memory's `put_entity`): a pad of
// n lines costs O(n^2) bytes over its run. One `documents.edit` at the end anchor replaces it when that pack joins.
pub fn line(act: &Act, args: PadLineArgs) -> Result<Answer, Refusal> {
    let (note, run, mut text) = act.own_pad(args.pad)?;
    let line = format_pad_line(&args.text, pad_mark(args.mark), args.pin).map_err(refusal)?;
    if !text.is_empty() && !text.ends_with('\n') {
        text.push('\n');
    }
    text.push_str(&line);
    act.put_pad(&note, run, text)
}

/// A pad's text with the mark and the pin of its line `line` (0 is the oldest non-blank line) set anew: every
/// other line and the line's own text stay. `None`: the pad has no such line.
pub(crate) fn with_line_marked(text: &str, line: u32, mark: Option<PadMark>, pin: bool) -> Result<Option<String>, PadRefusal> {
    let mut marked = String::with_capacity(text.len() + 8);
    let mut seen = 0u32;
    let mut found = false;
    for stored in text.lines().filter(|stored| !stored.trim().is_empty()) {
        if seen == line {
            marked.push_str(&format_pad_line(parse_pad_line(stored).text, mark, pin)?);
            found = true;
        } else {
            marked.push_str(stored);
            marked.push('\n');
        }
        seen += 1;
    }
    Ok(found.then_some(marked))
}

/// `notes.pad.mark`: the mark and the pin of one line as they stand after the call; its text stays.
pub fn mark(act: &Act, args: PadMarkArgs) -> Result<Answer, Refusal> {
    let (note, run, text) = act.own_pad(args.pad)?;
    let marked = with_line_marked(&text, args.line, pad_mark(args.mark), args.pin).map_err(refusal)?.ok_or_else(|| by_rule("the pad has no such line"))?;
    act.put_pad(&note, run, marked)
}

/// `notes.pad.recall`: the lines of a pad the caller is given that hold every word of the query, the newest first.
pub fn recall(act: &Act, args: PadRecallArgs) -> Result<Answer, Refusal> {
    let note = act.note(args.pad)?;
    if !note.is_pad() {
        return Err(no_such_note());
    }
    let text = act.memory().read_document(act.view, EntityId(note.id)).unwrap_or_default();
    let found = pad_recall(&text, &args.query, act.setting_count(&keys::PAD_RECALL_LINES)).map_err(refusal)?;
    let lines: Vec<(u32, String)> = found.lines.iter().map(|line| (line.index as u32, line.text.clone())).collect();
    read(&PadRecalled { more: (found.matched - lines.len()) as u32, lines })
}

// ---------------------------------------------------------------------------------------------------------------
// The filler of `board.section`: the forms of the port, spelt again from the names of the pack `board`.
// ---------------------------------------------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Part {
    State,
    Query,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SectionRequest {
    pub part: Part,
    pub message: Option<String>,
    pub budget_tokens: u32,
    pub rows_max: u32,
    pub after: Option<RowKey>,
    pub layout: SectionLayoutState,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SectionLayoutState {
    pub folded: bool,
    pub keep: Vec<RowKey>,
    pub who: Option<WhoFilter>,
    pub status: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum WhoFilter {
    Mine,
    Actor(Id),
    Class(ActorClass),
    Group(Id),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ActorClass {
    Human,
    Agent,
    System,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SectionAnswer {
    pub rows: Vec<TypedRow>,
    pub total: u64,
    pub counts: Vec<Count>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Count {
    pub label: String,
    pub count: u64,
    pub rows: Vec<RowKey>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TypedRow {
    pub key: RowKey,
    pub cells: Vec<Cell>,
    pub verbs: Vec<Name>,
    pub pinned: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Cell {
    pub label: String,
    pub value: CellValue,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum CellValue {
    Text(String),
    Int(i64),
    Flag(bool),
    At(Moment),
    Row(RowKey),
    Person(Id),
    Word(Name),
}

fn mark_word(mark: Option<PadMark>) -> &'static str {
    match mark {
        Some(PadMark::Keep) => "keep",
        Some(PadMark::Scratch) => "scratch",
        None => "-",
    }
}

fn line_row(key: &RowKey, label: &str, mark: Option<PadMark>, text: &str, pinned: bool) -> TypedRow {
    let cells = vec![Cell { label: "mark".into(), value: CellValue::Text(mark_word(mark).into()) }, Cell { label: label.into(), value: CellValue::Text(text.to_owned()) }];
    TypedRow { key: key.clone(), cells, verbs: Vec::new(), pinned }
}

/// The entry that fills `board.section.fill`: the reader's newest open pad at the call's place, on the state part:
/// every pinned line whole (the section's floor, FIX 8146), then the older lines as titles and the newest whole,
/// oldest first. Each row is the pad's own row; a line's text is a cell. The counts name what is not shown.
pub fn board_section(act: &Act, request: SectionRequest) -> Result<Answer, Refusal> {
    if request.part != Part::State {
        return read(&SectionAnswer::default());
    }
    let reader = act.answer_is_for();
    let filter = Filter { kinds: ROW_KINDS.to_vec(), inside: Some(act.cx.place), written: Window::ALWAYS };
    let pad = act.memory().read_rows(act.view, &TABLE_ENTITY, &filter, 0).into_iter()
        .filter_map(|seen| act.note_from(&seen.key, seen.row))
        .filter(|note| note.is_pad() && note.row.stamp.who == reader && !act.sealed(note.id))
        .max_by(|a, b| a.row.stamp.when.cmp(&b.row.stamp.when).then_with(|| a.id.cmp(&b.id)));
    let Some(pad) = pad else { return read(&SectionAnswer::default()) };
    let text = act.memory().read_document(act.view, EntityId(pad.id)).unwrap_or_default();
    let counts = PadBoardCounts { newest_whole: act.setting_count(&keys::PAD_NEWEST_WHOLE), folded_shown: act.setting_count(&keys::PAD_FOLDED_SHOWN), fold_words: act.setting_count(&keys::PAD_FOLD_WORDS) };
    let layout = pad_board_layout(&text, counts);
    let key = note_key(pad.id);
    let whole = |line: &PadLine, pinned: bool| line_row(&key, "line", line.mark, line.text, pinned);
    let mut rows: Vec<TypedRow> = layout.pinned.iter().map(|line| whole(line, true)).collect();
    if !request.layout.folded {
        rows.extend(layout.folded.iter().map(|line| line_row(&key, "title", line.mark, &line.title, false)));
        rows.extend(layout.whole.iter().map(|line| whole(line, false)));
    }
    rows.truncate(request.rows_max as usize);
    let counts = vec![Count { label: "lines".into(), count: layout.line_count as u64, rows: Vec::new() }, Count { label: "older".into(), count: layout.older_hidden as u64, rows: Vec::new() }];
    read(&SectionAnswer { rows, total: layout.line_count as u64, counts })
}
