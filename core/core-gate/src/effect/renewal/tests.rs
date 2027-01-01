use super::*;
use crate::call::tests::{at, rooted::open_args};
use crate::core_body::part_b::secret::record_draft;
use crate::effect::broker::test_login::{self, renewing};
use crate::effect::tests::{commit_rows, contains, id, place};
use crate::tick::deposits::sweep;
use core_base::register::Name;
use core_rows::store::{Batch, Expected};
use core_secret::broker::{Binding, OutsideRequest, Placement, RequestTable, UseAsk, admit_use};
use core_secret::{Keystore, SecretValue, WrapKeyHandle};
use std::sync::Arc;

const ACCESS: &str = "stand-in-access-0001";
const FIRST: &str = "stand-in-refresh-0001";
const SECOND: &str = "stand-in-refresh-0002";

#[test]
fn the_short_lived_value_is_read_from_the_issuers_answer_and_a_broken_answer_gives_none() {
    let body =
        br#"{"expires_in":3599, "access_token" : "stand-in-access-0001","token_type":"Bearer"}"#;
    let RenewalAnswer::Bought(token) = read_renewal_answer(200, body) else {
        panic!("valid answer")
    };
    assert_eq!(token.short_lived(), ACCESS.as_bytes());
    assert_eq!(token.lives_seconds, Some(3599));
    for broken in [
        &br#"{"error":"invalid_grant"}"#[..],
        br#"{"access_token":""}"#,
        br#"{"access_token":17}"#,
        br#"{"access_token""#,
        br#"{"access_token":"stand-in-access-0001"#,
    ] {
        assert!(
            !matches!(read_renewal_answer(200, broken), RenewalAnswer::Bought(_)),
            "{broken:?}"
        );
    }

    let cache = ShortLived::default();
    let login = (id("a login"), 1);
    let held = |ms| cache.held(&login, Some(Moment(ms)), 60);
    cache.keep(
        login,
        token.short_lived(),
        expiry(Moment(1_000), Some(3_600)),
    );
    assert_eq!(held(2_000).as_deref(), Some(ACCESS.as_bytes()));
    assert_eq!(held(3_541_000), None); // exactly 60s before expiry
    assert_eq!(held(3_571_000), None);
    let replacement = b"stand-in-access-0002".as_slice();
    cache.keep(login, replacement, expiry(Moment(1_000), None));
    assert_eq!(held(u64::MAX / 2).as_deref(), Some(replacement));
}

#[test]
fn an_answer_in_which_the_mark_of_one_cached_value_would_complete_another_gives_neither_value() {
    let cache = ShortLived::default();
    let (one, other) = (id("one login"), id("another login"));
    // Masking the second value can synthesize the first after its turn.
    let completed = b"stand-in-access-0001[redac";
    let whole = b"stand-in-access-0002";
    cache.keep((one.min(other), 1), completed, None);
    cache.keep((one.max(other), 1), whole, None);
    let raw = [ACCESS.as_bytes(), whole].concat();
    match cache.released(&Keystore::in_memory(), None, &raw) {
        Ok(bytes) => assert!(!contains(&bytes, completed) && !contains(&bytes, whole)),
        Err(withheld) => assert_eq!(withheld.word, core_secret::words::ANSWER_WITHHELD),
    }
}

fn gate(keystore: Keystore) -> Gate {
    let mut args = open_args(vec![], vec![]);
    args.times = at(1);
    args.keystore = keystore;
    Gate::open(args).unwrap()
}

fn binding() -> Binding {
    test_login::binding("mail.example", id("account"), Name::new("mail.send"))
}

fn write(gate: &mut Gate, record: &CustodyRecord, expected: Expected, ms: u64) {
    let key = RowKey::by_id(TABLE_CUSTODY, record.id.0);
    commit_rows(
        gate,
        Batch::new().expect(key, expected).put(record_draft(record)),
        ms,
    );
    sweep(gate).unwrap();
}

fn put(gate: &mut Gate, value: &str, placement: Placement, ms: u64) -> Id {
    let row = test_login::put(gate, place(), binding(), value, placement, ms);
    write(gate, &row, Expected::Absent, ms);
    row.id.0
}

#[track_caller]
fn expect_refresh(gate: &Gate, login: Id, version: u32, value: &str) {
    let (_, _, record) = read_custody(gate, login).unwrap();
    assert_eq!(record.version(), version);
    assert!(record.versions.last().unwrap().sealed.is_some());
    let ask = UseAsk {
        granted: Some(binding()),
        request: OutsideRequest {
            host: "mail.example".into(),
            method: "POST".into(),
            path: "/send".into(),
        },
        hold: None,
    };
    let admitted = admit_use(&record, ask, &RequestTable::default()).unwrap();
    let req = renewal_request(&gate.keystore, &record, None, &admitted)
        .unwrap()
        .unwrap();
    assert!(contains(req.body(), value.as_bytes()));
}

