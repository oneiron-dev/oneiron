//! Exercise pack activation, receipts, spending and outside calls through a rooted vault.

use crate::core_body::part_b::line::{LineSeen, READ};
use crate::tick::TickBudget;
use crate::types::{CallAnswer, CallId, CallReq, Ports, Receipt, Times};
use crate::{Gate, judge};
use core_base::fingerprint::{Id, Purpose};
use core_base::register::{Name, Refusal};
use core_decls::grant::powers;
use core_line::{Unit, UnitClass};
use core_pack_api::{ActInput, Answer, BodyForm, Declaration, EffectDecl, Undo, VerbDecl, Version};
use core_rows::memory::{KIND_ARCHIVE_MARK, KIND_LINEAGE, Source, TABLE_RECORD, WriteContext, Writer, WriterClass};
use core_rows::scope::Place;
use core_rows::store::{Batch, Draft, Indexed, KindDecl, RowKey, Shape, View};
use serde::Serialize;
use std::sync::Arc;

const PACK: Name = Name::new("gatecase");
const NOTE: Name = Name::new("gatecase.note");
const MARK: Name = Name::new("gatecase.mark");
const WRITE: Name = Name::new("gatecase.write");
const BUY: Name = Name::new("gatecase.buy");
const UNIT: Name = Name::new("gatecase.credit");
const OUTCOME: Name = Name::new("gatecase.outcome");
const WIRE: Name = Name::new("gatecase.wire");
const WIRE_SEND: Name = Name::new("gatecase.wire.send");
const WIRE_FETCH: Name = Name::new("gatecase.wire.fetch");
const FETCH: Name = Name::new("gatecase.fetch");
const DRAFT: Name = Name::new("gatecase.draft");
const SEND_DRAFT: Name = Name::new("gatecase.send_draft");
/// The host of the far side the pack's port reaches.
const FAR_HOST: &str = "wire.example";
const KEEP: Name = Name::new("gatecase.keep");
const FORM: Name = Name::new("gatecase.form");
const SET_KEY: Name = Name::new("gatecase.set_key");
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
    let send = core_pack_api::PortOperation::new(WIRE_SEND, core_pack_api::Reach::EffectOutside, FORM, FORM);
    let read = core_pack_api::PortOperation::new(WIRE_FETCH, core_pack_api::Reach::ReadOutside, FORM, FORM);
    d.ports_offered = vec![core_pack_api::PortDecl::new(WIRE, FORM, FORM).with(send).with(read)];
    let fetch = write(FETCH, Undo::ByVerb { verb: FETCH }).calling(WIRE, WIRE_FETCH);
    let draft = write(DRAFT, Undo::ByVerb { verb: DRAFT });
    let mut send_draft = write(SEND_DRAFT, Undo::OneWay).calling(WIRE, WIRE_SEND);
    send_draft.on_outcome = Some(OUTCOME);
    send_draft.reads_recipients = true;
    let outcome = VerbDecl { callers: core_pack_api::Callers::CoreOnly, ..VerbDecl::write(OUTCOME, FORM, FORM, core_checkin::classes::STANDING_GRANT_WORK, Undo::OneWay, &[KEEP]) };
    d.verbs = vec![
        write(WRITE, Undo::ByVerb { verb: WRITE }),
        write(SET_KEY, Undo::ByVerb { verb: SET_KEY }),
        buy,
        fetch,
        draft,
        send_draft,
        outcome,
    ];
    d.requests.shapes = vec![core_pack_api::decls::secret::RequestShape { host: FAR_HOST.into(), method: "GET".into(), path: "/messages".into(), class: core_pack_api::decls::secret::RequestClass::Read }];
    d.grant_asked.powers.insert(powers::WORK);
    d.grant_asked.powers.insert(OUTCOME);
    d
}

fn mark_key(what: &str) -> RowKey {
    RowKey::new(MARK, what.as_bytes().to_vec())
}

