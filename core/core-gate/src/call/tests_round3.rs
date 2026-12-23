//! Tests of the call in the Gate's third round, each beside the code it proves: the door of a
//! secret's value (card T27) and the repeat of a call (SC17).

use super::*;
use crate::core_body::part_b::secret as secret_verbs;
use crate::open::{OpenArgs, Start, StoreAt};
use crate::types::{CallAnswer, CallId, CallReq, Ports};
use core_rows::scope::Moment;
use core_secret::broker::{Binding, Destination, Placement};
use core_secret::custody::TABLE_CUSTODY;
use serde::Serialize;

/// Not a real key: 40 bytes that no row, input or answer may hold.
const VALUE: &[u8] = b"round-three-test-value-0123456789abcdefgh";
const NEXT_VALUE: &[u8] = b"round-three-next-value-0123456789abcdefg";

fn at(ms: u64) -> Times {
    Times {
        recording: Moment(ms),
        authority: Moment(ms),
    }
}

fn place() -> Place {
    core_vault::log::log_place()
}

fn frame<T: Serialize>(args: &T) -> Vec<u8> {
    core_pack_api::ActInput {
        args: postcard::to_allocvec(args).expect("plain data encodes"),
        ..Default::default()
    }
    .encode()
}

fn contains(hay: &[u8], needle: &[u8]) -> bool {
    hay.windows(needle.len()).any(|w| w == needle)
}

fn open() -> Gate {
    Gate::open(OpenArgs {
        store: StoreAt::InMemory,
        keystore: core_secret::Keystore::in_memory(),
        compiled: Vec::new(),
        bodies: Vec::new(),
        ports: Ports::default(),
        start: Start::OwnersKey,
        first_person: "Ann".into(),
        times: at(1_000),
    })
    .expect("a vault of start A")
}

/// The Owner's call, proved by the key this machine signs with.
fn call<T: Serialize>(gate: &mut Gate, name: &str, verb: Name, args: &T, t: Times) -> CallAnswer {
    let call = CallId::of(&[name.as_bytes()]);
    let presented = gate
        .present_signing_key(call, t)
        .expect("the Owner's key is on this machine");
    gate.call(
        CallReq {
            call,
            verb,
            input: frame(args),
            presented,
            for_whom: None,
            place: place(),
        },
        t,
    )
}

fn output(answer: CallAnswer) -> Vec<u8> {
    match answer {
        CallAnswer::Done { output, .. } => output,
        other => panic!("the act was not applied: {other:?}"),
    }
}

