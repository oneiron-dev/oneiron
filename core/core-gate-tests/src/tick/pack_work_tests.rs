//! Need G4, the doors of "work of a pack's own, with its try": each through a rooted vault in a temporary folder,
//! by `open`, `call` and `tick` only. The pack is installed by `pack.install` and brought into force by the
//! tick's own test run; its Grant comes with the install. Nothing here writes a row or makes a try by hand; a
//! test reads Run's rows to check what was recorded.
//!
//! The pack `mill` declares two kinds of work. `mill.grind` may be taken again, also after its entry refuses
//! with `mill.jammed`; `mill.press` is not taken again without a person (the design's default). Each entry writes
//! one line of `mill.flour` for a try that lands: the work's key, the try's number, what the try before left,
//! and whether the act is the pack's own. `barn` is a second pack that tries to enqueue the mill's kind.

use crate::g1::{at, call, call_framed, done};
use crate::open::{OpenArgs, Start, StoreAt, vault_place};
use crate::tick::TickBudget;
use crate::types::{CallAnswer, Ports, Times};
use crate::{Gate};
use core_base::fingerprint::{Id, Purpose};
use core_base::register::{Name, Refusal};
use core_decls::grant::powers;
use core_pack_api::{ActContext, ActInput, Answer, BodyForm, Callers, CompiledBody, CoreCalls, Declaration, EffectDecl, HookOutcome, HookPoint, NextMove, Pin, Undo, VerbDecl, Version, WorkDecl, WorkTry};
use core_rows::scope::Place;
use core_rows::store::{Batch, Draft, KindDecl, RowKey, Shape, View};
use core_run::{ClosedAs, EndHow};
use core_secret::Keystore;
use std::sync::Arc;

const MILL: Name = Name::new("mill");
const FLOUR: Name = Name::new("mill.flour");
const ORDER: Name = Name::new("mill.order");
const PEEK: Name = Name::new("mill.peek");
pub(crate) const GRIND: Name = Name::new("mill.grind");
const PRESS: Name = Name::new("mill.press");
const JAMMED: Name = Name::new("mill.jammed");
const SPOILED: Name = Name::new("mill.spoiled");
const FORM: Name = Name::new("mill.form");
const BARN: Name = Name::new("barn");
const BARN_ORDER: Name = Name::new("barn.order");