fn record(run: &Run) -> Result<Batch, Refusal> {
    let cx = run.cx;
    let kind = declaration().kinds.remove(0);
    let mut new = run.record(cx.act.to_stored().to_vec(), run.args());
    new.source = Source::Generated;
    let cx = WriteContext { writer: Writer { id: cx.actor.id, class: WriterClass::Agent }, at: cx.at };
    run.core.memory().put_record(run.view, &kind, &cx, new).map(|(_, batch)| batch)
}

fn body(run: Run) -> Result<Answer, Refusal> {
    let (cx, core) = (run.cx, run.core);
    let wrote = |batch: Batch| Ok(Answer { batch, ..Answer::default() });
    match run.verb.as_str() {
        "gatecase.write" => wrote(record(&run)?),
        "gatecase.set_key" => match core.call_verb(&crate::core_body::part_a::setting::SET, run.input) {
            core_pack_api::InnerCall::Done(_) | core_pack_api::InnerCall::DoneNotAtHand(_) => Ok(Answer { output: b"the inner act is done".to_vec(), ..Answer::default() }),
            core_pack_api::InnerCall::Held(held) => Ok(Answer::waiting_on(held)),
            core_pack_api::InnerCall::Refused(refusal) => Err(refusal),
        },
        "gatecase.fetch" => {
            let login: Option<(Id, Id)> = run.args();
            let destination = core_pack_api::decls::secret::Destination { host: FAR_HOST.into(), subdomains: false };
            let login = login.map(|(login, account)| core_pack_api::LoginUse { login, account, destination });
            let frame = core_pack_api::RequestFrame { host: FAR_HOST.into(), method: "GET".into(), path: "/messages".into(), login, ..Default::default() };
            let answer = match core.call_port(&core_pack_api::PortCall::new(WIRE, WIRE_FETCH), &frame.encode(), None) {
                core_pack_api::PortAnswer::Answered(answer) => answer,
                core_pack_api::PortAnswer::Refused(refusal) => return Err(refusal),
                _ => panic!("a read outside cannot be journalled"),
            };
            Ok(Answer { output: answer.clone(), batch: Batch::new().put(Draft::of(mark_key("fetched"), MARK, cx.place, &answer)), ..Answer::default() })
        }
        "gatecase.draft" => wrote(Batch::new().put(Draft::of(mark_key("draft"), MARK, cx.place, &run.args::<String>()))),
        "gatecase.send_draft" => {
            // The revision is the caller's: the one that was looked at and approved, not the row's as it is now.
            let to = core_pack_api::Recipient { role: core_pack_api::RecipientRole::To, address: "bob@far.example".into() };
            let account = Id::of(Purpose::new("test.gate.g1"), &[b"the account it leaves from"]);
            let envelope = core_pack_api::BoundEnvelope { row: mark_key("draft"), revision: run.args(), recipients: vec![to], account, attachments: Vec::new() };
            let key = core.call_port(&core_pack_api::PortCall::new(WIRE, WIRE_SEND), b"the draft as it was approved", Some(&envelope)).journalled()?;
            // The act moves its own outgoing row on, as a pack does that writes "sending" on the row it sends.
            let sending = Batch::new().put(Draft::of(mark_key("draft"), MARK, cx.place, &"sending: the draft as it was approved".to_string()));
            Ok(Answer { output: encode(&key.number), batch: sending, ..Answer::default() })
        }
        "gatecase.outcome" => {
            let told: core_pack_api::OutcomeTold = run.args();
            let heard = match told.outcome {
                // The far side's own bytes: the body of the answer in the contract's form.
                core_pack_api::OutsideOutcome::Sent { answer } => core_pack_api::FarAnswer::read(&answer).map_or(answer, |far| far.body),
                core_pack_api::OutsideOutcome::Failed { word } => word.as_str().as_bytes().to_vec(),
                core_pack_api::OutsideOutcome::NotConfirmed => b"not confirmed".to_vec(),
            };
            wrote(Batch::new().put(Draft::of(mark_key("outcome"), MARK, cx.place, &(told.request, heard))))
        }
        "gatecase.buy" => wrote(Batch::new().put(Draft::of(mark_key(&run.args::<String>()), MARK, cx.place, &cx.actor.id))),
        _ => Err(Refusal::new(Name::new("gatecase.no_such_verb"), "not a verb of gatecase")),
    }
}

