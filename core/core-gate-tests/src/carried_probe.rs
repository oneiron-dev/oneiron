//! Need G34 (carried calls), the probe: what a forwarded call is TODAY, through the real Gate on a rooted vault in a
//! folder, by `open`, `call` and `tick` only. Each test asserts today's limit and is named `todays_limit_...`: the
//! build of carried calls turns each one (the design names which run turns which test).
//!
//! Three packs: `target`, whose verbs tell who they were judged for; `bridge`, which forwards the call its caller
//! names to a verb of another pack and asks for the target's powers in its Grant; and `bare`, the same body with no
//! power of the target's. A bridge answers what its body was handed back: it never refuses for the inner act, so a
//! test reads exactly what the body saw.

use crate::g1::{at, call, call_framed, call_signed_at, done, never_asks, second_person};
use crate::open::{OpenArgs, Start, StoreAt, vault_place};
use crate::tick::TickBudget;
use crate::types::{CallAnswer, Ports, Receipt};
use crate::Gate;
use core_base::fingerprint::{Id, Purpose};
use core_base::register::{Name, Refusal};
use core_decls::grant::Holder;
use core_pack_api::{ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl, HookOutcome, HookPoint, InnerCall, Pin, Undo, VerbDecl, Version};
use core_rows::scope::Place;
use core_rows::store::{Batch, Draft, KindDecl, RowKey, Shape, View};
use core_secret::Keystore;
use serde::{Deserialize, Serialize};
use std::sync::Arc;

/// The word a nested call is refused by when a holder on the way lacks the power: Grant's own.
fn word_of_the_meet() -> String {
    core_grant::words::MISSING_POWER.as_str().to_string()
}

fn of(pack: &str, item: &str) -> Name {
    Name::parse(&format!("{pack}.{item}")).expect("a name of a test pack")
}

fn home() -> Place {
    Place::whole_world(Id::of(Purpose::new("test.gate.carried"), &[b"home world"]))
}

fn far() -> Place {
    Place::whole_world(Id::of(Purpose::new("test.gate.carried"), &[b"far world"]))
}

/// What a verb of `target` was judged for, as its body saw it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Seen {
    actor: Holder,
    for_whom: Holder,
    by_a_body: bool,
    place: Place,
}

/// What a bridge asks for: the verb to forward to, its arguments, and a place for the inner act's frame.
#[derive(Clone, Debug, Serialize, Deserialize)]
struct Forward {
    verb: String,
    args: Vec<u8>,
    place: Option<Place>,
}

/// What a bridge's body was handed back by `call_verb`, answered as it was.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
enum Relayed {
    Done(Vec<u8>),
    Held,
    NotAtHand,
    Refused(String),
}

fn target() -> Declaration {
    let mut d = Declaration::new(Name::new("target"), Version::new(1, 0, 0));
    d.body = BodyForm::Compiled;
    d.kinds = vec![KindDecl::new(of("target", "file"), of("target", "file"), Shape::Table)];
    d.effects = vec![EffectDecl { name: of("target", "keep"), guarded: false }];
    d.grant_asked.powers.insert(core_decls::grant::powers::READ);
    d.grant_asked.powers.insert(core_decls::grant::powers::WORK);
    let form = of("target", "form");
    let write = VerbDecl::write(of("target", "write"), form.clone(), form.clone(), core_checkin::classes::REVERSIBLE_WORK, Undo::ByVerb { verb: of("target", "write") }, &[of("target", "keep")]);
    // A send to people: it asks every time unless a row of the Owner's says otherwise.
    let send = VerbDecl::write(of("target", "send"), form.clone(), form.clone(), core_checkin::classes::OUTBOUND_SEND, Undo::OneWay, &[of("target", "keep")]);
    // A write that acts where its input's frame says (`PlaceFrom::Input`): the place is in bytes a bridge passes on.
    let write_at = VerbDecl { place: core_pack_api::PlaceFrom::Input, ..VerbDecl::write(of("target", "write_at"), form.clone(), form.clone(), core_checkin::classes::REVERSIBLE_WORK, Undo::ByVerb { verb: of("target", "write_at") }, &[of("target", "keep")]) };
    d.verbs = vec![write, write_at, send, VerbDecl::read(of("target", "read"), form.clone(), form)];
    d
}

