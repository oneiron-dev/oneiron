//! The one book of a line while its writer is switched, and the evidence a switch brings in (row
//! seat-one-book-across-the-switch).
//!
//! A line under a switch has a book. While that book is not open nothing new is held on the line
//! ([`crate::hold`] reads it in the same view), and its issuer hands it to nobody. Only a frozen
//! book takes an amount that is already out past today's cap ([`import_exposure`]): what is owed
//! is written, never left out so that the line may open. Each event of the old book or of a
//! provider leaves one row, keyed by its source and its own id alone, in the commit that changed
//! the count ([`land`]); the same id with other bytes is refused. The book counts the events of
//! its cut that are still owed, so a cut that landed in part opens nothing ([`open_book`]).
//!
//! These rows only ever CLOSE a line. Whether the old writer is fenced is not known here: a copy
//! that was restored brings its own rows back with it. The Gate compares a proof from outside the
//! vault at every decision (`core_gate::switch`).

use crate::hold::{HoldStage, already_out};
use crate::issuer::{ThisMachine, must_be_here};
use crate::rows::{HeldFor, LineRow, as_seen, load_line, read_hold_row, unreadable};
use crate::{LineId, words};
use core_base::fingerprint::Id;
use core_base::register::{Life, Name, Refusal, Row};
use core_rows::scope::{Moment, Place};
use core_rows::store::{Batch, Draft, Expected, KindDecl, OverLive, RowKey, Shape, View};
use serde::{Deserialize, Serialize};

pub const TABLE_BOOK: Name = Name::new("line.book");
pub const KIND_BOOK: Name = Name::new("line.book");
/// One row per event a switch brought in (keyed by [`EventId`]).
pub const TABLE_CUT: Name = Name::new("line.cut");
pub const KIND_CUT: Name = Name::new("line.cut");

core_base::typed_id!(
    /// The id of an event of the old book or of a provider: its source and the source's own id.
    pub EventId, "line.cut"
);

impl EventId {
    /// Made of the source's lasting name and its own id of the event, and of nothing else: the
    /// page, the cut, the day, the alias, the issuer and the try it came by change no id.
    pub fn at(source: &str, name: &str) -> EventId {
        EventId::of(&[source.as_bytes(), name.as_bytes()])
    }
}

/// Where the book of a line stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum BookStage {
    /// The line was never under a switch: nothing here stops it.
    NoBook,
    /// Nothing new is held; a cut may be brought in; what is out may be closed.
    Frozen,
    /// This line's issuer writes the one book.
    Open,
    /// The book was exported and compared: another writer has it, and this one starts nothing.
    HandedBack,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum BookMove {
    Freeze,
    Import,
    Open,
    HandBack,
}

/// The life of a line's book under a switch.
pub static BOOK_LIFE: Life<BookStage, BookMove> = Life {
    of: "Line, the switch of a book",
    rows: &[
        Row {
            from: BookStage::NoBook,
            by: BookMove::Freeze,
            to: BookStage::Frozen,
            keeps: &["LN-1", "LN-7"],
        },
        Row {
            from: BookStage::Open,
            by: BookMove::Freeze,
            to: BookStage::Frozen,
            keeps: &["LN-1", "LN-7"],
        },
        Row {
            from: BookStage::HandedBack,
            by: BookMove::Freeze,
            to: BookStage::Frozen,
            keeps: &["LN-1", "LN-7"],
        },
        Row {
            from: BookStage::Frozen,
            by: BookMove::Import,
            to: BookStage::Frozen,
            keeps: &["LN-1", "LN-2", "LN-3", "LN-5"],
        },
        Row {
            from: BookStage::Frozen,
            by: BookMove::Open,
            to: BookStage::Open,
            keeps: &["LN-1", "LN-2"],
        },
        Row {
            from: BookStage::Frozen,
            by: BookMove::HandBack,
            to: BookStage::HandedBack,
            keeps: &["LN-1", "LN-7"],
        },
    ],
};

