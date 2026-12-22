//! A note is private only where its writer locked it, and an open of a locked note by another leaves a record only
//! where somebody turned `notes.locked_access_log` on.

use crate::set_up::{
    a_note, an_id, done_as, home, locked, log_the_vault, note_key, rows_in, vault,
};
use core_gate::core_body::part_a::setting::{RowSlot, RowSlotValue, SET, SET_AT_ROW};
use core_pack_api::base::fingerprint::Id;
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
fn a_diary_a_pad_and_a_reflection_nobody_locked_are_read_by_a_second_member_and_no_read_of_them_is_recorded_with_the_log_off_or_on()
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
    for log in [None, Some(true)] {
        if let Some(on) = log {
            log_the_vault(&mut vault, on);
        }
        assert_eq!(listed(&mut vault, &cal), hers, "the log: {log:?}");
        assert_eq!(found(&mut vault, &cal), hers, "the log: {log:?}");
        for note in hers.clone() {
            let named = NoteNamed { note };
            let view: BriefView = done_as(&mut vault, &cal, verbs::BRIEF_VIEW, &named, home());
            assert!(view.text.contains(TEXT), "{view:?}");
            let read: DiaryRead =
                done_as(&mut vault, &cal, verbs::DIARY_READ, &open(note, ""), home());
            assert_eq!(read.text, view.text);
            assert_eq!(the_owner_opens(&mut vault, note, "why not"), view.text);
            assert_eq!(told(&mut vault, &bea, note), [], "the log: {log:?}");
        }
        assert_eq!(rows_in(&mut vault, &kinds::READ_RECORD), 0, "{log:?}");
    }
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
fn with_the_log_on_each_open_of_a_locked_note_by_the_owner_leaves_one_record_with_his_reason_or_none_and_its_writers_own_reads_leave_none()
 {
    let mut vault = vault();
    let bea = vault.let_in("Bea", Some(home()));
    vault.give(
        Holder::person(bea.person),
        None,
        &[verbs::DIARY_READ],
        Reach::At(home()),
    );
    let owner = vault.owner_person().0;
    let diary = write(&mut vault, &bea, locked(a_note("diary", "Tuesday", TEXT)));
    log_the_vault(&mut vault, true);

    // An open with no reason is a record like any other: it is not dropped for want of one.
    let from = vault.now();
    assert_eq!(the_owner_opens(&mut vault, diary, ""), TEXT);
    let to = vault.now();
    let named = NoteNamed { note: diary };
    let records: Vec<ReadRecord> = done_as(&mut vault, &bea, verbs::DIARY_READS, &named, home());
    let [record] = records.as_slice() else {
        panic!("one open, one record: {records:?}");
    };
    assert_eq!((record.note, record.reader), (diary, owner));
    assert_eq!(record.reason, "");
    assert!((from..=to).contains(&record.at.0), "{record:?}");
    assert_eq!(rows_in(&mut vault, &kinds::READ_RECORD), 1);

    // A reason that is given is kept, trimmed and in one line.
    let stated = "  checking on her mood \n before the call ";
    assert_eq!(the_owner_opens(&mut vault, diary, stated), TEXT);
    let kept = "checking on her mood before the call".to_owned();
    let both = [(owner, String::new()), (owner, kept)];
    assert_eq!(told(&mut vault, &bea, diary), both);

    // Its writer reads it by every door she has.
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
    assert_eq!(told(&mut vault, &bea, diary), both);

    // Turned off again, an open leaves none, and what was recorded stays hers to read.
    log_the_vault(&mut vault, false);
    assert_eq!(the_owner_opens(&mut vault, diary, "once more"), TEXT);
    assert_eq!(told(&mut vault, &bea, diary), both);
    assert_eq!(rows_in(&mut vault, &kinds::READ_RECORD), 2);
}

