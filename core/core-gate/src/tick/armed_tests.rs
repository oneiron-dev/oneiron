//! Need G81, the doors of "a body arms a job of its own pack for one row and time": each through a rooted vault
//! in a temporary folder, by `open`, `call` and `tick` only. The packs are installed by `pack.install` and
//! brought into force by the tick's own test run; their Grants come with the install. Nothing here writes a row
//! or arms a job by hand.
//!
//! Two small packs. `timer` keeps items and declares the job `timer.ring`, armed per arming at its subject; its
//! verbs arm and disarm that job for an item with their answer, and its entry `timer.ring` writes one line of
//! `timer.rang` for each firing: the row it was told, whether the act is the pack's own, and the place.
//! `thief` tries to arm the job of `timer`.

use crate::g1::{at, call, call_framed, done, refused};
use crate::open::{OpenArgs, Start, StoreAt, vault_place};
use crate::tick::TickBudget;
use crate::types::{Ports, Times};
use crate::{Gate, judge};
use core_base::fingerprint::{Id, Purpose};
use core_base::register::{Name, Refusal};
use core_decls::grant::powers;
use core_decls::schedule::{JobDecl, When};
use core_pack_api::{ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl, HookOutcome, HookPoint, Pin, Undo, VerbDecl, Version};
use core_rows::scope::{Moment, Place};
use core_rows::store::{Batch, Draft, KindDecl, RowKey, Shape, View};
use core_secret::Keystore;
use std::sync::Arc;

const TIMER: Name = Name::new("timer");
const ITEM: Name = Name::new("timer.item");
const RANG: Name = Name::new("timer.rang");
const SET: Name = Name::new("timer.set");
const UNSET: Name = Name::new("timer.unset");
const DROP: Name = Name::new("timer.drop");
const RING: Name = Name::new("timer.ring");
const LOOK: Name = Name::new("timer.look");
/// A job of the pack's own that is declared at the vault's level: it is not armed for a row.
const SWEEP: Name = Name::new("timer.sweep");
const FORM: Name = Name::new("timer.form");
const THIEF: Name = Name::new("thief");
const LOOT: Name = Name::new("thief.loot");

fn home() -> Place {
    Place::whole_world(Id::of(Purpose::new("test.gate.armed"), &[b"home world"]))
}

fn pack(name: Name, kinds: &[Name], verbs: &[Name]) -> Declaration {
    let mut d = Declaration::new(name.clone(), Version::new(1, 0, 0));
    d.body = BodyForm::Compiled;
    d.kinds = kinds.iter().map(|kind| KindDecl::new(kind.clone(), kind.clone(), Shape::Table)).collect();
    let keep = Name::parse(&format!("{name}.keep")).expect("a name");
    d.effects = vec![EffectDecl { name: keep.clone(), guarded: false }];
    d.verbs = verbs.iter().map(|verb| VerbDecl::write(verb.clone(), FORM, FORM, core_checkin::classes::REVERSIBLE_WORK, Undo::ByVerb { verb: verb.clone() }, &[keep.clone()])).collect();
    d.grant_asked.powers.insert(powers::WORK);
    d
}

fn timer() -> Declaration {
    let mut d = pack(TIMER, &[ITEM, RANG], &[SET, UNSET, DROP, RING, SWEEP]);
    d.verbs.push(VerbDecl::read(LOOK, FORM, FORM));
    // A failed firing is tried again with no person, after the job's back-off (the default: one minute first).
    d.jobs = vec![JobDecl::new(RING, When::PerArming).at_its_subject().under_power(powers::WORK).may_be_taken_again(), JobDecl::new(SWEEP, When::PerArming).under_power(powers::WORK)];
    d
}

fn thief() -> Declaration {
    pack(THIEF, &[LOOT], &[Name::new("thief.set")])
}

/// What the tests ask: an item's name and a due time.
type Ask = (String, u64);

