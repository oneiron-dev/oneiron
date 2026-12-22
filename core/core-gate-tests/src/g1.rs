//! Gate G1: the four cases the joins of the notions are measured by, each through a real vault in a
//! temporary folder and the four entries only (`open`, `call`, `tick`, `receive`), with the door a
//! host uses to prove the Owner (`Gate::present_signing_key`). Nothing here writes a row by hand;
//! a test reads what landed to check it.
//!
//! The pack is this module's own, `gatecase`: two verbs that put records through Memory's calls,
//! one read that finds and counts them, one job with a power of its own, and one paid verb.

use crate::core_body::part_b::grant::Shown;
use crate::core_body::part_b::line::LineSeen;
use crate::open::{OpenArgs, Start, StoreAt};
use crate::tick::TickBudget;
use crate::types::{CallAnswer, CallId, CallReq, Ports, Receipt, Times};
use crate::{Gate, judge};
use core_base::fingerprint::{Id, Purpose};
use core_base::register::{Name, Refusal};
use core_decls::grant::powers;
use core_decls::schedule::{JobDecl, When};
use core_grant::GrantState;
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

fn due_key() -> core_schedule::DueKey {
    core_schedule::DueKey::new(SWEEP, None)
}

fn receipts(gate: &Gate) -> Vec<Receipt> {
    gate.store.snapshot().scan(&crate::kinds::TABLE_RECEIPT, b"").into_iter().filter_map(|(_, row)| row.read_in_form().ok()).collect()
}

// ---------------------------------------------------------------------------------------------
// Case 1: the install
// ---------------------------------------------------------------------------------------------

/// G1 case 1: a pack is installed and its job runs at the first tick, with no Grant given by hand
/// and no reopen, under the pack's power alone. The install's own commit gives the pack the part
/// of the Grant it asks that the installer holds; the commit that puts its declaration in force
/// holds the first due row of its job; the firing is judged under the job's declared power from
/// the pack's own Grant (the pack holds no power of the verb's name).
#[test]
fn g1_1_an_installed_pack_runs_its_job_at_the_first_tick_under_its_own_power() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let mut gate = installed(&dir);
    let pack = judge::pack_holder(&PACK);
    let shown: Shown = done_as(call(&mut gate, "show", "grant.show", &(), crate::open::vault_place(), at(1_200)));
    let own: Vec<_> = shown.grants.iter().filter(|(g, s)| g.holder == pack && *s == GrantState::Standing).collect();
    assert_eq!(own.len(), 1, "the install gave the pack one Grant of its own: {:?}", shown.grants);
    assert_eq!(own[0].0.powers, declaration().grant_asked.powers, "exactly what it asked, which the Owner holds");
    assert!(gate.store.snapshot().get(&due_key().row_key()).is_some(), "the job's first due row is in the commit that put the pack in force");
    assert!(!receipts(&gate).iter().any(|r| r.verb.as_str() == "pack.lift_hold"), "nobody lifted a hold: the tick ran the owed test run");
    assert!(gate.store.markers(&core_pack::WORK_TEST_RUN).is_empty(), "and the mark of the owed test run is cleared");
    let row = catalogue_row(&gate);
    assert_eq!(row.verdict.map(|v| (v.hash, v.passed)), Some((declaration().content_hash(), true)), "the tick recorded the verdict of the code in force");

    let report = gate.tick(at(2_000), TickBudget::default());
    assert!(report.refused.is_empty(), "{:?}", report.refused);
    assert!(gate.store.snapshot().get(&mark_key("swept")).is_some(), "the job ran at the first tick");
    let fired: Vec<Receipt> = receipts(&gate).into_iter().filter(|r| r.verb == SWEEP && r.actor == pack).collect();
    assert!(!fired.is_empty(), "the firing is the pack's own act");
    assert!(fired.iter().all(|r| r.under.contains(&own[0].0.id.0)), "under the pack's own Grant: {fired:?}");
}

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

/// The gatecase body under another pin: a build that carries the body of that version only.
struct BodyOf(Pin);

impl CompiledBody for BodyOf {
    fn pin(&self) -> Pin {
        self.0.clone()
    }
    fn call(&self, name: &Name, cx: &ActContext, view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        Body.call(name, cx, view, input, core)
    }
    fn hook(&self, hook: &Name, cx: &ActContext, view: &dyn View, point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Body.hook(hook, cx, view, point)
    }
}

/// Card T13, PK-2: the tick runs the first OWED pin whose body this build carries. The code in force owes its run on a
/// build that carries only the upgrade's body: the upgrade is run and the mark stays for the code in force. On a build
/// that carries both, the next tick runs the code in force, and no mark is left.
#[test]
fn t13_an_owed_run_whose_body_is_elsewhere_starves_no_run_behind_it() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let mut later = declaration();
    later.version = Version::new(1, 1, 0);
    let mut gate = install_declaration(open_carrying(&dir, at(1_000), Ports::default(), vec![Arc::new(BodyOf(later.pin()))]));
    done(call_framed(&mut gate, "upgrade", &Name::new("pack.upgrade"), ActInput { args: later.encode(), ..ActInput::default() }, crate::open::vault_place(), at(1_105)));
    for ms in [1_110, 1_120] {
        let report = gate.tick(at(ms), TickBudget::default());
        assert!(report.refused.is_empty(), "{:?}", report.refused);
    }
    let row = catalogue_row(&gate);
    assert_eq!(row.upgrade.and_then(|u| u.verdict).map(|v| (v.hash, v.passed)), Some((later.content_hash(), true)), "the upgrade was run");
    assert_eq!(row.verdict, None, "the code in force waits for a build that carries its body");
    assert_eq!(gate.store.markers(&core_pack::WORK_TEST_RUN).len(), 1, "and its mark stays");
    drop(gate);

    let mut gate = open_carrying(&dir, at(1_200), Ports::default(), vec![Arc::new(Body), Arc::new(BodyOf(later.pin()))]);
    let report = gate.tick(at(1_210), TickBudget::default());
    assert!(report.refused.is_empty(), "{:?}", report.refused);
    let row = catalogue_row(&gate);
    assert_eq!(row.verdict.map(|v| (v.hash, v.passed)), Some((declaration().content_hash(), true)), "the code in force was run");
    assert!(gate.store.markers(&core_pack::WORK_TEST_RUN).is_empty(), "no owed pin is left, and the mark is gone");
}

