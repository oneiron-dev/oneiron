//! Locked-note access logging (`notes.locked_access_log`), reading (`notes.diary.reads`) and
//! clearing (`notes.diary.clear_reads`).

use crate::laboratory::*;
use core_gate::core_body::part_a::setting::{RowSlot, RowSlotValue, SET, SET_AT_ROW};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::decls::grant::{Holder, Reach};
use core_pack_api::decls::setting::Value;
use pack_notes::forms::*;
use pack_notes::{keys, kinds, verbs, words};
use proofs_host::{refused, setting_key_power};

const TEXT: &str = "i doubt the orchard plan";

fn open(note: Id, reason: &str) -> DiaryReadArgs {
    DiaryReadArgs {
        note,
        reason: reason.into(),
    }
}

fn reads_of(n: &mut Notes, who: Who, note: Id) -> Vec<ReadRecord> {
    n.call(who, verbs::DIARY_READS, &named(note))
}

fn summary(records: Vec<ReadRecord>) -> Vec<(Id, String)> {
    records
        .into_iter()
        .map(|record| (record.reader, record.reason))
        .collect()
}

fn row_log(note: Id, on: bool) -> RowSlotValue {
    RowSlotValue {
        at: RowSlot {
            key: keys::LOCKED_ACCESS_LOG,
            kind: kinds::PRIVATE_NOTE,
            row: key(note),
            person: None,
        },
        value: Value::Bool(on),
    }
}

/// 1. Default (`notes.locked_access_log` not set): opening a locked note by another reader writes
/// zero access records, with or without a reason.
#[test]
fn default_locked_access_log_off_writes_zero_access_records() {
    let mut n = Notes::open();
    let (bea, cal) = (n.member("Bea"), n.member("Cal"));
    n.v.give(
        Holder::person(cal.person),
        None,
        &[verbs::DIARY_READ],
        Reach::At(home()),
    );

    let diary = n.write(Some(bea), &locked("diary", "Tuesday", TEXT));
    let kind_locked = n.write(Some(bea), &note("diary", "Wednesday", TEXT));

    // A locked diary is hidden from other members across every door, even with `notes.diary.read`.
    assert!(n.listed(Some(cal)).contains(&kind_locked));
    assert!(!n.listed(Some(cal)).contains(&diary));
    assert!(!n.found(Some(cal), "orchard").contains(&diary));
    assert_eq!(
        n.no(Some(cal), verbs::BRIEF_VIEW, &named(diary)),
        words::NO_SUCH_NOTE
    );
    assert_eq!(
        n.no(Some(cal), verbs::DIARY_READ, &open(diary, "curious")),
        words::NO_SUCH_NOTE
    );

    // Owner opens Bea's locked diary without a reason and with a reason: both succeed, 0 records.
    for reason in ["", "checking on her mood"] {
        let opened: DiaryRead = n.call(None, verbs::DIARY_READ, &open(diary, reason));
        assert_eq!(opened.text, TEXT);
        assert!(reads_of(&mut n, Some(bea), diary).is_empty());
    }

    // A note locked later by its kind's level opened by a granted member also leaves 0 records.
    n.v.put_setting(keys::KIND_LEVEL, Value::Text("writer_only".into()));
    let opened: DiaryRead = n.call(Some(cal), verbs::DIARY_READ, &open(kind_locked, "covering"));
    assert_eq!(opened.text, TEXT);
    assert!(reads_of(&mut n, Some(bea), kind_locked).is_empty());
    assert_eq!(n.rows(kinds::READ_RECORD), 0);
}

