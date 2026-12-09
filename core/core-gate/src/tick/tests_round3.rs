//! The third round's tests of the tick and of its own commits: each proves a promise of a card.

use super::*;
use crate::open::{OpenArgs, Start, StoreAt};
use crate::types::Ports;

fn at(ms: u64) -> Times {
    Times { recording: Moment(ms), authority: Moment(ms) }
}

/// Start C in memory, with the build's own tables.
fn start_c() -> Gate {
    let args = OpenArgs {
        store: StoreAt::InMemory,
        keystore: core_secret::Keystore::in_memory(),
        compiled: Vec::new(),
        bodies: Vec::new(),
        ports: Ports::default(),
        start: Start::NoRootYet,
        first_person: "the first person".into(),
        times: at(0),
    };
    Gate::open(args).unwrap_or_else(|r| panic!("start C opens: {r}"))
}

/// One commit of the core's own work about `subject`, recorded at `ms`.
fn core_commit(g: &mut Gate, subject: &[u8], ms: u64) -> Receipt {
    let c = CoreCommit::new(g, VERB_TICK, subject);
    land(g, c, at(ms)).expect("the core's commit lands").receipt
}

/// Card T21: the call a commit of the tick's own work is named by counts no commits of the Store.
/// Two vaults that differ only by writes a reader may not see name the same work, about the same
/// subject at the same moment, by the same call. Another subject or another moment is another
/// call; the same work twice at one moment is one call with two receipts.
#[test]
fn t21_the_call_of_a_core_commit_does_not_count_the_stores_commits() {
    let mut plain = start_c();
    let mut busy = start_c();
    for hidden in 0..3u8 {
        core_commit(&mut busy, &[b'h', hidden], 5);
    }
    assert_ne!(plain.seq(), busy.seq(), "the busy vault holds commits the plain one does not");

    let in_plain = core_commit(&mut plain, b"one subject", 9);
    let in_busy = core_commit(&mut busy, b"one subject", 9);
    assert_eq!(in_plain.call, in_busy.call, "a hidden commit changes no call of the core's own work");
    assert_eq!(in_plain.call, core_call(&VERB_TICK, b"one subject", Moment(9)));

    assert_ne!(in_plain.call, core_commit(&mut plain, b"another subject", 9).call);
    let later = core_commit(&mut plain, b"one subject", 10);
    assert_ne!(in_plain.call, later.call, "the moment tells two commits about one subject apart");
    let again = core_commit(&mut plain, b"one subject", 10);
    assert_eq!(later.call, again.call);
    assert_ne!(later.id, again.id, "each commit keeps a receipt of its own");
}

/// Start A in memory: the owner's key roots the vault, and `open` makes the recovery root here.
fn start_a() -> Gate {
    let args = OpenArgs {
        store: StoreAt::InMemory,
        keystore: core_secret::Keystore::in_memory(),
        compiled: Vec::new(),
        bodies: Vec::new(),
        ports: Ports::default(),
        start: Start::OwnersKey,
        first_person: "the first person".into(),
        times: at(1_000),
    };
    Gate::open(args).unwrap_or_else(|r| panic!("start A opens: {r}"))
}

/// A device key of the first person's, enrolled at `ms` by the key this machine acts with.
fn enrolled_device(gate: &mut Gate, ms: u64) -> core_secret::PublicKey {
    use core_people::acts::{KeyClass, PURPOSE_KEY_POSSESSION, possession_message};
    let first = gate.folded.people.first_person().expect("a first person");
    let device = gate.keystore.generate();
    let key = gate.keystore.public(&device).expect("the device's key");
    let statement = possession_message(gate.folded.vault.vault(), first, key, KeyClass::Device);
    let possession = gate.keystore.sign(&device, PURPOSE_KEY_POSSESSION, &statement).expect("the device's key signs its possession");
    let draft = core_people::keys::enrol_key(&gate.folded.people, first, key, KeyClass::Device, Some(possession)).expect("the enrolment is drafted");
    let act = settle::core_act(gate, draft.kind, draft.payload, Moment(ms)).expect("the owner's key signs the enrolment");
    let mut c = CoreCommit::new(gate, VERB_TICK, b"a device's key");
    c.acts.push(act);
    land(gate, c, at(ms)).expect("the enrolment lands");
    key
}

