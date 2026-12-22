//! Joined tests of the tick (J2): every vault is made with `Gate::open` (start C, or start C
//! rooted by `Gate::root` as start A), in memory or in a folder of a temporary directory; every
//! act is called through `Gate::call` with the core's own verbs; the tick runs with the real
//! `call::resume_held`, `call::drop_held`, `call::run`, `effect::work`, `effect::route_settled`
//! and `open::rebuild_tables`. Where a step of the path is not a verb of this build, the test says
//! so on that line (the core's test run's verdict, the first commit of an erase).

use super::due::CoreMove;
use super::*;
use crate::core_body::part_a::memory::{EraseReport, PutRecordInput, SearchHit, SearchQuery};
use crate::judge::pack_holder;
use crate::open::{OpenArgs, Start, StoreAt, vault_place};
use crate::types::{CallAnswer, CallId, CallReq, HeldId, Ports};
use crate::verbs::VerbBody;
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

/// Start C in memory, the trial pack compiled into the build (not installed).
fn start_c() -> Gate {
    opened(Gate::open(open_args(StoreAt::InMemory, Keystore::in_memory(), true)))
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
    };
    ActInput { place: Some(place()), args: encode(&args), ..ActInput::default() }.encode()
}

fn record_key(origin: &[u8]) -> RowKey {
    RowKey::by_id(core_rows::memory::TABLE_RECORD, core_memory::record_id(&core_memory::shapes::KIND_RECORD, origin).0)
}

fn settled_markers(g: &Gate) -> usize {
    g.store.markers(&core_checkin::WORK_SETTLED).len()
}

// ---------------------------------------------------------------------------------------------
// 1. A held act: called, answered, resumed (or dropped) by ONE tick
// ---------------------------------------------------------------------------------------------

#[test]
fn a_held_act_answered_with_a_go_is_applied_by_one_tick_and_a_second_tick_does_nothing() {
    let TwoPeople { mut g, ann_key, bob_key, bob, .. } = two_people(StoreAt::InMemory, Keystore::in_memory());
    tick_until_quiet(&mut g, 1_600, 4);
    let start = g.seq();

    // Bob's write waits: the Owner's row asks before his reversible work.
    let t = at(2_000);
    let (held_id, receipt) = held(g.call(key_req(&g, &bob_key, "bob writes", Name::new("memory.put_record"), record_frame("bob's words", b"bob 1"), t), t));
    assert_eq!(receipt.end, ReceiptEnd::Held);
    assert_eq!(receipt.actor, Holder::person(bob));
    let (row, _) = crate::call::read_held(&g.store.snapshot(), &held_id).expect("the held act is a row");
    assert!(g.store.snapshot().get(&record_key(b"bob 1")).is_none(), "nothing of the act yet");
    let held_at = g.seq();

    // The Owner, on the rung and not the asker, answers with a go for exactly its effect.
    let answer = AnswerArgs { ask: row.ask, reply: Reply::ApproveOnce, proof: ProofKind::ConfirmByHand, effect: row.effect };
    let t = at(2_100);
    done(g.call(key_req(&g, &ann_key, "ann approves", Name::new("checkin.answer"), frame(&answer), t), t));
    assert_eq!(settled_markers(&g), 1, "the answer owes the settled marker");
    let answered_at = g.seq();

    // ONE tick: route_settled (not an intent's ask), then resume_held; the act lands.
    let report = g.tick(at(2_200), TickBudget::default());
    assert!(report.refused.is_empty(), "{:?}", report.refused);
    let snap = g.store.snapshot();
    let landed = snap.get(&record_key(b"bob 1")).expect("the act was applied");
    let applied = report.receipts.iter().find(|r| r.verb == Name::new("memory.put_record")).expect("the act's receipt is in the tick's report");
    assert_eq!((applied.end, applied.actor), (ReceiptEnd::Applied, Holder::person(bob)));
    assert_eq!(landed.stamp.basis, applied.id.0, "the row and the receipt are one commit");
    assert!(crate::call::read_held(&snap, &held_id).is_none(), "the held row is gone");
    assert_eq!(core_checkin::read_ask(&snap, row.ask).expect("the ask").0.state, core_checkin::AskState::Spent, "its answer spent");
    assert_eq!(settled_markers(&g), 0, "the marker cleared");
    let resumed_at = g.seq();
    let tick_kinds: Vec<String> = report.receipts.iter().map(|r| r.verb.to_string()).collect();
    println!(
        "J2 COMMITS one act that asks, call to done: held {} + answer {} + tick {} = {} (tick's receipts: {tick_kinds:?})",
        held_at - start,
        answered_at - held_at,
        resumed_at - answered_at,
        resumed_at - start
    );

    // A second tick: nothing drained, no act, nothing refused (at most the feed's acknowledgement).
    let report = g.tick(at(2_300), TickBudget::default());
    assert!(report.refused.is_empty(), "{:?}", report.refused);
    assert_eq!(report.drained, 0);
    assert!(report.receipts.iter().all(|r| r.verb == VERB_TICK), "only the tick's own bookkeeping: {:?}", report.receipts.iter().map(|r| &r.verb).collect::<Vec<_>>());
}

#[test]
fn a_held_act_answered_with_a_deny_is_dropped_by_one_tick_with_a_receipt_and_nothing_of_it() {
    let TwoPeople { mut g, ann_key, bob_key, .. } = two_people(StoreAt::InMemory, Keystore::in_memory());
    tick_until_quiet(&mut g, 1_600, 4);
    let t = at(2_000);
    let (held_id, _) = held(g.call(key_req(&g, &bob_key, "bob writes", Name::new("memory.put_record"), record_frame("refused words", b"bob 2"), t), t));
    let (row, _) = crate::call::read_held(&g.store.snapshot(), &held_id).expect("held");
    let answer = AnswerArgs { ask: row.ask, reply: Reply::Deny, proof: ProofKind::ConfirmByHand, effect: row.effect };
    let t = at(2_100);
    done(g.call(key_req(&g, &ann_key, "ann denies", Name::new("checkin.answer"), frame(&answer), t), t));

    let report = g.tick(at(2_200), TickBudget::default());
    assert!(report.refused.is_empty(), "{:?}", report.refused);
    let dropped = report.receipts.iter().find(|r| r.end == ReceiptEnd::Dropped).expect("a receipt of the drop");
    assert_eq!(dropped.verb, Name::new("memory.put_record"));
    assert_eq!(dropped.word, Some(words::ASK_DENIED), "the deny's word: the ask closed with no word of its own");
    let snap = g.store.snapshot();
    assert!(snap.get(&record_key(b"bob 2")).is_none(), "nothing of the act was written");
    assert!(crate::call::read_held(&snap, &held_id).is_none(), "the held row is gone");
    assert_eq!(settled_markers(&g), 0);
    let report = g.tick(at(2_300), TickBudget::default());
    assert_eq!(report.drained, 0);
    assert!(report.receipts.iter().all(|r| r.verb == VERB_TICK));
}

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

