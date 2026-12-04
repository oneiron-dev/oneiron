//! Need G22 through the base host: the whole life of a declarative job of a pack with no body. Declared in the build,
//! installed by the Owner's own verb, armed by a person for a Memory entity they are shown, fired once at its time,
//! lapsed when the vault was closed past one cadence, and switched off by the pack's Bool key, after which nothing
//! fires and its row is gone. Only `open`, `call`, `tick` and `close`; nothing writes a row or arms a job by hand.

use core_base::register::Name;
use core_gate::core_body::part_a::memory::PutEntityInput;
use core_gate::core_body::part_a::schedule::ArmJob;
use core_gate::tick::TickBudget;
use core_gate::types::{CallAnswer, CallId};
use core_pack_api::decls::grant::powers;
use core_pack_api::decls::schedule::{ArgSource, JobDecl, LapseAfter, Trigger, When};
use core_pack_api::decls::setting::{CompareRule, KeyDecl, SlotValue, Value};
use core_pack_api::{ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl, HookOutcome, HookPoint, Pin, Undo, VerbDecl, Version};
use core_rows::scope::{Moment, Place};
use core_rows::store::{Batch, Draft, KindDecl, RowKey, Shape, View};
use host_node::Host;
use proofs_host::{Machine, frame, owner_call};
use std::sync::Arc;

const BELL: Name = Name::new("bell");
const RUNG: Name = Name::new("bell.rung");
const RING: Name = Name::new("bell.ring");
const CLOCK: Name = Name::new("clock");
const CHIME: Name = Name::new("clock.chime");
const ON: Name = Name::new("clock.chime.on");
const MARKET: &[u8] = b"the market";

fn bell() -> Declaration {
    let mut d = Declaration::new(BELL, Version::new(1, 0, 0));
    d.body = BodyForm::Compiled;
    d.kinds = vec![KindDecl::new(RUNG, RUNG, Shape::Table)];
    let keep = Name::new("bell.keep");
    d.effects = vec![EffectDecl { name: keep.clone(), guarded: false }];
    let form = Name::new("bell.form");
    d.verbs = vec![VerbDecl::write(RING, form.clone(), form, Name::new("checkin.class.reversible_work"), Undo::ByVerb { verb: RING }, &[keep])];
    d
}

/// The pack with no body: one job that calls `bell.ring` with the arming's subject, switched by its own Bool key,
/// armed by a holder of `memory.write` at its subject, lapsing after one cadence.
fn clock() -> Declaration {
    let mut d = Declaration::new(CLOCK, Version::new(1, 0, 0));
    d.body = BodyForm::None;
    d.keys = vec![KeyDecl::new(ON, Value::Bool(true), Value::Bool(false), CompareRule::FalseIsStricter)];
    d.grant_asked.powers.insert(RING);
    d.jobs = vec![
        JobDecl::new(CHIME, When::PerArming)
            .at_its_subject()
            .armed_under(powers::WORK)
            .may_be_taken_again()
            .calls(RING, vec![ArgSource::Subject])
            .switched_by(ON)
            .lapse_after(LapseAfter::Cadence),
    ];
    d
}

/// Writes one row for each call, naming the subject it was handed.
struct BellBody;

impl CompiledBody for BellBody {
    fn pin(&self) -> Pin {
        bell().pin()
    }
    fn call(&self, _: &Name, cx: &ActContext, view: &dyn View, input: &[u8], _core: &dyn CoreCalls) -> Result<Answer, core_base::register::Refusal> {
        let frame: ActInput = postcard::from_bytes(input).map_err(|_| core_base::register::Refusal::new(Name::new("bell.bad_input"), "not a frame"))?;
        let about: core_base::fingerprint::Id = postcard::from_bytes(&frame.args).map_err(|_| core_base::register::Refusal::new(Name::new("bell.bad_input"), "not a subject"))?;
        let number = view.scan(&RUNG, b"").len();
        let line = format!("about the market: {}", about == market());
        Ok(Answer { batch: Batch::new().put(Draft::of(RowKey::new(RUNG, format!("{number:04}").into_bytes()), RUNG, cx.place, &line)), ..Answer::default() })
    }
    fn hook(&self, _: &Name, _: &ActContext, _: &dyn View, _: &HookPoint) -> Result<Vec<HookOutcome>, core_base::register::Refusal> {
        Ok(Vec::new())
    }
}

fn market() -> core_base::fingerprint::Id {
    core_rows::memory::entity_id(&Name::new("memory.contact"), MARKET).0
}