/// A way back in for the first person, opened at `ms` by the recovery root's key, naming
/// `settler` and the keys to `remove`, with its landing armed for the end of the wait in the same commit. Gives the hold,
/// the new key and the end of the wait.
fn hold_naming(gate: &mut Gate, settler: Id, ms: u64, remove: Vec<core_secret::PublicKey>) -> Result<(core_vault::ActId, core_secret::PublicKey, Moment), Refusal> {
    use core_people::acts::{KeyClass, PURPOSE_KEY_POSSESSION, RECOVERY_WAIT, RECOVERY_WAIT_DEFAULT_MS, possession_message};
    let first = gate.folded.people.first_person().expect("a first person");
    let root = gate.folded.people.recovery_root_of(&first).expect("start A has a recovery root");
    let new = gate.keystore.generate();
    let new_key = gate.keystore.public(&new).expect("the new key");
    let statement = possession_message(gate.folded.vault.vault(), first, new_key, KeyClass::Device);
    let possession = gate.keystore.sign(&new, PURPOSE_KEY_POSSESSION, &statement).expect("the new key signs its possession");
    let wait = number_in_force(gate, &RECOVERY_WAIT, RECOVERY_WAIT_DEFAULT_MS as i64).expect("the wait in force");
    let ask = core_people::keys::WayBackAsk { person: first, new_key, class: KeyClass::Device, possession, remove };
    let start = core_people::keys::open_hold(&gate.folded.people, ask, Moment(ms), wait, settler).expect("the hold opens");
    let act = settle::signed_by(gate, core_secret::KeyHandle(root.id()), start.act.kind, start.act.payload, Moment(ms)).expect("the recovery root signs the hold");
    let hold = act.id();
    let mut report = TickReport::default();
    let pass = Pass { times: at(ms), budget: usize::MAX, used: 0, core_jobs: CORE_JOBS, report: &mut report, stop_after: None, stopped: false, door: None };
    let armed = due::arm_once(gate, &pass, &people_jobs::JOB_WAY_BACK_LANDING, hold.0, start.due).expect("the landing arms").expect("no landing was armed before");
    let mut c = CoreCommit::new(gate, people_jobs::JOB_WAY_BACK_LANDING, b"the hold").batch(armed);
    c.acts.push(act);
    land(gate, c, at(ms))?;
    Ok((hold, new_key, start.due))
}

