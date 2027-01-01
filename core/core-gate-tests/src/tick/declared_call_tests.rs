//! A bodyless clock composes each firing from the subject, model setting and recipe pin.
//! Only the bell has a body. It records the caller and the resolved arguments.

use crate::g1::{at, call, done, extend_member_role, install_pack, invite_member, quiet_tick};
use crate::open::{Start, vault_place};
use crate::laboratory::{Lab, declared, done_as, call_on_at, in_folder, pack_of, table, writes};
use crate::tick::TickBudget;
use crate::types::Times;
use crate::{Gate, judge};
use core_base::fingerprint::{Id, Purpose};
use core_base::register::Name;
use core_decls::schedule::{ArgSource, JobDecl, Trigger, When};
use core_decls::setting::{CompareRule, KeyDecl, Value};
use core_pack_api::{Answer, BodyForm, ContentHash, Declaration, FileDecl, MoneyOut, PayerLine, Quote, Version};
use core_rows::scope::{Moment, Place};
use core_rows::store::{Batch, Draft, RowKey, View};
use std::sync::Arc;

const BELL: Name = Name::new("bell");
const RUNG: Name = Name::new("bell.rung");
const RING: Name = Name::new("bell.ring");
const PAY: Name = Name::new("bell.pay");
const PRICE: Name = Name::new("bell.price");
const CREDIT: Name = Name::new("bell.credit");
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
    core_memory::entity_id(&core_memory::contact::KIND_CONTACT, b"the market").0
}

fn bell() -> Declaration {
    let mut d = declared(BELL, &[]);
    d.kinds.push(table(&RUNG));
    let mut pay = writes(&BELL, &PAY);
    pay.losses = vec![core_decls::setting::Loss::MoneyLeaving];
    pay.money = Some(MoneyOut { quote: Quote::Setting { key: PRICE, unit: CREDIT }, payer: PayerLine::OfPlace });
    d.verbs = vec![writes(&BELL, &RING), pay];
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
    d.grant_asked.powers.insert(PAY);
    d.jobs = vec![job];
    d
}

fn chime() -> JobDecl {
    chime_calling(RING)
}

/// The chime as a pack declares a call a person arms: under the target's own power, armed under that same power.
fn chime_calling(verb: Name) -> JobDecl {
    let power = verb.clone();
    JobDecl::new(CHIME, When::PerArming)
        .at_its_subject()
        .under_power(power.clone())
        .armed_under(power)
        .may_be_taken_again()
        .calls(verb, vec![ArgSource::Subject, ArgSource::Setting(MODEL), ArgSource::FilePin(RECIPE.into())])
        .switched_by(ON)
}

fn open(dir: &tempfile::TempDir, t: Times, job: &JobDecl) -> Gate {
    let receiver = pack_of(bell(), |run| {
        let (about, model, pin): (Id, Name, ContentHash) = run.args();
        assert_eq!(about, subject());
        assert_eq!(pin, ContentHash::of(RECIPE_BYTES));
        assert_eq!(run.cx.actor, judge::pack_holder(&CLOCK));
        assert_eq!(run.cx.place, home());
        let number = run.view.scan(&RUNG, b"").len();
        let key = RowKey::new(RUNG, format!("{number:04}").into_bytes());
        let row = Draft::of(key, RUNG, home(), &model);
        Ok(Answer { batch: Batch::new().put(row), ..Answer::default() })
    });
    // Clock supplies keys but has no compiled body.
    in_folder(dir, t)
        .compiled(vec![receiver.0, clock_with(job.clone())])
        .bodies(vec![receiver.1])
        .start(Start::OwnersKey)
        .first_person("Ann")
        .open().unwrap()
}

struct Vault {
    gate: Gate,
    dir: tempfile::TempDir,
    job: JobDecl,
    bob: crate::laboratory::Device,
}

fn installed(job: JobDecl) -> Vault {
    let dir = tempfile::tempdir().unwrap();
    let mut gate = open(&dir, at(1_000), &job);
    assert!(gate.folded.rooted);
    let bob = invite_member(&mut gate, "bob", home(), 1_200);
    let market = crate::laboratory::entity_input(
        core_memory::contact::KIND_CONTACT, b"the market", "a market", core_rows::scope::level::PRIVATE,
    );
    done(call(&mut gate, "the market", "memory.put_entity", &market, home(), at(1_450)));
    install_pack(&mut gate, &bell(), 1_500);
    install_pack(&mut gate, &clock_with(job.clone()), 1_501);
    extend_member_role(&mut gate, &[RING], 1_520);
    quiet_tick(&mut gate, 1_550);
    Vault { gate, dir, job, bob }
}

impl Vault {
    fn allow_payment(&mut self) {
        let mut give = crate::laboratory::grant_of(self.bob.holder(), &[PAY]);
        give.reach = core_grant::Reach::At(home());
        done(call(&mut self.gate, "give Bob bell.pay", "grant.give", &give, vault_place(), at(1_900)));
    }

