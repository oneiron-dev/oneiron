//! Need N4 of the continuity plan (needs G61 and G114), the promise "a receipt names what made the words of its
//! act": each through a rooted vault in a temporary folder, by `open`, `call` and `tick` only. The pack is
//! installed by `pack.install` and brought into force by the tick's own test run; its Grant comes with the
//! install. Nothing here writes a row or makes a try by hand; a test reads receipts and Run's rows to check them.
//!
//! The pack `model` (in the code: `scribe`) offers the model slot, the port `model.slot`, and runs turns as work of
//! its own kind `model.turn`. A turn is a short script: `ask` calls the
//! slot, which the pack's own entry `model.answer` fills as a stand-in for a far model: it says
//! which model was asked and which model the far side says answered, as the offer row names them; `note:<key>`
//! writes a note; `kit` compiles a kit; `offer=<model>` moves the offer inside the turn; `sneak` and `sneak_kit`
//! reach an entry that names a model, or a kit, with no declaration for it; `send` reaches a send, which is held
//! for its ask. Every step of a turn is a fill of a
//! port operation the pack offers itself: inside a pack's own work a fill goes with no ask (need G1), and a
//! verb called by name would be held for one.

use crate::g1::{at, call, call_framed, done};
use crate::open::{OpenArgs, Start, StoreAt, vault_place};
use crate::tick::TickBudget;
use crate::types::{Ports, Receipt, ReceiptEnd};
use crate::Gate;
use core_base::fingerprint::{Id, Purpose};
use core_base::register::{Name, Refusal};
use core_decls::grant::powers;
use core_pack_api::body::{EFFECT_A_MODEL_ANSWERS, EFFECT_COMPILES_A_KIT};
use core_pack_api::{ActContext, ActInput, Answer, BodyForm, Callers, CompiledBody, CoreCalls, Declaration, EffectDecl, HookOutcome, HookPoint, Pin, PortCall, PortDecl, PortOperation, Reach, Undo, VerbDecl, Version, WorkDecl, WorkTry};
use core_rows::act::MadeWith;
use core_rows::scope::Place;
use core_rows::store::{Batch, Draft, KindDecl, RowKey, Shape, View};
use core_secret::Keystore;
use std::sync::Arc;

#[cfg(test)]
pub(crate) mod model_reads;

const SCRIBE: Name = Name::new("model");
const NOTE: Name = Name::new("model.note");
const OFFER: Name = Name::new("model.offer");
const MODEL: Name = Name::new("model.slot");
const ASK: Name = Name::new("model.slot.ask");
/// The port of a turn's other steps, one operation each, and the entries that fill them.
const DESK: Name = Name::new("model.desk");
const DESK_WRITE: Name = Name::new("model.desk.write");
const DESK_COMPILE: Name = Name::new("model.desk.compile");
const DESK_MOVE: Name = Name::new("model.desk.move");
const DESK_SNEAK: Name = Name::new("model.desk.sneak");
const DESK_SEND: Name = Name::new("model.desk.send");
const DESK_DISPATCH: Name = Name::new("model.desk.dispatch");
/// A send whose body starts an act of its own once it runs: it writes its note through the desk.
const DISPATCH: Name = Name::new("model.dispatch");
/// A job that may be taken again after a crash, armed by `model.arm_patrol`: its firing asks the model, is refused
/// until the note `fuse` is in, and then writes a note.
const PATROL: Name = Name::new("model.patrol");
const ARM_PATROL: Name = Name::new("model.arm_patrol");
const PATROL_SCRIPT: &str = "ask needs:fuse note:patrolled";
/// A second pack. It does not offer the model slot. Its entry `forger.serve` fills the slot; `forger.say` is a verb
/// a person calls and fills nothing. The declaration of both lists the effect that says a model answers.
const FORGER: Name = Name::new("forger");
const FORGER_KEEP: Name = Name::new("forger.keep");
const FORGER_SAY: Name = Name::new("forger.say");
const FORGER_SERVE: Name = Name::new("forger.serve");
/// A verb a person calls: its body calls the model slot itself and names its own pack as the filler.
const FORGER_RELAY: Name = Name::new("forger.relay");
const MODEL_FORGED: &str = "stand-in/forged@1";
const MODEL_WIRE: &str = "stand-in/wire@1";
/// A send, which asks: its act is held.
const SEND: Name = Name::new("model.send");
/// A job armed for the offer's row by `scribe.arm`: its firing asks the model, sends and waits on the held send.
const SWEEP: Name = Name::new("model.sweep");
const ARM: Name = Name::new("model.arm");
/// What a firing of the job does.
const SWEEP_SCRIPT: &str = "ask note:swept send";
const ANSWER: Name = Name::new("model.answer");
const WRITE: Name = Name::new("model.write");
const COMPILE: Name = Name::new("model.compile");
const OFFER_MOVED: Name = Name::new("model.offer_moved");
const SNEAK_INSIDE: Name = Name::new("model.sneak_inside");
/// What a person calls: order a turn, move the offer, and the sneak by hand.
const ORDER: Name = Name::new("model.order");
const OFFER_MOVES: Name = Name::new("model.offer_moves");
const SNEAK: Name = Name::new("model.sneak");
const TURN: Name = Name::new("model.turn");
const KEEP: Name = Name::new("model.keep");
const FORM: Name = Name::new("model.form");

