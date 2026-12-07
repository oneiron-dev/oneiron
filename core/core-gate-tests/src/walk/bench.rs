//! The bench of the walk: a vault made and opened through `Gate::open` in a temporary folder, a
//! host that proves the caller against the Gate's challenge, and the readers of answers.
//!
//! Nothing here writes a row by hand. The bench READS what landed (the snapshot, the folded state)
//! to check it. The Owner of start A is proved as a host outside the crate proves him: the Gate
//! signs its own challenge with the key `open` made (`Gate::present_signing_key`, gate-j1-12).
//! A key of another device is that device's own keystore (`Device`, another machine's Gate). One
//! key is still reached inside the Gate's keystore: a recovery root `open` made there (2.9), which
//! a host would hold in its recovery box (see `NOTES-JOIN-A.md`).

use crate::kinds::TABLE_RECEIPT;
use crate::open::{OpenArgs, OpenRequest, Start, StoreAt};
use crate::types::{CallAnswer, CallId, CallReq, Ports, Receipt, Times};
use crate::{Gate, HeldId};
use core_base::fingerprint::{Id, Purpose};
use core_pack_api::ActInput;
use core_people::{PersonId, Presented};
use core_base::register::{Name, Refusal};
use core_rows::scope::{Moment, Place};
use core_secret::{KeyHandle, Keystore};
use core_rows::store::View;
use serde::Serialize;
use serde::de::DeserializeOwned;
use std::path::PathBuf;

pub(super) const P: Purpose = Purpose::new("test.gate.walk");

pub(super) fn id(s: &str) -> Id {
    Id::of(P, &[s.as_bytes()])
}

/// The two clocks at one moment.
pub(super) fn at(ms: u64) -> Times {
    Times { recording: Moment(ms), authority: Moment(ms) }
}

/// The place of the vault's own rows (the first commit's, the rooting's): Vault's log place.
pub(super) fn vault_place() -> Place {
    crate::open::vault_place()
}

/// A world of the vault for content. No notion makes worlds (gate-g6-4); any id names one.
pub(super) fn home() -> Place {
    Place::whole_world(id("home world"))
}

pub(super) fn encode<T: Serialize>(v: &T) -> Vec<u8> {
    postcard::to_allocvec(v).expect("a test value encodes")
}

pub(super) fn decode<T: DeserializeOwned>(bytes: &[u8]) -> T {
    match postcard::from_bytes(bytes) {
        Ok(v) => v,
        Err(e) => panic!("the output decodes: {e}"),
    }
}

// ---------------------------------------------------------------------------------------------
// Folders and `open`
// ---------------------------------------------------------------------------------------------

/// The folders of one machine: its store and its keystore, in one temporary directory.
pub(super) struct Folders {
    dir: tempfile::TempDir,
}

impl Folders {
    pub(super) fn new() -> Folders {
        Folders { dir: tempfile::tempdir().expect("a temporary folder") }
    }
    pub(super) fn store(&self) -> PathBuf {
        self.dir.path().join("vault")
    }
    pub(super) fn keys(&self) -> PathBuf {
        self.dir.path().join("keys")
    }
}

pub(super) fn args(store: StoreAt, keystore: Keystore, start: Start, t: Times) -> OpenArgs {
    OpenArgs {
        store,
        keystore,
        compiled: Vec::new(),
        bodies: Vec::new(),
        ports: Ports::default(),
        start,
        first_person: "Ann".to_string(),
        times: t,
    }
}

pub(super) fn opened(r: Result<Gate, Refusal>) -> Gate {
    match r {
        Ok(gate) => gate,
        Err(refusal) => panic!("the vault opens: {refusal}"),
    }
}

/// `open` on the machine's folders, with the start given (used only when the store is empty).
pub(super) fn open_in(f: &Folders, start: Start, t: Times) -> Result<Gate, Refusal> {
    let ks = Keystore::open(&f.keys())?;
    Gate::open(args(StoreAt::Folder(f.store()), ks, start, t))
}

/// `open` with the arguments a host would hand, changed by `with`.
pub(super) fn open_with(f: &Folders, start: Start, t: Times, with: impl FnOnce(&mut OpenArgs)) -> Result<Gate, Refusal> {
    let ks = Keystore::open(&f.keys())?;
    let mut a = args(StoreAt::Folder(f.store()), ks, start, t);
    with(&mut a);
    Gate::open(a)
}

