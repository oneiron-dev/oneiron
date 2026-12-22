//! Gate G1: the four cases the joins of the notions are measured by, each through a real vault in a
//! temporary folder and the four entries only (`open`, `call`, `tick`, `receive`), with the door a
//! host uses to prove the Owner (`Gate::present_signing_key`). Nothing here writes a row by hand;
//! a test reads what landed to check it.
//!
//! The pack is this module's own, `gatecase`: two verbs that put records through Memory's calls,
//! one read that finds and counts them, one job with a power of its own, and one paid verb.

use crate::core_body::part_b::line::LineSeen;
use crate::open::{OpenArgs, Start, StoreAt};
use crate::tick::TickBudget;
use crate::types::{CallAnswer, CallId, CallReq, Ports, Receipt, Times};
use crate::{Gate, judge};
use core_base::fingerprint::{Id, Purpose};
use core_base::register::{Name, Refusal};
use core_decls::grant::powers;
use core_decls::schedule::{JobDecl, When};
use core_line::{LineId, LineSpec, Unit, UnitClass};
use core_pack_api::{ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl, HookOutcome, HookPoint, Pin, Undo, VerbDecl, Version};
use core_rows::memory::{Filter, KIND_ARCHIVE_MARK, KIND_LINEAGE, NewRecord, Query, Source, TABLE_RECORD, WriteContext, Writer, WriterClass};
use core_rows::scope::{Moment, Place, Window, level};
use core_rows::store::{Batch, Draft, Indexed, KindDecl, RowKey, Shape, View};
use core_secret::Keystore;
use serde::Serialize;
use serde::de::DeserializeOwned;
use std::collections::BTreeMap;
use std::sync::Arc;

// ---------------------------------------------------------------------------------------------
// The pack
// ---------------------------------------------------------------------------------------------

const PACK: Name = Name::new("gatecase");
const NOTE: Name = Name::new("gatecase.note");
const MARK: Name = Name::new("gatecase.mark");
const PAIR: Name = Name::new("gatecase.pair");
const WRITE: Name = Name::new("gatecase.write");
const COUNT: Name = Name::new("gatecase.count");
const SWEEP: Name = Name::new("gatecase.sweep");
const BUY: Name = Name::new("gatecase.buy");
const UNIT: Name = Name::new("gatecase.credit");
const OUTER: Name = Name::new("gatecase.outer");
const ASK_OUT: Name = Name::new("gatecase.ask_out");
const OUTCOME: Name = Name::new("gatecase.outcome");
const WIRE: Name = Name::new("gatecase.wire");
const WIRE_SEND: Name = Name::new("gatecase.wire.send");
const WIRE_FETCH: Name = Name::new("gatecase.wire.fetch");
const WIRE_PEEK: Name = Name::new("gatecase.wire.peek");
const FETCH: Name = Name::new("gatecase.fetch");
const PEEK: Name = Name::new("gatecase.peek");
const DRAFT: Name = Name::new("gatecase.draft");
const SEND_DRAFT: Name = Name::new("gatecase.send_draft");
/// The host of the far side the pack's port reaches.
const FAR_HOST: &str = "wire.example";
const KEEP: Name = Name::new("gatecase.keep");
const FORM: Name = Name::new("gatecase.form");
const NOTED: Name = Name::new("gatecase.noted");
const POST: Name = Name::new("gatecase.post");
const ONCE: Name = Name::new("gatecase.once");
const ASK_GUARDED: Name = Name::new("gatecase.ask_guarded");
const OUTCOME_GUARDED: Name = Name::new("gatecase.outcome_guarded");
const SET_KEY: Name = Name::new("gatecase.set_key");
/// A verb whose body calls the verb that sends and then refuses, so that its body runs again on the next call.
const RELAY_OUT: Name = Name::new("gatecase.relay_out");

