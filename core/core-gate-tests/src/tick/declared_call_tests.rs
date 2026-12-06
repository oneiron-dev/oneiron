//! Need G22, the doors of "a declarative job calls a verb": each through a rooted vault in a temporary folder, by
//! `open`, `call` and `tick` only. Packs come in by `pack.install`, Grants and roles by the Owner's own verbs; nothing
//! here writes a row or arms a job by hand.
//!
//! Two packs. `bell` has a body and one verb, `bell.ring`, that writes one line of `bell.rung` for each call: the
//! fields it was handed and who the act was judged for. `clock` has NO body: it declares the job `clock.chime`, which
//! calls `bell.ring` with the arming's subject, the pack's own Setting `clock.model` and the pin of its own file
//! `recipes/chime.md`, switched by `clock.chime.on`, armed where it fires by a holder of the power its call is judged
//! under (`bell.ring`, which the Owner adds to the member role). Its subject is a Memory entity the Owner put at
//! home, which bob is shown. `bell.toll` does the same as `bell.ring`, is one-way and
//! reaches a guarded effect, so its firing is held for a yes.

use crate::g1::{at, call, call_framed, call_signed_at, done, refused, second_person};
use crate::open::{OpenArgs, Start, StoreAt, vault_place};
use crate::tick::TickBudget;
use crate::types::{Ports, Times};
use crate::{Gate, judge};
use core_base::fingerprint::{Id, Purpose};
use core_base::register::{Name, Refusal};
use core_decls::grant::powers;
use core_decls::schedule::{ArgSource, JobDecl, Trigger, When};
use core_decls::setting::{CompareRule, KeyDecl, Value};
use core_pack_api::{ActContext, ActInput, Answer, BodyForm, CompiledBody, ContentHash, CoreCalls, Declaration, EffectDecl, FileDecl, HookOutcome, HookPoint, Pin, Undo, VerbDecl, Version};
use core_rows::scope::{Moment, Place};
use core_rows::store::{Batch, Draft, KindDecl, RowKey, Shape, View};
use core_secret::Keystore;
use std::sync::Arc;

const BELL: Name = Name::new("bell");
const RUNG: Name = Name::new("bell.rung");
const RING: Name = Name::new("bell.ring");
const TOLL: Name = Name::new("bell.toll");
const LOUD: Name = Name::new("bell.loud");
const PAY: Name = Name::new("bell.pay");
const PRICE: Name = Name::new("bell.price");
const FORM: Name = Name::new("bell.form");
const CLOCK: Name = Name::new("clock");
const CHIME: Name = Name::new("clock.chime");
const ON: Name = Name::new("clock.chime.on");
const MODEL: Name = Name::new("clock.model");
const RECIPE: &str = "recipes/chime.md";
const RECIPE_BYTES: &[u8] = b"chime the hour";

fn home() -> Place {
    Place::whole_world(Id::of(Purpose::new("test.gate.declared"), &[b"home world"]))
}

/// The id of the entity the Owner puts at a place under `origin` ([`put_entity`]).
fn entity(origin: &[u8]) -> Id {
    core_memory::entity_id(&core_memory::contact::KIND_CONTACT, origin).0
}

fn subject() -> Id {
    entity(b"the market")
}

/// The Owner puts the entity of `origin` at `place`, through `memory.put_entity`.
fn put_entity(gate: &mut Gate, origin: &[u8], place: Place, ms: u64) {
    let input = crate::core_body::part_a::memory::PutEntityInput {
        kind: core_memory::contact::KIND_CONTACT,
        origin: origin.to_vec(),
        label: "a market".into(),
        fields: Default::default(),
        level: core_rows::scope::level::PRIVATE,
        written_from: Vec::new(),
    };
    done(call(gate, &format!("the entity {}", String::from_utf8_lossy(origin)), "memory.put_entity", &input, place, at(ms)));
}

fn bell() -> Declaration {
    let mut d = Declaration::new(BELL, Version::new(1, 0, 0));
    d.body = BodyForm::Compiled;
    d.kinds = vec![KindDecl::new(RUNG, RUNG, Shape::Table)];
    let keep = Name::new("bell.keep");
    d.effects = vec![EffectDecl { name: keep.clone(), guarded: false }, EffectDecl { name: LOUD, guarded: true }];
    d.verbs = vec![
        VerbDecl::write(RING, FORM, FORM, core_checkin::classes::REVERSIBLE_WORK, Undo::ByVerb { verb: RING }, &[keep.clone()]),
        VerbDecl::write(TOLL, FORM, FORM, core_checkin::classes::REVERSIBLE_WORK, Undo::OneWay, &[LOUD]),
        VerbDecl {
            losses: vec![core_decls::setting::Loss::MoneyLeaving],
            money: Some(core_pack_api::MoneyOut { quote: core_pack_api::Quote::Setting { key: PRICE, unit: Name::new("bell.credit") }, payer: core_pack_api::PayerLine::OfPlace }),
            ..VerbDecl::write(PAY, FORM, FORM, core_checkin::classes::REVERSIBLE_WORK, Undo::ByVerb { verb: PAY }, &[keep.clone()])
        },
    ];
    d.keys = vec![KeyDecl::new(PRICE, Value::Int(5), Value::Int(0), CompareRule::SmallerIsStricter)];
    d
}

