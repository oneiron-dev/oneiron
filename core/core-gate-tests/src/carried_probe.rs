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

// ---------------------------------------------------------------------------------------------
// Need G34, run c-carried-1: the corrections of the design's reading (DESIGN-READING lines 1 to 12), each a door
// of a forward over a carry session (fixtures in `crate::carried_call`). A test named `todays_limit_` shows a case
// the door refuses whole until a later run of the carried call opens it.
// ---------------------------------------------------------------------------------------------

mod forward {
    use crate::carried_call::{Ask, ask, home, installed, noted, of, owner_runs, written};
    use crate::g1::{at, call_signed_at, done, never_asks, second_person};
    use core_base::register::Name;
    use core_decls::grant::Holder;
    use core_pack_api::ActInput;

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
}