/// A forwarding pack. `carries`: it asks for the target's three powers in its Grant.
fn forwarder(pack: &'static str, carries: bool) -> Declaration {
    let mut d = Declaration::new(Name::new(pack), Version::new(1, 0, 0));
    d.body = BodyForm::Compiled;
    d.effects = vec![EffectDecl { name: of(pack, "keep"), guarded: false }];
    d.grant_asked.powers.insert(core_decls::grant::powers::READ);
    d.grant_asked.powers.insert(core_decls::grant::powers::WORK);
    if carries {
        for item in ["write", "write_at", "send", "read"] {
            d.grant_asked.powers.insert(of("target", item));
        }
    }
    let form = of(pack, "form");
    d.verbs = vec![VerbDecl::write(of(pack, "forward"), form.clone(), form, core_checkin::classes::REVERSIBLE_WORK, Undo::OneWay, &[of(pack, "keep")])];
    d
}

struct Target;

impl CompiledBody for Target {
    fn pin(&self) -> Pin {
        target().pin()
    }
    fn call(&self, name: &Name, cx: &ActContext, view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let frame: ActInput = postcard::from_bytes(input).map_err(|_| Refusal::new(Name::new("target.bad_input"), "no frame"))?;
        let key = RowKey::new(of("target", "file"), frame.args.clone());
        let seen = Seen { actor: cx.actor, for_whom: cx.for_whom, by_a_body: core.called_by_a_body(), place: cx.place };
        let output = postcard::to_allocvec(&seen).expect("a test value encodes");
        match name.as_str() {
            // The read answers the row's own bytes: what a bridge that carries a read is shown.
            "target.read" => Ok(Answer { output: view.get(&key).map(|row| row.body.clone()).unwrap_or_default(), ..Answer::default() }),
            _ => Ok(Answer { output: output.clone(), batch: Batch::new().put(Draft::of(key, of("target", "file"), cx.place, &output)), ..Answer::default() }),
        }
    }
    fn hook(&self, _: &Name, _: &ActContext, _: &dyn View, _: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

struct Forwarder(&'static str);

impl CompiledBody for Forwarder {
    fn pin(&self) -> Pin {
        forwarder(self.0, self.0 == "bridge").pin()
    }
    fn call(&self, _: &Name, _: &ActContext, _: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let bad = || Refusal::new(Name::new("bridge.bad_input"), "no forward");
        let frame: ActInput = postcard::from_bytes(input).map_err(|_| bad())?;
        let ask: Forward = postcard::from_bytes(&frame.args).map_err(|_| bad())?;
        let inner = ActInput { args: ask.args, place: ask.place, ..ActInput::default() };
        let relayed = match core.call_verb(&Name::parse(&ask.verb).map_err(|_| bad())?, &inner.encode()) {
            InnerCall::Done(bytes) => Relayed::Done(bytes),
            InnerCall::Held(_) => Relayed::Held,
            InnerCall::DoneNotAtHand(_) => Relayed::NotAtHand,
            InnerCall::Refused(refusal) => Relayed::Refused(refusal.word.as_str().to_string()),
        };
        Ok(Answer { output: postcard::to_allocvec(&relayed).expect("a test value encodes"), ..Answer::default() })
    }
    fn hook(&self, _: &Name, _: &ActContext, _: &dyn View, _: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

/// The rooted vault with the three packs installed by the Owner and brought into force by the tick's own test run.
fn installed(dir: &tempfile::TempDir) -> Gate {
    let decls = [target(), forwarder("bridge", true), forwarder("bare", false)];
    let args = OpenArgs {
        store: StoreAt::Folder(dir.path().join("vault")),
        keystore: Keystore::open(&dir.path().join("keys")).expect("the keystore opens"),
        compiled: decls.to_vec(),
        bodies: vec![Arc::new(Target), Arc::new(Forwarder("bridge")), Arc::new(Forwarder("bare"))],
        ports: Ports::default(),
        start: Start::OwnersKey,
        first_person: "Owner".to_string(),
        times: at(1_000),
    };
    let mut gate = Gate::open(args).unwrap_or_else(|r| panic!("the vault opens: {r}"));
    assert!(gate.folded.rooted, "the vault is rooted");
    for (n, decl) in decls.into_iter().enumerate() {
        let frame = ActInput { args: decl.encode(), ..ActInput::default() };
        done(call_framed(&mut gate, &format!("install {}", decl.name), &Name::new("pack.install"), frame, vault_place(), at(1_100 + n as u64)));
    }
    let report = gate.tick(at(1_150), TickBudget::default());
    assert!(report.refused.is_empty(), "{:?}", report.refused);
    gate
}

fn forward(verb: &str, name: &str, place: Option<Place>) -> Forward {
    Forward { verb: verb.into(), args: name.as_bytes().to_vec(), place }
}

/// The Owner calls `bridge`'s forward; the answer is what the bridge's body was handed back.
fn owner_forwards(gate: &mut Gate, id: &str, bridge: &str, ask: Forward, ms: u64) -> (Relayed, Receipt) {
    let (output, receipt) = done(call(gate, id, of(bridge, "forward").as_str(), &ask, home(), at(ms)));
    (postcard::from_bytes(&output).expect("a relayed answer"), receipt)
}

fn seen(relayed: &Relayed) -> Seen {
    match relayed {
        Relayed::Done(bytes) => postcard::from_bytes(bytes).expect("what the target saw"),
        other => panic!("the inner act was not done: {other:?}"),
    }
}

fn receipts_of(gate: &Gate, verb: &Name) -> Vec<Receipt> {
    let snapshot = gate.store.snapshot();
    snapshot.scan(&crate::kinds::TABLE_RECEIPT, b"").into_iter().filter_map(|(_, row)| row.read_in_form::<Receipt>().ok()).filter(|r| &r.verb == verb).collect()
}

fn owner(gate: &Gate) -> Holder {
    Holder::person(gate.folded.people.first_person().expect("the first person"))
}

/// Bob, a member: he may call the two forwards at home, and his reversible work does not ask.
fn bob_who_may_forward(gate: &mut Gate, also: &[Name]) -> (Keystore, core_secret::KeyHandle) {
    let (bob, device, key) = second_person(gate);
    let give = core_grant::fold::Give {
        holder: Holder::person(bob),
        role: None,
        powers: [of("bridge", "forward"), of("bare", "forward")].into_iter().chain(also.iter().cloned()).collect(),
        reach: core_grant::Reach::At(home()),
        kind: core_grant::GrantKind::Ordinary,
        line_maxima: Default::default(),
        widens: None,
    };
    done(call(gate, "give bob the forwards", "grant.give", &give, vault_place(), at(1_500)));
    never_asks(gate, bob, core_checkin::classes::REVERSIBLE_WORK, at(1_510));
    (device, key)
}

fn bob_forwards(gate: &mut Gate, device: &Keystore, key: &core_secret::KeyHandle, id: &str, bridge: &str, ask: Forward, ms: u64) -> CallAnswer {
    let frame = ActInput { args: postcard::to_allocvec(&ask).expect("a test value encodes"), ..ActInput::default() };
    call_signed_at(gate, device, key, id, &of(bridge, "forward"), frame, home(), at(ms))
}

fn relayed(answer: CallAnswer) -> Relayed {
    postcard::from_bytes(&done(answer).0).expect("a relayed answer")
}

/// TODAY: a bridge that holds no power of the target's cannot forward even its caller's own call: the nested call
/// meets every holder on the way, the bridge among them. The carried call turns this for a DECLARED bridge only.
#[test]
fn todays_limit_a_bridge_without_the_targets_power_is_refused_for_the_owner_too() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let mut gate = installed(&dir);
    let (got, _) = owner_forwards(&mut gate, "owner through bare", "bare", forward("target.write", "a", None), 2_000);
    match got {
        Relayed::Refused(word) => assert_eq!(word, word_of_the_meet(), "the meet refuses by the word of a power not held"),
        other => panic!("today a bridge without the power is refused: {other:?}"),
    }
}

/// TODAY: a bridge WITH the power forwards; the inner act's actor is the caller (the first holder of the chain), it is
/// judged under the chain's meet, and its receipt names the bridge only by the outer act's call id: no bridge, no
/// code pin, no run in the inner receipt (`Receipt.outer` is a call id).
#[test]
fn todays_limit_a_bridge_with_the_power_forwards_as_the_callers_act_and_the_receipt_keeps_only_the_outer_call_id() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let mut gate = installed(&dir);
    let (got, outer) = owner_forwards(&mut gate, "owner through bridge", "bridge", forward("target.write", "a", None), 2_000);
    let ann = owner(&gate);
    assert_eq!(seen(&got), Seen { actor: ann, for_whom: ann, by_a_body: true, place: home() }, "the target sees the caller as actor and is told a body called it");
    let inner = receipts_of(&gate, &of("target", "write"));
    assert_eq!(inner.len(), 1, "one inner act");
    assert_eq!((inner[0].actor, inner[0].outer), (ann, Some(outer.call)), "the inner receipt names the caller and the outer call id, nothing of the bridge");
    assert_eq!(outer.actor, ann, "the bridge's own act is the caller's act too");
}

/// TODAY: the nested call's actor is the chain's first holder; the bridge's act is not the bridge pack's own, and
/// nothing in the context names the bridge.
#[test]
fn todays_limit_the_nested_calls_actor_is_the_caller_and_the_bridge_is_named_nowhere_in_its_context() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let mut gate = installed(&dir);
    let (bob_device, bob_key) = bob_who_may_forward(&mut gate, &[of("target", "write")]);
    let got = relayed(bob_forwards(&mut gate, &bob_device, &bob_key, "bob through bridge", "bridge", forward("target.write", "b", None), 2_000));
    let target_saw = seen(&got);
    assert_eq!(target_saw.actor.kind, core_decls::grant::HolderKind::Person, "the actor is the person who called the bridge");
    assert_ne!(target_saw.actor, owner(&gate), "and it is Bob, not the Owner");
    assert!(target_saw.by_a_body, "the only trace of the bridge: a body called it");
}

/// TODAY: a member's forwarded send ASKS: the inner act is held, and the bridge's body is told only that it waits.
/// The act is judged under the chain's first holder (the caller); this probe does not read whom the held row names.
#[test]
fn todays_limit_a_members_forwarded_send_is_held_and_the_bridge_is_told_only_that_it_waits() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let mut gate = installed(&dir);
    let (bob_device, bob_key) = bob_who_may_forward(&mut gate, &[of("target", "send")]);
    let got = relayed(bob_forwards(&mut gate, &bob_device, &bob_key, "bob sends through bridge", "bridge", forward("target.send", "s", None), 2_000));
    assert_eq!(got, Relayed::Held, "the send asks; the bridge's body is told it waits");
}

/// TODAY: the Owner's send through a bridge lands with no ask, as the Owner's direct call of the same verb does: the
/// inner act is judged as the first caller's own, with that caller's proof (`FirstProof`). This probe does not say
/// which rule spares the ask; a forward over a carry session must carry owner grade never (the design's part c).
/// THE TRUE REASON (DESIGN-READING line 11; the design's line 67 names the wrong one): the ask is spared NOT by
/// `FirstProof` (`proved_owner` is false for a carried actor), but because the Owner's Grant has the role owner and
/// that role's cell for an outbound send is never-ask (Check-in's mode table). THE FORWARD DIFFERS (the mend of the
/// carried call's first run): a forward's mode, and that of every act under it, is composed WITHOUT the owner role,
/// so the Owner's forwarded send asks as a member's would and, asking, is refused `gate.carry_would_hold` until held
/// forwards are built (`carried_call::the_owners_forwarded_send_asks_as_a_members_and_is_refused_would_hold`). This
/// probe's call through a bridge with the power is no forward, and still lands with no ask.
#[test]
fn todays_limit_the_owners_send_through_a_bridge_lands_with_no_ask_like_a_direct_call() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let mut gate = installed(&dir);
    let direct = done(call(&mut gate, "owner sends directly", "target.send", &"d".to_string(), home(), at(2_000)));
    let (through, _) = owner_forwards(&mut gate, "owner sends through bridge", "bridge", forward("target.send", "s", None), 2_100);
    assert_eq!((direct.1.end, matches!(through, Relayed::Done(_))), (crate::types::ReceiptEnd::Applied, true), "both land with no ask: {through:?}");
}

