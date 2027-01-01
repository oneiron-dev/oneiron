//! A repeated call must pass the current vault and grant checks.

use super::tests::{
    args_frame, at, done, refused,
    rooted::{Caller::Owner, open_args},
};
use super::*;
use crate::core_body::part_b::secret as secret_verbs;
use crate::open::{plan_of, vault_place};
use crate::types::{CallAnswer, CallId};
use core_rows::scope::Moment;
use core_secret::broker::{Binding, Destination, Placement};
use core_secret::custody::TABLE_CUSTODY;
use core_vault::{
    end::{self, EndAct, KIND_END, TABLE_END, VaultEnd},
    life::EndState,
};

/// Not a real key: 40 bytes that no row, input or answer may hold.
const VALUE: &[u8] = b"round-three-test-value-0123456789abcdefgh";
const NEXT_VALUE: &[u8] = b"round-three-next-value-0123456789abcdefg";

fn open() -> Gate {
    Gate::open(open_args(vec![], vec![])).expect("owner vault")
}

fn set_up(gate: &mut Gate, batch: Batch, ms: u64) {
    let call = CallId::of(&[b"set up", &ms.to_le_bytes()]);
    let plan = plan_of(
        call,
        Name::new("test.set_up"),
        Holder::machine(gate.machine),
        Origin::Host,
        ReceiptEnd::Applied,
        batch,
    );
    commit::commit_at(gate, plan, at(ms)).expect("setup rows");
}

fn put(gate: &mut Gate, ms: u64) -> CallAnswer {
    Owner.call(
        gate,
        "put",
        secret_verbs::PUT,
        args_frame(&put_args()),
        at(ms),
    )
}

fn put_args() -> secret_verbs::PutArgs {
    let binding = Binding {
        account: Id::of(crate::judge::PURPOSE_EFFECT, &[b"account"]),
        destination: Destination {
            host: "api.example.com".into(),
            subdomains: false,
        },
        purpose: Name::new("test.purpose"),
    };
    secret_verbs::PutArgs {
        bindings: vec![binding],
        placement: Placement::BearerHeader,
        paid: false,
        value: VALUE.to_vec(),
    }
}

#[test]
fn sc17_a_repeat_gives_the_kept_answer_only_while_the_caller_may_read_the_rows_it_was_made_from() {
    let mut gate = open();
    let put: secret_verbs::PutDone =
        postcard::from_bytes(&done(put(&mut gate, 2000)).0).expect("secret handle");
    let rotate = |gate: &mut Gate, ms| {
        let args = secret_verbs::RotateArgs {
            secret: put.secret,
            value: NEXT_VALUE.to_vec(),
        };
        done(Owner.call(
            gate,
            "rotate",
            secret_verbs::ROTATE,
            args_frame(&args),
            at(ms),
        ))
    };
    let (first, receipt) = rotate(&mut gate, 3000);
    assert!(!first.is_empty());
    let key = RowKey::by_id(TABLE_CUSTODY, put.secret.0);
    let measurement = read_measurement(&gate.store.snapshot(), &CallId::of(&[b"rotate"]))
        .expect("rotation measurement");
    assert!(measurement.served.contains(&key));

    let seq = gate.seq();
    let (again, replayed) = rotate(&mut gate, 3100);
    assert_eq!((again, replayed.id), (first, receipt.id));
    assert_eq!(gate.seq(), seq);

    set_up(&mut gate, Batch::new().delete(key), 3200);
    let seq = gate.seq();
    let (hidden, replayed) = rotate(&mut gate, 3300);
    assert!(hidden.is_empty());
    assert_eq!(
        (replayed.verb, replayed.id),
        (secret_verbs::ROTATE, receipt.id)
    );
    assert_eq!(gate.seq(), seq);
}