/// The bodyless pack, with the job as `job` makes it.
fn clock_with(job: JobDecl) -> Declaration {
    let mut d = Declaration::new(CLOCK, Version::new(1, 0, 0));
    d.body = BodyForm::None;
    d.keys = vec![
        KeyDecl::new(ON, Value::Bool(true), Value::Bool(false), CompareRule::FalseIsStricter).at(&[core_decls::setting::PlaceKind::Vault, core_decls::setting::PlaceKind::Project]),
        KeyDecl::new(MODEL, Value::Name(Name::new("clock.small")), Value::Name(Name::new("clock.small")), CompareRule::NotComparable),
    ];
    d.files = vec![FileDecl::of(RECIPE, RECIPE_BYTES)];
    // The power of the verb its job calls, asked for itself (a power is the verb's own name).
    d.grant_asked.powers.insert(RING);
    d.grant_asked.powers.insert(TOLL);
    d.grant_asked.powers.insert(PAY);
    d.jobs = vec![job];
    d
}

fn chime() -> JobDecl {
    chime_calling(RING)
}

/// The chime as a pack declares a call a person arms: under the target's own power, armed under that same power.
fn chime_calling(verb: Name) -> JobDecl {
    chime_under(verb.clone(), verb)
}

/// The chime calling `verb`, declared under `power` and armed by a holder of `power`.
fn chime_under(power: Name, verb: Name) -> JobDecl {
    JobDecl::new(CHIME, When::PerArming)
        .at_its_subject()
        .under_power(power.clone())
        .armed_under(power)
        .may_be_taken_again()
        .calls(verb, vec![ArgSource::Subject, ArgSource::Setting(MODEL), ArgSource::FilePin(RECIPE.into())])
        .switched_by(ON)
}

struct BellBody;

