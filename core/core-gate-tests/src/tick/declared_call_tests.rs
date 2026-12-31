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

use crate::g1::{at, call, call_framed, call_signed_at, done, second_person};
use crate::open::{OpenArgs, Start, StoreAt, vault_place};
use crate::tick::TickBudget;
use crate::types::{Ports, Times};
use crate::{Gate, judge};
use core_base::fingerprint::{Id, Purpose};
use core_base::register::{Name, Refusal};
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

/// Bob holds a power at home and nothing elsewhere; the Owner put a second entity in a world bob is not shown.
fn elsewhere() -> Place {
    Place::whole_world(Id::of(Purpose::new("test.gate.declared"), &[b"elsewhere"]))
}

/// The failures of the chime's due row: a firing refused by its armer's check counts one and keeps the row (C35).
fn failures(gate: &Gate) -> Vec<u32> {
    gate.store.snapshot().scan(&core_schedule::TABLE_DUE, b"").into_iter().filter_map(|(_, row)| core_schedule::DueRow::from_row(&row)).filter(|row| row.key().job == CHIME).map(|row| row.failures()).collect()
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

#[path = "../../tests/laboratory/mod.rs"]
mod laboratory;

use core_decls::schedule::DAY_MS;
use core_pack_api::AgentBrought;
use laboratory::{Lab, pack_of};
use std::sync::Mutex;

const AGENT: Name = Name::new("clock.watcher");
const RECIPES: Name = Name::new("clock.recipe");
const WRAP_MS: Name = Name::new("clock.wrap_ms");
const SHARE: Name = Name::new("clock.share");
const OFFSET: u64 = 15_000;
const FIRST_SHARE: u32 = 250;

type Wake = (Id, RowKey, RowKey, Moment, u32);

fn wake_sources() -> Vec<ArgSource> {
    vec![
        ArgSource::Agent(AGENT),
        ArgSource::FiringRow,
        ArgSource::FilePinRow { table: RECIPES, path: RECIPE.into() },
        ArgSource::FiringMomentPlusSetting(WRAP_MS),
        ArgSource::SettingU32(SHARE),
    ]
}

#[test]
fn job_agent_b1_postcard_source_tags_extend_the_original_six() {
    let old = [
        ArgSource::Literal(vec![1]),
        ArgSource::Subject,
        ArgSource::Place,
        ArgSource::FilePin(RECIPE.into()),
        ArgSource::Setting(MODEL),
        ArgSource::Agent(AGENT),
    ];
    let sources = old.into_iter().chain(wake_sources().into_iter().skip(1));
    for (tag, source) in sources.enumerate() {
        assert_eq!(postcard::to_allocvec(&source).unwrap()[0], tag as u8);
    }
}

fn watcher() -> AgentBrought {
    AgentBrought {
        name: AGENT,
        label: "The watcher".into(),
        definition: "Listen for the daily chime".into(),
        grant: Default::default(),
    }
}

/// Only the bell has a body. Leave the first firing, due at install, to the test.
fn daily_wake() -> (Lab, Arc<Mutex<Vec<Wake>>>) {
    let calls = Arc::new(Mutex::new(Vec::new()));
    let received = calls.clone();
    let receiver = pack_of(bell(), move |run| {
        assert_eq!(run.verb, &RING);
        received.lock().unwrap().push(run.args::<Wake>());
        Ok(Answer::default())
    });
    let job = JobDecl::new(CHIME, When::Every { period_ms: DAY_MS })
        .under_power(RING)
        .may_be_taken_again()
        .calls(RING, wake_sources());
    let mut clock = clock_with(job);
    clock.agents.push(watcher());
    for (key, n) in [(WRAP_MS, OFFSET as i64), (SHARE, i64::from(FIRST_SHARE))] {
        let rule = CompareRule::SmallerIsStricter;
        clock.keys.push(KeyDecl::new(key, Value::Int(n), Value::Int(0), rule));
    }
    // The build must carry the clock's keys, but no body for it reaches the Gate.
    let build = pack_of(clock.clone(), |_| unreachable!("the clock has no body"));
    let mut lab = Lab::with_packs(vec![receiver.clone()])
        .reopen_without_bodies(vec![receiver, build], &[CLOCK]);
    lab.install_without_tick(&clock);
    (lab, calls)
}

/// A bodyless pack cannot make the nested tap call. Use People's own admission and the
/// laboratory's Owner to supply its person row and signed act, never a change to the fold.
fn admit_watcher(lab: &mut Lab) -> core_people::PersonId {
    let agent = watcher();
    let owner = CLOCK;
    let seed: [&[u8]; 3] = [
        owner.as_str().as_bytes(),
        agent.name.as_str().as_bytes(),
        &agent.digest().0,
    ];
    let admitted = core_people::invitation::admit_brought(
        &lab.gate.folded.people,
        lab.owner,
        &agent.label,
        &seed,
        vault_place(),
        true,
    )
    .unwrap();
    let act = admitted.admission.unwrap();
    lab.plant(admitted.batch);
    lab.this_machine_signs(act.kind, act.payload);
    admitted.person
}

fn next_cause(lab: &Lab) -> RowKey {
    let key = core_schedule::DueKey::new(CHIME, None);
    let row = lab.rows().get(&key.row_key()).unwrap();
    let due = core_schedule::DueRow::from_row(&row).unwrap();
    let work = core_run::work_of_occurrence(&key, due.next_due());
    RowKey::by_id(core_run::TABLE_WORK, work.0)
}

fn refused_wake(lab: &mut Lab, source: Name) {
    let report = lab.tick();
    assert!(
        report.refused.iter().any(|r| {
            r.word == core_schedule::words::CALL_NOT_DECLARED
                && r.to_string().contains(source.as_str())
        }),
        "{:?}", report.refused
    );
}

#[test]
fn job_agent_b1_bodyless_pack_daily_job_wakes_admitted_agent_with_distinct_causes_recipe_wrap_and_share() {
    use crate::core_body::part_b::people::{PUT_OUT, PutOutArgs};
    use core_people::acts::PutOutHow;

    let (mut lab, calls) = daily_wake();
    refused_wake(&mut lab, AGENT);
    assert!(calls.lock().unwrap().is_empty());
    let person = admit_watcher(&mut lab);
    let recipe = RowKey::new(RECIPES, ContentHash::of(RECIPE_BYTES).0.to_vec());
    let day1 = lab.clock + DAY_MS;
    let day2 = day1 + DAY_MS;
    let wake = |lab: &mut Lab, day, share| {
        let cause = next_cause(lab);
        // The wake uses the recording clock, not the authority clock or the due time.
        lab.clock = day;
        let times = Times { recording: Moment(day), authority: Moment(day + 1) };
        let report = lab.gate.tick(times, TickBudget::default());
        assert!(report.refused.is_empty(), "{:?}", report.refused);
        let expected = (person.0, cause.clone(), recipe.clone(), Moment(day + OFFSET), share);
        let received = std::mem::take(&mut *calls.lock().unwrap());
        assert_eq!(received, [expected]);
        cause
    };
    let first = wake(&mut lab, day1, FIRST_SHARE);
    lab.set(SHARE, Value::Int(i64::from(u32::MAX)));
    let second = wake(&mut lab, day2, u32::MAX);
    assert_ne!(first, second);

    lab.owner(PUT_OUT, &PutOutArgs { person, how: PutOutHow::Remove });
    lab.clock = day2 + DAY_MS;
    refused_wake(&mut lab, AGENT);
    assert!(calls.lock().unwrap().is_empty());
}

#[test]
fn job_agent_b1_out_of_range_setting_for_wrap_or_share_refuses_cleanly() {
    let (mut lab, calls) = daily_wake();
    admit_watcher(&mut lab);
    lab.set(WRAP_MS, Value::Int(-1));
    refused_wake(&mut lab, WRAP_MS);
    lab.set(WRAP_MS, Value::Int(0));
    for n in [-1, i64::from(u32::MAX) + 1] {
        lab.set(SHARE, Value::Int(n));
        lab.clock += DAY_MS;
        refused_wake(&mut lab, SHARE);
    }
    assert!(calls.lock().unwrap().is_empty());
}
