//! Need G81, the doors of "a body arms a job of its own pack for one row and time": each through a rooted vault
//! in a temporary folder, by `open`, `call` and `tick` only. The packs are installed by `pack.install` and
//! brought into force by the tick's own test run; their Grants come with the install. Nothing here writes a row
//! or arms a job by hand.
//!
//! Two small packs. `timer` keeps items and declares the job `timer.ring`, armed per arming at its subject; its
//! verbs arm and disarm that job for an item with their answer, and its entry `timer.ring` writes one line of
//! `timer.rang` for each firing: the row it was told, whether the act is the pack's own, and the place.
//! `thief` tries to arm the job of `timer`.

use crate::g1::{at, call, call_framed, done};
use crate::open::{OpenArgs, Start, StoreAt, vault_place};
use crate::tick::TickBudget;
use crate::types::{Ports, Times};
use crate::{Gate};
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
