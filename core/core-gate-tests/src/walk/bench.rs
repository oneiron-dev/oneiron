//! The walk proves calls as an external host would. A recovery root lives in the Gate's
//! keystore here instead of a host recovery box (NOTES-JOIN-A.md, 2.9).

pub(super) use crate::laboratory::{at, done, done_as, encode, held};
use crate::laboratory::{frame_on, key_proof};
pub(super) use crate::open::vault_place;
use crate::kinds::TABLE_RECEIPT;
use crate::open::{OpenArgs, Start, StoreAt};
use crate::types::{CallAnswer, CallId, CallReq, Receipt, Times};
use crate::{Gate, HeldId};
use core_base::fingerprint::{Id, Purpose};
use core_pack_api::ActInput;
use core_people::{PersonId, Presented};
use core_base::register::{Name, Refusal};
use core_rows::scope::{Moment, Place};
use core_secret::{KeyHandle, Keystore};
use core_rows::store::View;
use serde::Serialize;
use std::path::PathBuf;

pub(super) const P: Purpose = Purpose::new("test.gate.walk");

pub(super) fn id(s: &str) -> Id {
    Id::of(P, &[s.as_bytes()])
}

/// A world of the vault for content. No notion makes worlds (gate-g6-4); any id names one.
pub(super) fn home() -> Place {
    Place::whole_world(id("home world"))
}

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
    OpenArgs::new(store, keystore, t).start(start).first_person("Ann")
}

pub(super) fn opened(r: Result<Gate, Refusal>) -> Gate {
    r.unwrap_or_else(|refusal| panic!("the vault opens: {refusal}"))
}

/// `open` on the machine's folders, with the start given (used only when the store is empty).
pub(super) fn open_in(f: &Folders, start: Start, t: Times) -> Result<Gate, Refusal> {
    open_with(f, start, t, |_| {})
}

/// `open` with the arguments a host would hand, changed by `with`.
pub(super) fn open_with(f: &Folders, start: Start, t: Times, with: impl FnOnce(&mut OpenArgs)) -> Result<Gate, Refusal> {
    let ks = Keystore::open(&f.keys())?;
    let mut a = args(StoreAt::Folder(f.store()), ks, start, t);
    with(&mut a);
    Gate::open(a)
}

pub(super) fn with_pack(f: &Folders, start: Start, pack: crate::laboratory::Pack, t: Times) -> Gate {
    opened(open_with(f, start, t, |a| {
        a.compiled.push(pack.0);
        a.bodies.push(pack.1);
    }))
}

pub(super) fn start_a(f: &Folders) -> Gate {
    opened(open_in(f, Start::OwnersKey, at(1_000)))
}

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
    match caller {
        Caller::Owner => gate.present_signing_key(call, t).expect("this machine keeps the key that signs for the Owner"),
        Caller::Key(key) => key_proof(&gate.keystore, &key, gate, call, t),
        Caller::SignIn(person) => {
            let host = gate.signing_key.expect("our host's key is kept here");
            Presented::SignIn {
                person,
                vouch: gate
                    .keystore
                    .sign(&host, core_people::proof::PURPOSE_SIGN_IN_VOUCH, &gate.challenge_for(call, t).sign_in_message(person))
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

/// One call whose frame carries `args` as they are (a form with canonical bytes of its own, such
/// as a pack's declaration for `pack.install`).
pub(super) fn call_raw(gate: &mut Gate, caller: Caller, name: &str, verb: &str, args: Vec<u8>, place: Place, t: Times) -> CallAnswer {
    let n = Name::parse(verb).expect("a verb name");
    let input = frame_on(gate, &n, args, place);
    let r = req(gate, caller, name, verb, input, place, t);
    gate.call(r, t)
}

/// One call through `Gate::call` at `place`.
pub(super) fn call<T: Serialize>(gate: &mut Gate, caller: Caller, name: &str, verb: &str, form: &T, place: Place, t: Times) -> CallAnswer {
    call_raw(gate, caller, name, verb, encode(form), place, t)
}

/// One call whose proof a key of another keystore signs (another machine's, a device's).
#[allow(clippy::too_many_arguments)]
pub(super) fn call_signed<T: Serialize>(gate: &mut Gate, keys: &Keystore, key: &KeyHandle, name: &str, verb: &str, form: &T, place: Place, t: Times) -> CallAnswer {
    let call = CallId::of(&[name.as_bytes()]);
    let presented = key_proof(keys, key, gate, call, t);
    let verb = Name::parse(verb).expect("a verb name");
    let input = frame_on(gate, &verb, encode(form), place);
    let r = CallReq { call, verb, input, presented, for_whom: None, place };
    gate.call(r, t)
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

/// Every receipt of the travelling kind the store holds, each joined with its lines (card T21: a receipt is a head and
/// lines; the stored head names no changed row).
pub(super) fn receipts(gate: &Gate) -> Vec<Receipt> {
    let view = gate.store.snapshot();
    view.scan(&TABLE_RECEIPT, b"").into_iter().map(|(_, row)| {
        let head = row.read_in_form::<Receipt>().expect("receipt head");
        crate::commit::read_receipt(&view, &head.id).expect("receipt with its changed keys")
    }).collect()
}

pub(super) use crate::core_body::part_b::checkin::{AnswerArgs, OpenAskSeen};

pub(super) fn open_asks(gate: &mut Gate, caller: Caller, name: &str, t: Times) -> Vec<OpenAskSeen> {
    done_as(call(gate, caller, name, "checkin.open_asks", &(), vault_place(), t))
}

/// The answer `reply` to one open ask, confirmed by hand.
pub(super) fn answer(gate: &mut Gate, caller: Caller, name: &str, ask: &OpenAskSeen, reply: core_checkin::Reply, t: Times) -> CallAnswer {
    let a = AnswerArgs { ask: ask.ask, reply, proof: core_checkin::ProofKind::ConfirmByHand, effect: ask.effect };
    call(gate, caller, name, "checkin.answer", &a, vault_place(), t)
}

/// T10 requires the owner's proof for the exact effect, even on the owner's own act.
/// Single-step ticks drain higher-priority work first and stop at the resumed act.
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
    panic!("work did not drain after {max} ticks");
}
