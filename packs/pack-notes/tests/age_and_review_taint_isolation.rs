//! Regression tests for served-floor taint isolation in `notes.age` and `notes.tombstone.review`.

mod laboratory;

use core_pack_api::base::fingerprint::Id;
use core_pack_api::decls::grant::{Holder, Reach};
use core_pack_api::rows::scope::Moment;
use core_pack_api::rows::store::{Row, RowKey};
use laboratory::*;
use pack_notes::forms::*;
use pack_notes::note_kinds::Retention;
use pack_notes::{jobs, kinds, verbs};
use serde::{Deserialize, Serialize};

#[allow(dead_code)]
#[derive(Debug, Serialize, Deserialize)]
struct AgedRowView {
    archived_at: Moment,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    restored_at: Option<Moment>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    proposed_at: Option<Moment>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    proposed_days: Option<u32>,
}

fn find_aged(rows: &[(RowKey, Row)], note_id: Id) -> Option<&Row> {
    let expected_key = [note_id.to_stored().as_slice(), b"/aged"].concat();
    rows.iter()
        .find(|(k, _)| k.table == kinds::AGED && k.key == expected_key)
        .map(|(_, r)| r)
}

fn find_entity(rows: &[(RowKey, Row)], note_id: Id) -> Option<&Row> {
    let expected = key(note_id);
    rows.iter().find(|(k, _)| k == &expected).map(|(_, r)| r)
}

#[test]
fn age_open_does_not_taint_ordinary_notes_from_held_kinds_note() {
    let mut n = Notes::open();
    let alice = n.member("Alice");
    let cal = n.member("Cal");

    for person in [alice.person, cal.person] {
        n.v.give(
            Holder::person(person),
            None,
            &[verbs::TOMBSTONE_PROPOSED],
            Reach::At(home()),
        );
    }

    // Locked diary (`notes.private_note`, durable retention).
    let alice_private = n.write(
        Some(alice),
        &locked("diary", "Alice Private", "alice locked diary words"),
    );

    // Ordinary `handoff` (`kinds::NOTE`, 60-day aging) written from `alice_private` -> held due `kinds::NOTE`.
    let mut held_due_args = note("handoff", "Held Due", "ordinary handoff from private note");
    held_due_args.written_from = vec![key(alice_private)];
    let held_ordinary_due = n.write(Some(alice), &held_due_args);

    // Non-due held `kinds::NOTE` in the same place (365-day aging) written from `alice_private`.
    let mut held_fresh_args = note(
        "handoff",
        "Held Fresh",
        "ordinary fresh handoff from private note",
    );
    held_fresh_args.overrides = Overrides {
        retention: Some(Retention::ArchiveAfterDays),
        archive_after_days: Some(365),
        ..Overrides::default()
    };
    held_fresh_args.written_from = vec![key(alice_private)];
    let held_ordinary_fresh = n.write(Some(alice), &held_fresh_args);

    // Unrelated clean ordinary `handoff` (`kinds::NOTE`, 60-day aging).
    let clean_ordinary = n.write(
        Some(alice),
        &note("handoff", "Clean Public", "unrelated ordinary handoff"),
    );

    // Advance 68 days so scheduled `notes.age` runs.
    n.days(68);

    let rows = n.v.rows_and_reopen();
    let held_due_entity =
        find_entity(&rows, held_ordinary_due).expect("held_ordinary_due entity row");
    assert_eq!(held_due_entity.kind, kinds::NOTE);
    assert!(held_due_entity.readers.is_some());

    let held_fresh_entity =
        find_entity(&rows, held_ordinary_fresh).expect("held_ordinary_fresh entity row");
    assert_eq!(held_fresh_entity.kind, kinds::NOTE);
    assert!(held_fresh_entity.readers.is_some());

    let clean_aged = find_aged(&rows, clean_ordinary).expect("clean_ordinary AGED row");
    assert!(
        clean_aged.readers.is_none(),
        "clean_ordinary AGED row must not inherit held readers from held kinds::NOTE rows"
    );

    let held_due_aged = find_aged(&rows, held_ordinary_due).expect("held_ordinary_due AGED row");
    assert!(
        held_due_aged.readers.is_some(),
        "held_ordinary_due AGED row must retain held readers"
    );

    assert!(
        find_aged(&rows, held_ordinary_fresh).is_none(),
        "held_ordinary_fresh must not be archived before 365 days"
    );

    // Advance 130 days and run `notes.tombstone.review` (Owner call).
    n.days(130);
    let _: u64 = n.call(None, jobs::TOMBSTONE_REVIEW, &Nothing {});

    let cal_proposed: Vec<Id> = n
        .call::<_, Vec<Proposed>>(Some(cal), verbs::TOMBSTONE_PROPOSED, &Nothing {})
        .into_iter()
        .map(|p| p.note)
        .collect();
    assert_eq!(cal_proposed, vec![clean_ordinary]);

    let mut alice_proposed: Vec<Id> = n
        .call::<_, Vec<Proposed>>(Some(alice), verbs::TOMBSTONE_PROPOSED, &Nothing {})
        .into_iter()
        .map(|p| p.note)
        .collect();
    alice_proposed.sort();
    let mut expected_alice = vec![clean_ordinary, held_ordinary_due];
    expected_alice.sort();
    assert_eq!(alice_proposed, expected_alice);
}

