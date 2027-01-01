use crate::laboratory::*;
use core_gate::core_body::part_a::setting::{RowSlot, RowSlotValue, SET, SET_AT_ROW};
use core_grant::words::MISSING_POWER;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::decls::setting::Value;
use pack_notes::{keys, kinds, verbs, words};
use proofs_host::{log_place, setting_key_power};

const TEXT: &str = "i doubt the orchard plan";

fn open(n: &mut Notes, who: Who, note: Id, reason: &str) {
    assert_eq!(n.diary(who, note, reason).text, TEXT);
}

fn check(n: &mut Notes, who: Who, note: Id, expected: &[(Id, &str)]) {
    let rows = n.records(who, note);
    assert!(rows.iter().all(|r| r.note == note));
    let log: Vec<_> = rows.iter().map(|r| (r.reader, r.reason.as_str())).collect();
    assert_eq!(log, expected);
}

fn row_log(note: Id, on: bool) -> RowSlotValue {
    let at = RowSlot {
        key: keys::LOCKED_ACCESS_LOG,
        kind: kinds::PRIVATE_NOTE,
        row: key(note),
        person: None,
    };
    RowSlotValue {
        at,
        value: Value::Bool(on),
    }
}

#[test]
fn default_locked_access_log_off_writes_zero_access_records() {
    let mut n = Notes::open();
    let writer = Some(n.member("Bea"));
    let cal = n.member("Cal");
    n.grant(cal, &[verbs::DIARY_READ]);
    let guest = Some(cal);
    let diary = n.write(writer, &locked("diary", "Tuesday", TEXT));
    let later = n.write(writer, &note("diary", "Wednesday", TEXT));
    assert_eq!(n.listed(guest), [later]);
    assert!(!n.found(guest, "orchard").contains(&diary));
    n.no_such_note(guest, verbs::BRIEF_VIEW, &named(diary));
    let args = diary_read(diary, "curious");
    n.no_such_note(guest, verbs::DIARY_READ, &args);
    for reason in ["", "checking on her mood"] {
        open(&mut n, None, diary, reason);
        check(&mut n, writer, diary, &[]);
    }
    n.v.put_setting(keys::KIND_LEVEL, Value::Text("writer_only".into()));
    open(&mut n, guest, later, "covering");
    check(&mut n, writer, later, &[]);
    assert_eq!(n.rows(kinds::READ_RECORD), 0);
}

