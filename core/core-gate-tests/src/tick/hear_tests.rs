//! Need G2, the doors of "a heard change reaches a body": each through a rooted vault in a temporary folder, by
//! `open`, `call` and `tick` only. The packs are installed by `pack.install` and brought into force by the tick's
//! own test run; their Grants come with the install. Nothing here writes a row, arms a job or moves a cursor by hand.
//!
//! Two small packs. `ear` hears its own kind `ear.note`, the kind `desk.memo` of the pack `desk` (a record Memory
//! keeps), the core's own kind of record, and `desk.slip` (a plain row of `desk`, which no act of `ear` may read). Its entry `ear.heard` writes
//! one line of `ear.log` for each stretch it is handed: what it was told and whether its view gave the row.

use crate::core_body::part_a::memory::PutRecordInput;
use crate::g1::{call, call_framed, done};
use crate::open::{OpenArgs, Start, StoreAt, vault_place};
use crate::tick::TickBudget;
use crate::types::{CallAnswer, Ports, Times};
use crate::Gate;
use core_base::fingerprint::{Id, Purpose};
use core_base::register::{Name, Refusal};
use core_decls::schedule::JobDecl;
use core_pack_api::{ActContext, ActInput, Answer, BodyForm, Callers, CompiledBody, CoreCalls, Declaration, EffectDecl, HeardChanges, HookOutcome, HookPoint, InnerCall, Pin, Undo, VerbDecl, Version};
use core_rows::memory::{Source, TABLE_RECORD};
use core_rows::scope::{Moment, Place};
use core_rows::store::{Batch, Draft, KindDecl, RowKey, Shape, View};
use core_secret::Keystore;
use std::collections::BTreeMap;
use std::sync::Arc;

mod inner_retry;
mod mend;
mod page_end;
mod retry;

const EAR: Name = Name::new("ear");
const NOTE: Name = Name::new("ear.note");
const LOG: Name = Name::new("ear.log");
const WRITE: Name = Name::new("ear.write");
const FORGET: Name = Name::new("ear.forget");
const HEARD: Name = Name::new("ear.heard");
const FORM: Name = Name::new("ear.form");
const DESK: Name = Name::new("desk");
const MEMO: Name = Name::new("desk.memo");
const SLIP: Name = Name::new("desk.slip");
const FILE: Name = Name::new("desk.file");
const POKE: Name = Name::new("desk.poke");
/// The verb the entry calls inside its act when it is told of the note "toll". Called from inside the pack's own
/// work it is no such work itself, so it is held for the Owner's ask; the pack's own Grant gives its power.
const PAY: Name = Name::new("ear.pay");

fn at(ms: u64) -> Times {
    Times { recording: Moment(ms), authority: Moment(ms) }
}

fn home() -> Place {
    Place::whole_world(Id::of(Purpose::new("test.gate.hear"), &[b"home world"]))
}

fn work(name: Name, keep: &'static str) -> VerbDecl {
    VerbDecl::write(name.clone(), FORM, FORM, core_checkin::classes::REVERSIBLE_WORK, Undo::ByVerb { verb: name }, &[Name::new(keep)])
}

pub(crate) fn ear() -> Declaration {
    let mut d = Declaration::new(EAR, Version::new(1, 0, 0));
    d.body = BodyForm::Compiled;
    d.kinds = vec![KindDecl::new(NOTE, NOTE, Shape::Table), KindDecl::new(LOG, LOG, Shape::Table)];
    d.effects = vec![EffectDecl { name: Name::new("ear.keep"), guarded: false }];
    d.hears = vec![NOTE, MEMO, SLIP, core_memory::shapes::KIND_RECORD];
    // The entry that hears: the one job declared as hearing, and the verb of its name, which only the core calls.
    let entry = VerbDecl::write(HEARD, FORM, FORM, core_checkin::classes::STANDING_GRANT_WORK, Undo::Unstated, &[Name::new("ear.keep")]);
    d.verbs = vec![work(WRITE, "ear.keep"), work(FORGET, "ear.keep"), work(PAY, "ear.keep"), VerbDecl { callers: Callers::CoreOnly, ..entry }];
    d.jobs = vec![JobDecl::hearing(HEARD).in_stretches_of(4).under_power(core_decls::grant::powers::WORK)];
    d.grant_asked.powers.extend([core_decls::grant::powers::WORK, core_decls::grant::powers::READ, PAY]);
    d
}