/// TODAY: the confused deputy is CLOSED by the meet: a caller who lacks the target's power is refused through a bridge
/// that holds it. The carried call must keep this closed (the caller's own power is judged, never the bridge's).
#[test]
fn todays_limit_a_caller_without_the_power_is_refused_through_a_bridge_that_holds_it() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let mut gate = installed(&dir);
    let (bob_device, bob_key) = bob_who_may_forward(&mut gate, &[]);
    let got = relayed(bob_forwards(&mut gate, &bob_device, &bob_key, "bob through bridge, no power", "bridge", forward("target.write", "c", None), 2_000));
    assert_eq!(got, Relayed::Refused(word_of_the_meet()), "no confused deputy today: the caller's lack of the power refuses");
    assert!(receipts_of(&gate, &of("target", "write")).iter().all(|r| r.end != crate::types::ReceiptEnd::Applied), "nothing landed");
}

/// TODAY: the bridge's body is shown the WHOLE answer of the read it carried (the row's bytes). What the bridge then
/// keeps of it is not probed here (the bridge declares no kind). The carried call stamps such a row for the caller.
#[test]
fn todays_limit_the_bridges_body_is_shown_the_whole_answer_it_carries() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let mut gate = installed(&dir);
    let (written, _) = owner_forwards(&mut gate, "owner writes", "bridge", forward("target.write", "r", None), 2_000);
    let (read, _) = owner_forwards(&mut gate, "owner reads through bridge", "bridge", forward("target.read", "r", None), 2_100);
    let Relayed::Done(bytes) = read else { panic!("the read was not done: {read:?}") };
    let Relayed::Done(row) = written else { panic!("the write was not done") };
    assert!(!bytes.is_empty() && bytes.windows(row.len()).any(|w| w == row.as_slice()), "the bridge's body holds the row's bytes");
}

