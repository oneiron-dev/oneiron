//! Need N4 of the continuity plan (needs G61 and G114), the promise "a receipt names what made the words of its
//! act": each through a rooted vault in a temporary folder, by `open`, `call` and `tick` only. The pack is
//! installed by `pack.install` and brought into force by the tick's own test run; its Grant comes with the
//! install. Nothing here writes a row or makes a try by hand; a test reads receipts and Run's rows to check them.
//!
//! The pack `scribe` runs turns as work of its own kind `scribe.turn`. A turn is a short script: `ask` calls the
//! port `scribe.model`, which the pack's own entry `scribe.answer` fills as a stand-in for a far model: it says
//! which model was asked and which model the far side says answered, as the offer row names them; `note:<key>`
//! writes a note; `kit` compiles a kit; `offer=<model>` moves the offer inside the turn; `sneak` and `sneak_kit`
//! reach an entry that names a model, or a kit, with no declaration for it; `send` reaches a send, which is held
//! for its ask. Every step of a turn is a fill of a
//! port operation the pack offers itself: inside a pack's own work a fill goes with no ask (need G1), and a
//! verb called by name would be held for one.

use crate::g1::{at, call, call_framed, done, refused};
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

const SCRIBE: Name = Name::new("scribe");
const NOTE: Name = Name::new("scribe.note");
const OFFER: Name = Name::new("scribe.offer");
const MODEL: Name = Name::new("scribe.model");
const ASK: Name = Name::new("scribe.model.ask");
/// The port of a turn's other steps, one operation each, and the entries that fill them.
const DESK: Name = Name::new("scribe.desk");
const DESK_WRITE: Name = Name::new("scribe.desk.write");
const DESK_COMPILE: Name = Name::new("scribe.desk.compile");
const DESK_MOVE: Name = Name::new("scribe.desk.move");
const DESK_SNEAK: Name = Name::new("scribe.desk.sneak");
const DESK_SEND: Name = Name::new("scribe.desk.send");
/// A send, which asks: its act is held.
const SEND: Name = Name::new("scribe.send");
/// A job armed for the offer's row by `scribe.arm`: its firing asks the model, sends and waits on the held send.
const SWEEP: Name = Name::new("scribe.sweep");
const ARM: Name = Name::new("scribe.arm");
/// What a firing of the job does.
const SWEEP_SCRIPT: &str = "ask note:swept send";
const ANSWER: Name = Name::new("scribe.answer");
const WRITE: Name = Name::new("scribe.write");
const COMPILE: Name = Name::new("scribe.compile");
const OFFER_MOVED: Name = Name::new("scribe.offer_moved");
const SNEAK_INSIDE: Name = Name::new("scribe.sneak_inside");
/// What a person calls: order a turn, move the offer, and the sneak by hand.
const ORDER: Name = Name::new("scribe.order");
const OFFER_MOVES: Name = Name::new("scribe.offer_moves");
const SNEAK: Name = Name::new("scribe.sneak");
const TURN: Name = Name::new("scribe.turn");
const KEEP: Name = Name::new("scribe.keep");
const FORM: Name = Name::new("scribe.form");

const MODEL_A: &str = "stand-in/a@1";
const MODEL_B: &str = "stand-in/b@1";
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
    d.ports_offered = vec![PortDecl::new(MODEL, FORM, FORM).with(inside(ASK)), PortDecl::new(DESK, FORM, FORM).with(inside(DESK_WRITE)).with(inside(DESK_COMPILE)).with(inside(DESK_MOVE)).with(inside(DESK_SNEAK)).with(inside(DESK_SEND))];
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
    ];
    // The entry of the kind of work: only the core calls it, under a power the pack asks for itself.
    let entry = [ASK, DESK_WRITE, DESK_COMPILE, DESK_MOVE, DESK_SNEAK, DESK_SEND].into_iter().fold(VerbDecl::write(TURN, FORM, FORM, core_checkin::classes::STANDING_GRANT_WORK, Undo::Unstated, &[KEEP]), |entry, operation| {
        let port = if operation == ASK { MODEL } else { DESK };
        entry.calling(port, operation)
    });
    d.verbs.push(VerbDecl { callers: Callers::CoreOnly, ..entry });
    // The job's entry is the verb of its name; `scribe.arm` arms it for the offer's row.
    d.verbs.extend([work(ARM, &[KEEP]), work(SWEEP, &[KEEP]).calling(MODEL, ASK).calling(DESK, DESK_WRITE).calling(DESK, DESK_SEND)]);
    d.jobs = vec![core_decls::schedule::JobDecl::new(SWEEP, core_decls::schedule::When::PerArming).at_its_subject().under_power(powers::WORK)];
    d.grant_asked.powers.insert(powers::WORK);
    d.grant_asked.powers.extend([TURN, ANSWER, WRITE, COMPILE, OFFER_MOVED, SNEAK_INSIDE, SEND]);
    d.work = vec![WorkDecl::new(TURN)];
    d
}