/// G1 case 1, the other side: the pack's Grant is live. Taken back by the Owner before the tick,
/// the job does not run.
#[test]
fn g1_1_a_pack_whose_grant_was_taken_back_does_not_run_its_job() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let mut gate = candidate(&dir, Ports::default());
    let pack = judge::pack_holder(&PACK);
    let shown: Shown = done_as(call(&mut gate, "show", "grant.show", &(), crate::open::vault_place(), at(1_200)));
    let (grant, _) = shown.grants.into_iter().find(|(g, _)| g.holder == pack).expect("the pack's own Grant");
    let back = core_grant::fold::TakeBack { grant: grant.id };
    done(call(&mut gate, "take back", "grant.take_back", &back, crate::open::vault_place(), at(1_300)));
    // The tick's test run brings the pack into force and its job falls due: the firing is tried and refused.
    let report = gate.tick(at(2_000), TickBudget::default());
    assert!(gate.store.snapshot().get(&due_key().row_key()).is_some(), "the pack is in force and its job is armed");
    assert!(report.refused.iter().any(|r| r.word == core_grant::words::MISSING_POWER), "the firing reached Grant and was refused: {:?}", report.refused);
    assert!(gate.store.snapshot().get(&mark_key("swept")).is_none(), "no power, no run");
}

/// Card T13, the hook's note: what a hook adds to an act is kept on the act's measurement row, written
/// in the act's own commit beside its receipt, with the hook's name; the receipt holds no note. No
/// steady clock is handed in, so the hook's length reads "not measured", never zero.
#[test]
fn t13_a_hooks_note_is_kept_on_the_acts_measurement_row_and_not_on_its_receipt() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let mut gate = installed(&dir);
    let (_, receipt) = done(call(&mut gate, "noted", WRITE.as_str(), &"north harbor".to_string(), home(), at(2_000)));
    let row = crate::call::read_measurement(&gate.store.snapshot(), &receipt.call).expect("the act has a measurement row");
    assert_eq!(row.hooks.len(), 1, "{row:?}");
    assert_eq!(row.hooks[0].hook, NOTED);
    assert!(row.hooks[0].note.starts_with("an input of "), "{:?}", row.hooks[0].note);
    assert_eq!(row.hooks[0].took.micros(), None, "not measured");
    assert!(receipt.changed.contains(&crate::call::measurement_key(&receipt.call)), "the row landed in the act's own commit");
    assert!(!format!("{receipt:?}").contains("an input of "), "the receipt holds no note");
    let (_, plain) = done(call(&mut gate, "counted", COUNT.as_str(), &"harbor".to_string(), home(), at(2_100)));
    assert!(crate::call::read_measurement(&gate.store.snapshot(), &plain.call).is_none(), "an act no hook noted writes no row");
}

// ---------------------------------------------------------------------------------------------
// Case 2: two records
// ---------------------------------------------------------------------------------------------

fn found_and_counted(gate: &mut Gate, name: &str, t: Times) -> (u32, u32) {
    done_as(call(gate, name, COUNT.as_str(), &"harbor".to_string(), home(), t))
}

/// G1 case 2: two records in one batch are both found (the one plain search) and counted (the
/// read by kind and place); two writes one after the other at one place are both found and counted.
#[test]
fn g1_2_two_records_in_one_batch_and_two_writes_at_one_place_are_found_and_counted() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let mut gate = installed(&dir);
    done(call(&mut gate, "pair", PAIR.as_str(), &("north harbor".to_string(), "south harbor".to_string()), home(), at(2_000)));
    assert_eq!(found_and_counted(&mut gate, "after the pair", at(2_100)), (2, 2), "two records of one batch");
    done(call(&mut gate, "third", WRITE.as_str(), &"east harbor".to_string(), home(), at(2_200)));
    done(call(&mut gate, "fourth", WRITE.as_str(), &"west harbor".to_string(), home(), at(2_300)));
    assert_eq!(found_and_counted(&mut gate, "after two writes", at(2_400)), (4, 4), "two writes one after the other at one place");
}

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

/// A sure-model port that counts the questions it is asked and is never sure.
#[derive(Default)]
struct CountingModel(std::sync::atomic::AtomicUsize);

impl core_checkin::port::DecisionModel for CountingModel {
    fn answer(&self, _: &core_checkin::port::TypedQuestion) -> core_checkin::port::TypedAnswer {
        self.0.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        core_checkin::port::TypedAnswer::Abstain
    }
}

thread_local! {
    /// Whether `gatecase.post` reads its frame: a test turns it off to stand for a row held before TRUST-N7's check.
    static POST_READS: std::cell::Cell<bool> = const { std::cell::Cell::new(true) };
}