/// The one move of a hold that the table of a line's own holds does not have: work that another
/// writer started is still out, and its whole amount is held here. It is LN-2's "held is never
/// counted as free", not a new spend that the cap could refuse.
pub static IMPORT_LIFE: Life<HoldStage, BookMove> = Life {
    of: "Line, the switch of a book (a hold it brings in)",
    rows: &[
        Row {
            from: HoldStage::NoHold,
            by: BookMove::Import,
            to: HoldStage::Held,
            keeps: &["LN-1", "LN-2", "LN-5"],
        },
        // The act took its hold again at the other writer (CHOICE C75), after the take that is here.
        Row {
            from: HoldStage::GivenBack,
            by: BookMove::Import,
            to: HoldStage::Held,
            keeps: &["LN-1", "LN-2", "LN-5", "LN-6"],
        },
    ],
};

/// The book of a line under a switch. A line that has none was never under one.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BookRow {
    pub line: LineId,
    pub stage: BookStage,
    /// The epoch it was last opened or handed back at; 0 before the first. It only goes up.
    pub epoch: u64,
    /// The generation of the line it was opened at: a hand-on of the issuer closes it.
    pub generation: u64,
    /// The old writer's last book, by digest, that is brought in or was opened from.
    pub cut: Option<Id>,
    /// The events of that cut that have not landed.
    pub owed: u64,
}

/// One event a switch brought in: what the old book or a provider says happened, kept once. It
/// holds no count of money (LN-8): the hold and the count are Line's, and the receipt links them.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CutRow {
    pub event: EventId,
    pub line: LineId,
    /// Who numbers the event, by its lasting name, and the id it gave it.
    pub source: String,
    pub name: String,
    /// The digest of what the source says of the event.
    pub digest: Id,
    /// The effect it was joined to.
    pub effect: Id,
    /// When it happened, in the source's own time: half-open, and with no end while it runs.
    pub from: Moment,
    pub until: Option<Moment>,
    /// When its lease ran out. Evidence alone: a lease that ran out gives nothing back (LN-5).
    pub expires: Option<Moment>,
    /// The cut it first came in by, and the receipt of the commit that counted it.
    pub cut: Id,
    pub receipt: Id,
}

/// The kinds of row of a switch. As Line's own they travel, and over a live vault the live rows
/// stand. That alone fences nobody (the head of this file).
pub fn cut_kinds() -> Vec<KindDecl> {
    let kind = |name, table| KindDecl {
        over_live: OverLive::Live,
        ..KindDecl::new(name, table, Shape::Table)
    };
    vec![kind(KIND_BOOK, TABLE_BOOK), kind(KIND_CUT, TABLE_CUT)]
}

pub fn book_key(line: &LineId) -> RowKey {
    RowKey::by_id(TABLE_BOOK, line.0)
}
pub fn cut_key(event: &EventId) -> RowKey {
    RowKey::by_id(TABLE_CUT, event.0)
}

/// The book of a line, if it was ever under a switch. A row that cannot be read is no "never".
pub fn read_book(view: &dyn View, line: &LineId) -> Result<Option<BookRow>, Refusal> {
    view.get(&book_key(line))
        .map(|row| row.read().ok_or_else(|| unreadable("the book of the line")))
        .transpose()
}

/// An event that was brought in.
pub fn read_event(view: &dyn View, event: &EventId) -> Result<Option<CutRow>, Refusal> {
    view.get(&cut_key(event))
        .map(|row| row.read().ok_or_else(|| unreadable("an event of a cut")))
        .transpose()
}

/// Every event that was brought in for a line.
pub fn events_of(view: &dyn View, line: &LineId) -> Result<Vec<CutRow>, Refusal> {
    let mut events = Vec::new();
    for (_, row) in view.scan(&TABLE_CUT, b"") {
        let event: CutRow = row.read().ok_or_else(|| unreadable("an event of a cut"))?;
        if event.line == *line {
            events.push(event);
        }
    }
    Ok(events)
}

fn pinned(view: &dyn View, line: &LineId) -> Batch {
    let key = book_key(line);
    let is = as_seen(view.get(&key).as_ref());
    Batch::new().expect(key, is)
}

fn draft(book: &BookRow, place: Place) -> Draft {
    Draft::of(book_key(&book.line), KIND_BOOK, place, book)
}