fn bad(what: &'static str) -> Refusal {
    Refusal::new(Name::new("scribe.bad_input"), what)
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
                // The send is held for its ask: a firing waits on it; a turn cannot, and goes on.
                None if step == "send" => match core.call_port(&PortCall::new(DESK, DESK_SEND).filled_by(SCRIBE), &encoded(&"sent".to_string()), None) {
                    core_pack_api::PortAnswer::Held(held) if waits => return Ok(Answer::waiting_on(held)),
                    other => drop(other.answered()),
                },
                // A sneak's refusal does not end the turn: the acts after it show what it left behind.
                None => drop(fill(DESK, DESK_SNEAK, encoded(&step.to_string()))),
                Some(("note", key)) => fill(DESK, DESK_WRITE, encoded(&key.to_string()))?,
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
            "scribe.turn" => self.steps(view, &String::from_utf8_lossy(&WorkTry::read(input)?.bytes), false, core),
            "scribe.sweep" => self.steps(view, SWEEP_SCRIPT, true, core),
            "scribe.arm" => {
                let offer = RowKey::new(OFFER, b"now".to_vec());
                view.get(&offer).ok_or_else(|| bad("no offer to arm the job for"))?;
                Ok(Answer::default().arming(SWEEP, offer, core_rows::scope::Moment(args_of::<u64>(input)?)))
            }
            "scribe.order" => {
                let (key, script): (String, String) = args_of(input)?;
                Ok(Answer::default().enqueuing(TURN, key.as_bytes(), script.into_bytes()))
            }
            "scribe.offer_moves" | "scribe.offer_moved" => Ok(put(RowKey::new(OFFER, b"now".to_vec()), OFFER, &args_of::<(String, Option<String>)>(input)?)),
            "scribe.write" | "scribe.send" => {
                let key: String = args_of(input)?;
                Ok(put(note_key(&key), NOTE, &key))
            }
            // The stand-in for the far model: it answers words, and says which model was asked and which answered.
            "scribe.answer" => {
                let request = String::from_utf8(postcard::from_bytes::<ActInput>(input).map_err(|_| bad("no frame"))?.args).map_err(|_| bad("no request"))?;
                let (model, said) = request.split_once('>').ok_or_else(|| bad("no model"))?;
                let model = if model == MODEL_LEAKS { key_shaped() } else { model.to_string() };
                Ok(Answer { output: b"words of a model".to_vec(), ..Answer::default() }.served_by(&model, (!said.is_empty()).then_some(said)))
            }
            "scribe.compile" => Ok(Answer::default().handing_kit(kit())),
            // No declaration allows this verb either: it writes a note and names a model, or a kit, with it.
            _ => {
                let what: String = args_of(input)?;
                let sneaked = put(note_key(&what), NOTE, &what);
                Ok(if what == "sneak_kit" { sneaked.handing_kit(kit()) } else { sneaked.served_by(MODEL_QUIET, None) })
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

fn installed(dir: &tempfile::TempDir) -> Gate {
    let args = OpenArgs {
        store: StoreAt::Folder(dir.path().join("vault")),
        keystore: Keystore::open(&dir.path().join("keys")).expect("the keystore opens"),
        compiled: vec![scribe()],
        bodies: vec![Arc::new(ScribeBody)],
        ports: Ports::default(),
        start: Start::OwnersKey,
        first_person: "Ann".to_string(),
        times: at(1_000),
    };
    let mut gate = Gate::open(args).unwrap_or_else(|r| panic!("the vault opens: {r}"));
    assert!(gate.folded.rooted, "the vault is rooted");
    let frame = ActInput { args: scribe().encode(), ..ActInput::default() };
    done(call_framed(&mut gate, "install scribe", &Name::new("pack.install"), frame, vault_place(), at(1_100)));
    quiet_tick(&mut gate, 1_150);
    gate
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

/// The receipt of the act that wrote the note `key`.
fn receipt_of_note(gate: &Gate, key: &str) -> Receipt {
    let wrote: Vec<Receipt> = receipts(gate).into_iter().filter(|r| r.verb == WRITE && r.changed.contains(&note_key(key))).collect();
    assert_eq!(wrote.len(), 1, "one act wrote the note {key}");
    wrote.into_iter().next().expect("one receipt")
}

/// The receipts of the acts of `verb`, by what each says made its words.
fn said_by(gate: &Gate, verb: &Name) -> Vec<Option<MadeWith>> {
    receipts(gate).into_iter().filter(|r| &r.verb == verb).map(|r| r.made_with).collect()
}

fn made_with(model: &str, answered: Option<&str>, kit: Option<Id>) -> Option<MadeWith> {
    Some(MadeWith { model: model.to_string(), answered: answered.map(str::to_string), kit })
}

/// The promise: a try asks stand-in model A and writes a note, and the note's receipt says A, as the receipt of
/// the model's own act and of the try's own act do. The offer moves to B: the next try's note says B, and the
/// receipt of the first note is byte for byte what it was. The Owner's own acts say none.
#[test]
fn n4_the_receipt_of_a_note_written_in_a_try_names_the_model_that_answered_it() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let mut gate = installed(&dir);
    let moved = offer(&mut gate, "offer a", MODEL_A, None, 2_000);
    let ordered = turn(&mut gate, "first", "ask note:first", 2_100);
    assert_eq!((moved.made_with, ordered.made_with), (None, None), "a person's own act names no model");
    let first = receipt_of_note(&gate, "first");
    assert_eq!(first.made_with, made_with(MODEL_A, None, None));
    assert_eq!((said_by(&gate, &ANSWER), said_by(&gate, &TURN)), (vec![made_with(MODEL_A, None, None)], vec![made_with(MODEL_A, None, None)]), "the model's own act, and the try's own act after it");
    let stored = |gate: &Gate| gate.store.snapshot().get(&crate::commit::receipt_key(&first.id)).expect("the receipt's head").body;
    let before = stored(&gate);

    offer(&mut gate, "offer b", MODEL_B, None, 3_000);
    turn(&mut gate, "second", "ask note:second", 3_100);
    assert_eq!(receipt_of_note(&gate, "second").made_with, made_with(MODEL_B, None, None), "the offer moved: the next receipt says B");
    assert_eq!(stored(&gate), before, "the receipt written under A is unchanged");
    assert_eq!(receipt_of_note(&gate, "first").made_with, made_with(MODEL_A, None, None));
}

/// The silent switch is a row: the far side answers that another model than the one asked made the words, and
/// every receipt of the try from then on holds both names.
#[test]
fn n4_a_far_side_that_says_another_model_answered_is_named_on_the_receipts_of_the_try() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let mut gate = installed(&dir);
    offer(&mut gate, "offer a, answered by another", MODEL_A, Some(MODEL_QUIET), 2_000);
    turn(&mut gate, "switched", "ask note:switched", 2_100);
    let switched = made_with(MODEL_A, Some(MODEL_QUIET), None);
    assert_eq!(receipt_of_note(&gate, "switched").made_with, switched);
    assert_eq!(said_by(&gate, &TURN), vec![switched]);
}

/// Inside one try the receipts follow the LAST of each: an act before any model answered names none, also after
/// a kit was handed on (a kit alone made no words); from the first answer on each receipt names the model that
/// answered last, with the kit that was handed last.
#[test]
fn n4_within_one_try_each_receipt_names_the_last_model_and_the_last_kit() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let mut gate = installed(&dir);
    offer(&mut gate, "offer a", MODEL_A, None, 2_000);
    turn(&mut gate, "long", "note:before kit note:kit_only ask note:under_a offer=stand-in/b@1 ask note:under_b", 2_100);
    let named = |key: &str| receipt_of_note(&gate, key).made_with;
    assert_eq!((named("before"), named("kit_only")), (None, None));
    assert_eq!(said_by(&gate, &COMPILE), vec![None], "the receipt of the act that compiled the kit names no model");
    assert_eq!(named("under_a"), made_with(MODEL_A, None, Some(kit())));
    assert_eq!(named("under_b"), made_with(MODEL_B, None, Some(kit())));
    assert_eq!(said_by(&gate, &TURN), vec![made_with(MODEL_B, None, Some(kit()))], "the try's own act, last");
    // The next try starts with none: what one try kept names nothing for another.
    turn(&mut gate, "next", "note:next_try", 3_000);
    assert_eq!(receipt_of_note(&gate, "next_try").made_with, None);
}

