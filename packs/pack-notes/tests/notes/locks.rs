//! A note is private only where its writer locked it, and no open of a note, locked or not, leaves a record: there is no
//! Setting that turns one on and no verb that writes one.

use crate::set_up::{done_as, home};
use core_pack_api::base::fingerprint::Id;
use pack_notes::forms::{
    Created, DiaryReadArgs, FindArgs, ListArgs, NoteFound, NoteNamed, NoteSeen, ReadRecord,
};
use pack_notes::verbs;
use proofs_host::{LetIn, Vault};

fn write(vault: &mut Vault, who: &LetIn, note: pack_notes::forms::CreateArgs) -> Id {
    let made: Created = done_as(vault, who, verbs::CREATE, &note, home());
    made.note
}

fn open(note: Id, reason: &str) -> DiaryReadArgs {
    let reason = reason.to_owned();
    DiaryReadArgs { note, reason }
}

/// What the note's writer is told of the opens of it: who, and with which reason.
fn told(vault: &mut Vault, writer: &LetIn, note: Id) -> Vec<(Id, String)> {
    let records: Vec<ReadRecord> = done_as(
        vault,
        writer,
        verbs::DIARY_READS,
        &NoteNamed { note },
        home(),
    );
    assert!(records.iter().all(|record| record.note == note));
    records
        .into_iter()
        .map(|record| (record.reader, record.reason))
        .collect()
}

fn listed(vault: &mut Vault, who: &LetIn) -> Vec<Id> {
    let seen: Vec<NoteSeen> = done_as(vault, who, verbs::LIST, &ListArgs::default(), home());
    let mut ids: Vec<Id> = seen.into_iter().map(|note| note.note).collect();
    ids.sort();
    ids
}

fn found(vault: &mut Vault, who: &LetIn) -> Vec<Id> {
    let (words, kind, count) = ("orchard".to_owned(), None, None);
    let args = FindArgs { words, kind, count };
    let hits: Vec<NoteFound> = done_as(vault, who, verbs::FIND, &args, home());
    let mut ids: Vec<Id> = hits.into_iter().map(|hit| hit.note.note).collect();
    ids.sort();
    ids
}
