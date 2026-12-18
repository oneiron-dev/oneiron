//! A held call told again after its ask ended without a yes is told how it ended (row
//! app-held-call-told-again-how-ended), through a real Gate and its public doors alone. Bob holds
//! the verb of a pack with no role, so his call of it is held for the Owner's yes. While the ask
//! waits, the same call told again is still held. Once the ask ends without a yes (the Owner's
//! no, a withdrawal, the pack switched off) and the tick drops the act, the same call told again
//! is refused with the drop's own receipt and word, and asks nobody: no new ask, no second held
//! act. The same id with another request is refused as reused, a new id asks again, and the
//! refusal of an act that was never held is not kept, so the same call runs again.

use core_base::{
    Id, Purpose,
    register::{Name, Refusal},
};
use core_checkin::{ProofKind, Reply, WithdrawReason};
use core_decls::grant::{Holder, powers};
use core_gate::call::HandedValue;
use core_gate::core_body::part_b::checkin::{
    ANSWER, AnswerArgs, OPEN_ASKS, OWN_HELD_ACTS, OpenAskSeen, OwnHeldActSeen, WITHDRAW,
    WithdrawArgs,
};
use core_gate::core_body::part_b::people;
use core_gate::open::{OpenArgs, Start, StoreAt};
use core_gate::tick::TickBudget;
use core_gate::{CallAnswer, CallId, CallReq, Gate, HeldId, Ports, Receipt, ReceiptEnd, Times};
use core_grant::{GrantKind, Reach, fold::Give};
use core_pack_api::{
    ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl,
    HookOutcome, HookPoint, Pin, Undo, VerbDecl, Version,
};
use core_people::{PersonId, PersonKind, Presented};
use core_rows::scope::{Moment, Place};
use core_rows::store::View;
use core_secret::{KeyHandle, Keystore};
use serde::{Serialize, de::DeserializeOwned};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

const PACK: Name = Name::new("tally");
const NOTE: Name = Name::new("tally.note");
const TEXT: Name = Name::new("tally.text");
const MARK: Name = Name::new("tally.mark");
/// The word the pack's body refuses with while it is closed.
const CLOSED: Name = Name::new("tally.closed");

fn declaration() -> Declaration {
    let mut d = Declaration::new(PACK, Version::new(1, 0, 0));
    d.body = BodyForm::Compiled;
    d.effects = vec![EffectDecl {
        name: MARK,
        guarded: false,
    }];
    d.verbs = vec![VerbDecl::write(
        NOTE,
        TEXT,
        TEXT,
        core_checkin::classes::REVERSIBLE_WORK,
        Undo::OneWay,
        &[MARK],
    )];
    d
}

/// The pack's body: it answers with the arguments it was handed, and refuses with [`CLOSED`]
/// while it is closed.
struct Body {
    open: Arc<AtomicBool>,
}

impl CompiledBody for Body {
    fn pin(&self) -> Pin {
        declaration().pin()
    }
    fn hook(
        &self,
        _: &Name,
        _: &ActContext,
        _: &dyn View,
        _: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(vec![])
    }
    fn call(
        &self,
        _: &Name,
        _: &ActContext,
        _: &dyn View,
        input: &[u8],
        _: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        if !self.open.load(Ordering::SeqCst) {
            return Err(Refusal::new(CLOSED, "the tally is closed"));
        }
        Ok(Answer {
            output: decode::<ActInput>(input).args,
            ..Default::default()
        })
    }
}

fn at(ms: u64) -> Times {
    Times {
        authority: Moment(ms),
        recording: Moment(ms),
    }
}

fn home() -> Place {
    Place::whole_world(Id::of(
        Purpose::new("test.held_call_told_again"),
        &[b"home"],
    ))
}

fn log() -> Place {
    core_vault::log::log_place()
}

fn encode<T: Serialize>(value: &T) -> Vec<u8> {
    postcard::to_allocvec(value).unwrap()
}

fn decode<T: DeserializeOwned>(bytes: &[u8]) -> T {
    postcard::from_bytes(bytes).unwrap()
}

fn call_of(name: &str) -> CallId {
    CallId::of(&[name.as_bytes()])
}

fn request(name: &str, verb: Name, args: &[u8], place: Place) -> CallReq {
    CallReq {
        call: call_of(name),
        verb,
        input: ActInput {
            args: args.to_vec(),
            ..Default::default()
        }
        .encode(),
        presented: Presented::OneMachine,
        for_whom: None,
        place,
    }
}