/// TRUST-N7 4b, the lead's ruling (a row held before 4a): a held send whose body refuses it at the resume while its
/// pack can no longer read the frame ends there, and no held row keeps the frame.
#[test]
fn a_held_act_its_pack_no_longer_reads_ends_at_its_refused_resume_and_keeps_no_frame() {
    use crate::core_body::part_b::checkin::AnswerArgs;
    use crate::kinds::TABLE_HELD;
    let dir = tempfile::tempdir().expect("a temporary folder");
    let mut gate = installed_with(&dir, Ports::default());
    let CallAnswer::Held { held, .. } = fire(&mut gate, "a send held before the check", &POST, at(2_000)) else { panic!("the job's send is held") };
    POST_READS.with(|reads| reads.set(false));
    let (row, _) = crate::call::read_held(&gate.store.snapshot(), &held).expect("the held act is a row");
    let go = AnswerArgs { ask: row.ask, reply: core_checkin::Reply::ApproveOnce, proof: core_checkin::ProofKind::ConfirmByHand, effect: row.effect };
    done(call(&mut gate, "go", "checkin.answer", &go, crate::open::vault_place(), at(2_100)));
    let _ = gate.tick(at(2_200), TickBudget::default());
    POST_READS.with(|reads| reads.set(true));
    assert!(gate.store.snapshot().scan(&TABLE_HELD, &[]).is_empty(), "no held row keeps the frame");
}

/// TRUST-N7 (lead 1): a frame the verb's own pack cannot read as its input form is refused before the hold, with
/// `gate.input_unreadable`, and no held row keeps it; the same send with a frame it reads is held for its ask.
#[test]
fn a_frame_its_pack_cannot_read_is_refused_before_the_hold_and_never_held() {
    use crate::kinds::TABLE_HELD;
    let dir = tempfile::tempdir().expect("a temporary folder");
    let mut gate = installed_with(&dir, Ports::default());
    let call = CallId::of(&[b"a send with a frame post does not read"]);
    let input = ActInput { args: b"a text where nothing is read".to_vec(), ..ActInput::default() }.encode();
    let req = CallReq { call, verb: POST, input, presented: core_people::Presented::OneMachine, for_whom: None, place: home() };
    let origin = crate::types::Origin::Job { pack: PACK, job: POST, work: Id::of(Purpose::new("test.gate.g1"), &[b"unreadable"]) };
    match crate::call::run(&mut gate, req, origin, at(2_000)) {
        CallAnswer::Refused { refusal, .. } => assert_eq!(refusal.word, crate::words::INPUT_UNREADABLE, "{refusal}"),
        other => panic!("refused before the hold: {other:?}"),
    }
    assert!(gate.store.snapshot().scan(&TABLE_HELD, &[]).is_empty(), "nothing of the frame is held");
    assert!(matches!(fire(&mut gate, "a send post reads", &POST, at(2_100)), CallAnswer::Held { .. }), "a frame it reads is held for its ask");
}

/// Card T13 ("A job under the pack's Grant does reversible work with no ask, and tells") and card T10 (a row of
/// the Owner's decides): the standing Grant is a default for the pack's reversible work, not a way round Check-in.
/// A job whose act is a send is held though the pack holds the job's power; so is a job whose verb, of the class
/// reversible work, declares its work one-way; the job's reversible work goes with a receipt that names the pack
/// and its Grant; the Owner's row "always ask" holds it; with the row taken away it goes again. The sure-model
/// port a host plugged is asked by none of these: no mode in force here is "ask when unsure".
#[test]
fn t13_a_packs_job_asks_for_a_send_and_for_reversible_work_the_owners_row_holds() {
    use crate::types::ReceiptEnd;
    let dir = tempfile::tempdir().expect("a temporary folder");
    let model = Arc::new(CountingModel::default());
    let mut gate = installed_with(&dir, Ports { sure_model: Some(model.clone()), ..Ports::default() });
    let pack = judge::pack_holder(&PACK);
    let held = |answer: CallAnswer, what: &str| match answer {
        CallAnswer::Held { receipt, .. } => receipt,
        other => panic!("{what}: not held: {other:?}"),
    };

    let send = held(fire(&mut gate, "a send by the job", &POST, at(2_000)), "the job's send");
    assert_eq!((send.end, send.actor), (ReceiptEnd::Held, pack), "the pack holds the job's power, and a send still asks");
    assert!(gate.store.snapshot().get(&mark_key("posted")).is_none(), "nothing of the send yet");

    let one_way = held(fire(&mut gate, "one-way work by the job", &ONCE, at(2_050)), "the job's one-way work");
    assert_eq!((one_way.end, one_way.actor), (ReceiptEnd::Held, pack), "a verb that declares its work one-way is not reversible work, whatever its class");
    assert!(gate.store.snapshot().get(&mark_key("once")).is_none(), "nothing of it yet");

    let shown: Shown = done_as(call(&mut gate, "show", "grant.show", &(), crate::open::vault_place(), at(2_080)));
    let own = shown.grants.iter().find(|(g, s)| g.holder == pack && *s == GrantState::Standing).map(|(g, _)| g.id.0).expect("the pack's own Grant");
    let (_, went) = done(fire(&mut gate, "a sweep by the job", &SWEEP, at(2_100)));
    assert_eq!((went.end, went.actor), (ReceiptEnd::Applied, pack), "reversible work goes, and its receipt names the pack");
    assert_eq!(went.under, vec![own], "and the Grant that came with the pack's install");
    assert_eq!(model.0.load(std::sync::atomic::Ordering::SeqCst), 0, "the model's port was asked at no firing: never-ask and always-ask read no answer");

    let row = policy_row(&mut gate, core_people::PersonId(pack.id), core_checkin::classes::REVERSIBLE_WORK, core_checkin::Mode::AlwaysAsk, at(2_200));
    let asked = held(fire(&mut gate, "a sweep the Owner's row holds", &SWEEP, at(2_300)), "the job's reversible work under the row");
    assert_eq!(asked.end, ReceiptEnd::Held, "the Owner's row \"always ask\" holds the pack's reversible work");

    let clear = crate::core_body::part_b::checkin::ModeChange::Clear(row);
    let _ = call(&mut gate, "the row is taken away", "checkin.write_mode_row", &clear, crate::open::vault_place(), at(2_400));
    assert!(core_checkin::read_mode_rows(&gate.store.snapshot()).rows.iter().all(|r| r.id != row), "the row is gone");
    let (_, again) = done(fire(&mut gate, "a sweep with the row gone", &SWEEP, at(2_500)));
    assert_eq!(again.end, ReceiptEnd::Applied, "with the row taken away it goes again");
}