#[test]
fn the_writer_turns_the_log_on_for_one_locked_note_under_a_grant_that_names_the_key_and_the_opens_of_that_note_alone_are_recorded()
 {
    let mut vault = vault();
    vault.never_ask_for_reversible_work();
    let bea = vault.let_in("Bea", Some(home()));
    let owner = vault.owner_person().0;
    let watched = write(&mut vault, &bea, locked(a_note("diary", "Tuesday", TEXT)));
    let other = write(&mut vault, &bea, locked(a_note("diary", "Friday", TEXT)));
    let at = |note| RowSlot {
        key: keys::LOCKED_ACCESS_LOG,
        kind: kinds::PRIVATE_NOTE,
        row: note_key(note),
        person: None,
    };
    let on = RowSlotValue {
        at: at(watched),
        value: Value::Bool(true),
    };
    // Every Setting is changed under a Grant that names its key, this one like the rest.
    let no_grant = refused(vault.call_as(&bea.key, SET_AT_ROW, &on, home()));
    assert_eq!(no_grant.word.as_str(), "grant.missing_power", "{no_grant}");
    let power = proofs_host::setting_key_power(&keys::LOCKED_ACCESS_LOG).expect("a key's power");
    vault.give(
        Holder::person(bea.person),
        None,
        &[SET, power],
        Reach::At(home()),
    );
    let set = vault.call_as(&bea.key, SET_AT_ROW, &on, home());
    vault.done_or_confirmed(set, &SET_AT_ROW);
    for note in [watched, other] {
        assert_eq!(the_owner_opens(&mut vault, note, ""), TEXT);
    }
    assert_eq!(
        told(&mut vault, &bea, watched),
        [(owner, String::new())],
        "recorded where she turned it on"
    );
    assert_eq!(told(&mut vault, &bea, other), []);

    // The value at the note's own row stands before the vault's: on for the vault, off for this one note.
    log_the_vault(&mut vault, true);
    let off = RowSlotValue {
        at: at(watched),
        value: Value::Bool(false),
    };
    let set = vault.call_as(&bea.key, SET_AT_ROW, &off, home());
    vault.done_or_confirmed(set, &SET_AT_ROW);
    for note in [watched, other] {
        assert_eq!(the_owner_opens(&mut vault, note, ""), TEXT);
    }
    assert_eq!(told(&mut vault, &bea, watched).len(), 1);
    assert_eq!(told(&mut vault, &bea, other), [(owner, String::new())]);
}

/// A level set for a kind locks the notes already written of it too, and their rows are not held: a member who holds
/// `notes.diary.read` opens one, and the record names that member.
#[test]
fn with_the_log_on_a_member_who_holds_notes_diary_read_and_opens_a_note_locked_by_its_kinds_level_is_named_in_the_record()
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
    log_the_vault(&mut vault, true);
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
    let named = (cal.person.0, "covering for her".to_owned());
    assert_eq!(told(&mut vault, &bea, note), [named]);
}

/// The record is the Gate's, of a verb only this pack's own body calls: nobody makes up an open that was none.
#[test]
fn notes_locked_access_record_answers_no_caller_but_the_pack_itself_and_a_refused_open_leaves_no_record()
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
    log_the_vault(&mut vault, true);
    let diary = write(&mut vault, &bea, locked(a_note("diary", "Tuesday", TEXT)));
    let made_up = open(diary, "an open that never was");
    let by_owner = vault.owner_answer(verbs::LOCKED_ACCESS_RECORD, &made_up, home());
    let by_cal = vault.call_as(&cal.key, verbs::LOCKED_ACCESS_RECORD, &made_up, home());
    for answer in [by_owner, by_cal] {
        let refusal = refused(answer);
        assert_eq!(refusal.word, words::NO_SUCH_ENTRY, "{refusal}");
    }
    // A locked note's row is shown to its writer and the Owner alone, so this open is refused.
    let hidden = refused(vault.call_as(&cal.key, verbs::DIARY_READ, &made_up, home()));
    assert_eq!(hidden.word, words::NO_SUCH_NOTE, "{hidden}");
    assert_eq!(told(&mut vault, &bea, diary), []);
    assert_eq!(rows_in(&mut vault, &kinds::READ_RECORD), 0);
}