pub(crate) use crate::laboratory::{at, done, refused};
use crate::laboratory::{Device, Lab, OWNER, Pack, Rooting, Run, done_as, encode, grant_of, open_in, pack_of, plain_input};

/// Install through the Gate before the first tick. Preserve the default check-in policy.
pub(crate) fn with_packs(dir: &tempfile::TempDir, packs: &[Pack]) -> Gate {
    let mut gate = open_in(dir, Rooting::Rooted, packs, &[], Ports::default(), at(1_000));
    assert!(gate.folded.rooted);
    for (n, Pack(declaration, _)) in packs.iter().enumerate() {
        install_pack(&mut gate, declaration, 1_100 + n as u64);
    }
    quiet_tick(&mut gate, 1_150);
    gate
}

pub(crate) fn install_pack(gate: &mut Gate, d: &Declaration, ms: u64) {
    let frame = ActInput { args: d.encode(), ..ActInput::default() };
    done(call_framed(gate, &format!("install {}", d.name), &Name::new("pack.install"), frame, crate::open::vault_place(), at(ms)));
}

pub(crate) fn quiet_tick(gate: &mut Gate, ms: u64) {
    let report = gate.tick(at(ms), TickBudget::default());
    assert!(report.refused.is_empty(), "{:?}", report.refused);
}

fn home() -> Place {
    Place::whole_world(Id::of(Purpose::new("test.gate.g1"), &[b"home world"]))
}

fn open(dir: &tempfile::TempDir, t: Times, ports: Ports) -> Gate {
    open_in(dir, Rooting::Rooted, &[pack_of(declaration(), body)], &[], ports, t)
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
    let args = encode(form);
    call_framed(gate, name, &Name::parse(verb).expect("a verb name"), ActInput { args, ..ActInput::default() }, place, t)
}

fn member_vault() -> (Lab, Device) {
    let mut lab = Lab::bare(Rooting::Rooted, vec![pack_of(declaration(), body)]);
    lab.install_without_tick(&declaration());
    lab.tick_ok();
    let bob = lab.let_in("Bob", &[]);
    lab.asks_first(bob.person, false);
    (lab, bob)
}

fn installed_with(dir: &tempfile::TempDir, ports: Ports) -> Gate {
    let mut gate = open(dir, at(1_000), ports);
    install_pack(&mut gate, &declaration(), 1_100);
    quiet_tick(&mut gate, 1_110);
    gate
}

fn receipts(gate: &Gate) -> Vec<Receipt> {
    gate.store.snapshot().scan(&crate::kinds::TABLE_RECEIPT, b"").into_iter().map(|(_, row)| row.read_in_form().expect("stored receipt")).collect()
}

// A pending upgrade has no local body. Testing the live hash must leave the upgrade's run pending.
#[test]
fn t13_the_tick_tests_the_code_in_force_before_the_upgrade_beside_it() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let mut gate = open(&dir, at(1_000), Ports::default());
    install_pack(&mut gate, &declaration(), 1_100);
    let mut later = declaration();
    later.version = Version::new(1, 1, 0);
    done(call_framed(&mut gate, "upgrade", &Name::new("pack.upgrade"), ActInput { args: later.encode(), ..ActInput::default() }, crate::open::vault_place(), at(1_105)));
    for ms in [1_110, 1_120] {
        quiet_tick(&mut gate, ms);
    }
    let row = catalogue_row(&gate);
    assert_eq!(row.verdict.map(|v| (v.hash, v.passed)), Some((declaration().content_hash(), true)), "the code in force was tested");
    assert_eq!(row.upgrade.map(|u| (u.pin, u.verdict)), Some((later.pin(), None)), "the upgrade still waits for its run");
    assert_eq!(gate.store.markers(&core_pack::WORK_TEST_RUN).len(), 1, "the mark stays for the upgrade's run");
}