/// TODAY: there is no session to end: the same forward, a new call later, lands again with nothing that binds it to a
/// live run, try or attachment. The carried call refuses a forward after its session ended, by word.
#[test]
fn todays_limit_a_forward_has_no_session_and_lands_again_later() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let mut gate = installed(&dir);
    owner_forwards(&mut gate, "first forward", "bridge", forward("target.write", "x", None), 2_000);
    let (again, _) = owner_forwards(&mut gate, "the same forward an hour later", "bridge", forward("target.write", "x", None), 3_602_000);
    assert!(matches!(again, Relayed::Done(_)), "nothing ended: {again:?}");
    assert_eq!(receipts_of(&gate, &of("target", "write")).len(), 2, "two acts, nothing bound them to one session");
}

/// TODAY: inside a person's act a bridge cannot move the inner act to another place: the frame that names one is
/// refused by the input frame's word (the target reads its place from the call). Nothing refuses it by a word of
/// a session, because there is none.
#[test]
fn todays_limit_a_forward_naming_another_place_is_refused_by_the_input_frames_word() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let mut gate = installed(&dir);
    let (elsewhere, _) = owner_forwards(&mut gate, "forward naming a far place", "bridge", forward("target.write", "p", Some(far())), 2_000);
    assert_eq!(elsewhere, Relayed::Refused(core_pack_api::words::INPUT_FRAME.as_str().to_string()), "refused by the frame, not by a binding");
}