fn asked(input: &[u8]) -> Result<Ask, Refusal> {
    let bad = || Refusal::new(Name::new("timer.bad_input"), "no item and time");
    let frame: ActInput = postcard::from_bytes(input).map_err(|_| bad())?;
    postcard::from_bytes(&frame.args).map_err(|_| bad())
}

fn item(name: &str) -> RowKey {
    RowKey::new(ITEM, name.as_bytes().to_vec())
}

struct TimerBody;

impl CompiledBody for TimerBody {
    fn pin(&self) -> Pin {
        timer().pin()
    }
    fn call(&self, name: &Name, cx: &ActContext, view: &dyn View, input: &[u8], _core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        if name == &RING {
            // The firing: the entry is handed the row it was armed for, and writes one line for this run.
            let about = core_pack_api::armed_about(input)?;
            // The item "flaky" fails its firing until an item "ready" stands.
            if about.key == b"flaky" && view.get(&item("ready")).is_none() {
                return Err(Refusal::new(Name::new("timer.not_now"), "the firing fails this time"));
            }
            let line = format!("{} own={} here={}", String::from_utf8_lossy(&about.key), cx.is_own_act_of(&TIMER), view.get(&about).is_some_and(|row| row.place == cx.place));
            let number = view.scan(&RANG, b"").len();
            let rang = Answer { batch: Batch::new().put(Draft::of(RowKey::new(RANG, format!("{number:04}").into_bytes()), RANG, cx.place, &line)), ..Answer::default() };
            // An item named "hourly" asks for its next ring from inside this one; "last" asks and then disarms.
            let again = |answer: Answer| answer.arming(RING, about.clone(), Moment(cx.at.0 + 3_600_000));
            return Ok(match about.key.as_slice() {
                b"hourly" => again(rang),
                b"last" => again(rang).disarming(RING, about.clone()),
                _ => rang,
            });
        }
        let (what, due_at) = asked(input)?;
        let put = |name: &str| Batch::new().put(Draft::of(item(name), ITEM, cx.place, &name.to_string()));
        let answer = |batch: Batch| Answer { batch, ..Answer::default() };
        Ok(match (name.as_str(), what.as_str()) {
            // A read that answers with a job to arm.
            ("timer.look", _) => Answer::default().arming(RING, item(&what), Moment(due_at)),
            ("timer.unset", _) => Answer::default().disarming(RING, item(&what)),
            ("timer.drop", _) => answer(Batch::new().delete(item(&what))),
            // Armed for a row that does not stand, for a row of another pack's table, and a job of the core's.
            (_, "a ghost") => Answer::default().arming(RING, item("a ghost"), Moment(due_at)),
            (_, "their loot") => Answer::default().arming(RING, RowKey::new(LOOT, b"gold".to_vec()), Moment(due_at)),
            (_, "a job of the core") => answer(put(&what)).arming(Name::new("checkin.rung"), item(&what), Moment(due_at)),
            (_, "a job at the vault's level") => answer(put(&what)).arming(SWEEP, item(&what), Moment(due_at)),
            // Armed for a row of the pack's own that stands at another place than the act's: the act only reads it.
            (_, "tea elsewhere") => Answer::default().arming(RING, item("tea"), Moment(due_at)),
            // The item "jam" is kept again, and nothing is armed.
            (_, "jam again") => answer(put("jam")),
            // The item is kept and the job armed for it, in one answer.
            _ => answer(put(&what)).arming(RING, item(&what), Moment(due_at)),
        })
    }
    fn hook(&self, _: &Name, _: &ActContext, _: &dyn View, _: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

struct ThiefBody;

impl CompiledBody for ThiefBody {
    fn pin(&self) -> Pin {
        thief().pin()
    }
    /// Keeps a row of its own and arms the job of ANOTHER pack for it.
    fn call(&self, _: &Name, cx: &ActContext, _: &dyn View, input: &[u8], _core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let (what, due_at) = asked(input)?;
        let key = RowKey::new(LOOT, what.clone().into_bytes());
        Ok(Answer { batch: Batch::new().put(Draft::of(key.clone(), LOOT, cx.place, &what)), ..Answer::default() }.arming(RING, key, Moment(due_at)))
    }
    fn hook(&self, _: &Name, _: &ActContext, _: &dyn View, _: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

fn open(dir: &tempfile::TempDir, t: Times) -> Gate {
    let args = OpenArgs {
        store: StoreAt::Folder(dir.path().join("vault")),
        keystore: Keystore::open(&dir.path().join("keys")).expect("the keystore opens"),
        compiled: vec![timer(), thief()],
        bodies: vec![Arc::new(TimerBody), Arc::new(ThiefBody)],
        ports: Ports::default(),
        start: Start::OwnersKey,
        first_person: "Ann".to_string(),
        times: t,
    };
    let gate = Gate::open(args).unwrap_or_else(|r| panic!("the vault opens: {r}"));
    assert!(gate.folded.rooted, "the vault is rooted");
    gate
}

fn installed(dir: &tempfile::TempDir) -> Gate {
    let mut gate = open(dir, at(1_000));
    for (n, decl) in [timer(), thief()].into_iter().enumerate() {
        let frame = ActInput { args: decl.encode(), ..ActInput::default() };
        done(call_framed(&mut gate, &format!("install {}", decl.name), &Name::new("pack.install"), frame, vault_place(), at(1_100 + n as u64)));
    }
    quiet_tick(&mut gate, 1_150);
    gate
}

fn quiet_tick(gate: &mut Gate, ms: u64) {
    let report = gate.tick(at(ms), TickBudget::default());
    assert!(report.refused.is_empty(), "{:?}", report.refused);
}

fn set(gate: &mut Gate, id: &str, verb: &Name, what: &str, due_at: u64, ms: u64) -> crate::types::CallAnswer {
    call(gate, id, verb.as_str(), &(what.to_string(), due_at), home(), at(ms))
}

/// The lines the entry wrote, one for each firing, in order.
fn rang(gate: &Gate) -> Vec<String> {
    gate.store.snapshot().scan(&RANG, b"").into_iter().filter_map(|(_, row)| row.read::<String>()).collect()
}

/// The due times of the armed rows of `timer.ring`.
fn armed(gate: &Gate) -> Vec<u64> {
    let rows = gate.store.snapshot().scan(&core_schedule::TABLE_DUE, b"");
    rows.into_iter().filter_map(|(_, row)| core_schedule::DueRow::from_row(&row)).filter(|row| row.key().job == RING).map(|row| row.due_at().0).collect()
}

/// Armed, due, run once: as the pack's own act, at the place of the row, handed the row's key. Nothing fires
/// before its time, and nothing fires a second time. The same across a close and a reopen between the arming
/// and the due time.
#[test]
fn g81_a_job_armed_for_a_row_runs_once_when_due_as_the_packs_own_act_also_across_a_reopen() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let mut gate = installed(&dir);
    done(set(&mut gate, "set tea", &SET, "tea", 5_000, 2_000));
    assert_eq!(armed(&gate), [5_000]);
    quiet_tick(&mut gate, 4_999);
    assert!(rang(&gate).is_empty(), "nothing fires before its due time");
    drop(gate);
    let mut gate = open(&dir, at(4_999));
    assert_eq!(armed(&gate), [5_000], "the armed row is there after the reopen");
    quiet_tick(&mut gate, 5_000);
    assert_eq!(rang(&gate), ["tea own=true here=true"]);
    for ms in [5_100, 9_000, 70_000] {
        quiet_tick(&mut gate, ms);
    }
    assert_eq!((rang(&gate).len(), armed(&gate).len()), (1, 0), "it ran once, and its one-time row is gone");
    drop(gate);
    let mut gate = open(&dir, at(80_000));
    quiet_tick(&mut gate, 80_100);
    assert_eq!(rang(&gate).len(), 1, "nor does it run again after a reopen");
}

/// Armed twice for the same job and row: one due row, with the due time of the second arming, later or earlier.
/// A due time in the past fires at the next tick, late, once.
#[test]
fn g81_armed_twice_is_one_row_with_the_later_arming_and_a_past_due_time_fires_late_once() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let mut gate = installed(&dir);
    done(set(&mut gate, "first", &SET, "tea", 5_000, 2_000));
    done(set(&mut gate, "second", &SET, "tea", 9_000, 2_100));
    assert_eq!(armed(&gate), [9_000], "one row for the job and the row, with the later due time");
    quiet_tick(&mut gate, 5_000);
    assert!(rang(&gate).is_empty(), "the first due time no longer holds");
    quiet_tick(&mut gate, 9_000);
    assert_eq!(rang(&gate).len(), 1);

    done(set(&mut gate, "in the past", &SET, "post", 100, 20_000));
    assert_eq!(armed(&gate), [100], "a past due time is kept as it was named");
    quiet_tick(&mut gate, 20_100);
    quiet_tick(&mut gate, 20_200);
    assert_eq!(rang(&gate), ["tea own=true here=true", "post own=true here=true"], "late, once");
}

/// Disarmed, it never runs; a disarm of what is not armed is no fault. The delete of the row it is about ends an
/// arming with no firing, in the delete's own commit: a row put again at the key is not fired for.
#[test]
fn g81_a_disarmed_job_never_runs_and_the_delete_of_its_row_ends_the_arming() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let mut gate = installed(&dir);
    done(set(&mut gate, "set tea", &SET, "tea", 5_000, 2_000));
    done(set(&mut gate, "unset tea", &UNSET, "tea", 0, 2_100));
    assert!(armed(&gate).is_empty());
    done(set(&mut gate, "unset it again", &UNSET, "tea", 0, 2_200));
    done(set(&mut gate, "unset what never was", &UNSET, "nothing", 0, 2_300));

    done(set(&mut gate, "set jam", &SET, "jam", 6_000, 3_000));
    done(set(&mut gate, "drop jam", &DROP, "jam", 0, 3_100));
    assert!(armed(&gate).is_empty(), "the arming ends in the commit that deletes its row");
    // A new row put at the same key before the due time is another row: the old arming does not fire for it.
    done(set(&mut gate, "jam again", &SET, "jam again", 0, 3_200));
    for ms in [5_000, 6_000, 6_100, 90_000] {
        quiet_tick(&mut gate, ms);
    }
    assert!(rang(&gate).is_empty() && armed(&gate).is_empty(), "neither ran, and nothing fired for the row put again");
}

/// The erase of the row an arming is about ends the arming in the erase's own commit: from then on no due row
/// holds the erased row's key, which a due row keeps in clear until it goes.
#[test]
fn g81_the_erase_of_a_row_ends_its_arming_and_no_due_row_keeps_its_key() {
    use crate::core_body::part_b::checkin::AnswerArgs;
    let dir = tempfile::tempdir().expect("a temporary folder");
    let mut gate = installed(&dir);
    done(set(&mut gate, "set", &SET, "a name to forget", 50_000, 2_000));
    let due_rows_hold_the_key = |gate: &Gate| gate.store.snapshot().scan(&core_schedule::TABLE_DUE, b"").iter().any(|(_, row)| crate::g1::kept::holds(&row.body, b"a name to forget"));
    assert!(armed(&gate) == [50_000] && due_rows_hold_the_key(&gate), "armed, and the due row names its row");
    let crate::types::CallAnswer::Held { receipt, .. } = call(&mut gate, "erase", "memory.erase", &item("a name to forget"), home(), at(3_000)) else { panic!("an erase waits for the Owner's own confirm") };
    let (held, _) = crate::call::read_held(&gate.store.snapshot(), &judge::held_of(receipt.call)).expect("the held erase is a row");
    let go = AnswerArgs { ask: held.ask, reply: core_checkin::Reply::ApproveOnce, proof: core_checkin::ProofKind::ConfirmByHand, effect: held.effect };
    done(call(&mut gate, "go erase", "checkin.answer", &go, vault_place(), at(3_100)));
    gate.tick(at(3_200), TickBudget::default());
    assert!(armed(&gate).is_empty() && !due_rows_hold_the_key(&gate), "the erase's commit ended the arming, long before its due time");
    quiet_tick(&mut gate, 50_000);
    assert!(rang(&gate).is_empty(), "and nothing fired");
}

/// "With the back-off a job already has": a firing whose entry fails is tried again after the job's back-off, for
/// the same row, and then runs once.
#[test]
fn g81_a_failed_firing_is_tried_again_after_the_jobs_back_off_and_then_runs_once() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let mut gate = installed(&dir);
    done(set(&mut gate, "set flaky", &SET, "flaky", 5_000, 2_000));
    let report = gate.tick(at(5_000), TickBudget::default());
    assert!(report.refused.iter().any(|r| r.word == Name::new("timer.not_now")), "{:?}", report.refused);
    assert_eq!((rang(&gate).len(), armed(&gate)), (0, vec![5_000 + core_decls::schedule::RETRY_FIRST_MS]), "the row waits for its back-off");
    done(set(&mut gate, "set ready", &SET, "ready", 900_000_000, 5_100));
    quiet_tick(&mut gate, 6_000);
    assert!(rang(&gate).is_empty(), "not before the back-off is over");
    quiet_tick(&mut gate, 5_000 + core_decls::schedule::RETRY_FIRST_MS);
    quiet_tick(&mut gate, 200_000);
    assert_eq!(rang(&gate), ["flaky own=true here=true"], "then once");
}

