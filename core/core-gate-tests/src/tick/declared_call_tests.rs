//! Need G22, the doors of "a declarative job calls a verb": each through a rooted vault in a temporary folder, by
//! `open`, `call` and `tick` only. Packs come in by `pack.install`, Grants and roles by the Owner's own verbs; nothing
//! here writes a row or arms a job by hand.
//!
//! Two packs. `bell` has a body and one verb, `bell.ring`, that writes one line of `bell.rung` for each call: the
//! fields it was handed and who the act was judged for. `clock` has NO body: it declares the job `clock.chime`, which
//! calls `bell.ring` with the arming's subject, the pack's own Setting `clock.model` and the pin of its own file
//! `recipes/chime.md`, switched by `clock.chime.on`, armed by a holder of `memory.write` where it fires.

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

fn subject() -> Id {
    Id::of(Purpose::new("test.gate.declared"), &[b"the market"])
}

fn bell() -> Declaration {
    let mut d = Declaration::new(BELL, Version::new(1, 0, 0));
    d.body = BodyForm::Compiled;
    d.kinds = vec![KindDecl::new(RUNG, RUNG, Shape::Table)];
    let keep = Name::new("bell.keep");
    d.effects = vec![EffectDecl { name: keep.clone(), guarded: false }];
    d.verbs = vec![VerbDecl::write(RING, FORM, FORM, core_checkin::classes::REVERSIBLE_WORK, Undo::ByVerb { verb: RING }, &[keep])];
    d
}

/// The bodyless pack, with the job as `job` makes it.
fn clock_with(job: JobDecl) -> Declaration {
    let mut d = Declaration::new(CLOCK, Version::new(1, 0, 0));
    d.body = BodyForm::None;
    d.keys = vec![
        KeyDecl::new(ON, Value::Bool(true), Value::Bool(false), CompareRule::FalseIsStricter),
        KeyDecl::new(MODEL, Value::Name(Name::new("clock.small")), Value::Name(Name::new("clock.small")), CompareRule::NotComparable),
    ];
    d.files = vec![FileDecl::of(RECIPE, RECIPE_BYTES)];
    // The power of the verb its job calls, asked for itself (a power is the verb's own name).
    d.grant_asked.powers.insert(RING);
    d.jobs = vec![job];
    d
}

fn chime() -> JobDecl {
    JobDecl::new(CHIME, When::PerArming)
        .at_its_subject()
        .armed_under(powers::WORK)
        .may_be_taken_again()
        .calls(RING, vec![ArgSource::Subject, ArgSource::Setting(MODEL), ArgSource::FilePin(RECIPE.into())])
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

/// Both packs installed, the clock with `job`; bob is in, a member at home (he holds `memory.write` there).
struct Vault {
    gate: Gate,
    bob: (Keystore, core_secret::KeyHandle),
}

fn installed(dir: &tempfile::TempDir, job: JobDecl) -> Vault {
    let mut gate = open(dir, at(1_000), &job);
    let (person, device, key) = second_person(&mut gate);
    let role = crate::core_body::part_b::grant::RoleArgs { holder: core_decls::grant::Holder::person(person), role: core_decls::grant::roles::MEMBER, reach: core_grant::Reach::At(home()) };
    done(call(&mut gate, "member for bob", "grant.give_role", &role, home(), at(1_400)));
    for (n, decl) in [bell(), clock_with(job)].into_iter().enumerate() {
        let frame = ActInput { args: decl.encode(), ..ActInput::default() };
        done(call_framed(&mut gate, &format!("install {}", decl.name), &Name::new("pack.install"), frame, vault_place(), at(1_500 + n as u64)));
    }
    quiet_tick(&mut gate, 1_550);
    Vault { gate, bob: (device, key) }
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
/// `memory.write` out of the member role while bob's member Grant stands; his armed job then calls nothing.
#[test]
fn g22_an_armer_whose_role_no_longer_gives_the_arming_power_fires_nothing() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let mut v = installed(&dir, chime());
    done(bobs_call(&mut v, "bob arms", "schedule.arm", &arming(Trigger::At(Moment(5_000))), home(), 2_000));
    let Value::Map(mut roles) = core_grant::default_role_table() else { panic!("the role table is a map") };
    let Some(Value::List(member)) = roles.get_mut(core_decls::grant::roles::MEMBER.as_str()) else { panic!("a member row") };
    member.retain(|p| p != &Value::Name(powers::WORK));
    let narrower = core_decls::setting::SlotValue { key: core_grant::KEY_ROLE_TABLE, place: core_setting::SettingPlace::Vault, value: Value::Map(roles) };
    done(call(&mut v.gate, "member without memory.write", "setting.set", &narrower, vault_place(), at(2_100)));
    for ms in [5_000, 5_100, 90_000] {
        v.gate.tick(at(ms), TickBudget::default());
    }
    assert!(rung(&v.gate).is_empty(), "the verb was never called: {:?}", rung(&v.gate));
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
    let mut v = installed(&dir, chime().under_power(powers::WORK));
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