/// TODAY: nothing binds a forward to the verb its caller meant: the caller called the bridge, the bridge's body chose
/// the verb, and any verb the meet allows lands.
#[test]
fn todays_limit_a_forward_to_another_verb_than_the_caller_meant_lands() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let mut gate = installed(&dir);
    let (other_verb, _) = owner_forwards(&mut gate, "forward to another verb", "bridge", forward("target.read", "p", None), 2_000);
    assert!(matches!(other_verb, Relayed::Done(_)), "any verb the meet allows is reached: {other_verb:?}");
}

/// TODAY: a target that reads its place from the input's frame (`PlaceFrom::Input`) acts where the bridge's frame says:
/// the caller called the bridge at home, and the forwarded act lands in another world, judged only by the meet's reach.
/// The carried call refuses it (`gate.carry_outside_place`) unless the place lies inside the session's.
#[test]
fn todays_limit_a_forward_to_a_verb_placed_by_its_input_acts_where_the_bridges_frame_says() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let mut gate = installed(&dir);
    let (elsewhere, _) = owner_forwards(&mut gate, "forward placed far by the frame", "bridge", forward("target.write_at", "q", Some(far())), 2_000);
    assert_eq!(seen(&elsewhere).place, far(), "the caller called the bridge at home; the forwarded act lands in the far world");
}

// ---------------------------------------------------------------------------------------------
// Need G34, run c-carried-1: the corrections of the design's reading (DESIGN-READING lines 1 to 12), each a door
// of a forward over a carry session (fixtures in `crate::carried_call`). A test named `todays_limit_` shows a case
// the door refuses whole until a later run of the carried call opens it.
// ---------------------------------------------------------------------------------------------

mod forward {
    use crate::carried_call::{Ask, ask, far, home, installed, noted, of, owner, owner_runs, receipts_of, written};
    use crate::g1::{at, call_framed, call_signed_at, done, never_asks, second_person};
    use core_base::register::Name;
    use core_decls::grant::Holder;
    use core_pack_api::ActInput;