/// "A judgement takes values, not handles", at the sure-model port: the door asks the port a host plugged, once, for
/// a write whose mode composed is "ask when unsure" (`judge::reads_a_model`), and hands the judgement its answer; a
/// model that is not sure makes the act ask. With the Owner's row turned to "never ask" the same work goes and the
/// port is not called again.
#[test]
fn the_door_asks_the_sure_model_port_once_and_only_under_ask_when_unsure() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let model = Arc::new(CountingModel::default());
    let mut gate = installed_with(&dir, Ports { sure_model: Some(model.clone()), ..Ports::default() });
    let pack = core_people::PersonId(judge::pack_holder(&PACK).id);
    let asked = || model.0.load(std::sync::atomic::Ordering::SeqCst);

    policy_row(&mut gate, pack, core_checkin::classes::REVERSIBLE_WORK, core_checkin::Mode::AskWhenUnsure, at(2_000));
    let unsure = fire(&mut gate, "a sweep under ask when unsure", &SWEEP, at(2_100));
    assert!(matches!(unsure, CallAnswer::Held { .. }), "a model that is not sure makes the act ask: {unsure:?}");
    assert_eq!(asked(), 1, "the port is asked once for the act");

    policy_row(&mut gate, pack, core_checkin::classes::REVERSIBLE_WORK, core_checkin::Mode::NeverAsk, at(2_200));
    done(fire(&mut gate, "a sweep under never ask", &SWEEP, at(2_300)));
    assert_eq!(asked(), 1, "under \"never ask\" no answer is read, so the port is not called");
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

/// Need G1, the second reading, a medium finding: an inner act that journals an effect outside keeps its BODY'S OWN
/// output for the body that called it. The outer act refuses after its inner act answered; the tick sends the
/// request and records its outcome; the outer act is called again and its body runs again. It is handed the same
/// bytes as the first time, not the intent's outcomes in their place, and nothing is sent a second time.
#[test]
fn g1_an_inner_act_that_sent_gives_its_bodys_own_output_again_after_its_outcome() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let wire = Arc::new(Wire::default());
    let mut gate = installed_with(&dir, ports_with(&wire));
    let relay = |gate: &mut Gate, ms: u64| match call(gate, "relay out", RELAY_OUT.as_str(), &"hello".to_string(), home(), at(ms)) {
        CallAnswer::Refused { refusal, .. } => refusal.why,
        other => panic!("the outer act refuses after its inner act answered: {other:?}"),
    };
    let first = relay(&mut gate, 2_000);
    assert!(first.starts_with("the inner act answered"), "{first}");
    for t in [2_100, 2_200, 2_300] {
        let _ = gate.tick(at(t), TickBudget::default());
    }
    assert_eq!(wire.sends(), 1, "the inner act's request was sent, once");
    assert_eq!(receipts(&gate).iter().filter(|r| r.end == crate::types::ReceiptEnd::OutcomeRecorded).count(), 1, "its outcome is recorded");
    assert_eq!(relay(&mut gate, 2_400), first, "the outer body, run again, is handed the inner body's own output");
    let _ = gate.tick(at(2_500), TickBudget::default());
    assert_eq!(wire.sends(), 1, "and nothing is sent a second time");
}

/// G1 case 3, the outside answer: the request is journalled with the act before anything is sent;
/// the tick sends it once through the port the host handed in at `open`; the observed outcome and
/// the mark that owes its delivery are there together; the vault is closed and opened again; the
/// next tick tells the pack once, at the entry its verb declared; a repeat of the act sends nothing;
/// and no caller reaches the entry.
#[test]
fn g1_3_the_pack_hears_one_outside_answer_once_across_a_reopen() {
    use crate::types::ReceiptEnd;
    let dir = tempfile::tempdir().expect("a temporary folder");
    let wire = Arc::new(Wire::default());
    let mut gate = installed_with(&dir, ports_with(&wire));
    let (_, receipt) = done(call(&mut gate, "ask", ASK_OUT.as_str(), &"hello".to_string(), home(), at(2_000)));
    assert_eq!(receipt.end, ReceiptEnd::IntentWritten, "the bound request is journalled with the act");
    assert_eq!(wire.sends(), 0, "nothing leaves inside the call");
    let report = gate.tick(at(2_100), TickBudget::default());
    assert!(report.refused.is_empty(), "{:?}", report.refused);
    assert_eq!(wire.sends(), 1, "sent once, after the act's commit");
    assert_eq!(receipts(&gate).iter().filter(|r| r.end == ReceiptEnd::OutcomeRecorded).count(), 1, "the outcome is recorded");
    // Card T12: the mark that an outcome is owed to the pack is work in Run.
    assert_eq!(core_run::outcomes_owed(&gate.store.snapshot()).len(), 1, "and its delivery is owed by the same commit");
    assert!(gate.store.snapshot().get(&mark_key("outcome")).is_none(), "the pack has not heard it yet");
    drop(gate);

    let after = Arc::new(Wire::default());
    let mut gate = open(&dir, at(3_000), ports_with(&after));
    for t in [3_100, 3_200, 3_300] {
        let report = gate.tick(at(t), TickBudget::default());
        assert!(report.refused.is_empty(), "{:?}", report.refused);
    }
    let heard: (u32, Vec<u8>) = gate.store.snapshot().get(&mark_key("outcome")).and_then(|r| r.read()).expect("the pack heard the outcome");
    assert_eq!(heard, (0, b"taken".to_vec()), "the request's number within its act, and the far side's answer");
    let told: Vec<Receipt> = receipts(&gate).into_iter().filter(|r| r.verb == OUTCOME).collect();
    assert_eq!(told.len(), 1, "told once, across the reopen: {told:?}");
    assert_eq!((told[0].end, told[0].actor), (ReceiptEnd::Applied, judge::pack_holder(&PACK)), "an act of the pack's own");
    assert!(core_run::outcomes_owed(&gate.store.snapshot()).is_empty(), "the owed work is ended");

    let _ = call(&mut gate, "ask", ASK_OUT.as_str(), &"hello".to_string(), home(), at(3_400));
    let _ = gate.tick(at(3_500), TickBudget::default());
    assert_eq!(wire.sends() + after.sends(), 1, "a repeat of the act sends nothing");
    let claim = core_pack_api::OutcomeTold { act: Id::of(Purpose::new("test.gate.g1"), &[b"an act"]), request: 0, port: WIRE, outcome: core_pack_api::OutsideOutcome::Sent { answer: b"sent".to_vec() } };
    assert_eq!(refused(call(&mut gate, "claim sent", OUTCOME.as_str(), &claim, home(), at(3_600))).word, crate::words::NO_SUCH_VERB, "no caller can claim an outcome");
}