#[test]
fn enabled_locked_access_log_records_non_writer_opens_with_optional_reason_at_row_and_vault_scope()
{
    let mut n = Notes::open();
    n.v.never_ask_for_reversible_work();
    let bea = n.member("Bea");
    let cal = n.member("Cal");
    let writer = Some(bea);
    let guest = Some(cal);
    let owner = n.v.owner_person().0;
    let power = setting_key_power(&keys::LOCKED_ACCESS_LOG).unwrap();
    n.grant(bea, &[verbs::DIARY_READ]);
    n.grant(cal, &[verbs::DIARY_READ, SET, power.clone()]);
    let watched = n.write(writer, &locked("diary", "Tuesday", TEXT));
    let other = n.write(writer, &locked("diary", "Friday", TEXT));
    let public = n.write(writer, &note("diary", "Open", TEXT));
    let reflection = n.write(writer, &locked("reflection", "Doubts", TEXT));
    let later = n.write(writer, &note("diary", "By kind", TEXT));

    let on = row_log(watched, true);
    n.refuses(writer, SET_AT_ROW, &on, MISSING_POWER);
    assert_ne!(n.refusal(guest, SET_AT_ROW, &on).word, MISSING_POWER);
    n.grant(bea, &[SET, power]);
    let set = n.answer(writer, SET_AT_ROW, &on);
    n.v.done_or_confirmed(set, &SET_AT_ROW);

    let from = n.v.now();
    open(&mut n, None, watched, "");
    let to = n.v.now();
    let records = n.records(writer, watched);
    assert_eq!(records.len(), 1);
    let first = &records[0];
    assert_eq!(
        (first.note, first.reader, first.reason.as_str()),
        (watched, owner, "")
    );
    assert!((from..=to).contains(&first.at.0));
    open(
        &mut n,
        None,
        watched,
        "  checking on her mood \n before the call ",
    );
    let two = [(owner, ""), (owner, "checking on her mood before the call")];
    check(&mut n, writer, watched, &two);
    open(&mut n, None, other, "peek");
    check(&mut n, writer, other, &[]);

    open(&mut n, writer, watched, "own");
    assert_eq!(n.view(writer, watched).text, TEXT);
    assert!(n.listed(writer).contains(&watched));
    assert!(n.found(writer, "orchard").contains(&watched));
    check(&mut n, writer, watched, &two);
    let forged = diary_read(watched, "forged");
    for who in [None, guest] {
        n.refuses(
            who,
            verbs::LOCKED_ACCESS_RECORD,
            &forged,
            words::NO_SUCH_ENTRY,
        );
    }
    check(&mut n, writer, watched, &two);

    n.v.put_setting(keys::LOCKED_ACCESS_LOG, Value::Bool(true));
    let set = n.answer(writer, SET_AT_ROW, &row_log(watched, false));
    n.v.done_or_confirmed(set, &SET_AT_ROW);
    open(&mut n, None, watched, "suppressed at row");
    open(&mut n, None, other, "vault log");
    check(&mut n, writer, watched, &two);
    check(&mut n, writer, other, &[(owner, "vault log")]);

    for who in [None, guest] {
        open(&mut n, who, public, "public");
    }
    check(&mut n, writer, public, &[]);
    let in_review = |n: &mut Notes| n.for_review().iter().any(|item| item.note == reflection);
    assert!(!in_review(&mut n));
    check(&mut n, writer, reflection, &[]);
    n.status(writer, verbs::SEAL, reflection);
    assert!(in_review(&mut n));
    let review = verbs::REVIEW_NEXT;
    check(&mut n, writer, reflection, &[(owner, review.as_str())]);
    n.v.put_setting(keys::KIND_LEVEL, Value::Text("writer_only".into()));
    open(&mut n, guest, later, "covering for her");
    check(&mut n, writer, later, &[(cal.person.0, "covering for her")]);
}

#[test]
fn writer_clears_diary_reads_in_one_call_and_unauthorized_callers_cannot_read_or_clear() {
    let mut n = Notes::open();
    n.v.never_ask_for_reversible_work();
    let writer = Some(n.member("Bea"));
    let cal = n.member("Cal");
    n.grant(cal, &[verbs::DIARY_READ]);
    let owner = n.v.owner_person().0;
    n.v.put_setting(keys::LOCKED_ACCESS_LOG, Value::Bool(true));
    let diary = n.write(writer, &locked("diary", "Tuesday", TEXT));
    let other = n.write(writer, &locked("diary", "Friday", TEXT));
    let archived = n.write(writer, &note("handoff", "Old", TEXT));
    n.status(writer, verbs::ARCHIVE, archived);
    n.archived(writer, archived);
    for (note, reason) in [(diary, ""), (diary, "audit reason"), (other, "keep me")] {
        open(&mut n, None, note, reason);
    }
    let first = [(owner, ""), (owner, "audit reason")];
    check(&mut n, writer, diary, &first);
    check(&mut n, writer, other, &[(owner, "keep me")]);
    assert_eq!(n.rows(kinds::READ_RECORD), 4);
    for who in [Some(cal), None] {
        for verb in [verbs::DIARY_READS, verbs::DIARY_CLEAR_READS] {
            n.no_such_note(who, verb, &named(diary));
        }
    }
    check(&mut n, writer, diary, &first);
    for removed in [2, 0] {
        n.clear_reads(writer, diary, removed);
        assert!(n.holding("audit reason").is_empty());
        assert_eq!(n.rows(kinds::READ_RECORD), 2);
        check(&mut n, writer, other, &[(owner, "keep me")]);
    }
    open(&mut n, None, diary, "follow-up");
    check(&mut n, writer, diary, &[(owner, "follow-up")]);

    let root = log_place();
    let sub = n.v.start_project("Sub", root.world);
    n.at = sub;
    let dee = Some(n.member("Dee"));
    let local = n.write(dee, &locked("diary", "Local", TEXT));
    for reason in ["from root", "second root"] {
        n.at = root;
        open(&mut n, None, local, reason);
        n.at = sub;
        check(&mut n, dee, local, &[(owner, reason)]);
        if reason == "from root" {
            n.clear_reads(dee, local, 1);
        }
    }
}