/// 2. Holder enables `notes.locked_access_log` for their locked note, and Owner enables it at
/// vault scope: every non-writer open leaves one record with optional reason preserved; reason is
/// never demanded; writer's own opens leave none.
#[test]
fn enabled_locked_access_log_records_non_writer_opens_with_optional_reason_at_row_and_vault_scope()
{
    let mut n = Notes::open();
    n.v.never_ask_for_reversible_work();
    let (bea, cal) = (n.member("Bea"), n.member("Cal"));
    let owner = n.v.owner_person().0;
    let key_power = setting_key_power(&keys::LOCKED_ACCESS_LOG).expect("a key's power");
    n.v.give(
        Holder::person(bea.person),
        None,
        &[verbs::DIARY_READ],
        Reach::At(home()),
    );
    n.v.give(
        Holder::person(cal.person),
        None,
        &[verbs::DIARY_READ, SET, key_power.clone()],
        Reach::At(home()),
    );

    let watched = n.write(Some(bea), &locked("diary", "Tuesday", TEXT));
    let other = n.write(Some(bea), &locked("diary", "Friday", TEXT));
    let open_note = n.write(Some(bea), &note("diary", "Open", TEXT));
    let reflection = n.write(Some(bea), &locked("reflection", "Doubts", TEXT));
    let kind_locked = n.write(Some(bea), &note("diary", "KindLocked", TEXT));

    // Enabling at the note's row needs the key's Grant; Cal cannot touch Bea's locked row.
    let on_watched = row_log(watched, true);
    let no_grant = refused(n.v.call_as(&bea.key, SET_AT_ROW, &on_watched, home()));
    assert_eq!(no_grant.word.as_str(), "grant.missing_power", "{no_grant}");
    let not_cals = refused(n.v.call_as(&cal.key, SET_AT_ROW, &on_watched, home()));
    assert_ne!(not_cals.word.as_str(), "grant.missing_power", "{not_cals}");

    // Bea grants herself (via Owner) the key's power and enables the log on `watched` alone.
    n.v.give(
        Holder::person(bea.person),
        None,
        &[SET, key_power],
        Reach::At(home()),
    );
    let set = n.v.call_as(&bea.key, SET_AT_ROW, &on_watched, home());
    n.v.done_or_confirmed(set, &SET_AT_ROW);

    // Owner opens `watched` WITHOUT a reason: succeeds, one record with empty reason.
    let from = n.v.now();
    let read_no_reason: DiaryRead = n.call(None, verbs::DIARY_READ, &open(watched, ""));
    let to = n.v.now();
    assert_eq!(read_no_reason.text, TEXT);
    let records = reads_of(&mut n, Some(bea), watched);
    let [first] = records.as_slice() else {
        panic!("one open, one record: {records:?}");
    };
    assert_eq!(
        (first.note, first.reader, first.reason.as_str()),
        (watched, owner, "")
    );
    assert!((from..=to).contains(&first.at.0), "{first:?}");

    // Owner opens `watched` WITH a voluntary multi-line reason: trimmed to one line and kept.
    let stated = "  checking on her mood 
 before the call ";
    let read_with_reason: DiaryRead = n.call(None, verbs::DIARY_READ, &open(watched, stated));
    assert_eq!(read_with_reason.text, TEXT);
    assert_eq!(
        summary(reads_of(&mut n, Some(bea), watched)),
        vec![
            (owner, String::new()),
            (owner, "checking on her mood before the call".into()),
        ]
    );

    // Opening `other` (log not enabled on it) leaves 0 records.
    let _: DiaryRead = n.call(None, verbs::DIARY_READ, &open(other, "peek"));
    assert!(reads_of(&mut n, Some(bea), other).is_empty());

    // Writer opening her own locked note by every door leaves no record.
    let own_diary: DiaryRead = n.call(Some(bea), verbs::DIARY_READ, &open(watched, "own"));
    assert_eq!(own_diary.text, TEXT);
    assert_eq!(n.view(Some(bea), watched).text, TEXT);
    assert!(n.listed(Some(bea)).contains(&watched));
    assert!(n.found(Some(bea), "orchard").contains(&watched));
    assert_eq!(reads_of(&mut n, Some(bea), watched).len(), 2);

    // Nobody outside the pack can forge a record by calling `notes.locked_access.record` directly.
    let forged = open(watched, "forged");
    assert_eq!(
        n.no(None, verbs::LOCKED_ACCESS_RECORD, &forged),
        words::NO_SUCH_ENTRY
    );
    assert_eq!(
        n.no(Some(cal), verbs::LOCKED_ACCESS_RECORD, &forged),
        words::NO_SUCH_ENTRY
    );
    assert_eq!(reads_of(&mut n, Some(bea), watched).len(), 2);

    // Owner enables `notes.locked_access_log` at vault scope; row-level `false` overrides it.
    n.v.put_setting(keys::LOCKED_ACCESS_LOG, Value::Bool(true));
    let off_watched = row_log(watched, false);
    let set = n.v.call_as(&bea.key, SET_AT_ROW, &off_watched, home());
    n.v.done_or_confirmed(set, &SET_AT_ROW);

    let _: DiaryRead = n.call(None, verbs::DIARY_READ, &open(watched, "suppressed at row"));
    let _: DiaryRead = n.call(None, verbs::DIARY_READ, &open(other, "vault log"));
    assert_eq!(reads_of(&mut n, Some(bea), watched).len(), 2);
    assert_eq!(
        summary(reads_of(&mut n, Some(bea), other)),
        vec![(owner, "vault log".into())]
    );

    // An unlocked note opened by another leaves no record even with vault log ON.
    let _: DiaryRead = n.call(None, verbs::DIARY_READ, &open(open_note, "public"));
    let _: DiaryRead = n.call(Some(cal), verbs::DIARY_READ, &open(open_note, "public"));
    assert!(reads_of(&mut n, Some(bea), open_note).is_empty());

    // A sealed locked reflection handed to `notes.review.next` leaves one record naming the verb;
    // before its seal it is not handed and leaves none.
    let before_seal: Vec<NoteForReview> =
        n.call(None, verbs::REVIEW_NEXT, &ReviewNextArgs::default());
    assert!(before_seal.iter().all(|item| item.note != reflection));
    assert!(reads_of(&mut n, Some(bea), reflection).is_empty());
    n.status(Some(bea), verbs::SEAL, reflection);
    let after_seal: Vec<NoteForReview> =
        n.call(None, verbs::REVIEW_NEXT, &ReviewNextArgs::default());
    assert!(after_seal.iter().any(|item| item.note == reflection));
    assert_eq!(
        summary(reads_of(&mut n, Some(bea), reflection)),
        vec![(owner, verbs::REVIEW_NEXT.as_str().into())]
    );

    // A non-writer member opening a note locked by its kind's level is named in the record.
    n.v.put_setting(keys::KIND_LEVEL, Value::Text("writer_only".into()));
    let by_cal: DiaryRead = n.call(
        Some(cal),
        verbs::DIARY_READ,
        &open(kind_locked, "covering for her"),
    );
    assert_eq!(by_cal.text, TEXT);
    assert_eq!(
        summary(reads_of(&mut n, Some(bea), kind_locked)),
        vec![(cal.person.0, "covering for her".into())]
    );
}