pub(crate) fn second_person(gate: &mut Gate) -> Device {
    invite_device(gate, "bob", 1_200)
}

// Stored receipts name every changed row. Replays must apply the caller's visibility again.
#[test]
fn t21_a_caller_reads_a_receipt_that_names_no_row_outside_its_reach_at_the_first_answer_and_at_the_repeat() {
    let (mut lab, bob) = member_vault();
    let far = Place::whole_world(Id::of(Purpose::new("test.gate.g1"), &[b"far world"]));
    lab.give_at(bob.holder(), &[WRITE, powers::READ], home());
    lab.give_at(bob.holder(), &[WRITE], far);
    let stored = |lab: &Lab, receipt: &Receipt| {
        let stored = crate::commit::read_receipt(&lab.rows(), &receipt.id).expect("stored receipt");
        assert!(!stored.changed.is_empty());
        stored.changed
    };
    let (_, near) = done(lab.call_at(&bob, WRITE, &"bob's harbor", home()));
    assert_eq!(near.changed, stored(&lab, &near));

    let request = lab.request_at(WRITE, &"bob's harbor", far);
    let (_, first) = done(lab.tell(&bob, &request));
    assert_ne!(first.changed, stored(&lab, &first));
    assert!(first.changed.is_empty());
    let (_, again) = done(lab.tell(&bob, &request));
    assert_eq!((again.id, again.changed), (first.id, first.changed));

    let (_, owner) = done(lab.call_at(OWNER, WRITE, &"ann's harbor", far));
    assert_eq!(owner.changed, stored(&lab, &owner));
}

#[test]
fn g1_4_a_callers_own_maximum_binds_and_another_payers_line_does_not_slip_it() {
    let (mut lab, bob) = member_vault();
    let ann = lab.owner;
    let unit = Unit::new(UnitClass::Credit, UNIT);
    let anns = lab.open_line_at(ann.0, unit.clone(), home());
    let bobs = lab.open_line_at(bob.person.0, unit, home());
    let mut give = grant_of(bob.holder(), &[BUY]);
    give.reach = core_grant::Reach::At(home());
    give.line_maxima.insert(bobs.0, 3);
    done(lab.call(OWNER, crate::core_body::part_b::grant::GIVE, &give));

    let mut buy = |payer, amount| {
        let input = ActInput {
            payer: Some(payer), amount: Some(amount), ..plain_input(&"a purchase")
        };
        let request = lab.request(BUY, input.encode(), home());
        lab.tell(&bob, &request)
    };
    let refusal = refused(buy(anns.0, 2));
    assert_eq!(refusal.word, core_line::words::PAYER_MUST_BE_ASKED);
    assert!(refusal.why.contains(&ann.0.to_string()));
    assert_eq!(refused(buy(bobs.0, 5)).word, core_line::words::OVER_GRANT_MAXIMUM);
    done(buy(bobs.0, 3));
    let balances = [bobs, anns].map(|line| {
        let seen: LineSeen = lab.read(OWNER, READ, &line);
        (seen.held, seen.spent)
    });
    assert_eq!(balances, [(0, 3), (0, 0)]);
}

struct StoppedAtSend;

/// Echo the header to exercise response redaction.
#[derive(Default)]
struct Wire {
    sends: std::sync::Mutex<Vec<Vec<u8>>>,
    /// The machine stops while the request is out: the send never comes back.
    stops: bool,
}

impl Wire {
    fn sends(&self) -> usize {
        self.sends.lock().unwrap().len()
    }
}

