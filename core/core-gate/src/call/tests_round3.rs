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
    Times { recording: Moment(ms), authority: Moment(ms) }
}

fn place() -> Place {
    core_vault::log::log_place()
}

fn frame<T: Serialize>(args: &T) -> Vec<u8> {
    core_pack_api::ActInput { args: postcard::to_allocvec(args).expect("plain data encodes"), ..Default::default() }.encode()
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
    let presented = gate.present_signing_key(call, t).expect("the Owner's key is on this machine");
    gate.call(CallReq { call, verb, input: frame(args), presented, for_whom: None, place: place() }, t)
}

fn output(answer: CallAnswer) -> Vec<u8> {
    match answer {
        CallAnswer::Done { output, .. } => output,
        other => panic!("the act was not applied: {other:?}"),
    }
}

fn put_args() -> secret_verbs::PutArgs {
    let binding = Binding {
        account: Id::of(crate::judge::PURPOSE_EFFECT, &[b"account"]),
        destination: Destination { host: "api.example.com".into(), subdomains: false },
        purpose: Name::new("test.purpose"),
    };
    secret_verbs::PutArgs { bindings: vec![binding], placement: Placement::BearerHeader, paid: false, value: VALUE.to_vec() }
}

/// Card T27, "a value never rides in an act": the door hands a put's bytes to Secret as a pending
/// deposit, and from there the act's input names the deposit and holds no byte of the value; the
/// row the put writes is the deposit's.
#[test]
fn t27_a_puts_bytes_are_deposited_at_the_door_and_the_act_carries_the_handle() {
    let mut gate = open();
    let mut input = frame(&put_args());
    assert!(contains(&input, VALUE), "the caller sends the bytes");
    hands::deposit_at_the_door(&mut gate, &secret_verbs::PUT, &mut input).expect("Secret takes the deposit");
    assert!(!contains(&input, VALUE), "after the door the input holds no byte of the value");
    let handle = hands::deposit_named_by(&secret_verbs::PUT, &input).expect("the input names the deposit");
    assert!(gate.keystore.pending_deposits().iter().any(|d| d.handle == handle), "the deposit is pending in the keystore");

    // A verb that carries no value passes the door unchanged.
    let mut other = frame(&secret_verbs::SecretArgs { secret: handle.secret_of_put() });
    let before = other.clone();
    hands::deposit_at_the_door(&mut gate, &secret_verbs::ERASE, &mut other).expect("no deposit");
    assert_eq!(other, before);

    // Through the whole call: the custody row is there and holds the value only sealed.
    let put: secret_verbs::PutDone = postcard::from_bytes(&output(call(&mut gate, "put", secret_verbs::PUT, &put_args(), at(2_000)))).expect("the put's answer");
    let row = gate.store.snapshot().get(&RowKey::by_id(TABLE_CUSTODY, put.secret.0)).expect("the custody row");
    assert!(secret_verbs::custody_record_of(&row).is_some(), "Secret's reader reads the row");
    assert!(!contains(&row.body, VALUE));
}

/// SC17 at the repeat of a call (GA-3): the first answer is given again while the caller may read,
/// now, every row the act's view served; when one of them is gone the answer is withheld whole,
/// and the repeat still writes nothing and names the first receipt.
#[test]
fn sc17_a_repeat_gives_the_kept_answer_only_while_the_caller_may_read_the_rows_it_was_made_from() {
    let mut gate = open();
    let put: secret_verbs::PutDone = postcard::from_bytes(&output(call(&mut gate, "put", secret_verbs::PUT, &put_args(), at(2_000)))).expect("the put's answer");
    let rotate = secret_verbs::RotateArgs { secret: put.secret, value: NEXT_VALUE.to_vec() };
    let first = output(call(&mut gate, "rotate", secret_verbs::ROTATE, &rotate, at(3_000)));
    assert!(!first.is_empty(), "a rotation answers its receipt");
    let key = RowKey::by_id(TABLE_CUSTODY, put.secret.0);
    let recorded = read_measurement(&gate.store.snapshot(), &CallId::of(&[b"rotate"])).expect("the act recorded the rows its view served");
    assert!(recorded.served.contains(&key), "{:?}", recorded.served);

    let seq = gate.store.snapshot().seq();
    assert_eq!(output(call(&mut gate, "rotate", secret_verbs::ROTATE, &rotate, at(3_100))), first, "the row still reads: the first answer");
    assert_eq!(gate.store.snapshot().seq(), seq, "a repeat writes nothing");

    // The row the answer was made from leaves the vault.
    let actor = Holder::machine(gate.machine);
    let plan = CommitPlan {
        header: ActHeader { call: CallId::of(&[b"set up"]), verb: Name::new("test.set_up"), actor, for_whom: actor, place: place(), under: Vec::new(), origin: Origin::Host },
        end: ReceiptEnd::Applied,
        word: None,
        batch: Batch::new().delete(key),
        arrived: Vec::new(),
        acts: Vec::new(),
        clear: Vec::new(),
        keep_answer: None,
    };
    commit::commit_at(&mut gate, plan, at(3_200)).expect("the row is removed");
    let seq = gate.store.snapshot().seq();
    match call(&mut gate, "rotate", secret_verbs::ROTATE, &rotate, at(3_300)) {
        CallAnswer::Done { output, receipt } => {
            assert!(output.is_empty(), "the kept answer is withheld whole");
            assert_eq!(receipt.verb, secret_verbs::ROTATE);
        }
        other => panic!("a repeat of an applied act: {other:?}"),
    }
    assert_eq!(gate.store.snapshot().seq(), seq, "a withheld repeat writes nothing");
}