fn declaration() -> Declaration {
    let mut d = Declaration::new(PACK, Version::new(1, 0, 0));
    d.body = BodyForm::Compiled;
    let mut note = KindDecl::new(NOTE, TABLE_RECORD, Shape::Record);
    note.indexed = Indexed { words: true, vector: false, graph: false };
    note.erased_with = vec![KIND_LINEAGE, KIND_ARCHIVE_MARK];
    d.kinds = vec![note, KindDecl::new(MARK, MARK, Shape::Table)];
    d.effects = vec![EffectDecl { name: KEEP, guarded: false }];
    let write = |name: Name, undo: Undo| VerbDecl::write(name, FORM, FORM, core_checkin::classes::REVERSIBLE_WORK, undo, &[KEEP]);
    let mut buy = write(BUY, Undo::OneWay);
    buy.losses = vec![core_decls::setting::Loss::MoneyLeaving];
    buy.money = Some(core_pack_api::MoneyOut { quote: core_pack_api::Quote::Input { unit: UNIT }, payer: core_pack_api::PayerLine::Input });
    // An effect outside: the request leaves through the pack's port, and the pack hears its outcome at
    // an entry only the core calls, under the entry's own power, which the pack asks for itself.
    let send = core_pack_api::PortOperation::new(WIRE_SEND, core_pack_api::Reach::EffectOutside, FORM, FORM);
    // Two reads outside: one a verb lists, and one the port declares and no verb lists.
    let read_outside = |name: Name| core_pack_api::PortOperation::new(name, core_pack_api::Reach::ReadOutside, FORM, FORM);
    d.ports_offered = vec![core_pack_api::PortDecl::new(WIRE, FORM, FORM).with(send).with(read_outside(WIRE_FETCH)).with(read_outside(WIRE_PEEK))];
    let fetch = write(FETCH, Undo::ByVerb { verb: FETCH }).calling(WIRE, WIRE_FETCH);
    let peek = write(PEEK, Undo::ByVerb { verb: PEEK });
    // A send to people: the outgoing row is written by one verb and sent by another, bound to the revision approved.
    let draft = write(DRAFT, Undo::ByVerb { verb: DRAFT });
    let mut send_draft = write(SEND_DRAFT, Undo::OneWay).calling(WIRE, WIRE_SEND);
    send_draft.on_outcome = Some(OUTCOME);
    send_draft.reads_recipients = true;
    let mut ask_out = write(ASK_OUT, Undo::OneWay).calling(WIRE, WIRE_SEND);
    ask_out.on_outcome = Some(OUTCOME);
    // Need G2: the entry that hears an outcome names the class of an entry only the core calls.
    let outcome = VerbDecl { callers: core_pack_api::Callers::CoreOnly, ..VerbDecl::write(OUTCOME, FORM, FORM, core_checkin::classes::STANDING_GRANT_WORK, Undo::OneWay, &[KEEP]) };
    // A second effect outside whose entry reaches a guarded effect: an outcome is told with no ask, so the core
    // does not call this entry (card T12).
    let mut ask_guarded = write(ASK_GUARDED, Undo::OneWay).calling(WIRE, WIRE_SEND);
    ask_guarded.on_outcome = Some(OUTCOME_GUARDED);
    let guarded = VerbDecl::write(OUTCOME_GUARDED, FORM, FORM, core_checkin::classes::REVERSIBLE_WORK, Undo::OneWay, &[KEEP, core_checkin::effects::ERASE]);
    let outcome_guarded = VerbDecl { callers: core_pack_api::Callers::CoreOnly, ..guarded };
    // Reversible work by its class, of a verb that says itself it cannot be taken back: the pack's own job asks.
    let once = write(ONCE, Undo::OneWay);
    // A send the pack's own job makes: no reversible work, so the standing Grant does not cover it with no ask.
    let post = VerbDecl::write(POST, FORM, FORM, core_checkin::classes::OUTBOUND_SEND, Undo::OneWay, &[KEEP]);
    // A verb whose body calls another verb of the pack: of another class, so that a policy row can
    // hold the inner act and not the outer one.
    let outer = VerbDecl::write(OUTER, FORM, FORM, core_checkin::classes::OUTBOUND_SEND, Undo::OneWay, &[KEEP]);
    d.verbs = vec![
        outer,
        ask_out,
        outcome,
        write(PAIR, Undo::ByVerb { verb: PAIR }),
        write(WRITE, Undo::ByVerb { verb: WRITE }),
        VerbDecl::read(COUNT, FORM, FORM),
        write(SWEEP, Undo::ByVerb { verb: SWEEP }),
        buy,
        post,
        once,
        ask_guarded,
        outcome_guarded,
        // A verb whose body calls the core's `setting.set` with its own input: a pack changing a Setting inside a person's call.
        write(SET_KEY, Undo::ByVerb { verb: SET_KEY }),
        fetch,
        peek,
        draft,
        send_draft,
        write(RELAY_OUT, Undo::OneWay),
    ];
    // The job runs under a power of the Grant the pack asks for itself, not under its verb's own.
    let mut sweep = JobDecl::new(SWEEP, When::Every { period_ms: 3_600_000 });
    sweep.power = Some(powers::WORK);
    // A job that fires only when something arms it: the tests fire it through the door the tick uses.
    let mut post = JobDecl::new(POST, When::PerArming);
    post.power = Some(powers::WORK);
    let mut once = JobDecl::new(ONCE, When::PerArming);
    once.power = Some(powers::WORK);
    d.jobs = vec![sweep, post, once];
    // The one request the pack reads outside with (card T12: a read outside is a request its pack sorts as a read).
    d.requests.shapes = vec![core_pack_api::decls::secret::RequestShape { host: FAR_HOST.into(), method: "GET".into(), path: "/messages".into(), class: core_pack_api::decls::secret::RequestClass::Read }];
    d.grant_asked.powers.insert(powers::WORK);
    d.grant_asked.powers.insert(OUTCOME);
    d.grant_asked.powers.insert(OUTCOME_GUARDED);
    // A call from the pack's own body is judged under every holder on the way, the pack among them.
    d.grant_asked.powers.insert(WRITE);
    d.grant_asked.powers.insert(ASK_OUT);
    // A hook after the plain write, which adds a note to the act.
    d.hooks = vec![core_pack_api::HookDecl {
        name: NOTED,
        at: core_pack_api::HookAt::After(core_pack_api::VerbSelector { verbs: vec![core_pack_api::VerbPattern::Exact(WRITE)], keys: Vec::new() }),
        actors: Vec::new(),
        priority: 0,
        outcomes: vec![core_pack_api::OutcomeKind::AddNote],
    }];
    d
}

fn mark_key(what: &str) -> RowKey {
    RowKey::new(MARK, what.as_bytes().to_vec())
}

fn read<T: DeserializeOwned>(input: &[u8]) -> Result<T, Refusal> {
    let bad = |what: &str| Refusal::new(Name::new("gatecase.bad_input"), what.to_string());
    let frame: ActInput = postcard::from_bytes(input).map_err(|_| bad("no frame"))?;
    postcard::from_bytes(&frame.args).map_err(|_| bad("no arguments"))
}

struct Body;

impl Body {
    /// One record of Memory's shape at the act's place, by Memory's own move.
    /// Its origin is the act and the record's number within it, never its content.
    fn record(cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, text: String, number: u8) -> Result<Batch, Refusal> {
        let kind = declaration().kinds.remove(0);
        let origin = [cx.act.to_stored().as_slice(), &[number]].concat();
        let new = NewRecord { place: cx.place, origin, text, fields: BTreeMap::new(), source: Source::Generated, level: level::PRIVATE, written_from: Vec::new() };
        let cx = WriteContext { writer: Writer { id: cx.actor.id, class: WriterClass::Agent }, at: cx.at };
        core.memory().put_record(view, &kind, &cx, new).map(|(_, batch)| batch)
    }
}