    /// Correction 1 (direct-only all the way down): the target's body calls `grant.give` by a nested call inside the
    /// forward; the mark travels in `Origin::Nested` and that call is refused `gate.direct_only`, and so the forward.
    #[test]
    fn a_grant_change_nested_inside_a_forward_is_refused_direct_only() {
        let dir = tempfile::tempdir().expect("a temporary folder");
        let mut gate = installed(&dir);
        owner_runs(&mut gate, "start", b"deep", ask("target.write", b"give"), 2_000);
        // The target's body ends with the nested refusal: its word stands on the Owner's receipt of the forward, and
        // the step is handed the Gate's word for a target's refusal (the second mend of run 1c).
        assert_eq!(crate::carried_call::carried_words(&gate, "target.write"), vec![Some(Name::new("gate.direct_only"))], "the nested grant.give was refused direct-only");
        assert_eq!(crate::carried_call::handed(b"deep").map(|r| r.word), Some(core_gate_read::carry::words::CARRY_TARGET_REFUSED));
        assert_eq!(noted(&gate, b"deep"), None);
        assert!(receipts_of(&gate, &Name::new("grant.give")).iter().all(|r| r.end != crate::types::ReceiptEnd::Applied), "no Grant was given");
    }

    /// Correction 2 (the place is bound): a verb placed by its input is judged at the place its frame names; a
    /// forward whose frame names a place outside the session's is refused `gate.carry_outside_place`, and one
    /// inside lands there (probe 11 turned).
    #[test]
    fn a_forward_placed_by_its_input_lands_only_inside_the_sessions_place() {
        let dir = tempfile::tempdir().expect("a temporary folder");
        let mut gate = installed(&dir);
        owner_runs(&mut gate, "start", b"far", Ask { place: Some(far()), ..ask("target.write_at", b"far") }, 2_000);
        assert_eq!(noted(&gate, b"far").as_deref(), Some("gate.carry_outside_place|true"));
        assert_eq!(written(&gate, b"far"), None, "nothing landed in the far world");
        owner_runs(&mut gate, "start", b"home", Ask { place: Some(home()), ..ask("target.write_at", b"home") }, 3_000);
        assert_eq!(written(&gate, b"home").map(|seen| seen.place), Some(home()));
    }

    /// Design part e: the core's own direct-only list, as the Gate's table of verbs holds it: every write that
    /// appends a signed act, changes a Grant, a mode row, a pack, a person, a Setting or a roster, and every erase;
    /// a read of the same notions is not on it.
    #[test]
    fn the_cores_writes_that_sign_or_change_power_are_direct_only_and_its_reads_are_not() {
        let dir = tempfile::tempdir().expect("a temporary folder");
        let gate = installed(&dir);
        let read = gate.read_state(at(2_000));
        let direct_only = |verb: &str| read.verbs.get(&Name::parse(verb).expect("a verb name")).unwrap_or_else(|| panic!("{verb} is in the table")).entry.direct_only;
        for verb in ["grant.give", "grant.take_back", "checkin.write_mode_row", "pack.give_grant", "people.invite", "vault.hand_root_on", "setting.set", "scope.make_room", "project.revise", "memory.erase", "secret.reveal"] {
            assert!(direct_only(verb), "{verb} is direct-only");
        }
        for verb in ["grant.show", "setting.read", "people.read", "target.write"] {
            assert!(!direct_only(verb), "{verb} is not direct-only");
        }
    }

    /// Correction 6 (money): a forward whose frame names a payer line and an amount is refused
    /// `gate.carry_payer_not_bound`: a forward pays only from the line of the session's place.
    #[test]
    fn a_forward_that_names_a_payer_or_an_amount_is_refused() {
        let dir = tempfile::tempdir().expect("a temporary folder");
        let mut gate = installed(&dir);
        let payer = core_base::fingerprint::Id::of(core_base::fingerprint::Purpose::new("test.gate.carried_call"), &[b"a line of the caller's"]);
        owner_runs(&mut gate, "start", b"buy", Ask { payer: Some(payer), amount: Some(5), ..ask("target.buy", b"buy") }, 2_000);
        assert_eq!(noted(&gate, b"buy").as_deref(), Some("gate.carry_payer_not_bound|true"));
        assert_eq!(written(&gate, b"buy"), None);
    }

    /// Correction 5: a hook after a forwarded act is handed no result and enqueues no work from it; after the same
    /// write called directly the hearing pack's work is made, with the result.
    #[test]
    fn a_hook_after_a_forward_is_handed_no_result_and_enqueues_nothing() {
        let dir = tempfile::tempdir().expect("a temporary folder");
        let mut gate = installed(&dir);
        let hook_work = |call: &crate::types::CallId| {
            let key = [call.0.to_stored().as_slice(), b"listener.after_write", &0u32.to_be_bytes()].concat();
            core_run::pack_work_id(&Name::new("listener"), &of("listener", "heard"), &key)
        };
        let (_, direct) = done(call_framed(&mut gate, "write directly", &of("target", "write"), ActInput { args: b"direct".to_vec(), ..ActInput::default() }, home(), at(2_000)));
        assert!(core_run::read_work(&gate.store.snapshot(), hook_work(&direct.call)).is_some(), "after a direct write the hook's work is made");
        owner_runs(&mut gate, "start", b"heard", ask("target.write", b"forwarded"), 3_000);
        let forwarded = receipts_of(&gate, &of("target", "write")).into_iter().find(|r| r.carried.is_some()).expect("the forward landed");
        assert_eq!(core_run::read_work(&gate.store.snapshot(), hook_work(&forwarded.call)), None, "after a forward no work of the hook's is made");
    }