pub(crate) fn desk() -> Declaration {
    let mut d = Declaration::new(DESK, Version::new(1, 0, 0));
    d.body = BodyForm::Compiled;
    d.kinds = vec![KindDecl::new(MEMO, TABLE_RECORD, Shape::Record), KindDecl::new(SLIP, SLIP, Shape::Table)];
    d.effects = vec![EffectDecl { name: Name::new("desk.keep"), guarded: false }];
    d.verbs = vec![work(FILE, "desk.keep"), work(POKE, "desk.keep")];
    d
}

/// A pack whose entry that hears declares a guarded effect: the core does not run it.
fn horn() -> Declaration {
    let mut d = Declaration::new(Name::new("horn"), Version::new(1, 0, 0));
    d.body = BodyForm::Compiled;
    d.kinds = vec![KindDecl::new(Name::new("horn.note"), Name::new("horn.note"), Shape::Table)];
    d.effects = vec![EffectDecl { name: Name::new("horn.keep"), guarded: false }];
    d.hears = vec![Name::new("horn.note")];
    let entry = VerbDecl::write(Name::new("horn.heard"), FORM, FORM, core_checkin::classes::STANDING_GRANT_WORK, Undo::Unstated, &[Name::new("horn.keep"), core_checkin::effects::ERASE]);
    d.verbs = vec![work(Name::new("horn.write"), "horn.keep"), VerbDecl { callers: Callers::CoreOnly, ..entry }];
    d.jobs = vec![JobDecl::hearing(Name::new("horn.heard")).under_power(core_decls::grant::powers::WORK)];
    d.grant_asked.powers.insert(core_decls::grant::powers::WORK);
    d
}

struct HornBody;