impl CompiledBody for Body {
    fn pin(&self) -> Pin {
        declaration().pin()
    }
    /// `gatecase.post` takes nothing: any other frame does not read as its input form (TRUST-N7); and none reads
    /// while a test of this thread says its form changed.
    fn reads_input(&self, verb: &Name, input: &[u8]) -> bool {
        verb != &POST || (postcard::from_bytes::<ActInput>(input).is_ok_and(|frame| frame.args.is_empty()) && POST_READS.with(std::cell::Cell::get))
    }
    fn call(&self, name: &Name, cx: &ActContext, view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let wrote = |batch: Batch| Ok(Answer { batch, ..Answer::default() });
        match name.as_str() {
            "gatecase.pair" => {
                let (one, two): (String, String) = read(input)?;
                wrote(Self::record(cx, view, core, one, 1)?.and(Self::record(cx, view, core, two, 2)?))
            }
            "gatecase.write" => wrote(Self::record(cx, view, core, read(input)?, 1)?),
            "gatecase.count" => {
                let word: String = read(input)?;
                let found = core.memory().plain_search(view, &Query { words: Some(word), vector: None, vector_space: None, tables: vec![TABLE_RECORD], limit: 0 }).len();
                let all = Filter { kinds: vec![NOTE], inside: Some(cx.place), written: Window { from: None, until: None } };
                let counted = core.memory().read_rows(view, &TABLE_RECORD, &all, 0).len();
                Ok(Answer { output: postcard::to_allocvec(&(found as u32, counted as u32)).expect("two counts encode"), ..Answer::default() })
            }
            "gatecase.outer" | "gatecase.set_key" => match core.call_verb(&if name == &OUTER { WRITE } else { crate::core_body::part_a::setting::SET }, input) {
                core_pack_api::InnerCall::Done(_) | core_pack_api::InnerCall::DoneNotAtHand(_) => Ok(Answer { output: b"the inner act is done".to_vec(), ..Answer::default() }),
                core_pack_api::InnerCall::Held(held) => Ok(Answer { waits_on: Some(held), ..Answer::default() }),
                core_pack_api::InnerCall::Refused(refusal) => Err(refusal),
            },
            "gatecase.relay_out" => match core.call_verb(&ASK_OUT, input) {
                // The outer act ends refused AFTER its inner act answered, and says what it was handed.
                core_pack_api::InnerCall::Done(output) => Err(Refusal::new(Name::new("gatecase.refused_after"), format!("the inner act answered {output:?}"))),
                core_pack_api::InnerCall::DoneNotAtHand(why) => Err(Refusal::new(Name::new("gatecase.refused_after"), format!("the inner act's answer is not at hand: {why:?}"))),
                core_pack_api::InnerCall::Held(held) => Ok(Answer { waits_on: Some(held), ..Answer::default() }),
                core_pack_api::InnerCall::Refused(refusal) => Err(refusal),
            },
            "gatecase.ask_out" | "gatecase.ask_guarded" => {
                let number = core.call_port(&core_pack_api::PortCall::new(WIRE, WIRE_SEND), read::<String>(input)?.as_bytes(), None).journalled()?.number;
                Ok(Answer { output: postcard::to_allocvec(&number).expect("a number encodes"), ..Answer::default() })
            }
            "gatecase.fetch" | "gatecase.peek" => {
                let (login, refuse): (Option<(Id, Id)>, bool) = read(input)?;
                let destination = core_pack_api::decls::secret::Destination { host: FAR_HOST.into(), subdomains: false };
                let login = login.map(|(login, account)| core_pack_api::LoginUse { login, account, destination });
                let frame = core_pack_api::RequestFrame { host: FAR_HOST.into(), method: "GET".into(), path: "/messages".into(), login, ..Default::default() };
                let operation = if name == &FETCH { WIRE_FETCH } else { WIRE_PEEK };
                // The peeking body goes on whatever its port call answered: the Gate stops the act, not the body.
                let answer = match core.call_port(&core_pack_api::PortCall::new(WIRE, operation), &frame.encode(), None) {
                    core_pack_api::PortAnswer::Answered(answer) => answer,
                    core_pack_api::PortAnswer::Refused(refusal) if name == &FETCH => return Err(refusal),
                    _ => {
                        // It also calls the core again: a stopped act starts nothing more.
                        let _ = core.call_verb(&WRITE, &postcard::to_allocvec(&"written after the stop".to_string()).expect("a test value encodes"));
                        b"the body went on".to_vec()
                    }
                };
                if refuse {
                    return Err(Refusal::new(Name::new("gatecase.refused_after_reading"), "the body refuses after its read came back"));
                }
                Ok(Answer { output: answer.clone(), batch: Batch::new().put(Draft::of(mark_key("fetched"), MARK, cx.place, &answer)), ..Answer::default() })
            }
            "gatecase.draft" => wrote(Batch::new().put(Draft::of(mark_key("draft"), MARK, cx.place, &read::<String>(input)?))),
            "gatecase.send_draft" => {
                // The revision is the caller's: the one that was looked at and approved, not the row's as it is now.
                let to = core_pack_api::Recipient { role: core_pack_api::RecipientRole::To, address: "bob@far.example".into() };
                let account = Id::of(Purpose::new("test.gate.g1"), &[b"the account it leaves from"]);
                let envelope = core_pack_api::BoundEnvelope { row: mark_key("draft"), revision: read(input)?, recipients: vec![to], account, attachments: Vec::new() };
                let key = core.call_port(&core_pack_api::PortCall::new(WIRE, WIRE_SEND), b"the draft as it was approved", Some(&envelope)).journalled()?;
                // The act moves its own outgoing row on, as a pack does that writes "sending" on the row it sends.
                let sending = Batch::new().put(Draft::of(mark_key("draft"), MARK, cx.place, &"sending: the draft as it was approved".to_string()));
                Ok(Answer { output: postcard::to_allocvec(&key.number).expect("a number encodes"), batch: sending, ..Answer::default() })
            }
            "gatecase.outcome" | "gatecase.outcome_guarded" => {
                let told: core_pack_api::OutcomeTold = read(input)?;
                let heard = match told.outcome {
                    // The far side's own bytes: the body of the answer in the contract's form.
                    core_pack_api::OutsideOutcome::Sent { answer } => core_pack_api::FarAnswer::read(&answer).map_or(answer, |far| far.body),
                    core_pack_api::OutsideOutcome::Failed { word } => word.as_str().as_bytes().to_vec(),
                    core_pack_api::OutsideOutcome::NotConfirmed => b"not confirmed".to_vec(),
                };
                wrote(Batch::new().put(Draft::of(mark_key("outcome"), MARK, cx.place, &(told.request, heard))))
            }
            "gatecase.once" => wrote(Batch::new().put(Draft::of(mark_key("once"), MARK, cx.place, &cx.actor.id))),
            "gatecase.post" if !POST_READS.with(std::cell::Cell::get) => Err(Refusal::new(Name::new("gatecase.unreadable"), "post reads its frame no longer")),
            "gatecase.post" => wrote(Batch::new().put(Draft::of(mark_key("posted"), MARK, cx.place, &cx.actor.id))),
            "gatecase.sweep" => wrote(Batch::new().put(Draft::of(mark_key("swept"), MARK, cx.place, &cx.actor.id))),
            "gatecase.buy" => wrote(Batch::new().put(Draft::of(mark_key(&read::<String>(input)?), MARK, cx.place, &cx.actor.id))),
            _ => Err(Refusal::new(Name::new("gatecase.no_such_verb"), "not a verb of gatecase")),
        }
    }
    fn hook(&self, hook: &Name, _: &ActContext, _: &dyn View, point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        if hook == &NOTED {
            return Ok(vec![HookOutcome::AddNote(format!("an input of {} bytes", point.args.len()))]);
        }
        Ok(Vec::new())
    }
}