    /// Correction 7 [RUN 2]: a member's forward that would wait for an ask is refused `gate.carry_would_hold`, so no
    /// held act outlives its session (probe 4 turned).
    #[test]
    fn todays_limit_a_forward_that_would_be_held_is_refused_until_held_forwards_are_built() {
        let dir = tempfile::tempdir().expect("a temporary folder");
        let mut gate = installed(&dir);
        let (bob, device, key) = second_person(&mut gate);
        let give = core_grant::fold::Give {
            holder: Holder::person(bob),
            role: None,
            powers: [of("relay", "start"), of("target", "send")].into_iter().collect(),
            reach: core_grant::Reach::At(home()),
            kind: core_grant::GrantKind::Ordinary,
            line_maxima: Default::default(),
            widens: None,
        };
        done(crate::g1::call(&mut gate, "give bob the relay and the send", "grant.give", &give, crate::open::vault_place(), at(1_500)));
        never_asks(&mut gate, bob, core_checkin::classes::REVERSIBLE_WORK, at(1_510));
        let args = postcard::to_allocvec(&(b"bob".to_vec(), ask("target.send", b"bob"))).expect("a test value encodes");
        done(call_signed_at(&mut gate, &device, &key, "bob starts", &of("relay", "start"), ActInput { args, ..ActInput::default() }, home(), at(2_000)));
        let _ = gate.tick(at(2_010), crate::tick::TickBudget::default());
        assert_eq!(noted(&gate, b"bob").as_deref(), Some("gate.carry_would_hold|true"));
        assert!(core_rows::store::View::scan(&gate.store.snapshot(), &crate::kinds::TABLE_HELD, b"").is_empty(), "no held act stands");
    }

    /// Correction 8 [RUN 2]: a forward keeps no answer, so no repeat of its id and no later try is served one.
    #[test]
    fn todays_limit_a_forward_keeps_no_answer_until_the_forward_door_serves_kept_ones() {
        let dir = tempfile::tempdir().expect("a temporary folder");
        let mut gate = installed(&dir);
        owner_runs(&mut gate, "start", b"kept", ask("target.write", b"kept"), 2_000);
        let receipt = receipts_of(&gate, &of("target", "write")).into_iter().find(|r| r.carried.is_some()).expect("the forward landed");
        let kept = core_gate::commit::find_call(&gate.store.snapshot(), &receipt.call).expect("the call's row stands");
        assert_eq!(kept.answer, None, "the forward's answer is kept nowhere");
    }

    /// Correction 9 [RUN 3]: the bridge's step is handed the forward's answer, and a step that read one writes no
    /// row of its own: it is refused `gate.carry_answer_not_kept`, and the bridge keeps nothing of the answer.
    #[test]
    fn todays_limit_a_step_handed_a_forwards_answer_keeps_no_row_of_it() {
        let dir = tempfile::tempdir().expect("a temporary folder");
        let mut gate = installed(&dir);
        let report = owner_runs(&mut gate, "start", b"keep", Ask { keep: true, ..ask("target.write", b"keep") }, 2_000);
        assert!(written(&gate, b"keep").is_some(), "the forward itself landed");
        assert_eq!(noted(&gate, b"keep"), None, "the step kept nothing of the answer");
        let _ = report;
        let steps: Vec<_> = receipts_of(&gate, &of("relay", "step")).into_iter().map(|r| (r.end, r.word)).collect();
        assert_eq!(steps, vec![(crate::types::ReceiptEnd::Refused, Some(core_gate_read::carry::words::CARRY_ANSWER_NOT_KEPT))], "the step's act is refused by the word");
    }