/// `open` with the values `OpenArgs` lacks (`OpenRequest`: the first person's kind, a host key, a
/// recovery root), changed by `with`.
pub(super) fn open_request_in(f: &Folders, start: Start, t: Times, with: impl FnOnce(OpenRequest) -> OpenRequest) -> Result<Gate, Refusal> {
    let ks = Keystore::open(&f.keys())?;
    Gate::open_request(with(OpenRequest::from(args(StoreAt::Folder(f.store()), ks, start, t))))
}

/// A vault of start A, made in a folder.
pub(super) fn start_a(f: &Folders) -> Gate {
    opened(open_in(f, Start::OwnersKey, at(1_000)))
}

// ---------------------------------------------------------------------------------------------
// The caller and the call
// ---------------------------------------------------------------------------------------------

/// Who calls, and how the host proves it.
#[derive(Clone, Copy, Debug)]
pub(super) enum Caller {
    /// The key this machine signs with (the Owner's in start A), signing the challenge through
    /// the Gate's public `present_signing_key`.
    Owner,
    /// A key the Gate's keystore holds, signing the challenge (a recovery root `open` made here).
    Key(KeyHandle),
    /// A sign-in our host vouches for (start B).
    SignIn(PersonId),
    /// The one owner of a vault with no root (start C).
    OneMachine,
}

/// The key this machine signs with: the owner's in start A.
pub(super) fn owner(gate: &Gate) -> Caller {
    assert!(gate.signing_key.is_some(), "this machine holds the key that roots the vault");
    Caller::Owner
}

pub(super) fn first_person(gate: &Gate) -> PersonId {
    gate.folded.people.first_person().expect("the first commit wrote a first person")
}

/// What the host presents for `call` at `t`.
pub(super) fn presented(gate: &Gate, caller: Caller, call: CallId, t: Times) -> Presented {
    let challenge = gate.challenge_for(call, t);
    match caller {
        Caller::Owner => gate.present_signing_key(call, t).expect("this machine keeps the key that signs for the Owner"),
        Caller::Key(key) => Presented::Key {
            key: gate.keystore.public(&key).expect("the caller's key is held here"),
            signature: gate
                .keystore
                .sign(&key, core_people::proof::PURPOSE_CALLER_PROOF, &challenge.message())
                .expect("the caller's key signs"),
        },
        Caller::SignIn(person) => {
            let host = gate.signing_key.expect("our host's key is kept here");
            Presented::SignIn {
                person,
                vouch: gate
                    .keystore
                    .sign(&host, core_people::proof::PURPOSE_SIGN_IN_VOUCH, &challenge.sign_in_message(person))
                    .expect("our host's key vouches"),
            }
        }
        Caller::OneMachine => Presented::OneMachine,
    }
}

/// The frame around a verb's own form, with the place in the frame.
pub(super) fn frame<T: Serialize>(form: &T, place: Option<Place>) -> Vec<u8> {
    ActInput { place, args: encode(form), ..ActInput::default() }.encode()
}

/// A request as a host makes it: the call id from `name`, the proof for `caller`.
pub(super) fn req(gate: &Gate, caller: Caller, name: &str, verb: &str, input: Vec<u8>, place: Place, t: Times) -> CallReq {
    let call = CallId::of(&[name.as_bytes()]);
    CallReq { call, verb: Name::parse(verb).expect("a verb name"), input, presented: presented(gate, caller, call, t), for_whom: None, place }
}

/// The input frame of `verb` as its declaration reads it: the place in the frame only for a verb
/// that reads its place from the input (`PlaceFrom::Input`); a host knows this from the table of
/// verbs (`pack.list_verbs`).
pub(super) fn framed<T: Serialize>(gate: &Gate, verb: &str, form: &T, place: Place) -> Vec<u8> {
    let name = Name::parse(verb).expect("a verb name");
    let from_input = gate.tables.verbs.get(&name).is_some_and(|e| e.decl.place == core_pack_api::PlaceFrom::Input);
    frame(form, from_input.then_some(place))
}