/// Card T24: the one end of a way back in is the settling machine's, and the settling machine is
/// the machine at the vault's root. That machine lands the hold at the tick after the wait, signed
/// by the key of its own profile (the fold counts a landing from no other key: the key this machine
/// acts with is the root's). A hold that names any other machine counts for nothing in the fold, so
/// nothing of its commit lands. A copy that is not the named settler writes nothing at that tick,
/// and the hold goes on waiting.
#[test]
fn t24_only_the_machine_a_hold_names_lands_it_and_with_its_own_key() {
    let mut settler = start_a();
    let me = settler.machine;
    let first = settler.folded.people.first_person();
    let own_key = settler.folded.machine.record(&core_machine::MachineId(me)).expect("this machine's profile").key;
    assert_ne!(settler.signing_key.and_then(|k| settler.keystore.public(&k)), Some(own_key), "the acting key is the root's, not the machine's");
    let lost = enrolled_device(&mut settler, 1_500);
    assert_eq!(settler.folded.people.person_of_key(&lost), first);
    let (hold, new_key, due) = hold_naming(&mut settler, me, 2_000, vec![lost]).expect("the hold and its landing's due row land");
    let report = settler.tick(at(due.0 + 1), TickBudget::default());
    assert!(report.refused.is_empty(), "{:?}", report.refused);
    // The landing is one commit of three acts of this machine's own key: the end of the hold, then
    // the enrolment and the removal, each naming that end among its parents.
    let landed = settler.folded.people.hold(&hold).expect("the hold");
    assert_eq!(landed.state, core_people::acts::WayBackState::Landed);
    let end = landed.ended_by.expect("a landed hold keeps its one end");
    let view = settler.store.snapshot();
    let heads = core_vault::log::heads(&view);
    let last = core_vault::log::act(&view, &heads[0]).expect("the last act of the landing");
    let mut after_the_end = vec![last.clone()];
    after_the_end.extend(last.body.parents.iter().filter(|p| **p != end).filter_map(|p| core_vault::log::act(&view, p)));
    assert_eq!((heads.len(), after_the_end.len()), (1, 2), "the removal, after the enrolment, after the end");
    assert!(after_the_end.iter().all(|a| a.body.signer == own_key && a.body.parents.contains(&end)), "each act of the landing is bound to its end");
    drop(view);
    assert_eq!(settler.folded.people.person_of_key(&new_key), first, "the new key speaks for the person");
    assert_eq!(settler.folded.people.person_of_key(&lost), None, "the lost key speaks for nobody");

    // A hold that names a machine that is not at the vault's root: People's rule refuses it.
    let mut other = start_a();
    let root_machine = other.machine;
    let elsewhere = Id::of(PURPOSE_TICK, &[b"a machine that is not this one"]);
    let before = other.seq();
    let refused = hold_naming(&mut other, elsewhere, 2_000, Vec::new()).expect_err("a hold names the machine at the vault's root or counts for nothing");
    assert_eq!(refused.word, core_people::words::HOLD_NAMES_NO_SETTLER);
    assert_eq!(other.seq(), before, "nothing of the refused commit landed");

    // The same vault as another copy sees it: the hold names the root machine, and this Gate is not it.
    let (hold, new_key, due) = hold_naming(&mut other, root_machine, 3_000, Vec::new()).expect("the hold lands");
    let before = other.seq();
    let item = core_schedule::due(&other.store.snapshot(), Moment(u64::MAX), &core_schedule::ThisCopy { id: other.copy.storage, joined: other.copy.joined })
        .into_iter()
        .find(|d| d.key.subject == Some(hold.0))
        .expect("the landing's due row");
    other.machine = elsewhere;
    let moved = people_jobs::way_back_landing(&mut other, &item, at(due.0 + 1)).expect("a copy that is not the settler is not refused");
    assert!(moved.acts.is_empty() && moved.batch.is_empty() && moved.clear.is_empty(), "another copy settles nothing");
    assert_eq!(other.seq(), before);
    assert_eq!(other.folded.people.hold(&hold).map(|h| h.state), Some(core_people::acts::WayBackState::Waiting));
    assert_eq!(other.folded.people.person_of_key(&new_key), None);
}

/// VA4: the tick asks Vault's end row before any step. While an end waits the vault still serves
/// and the tick runs; once the vault is deleted the tick runs no step and says why.
#[test]
fn va4_a_deleted_vault_runs_no_step_of_the_tick_and_a_waiting_one_still_does() {
    use core_vault::end::{EndAct, ask, land as end_lands};
    let mut g = start_c();
    let asked = ask(&g.store.snapshot(), EndAct::Delete, Moment(50)).expect("the end is asked");
    let c = CoreCommit::new(&g, VERB_TICK, b"the end asked").batch(asked);
    land(&mut g, c, at(10)).expect("the ask lands");
    let waiting = g.tick(at(20), TickBudget::default());
    assert!(waiting.refused.iter().all(|r| r.word != core_vault::words::DELETED), "{:?}", waiting.refused);
    assert!(!waiting.receipts.is_empty(), "a vault whose end waits still does its owed work");

    let deleted = end_lands(&g.store.snapshot(), Moment(60)).expect("the wait is over");
    let c = CoreCommit::new(&g, VERB_TICK, b"the end landed").batch(deleted.owe(core_run::WORK_ASK_STOP, b"a try that is not here".to_vec()));
    land(&mut g, c, at(60)).expect("the end lands");
    let seq = g.seq();
    let report = g.tick(at(70), TickBudget::default());
    assert_eq!(report.refused.iter().map(|r| r.word.clone()).collect::<Vec<_>>(), vec![core_vault::words::DELETED]);
    assert!(report.receipts.is_empty() && report.drained == 0);
    assert_eq!(g.seq(), seq, "nothing was committed");
    // The marker that landed with the end would be drained at once in a vault that serves: the host is not told to tick again.
    assert!(!g.store.markers(&core_run::WORK_ASK_STOP).is_empty() && !g.owes_work(), "a deleted vault owes no work at once");
}