    fn line(&mut self) -> core_line::LineId {
        let unit = core_line::Unit::new(core_line::UnitClass::Credit, CREDIT);
        let issuer = Some(core_machine::MachineId(self.gate.machine));
        let spec = core_line::LineSpec { payer: judge::pack_holder(&CLOCK).id, unit, place: home(), issuer };
        done_as(call(&mut self.gate, "the clock's line", "line.open", &spec, vault_place(), at(1_700)))
    }

    fn arm(&mut self, at_ms: u64, due: u64) {
        let trigger = Some(Trigger::At(Moment(due)));
        let arm = crate::core_body::part_a::schedule::ArmJob { job: CHIME, subject: Some(subject()), trigger };
        done(call_on_at(&mut self.gate, &self.bob, Name::new("schedule.arm"), &arm, home(), at_ms));
    }

    fn recover_after_act(mut self) -> Self {
        self.arm(2_000, 5_000);
        crate::tick::tick_until(&mut self.gate, at(5_000), &crate::tick::CORE_JOBS, b"act");
        let expected = [Name::new("clock.small")];
        assert_eq!(rung(&self.gate), expected);
        drop(self.gate);
        self.gate = open(&self.dir, at(5_100), &self.job);
        for ms in [5_100, 70_000, 200_000] {
            quiet_tick(&mut self.gate, ms);
        }
        assert_eq!(rung(&self.gate), expected, "one call per occurrence");
        assert!(failures(&self.gate).is_empty(), "one-time due row removed");
        self
    }
}

/// The Owner takes back every standing Grant of bob's that names `power` (his member Grant names none).
fn take_back_bobs_grants_of(v: &mut Vault, power: &Name, ms: u64) {
    let shown: crate::core_body::part_b::grant::Shown = done_as(call(&mut v.gate, "show", "grant.show", &(), vault_place(), at(ms)));
    let bobs = v.bob.holder();
    let named: Vec<_> = shown.grants.into_iter().filter(|(g, s)| g.holder == bobs && g.powers.contains(power) && *s == core_grant::GrantState::Standing).collect();
    assert!(!named.is_empty(), "bob holds {power} by a Grant of its own");
    for (grant, _) in named {
        done(call(&mut v.gate, &format!("take back {:?}", grant.id), "grant.take_back", &core_grant::fold::TakeBack { grant: grant.id }, vault_place(), at(ms + 1)));
    }
}

fn rung(gate: &Gate) -> Vec<Name> {
    gate.store.snapshot().scan(&RUNG, b"").into_iter().map(|(_, row)| row.read().expect("bell record")).collect()
}

mod armer;

/// A firing cut off by a crash right after its act landed is taken again after the reopen: the act is the same act
/// (one per occurrence), so the verb's work is not done a second time.
#[test]
fn g22_a_firing_taken_again_after_a_crash_calls_the_verb_once() {
    installed(chime()).recover_after_act();
}

/// The failures of the chime's due row: a firing refused by its armer's check counts one and keeps the row (C35).
fn failures(gate: &Gate) -> Vec<u32> {
    gate.store.snapshot().scan(&core_schedule::TABLE_DUE, b"").into_iter().map(|(_, row)| core_schedule::DueRow::from_row(&row).expect("due row")).filter(|row| row.key().job == CHIME).map(|row| row.failures()).collect()
}

/// "A target that can make money leave needs `.paid()`": a job not declared paid that calls a verb with money is
/// refused at its firing with the job's word, and nothing is called.
#[test]
fn g22_an_unpaid_job_that_calls_a_verb_with_money_is_refused_and_calls_nothing() {
    let mut v = installed(chime_calling(PAY));
    v.allow_payment();
    v.arm(2_000, 5_000);
    let report = v.gate.tick(at(5_000), TickBudget::default());
    assert!(report.refused.iter().any(|r| r.word == core_schedule::words::CALL_NOT_DECLARED && r.to_string().contains("money")), "{:?}", report.refused);
    v.gate.tick(at(5_100), TickBudget::default());
    assert!(rung(&v.gate).is_empty(), "the verb was never called: {:?}", rung(&v.gate));
}

/// "A replayed wake pays once" for a PAID declared job: its firing holds on the line of its place; cut off by a crash
/// right after its act landed and taken again after the reopen, it calls the verb once, holds once and spends once.
#[test]
fn g22_a_paid_declared_job_taken_again_after_a_crash_holds_once_and_spends_once() {
    let mut v = installed(chime_calling(PAY).paid());
    let line = v.line();
    v.allow_payment();
    let mut v = v.recover_after_act();
    assert_eq!(v.gate.store.snapshot().scan(&core_line::TABLE_HOLD, b"").len(), 1);
    let seen: crate::core_body::part_b::line::LineSeen =
        done_as(call(&mut v.gate, "read the line", "line.read", &line, vault_place(), at(300_000)));
    assert_eq!((seen.held, seen.spent), (0, 5), "one spend of the price");
}

use core_decls::schedule::DAY_MS;
use core_pack_api::AgentBrought;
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