/// Card T12, the other outcomes: a request the far side refused is recorded as failed and owed to the
/// pack as a sent one is; the pack hears it once, with the word it failed with, and the mark leaves in
/// the entry's own commit (the tick makes no commit of its own to clear it).
#[test]
fn g1_3_the_pack_hears_a_failed_outcome_once_and_the_mark_leaves_with_the_entrys_commit() {
    use crate::types::ReceiptEnd;
    let dir = tempfile::tempdir().expect("a temporary folder");
    let wire = Arc::new(Wire { fails: true, ..Wire::default() });
    let mut gate = installed_with(&dir, ports_with(&wire));
    done(call(&mut gate, "ask", ASK_OUT.as_str(), &"hello".to_string(), home(), at(2_000)));
    for t in [2_100, 2_200, 2_300] {
        let _ = gate.tick(at(t), TickBudget::default());
    }
    assert_eq!(wire.sends(), 1, "sent once");
    let heard: (u32, Vec<u8>) = gate.store.snapshot().get(&mark_key("outcome")).and_then(|r| r.read()).expect("the pack heard the failed outcome");
    assert_eq!(heard, (0, crate::effect::words::SEND_FAILED.as_str().as_bytes().to_vec()), "the request's number and the word it failed with");
    let all = receipts(&gate);
    let told: Vec<&Receipt> = all.iter().filter(|r| r.verb == OUTCOME).collect();
    assert_eq!(told.len(), 1, "told once: {told:?}");
    assert_eq!(told[0].end, ReceiptEnd::Applied);
    assert!(core_run::outcomes_owed(&gate.store.snapshot()).is_empty(), "the owed work is ended");
    assert!(!all.iter().any(|r| r.verb == crate::kinds::WORK_OUTCOME_OWED), "by the entry's own commit: the tick made none of its own to clear it");
}

/// Card T12 ("Pack off, no body here, batch refused: the outcome stands and the mark waits"): an ask is not one of
/// the ways the mark waits. The Owner's row says "always ask" for the pack's reversible work, which is the class of
/// its entry; the outcome is still told once, with no held act, and the owed work ends. The act that sent was the
/// one asked about.
#[test]
fn t12_an_outcome_is_told_once_though_the_owners_row_says_always_ask() {
    use crate::types::ReceiptEnd;
    let dir = tempfile::tempdir().expect("a temporary folder");
    let wire = Arc::new(Wire::default());
    let mut gate = installed_with(&dir, ports_with(&wire));
    let pack = judge::pack_holder(&PACK);
    policy_row(&mut gate, core_people::PersonId(pack.id), core_checkin::classes::REVERSIBLE_WORK, core_checkin::Mode::AlwaysAsk, at(1_900));
    assert!(matches!(fire(&mut gate, "a sweep the row holds", &SWEEP, at(1_950)), CallAnswer::Held { .. }), "the row holds the pack's own job");
    done(call(&mut gate, "ask", ASK_OUT.as_str(), &"hello".to_string(), home(), at(2_000)));
    for t in [2_100, 2_200, 2_300] {
        let _ = gate.tick(at(t), TickBudget::default());
    }
    let told: Vec<Receipt> = receipts(&gate).into_iter().filter(|r| r.verb == OUTCOME).collect();
    assert_eq!(told.iter().map(|r| r.end).collect::<Vec<_>>(), vec![ReceiptEnd::Applied], "told once, and never held: {told:?}");
    assert!(gate.store.snapshot().get(&mark_key("outcome")).is_some(), "the pack heard it");
    assert!(core_run::outcomes_owed(&gate.store.snapshot()).is_empty(), "the owed work is ended by the entry that ran");
}