// ---------------------------------------------------------------------------------------------
// The host: a folder, `open`, and a call the Owner's key proves
// ---------------------------------------------------------------------------------------------

pub(crate) fn at(ms: u64) -> Times {
    Times { recording: Moment(ms), authority: Moment(ms) }
}

/// A world of the vault for content.
fn home() -> Place {
    Place::whole_world(Id::of(Purpose::new("test.gate.g1"), &[b"home world"]))
}

/// `open` on the folder, as a host does it: the vault is made by the first open (start A, the
/// Owner's key) and found by a later one. The build carries the pack; it is inert until installed.
fn open(dir: &tempfile::TempDir, t: Times, ports: Ports) -> Gate {
    open_carrying(dir, t, ports, vec![Arc::new(Body)])
}

/// [`open`] with a build that carries `bodies`.
fn open_carrying(dir: &tempfile::TempDir, t: Times, ports: Ports, bodies: Vec<Arc<dyn CompiledBody + Send + Sync>>) -> Gate {
    let keystore = Keystore::open(&dir.path().join("keys")).expect("the keystore opens");
    let args = OpenArgs {
        store: StoreAt::Folder(dir.path().join("vault")),
        keystore,
        compiled: vec![declaration()],
        bodies,
        ports,
        start: Start::OwnersKey,
        first_person: "Ann".to_string(),
        times: t,
    };
    Gate::open(args).unwrap_or_else(|r| panic!("the vault opens: {r}"))
}

/// One call by the Owner: the Gate's challenge signed through the door a host has.
pub(crate) fn call_framed(gate: &mut Gate, name: &str, verb: &Name, mut frame: ActInput, place: Place, t: Times) -> CallAnswer {
    let call = CallId::of(&[name.as_bytes()]);
    if gate.tables.verbs.get(verb).is_some_and(|e| e.decl.place == core_pack_api::PlaceFrom::Input) {
        frame.place = Some(place);
    }
    let presented = gate.present_signing_key(call, t).expect("this machine keeps the key that signs for the Owner");
    gate.call(CallReq { call, verb: verb.clone(), input: frame.encode(), presented, for_whom: None, place }, t)
}

pub(crate) fn call<T: Serialize>(gate: &mut Gate, name: &str, verb: &str, form: &T, place: Place, t: Times) -> CallAnswer {
    let args = postcard::to_allocvec(form).expect("a test value encodes");
    call_framed(gate, name, &Name::parse(verb).expect("a verb name"), ActInput { args, ..ActInput::default() }, place, t)
}

pub(crate) fn done(answer: CallAnswer) -> (Vec<u8>, Receipt) {
    match answer {
        CallAnswer::Done { output, receipt } => (output, receipt),
        other => panic!("the act was not applied: {other:?}"),
    }
}

fn done_as<T: DeserializeOwned>(answer: CallAnswer) -> T {
    postcard::from_bytes(&done(answer).0).unwrap_or_else(|e| panic!("the output decodes: {e}"))
}

pub(crate) fn refused(answer: CallAnswer) -> Refusal {
    match answer {
        CallAnswer::Refused { refusal, .. } => refusal,
        other => panic!("the act was not refused: {other:?}"),
    }
}

/// The pack installed by the Owner and brought into force by the tick's own test run: one call, one tick.
fn installed(dir: &tempfile::TempDir) -> Gate {
    installed_with(dir, Ports::default())
}

/// The pack installed and nothing else: a candidate, its test run owed.
fn candidate(dir: &tempfile::TempDir, ports: Ports) -> Gate {
    let mut gate = open(dir, at(1_000), ports);
    // These tests are about code held until its verdict: the Owner turns Pack's hold on (it is off by default).
    done(call(&mut gate, "hold code until tested", "setting.set", &core_decls::setting::SlotValue { key: core_decls::pack::keys::HOLD_CODE_UNTIL_ITS_TESTS_PASS, place: core_setting::SettingPlace::Vault, value: core_decls::setting::Value::Bool(true) }, crate::open::vault_place(), at(1_050)));
    install_declaration(gate)
}

fn install_declaration(mut gate: Gate) -> Gate {
    let frame = ActInput { args: declaration().encode(), ..ActInput::default() };
    done(call_framed(&mut gate, "install", &Name::new("pack.install"), frame, crate::open::vault_place(), at(1_100)));
    gate
}