impl CompiledBody for BellBody {
    fn pin(&self) -> Pin {
        bell().pin()
    }
    fn call(&self, _: &Name, cx: &ActContext, view: &dyn View, input: &[u8], _core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let bad = || Refusal::new(Name::new("bell.bad_input"), "not a subject, a model and a pin");
        let frame: ActInput = postcard::from_bytes(input).map_err(|_| bad())?;
        let (about, model, pin): (Id, Name, ContentHash) = postcard::from_bytes(&frame.args).map_err(|_| bad())?;
        let line = format!(
            "about={} model={model} pin={} clock={} here={}",
            about == subject(),
            pin == ContentHash::of(RECIPE_BYTES),
            cx.actor == judge::pack_holder(&CLOCK),
            cx.place == home()
        );
        let number = view.scan(&RUNG, b"").len();
        Ok(Answer { batch: Batch::new().put(Draft::of(RowKey::new(RUNG, format!("{number:04}").into_bytes()), RUNG, cx.place, &line)), ..Answer::default() })
    }
    fn hook(&self, _: &Name, _: &ActContext, _: &dyn View, _: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

/// The build carries both declarations (the clock's keys come with the build, need G194); only the bell has a body.
fn open(dir: &tempfile::TempDir, t: Times, job: &JobDecl) -> Gate {
    let args = OpenArgs {
        store: StoreAt::Folder(dir.path().join("vault")),
        keystore: Keystore::open(&dir.path().join("keys")).expect("the keystore opens"),
        compiled: vec![bell(), clock_with(job.clone())],
        bodies: vec![Arc::new(BellBody)],
        ports: Ports::default(),
        start: Start::OwnersKey,
        first_person: "Ann".to_string(),
        times: t,
    };
    let gate = Gate::open(args).unwrap_or_else(|r| panic!("the vault opens: {r}"));
    assert!(gate.folded.rooted, "the vault is rooted");
    gate
}

/// [`open`] with a build that carries `compiled`.
fn open_carrying(dir: &tempfile::TempDir, t: Times, compiled: Vec<Declaration>) -> Gate {
    let args = OpenArgs {
        store: StoreAt::Folder(dir.path().join("vault")),
        keystore: Keystore::open(&dir.path().join("keys")).expect("the keystore opens"),
        compiled,
        bodies: vec![Arc::new(BellBody)],
        ports: Ports::default(),
        start: Start::OwnersKey,
        first_person: "Ann".to_string(),
        times: t,
    };
    Gate::open(args).unwrap_or_else(|r| panic!("the vault opens: {r}"))
}

/// Both packs installed, the clock with `job`; bob is in, a member at home (he holds `memory.write` there), and the
/// Owner adds `bell.ring` to the member role (not `bell.toll`, not `bell.pay`).
struct Vault {
    gate: Gate,
    bob: (Keystore, core_secret::KeyHandle),
    who: core_people::PersonId,
}

fn installed(dir: &tempfile::TempDir, job: JobDecl) -> Vault {
    installed_carrying(dir, vec![bell(), clock_with(job)])
}

/// [`installed`] with a build that carries `packs`, each installed by the Owner's own verb.
fn installed_carrying(dir: &tempfile::TempDir, packs: Vec<Declaration>) -> Vault {
    let mut gate = open_carrying(dir, at(1_000), packs.clone());
    assert!(gate.folded.rooted, "the vault is rooted");
    let (person, device, key) = second_person(&mut gate);
    let role = crate::core_body::part_b::grant::RoleArgs { holder: core_decls::grant::Holder::person(person), role: core_decls::grant::roles::MEMBER, reach: core_grant::Reach::At(home()) };
    done(call(&mut gate, "member for bob", "grant.give_role", &role, home(), at(1_400)));
    put_entity(&mut gate, b"the market", home(), 1_450);
    for (n, decl) in packs.into_iter().enumerate() {
        let frame = ActInput { args: decl.encode(), ..ActInput::default() };
        done(call_framed(&mut gate, &format!("install {}", decl.name), &Name::new("pack.install"), frame, vault_place(), at(1_500 + n as u64)));
    }
    member_with(&mut gate, &[RING], 1_520);
    quiet_tick(&mut gate, 1_550);
    Vault { gate, bob: (device, key), who: person }
}

/// The Owner gives bob `powers` at home in a Grant of their own (`grant.give`), apart from his member role.
fn give_bob(v: &mut Vault, powers: &[Name], ms: u64) {
    let give = core_grant::fold::Give {
        holder: core_decls::grant::Holder::person(v.who),
        role: None,
        powers: powers.iter().cloned().collect(),
        reach: core_grant::Reach::At(home()),
        kind: core_grant::GrantKind::Ordinary,
        line_maxima: Default::default(),
        widens: None,
    };
    done(call(&mut v.gate, &format!("give bob {powers:?}"), "grant.give", &give, vault_place(), at(ms)));
}

/// The Owner takes back every standing Grant of bob's that names `power` (his member Grant names none).
fn take_back_bobs_grants_of(v: &mut Vault, power: &Name, ms: u64) {
    let shown: crate::core_body::part_b::grant::Shown = postcard::from_bytes(&done(call(&mut v.gate, "show", "grant.show", &(), vault_place(), at(ms))).0).expect("Grant's own list");
    let bobs = core_decls::grant::Holder::person(v.who);
    let named: Vec<_> = shown.grants.into_iter().filter(|(g, s)| g.holder == bobs && g.powers.contains(power) && *s == core_grant::GrantState::Standing).collect();
    assert!(!named.is_empty(), "bob holds {power} by a Grant of its own");
    for (grant, _) in named {
        done(call(&mut v.gate, &format!("take back {:?}", grant.id), "grant.take_back", &core_grant::fold::TakeBack { grant: grant.id }, vault_place(), at(ms + 1)));
    }
}

/// The Owner adds `more` to the member role (Setting's own verb).
fn member_with(gate: &mut Gate, more: &[Name], ms: u64) {
    let Value::Map(mut roles) = role_table_in_force(gate) else { panic!("the role table is a map") };
    let Some(Value::List(member)) = roles.get_mut(core_decls::grant::roles::MEMBER.as_str()) else { panic!("a member row") };
    member.extend(more.iter().map(|p| Value::Name(p.clone())));
    let wider = core_decls::setting::SlotValue { key: core_grant::KEY_ROLE_TABLE, place: core_setting::SettingPlace::Vault, value: Value::Map(roles) };
    done(call(gate, &format!("member with {more:?}"), "setting.set", &wider, vault_place(), at(ms)));
}

/// The role table the Owner set, as it stands.
fn role_table_in_force(gate: &Gate) -> Value {
    let view = gate.store.snapshot();
    core_setting::value_in_force(&view, &gate.tables.keys, &core_grant::KEY_ROLE_TABLE, &core_setting::ReadAt::vault()).expect("the role table reads").value
}

fn quiet_tick(gate: &mut Gate, ms: u64) {
    let report = gate.tick(at(ms), TickBudget::default());
    assert!(report.refused.is_empty(), "{:?}", report.refused);
}

fn bobs_call<T: serde::Serialize>(v: &mut Vault, name: &str, verb: &'static str, form: &T, place: Place, ms: u64) -> crate::types::CallAnswer {
    let frame = ActInput { place: Some(place), args: postcard::to_allocvec(form).expect("a test form encodes"), ..ActInput::default() };
    call_signed_at(&mut v.gate, &v.bob.0, &v.bob.1, name, &Name::new(verb), frame, place, at(ms))
}

fn arming(trigger: Trigger) -> crate::core_body::part_a::schedule::ArmJob {
    crate::core_body::part_a::schedule::ArmJob { job: CHIME, subject: Some(subject()), trigger: Some(trigger) }
}

/// The lines `bell.ring` wrote, one for each call, in order.
fn rung(gate: &Gate) -> Vec<String> {
    gate.store.snapshot().scan(&RUNG, b"").into_iter().filter_map(|(_, row)| row.read::<String>()).collect()
}

fn due_rows(gate: &Gate) -> usize {
    gate.store.snapshot().scan(&core_schedule::TABLE_DUE, b"").into_iter().filter_map(|(_, row)| core_schedule::DueRow::from_row(&row)).filter(|row| row.key().job == CHIME).count()
}

const ONE_LINE: &str = "about=true model=clock.small pin=true clock=true here=true";

mod armer;

/// A bodyless pack's job, armed by a person: each occurrence calls the declared verb once, as the pack's act at the
/// arming's place, with the subject, the Setting's value in force and the file's pin. Nothing fires before its time
/// and an occurrence fires once, across a close and a reopen; a late occurrence runs once (it does not catch up).
#[test]
fn g22_a_person_arms_a_bodyless_packs_job_and_each_occurrence_calls_the_verb_once() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let mut v = installed(&dir, chime());
    done(bobs_call(&mut v, "bob arms", "schedule.arm", &arming(Trigger::Every { period_ms: 10_000, first: Some(Moment(5_000)) }), home(), 2_000));
    quiet_tick(&mut v.gate, 4_999);
    assert!(rung(&v.gate).is_empty(), "nothing before its time");
    quiet_tick(&mut v.gate, 5_000);
    quiet_tick(&mut v.gate, 5_001);
    assert_eq!(rung(&v.gate), [ONE_LINE], "once, with every pinned source");
    drop(v.gate);
    // Closed through three due times: reopened, it runs once, late, and counts on from then.
    let mut gate = open(&dir, at(40_000), &chime());
    quiet_tick(&mut gate, 40_000);
    quiet_tick(&mut gate, 40_001);
    assert_eq!(rung(&gate).len(), 2, "one late run for the missed occurrences: {:?}", rung(&gate));
}

/// The armer's power is asked again at the firing: taken back between the arming and the due time, nothing is
/// called, the row is refused, and nothing fires later.
#[test]
fn g22_a_power_taken_back_between_arming_and_firing_calls_nothing() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let mut v = installed(&dir, chime());
    done(bobs_call(&mut v, "bob arms", "schedule.arm", &arming(Trigger::At(Moment(5_000))), home(), 2_000));
    let shown: crate::core_body::part_b::grant::Shown = postcard::from_bytes(&done(call(&mut v.gate, "show", "grant.show", &(), vault_place(), at(2_100))).0).expect("Grant's own list");
    let bobs = shown.grants.into_iter().filter(|(g, s)| g.role == Some(core_decls::grant::roles::MEMBER) && *s == core_grant::GrantState::Standing);
    for (grant, _) in bobs {
        done(call(&mut v.gate, &format!("take back {:?}", grant.id), "grant.take_back", &core_grant::fold::TakeBack { grant: grant.id }, vault_place(), at(2_200)));
    }
    for ms in [5_000, 5_100, 90_000] {
        v.gate.tick(at(ms), TickBudget::default());
    }
    assert!(rung(&v.gate).is_empty(), "the verb was never called: {:?}", rung(&v.gate));
}