/// Card T12, the entry the core does not call: an entry that reaches a guarded effect would need an ask, and an
/// outcome is told with no ask. It is refused with the door's own word; it is neither held nor run, and the
/// outcome is not marked delivered: no receipt says the entry was applied, and the pack's row is not written.
#[test]
fn t12_an_outcome_entry_that_reaches_a_guarded_effect_is_refused_and_the_outcome_is_not_delivered() {
    use crate::types::ReceiptEnd;
    let dir = tempfile::tempdir().expect("a temporary folder");
    let wire = Arc::new(Wire::default());
    let mut gate = installed_with(&dir, ports_with(&wire));
    done(call(&mut gate, "ask guarded", ASK_GUARDED.as_str(), &"hello".to_string(), home(), at(2_000)));
    let mut words = Vec::new();
    let mut owed_after_the_first_try = None;
    for t in [2_100, 2_200, 2_300] {
        words.extend(gate.tick(at(t), TickBudget::default()).refused.into_iter().map(|r| r.word));
        if !words.is_empty() && owed_after_the_first_try.is_none() {
            owed_after_the_first_try = Some(core_run::outcomes_owed(&gate.store.snapshot()).len());
        }
    }
    assert_eq!(wire.sends(), 1, "the request was sent once");
    assert!(words.contains(&crate::call::words::OUTCOME_ENTRY_GUARDED), "the entry is refused with the door's word: {words:?}");
    assert_eq!(owed_after_the_first_try, Some(1), "the refused try leaves the outcome owed: the mark waits");
    let all = receipts(&gate);
    let of_entry: Vec<&Receipt> = all.iter().filter(|r| r.verb == OUTCOME_GUARDED).collect();
    assert!(of_entry.iter().all(|r| r.end == ReceiptEnd::Refused), "neither held nor applied: {of_entry:?}");
    assert!(gate.store.snapshot().scan(&crate::kinds::TABLE_HELD, b"").is_empty(), "no act is held");
    assert!(gate.store.snapshot().get(&mark_key("outcome")).is_none(), "the entry never ran");
}

/// The vault of the held call: a second person, Bob, calls the outer act; its inner act is held for
/// an ask (the Owner's row asks before his reversible work; his outer act, of a send's class, does
/// not ask); the Owner gives the go and one tick resumes the inner act. The inner act's call id,
/// with what Bob's device needs to call again.
fn inner_act_held_then_resumed(dir: &tempfile::TempDir) -> (Gate, Keystore, core_secret::KeyHandle, CallId) {
    use crate::core_body::part_b::checkin::AnswerArgs;
    use crate::types::ReceiptEnd;
    let mut gate = installed(dir);
    let vault = crate::open::vault_place();
    let (bob, device, key) = second_person(&mut gate);
    let give = core_grant::fold::Give {
        holder: core_decls::grant::Holder::person(bob),
        role: None,
        powers: [OUTER, WRITE].into_iter().collect(),
        reach: core_grant::Reach::At(home()),
        kind: core_grant::GrantKind::Ordinary,
        line_maxima: Default::default(),
        widens: None,
    };
    done(call(&mut gate, "give bob", "grant.give", &give, vault, at(1_500)));
    never_asks(&mut gate, bob, core_checkin::classes::OUTBOUND_SEND, at(1_510));
    always_asks(&mut gate, bob, core_checkin::classes::REVERSIBLE_WORK, at(1_520));

    let CallAnswer::Held { receipt: outer, .. } = outer_as(&mut gate, &device, &key, at(2_100)) else { panic!("the outer act is kept waiting, not refused") };
    let held: Vec<Receipt> = receipts(&gate).into_iter().filter(|r| r.verb == WRITE && r.end == ReceiptEnd::Held).collect();
    assert_eq!(held.len(), 1, "the inner act is held for its ask, once: {held:?}");
    let inner = held[0].call;
    let (waiting, _) = crate::call::read_waiting(&gate.store.snapshot(), &judge::held_of(inner)).expect("the outer act is a row that waits on the held inner act");
    assert_eq!((waiting.call, outer.end), (outer.call, ReceiptEnd::Held), "the row is the outer act, and its receipt says it is held");
    assert!(!gate.store.snapshot().scan(&TABLE_RECORD, b"").into_iter().any(|(_, row)| row.kind == NOTE), "nothing is written while it waits");

    let (row, _) = crate::call::read_held(&gate.store.snapshot(), &judge::held_of(inner)).expect("the held inner act is a row");
    let go = AnswerArgs { ask: row.ask, reply: core_checkin::Reply::ApproveOnce, proof: core_checkin::ProofKind::ConfirmByHand, effect: row.effect };
    done(call(&mut gate, "go", "checkin.answer", &go, vault, at(2_300)));
    let report = gate.tick(at(2_400), TickBudget::default());
    assert!(report.refused.is_empty(), "{:?}", report.refused);
    (gate, device, key, inner)
}

/// The outer act, called by the second person's device: the same call each time.
fn outer_as(gate: &mut Gate, device: &Keystore, key: &core_secret::KeyHandle, t: Times) -> CallAnswer {
    let args = postcard::to_allocvec(&"inner harbor".to_string()).expect("a test value encodes");
    call_signed(gate, device, key, "outer", &OUTER, ActInput { args, ..ActInput::default() }, t)
}

/// One inner act was started, and it was applied once: one record.
fn one_inner_act_applied_once(gate: &Gate, inner: CallId) {
    let inner_acts: Vec<Receipt> = receipts(gate).into_iter().filter(|r| r.verb == WRITE).collect();
    assert!(inner_acts.iter().all(|r| r.call == inner), "every receipt of the inner verb is the same act: {inner_acts:?}");
    assert_eq!(inner_acts.iter().filter(|r| r.end == crate::types::ReceiptEnd::Applied).count(), 1, "applied once");
    let notes = gate.store.snapshot().scan(&TABLE_RECORD, b"").into_iter().filter(|(_, row)| row.kind == NOTE).count();
    assert_eq!(notes, 1, "one record, written once");
}

