//! A program leaves guarded effects to Check-in, but a forward still cannot reach them.
use core_base::fingerprint::{Id, Purpose};
use core_base::register::{Name, Refusal};
use core_checkin::{classes, effects};
use core_decls::grant::Holder;
use core_gate::call::read_held;
use core_gate::core_body::part_a::memory;
use core_gate::open::{OpenArgs, Start, StoreAt, vault_place};
use core_gate::tick::TickBudget;
use core_gate::{CallAnswer, CallId, CallReq, Gate, Ports, Receipt, ReceiptEnd, Times, judge};
use core_gate_read::carry::words::DIRECT_ONLY;
use core_pack_api::{
    ActContext, ActInput, Answer, BodyForm, Callers, CompiledBody, CoreCalls, Declaration,
    EffectDecl, HookOutcome, HookPoint, InnerCall, Pin, PlaceFrom, Undo, VerbDecl, Version,
};
use core_rows::memory::Source;
use core_rows::scope::{Moment, Place, level};
use core_rows::store::View;
use core_secret::Keystore;
use std::sync::Arc;

const RUN: Name = Name::new("script.run");
const EXECUTE: Name = Name::new("script.execute");
const GUARDED: Name = Name::new("script.guarded");
const LISTED: Name = Name::new("script.listed");
const INTERNAL: Name = Name::new("script.internal");

fn script() -> Declaration {
    let mut d = Declaration::new(Name::new("script"), Version::new(1, 0, 0));
    d.body = BodyForm::Compiled;
    d.effects.push(EffectDecl {
        name: EXECUTE,
        guarded: false,
    });
    d.verbs.push(VerbDecl::write(
        RUN,
        RUN,
        RUN,
        classes::REVERSIBLE_WORK,
        Undo::OneWay,
        &[EXECUTE],
    ));
    d.runs_caller_program.push(RUN);
    for verb in [GUARDED, LISTED] {
        d.verbs.push(VerbDecl::write(
            verb,
            RUN,
            RUN,
            classes::ERASE,
            Undo::OneWay,
            &[effects::ERASE],
        ));
    }
    d.direct_only.push(LISTED);
    d.verbs.push(VerbDecl {
        callers: Callers::CoreOnly,
        ..VerbDecl::read(INTERNAL, RUN, RUN)
    });
    d
}

struct Program(Pin);

impl CompiledBody for Program {
    fn pin(&self) -> Pin {
        self.0.clone()
    }

    fn call(
        &self,
        verb: &Name,
        _: &ActContext,
        _: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        assert_eq!(*verb, RUN, "the target body must not run");
        let frame: ActInput = postcard::from_bytes(input).unwrap();
        let (target, input): (Name, Vec<u8>) = postcard::from_bytes(&frame.args).unwrap();
        match core.call_as_caller(&target, &input) {
            InnerCall::Held(held) => Ok(Answer::waiting_on(held)),
            InnerCall::Refused(refusal) => Err(refusal),
            other => panic!("unexpected answer for {target}: {other:?}"),
        }
    }