/// One call whose frame carries `args` as they are (a form with canonical bytes of its own, such
/// as a pack's declaration for `pack.install`).
pub(super) fn call_raw(gate: &mut Gate, caller: Caller, name: &str, verb: &str, args: Vec<u8>, place: Place, t: Times) -> CallAnswer {
    let n = Name::parse(verb).expect("a verb name");
    let from_input = gate.tables.verbs.get(&n).is_some_and(|e| e.decl.place == core_pack_api::PlaceFrom::Input);
    let input = ActInput { place: from_input.then_some(place), args, ..ActInput::default() }.encode();
    let r = req(gate, caller, name, verb, input, place, t);
    gate.call(r, t)
}

/// One call through `Gate::call` at `place`.
pub(super) fn call<T: Serialize>(gate: &mut Gate, caller: Caller, name: &str, verb: &str, form: &T, place: Place, t: Times) -> CallAnswer {
    let input = framed(gate, verb, form, place);
    let r = req(gate, caller, name, verb, input, place, t);
    gate.call(r, t)
}

/// A device of someone's own, outside the Gate: its own keystore and one key.
pub(super) struct Device {
    pub keys: Keystore,
    pub key: KeyHandle,
}

impl Device {
    pub(super) fn new() -> Device {
        let mut keys = Keystore::in_memory();
        let key = keys.generate();
        Device { keys, key }
    }
}

/// One call whose proof the device's own key signs.
pub(super) fn call_from_device<T: Serialize>(gate: &mut Gate, device: &Device, name: &str, verb: &str, form: &T, place: Place, t: Times) -> CallAnswer {
    call_signed(gate, &device.keys, &device.key, name, verb, form, place, t)
}

/// One call whose proof a key of another keystore signs (another machine's, a device's).
#[allow(clippy::too_many_arguments)]
pub(super) fn call_signed<T: Serialize>(gate: &mut Gate, keys: &Keystore, key: &KeyHandle, name: &str, verb: &str, form: &T, place: Place, t: Times) -> CallAnswer {
    let call = CallId::of(&[name.as_bytes()]);
    let presented = Presented::Key {
        key: keys.public(key).expect("the caller's key"),
        signature: keys
            .sign(key, core_people::proof::PURPOSE_CALLER_PROOF, &gate.challenge_for(call, t).message())
            .expect("the caller's key signs"),
    };
    let input = framed(gate, verb, form, place);
    let r = CallReq { call, verb: Name::parse(verb).expect("a verb name"), input, presented, for_whom: None, place };
    gate.call(r, t)
}

/// The frames the Gate asked `device` to sign for the call `name`, read as that device's own: its key proves the
/// readout over the challenge of the call at `t` (the readout is the asking seat's alone).
pub(super) fn frames_for_device(gate: &Gate, device: &Device, name: &str, t: Times) -> Vec<core_vault::ActBody> {
    let call = CallId::of(&[name.as_bytes()]);
    let presented = Presented::Key {
        key: device.keys.public(&device.key).expect("the device's key"),
        signature: device.keys.sign(&device.key, core_people::proof::PURPOSE_CALLER_PROOF, &gate.challenge_for(call, t).message()).expect("the device's key signs"),
    };
    gate.acts_to_sign(call, &presented, t)
}

/// What an answer is, read in one word (a trait: the answer's type is the Gate's).
pub(super) trait AnswerIs {
    fn is_done(&self) -> bool;
    fn is_refused(&self) -> bool;
}

impl AnswerIs for CallAnswer {
    fn is_done(&self) -> bool {
        matches!(self, CallAnswer::Done { .. })
    }
    fn is_refused(&self) -> bool {
        matches!(self, CallAnswer::Refused { .. })
    }
}

pub(super) fn done(answer: CallAnswer) -> (Vec<u8>, Receipt) {
    match answer {
        CallAnswer::Done { output, receipt } => (output, receipt),
        other => panic!("the act was not applied: {other:?}"),
    }
}

pub(super) fn done_as<T: DeserializeOwned>(answer: CallAnswer) -> T {
    decode(&done(answer).0)
}

pub(super) fn refused(answer: CallAnswer) -> (Refusal, Option<Receipt>) {
    match answer {
        CallAnswer::Refused { refusal, receipt } => (refusal, receipt),
        other => panic!("the act was not refused: {other:?}"),
    }
}

pub(super) fn word(answer: CallAnswer) -> Name {
    refused(answer).0.word
}