/// G1 case 3, the held call: an inner act that is held keeps its identity across the answer. The
/// outer act is told which act it waits on; after the go and the tick, the outer act, run again by
/// its caller, is given the SAME inner act, done.
#[test]
fn g1_3_a_held_inner_call_is_the_same_act_when_its_caller_runs_again_after_the_answer() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let (mut gate, device, key, inner) = inner_act_held_then_resumed(&dir);
    let (output, _) = done(outer_as(&mut gate, &device, &key, at(2_500)));
    assert_eq!(output, b"the inner act is done".to_vec(), "the caller, run again, is given its inner act done");
    one_inner_act_applied_once(&gate, inner);
}

/// G1 case 3, the held call, the Gate's own half: the outer act is kept waiting on its inner act, and
/// the tick that resumes the inner act runs the outer act's body again, with no second call of the host.
#[test]
fn g1_3_a_held_inner_call_resumes_as_the_same_act() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let (gate, _, _, inner) = inner_act_held_then_resumed(&dir);
    let outer = receipts(&gate).into_iter().filter(|r| r.verb == OUTER && r.end == crate::types::ReceiptEnd::Applied).count();
    assert_eq!(outer, 1, "the tick ran the outer act's body again and it is done");
    one_inner_act_applied_once(&gate, inner);
    assert!(crate::call::read_waiting(&gate.store.snapshot(), &judge::held_of(inner)).is_none(), "the row that kept the outer act left with its commit");
    assert!(gate.store.markers(&crate::kinds::WORK_INNER_DECIDED).is_empty(), "and so did the tick's mark");
}

/// The other end of the held call: the Owner denies the inner act. The tick drops it and runs the outer
/// act's body again; the body is refused that same inner act with the word of the denial, the outer act
/// ends refused, and nothing waits. No second inner act is started and nothing is written.
#[test]
fn g1_3_a_denied_inner_call_ends_the_outer_act_that_waited_on_it() {
    use crate::core_body::part_b::checkin::AnswerArgs;
    use crate::types::ReceiptEnd;
    let dir = tempfile::tempdir().expect("a temporary folder");
    let mut gate = installed(&dir);
    let vault = crate::open::vault_place();
    let (second, device, key) = second_person(&mut gate);
    let give = core_grant::fold::Give {
        holder: core_decls::grant::Holder::person(second),
        role: None,
        powers: [OUTER, WRITE].into_iter().collect(),
        reach: core_grant::Reach::At(home()),
        kind: core_grant::GrantKind::Ordinary,
        line_maxima: Default::default(),
        widens: None,
    };
    done(call(&mut gate, "give second", "grant.give", &give, vault, at(1_500)));
    never_asks(&mut gate, second, core_checkin::classes::OUTBOUND_SEND, at(1_510));
    always_asks(&mut gate, second, core_checkin::classes::REVERSIBLE_WORK, at(1_520));
    assert!(matches!(outer_as(&mut gate, &device, &key, at(2_100)), CallAnswer::Held { .. }), "the outer act waits");
    let inner = receipts(&gate).into_iter().find(|r| r.verb == WRITE && r.end == ReceiptEnd::Held).expect("the inner act is held").call;
    let (row, _) = crate::call::read_held(&gate.store.snapshot(), &judge::held_of(inner)).expect("the held inner act is a row");
    let deny = AnswerArgs { ask: row.ask, reply: core_checkin::Reply::Deny, proof: core_checkin::ProofKind::ConfirmByHand, effect: row.effect };
    done(call(&mut gate, "deny", "checkin.answer", &deny, vault, at(2_300)));
    let _ = gate.tick(at(2_400), TickBudget::default());

    let all = receipts(&gate);
    let ends = |verb: &Name| all.iter().filter(|r| &r.verb == verb).map(|r| r.end).collect::<Vec<_>>();
    let is = |ends: Vec<ReceiptEnd>, last: ReceiptEnd| ends.len() == 2 && ends.contains(&ReceiptEnd::Held) && ends.contains(&last);
    assert!(is(ends(&WRITE), ReceiptEnd::Dropped), "one inner act, held and dropped; none started again: {:?}", ends(&WRITE));
    assert!(is(ends(&OUTER), ReceiptEnd::Refused), "the outer act was run again by the tick and ended refused: {:?}", ends(&OUTER));
    let dropped_with = all.iter().find(|r| r.verb == WRITE && r.end == ReceiptEnd::Dropped).and_then(|r| r.word.clone());
    let refused_with = all.iter().find(|r| r.verb == OUTER && r.end == ReceiptEnd::Refused).and_then(|r| r.word.clone());
    assert_eq!(refused_with, dropped_with, "the body was refused its inner act with the word that act was dropped with");
    assert!(crate::call::read_waiting(&gate.store.snapshot(), &judge::held_of(inner)).is_none(), "nothing waits");
    assert!(gate.store.markers(&crate::kinds::WORK_INNER_DECIDED).is_empty(), "the tick's mark is cleared");
    assert!(!gate.store.snapshot().scan(&TABLE_RECORD, b"").into_iter().any(|(_, row)| row.kind == NOTE), "nothing was written");
}

// ---------------------------------------------------------------------------------------------
// Card T13: a pack's Grant is bound to the hash it came with
// ---------------------------------------------------------------------------------------------

/// The pack's catalogue row as it stands.
fn catalogue_row(gate: &Gate) -> core_pack::CatalogueRow {
    core_pack::read_row(&gate.store.snapshot(), &PACK).expect("the catalogue reads").expect("the pack has a row").1
}

/// The Grants the pack holds that stand, by Grant's own list.
fn packs_standing_grants(gate: &mut Gate, name: &str, t: Times) -> Vec<core_grant::GrantId> {
    let shown: Shown = done_as(call(gate, name, "grant.show", &(), crate::open::vault_place(), t));
    shown.grants.iter().filter(|(g, s)| g.holder == judge::pack_holder(&PACK) && *s == GrantState::Standing).map(|(g, _)| g.id).collect()
}