/// What a body may NOT arm: a job another pack declared, a job of the core, a job of its own that is declared at
/// the vault's level, a row outside its pack's own tables,
/// a row that its act neither puts nor may read, and anything from a read. Each refuses the whole act: its own
/// rows do not land either.
#[test]
fn g81_a_job_of_another_pack_and_a_row_the_act_may_not_write_to_are_refused() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let mut gate = installed(&dir);
    let word = |answer| refused(answer).word;
    assert_eq!(word(set(&mut gate, "another pack's job", &Name::new("thief.set"), "gold", 5_000, 2_000)), crate::call::words::ARM_REFUSED);
    assert!(gate.store.snapshot().scan(&LOOT, b"").is_empty(), "the refused act wrote nothing of its own");
    assert_eq!(word(set(&mut gate, "a job of the core", &SET, "a job of the core", 5_000, 2_100)), crate::call::words::ARM_REFUSED);
    let at_the_vault = refused(set(&mut gate, "a job at the vault's level", &SET, "a job at the vault's level", 5_000, 2_150));
    assert!(at_the_vault.word == crate::call::words::ARM_REFUSED && at_the_vault.why.contains("at_its_subject"), "the refusal names what to declare: {at_the_vault}");
    assert_eq!(word(set(&mut gate, "a row of another pack", &SET, "their loot", 5_000, 2_200)), crate::call::words::ARM_REFUSED);
    assert_eq!(word(set(&mut gate, "a row that does not stand", &SET, "a ghost", 5_000, 2_300)), crate::call::words::ARM_REFUSED);
    done(set(&mut gate, "set tea", &SET, "tea", 50_000, 2_400));
    assert_eq!(word(set(&mut gate, "from a read", &LOOK, "tea", 5_000, 2_500)), crate::call::words::ARM_REFUSED);
    // The Owner reads every world: at another place the view gives the item, and the act may not write to its place.
    let elsewhere = Place::whole_world(Id::of(Purpose::new("test.gate.armed"), &[b"another world"]));
    let outside = refused(call(&mut gate, "a row at another place", SET.as_str(), &("tea elsewhere".to_string(), 5_000u64), elsewhere, at(2_600)));
    assert!(outside.word == crate::call::words::ARM_REFUSED && outside.why.contains("outside the place of the act"), "a row the act reads at a place it is not made at: {outside}");
    assert_eq!(armed(&gate), [50_000], "only the arming the pack may make stands, with its own due time");
}

