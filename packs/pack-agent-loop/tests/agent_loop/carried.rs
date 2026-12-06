//! The loop's carried step (`body::carry::carried_step`) through the base host and the real Gate, driven by a
//! bridge pack of these tests: no seat's try reaches a carry session yet (need CARRY-SEAT), so a bridge whose entry a
//! person calls runs the step in its own run, as the core's page "Carried calls" builds it. The caller is a member
//! (an agent's own call of the entry asks the Owner today, and a held call opens no session); the bridge and this
//! pack hold no power of the target.

use super::stand_ins::home;
use core_gate::types::Receipt;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::checkin::classes::{OUTBOUND_SEND, REVERSIBLE_WORK, STANDING_GRANT_WORK};
use core_pack_api::decls::grant::powers::{READ, WORK};
use core_pack_api::decls::grant::roles::MEMBER;
use core_pack_api::rows::store::{Batch, Draft, KindDecl, RowKey, Shape, View};
use core_pack_api::{ActContext, ActInput, Answer, BodyForm, Callers, CarryDecl, CarryLive, CompiledBody, CoreCalls, Declaration, EffectDecl, EnqueueWork, HookOutcome, HookPoint, NextMove, Pin, PortAnswer, PortCall, PortDecl, PortOperation, Reach, RolePreset, Undo, VerbDecl, VerbPattern, Version, WorkDecl, WorkTry};
use pack_agent_loop::body::carry::{CarriedCall, carried_step};
use pack_agent_loop::words;
use proofs_host::{Build, LetIn, Vault};

fn of(pack: &str, item: &str) -> Name {
    Name::parse(&format!("{pack}.{item}")).expect("a name of a test pack")
}

/// The target: a write a member holds, a write nobody but the Owner holds, and a send that always asks.
fn target() -> Declaration {
    let mut d = Declaration::new(Name::new("target"), Version::new(1, 0, 0));
    d.body = BodyForm::Compiled;
    d.kinds = vec![KindDecl::new(of("target", "file"), of("target", "file"), Shape::Table)];
    d.effects = vec![EffectDecl { name: of("target", "keep"), guarded: false }];
    let form = of("target", "form");
    let write = |verb: &str, class, undo| VerbDecl::write(of("target", verb), form.clone(), form.clone(), class, undo, &[of("target", "keep")]);
    d.verbs = vec![write("write", REVERSIBLE_WORK, Undo::Unstated), write("private", REVERSIBLE_WORK, Undo::Unstated), write("send", OUTBOUND_SEND, Undo::OneWay)];
    d.words.role_presets = vec![RolePreset { role: MEMBER, powers: vec![of("target", "write"), of("target", "send")] }];
    d
}

struct Target;