/// The door's judgement of the power the pack's job runs under, for the pack acting as itself: the Grants its yes
/// stands on, or the refusal.
fn packs_job_power(gate: &Gate, t: Times) -> Result<Vec<core_grant::GrantId>, Refusal> {
    let read = gate.read_state(t);
    let verb = declaration().verbs.into_iter().find(|v| v.name == SWEEP).expect("the job's verb");
    let power = judge::judge_power_under(&read, &verb, &powers::WORK, core_grant::Reach::At(home()), &judge::ProvedActor::Pack(PACK), None, &home())?;
    Ok(power.allowed.under.iter().filter_map(|u| u.basis.grant()).collect())
}

/// Card T13 ("The Grant and the jobs"): the Grant an install's commit signs for the pack is recorded by the door
/// on the pack's catalogue row against the hash it came with, in that same commit. So a candidate's Grant gives its
/// pack no power until that hash is in force, and a second install of another hash under the same name does not
/// act under the first hash's Grant: its own Grant is recorded against its own hash and counts once that hash is
/// in force.
#[test]
fn t13_a_packs_grant_is_bound_to_the_hash_it_came_with_and_another_hash_does_not_act_under_it() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let vault = crate::open::vault_place();
    let mut gate = candidate(&dir, Ports::default());
    let first_hash = declaration().content_hash();
    let first = packs_standing_grants(&mut gate, "show the first", at(1_105));
    assert_eq!(first.len(), 1, "the install's own commit signed the pack one Grant");
    assert_eq!(catalogue_row(&gate).came_with, [(first[0].0, first_hash)].into_iter().collect(), "recorded against the hash it came with, by the install's commit");
    let inert = packs_job_power(&gate, at(1_106)).expect_err("a candidate's Grant is inert");
    assert_eq!(inert.word, core_grant::words::MISSING_POWER, "a missing power, though the Grant stands");

    let report = gate.tick(at(1_110), TickBudget::default());
    assert!(report.refused.is_empty(), "{:?}", report.refused);
    assert_eq!(packs_job_power(&gate, at(1_120)).expect("the hash is in force"), first, "in force, the pack acts under the Grant that came with its hash");

    // Another hash under the same name: the pack is removed and a later version installed.
    done(call(&mut gate, "remove", "pack.remove", &PACK, vault, at(1_200)));
    let mut later = declaration();
    later.version = Version::new(1, 0, 1);
    let second_hash = later.content_hash();
    assert_ne!(first_hash, second_hash);
    done(call_framed(&mut gate, "install another hash", &Name::new("pack.install"), ActInput { args: later.encode(), ..ActInput::default() }, vault, at(1_300)));
    let second = packs_standing_grants(&mut gate, "show the second", at(1_310));
    assert_eq!(second.len(), 1, "the second install signed a Grant of its own: {second:?}");
    assert_ne!(second, first);
    let row = catalogue_row(&gate);
    assert_eq!(row.came_with, [(first[0].0, first_hash), (second[0].0, second_hash)].into_iter().collect(), "each Grant against the hash it came with");
    assert!(!core_pack::grant_counts(&row, first[0].0), "the first hash's Grant counts for no other hash");
    let inert = packs_job_power(&gate, at(1_320)).expect_err("the second hash is a candidate");
    assert_eq!(inert.word, core_grant::words::MISSING_POWER, "it does not act under the first hash's Grant, and its own is inert until its hash is in force");

    done(call(&mut gate, "lift the hold", "pack.lift_hold", &PACK, vault, at(1_400)));
    let row = catalogue_row(&gate);
    assert!(!core_pack::grant_counts(&row, first[0].0) && core_pack::grant_counts(&row, second[0].0), "in force, its own Grant counts and the first hash's does not");
    assert_eq!(packs_job_power(&gate, at(1_410)).expect("the second hash is in force"), second, "it acts under its own Grant");
}

/// Card T13, the replace: in a rooted vault a replace signs the replacement's own Grant in the replace's own
/// commit, as an install does, after the end of the Grant the replaced candidate held; the door records it against
/// the replacement's hash. The replaced hash's Grant is ended and counts for nothing; the replacement's is inert
/// while its hash is a candidate and is the one the pack acts under once that hash is in force.
#[test]
fn t13_a_replace_signs_the_replacements_grant_and_it_is_bound_to_the_replacements_hash() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let vault = crate::open::vault_place();
    let mut gate = candidate(&dir, Ports::default());
    let first = packs_standing_grants(&mut gate, "show the first", at(1_105));
    let mut later = declaration();
    later.version = Version::new(1, 0, 1);
    done(call_framed(&mut gate, "replace", &Name::new("pack.replace"), ActInput { args: later.encode(), ..ActInput::default() }, vault, at(1_200)));
    let second = packs_standing_grants(&mut gate, "show the second", at(1_210));
    assert_eq!(second.len(), 1, "the replaced candidate's Grant is ended and the replacement holds one of its own: {second:?}");
    assert_ne!(second, first);
    let row = catalogue_row(&gate);
    assert_eq!(row.came_with, [(first[0].0, declaration().content_hash()), (second[0].0, later.content_hash())].into_iter().collect(), "each Grant against the hash it came with");
    assert_eq!(packs_job_power(&gate, at(1_220)).expect_err("the replacement is a candidate").word, core_grant::words::MISSING_POWER);

    done(call(&mut gate, "lift the hold", "pack.lift_hold", &PACK, vault, at(1_300)));
    assert_eq!(packs_job_power(&gate, at(1_310)).expect("the replacement is in force"), second, "it acts under its own Grant");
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