fn home() -> Place {
    Place::whole_world(Id::of(Purpose::new("test.gate.pack_work"), &[b"home world"]))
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

pub(crate) fn mill() -> Declaration {
    let mut d = pack(MILL, &[FLOUR], &[ORDER]);
    d.verbs.push(VerbDecl::read(PEEK, FORM, FORM));
    // The entry of each kind: the verb of the kind's name, which only the core calls, under a power the pack asks for itself.
    for kind in [GRIND, PRESS] {
        let entry = VerbDecl::write(kind.clone(), FORM, FORM, core_checkin::classes::STANDING_GRANT_WORK, Undo::Unstated, &[Name::new("mill.keep")]);
        d.grant_asked.powers.insert(entry.power.clone());
        d.verbs.push(VerbDecl { callers: Callers::CoreOnly, ..entry });
    }
    d.work = vec![WorkDecl::new(GRIND).may_be_taken_again(&[JAMMED]), WorkDecl::new(PRESS)];
    d
}

fn barn() -> Declaration {
    pack(BARN, &[], &[BARN_ORDER])
}

/// What the tests order: the kind, the work's key and its bytes.
type Order = (String, String, String);

fn ordered(input: &[u8]) -> Result<Order, Refusal> {
    let bad = || Refusal::new(Name::new("mill.bad_input"), "no order");
    let frame: ActInput = postcard::from_bytes(input).map_err(|_| bad())?;
    postcard::from_bytes(&frame.args).map_err(|_| bad())
}

pub(crate) struct MillBody;

impl CompiledBody for MillBody {
    fn pin(&self) -> Pin {
        mill().pin()
    }
    fn call(&self, name: &Name, cx: &ActContext, _view: &dyn View, input: &[u8], _core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        if name == &ORDER || name == &PEEK {
            let (kind, key, bytes) = ordered(input)?;
            return Ok(Answer::default().enqueuing(Name::parse(&kind).map_err(|_| Refusal::new(Name::new("mill.bad_input"), "no kind"))?, key.as_bytes(), bytes.into_bytes()));
        }
        // The entry of a kind of work: one try.
        let handed = WorkTry::read(input)?;
        let (key, what) = (String::from_utf8_lossy(&handed.key).to_string(), String::from_utf8_lossy(&handed.bytes).to_string());
        let left = handed.left.as_deref().map(|left| String::from_utf8_lossy(left).to_string());
        let line = format!("{key} try {} left={left:?} own={}", handed.number, cx.is_own_act_of(&MILL));
        let landed = Answer { batch: Batch::new().put(Draft::of(RowKey::new(FLOUR, format!("{key}-{}", handed.number).into_bytes()), FLOUR, cx.place, &line)), ..Answer::default() };
        match (what.as_str(), handed.number) {
            // The first try asks for another and leaves a word for it; the second refuses; the third is done.
            ("twice", 1) => Ok(landed.then(NextMove::TryAgainAfter { after_ms: 1_000, left: b"half ground".to_vec() })),
            ("twice", 2) => Err(Refusal::new(JAMMED, "the stone jammed")),
            // A first try that leaves its next a string with the shape of a key (need SKILL-N4).
            ("leave a key", 1) => Ok(landed.then(NextMove::TryAgainAfter { after_ms: 1_000, left: format!("AKIA{}", "Q".repeat(16)).into_bytes() })),
            ("give up", _) => Ok(landed.then(NextMove::GiveUp { word: SPOILED })),
            _ => Ok(landed),
        }
    }
    fn hook(&self, _: &Name, _: &ActContext, _: &dyn View, _: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

struct BarnBody;

impl CompiledBody for BarnBody {
    fn pin(&self) -> Pin {
        barn().pin()
    }
    /// Enqueues a kind of work that ANOTHER pack declared.
    fn call(&self, _: &Name, _: &ActContext, _: &dyn View, _: &[u8], _core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        Ok(Answer::default().enqueuing(GRIND, b"stolen", b"plain".to_vec()))
    }
    fn hook(&self, _: &Name, _: &ActContext, _: &dyn View, _: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

fn open(dir: &tempfile::TempDir, t: Times) -> Gate {
    let args = OpenArgs {
        store: StoreAt::Folder(dir.path().join("vault")),
        keystore: Keystore::open(&dir.path().join("keys")).expect("the keystore opens"),
        compiled: vec![mill(), barn()],
        bodies: vec![Arc::new(MillBody), Arc::new(BarnBody)],
        ports: Ports::default(),
        start: Start::OwnersKey,
        first_person: "Ann".to_string(),
        times: t,
    };
    let gate = Gate::open(args).unwrap_or_else(|r| panic!("the vault opens: {r}"));
    assert!(gate.folded.rooted, "the vault is rooted");
    gate
}

pub(crate) fn installed(dir: &tempfile::TempDir) -> Gate {
    let mut gate = open(dir, at(1_000));
    for (n, decl) in [mill(), barn()].into_iter().enumerate() {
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

pub(crate) fn order(gate: &mut Gate, id: &str, kind: &Name, key: &str, bytes: &str, ms: u64) -> CallAnswer {
    call(gate, id, ORDER.as_str(), &(kind.to_string(), key.to_string(), bytes.to_string()), home(), at(ms))
}

/// The lines the entries wrote, one for each try that landed, in key order.
pub(crate) fn flour(gate: &Gate) -> Vec<String> {
    gate.store.snapshot().scan(&FLOUR, b"").into_iter().filter_map(|(_, row)| row.read::<String>()).collect()
}

pub(crate) fn queued(gate: &Gate) -> usize {
    core_run::pack_work_queued(&gate.store.snapshot()).len()
}

/// The ends of the tries Run recorded for the work of `kind` under `key`, by the try's number.
pub(crate) fn tries(gate: &Gate, kind: &Name, key: &str) -> Vec<(u32, Option<ClosedAs>)> {
    let view = gate.store.snapshot();
    let work = core_run::pack_work_id(&MILL, kind, key.as_bytes());
    let try_of = |(key, _): (Vec<u8>, core_rows::store::Row)| core_run::read_try(&view, core_run::TryId(Id::from_stored(&key)?));
    let mut all: Vec<(u32, Option<ClosedAs>)> = view.scan(&core_run::TABLE_TRY, b"").into_iter().filter_map(try_of).filter(|tr| tr.work() == work).map(|tr| (tr.number(), tr.closed_as().cloned())).collect();
    all.sort_by_key(|(number, _)| *number);
    all
}

fn failed(cause: Name) -> Option<ClosedAs> {
    Some(ClosedAs::Ended(EndHow::Failed { cause }))
}