impl CompiledBody for HornBody {
    fn pin(&self) -> Pin {
        horn().pin()
    }
    fn call(&self, name: &Name, cx: &ActContext, _view: &dyn View, input: &[u8], _core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let text = if name == &Name::new("horn.heard") { "the entry ran".to_string() } else { text_of(input)? };
        Ok(Answer { batch: Batch::new().put(Draft::of(RowKey::new(Name::new("horn.note"), text.clone().into_bytes()), Name::new("horn.note"), cx.place, &text)), ..Answer::default() })
    }
    fn hook(&self, _: &Name, _: &ActContext, _: &dyn View, _: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

fn text_of(input: &[u8]) -> Result<String, Refusal> {
    let bad = |_| Refusal::new(Name::new("ear.bad_input"), "no text");
    postcard::from_bytes::<ActInput>(input).map_err(bad).and_then(|frame| postcard::from_bytes(&frame.args).map_err(|_| Refusal::new(Name::new("ear.bad_input"), "no text")))
}

pub(crate) struct EarBody;

impl CompiledBody for EarBody {
    fn pin(&self) -> Pin {
        ear().pin()
    }
    fn call(&self, name: &Name, cx: &ActContext, view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        if name == &HEARD {
            let heard = HeardChanges::read(input)?;
            // Told of the note "toll", the entry pays for the notes it was told by an inner act, which is held for
            // the Owner's ask, and is refused while the ask is open: the held inner act stays, its outer act does not.
            if heard.changes.iter().any(|c| c.key.key == b"toll") {
                let told: Vec<String> = heard.changes.iter().map(|c| String::from_utf8_lossy(&c.key.key).to_string()).collect();
                let pay = ActInput { args: postcard::to_allocvec(&told.join(",")).expect("plain data"), ..ActInput::default() }.encode();
                match core.call_verb(&PAY, &pay) {
                    InnerCall::Refused(refusal) => return Err(refusal),
                    InnerCall::Held(_) => return Err(Refusal::new(Name::new("ear.not_now"), "the toll waits for its ask")),
                    _ => {}
                }
            }
            // The entry refuses a stretch that tells of the note "stone" until a note "moss" stands.
            if heard.changes.iter().any(|c| c.key.key == b"stone") && view.get(&RowKey::new(NOTE, b"moss".to_vec())).is_none() {
                return Err(Refusal::new(Name::new("ear.not_now"), "the stone waits for the moss"));
            }
            let line = |c: &core_pack_api::HeardChange| {
                let key = if c.kind == NOTE { String::from_utf8_lossy(&c.key.key).to_string() } else { "a record".to_string() };
                format!("{:?} {} {key} {}", c.how, c.kind, if view.get(&c.key).is_some() { "readable" } else { "gone" })
            };
            let lines: Vec<String> = heard.changes.iter().map(line).collect();
            let number = view.scan(&LOG, b"").len();
            let mut batch = Batch::new().put(Draft::of(RowKey::new(LOG, format!("{number:04}").into_bytes()), LOG, cx.place, &lines));
            // Told of the note "ping", the entry writes a note of the kind it hears itself.
            if heard.changes.iter().any(|c| c.key.key == b"ping") {
                batch = batch.put(Draft::of(RowKey::new(NOTE, b"echo".to_vec()), NOTE, cx.place, &"echo"));
            }
            // Told of the note "burn", the entry deletes that very note.
            if heard.changes.iter().any(|c| c.key.key == b"burn" && c.how != core_pack_api::HeardHow::Erased) {
                batch = batch.delete(RowKey::new(NOTE, b"burn".to_vec()));
            }
            return Ok(Answer { batch, ..Answer::default() });
        }
        let text = text_of(input)?;
        if name == &PAY {
            return Ok(Answer { batch: Batch::new().put(Draft::of(RowKey::new(LOG, format!("pay/{text}").into_bytes()), LOG, cx.place, &vec![text])), ..Answer::default() });
        }
        if let Some(stem) = text.strip_prefix("six ") {
            // Six notes in ONE commit.
            let batch = (0..6).fold(Batch::new(), |batch, n| batch.put(Draft::of(RowKey::new(NOTE, format!("{stem}{n}").into_bytes()), NOTE, cx.place, &format!("{stem}{n}"))));
            return Ok(Answer { batch, ..Answer::default() });
        }
        let key = RowKey::new(NOTE, text.clone().into_bytes());
        let batch = if name == &FORGET { Batch::new().delete(key) } else { Batch::new().put(Draft::of(key, NOTE, cx.place, &format!("{text} at {}", cx.at.0))) };
        Ok(Answer { batch, ..Answer::default() })
    }
    fn hook(&self, _: &Name, _: &ActContext, _: &dyn View, _: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

pub(crate) struct DeskBody;

impl CompiledBody for DeskBody {
    fn pin(&self) -> Pin {
        desk().pin()
    }
    fn call(&self, name: &Name, cx: &ActContext, _view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        if name == &POKE {
            // Another pack's body calls the entry by its name, with a stretch it made up.
            let made_up = ActInput { args: postcard::to_allocvec(&HeardChanges::default()).expect("plain data"), ..ActInput::default() }.encode();
            return match core.call_verb(&HEARD, &made_up) {
                InnerCall::Refused(refusal) => Err(refusal),
                _ => Ok(Answer { output: b"the entry was reached".to_vec(), ..Answer::default() }),
            };
        }
        let text = text_of(input)?;
        Ok(Answer { batch: Batch::new().put(Draft::of(RowKey::new(SLIP, text.clone().into_bytes()), SLIP, cx.place, &text)), ..Answer::default() })
    }
    fn hook(&self, _: &Name, _: &ActContext, _: &dyn View, _: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

/// `open` on the folder, as a host does it (start A, the Owner's key): the build carries the two packs.
fn open(dir: &tempfile::TempDir, t: Times) -> Gate {
    let args = OpenArgs {
        store: StoreAt::Folder(dir.path().join("vault")),
        keystore: Keystore::open(&dir.path().join("keys")).expect("the keystore opens"),
        compiled: vec![ear(), desk(), horn()],
        bodies: vec![Arc::new(EarBody), Arc::new(DeskBody), Arc::new(HornBody)],
        ports: Ports::default(),
        start: Start::OwnersKey,
        first_person: "Ann".to_string(),
        times: t,
    };
    let gate = Gate::open(args).unwrap_or_else(|r| panic!("the vault opens: {r}"));
    assert!(gate.folded.rooted, "the vault is rooted");
    gate
}

fn install(gate: &mut Gate, decl: Declaration, ms: u64) {
    let frame = ActInput { args: decl.encode(), ..ActInput::default() };
    done(call_framed(gate, &format!("install {}", decl.name), &Name::new("pack.install"), frame, vault_place(), at(ms)));
}

/// The vault with both packs installed by the Owner and brought into force by the tick's own test run; the same
/// tick is the first that finds `ear` in force, so `ear` hears from here on.
fn installed(dir: &tempfile::TempDir) -> Gate {
    let mut gate = open(dir, at(1_000));
    install(&mut gate, desk(), 1_100);
    install(&mut gate, ear(), 1_101);
    quiet_tick(&mut gate, 1_150);
    quiet_tick(&mut gate, 1_160);
    assert!(log(&gate).is_empty(), "nothing was written to a kind it hears yet");
    gate
}

fn quiet_tick(gate: &mut Gate, ms: u64) {
    let report = gate.tick(at(ms), TickBudget::default());
    assert!(report.refused.is_empty(), "{:?}", report.refused);
}

fn note(gate: &mut Gate, verb: &Name, text: &str, ms: u64) {
    done(call(gate, &format!("{verb} {text} {ms}"), verb.as_str(), &text.to_string(), home(), at(ms)));
}

/// What the entry wrote: one line of `ear.log` for each stretch it was handed, in the order it was handed them.
pub(crate) fn log(gate: &Gate) -> Vec<Vec<String>> {
    gate.store.snapshot().scan(&LOG, b"").into_iter().map(|(_, row)| row.read::<Vec<String>>().expect("a line of the log")).collect()
}

fn told(how: &str, text: &str, state: &str) -> String {
    format!("{how} ear.note {text} {state}")
}

/// The first door: a change is heard exactly once. The entry is handed the key and what happened, reads the row
/// through its own view, and its commit moves the cursor: a later tick, and a close, reopen and tick, tell nothing
/// again. A second change of the same row is told as a change.
#[test]
fn g2_a_change_is_heard_exactly_once_also_across_close_reopen_and_tick() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let mut gate = installed(&dir);
    note(&mut gate, &WRITE, "first", 2_000);
    quiet_tick(&mut gate, 2_100);
    assert_eq!(log(&gate), [[told("Written", "first", "readable")]]);
    quiet_tick(&mut gate, 2_200);
    quiet_tick(&mut gate, 2_300);
    assert_eq!(log(&gate).len(), 1, "a later tick tells nothing again");
    drop(gate);
    let mut gate = open(&dir, at(3_000));
    quiet_tick(&mut gate, 3_100);
    quiet_tick(&mut gate, 3_200);
    assert_eq!(log(&gate).len(), 1, "nor does a tick after a close and a reopen");
    note(&mut gate, &WRITE, "first", 3_300);
    quiet_tick(&mut gate, 3_400);
    assert_eq!(log(&gate)[1..], [[told("Changed", "first", "readable")]], "the row's next change is told once, as a change");
    drop(gate);
    let mut gate = open(&dir, at(4_000));
    quiet_tick(&mut gate, 4_100);
    assert_eq!(log(&gate).len(), 2);
}

/// Ten changes arrive in commit order, in stretches of at most the four the job declares, one stretch a tick.
#[test]
fn g2_ten_changes_arrive_in_commit_order_over_bounded_stretches() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let mut gate = installed(&dir);
    let names: Vec<String> = (0..10).map(|n| format!("n{n}")).collect();
    for (n, name) in names.iter().enumerate() {
        note(&mut gate, &WRITE, name, 2_000 + n as u64);
    }
    let first = gate.tick(at(2_050), TickBudget::default());
    assert!(first.refused.is_empty() && first.more, "after the first stretch the host is told that more waits");
    for tick in 0..5 {
        quiet_tick(&mut gate, 2_100 + tick * 100);
    }
    let heard = log(&gate);
    assert_eq!(heard.iter().map(Vec::len).collect::<Vec<_>>(), [4, 4, 2], "three stretches, none longer than four");
    let in_order: Vec<String> = heard.into_iter().flatten().collect();
    assert_eq!(in_order, names.iter().map(|name| told("Written", name, "readable")).collect::<Vec<_>>(), "each once, in commit order");
}

/// A change of a row the pack may not read is not told: `ear` lists `desk.slip`, and no act of `ear` is given a
/// plain row of `desk`. A row that went is told with its key and nothing else, and only because the pack was told
/// of the row before; a row that came and went untold leaves nothing to tell.
#[test]
fn g2_a_row_the_pack_may_not_read_is_not_told_and_a_row_that_went_tells_its_key_alone() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let mut gate = installed(&dir);
    done(call(&mut gate, "a slip", FILE.as_str(), &"hidden from ear".to_string(), home(), at(2_000)));
    quiet_tick(&mut gate, 2_100);
    quiet_tick(&mut gate, 2_200);
    assert!(log(&gate).is_empty(), "the change of desk's own row was not told: {:?}", log(&gate));

    note(&mut gate, &WRITE, "kept", 3_000);
    quiet_tick(&mut gate, 3_100);
    note(&mut gate, &FORGET, "kept", 3_200);
    quiet_tick(&mut gate, 3_300);
    assert_eq!(log(&gate), [[told("Written", "kept", "readable")], [told("Erased", "kept", "gone")]], "the key and what happened; the row is not there to read");

    note(&mut gate, &WRITE, "brief", 4_000);
    note(&mut gate, &FORGET, "brief", 4_001);
    quiet_tick(&mut gate, 4_100);
    quiet_tick(&mut gate, 4_200);
    assert_eq!(log(&gate).len(), 2, "a row that came and went before it was told leaves nothing to tell");
}

/// A pack hears a kind of ANOTHER pack and a kind of the CORE: `desk.memo`, a record Memory keeps, and the core's
/// own kind of record. The Owner writes one of each through the core's own verb; `ear` is told each key and reads
/// the row through its own view, under its own Grant's read. An archive of a row it was told of is told too.
#[test]
fn g2_a_pack_hears_a_kind_of_another_pack_and_a_kind_of_the_core() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let mut gate = installed(&dir);
    let memo = PutRecordInput { kind: MEMO, text: "a memo of the desk".into(), fields: BTreeMap::new(), source: Source::UserStated, level: core_rows::scope::level::PRIVATE, written_from: Vec::new(), origin: b"memo 1".to_vec() };
    done(call(&mut gate, "a memo", "memory.put_record", &memo, home(), at(2_000)));
    quiet_tick(&mut gate, 2_100);
    quiet_tick(&mut gate, 2_200);
    assert_eq!(log(&gate), [["Written desk.memo a record readable".to_string()]]);
    // The Owner archives the memo: the pack is told that, with the row's key, once.
    let key = RowKey::by_id(TABLE_RECORD, core_memory::record_id(&MEMO, b"memo 1").0);
    done(call(&mut gate, "archive the memo", "memory.archive", &key, home(), at(3_000)));
    quiet_tick(&mut gate, 3_100);
    quiet_tick(&mut gate, 3_200);
    assert_eq!(log(&gate)[1..].iter().flatten().map(|line| line.split(' ').next().unwrap_or_default()).collect::<Vec<_>>(), ["Archived"], "{:?}", log(&gate));
    // A record of the core's own kind.
    let plain = PutRecordInput { kind: core_memory::shapes::KIND_RECORD, text: "a record of the core's kind".into(), fields: BTreeMap::new(), source: Source::UserStated, level: core_rows::scope::level::PRIVATE, written_from: Vec::new(), origin: b"plain 1".to_vec() };
    done(call(&mut gate, "a plain record", "memory.put_record", &plain, home(), at(4_000)));
    quiet_tick(&mut gate, 4_100);
    quiet_tick(&mut gate, 4_200);
    assert_eq!(log(&gate)[2..], [[format!("Written {} a record readable", core_memory::shapes::KIND_RECORD)]]);
}

/// The entry is called by the core alone. To the Owner it is no verb, whatever power he holds; to another pack's
/// body it is no verb either. Neither call runs it: the log stays empty.
#[test]
fn g2_the_entry_that_hears_is_no_verb_to_a_person_or_to_another_packs_body() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let mut gate = installed(&dir);
    let refused = |answer: CallAnswer| match answer {
        CallAnswer::Refused { refusal, .. } => refusal.word,
        other => panic!("the act was not refused: {other:?}"),
    };
    let made_up = HeardChanges::default();
    assert_eq!(refused(call(&mut gate, "by the Owner", HEARD.as_str(), &made_up, home(), at(2_000))), crate::words::NO_SUCH_VERB);
    assert_eq!(refused(call(&mut gate, "by another pack", POKE.as_str(), &String::new(), home(), at(2_100))), crate::words::NO_SUCH_VERB);
    quiet_tick(&mut gate, 2_200);
    assert!(log(&gate).is_empty());
}

/// An entry that refuses loses no change: the cursor does not move, the job waits out its own back-off, and the
/// next try is handed the same change again, with what came since. A tick inside the back-off runs nothing.
#[test]
fn g2_a_refused_entry_is_tried_again_after_its_back_off_and_loses_no_change() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let mut gate = installed(&dir);
    note(&mut gate, &WRITE, "stone", 2_000);
    let report = gate.tick(at(2_100), TickBudget::default());
    assert_eq!(report.refused.iter().map(|r| r.word.as_str()).collect::<Vec<_>>(), ["ear.not_now"], "the entry's own refusal is in the report");
    assert!(log(&gate).is_empty());
    quiet_tick(&mut gate, 2_300);
    assert!(log(&gate).is_empty(), "inside the job's back-off nothing runs");
    // A second refusal in a row: the job is taken again after its back-off, and refused again.
    let second = 2_100 + core_decls::schedule::RETRY_FIRST_MS + 1_000;
    let report = gate.tick(at(second), TickBudget::default());
    assert_eq!(report.refused.iter().map(|r| r.word.as_str()).collect::<Vec<_>>(), ["ear.not_now"], "tried again after the back-off, refused again");
    note(&mut gate, &WRITE, "moss", second + 100);
    let third = second + 4 * core_decls::schedule::RETRY_FIRST_MS;
    quiet_tick(&mut gate, third);
    quiet_tick(&mut gate, third + 100);
    assert_eq!(log(&gate), [[told("Written", "stone", "readable"), told("Written", "moss", "readable")]], "the change it refused twice, then the one that came since");
}