#[test]
fn a_pack_installed_through_pack_install_is_in_the_table_of_verbs_after_the_tick_drains_its_marker() {
    let mut g = start_c();
    tick_until_quiet(&mut g, 1_100, 4);
    assert!(g.verbs.get(&TRIAL_SWEEP).is_none(), "compiled, not installed: inert (PK-4)");
    install_trial(&mut g, 1_200);
    let owed = g.store.markers(&core_pack::catalogue::WORK_REBUILD_VERB_TABLE).len();
    assert!(owed >= 1, "the install and the verdict owe the rebuild");

    let report = g.tick(at(1_300), TickBudget::default());
    assert!(g.store.markers(&core_pack::catalogue::WORK_REBUILD_VERB_TABLE).is_empty(), "every marker drained by one rebuild");
    assert!(report.drained >= owed);
    assert!(matches!(g.verbs.get(&TRIAL_SWEEP).map(|r| &r.body), Some(VerbBody::Pack(_))), "the pack's verb runs here");
    assert!(g.verbs.runs_here(&TRIAL));
    // The commit that put the pack in force armed its job (card T17), and the due step fired it in
    // this tick. The trial pack asks for no Grant, so the install gave it none: the firing is
    // refused with Grant's word.
    let words: Vec<&Name> = report.refused.iter().map(|r| &r.word).collect();
    assert_eq!(words, [&core_grant::words::MISSING_POWER], "{:?}", report.refused);
    let row = g.store.snapshot().get(&DueKey::new(TRIAL_SWEEP, None).row_key()).and_then(|r| DueRow::from_row(&r)).expect("armed in the commit that put the pack in force");
    assert_eq!(row.next_due(), Moment(1_400), "due since 1,200, fired at 1,300 and refused; a job not taken again counts on along its grid");
    assert_eq!(ran(&g), 0);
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

/// The Owner's policy row at the vault: the trial pack's reversible work never asks. A pack is no
/// person and has no role, so with no row the mode in force for it is "always ask".
fn trial_never_asks(g: &mut Gate, t: u64) {
    pack_never_asks(g, &TRIAL, t);
}

fn pack_never_asks(g: &mut Gate, pack: &Name, t: u64) {
    let row = reversible_work_row(g, PersonId(pack_holder(pack).id), core_checkin::Mode::NeverAsk);
    let verb = Name::new("checkin.write_mode_row");
    done(g.call(owner_req(&format!("{pack} never asks"), verb, frame(&row)), at(t)));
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

fn trial_row(g: &Gate) -> DueRow {
    g.store.snapshot().get(&DueKey::new(TRIAL_SWEEP, None).row_key()).and_then(|r| DueRow::from_row(&r)).expect("the job's due row")
}

#[test]
fn a_due_pack_job_is_armed_at_install_claimed_started_fired_through_call_closed_and_counts_on() {
    let mut g = start_c();
    tick_until_quiet(&mut g, 1_100, 4);
    give_trial(&mut g, 1_150);
    trial_never_asks(&mut g, 1_160);
    install_trial(&mut g, 1_200);
    let before = g.seq();
    let report = g.tick(at(1_300), TickBudget::default());
    assert!(report.refused.is_empty(), "{:?}", report.refused);
    assert_eq!(ran(&g), 1, "armed at the rebuild and fired in the same tick, once");
    let act = report.receipts.iter().find(|r| r.verb == TRIAL_SWEEP && r.actor == pack_holder(&TRIAL)).expect("the firing's act");
    assert_eq!(act.end, ReceiptEnd::Applied, "the act runs as the pack, under its own Grant, and is applied");
    assert!(!act.under.is_empty(), "under the pack's Grant");
    let row = trial_row(&g);
    assert_eq!((row.started_at(), row.finished_at(), row.next_due()), (None, Some(Moment(1_300)), Moment(1_400)), "closed, next due on its grid");
    let key = DueKey::new(TRIAL_SWEEP, None);
    let work = core_run::read_work(&g.store.snapshot(), core_run::work_of_occurrence(&key, FIRST_OCCURRENCE)).expect("the firing was claimed as a Run");
    assert_eq!(work.outcome(), Some(&core_run::WorkOutcome::Done));
    let firing: Vec<String> = report.receipts.iter().filter(|r| r.verb == TRIAL_SWEEP).map(|r| format!("{:?}", r.end)).collect();
    println!("J2 COMMITS one due job's firing: {} receipts under its name ({firing:?}); the tick wrote {} commits", firing.len(), g.seq() - before);

    // Not before its due time; then five periods missed (1,400 to 1,800): it runs once.
    let report = g.tick(at(1_350), TickBudget::default());
    assert!(report.refused.is_empty());
    assert_eq!(ran(&g), 1);
    assert_eq!(report.next_wake, Some(Moment(1_400)), "the host may sleep until the next occurrence");
    let report = g.tick(at(1_850), TickBudget::default());
    assert!(report.refused.is_empty(), "{:?}", report.refused);
    assert_eq!(ran(&g), 2, "it runs once, whatever it missed");
    assert_eq!(trial_row(&g).next_due(), Moment(1_900), "then counts on from now along its grid");
    g.tick(at(1_860), TickBudget::default());
    assert_eq!(ran(&g), 2);
}

/// With no mode row the pack's act asks: the firing is held, its try parked on the held row. The
/// Owner's go resumes the act at the next tick, and that tick wakes and ends the try with the act
/// (gate-j2-14 mended), so Run's answer to the Schedule moves the job on: the occurrence of 1,300
/// is answered and the job fires again at 1,400 (and asks again: still no mode row).
#[test]
fn a_due_jobs_act_that_must_ask_is_held_resumed_by_the_go_and_its_try_ended_so_the_job_fires_again() {
    let mut g = start_c();
    tick_until_quiet(&mut g, 1_100, 4);
    give_trial(&mut g, 1_150);
    install_trial(&mut g, 1_200);
    let report = g.tick(at(1_300), TickBudget::default());
    assert!(report.refused.is_empty(), "{:?}", report.refused);
    let held_receipt = report.receipts.iter().find(|r| r.verb == TRIAL_SWEEP && r.end == ReceiptEnd::Held).expect("the firing's act is held");
    let held_id = crate::judge::held_of(held_receipt.call);
    let (row, _) = crate::call::read_held(&g.store.snapshot(), &held_id).expect("the held act");
    let key = DueKey::new(TRIAL_SWEEP, None);
    let work_id = core_run::work_of_occurrence(&key, FIRST_OCCURRENCE);
    let try_state = |g: &Gate| {
        let work = core_run::read_work(&g.store.snapshot(), work_id).expect("the work");
        let latest = work.latest().expect("a try").id;
        core_run::read_try(&g.store.snapshot(), latest).expect("the try").state()
    };
    assert_eq!(try_state(&g), core_run::TryState::Parked);
    assert!(trial_row(&g).started_at().is_some(), "the occurrence waits");
    let answer = AnswerArgs { ask: row.ask, reply: Reply::ApproveOnce, proof: ProofKind::ConfirmByHand, effect: row.effect };
    done(g.call(owner_req("ann approves the job", Name::new("checkin.answer"), frame(&answer)), at(1_310)));
    let report = g.tick(at(1_320), TickBudget::default());
    assert!(report.refused.is_empty(), "{:?}", report.refused);
    assert_eq!(ran(&g), 1, "the held act landed");
    assert_eq!(try_state(&g), core_run::TryState::Closed, "the try is ended in the tick that resumed its act");
    let work = core_run::read_work(&g.store.snapshot(), work_id).expect("the work");
    assert_eq!(work.outcome(), Some(&core_run::WorkOutcome::Done), "ended done: the act applied");
    assert!(trial_row(&g).started_at().is_none(), "the occurrence of 1,300 is answered");
    let reports = tick_until_quiet(&mut g, 1_400, 6);
    let fired_again = reports.iter().flat_map(|r| r.receipts.iter()).any(|r| r.verb == TRIAL_SWEEP && r.end == ReceiptEnd::Held);
    assert!(fired_again, "the job fires again at 1,400 and asks again");
}

// ---------------------------------------------------------------------------------------------
// 2. An erase, end to end on one machine
// ---------------------------------------------------------------------------------------------

fn search(g: &mut Gate, call: &str, words: &str, t: u64) -> Vec<SearchHit> {
    let q = SearchQuery { words: Some(words.into()), vector: None, tables: Vec::new(), limit: 0 };
    out(g.call(owner_req(call, Name::new("memory.search"), frame(&q)), at(t)))
}

fn erase_report(g: &mut Gate, call: &str, key: &RowKey, t: u64) -> Option<EraseReport> {
    out(g.call(owner_req(call, Name::new("memory.read_erase"), frame(key)), at(t)))
}

/// The erase through `memory.erase`: held for the Owner's own confirm (Check-in's
/// `AskTo::OwnProof`, its second pass item 1), confirmed by him through `checkin.answer`, resumed by
/// one tick of one step (its first commit through the door: J3 lets Memory's emptied body through
/// under the erase's mark, gate-g7r-15), then the ticks.
#[test]
fn an_erase_asked_through_memory_erase_is_complete_in_the_vault_after_the_ticks_and_a_search_finds_nothing() {
    let mut g = start_c();
    tick_until_quiet(&mut g, 1_100, 4);
    done(g.call(owner_req("put", Name::new("memory.put_record"), record_frame("the boiler was serviced in March", b"boiler")), at(1_200)));
    let key = record_key(b"boiler");
    assert_eq!(search(&mut g, "search before", "boiler", 1_210).len(), 1, "found before the erase");
    tick_until_quiet(&mut g, 1_220, 6);
    let start = g.seq();
    let erased = g.call(owner_req("erase", Name::new("memory.erase"), ActInput { place: Some(place()), args: encode(&key), ..ActInput::default() }.encode()), at(1_300));
    let (held_id, receipt) = held(erased);
    assert_eq!(receipt.end, ReceiptEnd::Held, "held for the Owner's own confirm, with its receipt");
    let (row, _) = crate::call::read_held(&g.store.snapshot(), &held_id).expect("the held act");
    let ann = g.folded.people.first_person().expect("the first person");
    let (ask, _) = core_checkin::read_ask(&g.store.snapshot(), row.ask).expect("its ask");
    assert_eq!(ask.to, core_checkin::AskTo::OwnProof(ann));
    assert!(g.store.markers(&core_memory::words::WORK_ERASE_PURGE).is_empty(), "nothing of the erase before the confirm");
    let held_at = g.seq();
    let answer = AnswerArgs { ask: row.ask, reply: Reply::ApproveOnce, proof: ProofKind::ConfirmByHand, effect: row.effect };
    done(g.call(owner_req("ann confirms her erase", Name::new("checkin.answer"), frame(&answer)), at(1_310)));
    let answered_at = g.seq();
    let report = g.tick(at(1_320), TickBudget { max_steps: 1 });
    assert!(report.refused.is_empty(), "{:?}", report.refused);
    let applied = report.receipts.iter().find(|r| r.verb == Name::new("memory.erase")).expect("the resumed erase's receipt");
    assert_eq!(applied.end, ReceiptEnd::Applied, "the erase's first commit");
    assert!(crate::call::read_held(&g.store.snapshot(), &held_id).is_none());
    let resumed_at = g.seq();
    println!(
        "J7-A COMMITS an Owner's erase held for his own confirm, call to first commit: held {} + answer {} + tick {} = {}",
        held_at - start,
        answered_at - held_at,
        resumed_at - answered_at,
        resumed_at - start
    );
    after_the_first_commit_of_the_erase(&mut g, &key);
}

/// The tick's half of an erase whose first commit landed: ticks until quiet, then the row, its
/// index entries and its lineage are gone, the erase is complete in the vault (one machine: every
/// machine that held the bytes has confirmed), its markers are all drained, and a search finds
/// nothing.
fn after_the_first_commit_of_the_erase(g: &mut Gate, key: &RowKey) {
    assert!(g.store.markers(&core_memory::words::WORK_ERASE_PURGE).is_empty(), "the erase's own commit purged the row: no purge is owed (card T11)");
    let before = g.seq();
    let reports = tick_until_quiet(g, 2_000, 8);
    let snap = g.store.snapshot();
    assert!(snap.get(key).is_none(), "the row is gone");
    assert!(core_memory::index::remove_entries(&snap, key).wants.is_empty(), "no index entry of it is left");
    assert!(core_memory::lineage_of(&snap, key).is_none(), "nor its lineage");
    for work in [core_memory::words::WORK_ERASE_PURGE, core_memory::words::WORK_ERASE_CARRY, core_memory::words::WORK_ERASE_SWEEP] {
        assert!(g.store.markers(&work).is_empty(), "{work} drained");
    }
    let progress = core_replica::carry_progress(&snap, key).expect("Replica's record of the carry");
    assert!(progress.complete, "every machine that held the bytes confirmed: {progress:?}");
    assert_eq!(progress.holders.len(), 1, "one machine");
    drop(snap);
    let report = erase_report(g, "how far", key, 2_100).expect("the erase's case");
    assert_eq!(report.stage, core_memory::PresenceState::ErasedCompleteInVault);
    assert!(report.complete_in_vault);
    assert!(search(g, "search after", "boiler", 2_110).is_empty(), "a search finds nothing");
    let receipts: Vec<String> = reports.iter().flat_map(|r| r.receipts.iter().map(|x| x.verb.to_string())).collect();
    println!("J2 COMMITS the erase after its first commit: {} commits in {} ticks: {receipts:?}", g.seq() - before, reports.len());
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

/// "Started" landed, then the process died before the act. Taken again: the try of the earlier
/// process is closed as lapsed at the first tick, the Schedule backs off, the same occurrence
/// runs as the work's next try, and the job counts on.
#[test]
fn a_crash_after_the_start_of_a_repeating_job_is_taken_again_and_the_job_counts_on() {
    let d = disk();
    let mut g = every_on_disk(&d, EVERY_TAKEN_AGAIN);
    tick_until(&mut g, at(1_200), EVERY_TAKEN_AGAIN, b"start");
    drop(g);
    let mut g = reopen(&d, true);
    ticks(&mut g, EVERY_TAKEN_AGAIN, 1_201, 1_600, 1);
    let runs = every_runs(&g);
    assert_eq!(runs[..2], [(1_100, 1), (1_200, 1)], "the occurrence of 1,200 ran once, as its work's second try: {runs:?}");
    assert!(runs.len() >= 4, "and the job counts on: {runs:?}");
    let work = core_run::read_work(&g.store.snapshot(), core_run::work_of_occurrence(&DueKey::new(TRIAL_EVERY, None), Moment(1_200))).expect("the work");
    assert_eq!((work.tries(), work.outcome()), (2, Some(&core_run::WorkOutcome::Done)));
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

/// A far side that cannot say whether it took the first send, nor answer a look-up of it; every
/// later send is taken. Counts the sends by the act's id.
#[derive(Default)]
struct Unsure {
    sends: std::sync::Mutex<Vec<Id>>,
}

impl crate::effect::OutsidePort for Unsure {
    fn send(&self, act: Id, _request: &[u8]) -> crate::effect::SendOutcome {
        let mut sends = self.sends.lock().expect("one test thread");
        sends.push(act);
        if sends.len() == 1 { crate::effect::SendOutcome::Unknown } else { crate::effect::SendOutcome::Sent { answer: core_pack_api::FarAnswer { status: 200, body: b"taken".to_vec(), ..Default::default() }.encode() } }
    }
    fn look_up(&self, _act: Id, _request: &[u8]) -> crate::effect::LookUp {
        crate::effect::LookUp::CannotTell
    }
}

#[test]
fn an_intents_unknown_send_asks_the_owner_and_the_go_routed_at_tick_sends_it_once_more_under_the_same_id() {
    let port = Arc::new(Unsure::default());
    let mut a = open_args(StoreAt::InMemory, Keystore::in_memory(), true);
    a.ports.outside.insert(TRIAL_OUT, port.clone());
    let mut g = opened(Gate::open(a));
    tick_until_quiet(&mut g, 1_100, 4);
    // The pack's own job runs quietly beside the send (its Grant, and no ask for its work).
    give_trial(&mut g, 1_150);
    trial_never_asks(&mut g, 1_160);
    install_trial(&mut g, 1_200);
    g.tick(at(1_300), TickBudget::default());

    // The act: its commit journals the intent (end "intent written"); nothing has left yet.
    let (_, receipt) = done(g.call(owner_req("send hello", TRIAL_SEND, frame(&())), at(1_400)));
    assert_eq!(receipt.end, ReceiptEnd::IntentWritten);
    assert_eq!(port.sends.lock().expect("one thread").len(), 0);
    let call = receipt.call;

    // One tick: effect::work sends once; the outcome is unknown, the look-up cannot tell, the verb
    // is not idempotent outside: the Owner is asked once.
    let report = g.tick(at(1_500), TickBudget::default());
    assert_eq!(port.sends.lock().expect("one thread").as_slice(), &[call.0], "sent once, under the act's id");
    assert!(report.refused.is_empty() || report.refused.iter().all(|r| r.word == crate::effect::words::SEND_OUTCOME_UNKNOWN), "{:?}", report.refused);
    let row = crate::effect::rows::intents_of_act(&g.store.snapshot(), &call).expect("the act's intents").remove(0);
    let asked = row.ask.expect("the Owner is asked about the unknown send");
    let (ask, _) = core_checkin::read_ask(&g.store.snapshot(), asked.ask).expect("the ask");
    g.tick(at(1_600), TickBudget::default());
    assert_eq!(port.sends.lock().expect("one thread").len(), 1, "never sent again blindly");

    // The Owner says "send again"; the next tick routes the settled marker to effect first.
    let answer = AnswerArgs { ask: asked.ask, reply: Reply::ApproveOnce, proof: ProofKind::ConfirmByHand, effect: ask.act.effect };
    done(g.call(owner_req("send again", Name::new("checkin.answer"), frame(&answer)), at(1_700)));
    assert_eq!(settled_markers(&g), 1);
    let report = g.tick(at(1_800), TickBudget::default());
    assert!(report.refused.is_empty(), "{:?}", report.refused);
    assert_eq!(settled_markers(&g), 0, "route_settled took it, not resume_held");
    assert!(report.receipts.iter().any(|r| r.end == ReceiptEnd::IntentWritten && r.call == call), "settle_unknown's receipt");
    // The same tick's effect::work, or the next, sends it once more under the same id, and records it.
    g.tick(at(1_900), TickBudget::default());
    assert_eq!(port.sends.lock().expect("one thread").as_slice(), &[call.0, call.0], "once more, under the same id");
    let outcomes = crate::effect::outcomes_of(&g.store.snapshot(), &call).expect("the outcomes");
    assert_eq!(outcomes, vec![(0, Some(crate::effect::IntentOutcome::Sent { answer: core_pack_api::FarAnswer { status: 200, body: Vec::new(), ..Default::default() }.encode() }))]); // card T12: no entry hears this outcome, so the answer's body left the intent with the outcome
    let report = g.tick(at(2_000), TickBudget::default());
    assert_eq!(port.sends.lock().expect("one thread").len(), 2, "and never again");
    assert_eq!(report.drained, 0);
}

// ---------------------------------------------------------------------------------------------
// People's deadline: an invitation's end
// ---------------------------------------------------------------------------------------------

#[test]
fn an_invitations_end_is_armed_by_its_invite_and_runs_it_out_at_its_end() {
    let mut g = start_c();
    tick_until_quiet(&mut g, 1_100, 4);
    let invite = InviteArgs { kind: PersonKind::Human, label: "Cleo".into(), lasts: 500, by_link: false, asks_account: false };
    let invited: Invited = out(g.call(owner_req("invite cleo", Name::new("people.invite"), frame(&invite)), at(1_200)));
    let state = |g: &Gate| core_people::invitation::read_invitation(&g.store.snapshot(), &invited.invitation).expect("the invitation").0.state;
    let key = DueKey::new(super::people_jobs::JOB_INVITATION_END, Some(invited.invitation.0));
    let row = g.store.snapshot().get(&key.row_key()).and_then(|r| DueRow::from_row(&r)).expect("the invite's own commit armed its end");
    assert_eq!(row.due_at(), Moment(1_700), "at the invitation's end");
    let report = g.tick(at(1_300), TickBudget::default());
    assert!(report.refused.is_empty(), "{:?}", report.refused);
    assert_eq!(report.next_wake, Some(Moment(1_700)), "the host's next wake covers it");
    g.tick(at(1_600), TickBudget::default());
    assert_eq!(state(&g), core_people::invitation::InvitationState::Waiting);
    let report = g.tick(at(1_700), TickBudget::default());
    assert!(report.refused.is_empty(), "{:?}", report.refused);
    assert_eq!(state(&g), core_people::invitation::InvitationState::RanOut);
    assert!(g.store.snapshot().get(&key.row_key()).is_none(), "the one-time row is gone");
    let report = tick_until_quiet(&mut g, 1_800, 3);
    assert!(report.last().is_some_and(|r| r.receipts.iter().all(|x| x.verb == VERB_TICK)), "nothing armed again");
}

// ---------------------------------------------------------------------------------------------
// What a host must do so that a held act ever resumes
// ---------------------------------------------------------------------------------------------

/// The tick before Bob's act says when to wake next; the Owner's answer then owes a marker that
/// no `next_wake` covers. `Gate::owes_work` tells the host to tick now; a host that slept until
/// the `next_wake` it had would resume the act only at the rung's wait, a day later.
#[test]
fn after_the_owners_answer_the_host_is_told_to_tick_now_and_not_only_at_next_wake() {
    let TwoPeople { mut g, ann_key, bob_key, .. } = two_people(StoreAt::InMemory, Keystore::in_memory());
    tick_until_quiet(&mut g, 1_600, 4);
    let t = at(2_000);
    let (held_id, _) = held(g.call(key_req(&g, &bob_key, "bob writes", Name::new("memory.put_record"), record_frame("words", b"bob 4"), t), t));
    let report = g.tick(at(2_010), TickBudget::default());
    let day = 86_400_000;
    assert_eq!(report.next_wake, Some(Moment(2_000 + day)), "the rung's wait is the next thing due");
    assert!(!g.owes_work(), "nothing to do before the answer");
    let (row, _) = crate::call::read_held(&g.store.snapshot(), &held_id).expect("held");
    let answer = AnswerArgs { ask: row.ask, reply: Reply::ApproveOnce, proof: ProofKind::ConfirmByHand, effect: row.effect };
    let t = at(2_100);
    done(g.call(key_req(&g, &ann_key, "ann approves", Name::new("checkin.answer"), frame(&answer), t), t));
    assert!(g.owes_work(), "the answer owes the settled marker: tick now");
    g.tick(at(2_101), TickBudget::default());
    assert!(crate::call::read_held(&g.store.snapshot(), &held_id).is_none(), "resumed at once");
    assert!(!g.owes_work());
}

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

/// Gate G1 case 3: a held act goes on across a reopen. The firing's act asks and is held, its try
/// parked; the process ends. The next process takes the Owner's go, and its first tick resumes the
/// act, wakes the try for its own worker and ends it: the same act lands once, as the same try.
#[test]
fn a_held_firing_parked_before_a_reopen_goes_on_after_it_and_the_same_act_ends_once() {
    let d = disk();
    let mut g = start_c_on_disk(&d);
    give_trial(&mut g, 1_150);
    install_trial(&mut g, 1_200);
    let report = g.tick(at(1_300), TickBudget::default());
    assert!(report.refused.is_empty(), "{:?}", report.refused);
    let held_receipt = report.receipts.iter().find(|r| r.verb == TRIAL_SWEEP && r.end == ReceiptEnd::Held).expect("the firing's act is held");
    let (row, _) = crate::call::read_held(&g.store.snapshot(), &crate::judge::held_of(held_receipt.call)).expect("the held act");
    let work = core_run::work_of_occurrence(&DueKey::new(TRIAL_SWEEP, None), FIRST_OCCURRENCE);
    let parked = latest_try(&g, work);
    assert_eq!(parked.state(), core_run::TryState::Parked);
    drop(g);

    let mut g = reopen(&d, true);
    let answer = AnswerArgs { ask: row.ask, reply: Reply::ApproveOnce, proof: ProofKind::ConfirmByHand, effect: row.effect };
    done(g.call(owner_req("the owner approves after the reopen", Name::new("checkin.answer"), frame(&answer)), at(1_310)));
    let report = g.tick(at(1_320), TickBudget::default());
    assert!(report.refused.is_empty(), "{:?}", report.refused);
    assert_eq!(ran(&g), 1, "the held act landed");
    let ended = latest_try(&g, work);
    assert_eq!(
        (ended.id(), ended.closed_as()),
        (parked.id(), Some(&core_run::ClosedAs::Ended(core_run::EndHow::Done))),
        "the try that was parked is the try that ended, as its act ended"
    );
    let row = core_run::read_work(&g.store.snapshot(), work).expect("the work");
    assert_eq!((row.tries(), row.outcome()), (1, Some(&core_run::WorkOutcome::Done)), "one try: nothing was lapsed and started again");
    let report = g.tick(at(1_330), TickBudget::default());
    assert!(report.refused.is_empty(), "{:?}", report.refused);
    assert_eq!(ran(&g), 1, "the act of the occurrence of 1,300 ended once");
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

/// A job of the core armed by hand under a person's Grant, for the take-back.
const TRIAL_UNDER_GRANT: Name = Name::new("gate.trial_under_grant");

fn under_grant_decl() -> JobDecl {
    JobDecl::new(TRIAL_UNDER_GRANT, When::Deadline)
}

fn no_move(_g: &mut Gate, _item: &DueItem, _t: Times) -> Result<CoreMove, Refusal> {
    Ok(CoreMove::default())
}

const UNDER_GRANT: &[CoreJob] =
    &[CoreJob { job: TRIAL_UNDER_GRANT, what: "a core job armed under a person's Grant", declare: Some(under_grant_decl), taken_again: false, run: no_move }];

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

/// The ruling "a Grant taken back ends a reserved job and a running job". Two firings armed under
/// the second person's Grant: one running (claimed and started by the tick, which then died), one reserved
/// (claimed, not started). While the Grant stands a tick changes neither. The Owner takes the Grant
/// back: the next tick closes both as revoked.
#[test]
fn a_grant_taken_back_ends_the_reserved_and_the_running_try_under_it_at_the_next_tick() {
    let d = disk();
    let ks = Keystore::open(&d.keys).expect("the keystore opens");
    let TwoPeople { mut g, bob, ann_key, .. } = two_people(StoreAt::Folder(d.store.clone()), ks);
    tick_until_quiet(&mut g, 1_600, 4);
    let grant = core_grant::grants_of_holder(&g.folded.grant, &Holder::person(bob.0))[0];
    let arm = |g: &mut Gate, subject: &[u8], t: u64| arm_under(g, &under_grant_decl(), bob, grant, subject, t);
    let try_of = |g: &Gate, key: &DueKey, due: u64| latest_try(g, core_run::work_of_occurrence(key, Moment(due)));

    // Running: the tick claims and starts it, and dies before the move.
    let running = arm(&mut g, b"running", 2_000);
    let report = tick_until(&mut g, at(2_010), UNDER_GRANT, b"claim");
    assert!(report.refused.is_empty(), "{:?}", report.refused);
    // Reserved: Run's claim of the second firing, landed without its start.
    let reserved = arm(&mut g, b"reserved", 2_020);
    let view = g.store.snapshot();
    let item = core_schedule::due(&view, Moment(2_030), &super::due::this_copy(&g)).into_iter().find(|i| i.key == reserved).expect("due");
    let start = core_run::DueStart { act: Id::of(PURPOSE_TICK, &[b"reserved act"]), holder: super::due::worker(&g), lease_ms: 1_000_000, hold: None, home: super::due::run_home(&g, &view) };
    let here = super::due::run_here(&g, Moment(2_030));
    let claim = core_run::claim_due(&view, &here, &item, &under_grant_decl(), &g.folded.machine, start).expect("claimed");
    drop(view);
    core_write(&mut g, claim.batch, place(), 2_030);
    let states = |g: &Gate| (try_of(g, &running, 2_000).state(), try_of(g, &reserved, 2_020).state());
    assert_eq!(states(&g), (core_run::TryState::Running, core_run::TryState::Claimed));
    assert_eq!(try_of(&g, &running, 2_000).record().grant, Some(grant.0), "the try's record names the armer's Grant");

    // The Grant stands: the tick's recheck changes nothing.
    let report = tick_with(&mut g, at(2_040), TickBudget::default(), UNDER_GRANT);
    assert!(report.refused.is_empty(), "{:?}", report.refused);
    assert_eq!(states(&g), (core_run::TryState::Running, core_run::TryState::Claimed));

    let t = at(2_050);
    done(g.call(key_req(&g, &ann_key, "the owner takes the grant back", Name::new("grant.take_back"), frame(&core_grant::fold::TakeBack { grant }), t), t));
    tick_with(&mut g, at(2_060), TickBudget::default(), UNDER_GRANT);
    for (name, tr) in [("running", try_of(&g, &running, 2_000)), ("reserved", try_of(&g, &reserved, 2_020))] {
        assert_eq!((tr.state(), tr.closed_as()), (core_run::TryState::Closed, Some(&core_run::ClosedAs::Revoked)), "the {name} try ends with its Grant");
    }
    // The tick that revokes answers the Schedule for both rows itself: a revoked reserved try owes
    // no stop, so nothing else would bring the host back before its due row's answer.
    assert!(core_schedule::started(&g.store.snapshot()).is_empty(), "no due row is left started by the tick that revoked its try");
    // What follows by itself: the stop asked of the running try is taken, the armer is owed one
    // notice for each firing, and then nothing is left to do.
    let report = tick_with(&mut g, at(2_070), TickBudget::default(), UNDER_GRANT);
    assert!(g.store.markers(&core_run::WORK_ASK_STOP).is_empty(), "the stop asked of the running try is taken");
    let said: Vec<&Name> = report.refused.iter().map(|r| &r.word).collect();
    assert_eq!(said, [&words::FIRING_REFUSED, &words::FIRING_REFUSED], "one notice for each firing that ended with the Grant");
    let report = tick_with(&mut g, at(2_080), TickBudget::default(), UNDER_GRANT);
    assert!(report.refused.is_empty() && report.receipts.is_empty(), "nothing is left: {:?}", report.refused);
}

/// The same ruling across a reopen: the Grant is taken back while a try of the process that then
/// ends is running. The next `open` rechecks the Grants BEFORE its recovery of an earlier
/// process's tries, so the try ends as revoked, and the first tick refuses its due row; recovery
/// first marked it unconfirmed (its kind is not taken again), which the recheck never looks at.
#[test]
fn a_grant_taken_back_before_a_reopen_ends_the_earlier_processs_try_as_revoked_and_not_unconfirmed() {
    let d = disk();
    let ks = Keystore::open(&d.keys).expect("the keystore opens");
    let TwoPeople { mut g, bob, ann_key, .. } = two_people(StoreAt::Folder(d.store.clone()), ks);
    g.keystore.save().expect("the keys are saved");
    tick_until_quiet(&mut g, 1_600, 4);
    let grant = core_grant::grants_of_holder(&g.folded.grant, &Holder::person(bob.0))[0];
    let running = arm_under(&mut g, &under_grant_decl(), bob, grant, b"running", 2_000);
    let report = tick_until(&mut g, at(2_010), UNDER_GRANT, b"claim");
    assert!(report.refused.is_empty(), "{:?}", report.refused);
    let work = core_run::work_of_occurrence(&running, Moment(2_000));
    assert_eq!(latest_try(&g, work).state(), core_run::TryState::Running);
    let t = at(2_050);
    done(g.call(key_req(&g, &ann_key, "the owner takes the grant back", Name::new("grant.take_back"), frame(&core_grant::fold::TakeBack { grant }), t), t));
    drop(g);

    let mut g = reopen(&d, false);
    let tr = latest_try(&g, work);
    assert_eq!((tr.state(), tr.closed_as()), (core_run::TryState::Closed, Some(&core_run::ClosedAs::Revoked)), "revoked, not left unconfirmed by the recovery");
    tick_with(&mut g, at(2_060), TickBudget::default(), UNDER_GRANT);
    assert!(core_schedule::started(&g.store.snapshot()).is_empty(), "and its due row is answered by the first tick");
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

/// The revoke itself: the tick that closes a parked firing's try as revoked drops the held act the
/// try waited on and withdraws its ask, so a go that comes later finds nothing to allow.
/// Old-fix property GA17: a held act is parked with its own wait, and the wait is closed when the act is dropped.
#[test]
fn a_revoke_of_a_parked_firing_drops_its_held_act_and_a_later_go_is_refused() {
    let d = disk();
    let (mut g, grant, key, work, held_id, go) = held_firing_under_a_grant(&d);
    done(g.call(owner_req("the owner takes the grant back", Name::new("grant.take_back"), frame(&core_grant::fold::TakeBack { grant })), at(1_240)));
    g.tick(at(1_250), TickBudget::default());
    let tr = latest_try(&g, work);
    assert_eq!((tr.state(), tr.closed_as()), (core_run::TryState::Closed, Some(&core_run::ClosedAs::Revoked)));
    assert!(crate::call::read_held(&g.store.snapshot(), &held_id).is_none(), "the held act went with its try");
    assert_eq!(ask_now(&g, go.ask).0, core_checkin::AskState::Withdrawn, "nobody is asked about an act that cannot run");
    assert!(core_schedule::started(&g.store.snapshot()).iter().all(|(k, _)| *k != key), "its due row is answered in the tick that revoked it");
    let late = g.call(owner_req("the owner approves too late", Name::new("checkin.answer"), frame(&go)), at(1_260));
    assert!(matches!(late, CallAnswer::Refused { .. }), "{late:?}");
    for t in [1_270, 1_280] {
        g.tick(at(t), TickBudget::default());
    }
    assert_eq!(ran(&g), 0, "the act never landed");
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

/// Read coverage through the Gate. The trial pack's sweep reads its source through the view and
/// says with its answer that its try was asked to read all of it. The step's commit records what
/// the view served the try; the commit that closes the try writes one `run.read_coverage` row for
/// the source (asked: as the pack told; read: as the core's view witnessed), and its receipt names
/// the row; then the served rows are dropped.
#[test]
fn a_firing_that_reads_its_source_leaves_one_row_of_read_coverage_at_its_close_and_no_served_rows() {
    let d = disk();
    let mut g = start_c_on_disk(&d);
    give_trial(&mut g, 1_150);
    trial_never_asks(&mut g, 1_160);
    core_write(&mut g, Batch::new().put(Draft::of(trial_source(), TRIAL_RAN, place(), &7u64)), place(), 1_170);
    let version = g.store.snapshot().get(&trial_source()).expect("the source").version();
    install_trial(&mut g, 1_200);
    let report = g.tick(at(1_300), TickBudget::default());
    assert!(report.refused.is_empty(), "{:?}", report.refused);
    let tr = latest_try(&g, core_run::work_of_occurrence(&DueKey::new(TRIAL_SWEEP, None), FIRST_OCCURRENCE));
    assert_eq!(tr.closed_as(), Some(&core_run::ClosedAs::Ended(core_run::EndHow::Done)));
    let view = g.store.snapshot();
    let row = core_run::ReadCoverage { source: trial_source(), version, unit: core_run::ReadUnit::BytesOfOneRow, asked: None, read: None };
    assert_eq!(core_run::read_coverage_of(&view, &trial_source()), [(tr.id(), row)], "asked whole, as the pack told; read whole, as the view witnessed");
    let key = core_run::read_coverage_key(&trial_source(), version, tr.id());
    let closing = report.receipts.iter().find(|r| r.changed.contains(&key)).expect("a receipt names the row of read coverage");
    assert!(closing.changed.contains(&core_run::try_key(tr.id())), "it is the receipt of the commit that closed the try");
    assert!(core_run::served(&view, tr.id()).is_empty(), "what the try was served is dropped after its close");
    // The next occurrence is another try, with a row of its own.
    drop(view);
    let report = g.tick(at(1_400), TickBudget::default());
    assert!(report.refused.is_empty(), "{:?}", report.refused);
    assert_eq!(core_run::read_coverage_of(&g.store.snapshot(), &trial_source()).len(), 2);
}

/// Card T5: a firing is judged where its job is declared, not at the place the Store keeps its due
/// row at. The trial pack's job is declared at the vault; its due row is armed at a world of its
/// own. The firing's act is judged at the vault's level, where the pack's Grant reaches, and is
/// applied there; the due row stays where it was kept.
#[test]
fn a_firing_is_judged_at_its_jobs_location_and_not_at_the_place_its_due_row_is_kept() {
    let d = disk();
    let mut g = start_c_on_disk(&d);
    give_trial(&mut g, 1_150);
    trial_never_asks(&mut g, 1_160);
    let world = Place::whole_world(Id::of(PURPOSE_TICK, &[b"a world of the test"]));
    let arming = core_schedule::Arming { now: Moment(1_190), place: world, this_copy: g.copy.storage, armed_by: None };
    let job = trial_pack().jobs.remove(0);
    let batch = core_schedule::arm(&g.store.snapshot(), &job, None, None, &core_schedule::InForce::new(), &arming).expect("armed");
    core_write(&mut g, batch, world, 1_190);
    install_trial(&mut g, 1_200);
    let report = g.tick(at(1_300), TickBudget::default());
    assert!(report.refused.is_empty(), "{:?}", report.refused);
    let key = DueKey::new(TRIAL_SWEEP, None);
    assert_eq!(g.store.snapshot().get(&key.row_key()).map(|r| r.place), Some(world), "the due row is kept at the world it was armed at");
    let act = report.receipts.iter().find(|r| r.verb == TRIAL_SWEEP && r.actor == pack_holder(&TRIAL)).expect("the firing's act");
    assert_eq!((act.end, act.place), (ReceiptEnd::Applied, vault_place()), "judged and applied at the vault's level, under the pack's Grant there");
    assert_eq!(ran(&g), 1);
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

const FRAMED: Name = Name::new("framed");
const FRAMED_SWEEP: Name = Name::new("framed.sweep");
const FRAMED_RAN: Name = Name::new("framed.ran");

/// A pack whose one job is run as a verb that reads its place from the frame of its input.
fn framed_pack() -> Declaration {
    let mut d = Declaration::new(FRAMED, Version::new(1, 0, 0));
    d.body = BodyForm::Compiled;
    d.kinds = vec![KindDecl::new(FRAMED_RAN, FRAMED_RAN, Shape::Table)];
    d.effects = vec![core_pack_api::EffectDecl { name: Name::new("framed.count"), guarded: false }];
    let mut verb = VerbDecl::write(
        FRAMED_SWEEP,
        Name::new("framed.nothing"),
        Name::new("framed.done"),
        core_checkin::classes::REVERSIBLE_WORK,
        Undo::OneWay,
        &[Name::new("framed.count")],
    );
    verb.place = core_pack_api::PlaceFrom::Input;
    d.verbs = vec![verb];
    d.jobs = vec![JobDecl::new(FRAMED_SWEEP, When::Every { period_ms: 100 })];
    d
}

struct FramedBody;

impl CompiledBody for FramedBody {
    fn pin(&self) -> core_pack_api::Pin {
        framed_pack().pin()
    }
    fn call(&self, _name: &Name, cx: &ActContext, _view: &dyn View, _input: &[u8], _core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let key = RowKey::new(FRAMED_RAN, cx.act.to_stored().to_vec());
        Ok(Answer { batch: Batch::new().put(Draft::of(key, FRAMED_RAN, cx.place, &cx.at.0)), ..Answer::default() })
    }
    fn hook(&self, _: &Name, _: &ActContext, _: &dyn View, _: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

/// The door: a job's firing is run as the verb of the job's name, and a verb may read its place
/// from the frame of its input. The firing's frame then carries the place the firing is judged at
/// (here the vault's own level), and the act is applied there. With no place in the frame the
/// firing was refused before it was judged, at every occurrence.
#[test]
fn a_job_run_as_a_verb_that_reads_its_place_from_the_inputs_frame_fires_at_the_place_it_is_judged_at() {
    let d = disk();
    let ks = Keystore::open(&d.keys).expect("the keystore opens");
    let mut a = open_args(StoreAt::Folder(d.store.clone()), ks, false);
    a.compiled = vec![framed_pack()];
    a.bodies = vec![Arc::new(FramedBody)];
    let mut g = opened(Gate::open(a));
    tick_until_quiet(&mut g, 1_100, 4);
    give_pack(&mut g, &FRAMED, FRAMED_SWEEP, 1_150);
    pack_never_asks(&mut g, &FRAMED, 1_160);
    install_pack(&mut g, framed_pack(), 1_200);
    let report = g.tick(at(1_300), TickBudget::default());
    assert!(report.refused.is_empty(), "{:?}", report.refused);
    let act = report.receipts.iter().find(|r| r.verb == FRAMED_SWEEP && r.actor == pack_holder(&FRAMED)).expect("the firing's act");
    assert_eq!((act.end, act.place), (ReceiptEnd::Applied, vault_place()), "judged and applied at the place its frame names");
    let rows = g.store.snapshot().scan(&FRAMED_RAN, b"");
    assert_eq!(rows.iter().map(|(_, row)| row.place).collect::<Vec<_>>(), [vault_place()], "the body ran once, at that place");
}