fn done(answer: CallAnswer) -> Vec<u8> {
    match answer {
        CallAnswer::Done { output, .. } => output,
        other => panic!("expected done: {other:?}"),
    }
}

fn held(answer: CallAnswer) -> HeldId {
    match answer {
        CallAnswer::Held { held, .. } => held,
        other => panic!("expected held: {other:?}"),
    }
}

fn refused_word(answer: CallAnswer) -> Name {
    match answer {
        CallAnswer::Refused { refusal, .. } => refusal.word,
        other => panic!("expected refused: {other:?}"),
    }
}

/// The Owner's call, proved by the key this machine keeps.
fn owner(g: &mut Gate, name: &str, verb: Name, args: &[u8], place: Place, ms: u64) -> CallAnswer {
    let mut req = request(name, verb, args, place);
    req.presented = g.present_signing_key(req.call, at(ms)).unwrap();
    g.call(req, at(ms))
}

struct Person {
    id: PersonId,
    device: Keystore,
    key: KeyHandle,
}

/// The call `req` of `who`, proved by the key of their own device.
fn tell(g: &mut Gate, who: &Person, mut req: CallReq, ms: u64) -> CallAnswer {
    let message = g.challenge_for(req.call, at(ms)).message();
    let purpose = core_people::proof::PURPOSE_CALLER_PROOF;
    let signature = who.device.sign(&who.key, purpose, &message).unwrap();
    req.presented = Presented::Key {
        key: who.device.public(&who.key).unwrap(),
        signature,
    };
    g.call(req, at(ms))
}

/// A person invited by link at `ms`, joined on their own key at `ms + 100`, and given at
/// `ms + 200`, with no role, the pack's verb and the power to read, over the whole vault.
fn invite(g: &mut Gate, label: &str, ms: u64) -> Person {
    let args = people::InviteArgs {
        kind: PersonKind::Human,
        label: label.into(),
        lasts: 86_400_000,
        by_link: true,
        asks_account: false,
    };
    let invite = Name::new("people.invite");
    let link = done(owner(g, "invite", invite, &encode(&args), log(), ms));
    let link: HandedValue = decode(&link);
    let invited: people::Invited = decode(&link.answer);
    let secret = link.value.try_into().unwrap();
    let mut device = Keystore::in_memory();
    let key = device.generate();
    let call = call_of("join");
    let joined = at(ms + 100);
    let message =
        core_people::invitee::invitee_message(&g.challenge_for(call, joined), &invited.invitation);
    let purpose = core_people::invitee::PURPOSE_INVITEE_PROOF;
    let presented = Presented::Key {
        key: device.public(&key).unwrap(),
        signature: device.sign(&key, purpose, &message).unwrap(),
    };
    let accept = |signed| {
        let with = people::AcceptWith::Key {
            class: core_people::acts::KeyClass::Device,
            signed,
        };
        let args = people::AcceptArgs {
            invitation: invited.invitation,
            secret,
            with,
        };
        CallReq {
            presented: presented.clone(),
            ..request("join", people::ACCEPT_INVITE, &encode(&args), log())
        }
    };
    let body = g.prepare_invitee_accept(&accept(None), joined).unwrap();
    let signed = core_vault::SignedAct::sign(body, &device, &key).unwrap();
    done(g.call(accept(Some(signed)), joined));
    let give = Give {
        holder: Holder::person(invited.person),
        role: None,
        powers: [NOTE, powers::READ].into_iter().collect(),
        reach: Reach::Vault,
        kind: GrantKind::Ordinary,
        line_maxima: Default::default(),
        widens: None,
    };
    let grant = Name::new("grant.give");
    done(owner(g, "give", grant, &encode(&give), log(), ms + 200));
    Person {
        id: invited.person,
        device,
        key,
    }
}

fn tick(g: &mut Gate, ms: u64) -> Vec<Receipt> {
    let report = g.tick(at(ms), TickBudget::default());
    assert!(report.refused.is_empty(), "{:?}", report.refused);
    report.receipts
}

/// A vault with the pack installed and Bob in it; the body is open until a test closes it.
struct Bench {
    gate: Gate,
    bob: Person,
    open: Arc<AtomicBool>,
}