/// The arming power is asked again of the armer, not only whether the armer's Grant stands: the Owner takes
/// `bell.ring` (the arming power, the power the call is judged under) out of the member role while bob's member Grant
/// stands; his armed job then calls nothing.
#[test]
fn g22_an_armer_whose_role_no_longer_gives_the_arming_power_fires_nothing() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let mut v = installed(&dir, chime());
    done(bobs_call(&mut v, "bob arms", "schedule.arm", &arming(Trigger::At(Moment(5_000))), home(), 2_000));
    member_without(&mut v.gate, RING, 2_100);
    for ms in [5_000, 5_100, 90_000] {
        v.gate.tick(at(ms), TickBudget::default());
    }
    assert!(rung(&v.gate).is_empty(), "the verb was never called: {:?}", rung(&v.gate));
}

/// The Owner takes `power` out of the member role; bob's member Grant stands.
fn member_without(gate: &mut Gate, power: Name, ms: u64) {
    let Value::Map(mut roles) = role_table_in_force(gate) else { panic!("the role table is a map") };
    let Some(Value::List(member)) = roles.get_mut(core_decls::grant::roles::MEMBER.as_str()) else { panic!("a member row") };
    member.retain(|p| p != &Value::Name(power.clone()));
    let narrower = core_decls::setting::SlotValue { key: core_grant::KEY_ROLE_TABLE, place: core_setting::SettingPlace::Vault, value: Value::Map(roles) };
    done(call(gate, &format!("member without {power}"), "setting.set", &narrower, vault_place(), at(ms)));
}

/// A firing cut off by a crash right after its act landed is taken again after the reopen: the act is the same act
/// (one per occurrence), so the verb's work is not done a second time.
#[test]
fn g22_a_firing_taken_again_after_a_crash_calls_the_verb_once() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let mut v = installed(&dir, chime());
    done(bobs_call(&mut v, "bob arms", "schedule.arm", &arming(Trigger::At(Moment(5_000))), home(), 2_000));
    crate::tick::tick_until(&mut v.gate, at(5_000), &crate::tick::CORE_JOBS, b"act");
    assert_eq!(rung(&v.gate).len(), 1, "the act landed before the crash");
    drop(v.gate);
    let mut gate = open(&dir, at(5_100), &chime());
    for ms in [5_100, 70_000, 200_000] {
        gate.tick(at(ms), TickBudget::default());
    }
    assert_eq!(rung(&gate), [ONE_LINE], "taken again, the same act: once");
    assert_eq!(due_rows(&gate), 0, "the occurrence was taken again and completed, its one-time row gone");
}

/// What the job did not declare is refused: a power that is not the target's own (the firing is judged under the
/// target's declaration), a job only the core arms, and a person who does not hold the arming power. The refused
/// firing calls nothing.
#[test]
fn g22_a_power_or_an_arming_the_job_did_not_declare_is_refused() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let mut v = installed(&dir, chime_under(powers::WORK, RING));
    done(bobs_call(&mut v, "bob arms", "schedule.arm", &arming(Trigger::At(Moment(5_000))), home(), 2_000));
    let report = v.gate.tick(at(5_000), TickBudget::default());
    assert!(report.refused.iter().any(|r| r.word == core_schedule::words::CALL_NOT_DECLARED), "{:?}", report.refused);
    assert!(rung(&v.gate).is_empty());

    let dir = tempfile::tempdir().expect("a temporary folder");
    let mut v = installed(&dir, chime());
    // Elsewhere bob holds nothing: the arming power is judged where the job fires.
    let elsewhere = Place::whole_world(Id::of(Purpose::new("test.gate.declared"), &[b"elsewhere"]));
    let not_his = refused(bobs_call(&mut v, "bob arms elsewhere", "schedule.arm", &arming(Trigger::At(Moment(5_000))), elsewhere, 2_000));
    assert_eq!(not_his.word, core_grant::words::MISSING_POWER, "{not_his}");
    let core_job = crate::core_body::part_a::schedule::ArmJob { job: core_checkin::JOB_CUTOFF, subject: None, trigger: Some(Trigger::At(Moment(5_000))) };
    assert_eq!(refused(bobs_call(&mut v, "bob arms a core job", "schedule.arm", &core_job, home(), 2_100)).word, core_schedule::words::NOT_ARMABLE);
    assert_eq!(due_rows(&v.gate), 0);
}