/// Card T12, a telling that the entry refuses: the tick tells an owed outcome behind a try of Run's
/// owed work (claimed and started by this process's worker, the fence checked before the entry
/// runs). The entry's refusal ends that try failed, with a receipt; the outcome stands and stays
/// owed; and the Gate invents no retry: later ticks make no further try and say nothing more.
/// The entry here is a verb of the core, which is no entry the core alone calls, so the telling is
/// refused before any body runs.
#[test]
fn t12_a_telling_the_entry_refuses_ends_its_try_failed_and_the_gate_tries_it_no_more() {
    use crate::effect::rows::{ToldTo, intent_draft, read_intent};
    use crate::effect::{IntentKey, IntentOutcome, IntentState, OutsideRequest};
    let mut g = start_c();
    let _ = g.tick(at(10), TickBudget::default());
    let entry = Name::new("people.read");
    assert!(g.verbs.get(&entry).is_some(), "a verb of the core is in the table of verbs");
    // An act that sent one request, as its commit and the commit of its outcome leave it.
    let machine = Holder::machine(g.machine);
    let header = ActHeader {
        call: CallId::of(&[b"an act that sent"]),
        verb: Name::new("test.send"),
        actor: machine,
        for_whom: machine,
        place: crate::open::vault_place(),
        under: Vec::new(),
        origin: Origin::Host,
        proved: None,
    };
    let key = IntentKey { call: header.call, number: 0 };
    let request = OutsideRequest::new(Name::new("test.port"), b"a request".to_vec());
    let journalled = crate::effect::journal(&g.store.snapshot(), &header, &[request], None, at(20)).expect("the intent journals");
    let c = CoreCommit::new(&g, VERB_TICK, b"the act").batch(journalled);
    land(&mut g, c, at(20)).expect("the act's commit lands");
    let view = g.store.snapshot();
    let mut row = read_intent(&view, &key).expect("the intent reads").expect("the intent is stored");
    row.state = IntentState::Closed;
    row.outcome = Some(IntentOutcome::Sent { answer: b"taken".to_vec() });
    row.told = Some(ToldTo { pack: core_pack::CORE, entry });
    let request_key = key.bytes();
    let owed = core_run::OwedOutcome {
        request_key: &request_key,
        place: row.place,
        named: std::collections::BTreeSet::new(),
        started_under: core_run::StartedUnder { act: header.call.0, grant: None },
    };
    let (first_try, owed) = core_run::owe_outcome(&view, &due::run_here(&g, Moment(30)), owed, lease_ms(&g).expect("the lease")).expect("the outcome is owed");
    drop(view);
    let mut c = CoreCommit::new(&g, VERB_TICK, b"the outcome").batch(Batch::new().put(intent_draft(&row)).and(owed));
    c.clear = g.store.markers(&crate::kinds::WORK_INTENT_OPEN);
    land(&mut g, c, at(30)).expect("the outcome's commit lands");

    let report = g.tick(at(40), TickBudget::default());
    assert_eq!(report.refused.iter().filter(|r| r.word == crate::words::NO_SUCH_VERB).count(), 1, "{:?}", report.refused);
    let told = |r: &Receipt| r.verb.as_str() == "gate.outcome_told";
    assert_eq!(report.receipts.iter().filter(|r| told(r)).count(), 3, "the claim, the start and the failed end, each with its receipt");
    let tr = core_run::read_try(&g.store.snapshot(), first_try).expect("the try of the telling");
    assert_eq!(tr.state(), core_run::TryState::Closed);
    assert_eq!(core_run::outcomes_owed(&g.store.snapshot()).len(), 1, "the outcome stands and stays owed");

    let later = g.tick(at(50), TickBudget::default());
    assert!(later.refused.iter().all(|r| r.word != crate::words::NO_SUCH_VERB) && !later.receipts.iter().any(told), "{:?}", later.refused);
    let work = core_run::read_work(&g.store.snapshot(), core_run::owed_work(&request_key)).expect("the owed work");
    assert_eq!(work.latest().map(|t| t.id), Some(first_try), "no further try was made");
    assert_eq!(core_run::outcomes_owed(&g.store.snapshot()).len(), 1);
}