/// What the entry writes itself to a kind its pack hears is not told back to it: told of "ping" it writes the note
/// "echo", and no later tick runs it for that note. The hearing ends; it does not feed itself.
#[test]
fn g2_what_the_entry_writes_itself_is_not_told_back_to_it() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let mut gate = installed(&dir);
    note(&mut gate, &WRITE, "ping", 2_000);
    for tick in 0..4 {
        quiet_tick(&mut gate, 2_100 + tick * 100);
    }
    assert!(gate.store.snapshot().get(&RowKey::new(NOTE, b"echo".to_vec())).is_some(), "the entry wrote its note");
    assert_eq!(log(&gate), [[told("Written", "ping", "readable")]], "and was not told of it");
    // Another act's write of the same row IS told: the pack's own verb, called by the Owner at the place the row
    // stands at (the vault's level, where the hearing was judged): an act judged elsewhere does not write over it.
    done(call(&mut gate, "write echo", WRITE.as_str(), &"echo".to_string(), vault_place(), at(3_000)));
    quiet_tick(&mut gate, 3_100);
    assert_eq!(log(&gate)[1..], [[told("Changed", "echo", "readable")]]);
}

fn memo(gate: &mut Gate, origin: &str, ms: u64) {
    let memo = PutRecordInput { kind: MEMO, text: format!("the memo {origin}"), fields: BTreeMap::new(), source: Source::UserStated, level: core_rows::scope::level::PRIVATE, written_from: Vec::new(), origin: origin.as_bytes().to_vec() };
    done(call(gate, origin, "memory.put_record", &memo, home(), at(ms)));
}