fn bench() -> Bench {
    let open = Arc::new(AtomicBool::new(true));
    let body = Body { open: open.clone() };
    let mut gate = Gate::open(OpenArgs {
        store: StoreAt::InMemory,
        keystore: Keystore::in_memory(),
        compiled: vec![declaration()],
        bodies: vec![Arc::new(body)],
        ports: Ports::default(),
        start: Start::OwnersKey,
        first_person: "Owner".into(),
        times: at(1_000),
    })
    .unwrap();
    let install = core_pack::verbs::INSTALL;
    let pack = declaration().encode();
    done(owner(&mut gate, "install", install, &pack, log(), 1_100));
    tick(&mut gate, 1_110);
    let bob = invite(&mut gate, "Bob", 1_200);
    Bench { gate, bob, open }
}

impl Bench {
    /// Bob's call `name` of the pack's verb with `args` at `ms`.
    fn note(&mut self, name: &str, args: &[u8], ms: u64) -> CallAnswer {
        let req = request(name, NOTE, args, home());
        tell(&mut self.gate, &self.bob, req, ms)
    }

    /// The asks of Bob's that are open, as `checkin.open_asks` shows them to the Owner.
    fn bobs_asks(&mut self, ms: u64) -> Vec<OpenAskSeen> {
        let name = format!("open asks {ms}");
        let asks = done(owner(&mut self.gate, &name, OPEN_ASKS, &[], log(), ms));
        let asks: Vec<OpenAskSeen> = decode(&asks);
        asks.into_iter()
            .filter(|a| a.asker == self.bob.id)
            .collect()
    }

    /// Bob's waiting held acts, as `checkin.own_held_acts` shows them to him.
    fn bobs_held_acts(&mut self, ms: u64) -> Vec<OwnHeldActSeen> {
        let req = request(&format!("own held acts {ms}"), OWN_HELD_ACTS, &[], log());
        decode(&done(tell(&mut self.gate, &self.bob, req, ms)))
    }

    /// Bob's call `name` at `ms`, held for the Owner's yes. While its ask waits, the same call
    /// told again is still held, as the same act, and asks nobody again. The act and its ask.
    fn held_call(&mut self, name: &str, args: &[u8], ms: u64) -> (HeldId, OpenAskSeen) {
        let first = held(self.note(name, args, ms));
        let again = held(self.note(name, args, ms + 10));
        assert_eq!(
            again, first,
            "told again while its ask waits: the same act, still held"
        );
        let asks = self.bobs_asks(ms + 20);
        assert_eq!(asks.len(), 1, "one ask of the held call: {asks:?}");
        let acts = self.bobs_held_acts(ms + 30);
        assert_eq!(acts.len(), 1, "one held act: {acts:?}");
        assert_eq!((acts[0].verb.clone(), acts[0].ask), (NOTE, asks[0].ask));
        (first, asks[0].clone())
    }

    /// The tick at `ms` drops Bob's held call `name`, whose ask ended without a yes: one receipt
    /// of that call, ended dropped with `word`.
    fn dropped(&mut self, name: &str, word: &Name, ms: u64) -> Receipt {
        let receipts = tick(&mut self.gate, ms);
        let call = call_of(name);
        let ended: Vec<Receipt> = receipts.into_iter().filter(|r| r.call == call).collect();
        assert_eq!(ended.len(), 1, "one receipt of the drop: {ended:?}");
        assert_eq!(ended[0].end, ReceiptEnd::Dropped, "{ended:?}");
        assert_eq!(ended[0].word.as_ref(), Some(word), "{ended:?}");
        ended[0].clone()
    }

    /// Bob tells the dropped call `name` again at `ms`, with the same request: he is refused with
    /// the drop's own receipt and its word, and nobody is asked: no new ask, no second held act.
    fn told_how_it_ended(&mut self, name: &str, args: &[u8], dropped: &Receipt, ms: u64) {
        let CallAnswer::Refused { refusal, receipt } = self.note(name, args, ms) else {
            panic!("the same call told again after its drop is refused")
        };
        assert_eq!(Some(&refusal.word), dropped.word.as_ref(), "{refusal}");
        assert_eq!(receipt.as_ref(), Some(dropped), "the drop's own receipt");
        let asks = self.bobs_asks(ms + 10);
        assert!(asks.is_empty(), "no new ask: {asks:?}");
        let acts = self.bobs_held_acts(ms + 20);
        assert!(acts.is_empty(), "no second held act: {acts:?}");
    }
}