/// 3. Writer clears their locked note's access records with one call (`notes.diary.clear_reads`)
/// and `notes.diary.reads` returns empty; unauthorized callers (other members AND Owner) cannot
/// read or clear the writer's diary log; clearing preserves other notes and `archived.view` rows,
/// works across places, and never suppresses subsequent opens.
#[test]
fn writer_clears_diary_reads_in_one_call_and_unauthorized_callers_cannot_read_or_clear() {
    let mut n = Notes::open();
    n.v.never_ask_for_reversible_work();
    let (bea, cal) = (n.member("Bea"), n.member("Cal"));
    let owner = n.v.owner_person().0;
    n.v.give(
        Holder::person(cal.person),
        None,
        &[verbs::DIARY_READ],
        Reach::At(home()),
    );
    n.v.put_setting(keys::LOCKED_ACCESS_LOG, Value::Bool(true));

    let diary = n.write(Some(bea), &locked("diary", "Tuesday", TEXT));
    let other_diary = n.write(Some(bea), &locked("diary", "Friday", TEXT));
    let archived = n.write(Some(bea), &note("handoff", "Old", TEXT));
    n.status(Some(bea), verbs::ARCHIVE, archived);
    let _: BriefView = n.call(Some(bea), verbs::ARCHIVED_VIEW, &named(archived));

    let _: DiaryRead = n.call(None, verbs::DIARY_READ, &open(diary, ""));
    let _: DiaryRead = n.call(None, verbs::DIARY_READ, &open(diary, "audit reason"));
    let _: DiaryRead = n.call(None, verbs::DIARY_READ, &open(other_diary, "keep me"));
    assert_eq!(reads_of(&mut n, Some(bea), diary).len(), 2);
    assert_eq!(reads_of(&mut n, Some(bea), other_diary).len(), 1);
    assert_eq!(n.rows(kinds::READ_RECORD), 4);

    // Unauthorized callers — another member AND the Owner — cannot read or clear Bea's log.
    for who in [Some(cal), None] {
        assert_eq!(
            n.no(who, verbs::DIARY_READS, &named(diary)),
            words::NO_SUCH_NOTE
        );
        assert_eq!(
            n.no(who, verbs::DIARY_CLEAR_READS, &named(diary)),
            words::NO_SUCH_NOTE
        );
    }
    assert_eq!(reads_of(&mut n, Some(bea), diary).len(), 2);

    // Writer clears `diary`'s access log in one call: rows deleted, `reads` empty, others intact.
    let cleared: DiaryReadsCleared = n.call(Some(bea), verbs::DIARY_CLEAR_READS, &named(diary));
    assert_eq!(
        cleared,
        DiaryReadsCleared {
            note: diary,
            cleared: 2
        }
    );
    assert!(reads_of(&mut n, Some(bea), diary).is_empty());
    assert!(n.holding("audit reason").is_empty());
    assert_eq!(n.rows(kinds::READ_RECORD), 2);
    assert_eq!(
        summary(reads_of(&mut n, Some(bea), other_diary)),
        vec![(owner, "keep me".into())]
    );

    // Clearing again when already empty is idempotent and clears 0.
    let again: DiaryReadsCleared = n.call(Some(bea), verbs::DIARY_CLEAR_READS, &named(diary));
    assert_eq!(
        again,
        DiaryReadsCleared {
            note: diary,
            cleared: 0
        }
    );

    // A subsequent open after clearing is still logged and visible to the writer.
    let _: DiaryRead = n.call(None, verbs::DIARY_READ, &open(diary, "follow-up"));
    assert_eq!(
        summary(reads_of(&mut n, Some(bea), diary)),
        vec![(owner, "follow-up".into())]
    );

    // Cross-place open: Owner reads Dee's project note from the world root, Dee clears at her
    // project place, and a later open from the world root is still reported.
    let root = core_vault::log::log_place();
    let sub = n.v.start_project("Sub", root.world);
    let dee = n.v.let_in("Dee", Some(sub));
    n.at = sub;
    let sub_diary = n.write(Some(dee), &locked("diary", "Local", TEXT));
    n.at = root;
    let _: DiaryRead = n.call(None, verbs::DIARY_READ, &open(sub_diary, "from root"));
    n.at = sub;
    assert_eq!(
        summary(reads_of(&mut n, Some(dee), sub_diary)),
        vec![(owner, "from root".into())]
    );
    let cleared_sub: DiaryReadsCleared =
        n.call(Some(dee), verbs::DIARY_CLEAR_READS, &named(sub_diary));
    assert_eq!(
        cleared_sub,
        DiaryReadsCleared {
            note: sub_diary,
            cleared: 1,
        }
    );
    assert!(reads_of(&mut n, Some(dee), sub_diary).is_empty());
    n.at = root;
    let _: DiaryRead = n.call(None, verbs::DIARY_READ, &open(sub_diary, "second root"));
    n.at = sub;
    assert_eq!(
        summary(reads_of(&mut n, Some(dee), sub_diary)),
        vec![(owner, "second root".into())]
    );
}