/// The line of a book on its issuer, and the book as this view shows it.
fn load(
    view: &dyn View,
    here: &ThisMachine,
    line: &LineId,
) -> Result<(LineRow, Option<BookRow>), Refusal> {
    let (_, row) = load_line(view, line)?;
    must_be_here(row.issuer, here)?;
    Ok((row, read_book(view, line)?))
}

fn frozen(book: Option<BookRow>) -> Result<BookRow, Refusal> {
    book.filter(|b| b.stage == BookStage::Frozen)
        .ok_or_else(|| {
            Refusal::new(
                words::BOOK_NOT_FROZEN,
                "the line's book is not frozen: nothing is brought in and nothing is opened",
            )
        })
}

/// Whether the line's book lets it hold anything new, and the pin on what was read, so that a
/// freeze between the look and the write refuses the hold.
pub(crate) fn may_hold(view: &dyn View, line: &LineRow) -> Result<Batch, Refusal> {
    let book = read_book(view, &line.line)?;
    let stands = |b: &BookRow| b.stage == BookStage::Open && b.generation == line.generation;
    if book.as_ref().is_some_and(|b| !stands(b)) {
        return Err(Refusal::new(
            words::BOOK_NOT_OPEN,
            "the line's one book is being switched: nothing new is held until it is opened here",
        ));
    }
    Ok(pinned(view, &line.line))
}

/// Whether the issuer may hand the line on: never from under an open book. It is frozen first,
/// and the next issuer opens it for itself.
pub(crate) fn may_hand_on(view: &dyn View, line: &LineId) -> Result<Batch, Refusal> {
    if read_book(view, line)?.is_some_and(|b| b.stage == BookStage::Open) {
        return Err(Refusal::new(
            words::BOOK_OPEN,
            "the line's book is open: freeze it before its issuer is moved",
        ));
    }
    Ok(pinned(view, line))
}

/// Freezes the book of a line, also of one that had none. A frozen book stays as it is.
pub fn freeze_book(view: &dyn View, here: &ThisMachine, line: &LineId) -> Result<Batch, Refusal> {
    let (row, book) = load(view, here, line)?;
    let from = book.as_ref().map_or(BookStage::NoBook, |b| b.stage);
    if from == BookStage::Frozen {
        return Ok(Batch::new());
    }
    let stage = BOOK_LIFE.go(from, BookMove::Freeze, BookStage::Frozen)?;
    let book = book.unwrap_or(BookRow {
        line: *line,
        stage,
        epoch: 0,
        generation: row.generation,
        cut: None,
        owed: 0,
    });
    Ok(pinned(view, line).put(draft(&BookRow { stage, ..book }, row.place)))
}

/// Says which cut a frozen book takes in, and how many of its events have not landed.
pub fn begin_cut(
    view: &dyn View,
    here: &ThisMachine,
    line: &LineId,
    cut: Id,
    owed: u64,
) -> Result<Batch, Refusal> {
    let (row, book) = load(view, here, line)?;
    let book = frozen(book)?;
    if book.cut == Some(cut) && book.owed == owed {
        return Ok(Batch::new());
    }
    let stage = BOOK_LIFE.go(book.stage, BookMove::Import, BookStage::Frozen)?;
    let cut = Some(cut);
    Ok(pinned(view, line).put(draft(
        &BookRow {
            stage,
            cut,
            owed,
            ..book
        },
        row.place,
    )))
}

/// Keeps the events of one entry of the cut, for the commit that also changes its count: the
/// evidence, and that many events fewer owed. An event that is here already writes nothing; the
/// same id with other bytes, or for another line, is refused.
pub fn land(view: &dyn View, here: &ThisMachine, events: &[CutRow]) -> Result<Batch, Refusal> {
    let mut batch = Batch::new();
    let Some(first) = events.first() else {
        return Ok(batch);
    };
    let (row, book) = load(view, here, &first.line)?;
    let mut fresh = Vec::new();
    for event in events {
        match read_event(view, &event.event)? {
            None => fresh.push(event),
            Some(prior) if (prior.digest, prior.line) == (event.digest, event.line) => {}
            Some(_) => {
                return Err(Refusal::new(
                    words::EVENT_CHANGED,
                    "an event of this id was brought in before with other bytes or for another line",
                ));
            }
        }
    }
    if fresh.is_empty() {
        return Ok(batch);
    }
    let mut book = frozen(book)?;
    BOOK_LIFE.go(book.stage, BookMove::Import, BookStage::Frozen)?;
    let one = |e: &&CutRow| e.line == first.line && book.cut == Some(e.cut);
    let owed = book.owed.checked_sub(fresh.len() as u64);
    let (true, Some(owed)) = (fresh.iter().all(one), owed) else {
        return Err(Refusal::new(
            words::CUT_OWED,
            "the event is not one the book's cut still owes",
        ));
    };
    book.owed = owed;
    batch = batch.and(pinned(view, &first.line).put(draft(&book, row.place)));
    for event in fresh {
        let key = cut_key(&event.event);
        batch = batch
            .expect(key.clone(), Expected::Absent)
            .put(Draft::of(key, KIND_CUT, row.place, event));
    }
    Ok(batch)
}

