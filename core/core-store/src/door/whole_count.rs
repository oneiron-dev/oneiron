//! The whole count of a moment ([`Snapshot::whole_count`], row
//! the-store-tells-each-tables-whole-count-and-digest-when-asked): how many rows each table has and one digest over
//! them, found by one walk over the store at one commit.
//!
//! The count proves that no row was lost over a switch of the program, the digest that none changed. So neither comes
//! from a sum kept beside the rows, and what the walk could not read is told as that, never as a smaller number.

use super::Snapshot;
use crate::Row;
use crate::pages::PART_ROWS;
use crate::pages::file::{Slot, Unread};
use crate::word_rows::is_word_table;
use core_base::fingerprint::FileHasher;
use core_base::register::{Name, Refusal};
use core_rows::readers::Readers;
use core_rows::words::{TABLE_DOCUMENT, TABLE_LIST, TABLE_POSTING};
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::ops::Bound;

/// The walk asks whether it goes on before it begins and each time it went through this many rows.
const LOOK: u64 = 1_024;

/// Every table's rows at one commit ([`Snapshot::whole_count`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WholeCount {
    /// The commit that everything here was counted at.
    pub commit: u64,
    /// Each table that has rows, and each the walk could not count, with why.
    pub tables: BTreeMap<Name, Result<TableCount, Refusal>>,
    /// The same of the tables of the word index: how many rows and no more. Each machine makes these rows again from
    /// its lists and may keep them in another form, so two machines of one vault are not compared by them.
    pub made_again: BTreeMap<Name, Result<u64, Refusal>>,
    /// Where the walk could not read, when it could not: a table that is named nowhere above has no rows, unless it
    /// falls within one of these.
    pub unread: Vec<UnreadTables>,
}

impl WholeCount {
    /// True when every table was counted: one that is not named has no rows.
    pub fn is_whole(&self) -> bool {
        self.unread.is_empty()
    }
}

/// One table's rows at one commit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TableCount {
    pub rows: u64,
    /// How many of them are of a kind that stays on one machine ([`crate::KindDecl::travels`]): the other machines of
    /// the vault have others in their place.
    pub stay: u64,
    /// Plain BLAKE3 over the rows in key order. For each row: its key, its kind's name and its body, each as its
    /// length (eight bytes, the lowest first) and its bytes; then a zero byte, or, for a row with readers, a one and
    /// their canonical bytes ([`Readers::to_bytes`]) with their length before them. Nothing of its place, its stamp
    /// or its commit, and nothing of the file or the page it lies in.
    pub digest: [u8; 32],
}

/// A stretch of tables by name, both ends in it, of which some rows could not be read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UnreadTables {
    /// `None`: from the first table there may be.
    pub from: Option<Name>,
    /// `None`: to the last table there may be.
    pub to: Option<Name>,
    pub why: Refusal,
}

impl UnreadTables {
    /// The tables that may have rows in a stretch of a file of pages.
    fn between(from: &Slot, to: &Slot, why: &Unread) -> UnreadTables {
        // The rows are the first part of a file: a slot of a later part lies behind every table.
        let table = |slot: &Slot| (slot.part == PART_ROWS).then(|| slot.table.clone());
        UnreadTables {
            from: table(from),
            to: table(to),
            why: why.to_a_reader(),
        }
    }

    fn all(why: &Unread) -> UnreadTables {
        UnreadTables {
            from: None,
            to: None,
            why: why.to_a_reader(),
        }
    }

    /// Takes back what was counted of each table within: its number may lack rows.
    fn take_back(&self, told: &mut BTreeMap<Name, Result<TableCount, Refusal>>) {
        for end in self.from.iter().chain(&self.to) {
            told.insert(end.clone(), Err(self.why.clone()));
        }
        let from = self.from.as_ref().map_or(Bound::Unbounded, Bound::Included);
        let to = self.to.as_ref().map_or(Bound::Unbounded, Bound::Included);
        for (_, table) in told.range_mut::<Name, _>((from, to)) {
            *table = Err(self.why.clone());
        }
    }
}

/// A table while the walk goes through its rows.
#[derive(Default)]
struct Walked {
    rows: u64,
    stay: u64,
    hash: FileHasher,
}