fn installed_with(dir: &tempfile::TempDir, ports: Ports) -> Gate {
    // The hold is off: the code is in force at once, and its test run is still owed.
    let mut gate = install_declaration(open(dir, at(1_000), ports));
    // Nothing by hand (card T13): the tick runs the candidate's owed test run and records its verdict.
    let report = gate.tick(at(1_110), TickBudget::default());
    assert!(report.refused.is_empty(), "{:?}", report.refused);
    gate
}

fn receipts(gate: &Gate) -> Vec<Receipt> {
    gate.store.snapshot().scan(&crate::kinds::TABLE_RECEIPT, b"").into_iter().filter_map(|(_, row)| row.read_in_form().ok()).collect()
}

// ---------------------------------------------------------------------------------------------
// Case 1: the install
// ---------------------------------------------------------------------------------------------

/// Card T13, PK-2: code in force with the hold off, upgraded before its first tick. The tick tests the hash IN FORCE
/// first and records its verdict; the pack's one mark stays, owed to the upgrade beside it, whose body this build does
/// not carry (it waits for a machine that has it).
#[test]
fn t13_the_tick_tests_the_code_in_force_before_the_upgrade_beside_it() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let mut gate = install_declaration(open(&dir, at(1_000), Ports::default()));
    let mut later = declaration();
    later.version = Version::new(1, 1, 0);
    done(call_framed(&mut gate, "upgrade", &Name::new("pack.upgrade"), ActInput { args: later.encode(), ..ActInput::default() }, crate::open::vault_place(), at(1_105)));
    for ms in [1_110, 1_120] {
        let report = gate.tick(at(ms), TickBudget::default());
        assert!(report.refused.is_empty(), "{:?}", report.refused);
    }
    let row = catalogue_row(&gate);
    assert_eq!(row.verdict.map(|v| (v.hash, v.passed)), Some((declaration().content_hash(), true)), "the code in force was tested");
    assert_eq!(row.upgrade.map(|u| (u.pin, u.verdict)), Some((later.pin(), None)), "the upgrade still waits for its run");
    assert_eq!(gate.store.markers(&core_pack::WORK_TEST_RUN).len(), 1, "the mark stays for the upgrade's run");
}

// ---------------------------------------------------------------------------------------------
// Case 2: two records
// ---------------------------------------------------------------------------------------------

// ---------------------------------------------------------------------------------------------
// A second person, on a device of his own
// ---------------------------------------------------------------------------------------------

/// Bob is invited by a link and accepts on his own proof: his device's keystore and key, outside the Gate.
pub(crate) fn second_person(gate: &mut Gate) -> (core_people::PersonId, Keystore, core_secret::KeyHandle) {
    use crate::core_body::part_b::people::{InviteArgs, Invited};
    let vault = crate::open::vault_place();
    let invite = InviteArgs { kind: core_people::PersonKind::Human, label: "bob".into(), lasts: 86_400_000, by_link: true, asks_account: false };
    let handed: crate::call::HandedValue = done_as(call(gate, "invite bob", "people.invite", &invite, vault, at(1_200)));
    let secret: [u8; 32] = handed.value.as_slice().try_into().expect("a link's secret is 32 bytes");
    let bob: Invited = postcard::from_bytes(&handed.answer).expect("the invitation");
    let mut device = Keystore::in_memory();
    let key = device.generate();
    done(crate::call::invitee::accept_on_own_proof(gate, &device, &key, bob.invitation, secret, "bob accepts", vault, at(1_300)).expect("the accept is prepared"));
    assert!(gate.folded.people.is_in(&bob.person), "bob is in by his own accept");
    (bob.person, device, key)
}

/// One call in the home world whose proof the device's own key signs.
fn call_signed(gate: &mut Gate, device: &Keystore, key: &core_secret::KeyHandle, name: &str, verb: &Name, frame: ActInput, t: Times) -> CallAnswer {
    call_signed_at(gate, device, key, name, verb, frame, home(), t)
}

/// One call at `place` whose proof the device's own key signs.
#[allow(clippy::too_many_arguments)]
pub(crate) fn call_signed_at(gate: &mut Gate, device: &Keystore, key: &core_secret::KeyHandle, name: &str, verb: &Name, frame: ActInput, place: Place, t: Times) -> CallAnswer {
    let call = CallId::of(&[name.as_bytes()]);
    let signature = device.sign(key, core_people::proof::PURPOSE_CALLER_PROOF, &gate.challenge_for(call, t).message()).expect("the device's key signs");
    let presented = core_people::Presented::Key { key: device.public(key).expect("the device's key"), signature };
    gate.call(CallReq { call, verb: verb.clone(), input: frame.encode(), presented, for_whom: None, place }, t)
}

/// The Owner's policy row at the vault: this person's acts of the class do not ask.
pub(crate) fn never_asks(gate: &mut Gate, person: core_people::PersonId, class: Name, t: Times) {
    policy_row(gate, person, class, core_checkin::Mode::NeverAsk, t);
}

/// The Owner's policy row at the vault: this person's acts of the class always ask.
pub(crate) fn always_asks(gate: &mut Gate, person: core_people::PersonId, class: Name, t: Times) {
    policy_row(gate, person, class, core_checkin::Mode::AlwaysAsk, t);
}

/// The Owner's policy row at the vault for one holder's acts of one class. Gives the row's id.
fn policy_row(gate: &mut Gate, person: core_people::PersonId, class: Name, mode: core_checkin::Mode, t: Times) -> core_checkin::ModeRowId {
    use core_checkin::{Author, ModeRow, Subject, Whom};
    let ann = gate.folded.people.first_person().expect("the first person");
    let (about, whom, author) = (Subject::Class(class.clone()), Whom::Person(person), Author::PolicyHolder(ann));
    let row = ModeRow { id: core_checkin::mode_row_id(&about, &core_grant::Reach::Vault, &whom, &author), about, at: core_grant::Reach::Vault, whom, mode, author };
    let id = row.id;
    let change = crate::core_body::part_b::checkin::ModeChange::Put(row);
    done(call(gate, &format!("{class} of {person:?}: {mode:?}"), "checkin.write_mode_row", &change, crate::open::vault_place(), t));
    id
}

