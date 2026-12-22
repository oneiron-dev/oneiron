//! The loop's carried step (`body::carry::carried_step`) through the base host and the real Gate, driven by a
//! bridge pack of these tests: no seat's try reaches a carry session yet (need CARRY-SEAT), so a bridge whose entry a
//! person calls runs the step in its own run, as the core's page "Carried calls" builds it. The caller is a member
//! (an agent's own call of the entry asks the Owner today, and a held call opens no session); the bridge and this
//! pack hold no power of the target.

use super::stand_ins::home;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::checkin::classes::{OUTBOUND_SEND, REVERSIBLE_WORK, STANDING_GRANT_WORK};
use core_pack_api::decls::grant::powers::{READ, WORK};
use core_pack_api::decls::grant::roles::MEMBER;
use core_pack_api::rows::store::{Batch, Draft, KindDecl, RowKey, Shape, View};
use core_pack_api::{ActContext, ActInput, Answer, BodyForm, Callers, CarryDecl, CarryLive, CompiledBody, CoreCalls, Declaration, EffectDecl, EnqueueWork, HookOutcome, HookPoint, NextMove, Pin, PortAnswer, PortCall, PortDecl, PortOperation, Reach, RolePreset, Undo, VerbDecl, VerbPattern, Version, WorkDecl, WorkTry};
use pack_agent_loop::body::carry::{CarriedCall, carried_step};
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

fn written(vault: &mut Vault, args: &[u8]) -> bool {
    vault.stored_rows().iter().any(|(key, _)| key.table == of("target", "file") && key.key == args)
}
