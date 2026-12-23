//! Joined tests of the tick (J2): every vault is made with `Gate::open` (start C, or start C
//! rooted by `Gate::root` as start A), in memory or in a folder of a temporary directory; every
//! act is called through `Gate::call` with the core's own verbs; the tick runs with the real
//! `call::resume_held`, `call::drop_held`, `call::run`, `effect::work`, `effect::route_settled`
//! and `open::rebuild_tables`. Where a step of the path is not a verb of this build, the test says
//! so on that line (the core's test run's verdict, the first commit of an erase).

use super::due::CoreMove;
use super::*;
use crate::core_body::part_a::memory::{PutRecordInput, SearchHit, SearchQuery};
use crate::judge::pack_holder;
use crate::open::{OpenArgs, Start, StoreAt, vault_place};
use crate::types::{CallAnswer, CallId, CallReq, HeldId, Ports};
use core_checkin::{AskId, ModeRow, ModeRowId, ProofKind, Reply};
use core_grant::fold::Give;
use core_grant::{GrantKind, Reach};
use core_rows::memory::Source;
use core_pack_api::{ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, HookOutcome, HookPoint, Undo, VerbDecl, Version};
use core_people::acts::KeyClass;
use core_people::invitation::InvitationId;
use core_people::{PersonId, PersonKind, Presented};
use core_decls::schedule::{JobDecl, When};
use core_schedule::{DueItem, DueKey, DueRow};
use core_secret::{KeyHandle, Keystore, PublicKey, Signature};
use core_rows::store::{Draft, Expected, KindDecl, RowKey, Shape, View};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::sync::Arc;

fn at(ms: u64) -> Times {
    Times { recording: Moment(ms), authority: Moment(ms) }
}

fn place() -> Place {
    vault_place()
}

fn encode<T: Serialize>(v: &T) -> Vec<u8> {
    postcard::to_allocvec(v).expect("a test value encodes")
}

fn frame<T: Serialize>(args: &T) -> Vec<u8> {
    ActInput { args: encode(args), ..ActInput::default() }.encode()
}

// ---------------------------------------------------------------------------------------------
// The forms of the core's verbs whose types are private to `core_body::part_b` (same layout)
// ---------------------------------------------------------------------------------------------

/// `checkin.answer`.
#[derive(Serialize, Deserialize)]
struct AnswerArgs {
    ask: AskId,
    reply: Reply,
    proof: ProofKind,
    effect: Id,
}

/// `checkin.write_mode_row`.
#[derive(Serialize, Deserialize)]
#[allow(dead_code, reason = "the layout of part B's form; the tests put rows only")]
enum ModeChange {
    Put(ModeRow),
    Clear(ModeRowId),
}

/// `people.invite`.
#[derive(Serialize, Deserialize)]
struct InviteArgs {
    kind: PersonKind,
    label: String,
    lasts: u64,
    by_link: bool,
    asks_account: bool,
}

#[derive(Serialize, Deserialize)]
struct Invited {
    invitation: InvitationId,
    person: PersonId,
}

/// `people.accept`.
#[derive(Serialize, Deserialize)]
struct InvitationArgs {
    invitation: InvitationId,
}

/// `people.enrol_key`.
#[derive(Serialize, Deserialize)]
struct EnrolKeyArgs {
    person: PersonId,
    key: PublicKey,
    class: KeyClass,
    possession: Option<Signature>,
}

// ---------------------------------------------------------------------------------------------
// A test pack with a compiled body and a job
// ---------------------------------------------------------------------------------------------

const TRIAL: Name = Name::new("trial");
/// The job, and the verb of the same name its firing calls.
const TRIAL_SWEEP: Name = Name::new("trial.sweep");
/// One row per firing, keyed by the firing's act.
const TRIAL_RAN: Name = Name::new("trial.ran");
/// A verb whose effect leaves the vault through the pack's port.
const TRIAL_SEND: Name = Name::new("trial.send");
/// The port the trial pack offers; a host fills it in `Ports::outside`.
const TRIAL_OUT: Name = Name::new("trial.out");

fn trial_pack() -> Declaration {
    let mut d = Declaration::new(TRIAL, Version::new(1, 0, 0));
    d.body = BodyForm::Compiled;
    d.kinds = vec![KindDecl::new(TRIAL_RAN, TRIAL_RAN, Shape::Table)];
    d.effects = vec![core_pack_api::EffectDecl { name: Name::new("trial.count"), guarded: false }];
    d.verbs = vec![VerbDecl::write(
        TRIAL_SWEEP,
        Name::new("trial.nothing"),
        Name::new("trial.done"),
        core_checkin::classes::REVERSIBLE_WORK,
        Undo::OneWay,
        &[Name::new("trial.count")],
    )];
    d.verbs.push(VerbDecl::write(
        TRIAL_SEND,
        Name::new("trial.nothing"),
        Name::new("trial.done"),
        core_checkin::classes::OUTBOUND_SEND,
        Undo::OneWay,
        &[Name::new("trial.count")],
    ).calling(TRIAL_OUT, TRIAL_OUT_SEND));
    let send = core_pack_api::PortOperation::new(TRIAL_OUT_SEND, core_pack_api::Reach::EffectOutside, Name::new("trial.nothing"), Name::new("trial.done"));
    d.ports_offered = vec![core_pack_api::PortDecl::new(TRIAL_OUT, Name::new("trial.nothing"), Name::new("trial.done")).with(send)];
    d.jobs = vec![JobDecl::new(TRIAL_SWEEP, When::Every { period_ms: 100 })];
    d
}

const TRIAL_OUT_SEND: Name = Name::new("trial.out.send");

struct TrialBody;