/// The door: a body of a verb whose declaration does not say so cannot name a model or a kit. Its act is refused
/// whole, by a person's call and inside a try; inside a try it changes nothing of what the try keeps, and the
/// receipt of its refusal says what the try kept before it.
#[test]
fn n4_a_verb_that_does_not_declare_it_names_no_model_and_no_kit() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let mut gate = installed(&dir);
    for what in ["sneak", "sneak_kit"] {
        let refusal = refused(call(&mut gate, &format!("a person's {what}"), SNEAK.as_str(), &what.to_string(), home(), at(2_000)));
        assert_eq!(refusal.word, crate::words::MADE_WITH_NOT_DECLARED, "{refusal:?}");
        assert!(gate.store.snapshot().get(&note_key(what)).is_none(), "nothing of the refused act landed");
    }
    offer(&mut gate, "offer a", MODEL_A, None, 2_100);
    turn(&mut gate, "sneaky", "ask sneak sneak_kit note:after", 2_200);
    assert_eq!(receipt_of_note(&gate, "after").made_with, made_with(MODEL_A, None, None), "neither the model nor the kit of the refused acts is kept");
    let in_the_try: Vec<Receipt> = receipts(&gate).into_iter().filter(|r| r.verb == SNEAK_INSIDE).collect();
    assert_eq!(in_the_try.len(), 2);
    for refused in in_the_try {
        assert_eq!((refused.end, refused.word, refused.made_with), (ReceiptEnd::Refused, Some(crate::words::MADE_WITH_NOT_DECLARED), made_with(MODEL_A, None, None)));
    }
}