/// Need COACH-JOB-SWITCH through the Gate: switched off by the Owner, the armed row is gone at the next tick and the
/// verb is never called; an arming while off is refused with the switch's word.
#[test]
fn g22_a_job_switched_off_is_disarmed_and_never_calls_its_verb() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let mut v = installed(&dir, chime());
    done(bobs_call(&mut v, "bob arms", "schedule.arm", &arming(Trigger::At(Moment(5_000))), home(), 2_000));
    assert_eq!(due_rows(&v.gate), 1);
    let off = core_decls::setting::SlotValue { key: ON, place: core_setting::SettingPlace::Vault, value: Value::Bool(false) };
    done(call(&mut v.gate, "switch off", "setting.set", &off, vault_place(), at(2_100)));
    quiet_tick(&mut v.gate, 2_200);
    assert_eq!(due_rows(&v.gate), 0, "off is not armed");
    quiet_tick(&mut v.gate, 5_000);
    assert!(rung(&v.gate).is_empty());
    let again = refused(bobs_call(&mut v, "bob arms while off", "schedule.arm", &arming(Trigger::At(Moment(9_000))), home(), 2_300));
    assert_eq!(again.word, core_schedule::words::SWITCHED_OFF);
}

/// Need DREAM-MODEL-FROM-KEY, and no leak: the call takes the Setting's value in force at the firing, and the due row a
/// reader is shown holds neither that value nor the recipe's pin.
#[test]
fn g22_the_call_takes_the_settings_value_at_the_firing_and_the_due_row_holds_no_source() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let mut v = installed(&dir, chime());
    done(bobs_call(&mut v, "bob arms", "schedule.arm", &arming(Trigger::At(Moment(5_000))), home(), 2_000));
    let large = core_decls::setting::SlotValue { key: MODEL, place: core_setting::SettingPlace::Vault, value: Value::Name(Name::new("clock.large")) };
    done(call(&mut v.gate, "the model", "setting.set", &large, vault_place(), at(2_100)));
    for (_, row) in v.gate.store.snapshot().scan(&core_schedule::TABLE_DUE, b"") {
        for secret in [b"clock.large".as_slice(), b"clock.small", &ContentHash::of(RECIPE_BYTES).0] {
            assert!(!row.body.windows(secret.len()).any(|w| w == secret), "the due row holds no source");
        }
    }
    quiet_tick(&mut v.gate, 5_000);
    assert_eq!(rung(&v.gate), ["about=true model=clock.large pin=true clock=true here=true"]);
}

/// Bob holds a power at home and nothing elsewhere; the Owner put a second entity in a world bob is not shown.
fn elsewhere() -> Place {
    Place::whole_world(Id::of(Purpose::new("test.gate.declared"), &[b"elsewhere"]))
}

fn arming_about(subject: Id, trigger: Trigger) -> crate::core_body::part_a::schedule::ArmJob {
    crate::core_body::part_a::schedule::ArmJob { job: CHIME, subject: Some(subject), trigger: Some(trigger) }
}

/// The failures of the chime's due row: a firing refused by its armer's check counts one and keeps the row (C35).
fn failures(gate: &Gate) -> Vec<u32> {
    gate.store.snapshot().scan(&core_schedule::TABLE_DUE, b"").into_iter().filter_map(|(_, row)| core_schedule::DueRow::from_row(&row)).filter(|row| row.key().job == CHIME).map(|row| row.failures()).collect()
}

/// Need G22, the subject: a person arms a job only for an entity they are shown. An entity in a place bob is not shown
/// and an id no entity has get the same word and the same text, and nothing is armed; the entity bob is shown arms.
#[test]
fn g22_a_subject_the_armer_is_not_shown_is_refused_as_one_that_does_not_stand() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let mut v = installed(&dir, chime());
    put_entity(&mut v.gate, b"the far market", elsewhere(), 1_600);
    let unseen = refused(bobs_call(&mut v, "bob arms the far market", "schedule.arm", &arming_about(entity(b"the far market"), Trigger::At(Moment(5_000))), home(), 2_000));
    let absent = refused(bobs_call(&mut v, "bob arms nothing", "schedule.arm", &arming_about(entity(b"no market"), Trigger::At(Moment(5_000))), home(), 2_010));
    assert_eq!(unseen.word, core_schedule::words::NOT_ARMABLE, "{unseen}");
    assert_eq!((&unseen.word, unseen.to_string()), (&absent.word, absent.to_string()), "one answer for out of sight and absent");
    assert_eq!(due_rows(&v.gate), 0);
    done(bobs_call(&mut v, "bob arms his market", "schedule.arm", &arming(Trigger::At(Moment(5_000))), home(), 2_020));
    quiet_tick(&mut v.gate, 5_000);
    assert_eq!(rung(&v.gate), [ONE_LINE]);
}