/// The owner's ruling "a Grant taken back ends a reserved job": the pack's own Grant is taken back before the due
/// time; the firing is refused for the power, the arming is ended, and it does not fire again later.
#[test]
fn g81_a_grant_taken_back_ends_the_arming() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let mut gate = installed(&dir);
    done(set(&mut gate, "set tea", &SET, "tea", 5_000, 2_000));
    let shown: crate::core_body::part_b::grant::Shown = postcard::from_bytes(&done(call(&mut gate, "show", "grant.show", &(), vault_place(), at(2_100))).0).expect("Grant's own list");
    let own = judge::pack_holder(&TIMER);
    for (grant, _) in shown.grants.into_iter().filter(|(g, state)| g.holder == own && *state == core_grant::GrantState::Standing) {
        done(call(&mut gate, &format!("take back {:?}", grant.id), "grant.take_back", &core_grant::fold::TakeBack { grant: grant.id }, vault_place(), at(2_200)));
    }
    let report = gate.tick(at(5_000), TickBudget::default());
    assert!(report.refused.iter().any(|r| r.word == core_grant::words::MISSING_POWER), "{:?}", report.refused);
    assert!(rang(&gate).is_empty() && armed(&gate).is_empty(), "it did not fire, and the arming is ended: no back-off, no next try");
    quiet_tick(&mut gate, 900_000);
    assert!(rang(&gate).is_empty());
}

