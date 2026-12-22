//! A note is private only where its writer locked it, and no open of a note, locked or not, leaves a record: there is no
//! Setting that turns one on and no verb that writes one.

use crate::set_up::{a_note, an_id, done_as, home, locked, note_key, rows_in, vault};
use core_gate::core_body::part_a::setting::{RowSlot, RowSlotValue, SET, SET_AT_ROW};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::{Holder, Reach};
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::store::RowKey;
use pack_notes::forms::{
    BriefView, Created, DiaryRead, DiaryReadArgs, FindArgs, ListArgs, NoteFound, NoteNamed,
    NoteSeen, PadLineArgs, PadOpenArgs, PadState, ReadRecord,
};
use pack_notes::{keys, kinds, verbs, words};
use proofs_host::{LetIn, Vault, done, refused};
use std::collections::BTreeSet;

/// The text of every note here holds the word `orchard`, so one search asks for all of them.
const TEXT: &str = "i doubt the orchard plan";

/// The Setting and the verb that a log of opens went by before it was dropped: the pack declares neither.
const DROPPED_SETTING: Name = Name::new("notes.locked_access_log");
const DROPPED_VERB: Name = Name::new("notes.locked_access.record");

fn write(vault: &mut Vault, who: &LetIn, note: pack_notes::forms::CreateArgs) -> Id {
    let made: Created = done_as(vault, who, verbs::CREATE, &note, home());
    made.note
}

fn open(note: Id, reason: &str) -> DiaryReadArgs {
    let reason = reason.to_owned();
    DiaryReadArgs { note, reason }
}