impl Walked {
    fn take(&mut self, key: &[u8], row: &Row, stays: bool) {
        self.rows += 1;
        self.stay += u64::from(stays);
        self.field(key);
        self.field(row.kind.as_str().as_bytes());
        self.field(&row.body);
        self.hash.update(&[u8::from(row.readers.is_some())]);
        if let Some(readers) = &row.readers {
            self.field(&Readers::to_bytes(readers));
        }
    }

    fn field(&mut self, bytes: &[u8]) {
        let len = (bytes.len() as u64).to_le_bytes();
        self.hash.update(&len).update(bytes);
    }

    fn count(self) -> TableCount {
        TableCount {
            rows: self.rows,
            stay: self.stay,
            digest: self.hash.finish(),
        }
    }
}

impl Snapshot {
    /// Counts and digests the rows of every table at this snapshot's commit, those that no verb reads whole and those
    /// of a kind this build does not know too, whatever the mode. One walk reads each row as a read gives it, the
    /// newest rows in memory and the files of pages as one; what is committed meanwhile is not in it.
    ///
    /// Before a number is told the walk asks what [`Snapshot::fault`] asks. A moment an erase let go tells none
    /// ([`crate::words::MOMENT_GONE`]). A page that cannot be read ([`crate::words::DAMAGED`]) takes back every table
    /// that may have a row in it, and the others are counted. Such a page is told here alone: noted as unread in the
    /// store ([`super::Store::unread_since`]), it would have the Gate refuse an act that did not read it.
    ///
    /// Nothing is written, and the pages go by the cache: none held for other readers leaves it, and those the walk
    /// holds keep to the same number. `None`: `go_on`, asked first and then now and again, said no, and nothing is told.
    pub fn whole_count(&self, go_on: &dyn Fn() -> bool) -> Option<WholeCount> {
        self.note_whole();
        if !go_on() {
            return None;
        }
        let unread: RefCell<Vec<UnreadTables>> = RefCell::default();
        let note = |tables: UnreadTables| {
            let mut unread = unread.borrow_mut();
            // A table of many pages that do not open is one stretch, told with the first of them.
            let known = |one: &UnreadTables| one.from == tables.from && one.to == tables.to;
            if !unread.iter().any(known) {
                unread.push(tables);
            }
        };
        let passed = |from: &Slot, to: &Slot, why: Unread| {
            note(UnreadTables::between(from, to, &why));
        };
        let mut walked: BTreeMap<Name, Walked> = BTreeMap::new();
        let mut rows = 0u64;
        for next in self.rows.kept_past(&passed) {
            rows += 1;
            if rows.is_multiple_of(LOOK) && !go_on() {
                return None;
            }
            match next {
                _ if self.let_go() => break,
                Ok((key, kept)) => {
                    let kind = self.kind(&kept.row.kind);
                    let stays = kind.is_some_and(|kind| !kind.travels());
                    let table = walked.entry(key.table).or_default();
                    table.take(&key.key, &kept.row, stays);
                }
                Err(why) => {
                    note(UnreadTables::all(&why));
                    break;
                }
            }
        }
        if self.let_go() {
            note(UnreadTables::all(&Unread::LetGo));
        }
        match self.rows.words.walked_checked(go_on, &|| self.let_go())? {
            Ok(made) => {
                for (table, made) in made.into_iter().filter(|(_, made)| *made > 0) {
                    walked.entry(table).or_default().rows += made;
                }
            }
            Err(Unread::LetGo) => note(UnreadTables::all(&Unread::LetGo)),
            // The rows of all three are made from the documents that did not read.
            Err(why) => [TABLE_LIST, TABLE_DOCUMENT, TABLE_POSTING]
                .into_iter()
                .for_each(|table| {
                    note(UnreadTables {
                        from: Some(table.clone()),
                        to: Some(table),
                        why: why.to_a_reader(),
                    });
                }),
        }
        let counted = walked.into_iter();
        let mut told = counted
            .map(|(table, walked)| (table, Ok(walked.count())))
            .collect();
        let unread = unread.into_inner();
        for tables in &unread {
            tables.take_back(&mut told);
        }
        let (made_again, tables): (BTreeMap<_, _>, BTreeMap<_, _>) = told
            .into_iter()
            .partition(|(table, _)| is_word_table(table));
        let rows = |(table, told): (Name, Result<TableCount, Refusal>)| {
            (table, told.map(|count| count.rows))
        };
        Some(WholeCount {
            commit: self.seq,
            tables,
            made_again: made_again.into_iter().map(rows).collect(),
            unread,
        })
    }
}