fn opened(m: &Machine) -> Host {
    let mut opening = m.opening();
    opening.compiled = vec![bell(), clock()];
    opening.bodies = vec![Arc::new(BellBody)];
    proofs_host::open(opening)
}

fn vault() -> Place {
    core_vault::log::log_place()
}

/// A call of the Owner whose frame carries `place`, for a verb that reads its place from its input.
fn owner_at<T: serde::Serialize>(host: &mut Host, name: &str, verb: &'static str, args: &T, place: Place) -> CallAnswer {
    let input = ActInput { place: Some(place), args: postcard::to_allocvec(args).expect("plain data"), ..ActInput::default() }.encode();
    host.call_with_this_machines_key(CallId::of(&[name.as_bytes()]), Name::new(verb), input, place).expect("this machine keeps the Owner's key")
}

fn done(answer: CallAnswer) {
    assert!(matches!(answer, CallAnswer::Done { .. }), "the call is done: {answer:?}");
}

/// The rows of `table` in the CLOSED vault, as stored.
fn rows_of(m: &Machine, table: &Name) -> Vec<core_rows::store::Row> {
    m.stored_rows().into_iter().filter(|(key, _)| &key.table == table).map(|(_, row)| row).collect()
}

/// The lines `bell.ring` wrote, one for each call, in the closed vault.
fn rung(m: &Machine) -> Vec<String> {
    rows_of(m, &RUNG).into_iter().filter_map(|row| row.read::<String>()).collect()
}

/// The due rows of the closed vault (Schedule's table, `core_schedule::TABLE_DUE`).
fn due_rows(m: &Machine) -> usize {
    rows_of(m, &Name::new("schedule.due")).len()
}

fn quiet_tick(host: &mut Host) {
    let report = host.tick(TickBudget::default());
    assert!(report.refused.iter().all(|r| r.word.as_str() == "schedule.past_its_window"), "{:?}", report.refused);
}

#[test]
fn a_declared_job_is_installed_armed_by_a_person_fired_once_lapsed_and_switched_off_through_the_base_host() {
    let m = Machine::new();
    let mut host = opened(&m);
    for (n, decl) in [bell(), clock()].into_iter().enumerate() {
        let answer = host.call_with_this_machines_key(CallId::of(&[format!("install {n}").as_bytes()]), Name::new("pack.install"), frame(decl.encode()), vault());
        done(answer.expect("the Owner's key"));
    }
    m.at(1_500);
    quiet_tick(&mut host);
    let entity = PutEntityInput {
        kind: Name::new("memory.contact"),
        origin: MARKET.to_vec(),
        label: "a market".into(),
        fields: Default::default(),
        level: core_rows::scope::level::PRIVATE,
        written_from: Vec::new(),
    };
    done(owner_at(&mut host, "the market", "memory.put_entity", &entity, vault()));
    // Armed by a person (the Owner), every 10 s from 5 s, for the entity they are shown.
    let arming = ArmJob { job: CHIME, subject: Some(market()), trigger: Some(Trigger::Every { period_ms: 10_000, first: Some(Moment(5_000)) }) };
    m.at(2_000);
    done(owner_at(&mut host, "arm the chime", "schedule.arm", &arming, vault()));
    m.at(4_999);
    quiet_tick(&mut host);
    host.close();
    assert!(rung(&m).is_empty(), "nothing before its time");
    let mut host = opened(&m);
    m.at(5_000);
    quiet_tick(&mut host);
    m.at(5_001);
    quiet_tick(&mut host);
    host.close();
    assert_eq!(rung(&m), ["about the market: true"], "fired once, with the subject");
    // Closed past more than one cadence: the late occurrence lapses and runs nothing.
    m.at(40_000);
    let mut host = opened(&m);
    quiet_tick(&mut host);
    host.close();
    assert_eq!(rung(&m).len(), 1, "the late occurrence lapsed: {:?}", rung(&m));
    assert_eq!(due_rows(&m), 1, "the arming stands, due at its next time");
    // Switched off by the pack's key: the row is gone and nothing fires at the next times.
    let mut host = opened(&m);
    m.at(41_000);
    owner_call(&mut host, "switch off", "setting.set", &SlotValue { key: ON, place: core_setting::SettingPlace::Vault, value: Value::Bool(false) });
    for ms in [41_001, 50_000, 60_000] {
        m.at(ms);
        quiet_tick(&mut host);
    }
    host.close();
    assert_eq!(rung(&m).len(), 1, "nothing fires while off");
    assert_eq!(due_rows(&m), 0, "the arming ended");
}