/// A commit of rows a test sets up, outside any act.
fn set_up(gate: &mut Gate, batch: Batch, t: Times) {
    let actor = Holder::machine(gate.machine);
    let plan = CommitPlan {
        header: ActHeader {
            call: CallId::of(&[b"set up", &t.recording.0.to_le_bytes()]),
            verb: Name::new("test.set_up"),
            actor,
            for_whom: actor,
            place: place(),
            under: Vec::new(),
            origin: Origin::Host,
            proved: None,
        },
        end: ReceiptEnd::Applied,
        word: None,
        batch,
        arrived: Vec::new(),
        acts: Vec::new(),
        clear: Vec::new(),
        keep_answer: None,
    };
    commit::commit_at(gate, plan, t).expect("the set-up rows land");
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

/// SC17 at the repeat of a call (GA-3): the first answer is given again while the caller may read,
/// now, every row the act's view served; when one of them is gone the answer is withheld whole,
/// and the repeat still writes nothing and names the first receipt.
/// Old fix GA10: a repeated answer is given under the reader's authority as it stands now, and withheld whole when a row it was made from is no longer theirs to read. Old fix GA30: an earlier answer is used again only while what it was checked against still holds.
#[test]
fn sc17_a_repeat_gives_the_kept_answer_only_while_the_caller_may_read_the_rows_it_was_made_from() {
    let mut gate = open();
    let put: secret_verbs::PutDone = postcard::from_bytes(&output(call(
        &mut gate,
        "put",
        secret_verbs::PUT,
        &put_args(),
        at(2_000),
    )))
    .expect("the put's answer");
    let rotate = secret_verbs::RotateArgs {
        secret: put.secret,
        value: NEXT_VALUE.to_vec(),
    };
    let first = output(call(
        &mut gate,
        "rotate",
        secret_verbs::ROTATE,
        &rotate,
        at(3_000),
    ));
    assert!(!first.is_empty(), "a rotation answers its receipt");
    let key = RowKey::by_id(TABLE_CUSTODY, put.secret.0);
    let recorded = read_measurement(&gate.store.snapshot(), &CallId::of(&[b"rotate"]))
        .expect("the act recorded the rows its view served");
    assert!(recorded.served.contains(&key), "{:?}", recorded.served);

    let seq = gate.store.snapshot().seq();
    assert_eq!(
        output(call(
            &mut gate,
            "rotate",
            secret_verbs::ROTATE,
            &rotate,
            at(3_100)
        )),
        first,
        "the row still reads: the first answer"
    );
    assert_eq!(gate.store.snapshot().seq(), seq, "a repeat writes nothing");

    // The row the answer was made from leaves the vault.
    set_up(&mut gate, Batch::new().delete(key), at(3_200));
    let seq = gate.store.snapshot().seq();
    match call(
        &mut gate,
        "rotate",
        secret_verbs::ROTATE,
        &rotate,
        at(3_300),
    ) {
        CallAnswer::Done { output, receipt } => {
            assert!(output.is_empty(), "the kept answer is withheld whole");
            assert_eq!(receipt.verb, secret_verbs::ROTATE);
        }
        other => panic!("a repeat of an applied act: {other:?}"),
    }
    assert_eq!(
        gate.store.snapshot().seq(),
        seq,
        "a withheld repeat writes nothing"
    );
}

/// GR11, the replay window: the nonce of the caller's proof is spent by Grant's planner in the
/// commit that admits the act, as a row of that commit; the same proof presented for the same
/// request when no key of the call answers for it is refused with Grant's word and applies nothing.
#[test]
fn gr11_the_nonce_of_the_callers_proof_is_spent_in_the_admitting_commit_and_a_replay_is_refused() {
    let mut gate = open();
    let id = CallId::of(&[b"put"]);
    let receipt = match call(&mut gate, "put", secret_verbs::PUT, &put_args(), at(2_000)) {
        CallAnswer::Done { receipt, .. } => receipt,
        other => panic!("the put is applied: {other:?}"),
    };
    let owner = gate
        .keystore
        .public(
            &gate
                .signing_key
                .expect("start A signs with the Owner's key"),
        )
        .expect("its public key");
    let nonce = core_grant::replay::nonce_key(owner.id(), id.0);
    assert!(
        gate.store.snapshot().get(&nonce).is_some(),
        "the spent nonce is a row"
    );
    assert!(
        receipt.changed.contains(&nonce),
        "written by the act's own commit: {:?}",
        receipt.changed
    );

    // The key of the call is gone (a copy brought back without it): GA-3 does not answer, Grant's row does.
    set_up(
        &mut gate,
        Batch::new().delete(RowKey::by_id(crate::kinds::TABLE_CALL, id.0)),
        at(2_100),
    );
    let custody = gate.store.snapshot().scan(&TABLE_CUSTODY, b"").len();
    match call(&mut gate, "put", secret_verbs::PUT, &put_args(), at(2_000)) {
        CallAnswer::Refused { refusal, .. } => {
            assert_eq!(refusal.word, core_grant::words::NONCE_SPENT)
        }
        other => panic!("a replayed proof is refused: {other:?}"),
    }
    assert_eq!(
        gate.store.snapshot().scan(&TABLE_CUSTODY, b"").len(),
        custody,
        "the replay kept no second value"
    );
}

// Guards against acts landing in a vault whose end row does not read.
#[test]
fn no_act_is_admitted_when_the_vaults_end_row_does_not_read() {
    let mut gate = open();
    let end = RowKey {
        table: core_vault::end::TABLE_END,
        key: b"vault".to_vec(),
    };
    set_up(
        &mut gate,
        Batch::new().put(core_rows::store::Draft::of(
            end,
            core_vault::end::KIND_END,
            place(),
            &"not an end row",
        )),
        at(2_000),
    );
    let seq = gate.store.snapshot().seq();
    match call(&mut gate, "put", secret_verbs::PUT, &put_args(), at(2_100)) {
        CallAnswer::Refused { refusal, receipt } => {
            assert_eq!(refusal.word, core_vault::words::END_UNREADABLE);
            assert!(receipt.is_none());
        }
        other => panic!("the vault serves nothing: {other:?}"),
    }
    assert_eq!(gate.store.snapshot().seq(), seq, "nothing is written");
}

// Guards against ordinary verbs landing in a deleted vault that should serve nothing.
#[test]
fn no_act_is_admitted_in_a_deleted_vault_but_the_verb_that_returns_it() {
    use core_vault::end::{EndAct, KIND_END, TABLE_END, VaultEnd};
    use core_vault::life::EndState;
    let ended = |state: EndState| {
        let mut gate = open();
        let end = VaultEnd {
            act: EndAct::Delete,
            state,
            wait_ends: Moment(0),
            objections: BTreeSet::new(),
        };
        let row = core_rows::store::Draft::in_form(
            RowKey {
                table: TABLE_END,
                key: b"vault".to_vec(),
            },
            KIND_END,
            place(),
            &end,
        )
        .expect("the end row has a stored form");
        set_up(&mut gate, Batch::new().put(row), at(2_000));
        gate
    };
    let says_deleted = |answer: &CallAnswer| matches!(answer, CallAnswer::Refused { refusal, receipt: None } if refusal.word == core_vault::words::DELETED);
    let mut deleted = ended(EndState::Deleted);
    let seq = deleted.store.snapshot().seq();
    assert!(
        says_deleted(&call(
            &mut deleted,
            "put",
            secret_verbs::PUT,
            &put_args(),
            at(2_100)
        )),
        "a verb of a deleted vault is refused"
    );
    assert_eq!(deleted.store.snapshot().seq(), seq, "nothing is written");
    let returned = call(&mut deleted, "return", RETURN_DELETED, &(), at(2_200));
    assert!(
        !says_deleted(&returned),
        "the return passes the vault's end: {returned:?}"
    );
    let mut gone = ended(EndState::Gone);
    assert!(
        says_deleted(&call(&mut gone, "return", RETURN_DELETED, &(), at(2_200))),
        "a vault that is gone is returned by nothing"
    );
}

// Guards against the owner being locked out of restoring a merely deleted vault forever.
#[test]
fn va13_a_deleted_vault_admits_the_verb_that_returns_it_and_no_other() {
    use core_vault::end::{EndAct, KIND_END, TABLE_END, VaultEnd};
    use core_vault::life::EndState;
    let ended = |state: EndState| {
        let mut gate = open();
        let end = VaultEnd {
            act: EndAct::Delete,
            state,
            wait_ends: Moment(0),
            objections: std::collections::BTreeSet::new(),
        };
        let row = core_rows::store::Draft::in_form(
            core_rows::store::RowKey {
                table: TABLE_END,
                key: b"vault".to_vec(),
            },
            KIND_END,
            place(),
            &end,
        )
        .expect("the end row has a stored form");
        set_up(&mut gate, Batch::new().put(row), at(2_000));
        gate
    };
    let says_deleted = |answer: &CallAnswer| matches!(answer, CallAnswer::Refused { refusal, receipt: None } if refusal.word == core_vault::words::DELETED);
    let mut deleted = ended(EndState::Deleted);
    let seq = deleted.store.snapshot().seq();
    assert!(
        says_deleted(&call(
            &mut deleted,
            "put",
            secret_verbs::PUT,
            &put_args(),
            at(2_100)
        )),
        "a verb of a deleted vault is refused"
    );
    assert_eq!(deleted.store.snapshot().seq(), seq, "nothing is written");
    let returned = call(&mut deleted, "return", RETURN_DELETED, &(), at(2_200));
    assert!(
        !says_deleted(&returned),
        "the return passes the vault's end: {returned:?}"
    );
    let mut gone = ended(EndState::Gone);
    assert!(
        says_deleted(&call(&mut gone, "return", RETURN_DELETED, &(), at(2_200))),
        "a vault that is gone is returned by nothing"
    );
}