pub(super) fn held(answer: CallAnswer) -> (HeldId, Receipt) {
    match answer {
        CallAnswer::Held { held, receipt } => (held, receipt),
        other => panic!("the act was not held: {other:?}"),
    }
}

/// Every receipt of the travelling kind the store holds, each joined with its lines (card T21: a receipt is a head and
/// lines; the stored head names no changed row).
pub(super) fn receipts(gate: &Gate) -> Vec<Receipt> {
    let view = gate.store.snapshot();
    view.scan(&TABLE_RECEIPT, b"").into_iter().filter_map(|(_, row)| row.read_in_form::<Receipt>().ok()).filter_map(|head| crate::commit::read_receipt(&view, &head.id)).collect()
}

// ---------------------------------------------------------------------------------------------
// Check-in, through its verbs
// ---------------------------------------------------------------------------------------------

/// Check-in's forms of `checkin.open_asks` and `checkin.answer`: part B's own (public since J1;
/// the walk had written them again in the same layout while they were private).
pub(super) use crate::core_body::part_b::checkin::{AnswerArgs, OpenAskSeen};

pub(super) fn open_asks(gate: &mut Gate, caller: Caller, name: &str, t: Times) -> Vec<OpenAskSeen> {
    done_as(call(gate, caller, name, "checkin.open_asks", &(), vault_place(), t))
}

/// The answer `reply` to one open ask, confirmed by hand.
pub(super) fn answer(gate: &mut Gate, caller: Caller, name: &str, ask: &OpenAskSeen, reply: core_checkin::Reply, t: Times) -> CallAnswer {
    let a = AnswerArgs { ask: ask.ask, reply, proof: core_checkin::ProofKind::ConfirmByHand, effect: ask.effect };
    call(gate, caller, name, "checkin.answer", &a, vault_place(), t)
}

/// THE confirm of an Owner's own guarded act (card T10: "the Owner's own act is held for one confirm on the Owner's own
/// proof"), the one helper of every bench of this crate: a go by hand through `checkin.answer` for exactly the held
/// act's effect at `t`, then ticks a moment later whose budget is one step each, until one resumes the act (owed work
/// of an earlier family, a table of verbs to build again, goes first; nothing else is run). `answer_as_owner` makes
/// the Owner's call of `checkin.answer` with the arguments it is handed, since each bench proves its Owner in its own
/// way. Gives the report of the tick that resumed the act: the act's receipt is in `receipts`, or the word it ended
/// with at its write is in `refused`.
pub(crate) fn confirm_held(gate: &mut Gate, held: &HeldId, t: Times, answer_as_owner: impl FnOnce(&mut Gate, &AnswerArgs, Times) -> CallAnswer) -> crate::tick::TickReport {
    let (row, _) = crate::call::read_held(&gate.store.snapshot(), held).expect("the held act is a row");
    let a = AnswerArgs { ask: row.ask, reply: core_checkin::Reply::ApproveOnce, proof: core_checkin::ProofKind::ConfirmByHand, effect: row.effect };
    done(answer_as_owner(gate, &a, t));
    let after = Times { recording: Moment(t.recording.0 + 1), authority: Moment(t.authority.0 + 1) };
    for _ in 0..8 {
        let report = gate.tick(after, crate::tick::TickBudget { max_steps: 1 });
        if !report.refused.is_empty() || crate::call::read_held(&gate.store.snapshot(), held).is_none() {
            return report;
        }
    }
    panic!("eight ticks of one step did not resume the confirmed act");
}

/// [`confirm_held`] by the walk's Owner, for an act that is then applied. The tick's report.
pub(super) fn confirm_own(gate: &mut Gate, caller: Caller, name: &str, held: &HeldId, t: Times) -> crate::tick::TickReport {
    let report = confirm_held(gate, held, t, |gate, a, t| call(gate, caller, name, "checkin.answer", a, vault_place(), t));
    assert!(report.refused.is_empty(), "{:?}", report.refused);
    report
}

/// Ticks until nothing is drained (at most `max`, one millisecond apart), so a later one-step tick
/// does only what the test means.
pub(super) fn tick_quiet(gate: &mut Gate, from: u64, max: u64) {
    for n in 0..max {
        let report = gate.tick(at(from + n), crate::tick::TickBudget::default());
        assert!(report.refused.is_empty(), "{:?}", report.refused);
        if report.drained == 0 {
            return;
        }
    }
}