/// Need G22: the subject is judged again at every firing, as the armer is shown it then. The Owner takes `memory.read`
/// out of the member role after bob armed (he still holds `memory.write`, the arming power): the firing lapses,
/// nothing is called, and the row is refused once and kept.
#[test]
fn g22_a_subject_narrowed_from_the_armer_between_arming_and_firing_calls_nothing() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let mut v = installed(&dir, chime());
    done(bobs_call(&mut v, "bob arms", "schedule.arm", &arming(Trigger::At(Moment(5_000))), home(), 2_000));
    member_without(&mut v.gate, powers::READ, 2_100);
    for ms in [5_000, 5_100] {
        v.gate.tick(at(ms), TickBudget::default());
    }
    assert!(rung(&v.gate).is_empty(), "the verb was never called: {:?}", rung(&v.gate));
    assert_eq!(failures(&v.gate), [1], "refused once, the row kept");
}

/// Need G22: an entity erased after the arming is no subject any more: the firing calls nothing and the arming
/// ends, as G81 ends a body's arming about a row that no longer stands.
#[test]
fn g22_a_subject_erased_between_arming_and_firing_calls_nothing() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let mut v = installed(&dir, chime());
    done(bobs_call(&mut v, "bob arms", "schedule.arm", &arming(Trigger::At(Moment(5_000))), home(), 2_000));
    let key = core_memory::entity_key(core_rows::memory::EntityId(subject()));
    let held = match call(&mut v.gate, "the Owner erases the market", "memory.erase", &key, home(), at(2_100)) {
        crate::types::CallAnswer::Held { held, .. } => held,
        other => panic!("an Owner's erase is held for his own confirm: {other:?}"),
    };
    crate::walk::bench::confirm_held(&mut v.gate, &held, at(2_200), |gate, a, t| call(gate, "his own confirm", "checkin.answer", a, vault_place(), t));
    assert!(v.gate.store.snapshot().get(&key).is_none_or(|row| row.body.is_empty()), "the entity is erased");
    for ms in [5_000, 5_100] {
        v.gate.tick(at(ms), TickBudget::default());
    }
    assert!(rung(&v.gate).is_empty(), "the verb was never called: {:?}", rung(&v.gate));
    assert_eq!(due_rows(&v.gate), 0, "the arming ends: no row is kept for an erased subject");
    let id = subject().to_stored();
    for (stored_key, _) in v.gate.store.snapshot().scan(&core_schedule::TABLE_DUE, b"") {
        assert!(!stored_key.windows(id.len()).any(|w| w == id.as_slice()), "no due row's key holds the erased id");
    }
}

/// A firing held for a yes is judged again when the yes comes: with bob's Grant of his arming power (`bell.toll`)
/// taken back while it waited, the yes sends nothing. The same vault without the change sends the call once on the yes.
#[test]
fn g22_a_held_firing_whose_armer_lost_the_power_while_it_waited_is_not_sent_on_the_yes() {
    for lose in [false, true] {
        let dir = tempfile::tempdir().expect("a temporary folder");
        let mut v = installed(&dir, chime_calling(TOLL));
        give_bob(&mut v, &[TOLL], 1_900);
        done(bobs_call(&mut v, "bob arms", "schedule.arm", &arming(Trigger::At(Moment(5_000))), home(), 2_000));
        v.gate.tick(at(5_000), TickBudget::default());
        assert!(rung(&v.gate).is_empty(), "held for a yes");
        let asks: Vec<crate::core_body::part_b::checkin::OpenAskSeen> =
            postcard::from_bytes(&done(call(&mut v.gate, "asks", "checkin.open_asks", &(), vault_place(), at(5_100))).0).expect("the open asks");
        assert_eq!(asks.len(), 1, "{asks:?}");
        if lose {
            take_back_bobs_grants_of(&mut v, &TOLL, 5_150);
        }
        let yes = crate::core_body::part_b::checkin::AnswerArgs { ask: asks[0].ask, reply: core_checkin::Reply::ApproveOnce, proof: core_checkin::ProofKind::ConfirmByHand, effect: asks[0].effect };
        done(call(&mut v.gate, "the yes", "checkin.answer", &yes, vault_place(), at(5_200)));
        for ms in [5_201, 5_202, 5_203, 9_000] {
            v.gate.tick(at(ms), TickBudget::default());
        }
        assert_eq!(rung(&v.gate).len(), usize::from(!lose), "lost the power: {lose}; {:?}", rung(&v.gate));
    }
}

/// A paid job a person arms fires once per arming: a trigger of their own that repeats is refused, a moment is armed.
#[test]
fn g22_a_person_arms_a_paid_job_for_one_moment_only() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let mut v = installed(&dir, chime().paid());
    let every = refused(bobs_call(&mut v, "bob arms every ms", "schedule.arm", &arming(Trigger::Every { period_ms: 1, first: None }), home(), 2_000));
    assert_eq!(every.word, core_schedule::words::WRONG_TRIGGER, "{every}");
    assert_eq!(due_rows(&v.gate), 0);
    done(bobs_call(&mut v, "bob arms once", "schedule.arm", &arming(Trigger::At(Moment(5_000))), home(), 2_010));
    assert_eq!(due_rows(&v.gate), 1);
}

/// The door judges a declared call under its target's own power, whatever power the job names: the tick's check is
/// not the only guard, so a firing that reaches the door by any other way still needs the target's power.
#[test]
fn g22_the_door_judges_a_declared_call_under_its_targets_own_power() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let v = installed(&dir, chime_under(powers::WORK, RING));
    let read = v.gate.read_state(at(3_000));
    let ring = read.verbs.get(&RING).expect("bell.ring is in force").entry.decl.clone();
    let origin = crate::types::Origin::Job { pack: CLOCK, job: CHIME, work: Id::of(Purpose::new("test.gate.declared"), &[b"a work"]) };
    let firing = judge::firing_power(&read, &origin, &ring, &home()).expect("a pack's firing");
    assert_eq!(firing.power, RING, "the target's own power, not the job's {}", powers::WORK);
}