impl CompiledBody for TrialBody {
    fn pin(&self) -> core_pack_api::Pin {
        trial_pack().pin()
    }
    fn call(&self, name: &Name, cx: &ActContext, _view: &dyn View, _input: &[u8], _core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        if *name == TRIAL_SEND {
            let _ = _core.call_port(&core_pack_api::PortCall::new(TRIAL_OUT, TRIAL_OUT_SEND), b"hello", None).journalled()?;
            return Ok(Answer { output: Vec::new(), batch: Batch::new(), waits_on: None, ..Answer::default() });
        }
        if *name != TRIAL_SWEEP {
            return Err(Refusal::new(Name::new("trial.no_such_verb"), "not a verb of the trial pack"));
        }
        let key = RowKey::new(TRIAL_RAN, cx.act.to_stored().to_vec());
        // The sweep reads its source, when a test put one there, and says it was asked to read all of it.
        let asked = _view.get(&trial_source()).map(|row| core_pack_api::AskedToRead::whole(trial_source(), row.version())).into_iter().collect();
        Ok(Answer { output: b"swept".to_vec(), batch: Batch::new().expect(key.clone(), Expected::Absent).put(Draft::of(key, TRIAL_RAN, cx.place, &cx.at.0)), waits_on: None, asked, ..Answer::default() })
    }
    fn hook(&self, _: &Name, _: &ActContext, _: &dyn View, _: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

/// The row the trial pack's sweep is asked to read (read coverage), in the pack's own table.
fn trial_source() -> RowKey {
    RowKey::new(TRIAL_RAN, b"the source".to_vec())
}

fn ran(g: &Gate) -> usize {
    g.store.snapshot().scan(&TRIAL_RAN, b"").len()
}

// ---------------------------------------------------------------------------------------------
// The bench
// ---------------------------------------------------------------------------------------------

fn open_args(store: StoreAt, keystore: Keystore, with_trial: bool) -> OpenArgs {
    let (compiled, bodies): (Vec<Declaration>, Vec<Arc<dyn CompiledBody + Send + Sync>>) =
        if with_trial { (vec![trial_pack()], vec![Arc::new(TrialBody)]) } else { (Vec::new(), Vec::new()) };
    OpenArgs { store, keystore, compiled, bodies, ports: Ports::default(), start: Start::NoRootYet, first_person: "Ann".into(), times: at(1_000) }
}

fn opened(r: Result<Gate, Refusal>) -> Gate {
    r.unwrap_or_else(|refusal| panic!("the vault opens: {refusal}"))
}

/// The one Owner of a vault with no root, as this host proves it.
fn owner_req(call: &str, verb: Name, input: Vec<u8>) -> CallReq {
    CallReq { call: CallId::of(&[call.as_bytes()]), verb, input, presented: Presented::OneMachine, for_whom: None, place: place() }
}

/// A call signed by a key of the keystore here, over the challenge of this call.
fn key_req(g: &Gate, key: &KeyHandle, call: &str, verb: Name, input: Vec<u8>, t: Times) -> CallReq {
    let call = CallId::of(&[call.as_bytes()]);
    let message = g.challenge_for(call, t).message();
    let presented = Presented::Key {
        key: g.keystore.public(key).expect("a key of the bench"),
        signature: g.keystore.sign(key, core_people::proof::PURPOSE_CALLER_PROOF, &message).expect("it signs"),
    };
    CallReq { call, verb, input, presented, for_whom: None, place: place() }
}

fn done(answer: CallAnswer) -> (Vec<u8>, Receipt) {
    match answer {
        CallAnswer::Done { output, receipt } => (output, receipt),
        other => panic!("the act was not applied: {other:?}"),
    }
}

fn held(answer: CallAnswer) -> (HeldId, Receipt) {
    match answer {
        CallAnswer::Held { held, receipt } => (held, receipt),
        other => panic!("the act was not held: {other:?}"),
    }
}

fn out<T: for<'a> Deserialize<'a>>(answer: CallAnswer) -> T {
    let (output, _) = done(answer);
    postcard::from_bytes(&output).expect("the verb's output reads")
}

/// Ticks until a tick drains nothing, lands no receipt of an act and refuses nothing; at most
/// `max` ticks, one millisecond apart. Gives the reports.
fn tick_until_quiet(g: &mut Gate, from: u64, max: usize) -> Vec<TickReport> {
    let mut reports = Vec::new();
    for n in 0..max {
        let report = g.tick(at(from + n as u64), TickBudget::default());
        let quiet = report.drained == 0 && report.refused.is_empty() && report.receipts.iter().all(|r| r.verb == VERB_TICK);
        reports.push(report);
        if quiet {
            return reports;
        }
    }
    panic!("not quiet after {max} ticks: {:?}", reports.last().map(|r| (&r.refused, r.drained)));
}

/// The owner and a second person, Bob, who holds `core_decls::grant::powers::WORK` at the vault's place
/// and whose writes always ask (the Owner's row says so): start C, Bob invited and admitted
/// through the core's verbs, then rooted by the owner's key (`Gate::root`, start A), Bob's key
/// enrolled by the owner, his Grant and the row about him given.
struct TwoPeople {
    g: Gate,
    bob: PersonId,
    ann_key: KeyHandle,
    bob_key: KeyHandle,
}

fn two_people(store: StoreAt, keystore: Keystore) -> TwoPeople {
    let mut g = opened(Gate::open(open_args(store, keystore, false)));
    let invite = InviteArgs { kind: PersonKind::Human, label: "Bob".into(), lasts: 10_000_000, by_link: false, asks_account: false };
    let invited: Invited = out(g.call(owner_req("invite bob", Name::new("people.invite"), frame(&invite)), at(1_100)));
    done(g.call(owner_req("bob accepts", Name::new("people.accept"), frame(&InvitationArgs { invitation: invited.invitation })), at(1_200)));
    g.root(Start::OwnersKey, at(1_300)).expect("start A: rooted by the owner's key, every person the rows hold admitted");
    let ann_key = g.signing_key.expect("the owner's key signs on this machine");
    let bob_key = g.keystore.generate();
    let bob_pub = g.keystore.public(&bob_key).expect("bob's key");
    let vault = g.folded.vault.vault();
    let message = core_people::acts::possession_message(vault, invited.person, bob_pub, KeyClass::Device);
    let possession = g.keystore.sign(&bob_key, core_people::acts::PURPOSE_KEY_POSSESSION, &message).expect("bob's key signs its possession");
    let enrol = EnrolKeyArgs { person: invited.person, key: bob_pub, class: KeyClass::Device, possession: Some(possession) };
    let t = at(1_400);
    // Card T10: a change of keys is a guarded act; the Owner's own is held for her one confirm.
    let (enrolment, _) = held(g.call(key_req(&g, &ann_key, "enrol bob's key", Name::new("people.enrol_key"), frame(&enrol), t), t));
    let confirmed = crate::walk::bench::confirm_held(&mut g, &enrolment, t, |g, a, t| {
        let req = key_req(g, &ann_key, "confirm bob's key", Name::new("checkin.answer"), frame(a), t);
        g.call(req, t)
    });
    assert!(confirmed.refused.is_empty(), "{:?}", confirmed.refused);
    let give = Give {
        holder: Holder::person(invited.person),
        role: None,
        powers: [core_decls::grant::powers::WORK].into_iter().collect(),
        reach: Reach::At(place()),
        kind: GrantKind::Ordinary,
        line_maxima: BTreeMap::new(),
        widens: None,
    };
    let t = at(1_500);
    done(g.call(key_req(&g, &ann_key, "give bob", Name::new("grant.give"), frame(&give), t), t));
    let asks = reversible_work_row(&g, invited.person, core_checkin::Mode::AlwaysAsk);
    let t = at(1_510);
    let verb = Name::new("checkin.write_mode_row");
    done(g.call(key_req(&g, &ann_key, "bob always asks", verb, frame(&asks), t), t));
    TwoPeople { g, bob: invited.person, ann_key, bob_key }
}

fn record_frame(text: &str, origin: &[u8]) -> Vec<u8> {
    let args = PutRecordInput {
        kind: core_memory::shapes::KIND_RECORD,
        text: text.into(),
        fields: BTreeMap::new(),
        source: Source::UserStated,
        level: core_rows::scope::level::PRIVATE,
        written_from: Vec::new(),
        origin: origin.to_vec(),
        occurred: None,
    };
    ActInput { place: Some(place()), args: encode(&args), ..ActInput::default() }.encode()
}

fn record_key(origin: &[u8]) -> RowKey {
    RowKey::by_id(core_rows::memory::TABLE_RECORD, core_memory::record_id(&core_memory::shapes::KIND_RECORD, origin).0)
}

// ---------------------------------------------------------------------------------------------
// 1. A held act: called, answered, resumed (or dropped) by ONE tick
// ---------------------------------------------------------------------------------------------

// ---------------------------------------------------------------------------------------------
// The catalogue: a pack installed through `pack.install`
// ---------------------------------------------------------------------------------------------

/// The trial pack installed through `pack.install` by the Owner, and passed by the core's test run.
/// The test run is not a verb of this build: its verdict is written by the test (TRIAL[gate-j2-12]).
fn install_trial(g: &mut Gate, t: u64) {
    install_pack(g, trial_pack(), t);
}

/// The first occurrence of the trial pack's job when the pack is installed at 1,200: the job's first
/// due row is in the commit that puts the pack in force (card T17), the verdict's at 1,200, and no
/// longer in the rebuild of the tables at the next tick. Its grid is 1,200, 1,300, 1,400.
const FIRST_OCCURRENCE: Moment = Moment(1_200);

fn install_pack(g: &mut Gate, decl: Declaration, t: u64) {
    done(g.call(owner_req(&format!("install {}", decl.name), core_pack::verbs::INSTALL, ActInput { args: decl.encode(), ..ActInput::default() }.encode()), at(t)));
    // The verdict of the test run made outside the core, recorded by the Owner (gate-j2-12 mended).
    let verdict = crate::core_body::part_a::pack::VerdictArgs { pack: decl.name.clone(), hash: decl.content_hash(), passed: true };
    done(g.call(owner_req(&format!("the {}'s test run passed", decl.name), crate::core_body::part_a::pack::RECORD_VERDICT, frame(&verdict)), at(t)));
}

// ---------------------------------------------------------------------------------------------
// 3. A due pack job, end to end
// ---------------------------------------------------------------------------------------------

/// The trial pack's own Grant for its verb, given by the Owner (start C: Grant's rows).
fn give_trial(g: &mut Gate, t: u64) {
    give_pack(g, &TRIAL, TRIAL_SWEEP, t);
}

/// A pack's own Grant for one verb of its, given by the Owner.
fn give_pack(g: &mut Gate, pack: &Name, power: Name, t: u64) {
    let give = Give {
        holder: pack_holder(pack),
        role: None,
        powers: [power].into_iter().collect(),
        // A job about nothing is judged at the vault's own level (card T5): a Grant at one place does not cover it.
        reach: Reach::Vault,
        kind: GrantKind::Ordinary,
        line_maxima: BTreeMap::new(),
        widens: None,
    };
    done(g.call(owner_req(&format!("give {pack}"), Name::new("grant.give"), frame(&give)), at(t)));
}

/// The Owner's policy row at the vault for one holder's reversible work.
fn reversible_work_row(g: &Gate, holder: PersonId, mode: core_checkin::Mode) -> ModeChange {
    let ann = g.folded.people.first_person().expect("the first person");
    let about = core_checkin::Subject::Class(core_checkin::classes::REVERSIBLE_WORK);
    let whom = core_checkin::Whom::Person(holder);
    let author = core_checkin::Author::PolicyHolder(ann);
    let id = core_checkin::mode_row_id(&about, &Reach::Vault, &whom, &author);
    ModeChange::Put(ModeRow { id, about, at: Reach::Vault, whom, mode, author })
}

// ---------------------------------------------------------------------------------------------
// 2. An erase, end to end on one machine
// ---------------------------------------------------------------------------------------------

fn search(g: &mut Gate, call: &str, words: &str, t: u64) -> Vec<SearchHit> {
    let q = SearchQuery {
        words: Some(words.into()),
        vector: None,
        tables: Vec::new(),
        limit: 0,
        inside: Vec::new(),
    };
    out(g.call(owner_req(call, Name::new("memory.search"), frame(&q)), at(t)))
}

// ---------------------------------------------------------------------------------------------
// 4. The crash cases: the Gate dropped between two commits of a firing, the store opened again
// ---------------------------------------------------------------------------------------------

/// A folder store and a folder keystore in temporary directories.
struct Disk {
    _dirs: (tempfile::TempDir, tempfile::TempDir),
    store: std::path::PathBuf,
    keys: std::path::PathBuf,
}

fn disk() -> Disk {
    let store = tempfile::tempdir().expect("a folder");
    let keys = tempfile::tempdir().expect("a folder");
    let (s, k) = (store.path().join("vault"), keys.path().to_path_buf());
    Disk { _dirs: (store, keys), store: s, keys: k }
}

fn reopen(d: &Disk, with_trial: bool) -> Gate {
    let ks = Keystore::open(&d.keys).expect("the keystore opens again");
    opened(Gate::open(open_args(StoreAt::Folder(d.store.clone()), ks, with_trial)))
}

/// Bob's act held on a folder store; the due row of its first rung's wait.
fn held_on_disk(d: &Disk) -> (Gate, AskId, DueKey, Moment) {
    let ks = Keystore::open(&d.keys).expect("the keystore opens");
    let TwoPeople { mut g, bob_key, .. } = two_people(StoreAt::Folder(d.store.clone()), ks);
    g.keystore.save().expect("bob's key is saved");
    tick_until_quiet(&mut g, 1_600, 4);
    let t = at(2_000);
    let (held_id, _) = held(g.call(key_req(&g, &bob_key, "bob writes", Name::new("memory.put_record"), record_frame("words", b"bob 3"), t), t));
    let (row, _) = crate::call::read_held(&g.store.snapshot(), &held_id).expect("held");
    let copy = super::due::this_copy(&g);
    let wait = core_schedule::due(&g.store.snapshot(), Moment(u64::MAX), &copy)
        .into_iter()
        .find(|i| i.key.job == core_checkin::JOB_RUNG_WAIT)
        .expect("the ask's first rung waits on a due row");
    (g, row.ask, wait.key, wait.due_at)
}

fn ask_now(g: &Gate, ask: AskId) -> (core_checkin::AskState, u32) {
    let (a, _) = core_checkin::read_ask(&g.store.snapshot(), ask).expect("the ask");
    (a.state, a.rung)
}

/// The claim landed, then the process died before Run's "started". At the first tick after the
/// open, Run's `after_restart` closes the claimed try as lapsed; declared "may be taken again"
/// (this table), the Schedule backs off and fires the same occurrence again, and the ask moves.
#[test]
fn a_crash_after_the_claim_of_a_rungs_wait_loses_nothing_when_the_core_job_may_be_taken_again() {
    let d = disk();
    let (mut g, ask, wait, due_at) = held_on_disk(&d);
    let before = ask_now(&g, ask);
    let report = tick_until(&mut g, at(due_at.0), CORE_JOBS, b"claim");
    assert!(report.refused.is_empty(), "{:?}", report.refused);
    drop(g);

    let mut g = reopen(&d, false);
    let mut t = due_at.0 + 1;
    for _ in 0..8 {
        let report = g.tick(at(t), TickBudget::default());
        assert!(report.refused.is_empty(), "{:?}", report.refused);
        if g.store.snapshot().get(&wait.row_key()).is_none() {
            break;
        }
        let row = g.store.snapshot().get(&wait.row_key()).and_then(|r| DueRow::from_row(&r)).expect("the wait's row");
        t = row.due_at().0.max(t + 1);
    }
    assert!(g.store.snapshot().get(&wait.row_key()).is_none(), "the occurrence ran and its one-time row is gone");
    assert_ne!(ask_now(&g, ask), before, "the rung's wait acted on the ask: {:?}", ask_now(&g, ask));
    let work = core_run::read_work(&g.store.snapshot(), core_run::work_of_occurrence(&wait, due_at)).expect("the wait's work");
    assert_eq!((work.tries(), work.outcome()), (2, Some(&core_run::WorkOutcome::Done)), "the lapsed claim, then the next try");
    println!("J2 CRASH after the claim of a rung's wait: ask {before:?} -> {:?}, {} tries", ask_now(&g, ask), work.tries());
}

// Removed in J7-A: `a_crash_after_the_claim_of_a_rungs_wait_loses_the_wait_when_the_job_is_not_taken_again`.
// Check-in's second pass declares its three jobs "may be taken again" (`core_checkin::jobs()`), so
// the case it showed no longer exists for them; its twin above keeps the crash after the claim, and
// `a_crash_after_the_start_of_a_repeating_job_not_taken_again_stops_the_job_for_good` keeps a job
// declared not taken again.

/// A repeating job of the core, for the crash after "started".
const TRIAL_EVERY: Name = Name::new("gate.trial_every");

fn trial_every_decl() -> JobDecl {
    JobDecl::new(TRIAL_EVERY, When::Every { period_ms: 100 })
}

/// One row per firing of an occurrence: (occurrence, how many times its move ran).
fn trial_every_move(g: &mut Gate, item: &DueItem, _t: Times) -> Result<CoreMove, Refusal> {
    let key = RowKey::new(TRIAL_RAN, item.occurrence.0.to_be_bytes().to_vec());
    let n = g.store.snapshot().get(&key).and_then(|r| r.read::<u64>()).unwrap_or(0);
    Ok(CoreMove::batch(Batch::new().put(Draft::of(key, TRIAL_RAN, item.place, &(n + 1)))))
}

const EVERY_TAKEN_AGAIN: &[CoreJob] =
    &[CoreJob { job: TRIAL_EVERY, what: "a repeating core job", declare: Some(trial_every_decl), taken_again: true, run: trial_every_move }];
const EVERY_NOT_TAKEN_AGAIN: &[CoreJob] =
    &[CoreJob { job: TRIAL_EVERY, what: "a repeating core job", declare: Some(trial_every_decl), taken_again: false, run: trial_every_move }];

fn every_runs(g: &Gate) -> Vec<(u64, u64)> {
    g.store
        .snapshot()
        .scan(&TRIAL_RAN, b"")
        .into_iter()
        .map(|(k, r)| (u64::from_be_bytes(k[..8].try_into().expect("8 bytes")), r.read::<u64>().expect("a count")))
        .collect()
}

/// Start C on a folder; the first tick's rebuild arms the repeating job and fires it at 1,100.
fn every_on_disk(d: &Disk, jobs: &[CoreJob]) -> Gate {
    let ks = Keystore::open(&d.keys).expect("the keystore opens");
    let mut g = opened(Gate::open(open_args(StoreAt::Folder(d.store.clone()), ks, true)));
    let report = tick_with(&mut g, at(1_100), TickBudget::default(), jobs);
    assert!(report.refused.is_empty(), "{:?}", report.refused);
    assert_eq!(every_runs(&g), vec![(1_100, 1)], "armed at the first tick and fired");
    g
}

fn ticks(g: &mut Gate, jobs: &[CoreJob], from: u64, to: u64, step: u64) {
    let mut t = from;
    while t <= to {
        let report = tick_with(g, at(t), TickBudget::default(), jobs);
        assert!(report.refused.is_empty(), "at {t}: {:?}", report.refused);
        t += step;
    }
}

/// The same crash with the job not taken again: the try of the earlier process is unconfirmed
/// (RN-4, RN-9), Run answers `Wait` for ever, the due row stays started, and the job never fires
/// again. No verb of this build writes a try off, so nothing ends it (TRIAL[gate-j2-17]).
#[test]
fn a_crash_after_the_start_of_a_repeating_job_not_taken_again_stops_the_job_for_good() {
    let d = disk();
    let mut g = every_on_disk(&d, EVERY_NOT_TAKEN_AGAIN);
    tick_until(&mut g, at(1_200), EVERY_NOT_TAKEN_AGAIN, b"start");
    drop(g);
    let mut g = reopen(&d, true);
    ticks(&mut g, EVERY_NOT_TAKEN_AGAIN, 1_201, 1_700, 50);
    assert_eq!(every_runs(&g), vec![(1_100, 1)], "nothing ran after the crash");
    let row = g.store.snapshot().get(&DueKey::new(TRIAL_EVERY, None).row_key()).and_then(|r| DueRow::from_row(&r)).expect("the row");
    assert!(row.started_at().is_some(), "the occurrence of 1,200 is never answered");
    let work = core_run::read_work(&g.store.snapshot(), core_run::work_of_occurrence(&DueKey::new(TRIAL_EVERY, None), Moment(1_200))).expect("the work");
    let latest = work.latest().expect("a try").id;
    assert_eq!(core_run::read_try(&g.store.snapshot(), latest).expect("the try").state(), core_run::TryState::Unconfirmed);
}

/// The act landed, then the process died before Run's end. Taken again, the occurrence fires again;
/// the move's commit carries the act's call key, so the second firing finds the act applied and
/// ends done without running the move twice.
#[test]
fn a_crash_after_the_act_of_a_job_taken_again_does_not_run_its_move_twice() {
    let d = disk();
    let mut g = every_on_disk(&d, EVERY_TAKEN_AGAIN);
    tick_until(&mut g, at(1_200), EVERY_TAKEN_AGAIN, b"act");
    assert_eq!(every_runs(&g), vec![(1_100, 1), (1_200, 1)], "the move landed before the crash");
    drop(g);
    let mut g = reopen(&d, true);
    ticks(&mut g, EVERY_TAKEN_AGAIN, 1_201, 1_600, 1);
    let runs = every_runs(&g);
    assert_eq!(runs[1], (1_200, 1), "the occurrence of 1,200 ran its move once: {runs:?}");
    assert!(runs.len() >= 4, "and the job counts on: {runs:?}");
}

// ---------------------------------------------------------------------------------------------
// 5. Intents: `effect::work` once per tick; `effect::route_settled` for an intent's own ask
// ---------------------------------------------------------------------------------------------

// ---------------------------------------------------------------------------------------------
// People's deadline: an invitation's end
// ---------------------------------------------------------------------------------------------

// ---------------------------------------------------------------------------------------------
// What a host must do so that a held act ever resumes
// ---------------------------------------------------------------------------------------------

// ---------------------------------------------------------------------------------------------
// 7. The joins the tick owes to Schedule and Run (a woken try across a reopen; a Grant taken back;
//    a firing judged at its location)
// ---------------------------------------------------------------------------------------------

/// Start C on a folder, the trial pack compiled into the build (not installed).
fn start_c_on_disk(d: &Disk) -> Gate {
    let mut g = reopen(d, true);
    tick_until_quiet(&mut g, 1_100, 4);
    g
}

/// The test's own rows, landed as one commit of the core's own work at `place`.
fn core_write(g: &mut Gate, batch: Batch, place: Place, t: u64) {
    let mut c = CoreCommit::new(g, VERB_TICK, b"the test's rows").batch(batch);
    c.place = place;
    land(g, c, at(t)).expect("the test's rows land");
}

fn latest_try(g: &Gate, work: core_run::WorkId) -> core_run::TryRow {
    let view = g.store.snapshot();
    let latest = core_run::read_work(&view, work).expect("the work").latest().expect("a try").id;
    core_run::read_try(&view, latest).expect("the try")
}

/// The door behind it (Run's `wake_held_by`): a try parked by an earlier process and woken from
/// the feed is this process's worker's from the wake on, so the same tick's recovery of an earlier
/// boot's tries (`after_restart`, the step after the wake) leaves it running, and its worker ends
/// it. Woken with the worker that parked it, that tick marked it unconfirmed (its kind is not
/// taken again), and the work never ended.
#[test]
fn a_try_parked_before_a_reopen_and_woken_from_the_feed_is_this_processs_and_the_same_tick_leaves_it() {
    let d = disk();
    let mut g = start_c_on_disk(&d);
    // A try of this machine parked on a row, through Run's own moves.
    let here = super::due::run_here(&g, Moment(1_200));
    let holder = super::due::worker(&g);
    let signal = RowKey::new(TRIAL_RAN, b"the signal".to_vec());
    let work = core_run::WorkId(Id::of(PURPOSE_TICK, &[b"a test's work"]));
    let new = core_run::NewWork {
        work,
        kind: core_run::WorkKind::new(Name::new("gate.trial_work")),
        place: place(),
        paid: false,
        named: [core_machine::MachineId(g.machine)].into_iter().collect(),
        root: None,
        started_under: core_run::StartedUnder { act: Id::of(PURPOSE_TICK, &[b"a test's act"]), grant: None },
        parent: None,
    };
    let (try_id, batch) = core_run::enqueue(&g.store.snapshot(), &here, new, 1_000_000).expect("enqueued");
    core_write(&mut g, batch, place(), 1_200);
    let batch = core_run::claim_under_grant(&g.store.snapshot(), &here, try_id, holder, 1_000_000, true, None).expect("claimed");
    core_write(&mut g, batch, place(), 1_200);
    let at_try = core_run::read_try(&g.store.snapshot(), try_id).expect("the try").reference();
    let core_run::Started::Running(batch) = core_run::start(&g.store.snapshot(), &here, at_try, &holder, true, None).expect("started") else {
        panic!("the Grant is live")
    };
    core_write(&mut g, batch, place(), 1_200);
    let batch = core_run::park(&g.store.snapshot(), &here, at_try, core_run::WaitFor::Row(signal.clone())).expect("parked");
    core_write(&mut g, batch, place(), 1_200);
    tick_until_quiet(&mut g, 1_210, 4);
    drop(g);

    let mut g = reopen(&d, true);
    core_write(&mut g, Batch::new().put(Draft::of(signal, TRIAL_RAN, place(), &1u64)), place(), 1_300);
    let report = g.tick(at(1_310), TickBudget::default());
    assert!(report.refused.is_empty(), "{:?}", report.refused);
    let woken = core_run::read_try(&g.store.snapshot(), try_id).expect("the try");
    let worker = super::due::worker(&g);
    assert_ne!(worker, holder, "another process, another worker");
    assert_eq!((woken.state(), woken.holder()), (core_run::TryState::Running, Some(worker)), "woken for this process's worker, and left by its tick");
    let here = super::due::run_here(&g, Moment(1_320));
    let batch = core_run::end(&g.store.snapshot(), &here, woken.reference(), &worker, core_run::EndHow::Done).expect("its worker ends it");
    core_write(&mut g, batch, place(), 1_320);
    let row = core_run::read_work(&g.store.snapshot(), work).expect("the work");
    assert_eq!((row.tries(), row.outcome()), (1, Some(&core_run::WorkOutcome::Done)), "the same try, ended once");
}

/// One firing of `decl` about `subject`, due at `t`, armed by hand under `who`'s Grant.
fn arm_under(g: &mut Gate, decl: &JobDecl, who: PersonId, grant: core_grant::GrantId, subject: &[u8], t: u64) -> DueKey {
    let key = DueKey::new(decl.name.clone(), Some(Id::of(PURPOSE_TICK, &[subject])));
    let arming = core_schedule::Arming {
        now: Moment(t),
        place: place(),
        this_copy: g.copy.storage,
        armed_by: Some(core_schedule::ArmedBy { who: who.0, grant: Some(grant.0), by_arming_power: false }),
    };
    // A deadline is armed with its moment; a repeating job is first due as it is armed.
    let trigger = matches!(decl.when, When::Deadline).then_some(core_decls::schedule::Trigger::At(Moment(t)));
    let batch = core_schedule::arm(&g.store.snapshot(), decl, key.subject, trigger, &core_schedule::InForce::new(), &arming).expect("armed");
    core_write(g, batch, place(), t);
    key
}

/// A firing of the trial pack's job armed by hand under a second person's Grant, its act held for
/// the Owner's ask and its try parked on the held row. Gives the Gate, the Grant, the firing's due
/// row and work, the held act and the Owner's go for it (not yet sent). The pack's own row fired
/// at the rebuild and is held too; nobody answers that one.
fn held_firing_under_a_grant(d: &Disk) -> (Gate, core_grant::GrantId, DueKey, core_run::WorkId, HeldId, AnswerArgs) {
    let mut g = start_c_on_disk(d);
    give_trial(&mut g, 1_150);
    let invite = InviteArgs { kind: PersonKind::Human, label: "the armer".into(), lasts: 10_000_000, by_link: false, asks_account: false };
    let invited: Invited = out(g.call(owner_req("invite the armer", Name::new("people.invite"), frame(&invite)), at(1_160)));
    done(g.call(owner_req("the armer accepts", Name::new("people.accept"), frame(&InvitationArgs { invitation: invited.invitation })), at(1_170)));
    let give = Give {
        holder: Holder::person(invited.person.0),
        role: None,
        powers: [core_decls::grant::powers::WORK].into_iter().collect(),
        reach: Reach::At(place()),
        kind: GrantKind::Ordinary,
        line_maxima: BTreeMap::new(),
        widens: None,
    };
    done(g.call(owner_req("give the armer", Name::new("grant.give"), frame(&give)), at(1_180)));
    let grant = core_grant::grants_of_holder(&g.folded.grant, &Holder::person(invited.person.0))[0];
    install_trial(&mut g, 1_200);
    g.tick(at(1_210), TickBudget::default());
    let key = arm_under(&mut g, &trial_pack().jobs.remove(0), invited.person, grant, b"armed under a grant", 1_220);
    let report = g.tick(at(1_230), TickBudget::default());
    assert!(report.refused.is_empty(), "{:?}", report.refused);
    let work = core_run::work_of_occurrence(&key, Moment(1_220));
    let (held_id, row) = report
        .receipts
        .iter()
        .filter(|r| r.verb == TRIAL_SWEEP && r.end == ReceiptEnd::Held)
        .filter_map(|r| crate::call::read_held(&g.store.snapshot(), &crate::judge::held_of(r.call)))
        .map(|(row, _)| (row.id, row))
        .find(|(_, row)| matches!(row.origin, crate::call::FrozenOrigin::Job { work: w, .. } if w == work.0))
        .expect("the firing's act is held");
    let parked = latest_try(&g, work);
    assert_eq!((parked.state(), parked.record().grant), (core_run::TryState::Parked, Some(grant.0)), "parked, and its record names the armer's Grant");
    let go = AnswerArgs { ask: row.ask, reply: Reply::ApproveOnce, proof: ProofKind::ConfirmByHand, effect: row.effect };
    (g, grant, key, work, held_id, go)
}

/// The door of the resume: a go and a take-back that land between two ticks. The tick's settled
/// asks run before its recheck of the Grants, and the resume judges the pack, whose own Grant
/// still stands; so the resume checks the firing's try and the Grant its record names first. The
/// held act is dropped with Run's word and never lands; the try ends revoked in the same tick.
#[test]
fn a_go_does_not_resume_a_parked_firing_whose_armers_grant_was_taken_back_before_the_tick() {
    let d = disk();
    let (mut g, grant, key, work, held_id, go) = held_firing_under_a_grant(&d);
    done(g.call(owner_req("the owner approves", Name::new("checkin.answer"), frame(&go)), at(1_240)));
    done(g.call(owner_req("the owner takes the grant back", Name::new("grant.take_back"), frame(&core_grant::fold::TakeBack { grant })), at(1_250)));
    let report = g.tick(at(1_260), TickBudget::default());
    assert_eq!(ran(&g), 0, "the held act did not land");
    assert!(crate::call::read_held(&g.store.snapshot(), &held_id).is_none(), "the held act is dropped");
    let dropped = report.receipts.iter().find(|r| r.verb == TRIAL_SWEEP && r.end == ReceiptEnd::Dropped).expect("dropped with a receipt");
    assert_eq!(dropped.word, Some(core_run::words::GRANT_GONE));
    let tr = latest_try(&g, work);
    assert_eq!((tr.state(), tr.closed_as()), (core_run::TryState::Closed, Some(&core_run::ClosedAs::Revoked)));
    assert!(core_schedule::started(&g.store.snapshot()).iter().all(|(k, _)| *k != key), "its due row is answered in the tick that revoked it");
    for t in [1_270, 1_280] {
        g.tick(at(t), TickBudget::default());
    }
    assert_eq!((ran(&g), ask_now(&g, go.ask).0), (0, core_checkin::AskState::Withdrawn), "the go that was not bound is withdrawn with the act");
    assert!(g.store.markers(&core_checkin::WORK_SETTLED).iter().all(|m| m.key.as_slice() != go.ask.0.to_stored().as_slice()), "and its settled marker is cleared");
}

/// The owner's ruling "a Grant taken back ends a reserved job", for a job that WAITS ON A HELD INNER
/// ACT (the row the call door keeps for it, its continuation owed by `gate.inner_decided`). The
/// armer's Grant is taken back before the tick that would run the body again: the tick checks the
/// revocation first, so the body does not run, the waiting row and the key of its call leave with
/// the marker, and the firing's try is closed.
/// Old-fix property GA17: a parked act is resumed only when its wait allows it.
#[test]
fn a_job_that_waits_on_a_held_inner_act_does_not_run_again_once_its_armers_grant_was_taken_back() {
    let d = disk();
    let (mut g, grant, _, work, held_id, _) = held_firing_under_a_grant(&d);
    let (row, _) = crate::call::read_held(&g.store.snapshot(), &held_id).expect("the firing's act");
    let inner = HeldId(Id::of(PURPOSE_TICK, &[b"a held inner act"]));
    let waiting = crate::call::WaitingAct {
        call: row.call,
        verb: row.verb.clone(),
        input: row.input.clone(),
        place: row.place,
        at: row.place,
        actor: row.actor.clone(),
        for_whom: row.for_whom,
        origin: row.origin.clone(),
        request: row.request,
        inner,
        inner_dropped: None,
        handed: None,
        random: None,
    };
    let call_key = RowKey::by_id(crate::kinds::TABLE_CALL, row.call.0);
    assert!(g.store.snapshot().get(&call_key).is_some(), "the key of the firing's call");
    let batch = Batch::new()
        .put(Draft::of(crate::call::waiting_key(&inner), crate::kinds::KIND_WAITING, row.place, &waiting))
        .owe(crate::kinds::WORK_INNER_DECIDED, inner.0.to_stored().to_vec());
    let c = CoreCommit::new(&g, VERB_TICK, b"the firing waits on an inner act").batch(batch);
    land(&mut g, c, at(1_240)).expect("the waiting row and its owed continuation land");
    // A row the view served the try while it ran, as the step's commit records it.
    let tr = latest_try(&g, work);
    let one_served = core_run::Served { key: call_key.clone(), version: g.store.snapshot().get(&call_key).expect("a row").version(), place: row.place, part: None };
    let served = core_run::record_served(&g.store.snapshot(), &super::due::run_here(&g, Moment(1_245)), tr.reference(), &[one_served]).expect("served");
    core_write(&mut g, served, place(), 1_245);
    assert_eq!(core_run::served(&g.store.snapshot(), tr.id()).len(), 1, "the try was served a row");
    done(g.call(owner_req("the owner takes the grant back", Name::new("grant.take_back"), frame(&core_grant::fold::TakeBack { grant })), at(1_250)));
    let report = g.tick(at(1_260), TickBudget::default());
    assert_eq!(ran(&g), 0, "the body did not run again: {:?}", report.refused);
    assert_eq!(latest_try(&g, work).closed_as(), Some(&core_run::ClosedAs::Revoked), "the try ended as revoked");
    assert!(core_run::served(&g.store.snapshot(), tr.id()).is_empty(), "what the try was served is dropped after the revoke");
    assert!(crate::call::read_waiting(&g.store.snapshot(), &inner).is_none(), "the waiting row is dropped");
    assert!(g.store.snapshot().get(&call_key).is_none(), "with the key of its call");
    assert!(g.store.markers(&crate::kinds::WORK_INNER_DECIDED).is_empty(), "and the marker that owed its continuation");
    assert_eq!(latest_try(&g, work).state(), core_run::TryState::Closed, "the firing's try is over");
    for t in [1_270, 1_280] {
        g.tick(at(t), TickBudget::default());
    }
    assert_eq!(ran(&g), 0, "the act never landed");
}

/// Line's late settlement, the door of `settle::settle_holds`: a hold still held whose try ended
/// done (the effect is confirmed, and no commit of an outcome settled the hold) is settled at the
/// tick, for the whole hold when no cost was reported (LN-3), and once.
#[test]
fn a_hold_still_held_whose_try_ended_done_is_settled_whole_at_the_tick_and_only_once() {
    let d = disk();
    let mut g = start_c_on_disk(&d);
    let me = core_machine::MachineId(g.machine);
    let act = Id::of(PURPOSE_TICK, &[b"a paid act"]);
    // A line this machine issues, and the act's one hold on it.
    let unit = core_line::Unit::new(core_line::UnitClass::Cash, Name::new("usd"));
    let spec = core_line::LineSpec { payer: Id::of(PURPOSE_TICK, &[b"a payer"]), unit: unit.clone(), place: place(), issuer: None };
    let (line, batch) = {
        let here = core_line::ThisMachine { machine: me, machines: &g.folded.machine };
        core_line::open_line(&g.store.snapshot(), &here, &spec, Id::of(PURPOSE_TICK, &[b"a line"])).expect("a line opens")
    };
    core_write(&mut g, batch, place(), 1_200);
    let request = core_line::HoldRequest { line, amount: 500, unit, held_for: core_line::HeldFor::Act(act) };
    let answer = {
        let here = core_line::ThisMachine { machine: me, machines: &g.folded.machine };
        core_line::hold(&g.store.snapshot(), &here, &request, core_line::Cap::AtMost(10_000), None).expect("a hold")
    };
    let core_line::HoldAnswer::Held { batch, hold } = answer else { panic!("this machine is the issuer, so the hold is written here") };
    core_write(&mut g, batch, place(), 1_201);
    // Paid work of this machine whose try carries the hold and ends done, through Run's own moves.
    let here = super::due::run_here(&g, Moment(1_210));
    let holder = super::due::worker(&g);
    let work = core_run::WorkId(Id::of(PURPOSE_TICK, &[b"a paid work"]));
    let new = core_run::NewWork {
        work,
        kind: core_run::WorkKind::new(Name::new("gate.trial_paid_work")),
        place: place(),
        paid: true,
        named: [me].into_iter().collect(),
        root: None,
        started_under: core_run::StartedUnder { act, grant: None },
        parent: None,
    };
    let (try_id, batch) = core_run::enqueue(&g.store.snapshot(), &here, new, 1_000_000).expect("enqueued");
    core_write(&mut g, batch, place(), 1_210);
    let batch = core_run::claim_under_grant(&g.store.snapshot(), &here, try_id, holder, 1_000_000, true, Some(&hold)).expect("claimed");
    core_write(&mut g, batch, place(), 1_210);
    let at_try = core_run::read_try(&g.store.snapshot(), try_id).expect("the try").reference();
    let core_run::Started::Running(batch) = core_run::start(&g.store.snapshot(), &here, at_try, &holder, true, Some(&hold)).expect("started") else {
        panic!("no Grant to lose")
    };
    core_write(&mut g, batch, place(), 1_210);
    let batch = core_run::end(&g.store.snapshot(), &here, at_try, &holder, core_run::EndHow::Done).expect("ended");
    core_write(&mut g, batch, place(), 1_210);
    let ended = core_run::read_try(&g.store.snapshot(), try_id).expect("the try");
    assert_eq!((ended.closed_as(), ended.record().hold), (Some(&core_run::ClosedAs::Ended(core_run::EndHow::Done)), Some(hold.hold)));
    let hold_row = |g: &Gate| core_line::read_hold_row(&g.store.snapshot(), &hold.hold).expect("the hold");
    assert_eq!(hold_row(&g).stage, core_line::HoldStage::Held, "nothing settled it yet");

    let report = g.tick(at(1_300), TickBudget::default());
    assert!(report.refused.is_empty(), "{:?}", report.refused);
    let settled = hold_row(&g);
    assert_eq!((settled.stage, settled.charged), (core_line::HoldStage::Spent, 500), "settled at the tick, the whole hold");
    let report = g.tick(at(1_310), TickBudget::default());
    assert!(report.refused.is_empty(), "{:?}", report.refused);
    assert_eq!(hold_row(&g), settled, "settled once");
}

/// The other close of a firing's try: the act was held for an ask, so its body runs at the resume,
/// while the try is parked. What the view serves it then is recorded for that same try, and the
/// close that follows the resume (`due::end_held_firing`) writes the row of read coverage.
#[test]
fn a_held_firing_that_reads_its_source_at_the_resume_leaves_its_row_of_read_coverage_too() {
    let d = disk();
    let mut g = start_c_on_disk(&d);
    give_trial(&mut g, 1_150);
    core_write(&mut g, Batch::new().put(Draft::of(trial_source(), TRIAL_RAN, place(), &7u64)), place(), 1_170);
    let version = g.store.snapshot().get(&trial_source()).expect("the source").version();
    install_trial(&mut g, 1_200);
    let report = g.tick(at(1_300), TickBudget::default());
    let held_receipt = report.receipts.iter().find(|r| r.verb == TRIAL_SWEEP && r.end == ReceiptEnd::Held).expect("the firing's act is held");
    let (row, _) = crate::call::read_held(&g.store.snapshot(), &crate::judge::held_of(held_receipt.call)).expect("the held act");
    assert!(core_run::read_coverage_of(&g.store.snapshot(), &trial_source()).is_empty(), "the body has not run: nothing is known yet");
    let answer = AnswerArgs { ask: row.ask, reply: Reply::ApproveOnce, proof: ProofKind::ConfirmByHand, effect: row.effect };
    done(g.call(owner_req("the owner approves the sweep", Name::new("checkin.answer"), frame(&answer)), at(1_310)));
    let report = g.tick(at(1_320), TickBudget::default());
    assert!(report.refused.is_empty(), "{:?}", report.refused);
    let tr = latest_try(&g, core_run::work_of_occurrence(&DueKey::new(TRIAL_SWEEP, None), FIRST_OCCURRENCE));
    assert_eq!(tr.closed_as(), Some(&core_run::ClosedAs::Ended(core_run::EndHow::Done)));
    let view = g.store.snapshot();
    let read = core_run::ReadCoverage { source: trial_source(), version, unit: core_run::ReadUnit::BytesOfOneRow, asked: None, read: None };
    assert_eq!(core_run::read_coverage_of(&view, &trial_source()), [(tr.id(), read)], "asked whole and read whole, by the try that was parked");
    assert!(core_run::served(&view, tr.id()).is_empty(), "what the try was served is dropped after its close");
}

// ---------------------------------------------------------------------------------------------
// A job run as a verb that reads its place from the frame of its input
// ---------------------------------------------------------------------------------------------