/// Holds an amount another writer has out, whatever today's cap says: a frozen book alone takes
/// it. It is a hold like any other from here on: settled, given back or written off once.
pub fn import_exposure(
    view: &dyn View,
    here: &ThisMachine,
    line: &LineId,
    amount: u64,
    act: Id,
) -> Result<Batch, Refusal> {
    import_hold(view, here, line, amount, (act, 0))
}

/// [`import_exposure`] for the hold that the act itself has at the other writer, at the take it has
/// it there: the act has that one hold here too (LN-6). An earlier take makes room for it once it
/// was given back; any other hold of the act refuses it.
pub fn import_hold(
    view: &dyn View,
    here: &ThisMachine,
    line: &LineId,
    amount: u64,
    (act, take): (Id, u32),
) -> Result<Batch, Refusal> {
    let (_, book) = load(view, here, line)?;
    frozen(book)?;
    if amount == 0 {
        return Err(Refusal::new(
            words::ZERO_AMOUNT,
            "work that is out with no amount is not known to cost nothing",
        ));
    }
    let from = read_hold_row(view, &HeldFor::Act(act).hold_id())
        .filter(|row| row.stage == HoldStage::GivenBack)
        .map_or(HoldStage::NoHold, |row| row.stage);
    let to = IMPORT_LIFE.go(from, BookMove::Import, HoldStage::Held)?;
    Ok(already_out(view, here, line, amount, (act, take), to)?.and(pinned(view, line)))
}

/// Opens a frozen book for the line's issuer, at an epoch this copy never opened before, once
/// every event of the cut landed.
pub fn open_book(
    view: &dyn View,
    here: &ThisMachine,
    line: &LineId,
    cut: Id,
    epoch: u64,
) -> Result<Batch, Refusal> {
    let (row, book) = load(view, here, line)?;
    let book = frozen(book)?;
    if book.cut != Some(cut) || book.owed != 0 {
        return Err(Refusal::new(
            words::CUT_OWED,
            format!(
                "{} events of the cut have not landed: a part opens nothing",
                book.owed
            ),
        ));
    }
    turn(
        view,
        &row,
        book,
        (BookMove::Open, BookStage::Open),
        cut,
        epoch,
    )
}

/// Leaves a frozen book to another writer, once it was exported and compared.
pub fn hand_back_book(
    view: &dyn View,
    here: &ThisMachine,
    line: &LineId,
    cut: Id,
    epoch: u64,
) -> Result<Batch, Refusal> {
    let (row, book) = load(view, here, line)?;
    let by = (BookMove::HandBack, BookStage::HandedBack);
    turn(view, &row, frozen(book)?, by, cut, epoch)
}

fn turn(
    view: &dyn View,
    line: &LineRow,
    book: BookRow,
    (by, to): (BookMove, BookStage),
    cut: Id,
    epoch: u64,
) -> Result<Batch, Refusal> {
    if epoch <= book.epoch {
        return Err(Refusal::new(
            words::EPOCH_SPENT,
            "the book stood at this epoch or a later one before: each turn has its own",
        ));
    }
    let next = BookRow {
        line: line.line,
        stage: BOOK_LIFE.go(book.stage, by, to)?,
        epoch,
        generation: line.generation,
        cut: Some(cut),
        owed: 0,
    };
    Ok(pinned(view, &line.line).put(draft(&next, line.place)))
}