#[test]
fn gr11_the_nonce_of_the_callers_proof_is_spent_in_the_admitting_commit_and_a_replay_is_refused() {
    let mut gate = open();
    let id = CallId::of(&[b"put"]);
    let req = Owner.request(
        &gate,
        id,
        secret_verbs::PUT,
        args_frame(&put_args()),
        at(2000),
    );
    let (_, receipt) = done(gate.call(req.clone(), at(2000)));
    let owner = gate
        .keystore
        .public(&gate.signing_key.expect("owner key"))
        .unwrap();
    let nonce = core_grant::replay::nonce_key(owner.id(), id.0);
    assert!(gate.store.snapshot().get(&nonce).is_some());
    assert!(receipt.changed.contains(&nonce));

    // A restored copy has the spent nonce but no kept-call answer.
    set_up(
        &mut gate,
        Batch::new().delete(RowKey::by_id(crate::kinds::TABLE_CALL, id.0)),
        2100,
    );
    let custody = |gate: &Gate| gate.store.snapshot().scan(&TABLE_CUSTODY, b"").len();
    let before = custody(&gate);
    assert_eq!(
        refused(gate.call(req, at(2000))).0.word,
        core_grant::words::NONCE_SPENT
    );
    assert_eq!(custody(&gate), before);
}

fn ended(state: EndState) -> Gate {
    let mut gate = open();
    let end = VaultEnd {
        act: if state == EndState::Erased {
            EndAct::Erase
        } else {
            EndAct::Delete
        },
        state,
        wait_ends: Moment(0),
        objections: BTreeSet::new(),
    };
    let row = core_rows::store::Draft::in_form(
        RowKey::new(TABLE_END, b"vault".to_vec()),
        KIND_END,
        vault_place(),
        &end,
    )
    .unwrap();
    set_up(&mut gate, Batch::new().put(row), 2000);
    gate
}

fn check_end(gate: &mut Gate, word: Name, returns: Name) {
    let seq = gate.seq();
    let (why, receipt) = refused(put(gate, 2100));
    assert_eq!((why.word, receipt), (word, None));
    let (why, receipt) =
        refused(Owner.call(gate, "return", RETURN_DELETED, args_frame(&()), at(2200)));
    assert_eq!((why.word, receipt), (returns, None));
    assert_eq!(gate.seq(), seq);
}

#[test]
fn no_act_is_admitted_when_the_vaults_end_row_does_not_read() {
    let mut gate = open();
    let bad = core_rows::store::Draft::of(
        RowKey::new(TABLE_END, b"vault".to_vec()),
        KIND_END,
        vault_place(),
        &"not an end row",
    );
    set_up(&mut gate, Batch::new().put(bad), 2000);
    check_end(
        &mut gate,
        core_vault::words::END_UNREADABLE,
        core_vault::words::END_UNREADABLE,
    );
}

#[test]
fn no_act_is_admitted_in_a_deleted_vault_but_the_verb_that_returns_it() {
    // The return name reaches verb lookup. It has no registered body yet.
    check_end(
        &mut ended(EndState::Deleted),
        core_vault::words::DELETED,
        crate::words::NO_SUCH_VERB,
    );
    for state in [EndState::Gone, EndState::Erased] {
        check_end(
            &mut ended(state),
            core_vault::words::DELETED,
            core_vault::words::DELETED,
        );
    }
}

#[test]
fn va13_a_deleted_vault_admits_the_verb_that_returns_it_and_no_other() {
    let mut gate = ended(EndState::Deleted);
    check_end(
        &mut gate,
        core_vault::words::DELETED,
        crate::words::NO_SUCH_VERB,
    );
    let restore = end::return_deleted(&gate.store.snapshot()).expect("backup retained");
    set_up(&mut gate, restore, 2300);
    done(put(&mut gate, 2400));

    let mut gone = ended(EndState::Gone);
    check_end(
        &mut gone,
        core_vault::words::DELETED,
        core_vault::words::DELETED,
    );
    assert!(end::return_deleted(&gone.store.snapshot()).is_err());
}