const WANTED_ONCE: Name = Name::new("trial.wanted_once");

fn wanted_once_decl() -> core_decls::schedule::JobDecl {
    use core_decls::schedule::{JobDecl, RunsOn, When};
    JobDecl { runs_on: RunsOn::HomeMachine, ..JobDecl::new(WANTED_ONCE, When::Deadline).may_be_taken_again() }
}

fn wanted_once_move(_: &mut Gate, _: &core_schedule::DueItem, _: Times) -> Result<due::CoreMove, Refusal> {
    Ok(due::CoreMove::default())
}

const WANTED_ONCE_JOBS: &[CoreJob] =
    &[CoreJob { job: WANTED_ONCE, what: "the test's job wanted once in the vault", declare: Some(wanted_once_decl), taken_again: true, run: wanted_once_move }];

/// Card T13: "a job wanted once always has its machine: the machine that made the vault is the home
/// until the home moves". In a rooted vault where no home was picked, the machine that made the
/// vault is the home in force: it claims a job wanted once at the tick and runs it to its end. A
/// Gate that stands as any other machine is not the home, and the tick's one answer says so.
#[test]
fn t13_with_no_home_picked_the_machine_that_made_the_vault_claims_a_job_wanted_once() {
    let mut g = start_a();
    let me = g.machine;
    assert!(g.folded.machine.home_pick().is_none(), "no home was picked");
    assert!(due::home_in_force(&g, &g.store.snapshot()), "the machine that made the vault is the home in force");
    g.machine = Id::of(PURPOSE_TICK, &[b"a machine that is not the home"]);
    assert!(!due::home_in_force(&g, &g.store.snapshot()), "no other machine is");
    g.machine = me;

    let mut report = TickReport::default();
    let pass = Pass { times: at(2_000), budget: usize::MAX, used: 0, core_jobs: WANTED_ONCE_JOBS, report: &mut report, stop_after: None, stopped: false, door: None };
    let subject = Id::of(PURPOSE_TICK, &[b"work wanted once"]);
    let armed = due::arm_once(&g, &pass, &WANTED_ONCE, subject, Moment(2_100)).expect("the job arms").expect("it was not armed before");
    let c = CoreCommit::new(&g, VERB_TICK, b"a job wanted once").batch(armed);
    land(&mut g, c, at(2_000)).expect("the due row lands");
    let item = core_schedule::due(&g.store.snapshot(), Moment(u64::MAX), &core_schedule::ThisCopy { id: g.copy.storage, joined: g.copy.joined })
        .into_iter()
        .find(|d| d.key.job == WANTED_ONCE)
        .expect("the due row of the job");
    let work = core_run::work_of_due(&item);
    assert!(core_run::read_work(&g.store.snapshot(), work).is_none(), "nothing is claimed before it is due");

    let report = tick_with(&mut g, at(2_200), TickBudget::default(), WANTED_ONCE_JOBS);
    assert!(report.refused.is_empty(), "{:?}", report.refused);
    let view = g.store.snapshot();
    let tr = core_run::read_work(&view, work).and_then(|w| w.latest().map(|t| t.id)).and_then(|t| core_run::read_try(&view, t)).expect("the home claimed it");
    assert_eq!((tr.machine(), tr.closed_as()), (core_machine::MachineId(me), Some(&core_run::ClosedAs::Ended(core_run::EndHow::Done))));
}