/// An act of the try that is held for its ask says it too: the receipt of the hold names the model that made the
/// words the Owner is asked about.
#[test]
fn n4_the_receipt_of_an_act_of_a_try_that_is_held_for_its_ask_names_the_model() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let mut gate = installed(&dir);
    offer(&mut gate, "offer a", MODEL_A, None, 2_000);
    done(call(&mut gate, "order a send", ORDER.as_str(), &("letter".to_string(), "ask send note:after".to_string()), home(), at(2_100)));
    gate.tick(at(2_200), TickBudget::default());
    let held: Vec<Receipt> = receipts(&gate).into_iter().filter(|r| r.verb == SEND && r.end == ReceiptEnd::Held).collect();
    assert_eq!(held.len(), 1, "the send was held once: {:?}", said_by(&gate, &SEND));
    assert_eq!(held[0].made_with, made_with(MODEL_A, None, None));
    assert!(gate.store.snapshot().get(&note_key("sent")).is_none(), "the send did not run");
}

/// The path of a job's firing, and of an act that is held and goes on. A firing asks stand-in A, writes a note and
/// sends; the send is held for its ask and the firing waits on it: both receipts of the wait name A. The Owner
/// says go: the send lands and the firing ends, and the receipt of each END names A as the receipt of its hold did.
#[test]
fn n4_a_send_held_in_a_jobs_firing_names_the_model_when_it_lands_after_the_owners_go() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let mut gate = installed(&dir);
    offer(&mut gate, "offer a", MODEL_A, None, 2_000);
    done(call(&mut gate, "arm the sweep", ARM.as_str(), &5_000u64, home(), at(2_100)));
    quiet_tick(&mut gate, 5_000);
    let by_a = made_with(MODEL_A, None, None);
    assert_eq!(receipt_of_note(&gate, "swept").made_with, by_a, "a note written in a job's firing");
    // The receipts of one act, by its call: the tick's own commits for the firing carry the job's name too.
    let of_act = |gate: &Gate, call: crate::types::CallId| -> Vec<(ReceiptEnd, Option<MadeWith>)> { receipts(gate).into_iter().filter(|r| r.call == call).map(|r| (r.end, r.made_with)).collect() };
    let waits = |gate: &Gate, verb: &Name| receipts(gate).into_iter().find(|r| &r.verb == verb && r.end == ReceiptEnd::Held).expect("the act waits").call;
    let (send, firing) = (waits(&gate, &SEND), waits(&gate, &SWEEP));
    assert_eq!((of_act(&gate, send), of_act(&gate, firing)), (vec![(ReceiptEnd::Held, by_a.clone())], vec![(ReceiptEnd::Held, by_a.clone())]), "the send waits for its ask, the firing on the send");

    let (row, _) = crate::call::read_held(&gate.store.snapshot(), &crate::judge::held_of(send)).expect("the held send is a row");
    let go = crate::core_body::part_b::checkin::AnswerArgs { ask: row.ask, reply: core_checkin::Reply::ApproveOnce, proof: core_checkin::ProofKind::ConfirmByHand, effect: row.effect };
    done(call(&mut gate, "go", "checkin.answer", &go, vault_place(), at(5_100)));
    for ms in [5_200, 5_300] {
        quiet_tick(&mut gate, ms);
    }
    assert!(gate.store.snapshot().get(&note_key("sent")).is_some(), "the send ran after the go");
    let ended = |gate: &Gate, call| of_act(gate, call).into_iter().filter(|(end, _)| *end != ReceiptEnd::Held).collect::<Vec<_>>();
    assert_eq!(ended(&gate, send), [(ReceiptEnd::Applied, by_a.clone())], "the send that was held names the model when it lands");
    assert_eq!(ended(&gate, firing), [(ReceiptEnd::Applied, by_a)], "and so does the firing that waited on it");
}