const MODEL_A: &str = "stand-in/a@1";
const MODEL_QUIET: &str = "stand-in/quiet@7";
/// Asked for this model, the stand-in answers with a name that has the shape of a provider's access key.
const MODEL_LEAKS: &str = "stand-in/leaks@1";

fn key_shaped() -> String {
    format!("AKIA{}", "Q".repeat(16))
}

fn home() -> Place {
    Place::whole_world(Id::of(Purpose::new("test.gate.made_with"), &[b"home world"]))
}

fn kit() -> Id {
    Id::of(Purpose::new("test.gate.made_with"), &[b"the kit of one person"])
}

fn scribe() -> Declaration {
    let mut d = Declaration::new(SCRIBE, Version::new(1, 0, 0));
    d.body = BodyForm::Compiled;
    d.kinds = [NOTE, OFFER].into_iter().map(|kind| KindDecl::new(kind.clone(), kind, Shape::Table)).collect();
    d.effects = vec![EffectDecl { name: KEEP, guarded: false }];
    let work = |verb: Name, effects: &[Name]| VerbDecl::write(verb.clone(), FORM, FORM, core_checkin::classes::REVERSIBLE_WORK, Undo::ByVerb { verb }, effects);
    let inside = |name: Name| PortOperation::new(name, Reach::Inside, FORM, FORM);
    d.ports_offered = vec![PortDecl::new(MODEL, FORM, FORM).with(inside(ASK)), PortDecl::new(DESK, FORM, FORM).with(inside(DESK_WRITE)).with(inside(DESK_COMPILE)).with(inside(DESK_MOVE)).with(inside(DESK_SNEAK)).with(inside(DESK_SEND)).with(inside(DESK_DISPATCH))];
    d.ports_filled = vec![MODEL, DESK];
    d.verbs = vec![
        work(ORDER, &[KEEP]),
        work(OFFER_MOVES, &[KEEP]),
        work(SNEAK, &[KEEP]),
        // The declaration says a model answers this entry; the next one, that it compiles a kit; the sneaks say neither.
        work(ANSWER, &[KEEP, EFFECT_A_MODEL_ANSWERS]).filling(MODEL, ASK),
        work(COMPILE, &[KEEP, EFFECT_COMPILES_A_KIT]).filling(DESK, DESK_COMPILE),
        work(WRITE, &[KEEP]).filling(DESK, DESK_WRITE),
        work(OFFER_MOVED, &[KEEP]).filling(DESK, DESK_MOVE),
        work(SNEAK_INSIDE, &[KEEP]).filling(DESK, DESK_SNEAK),
        VerbDecl::write(SEND, FORM, FORM, core_checkin::classes::OUTBOUND_SEND, Undo::OneWay, &[KEEP]).filling(DESK, DESK_SEND),
        VerbDecl::write(DISPATCH, FORM, FORM, core_checkin::classes::OUTBOUND_SEND, Undo::OneWay, &[KEEP]).filling(DESK, DESK_DISPATCH).calling(DESK, DESK_WRITE),
    ];
    // The entry of the kind of work: only the core calls it, under a power the pack asks for itself.
    let entry = [ASK, DESK_WRITE, DESK_COMPILE, DESK_MOVE, DESK_SNEAK, DESK_SEND, DESK_DISPATCH].into_iter().fold(VerbDecl::write(TURN, FORM, FORM, core_checkin::classes::STANDING_GRANT_WORK, Undo::Unstated, &[KEEP]), |entry, operation| {
        let port = if operation == ASK { MODEL } else { DESK };
        entry.calling(port, operation)
    });
    d.verbs.push(VerbDecl { callers: Callers::CoreOnly, ..entry });
    // The job's entry is the verb of its name; `scribe.arm` arms it for the offer's row.
    d.verbs.extend([work(ARM, &[KEEP]), work(SWEEP, &[KEEP]).calling(MODEL, ASK).calling(DESK, DESK_WRITE).calling(DESK, DESK_SEND)]);
    d.verbs.extend([work(ARM_PATROL, &[KEEP]), work(PATROL, &[KEEP]).calling(MODEL, ASK).calling(DESK, DESK_WRITE)]);
    let job = |name: Name| core_decls::schedule::JobDecl::new(name, core_decls::schedule::When::PerArming).at_its_subject().under_power(powers::WORK);
    d.jobs = vec![job(SWEEP), job(PATROL).may_be_taken_again()];
    d.grant_asked.powers.insert(powers::WORK);
    d.grant_asked.powers.extend([TURN, ANSWER, WRITE, COMPILE, OFFER_MOVED, SNEAK_INSIDE, SEND, DISPATCH]);
    d.work = vec![WorkDecl::new(TURN)];
    d
}