    fn hook(
        &self,
        _: &Name,
        _: &ActContext,
        _: &dyn View,
        _: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

fn at(ms: u64) -> Times {
    Times {
        recording: Moment(ms),
        authority: Moment(ms),
    }
}

fn home() -> Place {
    Place::whole_world(Id::of(Purpose::new("test.program_hold"), &[b"home"]))
}

fn frame(gate: &Gate, verb: &Name, args: Vec<u8>, place: Place) -> Vec<u8> {
    let from = gate.tables.verbs.get(verb).unwrap().decl.place;
    ActInput {
        place: (from == PlaceFrom::Input).then_some(place),
        args,
        ..ActInput::default()
    }
    .encode()
}

fn owner(gate: &mut Gate, ms: u64, verb: Name, args: Vec<u8>, place: Place) -> CallAnswer {
    let call = CallId::of(&[verb.as_str().as_bytes(), &ms.to_le_bytes()]);
    let req = CallReq {
        call,
        presented: gate.present_signing_key(call, at(ms)).unwrap(),
        input: frame(gate, &verb, args, place),
        verb,
        for_whom: None,
        place,
    };
    gate.call(req, at(ms))
}

fn done(answer: CallAnswer) -> Vec<u8> {
    let CallAnswer::Done { output, .. } = answer else {
        panic!("expected done: {answer:?}")
    };
    output
}

fn installed() -> Gate {
    let d = script();
    let mut gate = Gate::open(OpenArgs {
        store: StoreAt::InMemory,
        keystore: Keystore::in_memory(),
        compiled: vec![d.clone()],
        bodies: vec![Arc::new(Program(d.pin()))],
        ports: Ports::default(),
        start: Start::OwnersKey,
        first_person: "Owner".into(),
        times: at(1000),
    })
    .unwrap();
    let install = Name::new("pack.install");
    done(owner(&mut gate, 1100, install, d.encode(), vault_place()));
    let report = gate.tick(at(1200), TickBudget::default());
    assert!(report.refused.is_empty(), "{:?}", report.refused);
    gate
}

fn run(gate: &mut Gate, target: &Name, args: Vec<u8>) -> CallAnswer {
    let input = frame(gate, target, args, home());
    let program = postcard::to_allocvec(&(target, input)).unwrap();
    owner(gate, 2000, RUN, program, home())
}

fn receipts(gate: &Gate, target: &Name) -> Vec<Receipt> {
    gate.store
        .snapshot()
        .scan(&core_gate::kinds::TABLE_RECEIPT, b"")
        .into_iter()
        .map(|(_, row)| row.read_in_form::<Receipt>().unwrap())
        .filter(|r| r.verb == *target)
        .collect()
}

#[test]
fn listed_guarded_verb_non_holder_entry_and_core_write_stop_before_an_inner_act() {
    for target in [LISTED, INTERNAL, Name::new("grant.give")] {
        let mut gate = installed();
        let answer = run(&mut gate, &target, vec![]);
        let CallAnswer::Refused { refusal, .. } = answer else {
            panic!("expected {target} to be refused: {answer:?}")
        };
        assert_eq!(refusal.word, DIRECT_ONLY, "{target}");
        assert!(receipts(&gate, &target).is_empty(), "{target}");
    }
}

fn assert_held(gate: &mut Gate, target: Name, args: Vec<u8>) {
    let caller = Holder::person(gate.folded.people.first_person().unwrap());
    let answer = run(gate, &target, args);
    let CallAnswer::Held { receipt, .. } = answer else {
        panic!("the program must wait for {target}: {answer:?}")
    };
    let inner = receipts(gate, &target);
    assert_eq!(inner.len(), 1);
    let inner = &inner[0];
    assert_eq!(inner.end, ReceiptEnd::Held);
    assert_eq!(inner.outer, Some(receipt.call));
    assert_eq!(inner.actor, caller);
    let (act, _) = read_held(&gate.store.snapshot(), &judge::held_of(inner.call)).unwrap();
    assert!(act.reaches.contains(&effects::ERASE));
    let judge::ProvedActor::Carried {
        outer,
        chain,
        owner_grade,
        ..
    } = act.actor.thaw()
    else {
        panic!("expected a nested call")
    };
    assert_eq!(outer, receipt.call);
    assert_eq!(chain, [caller]);
    assert!(!owner_grade);
}

#[test]
fn a_packs_guarded_effect_alone_reaches_check_in() {
    assert_held(&mut installed(), GUARDED, vec![]);
}

#[test]
fn memory_erase_reaches_check_in() {
    let mut gate = installed();
    let record = memory::PutRecordInput {
        kind: core_memory::shapes::KIND_RECORD,
        text: "draft".into(),
        fields: Default::default(),
        source: Source::UserStated,
        level: level::PRIVATE,
        written_from: vec![],
        origin: vec![],
    };
    let args = postcard::to_allocvec(&record).unwrap();
    let key = done(owner(&mut gate, 1500, memory::PUT_RECORD, args, home()));
    assert_held(&mut gate, memory::ERASE, key);
}

#[test]
fn guarded_effects_still_block_forwards() {
    let gate = installed();
    for verb in [memory::ERASE, memory::ERASE_PICKED, GUARDED] {
        let entry = gate.tables.verbs.get(&verb).unwrap();
        assert!(entry.direct_only, "{verb}");
        assert!(!entry.direct_only_in_program, "{verb}");
    }
}