impl crate::effect::OutsidePort for Wire {
    fn send(&self, _act: Id, request: &[u8]) -> crate::effect::SendOutcome {
        self.sends.lock().unwrap().push(request.to_vec());
        if self.stops {
            std::panic::panic_any(StoppedAtSend);
        }
        let wire = crate::effect::WireRequest::read(request).expect("wire request");
        let placed = wire.header.map(|(_, value)| value).unwrap_or_default();
        let body = [&b"you sent "[..], &placed, b" to ", wire.path.as_bytes()].concat();
        crate::effect::SendOutcome::Sent { answer: core_pack_api::FarAnswer { status: 200, body, ..Default::default() }.encode() }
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

/// The pack's catalogue row as it stands.
fn catalogue_row(gate: &Gate) -> core_pack::CatalogueRow {
    core_pack::read_row(&gate.store.snapshot(), &PACK).expect("the catalogue reads").expect("the pack has a row").1
}

// A nested risky setting requires the key on every holder in the call chain.
#[test]
fn a_packs_nested_set_of_a_risky_key_needs_the_owners_grant_for_every_holder_on_the_way() {
    use crate::core_body::part_a::setting::{SET, SlotValue};
    use crate::types::ReceiptEnd;
    use core_setting::words::RISKY_NEEDS_OWNER;
    let (mut lab, bob) = member_vault();
    let pack = judge::pack_holder(&PACK);
    let risky = core_machine::settings::KEY_HOME_PICK;
    let key = core_grant::judge::setting_key_power(&risky).expect("key power");
    lab.give(bob.holder(), &[SET_KEY, SET]);
    lab.give(pack, &[SET]);
    let set = SlotValue {
        key: risky, place: core_setting::SettingPlace::Machine(lab.gate.machine),
        value: core_decls::setting::Value::Bool(false),
    };
    let asks_before = lab.footprint()[0];
    let blocked = |answer| assert_eq!(refused(answer).word, RISKY_NEEDS_OWNER);
    let key = std::slice::from_ref(&key);

    for bob_named in [false, true] {
        if bob_named {
            lab.give(bob.holder(), key);
        }
        blocked(lab.call(&bob, SET_KEY, &set));
        blocked(lab.call(OWNER, SET_KEY, &set));

        let grant = lab.give(pack, key);
        let answer = lab.call(&bob, SET_KEY, &set);
        if bob_named {
            done(answer);
        } else {
            blocked(answer);
            done(lab.call(OWNER, SET_KEY, &set));
            lab.take_back(grant);
        }
    }
    assert_eq!(lab.footprint()[0], asks_before);
    let sets: Vec<_> = receipts(&lab.gate).into_iter().filter(|r| r.verb == SET).collect();
    assert_eq!(sets.iter().filter(|r| r.end == ReceiptEnd::Applied).count(), 2);
    assert!(sets.iter().all(|r| r.end != ReceiptEnd::Held));
}

// Card T12: what a port call answers, and the envelope a send is bound to.
pub(crate) mod kept;
mod ports;

fn invite_device(gate: &mut Gate, label: &str, ms: u64) -> crate::laboratory::Device {
    use crate::open::vault_place;
    use crate::laboratory::{invitation, from_link};
    let invite = invitation(label, core_people::PersonKind::Human, true, 86_400_000);
    let invited = call(gate, &format!("invite {label}"), "people.invite", &invite, vault_place(), at(ms));
    let (invited, secret) = from_link(done_as(invited));
    let device = crate::laboratory::Device::new(invited.person);
    done(crate::call::invitee::accept_on_own_proof(gate, &device.keys, &device.key, invited.invitation, secret, &format!("{label} accepts"), vault_place(), at(ms + 10)).expect("the accept is prepared"));
    assert!(gate.folded.people.is_in(&device.person));
    device
}

pub(crate) fn invite_member(gate: &mut Gate, label: &str, place: Place, ms: u64) -> crate::laboratory::Device {
    let device = invite_device(gate, label, ms);
    let role = crate::core_body::part_b::grant::RoleArgs { holder: device.holder(), role: core_decls::grant::roles::MEMBER, reach: core_grant::Reach::At(place) };
    done(call(gate, &format!("member role for {label}"), "grant.give_role", &role, place, at(ms + 20)));
    device
}

pub(crate) fn extend_member_role(gate: &mut Gate, powers: &[Name], ms: u64) {
    let wider = crate::laboratory::role_extension(gate, core_decls::grant::roles::MEMBER, powers);
    done(call(gate, "extend member role", "setting.set", &wider, crate::open::vault_place(), at(ms)));
}