fn replacement(login: Id, value: Option<&str>) -> PendingReplacement {
    let refresh = value
        .map(|r| format!(r#","refresh_token":"{r}""#))
        .unwrap_or_default();
    let answer = format!(r#"{{"access_token":"{ACCESS}","expires_in":3600{refresh}}}"#);
    let RenewalAnswer::Bought(bought) = read_renewal_answer(200, answer.as_bytes()) else {
        panic!("valid replacement")
    };
    PendingReplacement {
        login,
        from_version: 1,
        bought,
        deposited: None,
    }
}

fn pending(keystore: Keystore) -> (Gate, Id) {
    let mut gate = gate(keystore);
    let login = put(&mut gate, FIRST, renewing(), 10);
    requeue_replacement(&gate, replacement(login, Some(SECOND)));
    (gate, login)
}

fn retry(gate: &mut Gate, login: Id) {
    settle(gate, at(101)).unwrap();
    expect_refresh(gate, login, 2, SECOND);
    assert!(gate.renewed.2.lock().unwrap().is_empty());
    assert!(gate.renewed.pending_deposits().is_empty());
}

#[test]
fn settle_keeps_replaced_value_across_transient_deposit_failure_and_commits_on_retry() {
    let dir = tempfile::tempdir().unwrap();
    let (mut gate, login) = pending(Keystore::open(dir.path()).unwrap());
    let blocker = dir.path().join("keystore.sealed.next");
    std::fs::create_dir(&blocker).unwrap();
    let err = settle(&mut gate, at(100)).unwrap_err();
    assert_eq!(err.word, core_secret::words::KEYSTORE_IO);
    expect_refresh(&gate, login, 1, FIRST);
    {
        let queued = gate.renewed.2.lock().unwrap();
        assert_eq!(queued.len(), 1);
        assert!(queued[0].bought.has_replaced());
        assert!(queued[0].deposited.is_none());
    }
    std::fs::remove_dir(&blocker).unwrap();
    retry(&mut gate, login);
}

#[test]
fn settle_preserves_deposited_replacement_across_commit_failure_and_sweep_until_retry() {
    let (mut gate, login) = pending(Keystore::in_memory());
    gate.renewed.keep((login, 1), ACCESS.as_bytes(), None);
    let seq = gate.folded.store_seq;
    Arc::make_mut(&mut gate.folded).store_seq = seq + 1;
    assert_eq!(
        settle(&mut gate, at(100)).unwrap_err().word,
        crate::words::STALE
    );
    expect_refresh(&gate, login, 1, FIRST);
    let pending = {
        let queued = gate.renewed.2.lock().unwrap();
        assert_eq!(queued.len(), 1);
        assert!(!queued[0].bought.has_replaced());
        queued[0].deposited.expect("deposit handle saved for retry")
    };
    assert!(gate.renewed.pending_deposits().contains(&pending));
    assert!(gate.keystore.holds_wrapping_key(&pending.0));
    let before = sweep(&mut gate).unwrap();
    assert_eq!((before.waiting, before.dropped), (1, 0));
    assert!(gate.keystore.holds_wrapping_key(&pending.0));

    Arc::make_mut(&mut gate.folded).store_seq = seq;
    retry(&mut gate, login);
    assert_eq!(
        gate.renewed.held(&(login, 2), None, 60).as_deref(),
        Some(ACCESS.as_bytes())
    );
    let after = sweep(&mut gate).unwrap();
    assert_eq!((after.kept, after.dropped), (1, 0));
}

#[test]
fn permanent_custody_refusal_does_not_poison_later_settles_or_other_entries() {
    let mut gate = gate(Keystore::in_memory());
    let plain = put(
        &mut gate,
        "stand-in-plain-0001",
        Placement::BearerHeader,
        10,
    );
    let missing = put(&mut gate, "stand-in-refresh-missing-1", renewing(), 11);
    let valid = put(&mut gate, FIRST, renewing(), 12);
    let plain_ended = put(
        &mut gate,
        "stand-in-plain-0002",
        Placement::BearerHeader,
        13,
    );
    let valid_ended = put(&mut gate, "stand-in-refresh-ended-1", renewing(), 14);

    requeue_replacement(&gate, replacement(plain, Some("stand-in-refresh-plain")));
    let mut lost = replacement(missing, None);
    lost.deposited = Some(PendingHandle(WrapKeyHandle(id("nonexistent-deposit"))));
    requeue_replacement(&gate, lost);
    requeue_replacement(&gate, replacement(valid, Some(SECOND)));
    gate.renewed.ended(plain_ended, 1);
    gate.renewed.ended(valid_ended, 1);

    assert_eq!(
        settle(&mut gate, at(100)).unwrap_err().word,
        core_secret::words::WRONG_SECRET
    );
    expect_refresh(&gate, valid, 2, SECOND);
    let (_, _, closed) = read_custody(&gate, valid_ended).unwrap();
    assert!(closed.versions.last().unwrap().sealed.is_none());
    assert!(gate.renewed.2.lock().unwrap().is_empty());
    assert!(gate.renewed.1.lock().unwrap().is_empty());
    settle(&mut gate, at(101)).unwrap();
}

#[test]
fn settle_drops_stale_v1_replacement_and_ended_notice_after_owner_reconnect_to_v2() {
    let mut gate = gate(Keystore::in_memory());
    let a = put(&mut gate, "stand-in-refresh-a-v1", renewing(), 10);
    let b = put(&mut gate, "stand-in-refresh-b-v1", renewing(), 11);
    requeue_replacement(&gate, replacement(a, Some("stand-in-refresh-a-stale")));
    gate.renewed.ended(b, 1);

    let owner = gate.first_person().unwrap().0;
    let changes = [
        (a, "stand-in-refresh-a-owner-v2"),
        (b, "stand-in-refresh-b-owner-v2"),
    ];
    for (login, value) in changes {
        let (_, version, current) = read_custody(&gate, login).unwrap();
        let (rotated, _) = core_secret::custody::rotate(
            &mut gate.keystore,
            &current,
            SecretValue::from_text(value),
            owner,
            Moment(50),
        )
        .unwrap();
        write(&mut gate, &rotated, Expected::Version(version), 50);
    }
    settle(&mut gate, at(100)).unwrap();
    for (login, value) in changes {
        expect_refresh(&gate, login, 2, value);
    }
    assert!(gate.renewed.2.lock().unwrap().is_empty());
    assert!(gate.renewed.1.lock().unwrap().is_empty());
}