    /// The same door for what a step leaves for its next try: a step handed a forward's answer leaves none of it.
    #[test]
    fn todays_limit_a_step_handed_a_forwards_answer_leaves_none_for_its_next_try() {
        let dir = tempfile::tempdir().expect("a temporary folder");
        let mut gate = installed(&dir);
        owner_runs(&mut gate, "start", b"leave", Ask { leave: true, ..ask("target.write", b"leave") }, 2_000);
        let steps: Vec<_> = receipts_of(&gate, &of("relay", "step")).into_iter().map(|r| (r.end, r.word)).collect();
        assert_eq!(steps, vec![(crate::types::ReceiptEnd::Refused, Some(core_gate_read::carry::words::CARRY_ANSWER_NOT_KEPT))]);
    }

    /// The confused deputy stays shut (probe 6 kept for a forward): Bob may start the relay's run but holds no
    /// power of the target's; his forward is judged on his own power and refused by Grant's word.
    #[test]
    fn a_callers_forward_is_judged_on_the_callers_own_power() {
        let dir = tempfile::tempdir().expect("a temporary folder");
        let mut gate = installed(&dir);
        let (bob, device, key) = second_person(&mut gate);
        let give = core_grant::fold::Give {
            holder: Holder::person(bob),
            role: None,
            powers: [of("relay", "start")].into_iter().collect(),
            reach: core_grant::Reach::At(home()),
            kind: core_grant::GrantKind::Ordinary,
            line_maxima: Default::default(),
            widens: None,
        };
        done(crate::g1::call(&mut gate, "give bob the relay", "grant.give", &give, crate::open::vault_place(), at(1_500)));
        never_asks(&mut gate, bob, core_checkin::classes::REVERSIBLE_WORK, at(1_510));
        let args = postcard::to_allocvec(&(b"deputy".to_vec(), ask("target.write", b"deputy"))).expect("a test value encodes");
        done(call_signed_at(&mut gate, &device, &key, "bob starts", &of("relay", "start"), ActInput { args, ..ActInput::default() }, home(), at(2_000)));
        let _ = gate.tick(at(2_010), crate::tick::TickBudget::default());
        assert_eq!(noted(&gate, b"deputy"), Some(format!("{}|true", core_grant::words::MISSING_POWER)));
        assert_eq!(written(&gate, b"deputy"), None);
    }

    /// ADMISSION (design part a): an install is refused when a carry names a direct-only verb, lives with a try, or
    /// carries reads only over a write.
    #[test]
    fn a_carry_over_a_direct_only_verb_a_try_or_a_write_under_reads_only_is_not_admitted() {
        let dir = tempfile::tempdir().expect("a temporary folder");
        let mut gate = installed(&dir);
        let _ = owner(&gate);
        let bridge = |n: u32, targets: Vec<core_pack_api::VerbPattern>, reads_only: bool, live: core_pack_api::CarryLive| {
            let name = format!("bridge{n}");
            let mut d = core_pack_api::Declaration::new(Name::parse(&name).expect("a name"), core_pack_api::Version::new(1, 0, 0));
            d.body = core_pack_api::BodyForm::Compiled;
            d.effects = vec![core_pack_api::EffectDecl { name: of(&name, "keep"), guarded: false }];
            let form = of(&name, "form");
            d.verbs = vec![core_pack_api::VerbDecl::write(of(&name, "start"), form.clone(), form, core_checkin::classes::REVERSIBLE_WORK, core_pack_api::Undo::OneWay, &[of(&name, "keep")])];
            d.carries = vec![core_pack_api::CarryDecl { entry: of(&name, "start"), targets, reads_only, live }];
            d
        };
        use core_pack_api::{CarryLive, VerbPattern};
        let cases = [
            bridge(1, vec![VerbPattern::Exact(Name::new("grant.give"))], false, CarryLive::Run),
            bridge(2, vec![VerbPattern::Exact(of("target", "write"))], false, CarryLive::Try),
            bridge(3, vec![VerbPattern::Exact(of("target", "write"))], true, CarryLive::Run),
            bridge(4, vec![VerbPattern::Exact(of("relay", "start"))], false, CarryLive::Run),
        ];
        for (n, decl) in cases.into_iter().enumerate() {
            let frame = ActInput { args: decl.encode(), ..ActInput::default() };
            match call_framed(&mut gate, &format!("install {}", decl.name), &Name::new("pack.install"), frame, crate::open::vault_place(), at(2_000 + n as u64)) {
                crate::types::CallAnswer::Refused { refusal, .. } => assert_eq!(refusal.word, core_pack::words::CARRY_NOT_ADMITTED, "{}: {refusal}", decl.name),
                other => panic!("{} was installed: {other:?}", decl.name),
            }
        }
    }
}