/// A firing arms its own job again for the same row: the row stays, due at the new time, and each occurrence runs
/// once; a disarm ends the chain. An arming for a due time that already fired for that row is no new occurrence.
#[test]
fn g81_a_firing_that_arms_its_own_job_again_runs_once_for_each_due_time_until_it_is_disarmed() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let mut gate = installed(&dir);
    let hour = 3_600_000;
    done(set(&mut gate, "set hourly", &SET, "hourly", hour, 2_000));
    quiet_tick(&mut gate, hour);
    assert_eq!((rang(&gate).len(), armed(&gate)), (1, vec![2 * hour]), "the firing asked for its next one");
    quiet_tick(&mut gate, hour + 5_000);
    quiet_tick(&mut gate, 2 * hour);
    assert_eq!((rang(&gate).len(), armed(&gate)), (2, vec![3 * hour]));
    // A disarm from inside the firing itself is no fault: the run's end takes the row, and nothing stays armed.
    done(set(&mut gate, "set last", &SET, "last", 2 * hour + 50, 2 * hour + 20));
    quiet_tick(&mut gate, 2 * hour + 60);
    assert_eq!((rang(&gate).len(), armed(&gate)), (3, vec![3 * hour]), "the item that disarmed itself rang once and is not armed");
    done(set(&mut gate, "unset hourly", &UNSET, "hourly", 0, 2 * hour + 100));
    quiet_tick(&mut gate, 9 * hour);
    assert_eq!((rang(&gate).len(), armed(&gate).len()), (3, 0), "disarmed, the chain ends");

    // The same row, armed again for a due time that already fired for it.
    done(set(&mut gate, "set tea", &SET, "tea", 10 * hour, 9 * hour + 100));
    quiet_tick(&mut gate, 10 * hour);
    assert_eq!(rang(&gate).len(), 4);
    done(set(&mut gate, "set tea for the same time", &SET, "tea", 10 * hour, 10 * hour + 100));
    quiet_tick(&mut gate, 10 * hour + 200);
    quiet_tick(&mut gate, 11 * hour);
    assert_eq!((rang(&gate).len(), armed(&gate).len()), (4, 0), "no second firing for the same row and due time, and no row left to be refused at every tick");
}