/// A pack installed later starts where it comes into force: a row of a kind it hears that was written before is
/// not told to it; the next one is.
#[test]
fn g2_a_pack_installed_later_is_not_told_what_was_written_before_it_came_into_force() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let mut gate = open(&dir, at(1_000));
    install(&mut gate, desk(), 1_100);
    quiet_tick(&mut gate, 1_150);
    memo(&mut gate, "early", 1_200);
    install(&mut gate, ear(), 1_300);
    quiet_tick(&mut gate, 1_350);
    quiet_tick(&mut gate, 1_360);
    memo(&mut gate, "late", 2_000);
    quiet_tick(&mut gate, 2_100);
    quiet_tick(&mut gate, 2_200);
    assert_eq!(log(&gate), [["Written desk.memo a record readable".to_string()]], "the later memo alone");
}

/// A pack switched off hears nothing, and catches up when it is on again: what was written meanwhile is told
/// then, once, in order.
#[test]
fn g2_a_pack_switched_off_hears_nothing_and_catches_up_when_it_is_on_again() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let mut gate = installed(&dir);
    note(&mut gate, &WRITE, "before", 2_000);
    quiet_tick(&mut gate, 2_100);
    done(call(&mut gate, "off", "pack.switch_off", &EAR, vault_place(), at(2_200)));
    quiet_tick(&mut gate, 2_250);
    memo(&mut gate, "while off 1", 2_300);
    memo(&mut gate, "while off 2", 2_301);
    for tick in 0..3 {
        quiet_tick(&mut gate, 2_400 + tick * 100);
    }
    assert_eq!(log(&gate).len(), 1, "switched off, it is told nothing");
    done(call(&mut gate, "on", "pack.switch_on", &EAR, vault_place(), at(3_000)));
    for tick in 0..3 {
        quiet_tick(&mut gate, 3_100 + tick * 100);
    }
    let line = "Written desk.memo a record readable".to_string();
    assert_eq!(log(&gate)[1..], [[line.clone(), line]], "on again, it is told what it missed, once");
}