/// "Not leaked to a caller that is not shown it": what bob is shown of the due row, armed by him, at its due time and
/// before it fires, holds neither the Setting's value the call takes nor the recipe's pin.
#[test]
fn g22_what_the_armer_is_shown_of_the_due_row_holds_no_source() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let mut v = installed(&dir, chime());
    done(bobs_call(&mut v, "bob arms", "schedule.arm", &arming(Trigger::At(Moment(5_000))), home(), 2_000));
    let large = core_decls::setting::SlotValue { key: MODEL, place: core_setting::SettingPlace::Vault, value: Value::Name(Name::new("clock.large")) };
    done(call(&mut v.gate, "the model", "setting.set", &large, vault_place(), at(2_100)));
    let frame = ActInput { args: postcard::to_allocvec(&crate::core_body::part_a::schedule::Nothing).expect("encodes"), ..ActInput::default() };
    let (shown, _) = done(call_signed_at(&mut v.gate, &v.bob.0, &v.bob.1, "bob reads what is due", &Name::new("schedule.read_due"), frame, home(), at(5_000)));
    let listed: Vec<crate::core_body::part_a::schedule::DueShown> = postcard::from_bytes(&shown).expect("the due list");
    assert_eq!(listed.iter().map(|d| (d.job.clone(), d.subject)).collect::<Vec<_>>(), [(CHIME, Some(subject()))], "bob is shown his row");
    for secret in [b"clock.large".as_slice(), b"clock.small", &ContentHash::of(RECIPE_BYTES).0] {
        assert!(!shown.windows(secret.len()).any(|w| w == secret), "what bob is shown holds no source");
    }
}

/// "A target that can make money leave needs `.paid()`": a job not declared paid that calls a verb with money is
/// refused at its firing with the job's word, and nothing is called.
#[test]
fn g22_an_unpaid_job_that_calls_a_verb_with_money_is_refused_and_calls_nothing() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let mut v = installed(&dir, chime_calling(PAY));
    give_bob(&mut v, &[PAY], 1_900);
    done(bobs_call(&mut v, "bob arms", "schedule.arm", &arming(Trigger::At(Moment(5_000))), home(), 2_000));
    let report = v.gate.tick(at(5_000), TickBudget::default());
    assert!(report.refused.iter().any(|r| r.word == core_schedule::words::CALL_NOT_DECLARED && r.to_string().contains("money")), "{:?}", report.refused);
    v.gate.tick(at(5_100), TickBudget::default());
    assert!(rung(&v.gate).is_empty(), "the verb was never called: {:?}", rung(&v.gate));
}

/// A declared call whose upgrade makes it armed by the core alone ends a person's earlier arming: the row bob armed
/// under `ArmBy::Power` calls nothing once version 1.1.0 is in force, and ends (a job without a declared call takes
/// the same path: the row is marked `by_arming_power`, whatever the job calls).
#[test]
fn g22_a_declared_call_upgraded_to_be_armed_by_the_core_alone_ends_a_persons_arming() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let mut v = installed(&dir, chime());
    done(bobs_call(&mut v, "bob arms", "schedule.arm", &arming(Trigger::At(Moment(5_000))), home(), 2_000));
    let core_only = JobDecl::new(CHIME, When::PerArming)
        .at_its_subject()
        .may_be_taken_again()
        .calls(RING, vec![ArgSource::Subject, ArgSource::Setting(MODEL), ArgSource::FilePin(RECIPE.into())])
        .switched_by(ON);
    let mut later = clock_with(core_only);
    later.version = Version::new(1, 1, 0);
    let frame = ActInput { args: later.encode(), ..ActInput::default() };
    done(call_framed(&mut v.gate, "upgrade the clock", &Name::new("pack.upgrade"), frame, vault_place(), at(2_100)));
    // The upgrade is accepted once its ask settles (the Owner's yes); a build that carries 1.1.0 brings it in force.
    let asks: Vec<crate::core_body::part_b::checkin::OpenAskSeen> =
        postcard::from_bytes(&done(call(&mut v.gate, "asks", "checkin.open_asks", &(), vault_place(), at(2_110))).0).expect("the open asks");
    for (n, ask) in asks.iter().enumerate() {
        let yes = crate::core_body::part_b::checkin::AnswerArgs { ask: ask.ask, reply: core_checkin::Reply::ApproveOnce, proof: core_checkin::ProofKind::ConfirmByHand, effect: ask.effect };
        done(call(&mut v.gate, &format!("yes {n}"), "checkin.answer", &yes, vault_place(), at(2_120)));
    }
    for ms in [2_130, 2_140, 2_150] {
        v.gate.tick(at(ms), TickBudget::default());
    }
    drop(v);
    let mut gate = open_carrying(&dir, at(2_200), vec![bell(), later.clone()]);
    for ms in [2_210, 2_220] {
        gate.tick(at(ms), TickBudget::default());
    }
    assert_eq!(gate.tables.jobs.get(&CHIME).map(|j| j.arm_by.clone()), Some(core_decls::schedule::ArmBy::Core), "the upgrade is in force");
    for ms in [5_000, 5_100] {
        gate.tick(at(ms), TickBudget::default());
    }
    assert!(rung(&gate).is_empty(), "the verb was never called: {:?}", rung(&gate));
    assert_eq!(due_rows(&gate), 0, "the person's arming ended, not kept refused");
}