impl CompiledBody for Target {
    fn pin(&self) -> Pin {
        target().pin()
    }
    fn call(&self, _: &Name, cx: &ActContext, _: &dyn View, input: &[u8], _: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let args = postcard::from_bytes::<ActInput>(input).map_err(|_| Refusal::new(of("target", "bad_input"), "no frame"))?.args;
        let row = Draft::of(RowKey::new(of("target", "file"), args), of("target", "file"), cx.place, &cx.actor.id);
        Ok(Answer { output: b"written".to_vec(), batch: Batch::new().put(row), ..Answer::default() })
    }
    fn hook(&self, _: &Name, _: &ActContext, _: &dyn View, _: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

/// The bridge: `bridge.start` (its carry entry, a member's power) enqueues one run of `bridge.step` per call, whose
/// try runs the loop's carried step on the call it was handed.
fn bridge() -> Declaration {
    let mut d = Declaration::new(Name::new("bridge"), Version::new(1, 0, 0));
    d.body = BodyForm::Compiled;
    d.kinds = vec![KindDecl::new(of("bridge", "seen"), of("bridge", "seen"), Shape::Table)];
    d.effects = vec![EffectDecl { name: of("bridge", "keep"), guarded: false }];
    d.ports_offered = vec![PortDecl::new(of("bridge", "seat"), of("bridge", "form"), of("bridge", "form")).with(PortOperation::new(of("bridge", "seat_run"), Reach::Inside, of("bridge", "form"), of("bridge", "form")))];
    d.grant_asked.powers = [READ, WORK, of("bridge", "step")].into_iter().collect();
    let form = of("bridge", "form");
    let start = VerbDecl::write(of("bridge", "start"), form.clone(), form.clone(), REVERSIBLE_WORK, Undo::Unstated, &[of("bridge", "keep")]);
    let step = VerbDecl::write(of("bridge", "step"), form.clone(), form, STANDING_GRANT_WORK, Undo::Unstated, &[of("bridge", "keep")]).calling(of("bridge", "seat"), of("bridge", "seat_run"));
    d.verbs = vec![start, VerbDecl { callers: Callers::CoreOnly, ..step }];
    d.work = vec![WorkDecl::new(of("bridge", "step"))];
    d.carries = vec![CarryDecl { entry: of("bridge", "start"), targets: vec![VerbPattern::Under(Name::new("target"))], reads_only: false, live: CarryLive::Run }];
    d.words.role_presets = vec![RolePreset { role: MEMBER, powers: vec![of("bridge", "start")] }];
    d
}

struct Bridge;

impl CompiledBody for Bridge {
    fn pin(&self) -> Pin {
        bridge().pin()
    }
    fn call(&self, name: &Name, cx: &ActContext, _: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let bad = || Refusal::new(of("bridge", "bad_input"), "no call");
        if *name == of("bridge", "start") {
            let args = postcard::from_bytes::<ActInput>(input).map_err(|_| bad())?.args;
            let (key, call): (Vec<u8>, CarriedCall) = postcard::from_bytes(&args).map_err(|_| bad())?;
            return Ok(Answer { work: vec![EnqueueWork { kind: of("bridge", "step"), key, bytes: postcard::to_allocvec(&call).expect("plain data") }], ..Answer::default() });
        }
        let tr = WorkTry::read(input)?;
        let call: CarriedCall = postcard::from_bytes(&tr.bytes).map_err(|_| bad())?;
        if tr.key.starts_with(b"by-the-seat") {
            // The seat's place: the step runs in a fill this try calls, as `loop.seat.run` runs in the dispatcher's.
            let filled = PortCall::new(of("bridge", "seat"), of("bridge", "seat_run")).filled_by(Name::new("seat"));
            let seen = match core.call_port(&filled, &tr.bytes, None) {
                PortAnswer::Refused(refusal) => refusal.word.to_string(),
                other => String::from_utf8_lossy(&other.answered()?).to_string(),
            };
            return Ok(Answer { batch: Batch::new().put(Draft::of(RowKey::new(of("bridge", "seen"), tr.key), of("bridge", "seen"), cx.place, &seen)), next: NextMove::Done, ..Answer::default() });
        }
        carried_step(core, &call)
    }
    fn hook(&self, _: &Name, _: &ActContext, _: &dyn View, _: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

/// A seat of these tests in the place `loop.seat.run` holds: a fill of a port, called inside the bridge's try. It
/// says whether it reached a carry session and runs the loop's carried step on the call it was handed.
fn seat() -> Declaration {
    let mut d = Declaration::new(Name::new("seat"), Version::new(1, 0, 0));
    d.body = BodyForm::Compiled;
    d.verbs = vec![VerbDecl::read(of("seat", "run"), of("bridge", "form"), of("bridge", "form")).filling(of("bridge", "seat"), of("bridge", "seat_run"))];
    d.ports_filled = vec![of("bridge", "seat")];
    d.grant_asked.powers = [of("seat", "run")].into_iter().collect();
    d
}

struct Seat;

impl CompiledBody for Seat {
    fn pin(&self) -> Pin {
        seat().pin()
    }
    fn call(&self, _: &Name, cx: &ActContext, _: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let bad = || Refusal::new(of("seat", "bad_input"), "no call");
        let args = core_pack_api::read_input(&seat().verbs[0], &cx.place, input)?.args;
        let call: CarriedCall = postcard::from_bytes(&args).map_err(|_| bad())?;
        let session = core.carry_session().is_some();
        let step = carried_step(core, &call).map(|_| "ended").unwrap_or("refused");
        Ok(Answer { output: format!("session={session} step={step}").into_bytes(), ..Answer::default() })
    }
    fn hook(&self, _: &Name, _: &ActContext, _: &dyn View, _: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

fn vault() -> (Vault, LetIn) {
    let mut vault = Vault::open(Build::default().with_pack(target(), Target).with_pack(seat(), Seat).with_pack(bridge(), Bridge));
    for declaration in [target(), seat(), bridge()] {
        let report = vault.install(&declaration);
        assert!(report.refused.is_empty(), "{:?}", report.refused);
    }
    let member = vault.let_in("member", Some(home()));
    (vault, member)
}

fn call(verb: Name, args: &[u8]) -> CarriedCall {
    CarriedCall { verb, args: args.to_vec(), place: None }
}

/// One person's call of the bridge's entry, then the ticks that run its step: what those ticks refused.
fn start(vault: &mut Vault, by: Option<&LetIn>, key: &[u8], call: CarriedCall) -> Vec<Refusal> {
    let answer = match by {
        Some(person) => vault.call_as(&person.key, of("bridge", "start"), &(key.to_vec(), call), home()),
        None => vault.owner_answer(of("bridge", "start"), &(key.to_vec(), call), home()),
    };
    assert!(matches!(answer, core_gate::types::CallAnswer::Done { .. }), "the entry is called: {answer:?}");
    vault.ticks_and_refusals(3).1
}

fn receipts_of(vault: &mut Vault, verb: &Name) -> Vec<Receipt> {
    let table = Name::new("gate.receipt");
    vault.stored_rows().into_iter().filter(|(key, _)| key.table == table).filter_map(|(_, row)| row.read_in_form::<Receipt>().ok()).filter(|receipt| &receipt.verb == verb).collect()
}

fn written(vault: &mut Vault, args: &[u8]) -> bool {
    vault.stored_rows().iter().any(|(key, _)| key.table == of("target", "file") && key.key == args)
}

/// Sentence 1 as far as the core allows it (ONE FORWARD A STEP): TWO INDEPENDENT STEPS, two calls of the bridge's
/// entry and two works, each forwarding one call, end with two receipts that name the caller as actor and the bridge
/// on the carriage. Nothing here splits one program into steps or journals between them: that is the seat's run
/// (CARRY-SEAT, G23). Neither the bridge nor this pack holds the target's power.
#[test]
fn two_independent_steps_each_forward_one_call_and_land_two_acts_of_the_member_carried_by_the_bridge() {
    let (mut vault, member) = vault();
    start(&mut vault, Some(&member), b"step-1", call(of("target", "write"), b"one"));
    start(&mut vault, Some(&member), b"step-2", call(of("target", "write"), b"two"));
    let landed = receipts_of(&mut vault, &of("target", "write"));
    assert_eq!(landed.len(), 2, "two acts: {landed:?}");
    for receipt in &landed {
        assert_eq!(receipt.actor.id, member.person.0, "the member is the actor");
        assert_eq!(receipt.carried.as_ref().map(|carried| carried.bridge.clone()), Some(Name::new("bridge")), "the bridge is on the carriage");
    }
    assert!(written(&mut vault, b"one") && written(&mut vault, b"two"));
}

/// A forward the caller's own Grant does not hold is refused as the caller's own call would be: the bridge's Grant and
/// this pack's add nothing.
#[test]
fn a_forward_the_members_grant_does_not_hold_is_refused_as_the_members_own() {
    let (mut vault, member) = vault();
    start(&mut vault, Some(&member), b"step-1", call(of("target", "private"), b"private"));
    let refused = receipts_of(&mut vault, &of("target", "private"));
    assert!(!refused.is_empty() && refused.iter().all(|receipt| receipt.word == Some(Name::new("grant.missing_power")) && receipt.actor.id == member.person.0), "{refused:?}");
    assert!(!written(&mut vault, b"private"));
}

/// The Owner's forward through a bridge asks as a member's would, and the Gate refuses an ask under a forward: the
/// Owner calls the target directly.
#[test]
fn the_owners_send_through_the_bridge_is_refused_carry_would_hold() {
    let (mut vault, _) = vault();
    start(&mut vault, None, b"owner", call(of("target", "send"), b"sent"));
    let refused = receipts_of(&mut vault, &of("target", "send"));
    assert!(!refused.is_empty() && refused.iter().all(|receipt| receipt.word == Some(Name::new("gate.carry_would_hold"))), "{refused:?}");
    assert!(!written(&mut vault, b"sent"));
}

/// A step whose call names a verb of the loop's own forwards nothing and GIVES UP its work with the loop's word: a
/// refused try of a work not taken again would stand failed and wait for a person; this one ends, and nothing waits.
/// The word is the door: with the check gone the forward is refused unstored and the try ends with no word.
#[test]
fn a_step_whose_call_names_a_verb_of_the_loop_gives_up_its_work_with_the_loops_word_and_nothing_waits() {
    let (mut vault, member) = vault();
    let refused = start(&mut vault, Some(&member), b"step-1", call(pack_agent_loop::verbs::STEPS, b"steps"));
    assert!(refused.is_empty(), "the try gives up, it is not refused: {refused:?}");
    // Run's row of the work (its stored form carries names): the try ended with the word, and the work is over as a
    // cancelled one is (a refused try would leave it `Failed`, which a person can ask again).
    let holds = |body: &[u8], text: &str| body.windows(text.len()).any(|window| window == text.as_bytes());
    let work: Vec<Vec<u8>> = vault.stored_rows().into_iter().filter(|(key, row)| key.table.as_str() == "run.work" && holds(&row.body, "bridge.step")).map(|(_, row)| row.body).collect();
    assert!(work.len() == 1 && holds(&work[0], words::CARRY_OWN_PACK.as_str()) && holds(&work[0], "Cancelled"), "the work gave up with the loop's word");
    let waiting = vault.stored_rows().into_iter().filter(|(key, _)| ["run.pack_work", "gate.held", "run.wait"].contains(&key.table.as_str())).count();
    assert_eq!(waiting, 0, "nothing waits");
}

/// TODAY'S LIMIT (need CARRY-SEAT): the loop's step run in a seat's place, a fill called inside a bridge's live run
/// as `loop.seat.run` is called inside the dispatcher's try, reaches no carry session: its forward is refused
/// `gate.not_a_carry_entry` (shown by the probe of this need) and lands nothing. When this turns, the seat can carry.
#[test]
fn todays_limit_the_loops_step_in_a_seats_fill_reaches_no_carry_session_and_lands_nothing_carry_seat() {
    let (mut vault, member) = vault();
    let refused = start(&mut vault, Some(&member), b"by-the-seat", call(of("target", "write"), b"by the seat"));
    assert!(refused.is_empty(), "{refused:?}");
    let seen: Vec<String> = vault.stored_rows().into_iter().filter(|(key, _)| key.table == of("bridge", "seen")).filter_map(|(_, row)| postcard::from_bytes(&row.body).ok()).collect();
    assert_eq!(seen, vec!["session=false step=ended".to_string()], "the fill reaches no session");
    assert!(!written(&mut vault, b"by the seat") && receipts_of(&mut vault, &of("target", "write")).is_empty(), "nothing landed");
}
