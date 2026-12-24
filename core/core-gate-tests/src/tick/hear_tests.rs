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
use crate::types::{Ports, Times};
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

fn memo(gate: &mut Gate, origin: &str, ms: u64) {
    let memo = PutRecordInput {
        kind: MEMO,
        text: format!("the memo {origin}"),
        fields: BTreeMap::new(),
        source: Source::UserStated,
        level: core_rows::scope::level::PRIVATE,
        written_from: Vec::new(),
        origin: origin.as_bytes().to_vec(),
        occurred: None,
    };
    done(call(gate, origin, "memory.put_record", &memo, home(), at(ms)));
}

// Loss: the pack's entry receives the key and kind of a row it may not read, and can log them out.
#[test]
fn a_row_the_pack_may_not_read_is_not_told() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let mut gate = installed(&dir);
    done(call(&mut gate, "a slip", FILE.as_str(), &"hidden from ear".to_string(), home(), at(2_000)));
    quiet_tick(&mut gate, 2_100);
    quiet_tick(&mut gate, 2_200);
    assert!(log(&gate).is_empty(), "the change of desk's own row was not told: {:?}", log(&gate));
}

// Loss: a hearing armed at a moment that served one already is refused at every tick, and the pack hears nothing more.
#[test]
fn two_changes_heard_at_one_moment_are_both_told() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let mut gate = installed(&dir);
    // The clock stands still between the two: the second hearing waits for the moment after the first one's.
    for text in ["one", "two"] {
        note(&mut gate, &WRITE, text, 2_000);
        quiet_tick(&mut gate, 2_000);
    }
    quiet_tick(&mut gate, 2_001);
    assert_eq!(log(&gate), ["one", "two"].map(|text| vec![told("Written", text, "readable")]));
}