/// An entry that hears and reaches a guarded effect is not run and not held: a change is told with no ask. The
/// tick's report says so with the door's word, no ask is opened, and the entry wrote nothing.
#[test]
fn g2_an_entry_that_hears_and_reaches_a_guarded_effect_is_neither_run_nor_held() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let mut gate = open(&dir, at(1_000));
    install(&mut gate, horn(), 1_100);
    quiet_tick(&mut gate, 1_150);
    quiet_tick(&mut gate, 1_160);
    done(call(&mut gate, "a horn note", "horn.write", &"toot".to_string(), home(), at(2_000)));
    let asks = |gate: &Gate| gate.store.snapshot().scan(&core_checkin::TABLE_ASK, b"").len();
    let asks_before = asks(&gate);
    let report = gate.tick(at(2_100), TickBudget::default());
    assert!(report.refused.iter().any(|r| r.word == crate::call::words::HEARING_ENTRY_GUARDED), "{:?}", report.refused);
    assert_eq!(asks(&gate), asks_before, "no ask is opened for it");
    assert!(gate.store.snapshot().get(&RowKey::new(Name::new("horn.note"), b"the entry ran".to_vec())).is_none(), "the entry did not run");
}

/// A stop right after the entry's commit, before its try is closed: the cursor moved with that commit, so after
/// the reopen nothing is told a second time; and the job is not lost with the try that was cut short: the next
/// change is told, once, when the job is taken again.
#[test]
fn g2_a_stop_right_after_the_entrys_commit_tells_nothing_twice_and_the_job_goes_on() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let mut gate = installed(&dir);
    note(&mut gate, &WRITE, "before the stop", 2_000);
    crate::tick::tick_until(&mut gate, at(2_100), crate::tick::CORE_JOBS, b"act");
    assert_eq!(log(&gate), [[told("Written", "before the stop", "readable")]], "the entry's commit landed before the stop");
    drop(gate);
    let mut gate = open(&dir, at(3_000));
    for tick in 0..3 {
        gate.tick(at(3_100 + tick * 100), TickBudget::default());
    }
    assert_eq!(log(&gate).len(), 1, "after the reopen the change is not told again");
    note(&mut gate, &WRITE, "after the stop", 4_000);
    // The try that was cut short is recovered by Run's own rules; the ticks span its lease and the job's back-off.
    for ms in [4_100, 4_200, 70_000, 140_000, 300_000, 1_000_000, 2_000_000] {
        gate.tick(at(ms), TickBudget::default());
    }
    assert_eq!(log(&gate)[1..], [[told("Written", "after the stop", "readable")]], "the job goes on: {:?}", log(&gate));
}