/// One firing of a job of the pack, through the door the tick fires it through.
fn fire(gate: &mut Gate, name: &str, job: &Name, t: Times) -> CallAnswer {
    let call = CallId::of(&[name.as_bytes()]);
    let input = ActInput { args: postcard::to_allocvec(&()).expect("a test value encodes"), ..ActInput::default() }.encode();
    // The sweep is a job about nothing: fired where the tick fires it, at the vault's own place, where its row stands.
    let place = if job == &SWEEP { crate::open::vault_place() } else { home() };
    let req = CallReq { call, verb: job.clone(), input, presented: core_people::Presented::OneMachine, for_whom: None, place };
    let origin = crate::types::Origin::Job { pack: PACK, job: job.clone(), work: Id::of(Purpose::new("test.gate.g1"), &[name.as_bytes()]) };
    crate::call::run(gate, req, origin, t)
}

thread_local! {
    /// Whether `gatecase.post` reads its frame: a test turns it off to stand for a row held before TRUST-N7's check.
    static POST_READS: std::cell::Cell<bool> = const { std::cell::Cell::new(true) };
}

/// Card T21 (what a receipt tells its caller): a caller is handed the receipt of its act as it may see it. Bob
/// reads and writes in the home world; in a second world he may write and read nothing. The stored receipt of
/// each write names every key its commit changed. The receipt Bob is handed names them where he may read, and
/// names none of the rows in the world he cannot read, at the first answer and again at the repeat. The Owner is
/// handed every key.
#[test]
fn t21_a_caller_reads_a_receipt_that_names_no_row_outside_its_reach_at_the_first_answer_and_at_the_repeat() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let mut gate = installed(&dir);
    let (bob, device, key) = second_person(&mut gate);
    let far = Place::whole_world(Id::of(Purpose::new("test.gate.g1"), &[b"far world"]));
    for (name, place, may) in [("give bob home", home(), vec![WRITE, powers::READ]), ("give bob far", far, vec![WRITE])] {
        let give = core_grant::fold::Give {
            holder: core_decls::grant::Holder::person(bob),
            role: None,
            powers: may.into_iter().collect(),
            reach: core_grant::Reach::At(place),
            kind: core_grant::GrantKind::Ordinary,
            line_maxima: Default::default(),
            widens: None,
        };
        done(call(&mut gate, name, "grant.give", &give, crate::open::vault_place(), at(1_500)));
    }
    never_asks(&mut gate, bob, core_checkin::classes::REVERSIBLE_WORK, at(1_510));
    let frame = || ActInput { args: postcard::to_allocvec(&"bob's harbor".to_string()).expect("a test value encodes"), ..ActInput::default() };
    let stored = |gate: &Gate, r: &Receipt| crate::commit::read_receipt(&gate.store.snapshot(), &r.id).expect("the receipt as stored").changed;

    let (_, near) = done(call_signed_at(&mut gate, &device, &key, "bob writes at home", &WRITE, frame(), home(), at(2_000)));
    assert_eq!(near.changed, stored(&gate, &near), "where he may read he is shown every row of his own write");
    assert!(!near.changed.is_empty());

    let (_, first) = done(call_signed_at(&mut gate, &device, &key, "bob writes far", &WRITE, frame(), far, at(2_100)));
    assert!(!stored(&gate, &first).is_empty(), "the act changed rows in the far world, and the stored receipt names them");
    assert!(first.changed.is_empty(), "he reads nothing there, so his receipt names none of them: {:?}", first.changed);
    let (_, again) = done(call_signed_at(&mut gate, &device, &key, "bob writes far", &WRITE, frame(), far, at(2_200)));
    assert_eq!((again.id, &again.changed), (first.id, &first.changed), "the repeat hands him the same receipt as he may see it, not the stored one");

    let (_, owners) = done(call(&mut gate, "ann writes far", WRITE.as_str(), &"ann's harbor".to_string(), far, at(2_300)));
    assert_eq!(owners.changed, stored(&gate, &owners), "the Owner is handed every key");
    assert!(!owners.changed.is_empty());
}

// ---------------------------------------------------------------------------------------------
// Case 4: the payer
// ---------------------------------------------------------------------------------------------

fn open_line(gate: &mut Gate, name: &str, payer: Id, t: Times) -> LineId {
    let issuer = Some(core_machine::MachineId(gate.machine));
    let spec = LineSpec { payer, unit: Unit::new(UnitClass::Credit, UNIT), place: home(), issuer };
    done_as(call(gate, name, "line.open", &spec, crate::open::vault_place(), t))
}

fn buy(gate: &mut Gate, name: &str, line: LineId, amount: u64, t: Times) -> CallAnswer {
    let args = postcard::to_allocvec(&name.to_string()).expect("a test value encodes");
    call_framed(gate, name, &BUY, ActInput { payer: Some(line.0), amount: Some(amount), args, ..ActInput::default() }, home(), t)
}

fn line_seen(gate: &mut Gate, name: &str, line: LineId, t: Times) -> LineSeen {
    done_as(call(gate, name, "line.read", &line, crate::open::vault_place(), t))
}