#[test]
fn tombstone_review_does_not_taint_ordinary_notes_from_private_note_written_from_archived_note() {
    let mut n = Notes::open();
    let alice = n.member("Alice");
    let cal = n.member("Cal");

    n.v.give(
        Holder::person(cal.person),
        None,
        &[verbs::TOMBSTONE_PROPOSED],
        Reach::At(home()),
    );

    let pub_linked = n.write(
        Some(alice),
        &note(
            "handoff",
            "Public Linked",
            "public handoff with private child",
        ),
    );
    let pub_unrelated = n.write(
        Some(alice),
        &note("handoff", "Public Unrelated", "unrelated public handoff"),
    );
    let mut priv_args = locked("diary", "Private Child", "private diary citing pub_linked");
    priv_args.written_from = vec![key(pub_linked)];
    let _priv_child = n.write(Some(alice), &priv_args);

    // Advance 68 days so both ordinary notes age into open `AGED` rows.
    n.days(68);
    let aged_rows = n.v.rows_and_reopen();
    let linked_aged_before = find_aged(&aged_rows, pub_linked).expect("pub_linked AGED row");
    assert!(linked_aged_before.readers.is_none());
    let unrelated_aged_before =
        find_aged(&aged_rows, pub_unrelated).expect("pub_unrelated AGED row");
    assert!(unrelated_aged_before.readers.is_none());

    // Advance 130 days and run `notes.tombstone.review` (Owner call).
    n.days(130);
    let _: u64 = n.call(None, jobs::TOMBSTONE_REVIEW, &Nothing {});

    let reviewed_rows = n.v.rows_and_reopen();
    let linked_aged_row =
        find_aged(&reviewed_rows, pub_linked).expect("pub_linked AGED row after review");
    let linked_aged: AgedRowView = linked_aged_row
        .read_in_form()
        .expect("pub_linked AgedRow decodes");
    assert!(
        linked_aged.proposed_at.is_none(),
        "pub_linked must not be proposed while priv_child is written_from it"
    );

    let unrelated_aged_row =
        find_aged(&reviewed_rows, pub_unrelated).expect("pub_unrelated AGED row after review");
    let unrelated_aged: AgedRowView = unrelated_aged_row
        .read_in_form()
        .expect("pub_unrelated AgedRow decodes");
    assert!(
        unrelated_aged.proposed_at.is_some(),
        "pub_unrelated must be proposed for tombstone"
    );
    assert!(
        unrelated_aged_row.readers.is_none(),
        "pub_unrelated AGED row must not be tainted by priv_child served during pub_linked review"
    );

    let cal_proposed: Vec<Id> = n
        .call::<_, Vec<Proposed>>(Some(cal), verbs::TOMBSTONE_PROPOSED, &Nothing {})
        .into_iter()
        .map(|p| p.note)
        .collect();
    assert_eq!(cal_proposed, vec![pub_unrelated]);
}