/// "A replayed wake pays once" for a PAID declared job: its firing holds on the line of its place; cut off by a crash
/// right after its act landed and taken again after the reopen, it calls the verb once, holds once and spends once.
#[test]
fn g22_a_paid_declared_job_taken_again_after_a_crash_holds_once_and_spends_once() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let job = chime_calling(PAY).paid();
    let mut v = installed(&dir, job.clone());
    let unit = core_line::Unit::new(core_line::UnitClass::Credit, Name::new("bell.credit"));
    let spec = core_line::LineSpec { payer: judge::pack_holder(&CLOCK).id, unit, place: home(), issuer: Some(core_machine::MachineId(v.gate.machine)) };
    let line: core_line::LineId = postcard::from_bytes(&done(call(&mut v.gate, "the clock's line", "line.open", &spec, vault_place(), at(1_700))).0).expect("the line's id");
    give_bob(&mut v, &[PAY], 1_900);
    done(bobs_call(&mut v, "bob arms", "schedule.arm", &arming(Trigger::At(Moment(5_000))), home(), 2_000));
    crate::tick::tick_until(&mut v.gate, at(5_000), &crate::tick::CORE_JOBS, b"act");
    assert_eq!(rung(&v.gate).len(), 1, "the act landed before the crash");
    drop(v);
    let mut gate = open(&dir, at(5_100), &job);
    for ms in [5_100, 70_000, 200_000] {
        gate.tick(at(ms), TickBudget::default());
    }
    assert_eq!(rung(&gate).len(), 1, "taken again, the same act: once");
    let holds = gate.store.snapshot().scan(&core_line::TABLE_HOLD, b"").len();
    assert_eq!(holds, 1, "one hold");
    let seen: crate::core_body::part_b::line::LineSeen = postcard::from_bytes(&done(call(&mut gate, "read the line", "line.read", &line, vault_place(), at(300_000))).0).expect("the line");
    assert_eq!((seen.held, seen.spent), (0, 5), "one spend of the price");
}

#[derive(serde::Serialize)]
struct CardProposal {
    card: core_project::moves::NewCard,
    shown_to: core_people::PersonId,
}

#[derive(serde::Serialize)]
struct StartInput {
    card: core_project::CardId,
    signed: Option<core_project::SignedRevision>,
}

#[derive(serde::Deserialize)]
struct Started {
    project: core_project::ProjectId,
    #[allow(dead_code)]
    home_room: Id,
}

/// A project in the root project at home, started by the Owner with a signed birth (a rooted vault), and its place.
fn a_project_at_home(gate: &mut Gate) -> (Id, Place) {
    a_project_in(gate, home().world)
}

/// A project in the root project in `world`, started by the Owner with a signed birth (a rooted vault), and its place.
pub(crate) fn a_project_in(gate: &mut Gate, world: Id) -> (Id, Place) {
    let ann = gate.first_person().expect("the Owner");
    let root = core_project::read::root_project(&gate.store.snapshot()).expect("the root project");
    let card = core_project::moves::NewCard {
        name: "market".into(),
        goal: None,
        lead: None,
        board: vec![ann],
        members: Vec::new(),
        parents: vec![root],
        world,
        slice: core_project::Slice::default(),
    };
    let id: core_project::CardId = postcard::from_bytes(&done(call(gate, "propose the market", "project.propose", &CardProposal { card, shown_to: ann }, vault_place(), at(1_600))).0).expect("the card");
    let card_row = core_project::moves::card(&gate.store.snapshot(), id).expect("the card");
    let key = gate.signing_key.expect("the owner's key");
    let birth = core_project::SignedRevision::sign(core_project::moves::birth_of(&card_row), ann, &gate.keystore, &key).expect("signed");
    let started: Started = postcard::from_bytes(&done(call(gate, "start the market", "project.start", &StartInput { card: id, signed: Some(birth) }, vault_place(), at(1_610))).0).expect("started");
    let place = core_project::read::read_in_force(&gate.store.snapshot(), started.project).expect("in force").place;
    (started.project.0, place)
}

/// Need COACH-JOB-SWITCH where the job fires: a switch set off at the project the arming fires in stops its firing
/// there, though the vault's value is on; the row ends. The same vault with no project value fires once.
#[test]
fn g22_a_switch_set_off_at_the_project_the_job_fires_in_stops_its_firing() {
    for off in [false, true] {
        let dir = tempfile::tempdir().expect("a temporary folder");
        let mut v = installed(&dir, chime());
        let (project, place) = a_project_at_home(&mut v.gate);
        put_entity(&mut v.gate, b"the project's market", place, 1_620);
        done(bobs_call(&mut v, "bob arms", "schedule.arm", &arming_about(entity(b"the project's market"), Trigger::At(Moment(5_000))), place, 2_000));
        if off {
            let there = core_decls::setting::SlotValue { key: ON, place: core_setting::SettingPlace::Project(project), value: Value::Bool(false) };
            done(call(&mut v.gate, "switch off in the project", "setting.set", &there, place, at(2_100)));
        }
        quiet_tick(&mut v.gate, 5_000);
        quiet_tick(&mut v.gate, 5_001);
        assert_eq!(rung(&v.gate).len(), usize::from(!off), "off in the project: {off}");
        if off {
            assert_eq!(due_rows(&v.gate), 0, "the row ends");
        }
    }
}