/// The Owner opens the note with `notes.diary.read`: its text.
fn the_owner_opens(vault: &mut Vault, note: Id, reason: &str) -> String {
    let read: DiaryRead = vault.owner(verbs::DIARY_READ, &open(note, reason), home());
    read.text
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

/// Every stored row but the Gate's own receipts, by its key: what an open that is recorded nowhere leaves as it was.
fn rows_beside_the_receipts(vault: &mut Vault) -> BTreeSet<RowKey> {
    let keys = vault.stored_rows().into_iter().map(|(key, _)| key);
    let rows = keys
        .filter(|key| !key.table.as_str().starts_with("gate.receipt"))
        .collect();
    vault.reopen();
    rows
}

#[test]
fn a_diary_a_pad_and_a_reflection_nobody_locked_are_read_by_a_second_member_and_no_read_of_them_is_recorded()
 {
    let mut vault = vault();
    let (bea, cal) = (
        vault.let_in("Bea", Some(home())),
        vault.let_in("Cal", Some(home())),
    );
    let mut hers: Vec<Id> = ["diary", "scratchpad", "reflection"]
        .map(|kind| write(&mut vault, &bea, a_note(kind, kind, TEXT)))
        .to_vec();
    // A scratchpad as a run has one: opened, then written line by line.
    let run = an_id("her run");
    let pad: PadState = done_as(
        &mut vault,
        &bea,
        verbs::PAD_OPEN,
        &PadOpenArgs { run },
        home(),
    );
    let line = PadLineArgs {
        pad: pad.pad,
        text: TEXT.into(),
        mark: None,
        pin: false,
    };
    let _: PadState = done_as(&mut vault, &bea, verbs::PAD_LINE, &line, home());
    hers.push(pad.pad);
    hers.sort();
    // `notes.diary.read` is no other door: whoever holds it reads an open note with it, and that is no record either.
    vault.give(
        Holder::person(cal.person),
        None,
        &[verbs::DIARY_READ],
        Reach::At(home()),
    );
    let before = rows_beside_the_receipts(&mut vault);
    assert_eq!(listed(&mut vault, &cal), hers);
    assert_eq!(found(&mut vault, &cal), hers);
    for note in hers {
        let named = NoteNamed { note };
        let view: BriefView = done_as(&mut vault, &cal, verbs::BRIEF_VIEW, &named, home());
        assert!(view.text.contains(TEXT), "{view:?}");
        let read: DiaryRead = done_as(&mut vault, &cal, verbs::DIARY_READ, &open(note, ""), home());
        assert_eq!(read.text, view.text);
        assert_eq!(the_owner_opens(&mut vault, note, "why not"), view.text);
        assert_eq!(told(&mut vault, &bea, note), []);
    }
    assert_eq!(rows_in(&mut vault, &kinds::READ_RECORD), 0);
    assert_eq!(rows_beside_the_receipts(&mut vault), before);
}

#[test]
fn a_locked_diary_is_shown_to_no_other_member_and_the_owner_opens_it_with_no_reason_and_as_it_ships_no_record_is_left()
 {
    let mut vault = vault();
    let (bea, cal) = (
        vault.let_in("Bea", Some(home())),
        vault.let_in("Cal", Some(home())),
    );
    let diary = write(&mut vault, &bea, locked(a_note("diary", "Tuesday", TEXT)));
    assert_eq!(listed(&mut vault, &cal), []);
    assert_eq!(found(&mut vault, &cal), []);
    let named = NoteNamed { note: diary };
    let hidden = refused(vault.call_as(&cal.key, verbs::BRIEF_VIEW, &named, home()));
    assert_eq!(hidden.word, words::NO_SUCH_NOTE, "{hidden}");
    // Its writer reads it as she did.
    assert_eq!(listed(&mut vault, &bea), [diary]);
    let view: BriefView = done_as(&mut vault, &bea, verbs::BRIEF_VIEW, &named, home());
    assert_eq!(view.text, TEXT);

    let before = rows_beside_the_receipts(&mut vault);
    for reason in ["", "  \t ", "a reason nobody asked for"] {
        assert_eq!(the_owner_opens(&mut vault, diary, reason), TEXT);
        assert_eq!(told(&mut vault, &bea, diary), [], "{reason:?}");
    }
    assert_eq!(rows_in(&mut vault, &kinds::READ_RECORD), 0);
    // Nor in any other log, the core's own of the Owner's reads among them.
    assert_eq!(rows_beside_the_receipts(&mut vault), before);
}

#[test]
fn no_open_of_a_locked_note_by_the_owner_leaves_a_record_with_a_reason_or_none_and_its_writers_own_reads_leave_none()
 {
    let mut vault = vault();
    let bea = vault.let_in("Bea", Some(home()));
    vault.give(
        Holder::person(bea.person),
        None,
        &[verbs::DIARY_READ],
        Reach::At(home()),
    );
    let diary = write(&mut vault, &bea, locked(a_note("diary", "Tuesday", TEXT)));
    let before = rows_beside_the_receipts(&mut vault);
    let stated = "  checking on her mood \n before the call ";
    for reason in ["", stated, "once more"] {
        assert_eq!(the_owner_opens(&mut vault, diary, reason), TEXT);
        assert_eq!(told(&mut vault, &bea, diary), [], "{reason:?}");
    }

    // Its writer reads it by every door she has.
    let named = NoteNamed { note: diary };
    let read: DiaryRead = done_as(
        &mut vault,
        &bea,
        verbs::DIARY_READ,
        &open(diary, ""),
        home(),
    );
    let view: BriefView = done_as(&mut vault, &bea, verbs::BRIEF_VIEW, &named, home());
    assert_eq!((read.text, view.text), (TEXT.to_owned(), TEXT.to_owned()));
    assert_eq!(listed(&mut vault, &bea), [diary]);
    assert_eq!(found(&mut vault, &bea), [diary]);
    assert_eq!(told(&mut vault, &bea, diary), []);
    assert_eq!(rows_in(&mut vault, &kinds::READ_RECORD), 0);
    assert_eq!(rows_beside_the_receipts(&mut vault), before);
}

/// Neither the Owner, for the whole vault or at the row of one note, nor its writer there: the core knows no such key.
#[test]
fn nobody_turns_on_a_log_of_the_opens_of_locked_notes_for_no_setting_of_it_is_declared() {
    let mut vault = vault();
    vault.never_ask_for_reversible_work();
    let bea = vault.let_in("Bea", Some(home()));
    vault.give(Holder::person(bea.person), None, &[SET], Reach::At(home()));
    let diary = write(&mut vault, &bea, locked(a_note("diary", "Tuesday", TEXT)));
    let at = RowSlot {
        key: DROPPED_SETTING,
        kind: kinds::PRIVATE_NOTE,
        row: note_key(diary),
        person: None,
    };
    let value = Value::Bool(true);
    let on = RowSlotValue { at, value };
    let for_the_vault = vault.set(None, DROPPED_SETTING, Value::Bool(true));
    let by_the_owner = vault.owner_answer(SET_AT_ROW, &on, home());
    let by_its_writer = vault.call_as(&bea.key, SET_AT_ROW, &on, home());
    for answer in [for_the_vault, by_the_owner, by_its_writer] {
        let refusal = refused(answer);
        assert_eq!(refusal.word.as_str(), "setting.unknown_key", "{refusal}");
    }
    assert_eq!(the_owner_opens(&mut vault, diary, ""), TEXT);
    assert_eq!(told(&mut vault, &bea, diary), []);
    assert_eq!(rows_in(&mut vault, &kinds::READ_RECORD), 0);
}

/// A level set for a kind locks the notes already written of it too, and their rows are not held: a member who holds
/// `notes.diary.read` opens one, and that open leaves no record either.
#[test]
fn a_member_who_holds_notes_diary_read_opens_a_note_locked_by_its_kinds_level_and_leaves_no_record()
{
    let mut vault = vault();
    let (bea, cal) = (
        vault.let_in("Bea", Some(home())),
        vault.let_in("Cal", Some(home())),
    );
    let note = write(&mut vault, &bea, a_note("reflection", "Doubts", TEXT));
    vault.give(
        Holder::person(cal.person),
        None,
        &[verbs::DIARY_READ],
        Reach::At(home()),
    );
    let level = Value::Text("writer_only".into());
    done(vault.set(None, keys::KIND_LEVEL, level), &SET);
    assert_eq!(listed(&mut vault, &cal), []);
    let read: DiaryRead = done_as(
        &mut vault,
        &cal,
        verbs::DIARY_READ,
        &open(note, "covering for her"),
        home(),
    );
    assert_eq!(read.text, TEXT);
    assert_eq!(told(&mut vault, &bea, note), []);
    assert_eq!(rows_in(&mut vault, &kinds::READ_RECORD), 0);
}

/// The verb that wrote a record is gone, so nobody makes up an open that was none; and an open that is refused leaves none.
#[test]
fn notes_locked_access_record_is_a_verb_no_more_for_the_owner_or_a_member_and_a_refused_open_leaves_no_record()
 {
    let mut vault = vault();
    let (bea, cal) = (
        vault.let_in("Bea", Some(home())),
        vault.let_in("Cal", Some(home())),
    );
    vault.give(
        Holder::person(cal.person),
        None,
        &[verbs::DIARY_READ],
        Reach::At(home()),
    );
    let diary = write(&mut vault, &bea, locked(a_note("diary", "Tuesday", TEXT)));
    let made_up = open(diary, "an open that never was");
    let by_owner = vault.owner_answer(DROPPED_VERB, &made_up, home());
    let by_cal = vault.call_as(&cal.key, DROPPED_VERB, &made_up, home());
    for answer in [by_owner, by_cal] {
        let refusal = refused(answer);
        assert_eq!(refusal.word.as_str(), "gate.no_such_verb", "{refusal}");
    }
    // A locked note's row is shown to its writer and the Owner alone, so this open is refused.
    let hidden = refused(vault.call_as(&cal.key, verbs::DIARY_READ, &made_up, home()));
    assert_eq!(hidden.word, words::NO_SUCH_NOTE, "{hidden}");
    assert_eq!(told(&mut vault, &bea, diary), []);
    assert_eq!(rows_in(&mut vault, &kinds::READ_RECORD), 0);
}