/// The Owner says no to Bob's held call: the tick drops it with the Gate's word for a no, and the
/// same call told again is told that word with the drop's receipt. The same id with another
/// request is refused as reused; the same request under a new id is a new act and a new ask.
#[test]
fn a_held_call_the_owner_said_no_to_is_told_its_no_and_a_new_id_asks_again() {
    let mut b = bench();
    let (act, ask) = b.held_call("denied", b"one", 2_000);
    let args = AnswerArgs {
        ask: ask.ask,
        effect: ask.effect,
        reply: Reply::Deny,
        proof: ProofKind::ConfirmByHand,
    };
    done(owner(
        &mut b.gate,
        "no",
        ANSWER,
        &encode(&args),
        log(),
        2_100,
    ));
    let word = core_gate::tick::words::ASK_DENIED;
    assert_eq!(word.as_str(), "gate.ask_denied");
    let dropped = b.dropped("denied", &word, 2_200);
    b.told_how_it_ended("denied", b"one", &dropped, 2_300);

    let reused = b.note("denied", b"two", 2_400);
    assert_eq!(refused_word(reused), core_gate::words::CALL_ID_REUSED);
    let asks = b.bobs_asks(2_410);
    assert!(asks.is_empty(), "a reused id asks nobody: {asks:?}");

    let fresh = held(b.note("denied, under a new id", b"one", 2_500));
    assert_ne!(fresh, act, "a new id is a new act");
    let asks = b.bobs_asks(2_510);
    assert_eq!(asks.len(), 1, "a new id asks again: {asks:?}");
    assert_ne!(
        asks[0].ask, ask.ask,
        "a new ask, not the one the Owner said no to"
    );
}

/// The ask of Bob's held call is withdrawn: the tick drops it with the withdrawal's word, and the
/// same call told again is told that word with the drop's receipt.
#[test]
fn a_held_call_whose_ask_was_withdrawn_is_told_the_withdrawal() {
    let mut b = bench();
    let (_, ask) = b.held_call("withdrawn", b"one", 2_000);
    let args = WithdrawArgs {
        ask: ask.ask,
        why: WithdrawReason::RunCancelled,
    };
    done(owner(
        &mut b.gate,
        "withdraw",
        WITHDRAW,
        &encode(&args),
        log(),
        2_100,
    ));
    let word = core_checkin::words::WITHDRAWN_RUN_CANCELLED;
    let dropped = b.dropped("withdrawn", &word, 2_200);
    b.told_how_it_ended("withdrawn", b"one", &dropped, 2_300);
}

/// The pack of Bob's held call is switched off and the ask withdrawn for it: the tick drops the
/// act with that word. With the pack on again, the same call told again is told that word with
/// the drop's receipt, and is not asked again.
#[test]
fn a_held_call_whose_pack_was_switched_off_is_told_so_once_it_is_on_again() {
    let mut b = bench();
    let (_, ask) = b.held_call("pack off", b"one", 2_000);
    let pack = encode(&PACK);
    let off = core_pack::verbs::SWITCH_OFF;
    done(owner(&mut b.gate, "switch off", off, &pack, log(), 2_100));
    let args = WithdrawArgs {
        ask: ask.ask,
        why: WithdrawReason::PackOff,
    };
    done(owner(
        &mut b.gate,
        "withdraw",
        WITHDRAW,
        &encode(&args),
        log(),
        2_150,
    ));
    let word = core_checkin::words::WITHDRAWN_PACK_OFF;
    let dropped = b.dropped("pack off", &word, 2_200);
    let on = core_pack::verbs::SWITCH_ON;
    done(owner(&mut b.gate, "switch on", on, &pack, log(), 2_250));
    b.told_how_it_ended("pack off", b"one", &dropped, 2_300);
}

/// A refusal of an act that was never held is not kept: the Owner's own call, which asks nobody,
/// is refused by the pack's closed body, and the same call under the same id runs again once the
/// body is open, and is done.
#[test]
fn an_unheld_refusal_is_not_kept_and_the_same_call_runs_again() {
    let mut b = bench();
    b.open.store(false, Ordering::SeqCst);
    let refused = owner(&mut b.gate, "the owner's note", NOTE, b"one", home(), 2_000);
    assert_eq!(refused_word(refused), CLOSED);
    b.open.store(true, Ordering::SeqCst);
    let again = owner(&mut b.gate, "the owner's note", NOTE, b"one", home(), 2_100);
    assert_eq!(done(again), b"one".to_vec());
}