/// G1 case 4: naming another payer's Line neither spends from it nor slips the caller's own line.
/// The caller is refused with the payer to ask, no hold is written (no commit at all), and the
/// caller's own line still holds and spends as before.
#[test]
fn g1_4_another_payers_line_is_refused_with_the_payer_to_ask_and_nothing_is_held() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let mut gate = installed(&dir);
    let ann = gate.folded.people.first_person().expect("the first person").0;
    let other = Id::of(Purpose::new("test.gate.g1"), &[b"another payer"]);
    let own = open_line(&mut gate, "own line", ann, at(1_200));
    let theirs = open_line(&mut gate, "their line", other, at(1_210));
    let seq = gate.seq();
    let refusal = refused(buy(&mut gate, "from their line", theirs, 5, at(1_300)));
    assert_eq!(refusal.word, core_line::words::PAYER_MUST_BE_ASKED);
    assert!(refusal.why.contains(&other.to_string()), "the refusal names the payer to ask: {}", refusal.why);
    assert!(gate.store.snapshot().get(&mark_key("from their line")).is_none(), "the effect did not happen");
    assert!(gate.store.snapshot().scan(&Name::new("line.hold"), b"").is_empty(), "no hold is written");
    assert!(gate.seq() <= seq + 1, "at most the refusal's own receipt lands");
    let seen = line_seen(&mut gate, "their line after", theirs, at(1_310));
    assert_eq!((seen.held, seen.spent), (0, 0), "nothing held on the other payer's line, nothing spent");
    done(buy(&mut gate, "from my line", own, 5, at(1_400)));
    let seen = line_seen(&mut gate, "own line after", own, at(1_410));
    assert_eq!((seen.held, seen.spent), (0, 5), "the caller's own line holds and spends as before");
    let seen = line_seen(&mut gate, "their line at the end", theirs, at(1_420));
    assert_eq!((seen.held, seen.spent), (0, 0));
}

/// G1 case 4, the caller's own maximum: a second person, in by his own device's key, holds a Grant
/// that carries a maximum of one hold on his own line. Naming the Owner's line gets him the payer to
/// ask and no hold there; his own maximum has not moved: above it he is refused on his own line, at
/// it he holds and spends.
#[test]
fn g1_4_a_callers_own_maximum_binds_and_another_payers_line_does_not_slip_it() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let mut gate = installed(&dir);
    let vault = crate::open::vault_place();
    let ann = gate.folded.people.first_person().expect("the first person");
    let (bob, device, key) = second_person(&mut gate);

    let anns = open_line(&mut gate, "ann's line", ann.0, at(1_400));
    let bobs = open_line(&mut gate, "bob's line", bob.0, at(1_410));
    // The Owner's Grant to Bob: he may buy in the home world, at most 3 in one hold on his own line;
    // and the Owner's policy row: Bob's reversible work does not ask.
    let give = core_grant::fold::Give {
        holder: core_decls::grant::Holder::person(bob),
        role: None,
        powers: [BUY].into_iter().collect(),
        reach: core_grant::Reach::At(home()),
        kind: core_grant::GrantKind::Ordinary,
        line_maxima: [(bobs.0, 3)].into_iter().collect(),
        widens: None,
    };
    done(call(&mut gate, "give bob", "grant.give", &give, vault, at(1_500)));
    never_asks(&mut gate, bob, core_checkin::classes::REVERSIBLE_WORK, at(1_510));

    let as_bob = |gate: &mut Gate, name: &str, line: LineId, amount: u64, t: Times| -> CallAnswer {
        let args = postcard::to_allocvec(&name.to_string()).expect("a test value encodes");
        call_signed(gate, &device, &key, name, &BUY, ActInput { payer: Some(line.0), amount: Some(amount), args, ..ActInput::default() }, t)
    };
    let refusal = refused(as_bob(&mut gate, "from ann's line", anns, 2, at(1_600)));
    assert_eq!(refusal.word, core_line::words::PAYER_MUST_BE_ASKED);
    assert!(refusal.why.contains(&ann.0.to_string()), "the refusal names the payer to ask: {}", refusal.why);
    assert_eq!(refused(as_bob(&mut gate, "above his maximum", bobs, 5, at(1_700))).word, core_line::words::OVER_GRANT_MAXIMUM, "his own maximum has not moved");
    done(as_bob(&mut gate, "at his maximum", bobs, 3, at(1_800)));
    let (his, hers) = (line_seen(&mut gate, "bob's line after", bobs, at(1_900)), line_seen(&mut gate, "ann's line after", anns, at(1_910)));
    assert_eq!((his.held, his.spent, hers.held, hers.spent), (0, 3, 0, 0), "spent from his own line only");
}

// ---------------------------------------------------------------------------------------------
// Case 3: the outside answer
// ---------------------------------------------------------------------------------------------

/// The far side of the pack's port, as a host fills it at `open`: it keeps every request it was
/// handed and answers each with the same bytes.
#[derive(Default)]
struct Wire {
    sends: std::sync::Mutex<Vec<Vec<u8>>>,
    /// The far side says every request failed.
    fails: bool,
    /// The far side answers in the contract's form, and says back the header the login was placed in.
    far_answer: bool,
    /// The machine stops while the request is out: the send never comes back.
    stops: bool,
}

impl Wire {
    fn sends(&self) -> usize {
        self.sends.lock().map(|s| s.len()).unwrap_or(0)
    }
}

impl crate::effect::OutsidePort for Wire {
    fn send(&self, _act: Id, request: &[u8]) -> crate::effect::SendOutcome {
        if let Ok(mut sends) = self.sends.lock() {
            sends.push(request.to_vec());
        }
        if self.stops {
            panic!("the machine stops while the request is out");
        }
        if self.fails {
            return crate::effect::SendOutcome::Failed { why: "the far side refused it".into() };
        }
        if self.far_answer {
            let wire = crate::effect::WireRequest::read(request).expect("the port is handed a wire request");
            let placed = wire.header.map(|(_, value)| value).unwrap_or_default();
            let body = [&b"you sent "[..], &placed, b" to ", wire.path.as_bytes()].concat();
            return crate::effect::SendOutcome::Sent { answer: core_pack_api::FarAnswer { status: 200, body, ..Default::default() }.encode() };
        }
        crate::effect::SendOutcome::Sent { answer: core_pack_api::FarAnswer { status: 200, body: b"taken".to_vec(), ..Default::default() }.encode() }
    }
    fn look_up(&self, _act: Id, _request: &[u8]) -> crate::effect::LookUp {
        crate::effect::LookUp::CannotTell
    }
}

fn ports_with(wire: &Arc<Wire>) -> Ports {
    let mut ports = Ports::default();
    ports.outside.insert(WIRE, wire.clone());
    ports
}