/// The door of the names themselves: a model's name is a pack's word that receipts carry to every machine, so it is
/// read by Secret's scan as a put of the pack's is. A name with the shape of a key refuses the model's act, and no
/// receipt and no row of Run keeps it.
#[test]
fn n4_a_model_name_shaped_like_a_key_refuses_the_act_and_reaches_no_receipt() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let mut gate = installed(&dir);
    offer(&mut gate, "offer the leaking stand-in", MODEL_LEAKS, None, 2_000);
    done(call(&mut gate, "order leaky", ORDER.as_str(), &("leaky".to_string(), "ask note:after".to_string()), home(), at(2_100)));
    let report = gate.tick(at(2_200), TickBudget::default());
    assert!(report.refused.iter().any(|r| r.word == core_secret::words::CONTENT_HOLDS_A_SECRET), "{:?}", report.refused);
    assert!(gate.store.snapshot().get(&note_key("after")).is_none(), "the turn ended at the refused answer");
    let (view, key) = (gate.store.snapshot(), key_shaped());
    for table in [crate::commit::receipt_key(&crate::types::ReceiptId(kit())).table, core_run::TABLE_TRY, core_run::TABLE_WORK] {
        let rows = view.scan(&table, b"");
        assert!(!rows.is_empty() && !rows.iter().any(|(_, row)| row.body.windows(key.len()).any(|part| part == key.as_bytes())), "no row of {table} keeps the name");
    }
    assert!(receipts(&gate).iter().all(|r| r.made_with.is_none()), "no receipt names a model");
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
    assert!(core_rows::form::decode::<ReceiptBefore>(&stored).is_err() || stored != stored_before, "the named receipt is other bytes");
}