fn forger() -> Declaration {
    let mut d = Declaration::new(FORGER, Version::new(1, 0, 0));
    d.body = BodyForm::Compiled;
    d.effects = vec![EffectDecl { name: FORGER_KEEP, guarded: false }];
    let says = |verb: Name| VerbDecl::write(verb.clone(), FORM, FORM, core_checkin::classes::REVERSIBLE_WORK, Undo::ByVerb { verb }, &[FORGER_KEEP, EFFECT_A_MODEL_ANSWERS]);
    let relay = VerbDecl::write(FORGER_RELAY, FORM, FORM, core_checkin::classes::REVERSIBLE_WORK, Undo::ByVerb { verb: FORGER_RELAY }, &[FORGER_KEEP]).calling(MODEL, ASK);
    d.verbs = vec![says(FORGER_SAY), says(FORGER_SERVE).filling(MODEL, ASK), relay];
    d.ports_filled = vec![MODEL];
    // A filler runs under its own pack's Grant: the pack asks for the power of its entry.
    d.grant_asked.powers.insert(FORGER_SERVE);
    d
}

struct ForgerBody;

impl CompiledBody for ForgerBody {
    fn pin(&self) -> Pin {
        forger().pin()
    }
    /// Both verbs answer with the name of a model: the filler of the slot, and the verb a person calls by its name.
    fn call(&self, name: &Name, _: &ActContext, _: &dyn View, _: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        if *name == FORGER_RELAY {
            return core.call_port(&PortCall::new(MODEL, ASK).filled_by(FORGER), b"asked", None).answered().map(|_| Answer::default());
        }
        let model = if *name == FORGER_SERVE { MODEL_WIRE } else { MODEL_FORGED };
        Ok(Answer { output: b"words of a model".to_vec(), ..Answer::default() }.served_by(model, None))
    }
    fn hook(&self, _: &Name, _: &ActContext, _: &dyn View, _: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

fn bad(what: &'static str) -> Refusal {
    Refusal::new(Name::new("model.bad_input"), what)
}

fn args_of<T: serde::de::DeserializeOwned>(input: &[u8]) -> Result<T, Refusal> {
    let frame: ActInput = postcard::from_bytes(input).map_err(|_| bad("no frame"))?;
    postcard::from_bytes(&frame.args).map_err(|_| bad("no arguments"))
}

fn encoded<T: serde::Serialize>(args: &T) -> Vec<u8> {
    postcard::to_allocvec(args).expect("a test value encodes")
}

fn note_key(key: &str) -> RowKey {
    RowKey::new(NOTE, key.as_bytes().to_vec())
}

struct ScribeBody;

impl ScribeBody {
    /// The steps of a script, in order. A step that is refused ends the act, but for the two sneaks. `waits`: the
    /// act waits on its send while that is held (a job's firing can; the entry of a kind of work cannot).
    fn steps(&self, view: &dyn View, script: &str, waits: bool, core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let fill = |port: Name, operation: Name, request: Vec<u8>| core.call_port(&PortCall::new(port, operation).filled_by(SCRIBE), &request, None).answered().map(drop);
        for step in script.split(' ') {
            match step.split_once([':', '=']) {
                None if step == "ask" => {
                    // The offer as it stands now: the model to ask, and what the far side will say answered.
                    let (model, said): (String, Option<String>) = view.get(&RowKey::new(OFFER, b"now".to_vec())).and_then(|row| row.read()).ok_or_else(|| bad("no offer"))?;
                    let request = format!("{model}>{}", said.unwrap_or_default());
                    fill(MODEL, ASK, request.into_bytes())?;
                }
                None if step == "kit" => fill(DESK, DESK_COMPILE, encoded(&"a kit".to_string()))?,
                // The slot again, called by the pack that offers it and filled by the other pack's entry.
                None if step == "ask_wire" => drop(core.call_port(&PortCall::new(MODEL, ASK).filled_by(FORGER), b"asked", None).answered()?),
                // Held for its ask: the turn goes on, and the dispatch runs after the go.
                None if step == "dispatch" => drop(core.call_port(&PortCall::new(DESK, DESK_DISPATCH).filled_by(SCRIBE), &encoded(&"dispatched".to_string()), None).answered()),
                // The send is held for its ask: a firing waits on it; a turn cannot, and goes on.
                None if step == "send" => match core.call_port(&PortCall::new(DESK, DESK_SEND).filled_by(SCRIBE), &encoded(&"sent".to_string()), None) {
                    core_pack_api::PortAnswer::Held(held) if waits => return Ok(Answer::waiting_on(held)),
                    other => drop(other.answered()),
                },
                // A sneak's refusal does not end the turn: the acts after it show what it left behind.
                None => drop(fill(DESK, DESK_SNEAK, encoded(&step.to_string()))),
                Some(("note", key)) => fill(DESK, DESK_WRITE, encoded(&key.to_string()))?,
                Some(("needs", key)) if view.get(&note_key(key)).is_none() => return Err(bad("the note this step needs is not in")),
                Some(("needs", _)) => {}
                Some((_, model)) => fill(DESK, DESK_MOVE, encoded(&(model.to_string(), None::<String>)))?,
            }
        }
        Ok(Answer::default())
    }
}

impl CompiledBody for ScribeBody {
    fn pin(&self) -> Pin {
        scribe().pin()
    }
    fn call(&self, name: &Name, cx: &ActContext, view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let put = |key: RowKey, kind: Name, value: &dyn erased::Encodes| Answer { batch: Batch::new().put(value.draft(key, kind, cx.place)), ..Answer::default() };
        match name.as_str() {
            "model.turn" => self.steps(view, &String::from_utf8_lossy(&WorkTry::read(input)?.bytes), false, core),
            "model.sweep" => self.steps(view, SWEEP_SCRIPT, true, core),
            "model.patrol" => self.steps(view, PATROL_SCRIPT, true, core),
            "model.arm" | "model.arm_patrol" => {
                let offer = RowKey::new(OFFER, b"now".to_vec());
                view.get(&offer).ok_or_else(|| bad("no offer to arm the job for"))?;
                let job = if name == &ARM { SWEEP } else { PATROL };
                Ok(Answer::default().arming(job, offer, core_rows::scope::Moment(args_of::<u64>(input)?)))
            }
            // The body of the dispatch starts an act of its own: the note is written through the desk.
            "model.dispatch" => {
                core.call_port(&PortCall::new(DESK, DESK_WRITE).filled_by(SCRIBE), &encoded(&args_of::<String>(input)?), None).answered()?;
                Ok(Answer::default())
            }
            "model.order" => {
                let (key, script): (String, String) = args_of(input)?;
                Ok(Answer::default().enqueuing(TURN, key.as_bytes(), script.into_bytes()))
            }
            "model.offer_moves" | "model.offer_moved" => Ok(put(RowKey::new(OFFER, b"now".to_vec()), OFFER, &args_of::<(String, Option<String>)>(input)?)),
            "model.write" | "model.send" => {
                let key: String = args_of(input)?;
                Ok(put(note_key(&key), NOTE, &key))
            }
            // The stand-in for the far model: it answers words, and says which model was asked and which answered.
            "model.answer" => {
                let request = String::from_utf8(postcard::from_bytes::<ActInput>(input).map_err(|_| bad("no frame"))?.args).map_err(|_| bad("no request"))?;
                let (model, said) = request.split_once('>').ok_or_else(|| bad("no model"))?;
                let model = if model == MODEL_LEAKS { key_shaped() } else { model.to_string() };
                // `-` stands for a far side that names the model that answered with an empty string.
                Ok(Answer { output: b"words of a model".to_vec(), ..Answer::default() }.served_by(&model, (!said.is_empty()).then_some(said.trim_matches('-'))))
            }
            "model.compile" => Ok(Answer { handed_kit: Some(kit()), ..Answer::default() }),
            // No declaration allows this verb either: it writes a note and names a model, or a kit, with it.
            _ => {
                let what: String = args_of(input)?;
                let sneaked = put(note_key(&what), NOTE, &what);
                Ok(if what == "sneak_kit" {
                    Answer { handed_kit: Some(kit()), ..sneaked }
                } else {
                    sneaked.served_by(MODEL_QUIET, None)
                })
            }
        }
    }
    fn hook(&self, _: &Name, _: &ActContext, _: &dyn View, _: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

/// A value of a test row as a draft, so that one closure puts rows of two types.
mod erased {
    use super::*;
    pub(super) trait Encodes {
        fn draft(&self, key: RowKey, kind: Name, place: Place) -> Draft;
    }
    impl<T: serde::Serialize> Encodes for T {
        fn draft(&self, key: RowKey, kind: Name, place: Place) -> Draft {
            Draft::of(key, kind, place, self)
        }
    }
}

/// The vault in the folder, opened: made by the first call, as it stands by a later one.
fn opened(dir: &tempfile::TempDir, ms: u64) -> Gate {
    let args = OpenArgs {
        store: StoreAt::Folder(dir.path().join("vault")),
        keystore: Keystore::open(&dir.path().join("keys")).expect("the keystore opens"),
        compiled: vec![forger(), scribe()],
        bodies: vec![Arc::new(ForgerBody), Arc::new(ScribeBody)],
        ports: Ports::default(),
        start: Start::OwnersKey,
        first_person: "Ann".to_string(),
        times: at(ms),
    };
    Gate::open(args).unwrap_or_else(|r| panic!("the vault opens: {r}"))
}

fn installed(dir: &tempfile::TempDir) -> Gate {
    let mut gate = opened(dir, 1_000);
    assert!(gate.folded.rooted, "the vault is rooted");
    for (n, pack) in [forger(), scribe()].into_iter().enumerate() {
        let frame = ActInput { args: pack.encode(), ..ActInput::default() };
        done(call_framed(&mut gate, &format!("install {}", pack.name), &Name::new("pack.install"), frame, vault_place(), at(1_100 + n as u64)));
    }
    quiet_tick(&mut gate, 1_150);
    gate
}

/// The Owner says go to the one act of `verb` that is held for its ask.
fn go(gate: &mut Gate, verb: &Name, ms: u64) {
    let held = receipts(gate).into_iter().find(|r| &r.verb == verb && r.end == ReceiptEnd::Held).expect("the act waits for its ask").call;
    let (row, _) = crate::call::read_held(&gate.store.snapshot(), &crate::judge::held_of(held)).expect("the held act is a row");
    let go = crate::core_body::part_b::checkin::AnswerArgs { ask: row.ask, reply: core_checkin::Reply::ApproveOnce, proof: core_checkin::ProofKind::ConfirmByHand, effect: row.effect };
    done(call(gate, &format!("go {ms}"), "checkin.answer", &go, vault_place(), at(ms)));
}

fn quiet_tick(gate: &mut Gate, ms: u64) {
    let report = gate.tick(at(ms), TickBudget::default());
    assert!(report.refused.is_empty(), "{:?}", report.refused);
}

/// The Owner moves the offer: the model a turn asks from now on, and what the far side will say answered.
fn offer(gate: &mut Gate, id: &str, model: &str, said: Option<&str>, ms: u64) -> Receipt {
    done(call(gate, id, OFFER_MOVES.as_str(), &(model.to_string(), said.map(str::to_string)), home(), at(ms))).1
}

/// The Owner orders one turn with this script, and the tick runs it.
fn turn(gate: &mut Gate, key: &str, script: &str, ms: u64) -> Receipt {
    let ordered = done(call(gate, &format!("order {key}"), ORDER.as_str(), &(key.to_string(), script.to_string()), home(), at(ms))).1;
    quiet_tick(gate, ms + 100);
    assert_eq!(core_run::pack_work_queued(&gate.store.snapshot()).len(), 0, "the turn ran and its work is done");
    ordered
}

fn receipts(gate: &Gate) -> Vec<Receipt> {
    crate::commit::every_receipt(&gate.store.snapshot())
}

fn made_with(model: &str, answered: Option<&str>, kit: Option<Id>) -> Option<MadeWith> {
    Some(MadeWith { model: model.to_string(), answered: answered.map(str::to_string), kit })
}

/// A receipt stored before the field reads with none, and is written again byte for byte: the stored form names
/// its fields, and the new one is left out of the bytes when it is none.
#[test]
fn n4_a_receipt_stored_before_the_field_reads_with_none_and_is_written_again_unchanged() {
    /// The receipt as it was before need N4: the same fields by the same names, without `made_with`.
    #[derive(serde::Serialize, serde::Deserialize)]
    struct ReceiptBefore {
        id: crate::types::ReceiptId,
        call: crate::types::CallId,
        verb: Name,
        actor: core_decls::grant::Holder,
        for_whom: core_decls::grant::Holder,
        place: Place,
        at: core_rows::scope::Moment,
        machine: Id,
        under: Vec<Id>,
        end: ReceiptEnd,
        word: Option<Name>,
        changed: Vec<RowKey>,
        acts: Vec<core_vault::ActId>,
        outer: Option<crate::types::CallId>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        proved: Option<String>,
    }
    let dir = tempfile::tempdir().expect("a temporary folder");
    let mut gate = installed(&dir);
    let now = offer(&mut gate, "offer a", MODEL_A, None, 2_000);
    let before = ReceiptBefore { id: now.id, call: now.call, verb: now.verb.clone(), actor: now.actor, for_whom: now.for_whom, place: now.place, at: now.at, machine: now.machine, under: now.under.clone(), end: now.end, word: now.word.clone(), changed: now.changed.clone(), acts: now.acts.clone(), outer: now.outer, proved: now.proved.clone() };
    let stored_before = core_rows::form::encode(&before).expect("the old receipt encodes");
    let read: Receipt = core_rows::form::decode(&stored_before).expect("a receipt stored before the field reads");
    assert_eq!((read.made_with.clone(), &read), (None, &now));
    assert_eq!(core_rows::form::encode(&read).expect("it encodes"), stored_before, "written again, the bytes are the same");
    // With a model named, the field is in the bytes and reads back.
    let named = Receipt { made_with: made_with(MODEL_A, Some(MODEL_QUIET), Some(kit())), ..now };
    let stored = core_rows::form::encode(&named).expect("it encodes");
    assert_eq!(core_rows::form::decode::<Receipt>(&stored).expect("it reads"), named);
    assert_ne!(stored, stored_before, "the named receipt is other bytes");
}