// ---------------------------------------------------------------------------------------------
// Card T13: a pack's Grant is bound to the hash it came with
// ---------------------------------------------------------------------------------------------

/// The pack's catalogue row as it stands.
fn catalogue_row(gate: &Gate) -> core_pack::CatalogueRow {
    core_pack::read_row(&gate.store.snapshot(), &PACK).expect("the catalogue reads").expect("the pack has a row").1
}

// ---------------------------------------------------------------------------------------------
// A risky Setting changed by a pack's body inside a person's call
// ---------------------------------------------------------------------------------------------

/// The owner's ruling of 1 Dec 2026 ("a risky Setting is changed by the Owner, or under a Grant of the Owner's that
/// names it"), for an act that runs under more than one holder, through the real Gate: a pack's body calls
/// `setting.set` of a risky key inside a person's call. The act is refused `setting.risky_needs_owner` unless a Grant
/// of the Owner's names the key for EVERY holder on the way: the caller's Grant alone does not carry the pack, and
/// the pack's alone does not carry the caller. An Owner proved at owner grade who calls the pack's verb is not judged
/// as a plain holder (the grade of his proof travels with the body's call), and the act is still not his own: the
/// pack on the way needs its Grant. No ask is opened by any of these.
#[test]
fn a_packs_nested_set_of_a_risky_key_needs_the_owners_grant_for_every_holder_on_the_way() {
    use crate::core_body::part_a::setting::{SET, SlotValue};
    use crate::types::ReceiptEnd;
    use core_decls::grant::Holder;
    let dir = tempfile::tempdir().expect("a temporary folder");
    let mut gate = installed(&dir);
    let vault = crate::open::vault_place();
    let (bob, device, key) = second_person(&mut gate);
    let (bob, pack) = (Holder::person(bob), judge::pack_holder(&PACK));
    // The home pick starts risky: a change of it reaches the key's guard.
    let risky = core_machine::settings::KEY_HOME_PICK;
    let names_key = core_grant::judge::setting_key_power(&risky).expect("the power that names the key");
    let give = |gate: &mut Gate, name: &str, holder: Holder, powers: &[Name], ms: u64| {
        let give = core_grant::fold::Give { holder, role: None, powers: powers.iter().cloned().collect(), reach: core_grant::Reach::Vault, kind: core_grant::GrantKind::Ordinary, line_maxima: Default::default(), widens: None };
        done(call(gate, name, "grant.give", &give, vault, at(ms)));
    };
    // The ordinary powers, so that only the key's mark is in the way: bob may call the pack's verb and set a Setting, the pack may set one.
    give(&mut gate, "bob's ordinary powers", bob, &[SET_KEY, SET], 1_500);
    give(&mut gate, "the pack's ordinary power", pack, &[SET], 1_510);
    never_asks(&mut gate, core_people::PersonId(bob.id), core_checkin::classes::REVERSIBLE_WORK, at(1_520));
    let set = SlotValue { key: risky.clone(), place: core_setting::SettingPlace::Machine(gate.machine), value: core_decls::setting::Value::Bool(false) };
    let frame = || ActInput { args: postcard::to_allocvec(&set).expect("a test value encodes"), ..ActInput::default() };
    let bob_sets = |gate: &mut Gate, name: &str, ms: u64| call_signed_at(gate, &device, &key, name, &SET_KEY, frame(), vault, at(ms));
    let owner_sets = |gate: &mut Gate, name: &str, ms: u64| call_framed(gate, name, &SET_KEY, frame(), vault, at(ms));
    let needs_owner = |answer: CallAnswer, why: &str| assert_eq!(refused(answer).word, core_setting::words::RISKY_NEEDS_OWNER, "{why}");
    let asks = |gate: &Gate| gate.store.snapshot().scan(&core_checkin::TABLE_ASK, b"").len();
    let asks_before = asks(&gate);

    needs_owner(bob_sets(&mut gate, "no grant names the key", 2_000), "nobody on the way holds a Grant that names the key");
    needs_owner(owner_sets(&mut gate, "the owner, the pack unnamed", 2_010), "a pack inside the Owner's call is not the Owner: it holds no Grant that names the key");

    give(&mut gate, "the key named for the pack", pack, std::slice::from_ref(&names_key), 2_100);
    needs_owner(bob_sets(&mut gate, "the pack's grant alone", 2_110), "the pack's Grant does not carry the person who calls");
    done(owner_sets(&mut gate, "the owner, the pack named", 2_120));

    let pack_named = gate.folded.grant.standing_of(&pack).into_iter().find(|g| g.powers.contains(&names_key)).expect("the pack's Grant that names the key").id;
    done(call(&mut gate, "the pack's grant taken back", "grant.take_back", &core_grant::fold::TakeBack { grant: pack_named }, vault, at(2_200)));
    give(&mut gate, "the key named for bob", bob, std::slice::from_ref(&names_key), 2_210);
    needs_owner(bob_sets(&mut gate, "bob's grant alone", 2_220), "the caller's Grant does not carry the pack on the way");
    needs_owner(owner_sets(&mut gate, "the owner after the take-back", 2_230), "nor does the Owner's proof");

    give(&mut gate, "the key named for the pack again", pack, std::slice::from_ref(&names_key), 2_300);
    done(bob_sets(&mut gate, "every holder is named", 2_310));

    assert_eq!(asks(&gate), asks_before, "a refusal at the door opens no ask, and under the Grants the change asks nobody");
    let sets: Vec<Receipt> = receipts(&gate).into_iter().filter(|r| r.verb == SET).collect();
    assert_eq!(sets.iter().filter(|r| r.end == ReceiptEnd::Applied).count(), 2, "the Owner's and bob's: {sets:?}");
    assert!(sets.iter().all(|r| r.end != ReceiptEnd::Held), "none is held: {sets:?}");
}

// Card T12: what a port call answers, and the envelope a send is bound to.
pub(crate) mod kept;
mod ports;