/// A row Memory keeps that the pack's own Grant does not show is not told: the Owner writes a memo and a SEALED
/// memo of a kind the pack hears. The pack is told of the first and never of the sealed one.
#[test]
fn g2_a_sealed_row_of_a_heard_kind_is_not_told() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let mut gate = installed(&dir);
    let sealed = PutRecordInput { kind: MEMO, text: "for the Owner alone".into(), fields: BTreeMap::new(), source: Source::UserStated, level: core_rows::scope::level::SEALED, written_from: Vec::new(), origin: b"sealed".to_vec() };
    done(call(&mut gate, "a sealed memo", "memory.put_record", &sealed, home(), at(2_000)));
    memo(&mut gate, "open", 2_001);
    for tick in 0..3 {
        quiet_tick(&mut gate, 2_100 + tick * 100);
    }
    assert_eq!(log(&gate), [["Written desk.memo a record readable".to_string()]], "one line: the memo the pack may read");
}

/// A pack switched off between the claim of its job and the run is not run: the process stops right after the
/// claim, the Owner switches the pack off, and no later tick runs the entry. Switched on again it is told once.
#[test]
fn g2_a_pack_switched_off_between_the_claim_and_the_run_is_not_run() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let mut gate = installed(&dir);
    note(&mut gate, &WRITE, "claimed", 2_000);
    crate::tick::tick_until(&mut gate, at(2_100), crate::tick::CORE_JOBS, b"claim");
    assert!(log(&gate).is_empty(), "claimed and not yet run");
    done(call(&mut gate, "off", "pack.switch_off", &EAR, vault_place(), at(2_200)));
    for ms in [2_300, 2_400, 70_000, 200_000] {
        gate.tick(at(ms), TickBudget::default());
    }
    assert!(log(&gate).is_empty(), "switched off, the claimed entry is not run: {:?}", log(&gate));
    done(call(&mut gate, "on", "pack.switch_on", &EAR, vault_place(), at(300_000)));
    for ms in [300_100, 300_200, 400_000, 1_000_000, 2_000_000] {
        gate.tick(at(ms), TickBudget::default());
    }
    assert_eq!(log(&gate), [[told("Written", "claimed", "readable")]], "on again, the change is told once");
}
