//! The pack in a real, rooted vault through the base host and the Gate: one binary. The real `identity` holds the
//! line (a number given by the test provider `numbers`, which is also the line's bridge: its own job reports each
//! call; the door in from the network is G24).

mod number_provider;
mod voice_stand_in;

use core_gate::types::CallAnswer;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::RowKey;
use core_pack_api::{ActInput, Audience};
use pack_channel_identity::forms::{AddressShape, Changed, Face, RequestArgs};
use pack_phone_line::forms::{CallChanged, CallRef, CallRow, CallState, Calls, ReadArgs, Report, Reported};
use pack_phone_line::{keys, kinds, verbs, words};
use proofs_host::{Build, LetIn, Vault, done, refused};

fn home() -> Place {
    Place::whole_world(Id::of(Purpose::new("phone.test"), &[b"home"]))
}

/// The number of the line: in a range kept for fiction.
const NUMBER: &str = "+15550100";
/// The caller's number: in the same range, distinctive bytes for the scan of every stored row.
const CALLER: &str = "+15550199";

/// A rooted vault with `identity`, the test provider and this pack, each installed with the core's verb and one tick,
/// an agent let in, and a live number of the vault's own that speaks for it: the line.
fn open() -> (Vault, LetIn, Id) {
    open_with(false)
}

/// [`open`], and with `voice` the stand-in of the pack `voice` installed beside the others.
fn open_with(voice: bool) -> (Vault, LetIn, Id) {
    let (numbers_declaration, numbers) = number_provider::numbers();
    let (voice_declaration, voice_body) = voice_stand_in::voice();
    let mut build = Build::default()
        .with_pack(pack_channel_identity::declaration(), pack_channel_identity::body())
        .with_pack(numbers_declaration.clone(), numbers)
        .with_pack(pack_channels::declaration(), pack_channels::body())
        .with_pack(pack_phone_line::declaration(), pack_phone_line::body());
    if voice {
        build = build.with_pack(voice_declaration.clone(), voice_body);
    }
    let mut vault = Vault::open(build);
    if voice {
        vault.install(&voice_declaration);
    }
    vault.install(&pack_channel_identity::declaration());
    vault.install(&pack_channels::declaration());
    vault.install(&numbers_declaration);
    vault.install(&pack_phone_line::declaration());
    let agent = vault.let_in_agent("Line agent", Some(home()));
    let request = RequestArgs { provider: number_provider::PROVIDER, platform: Name::new("phone"), address: NUMBER.into(), shape: AddressShape::OwnAddress, face: Face::AgentNamedAddress, speaks_for: agent.person.id(), facet: None };
    let made: Changed = vault.owner(pack_channel_identity::verbs::REQUEST, &request, home());
    (vault, agent, made.identity)
}

fn report(line: Id, call: &str, caller: Option<&str>, what: Reported) -> Report {
    Report { line, call: call.into(), caller: caller.map(str::to_owned), what }
}

/// The line's own bridge (the provider of its number) reports a call: the Owner hands it the report as the network
/// gave it, and the bridge's own job reports it with `phone.arrive` at the next tick. The answer, or the word of the
/// refusal (of the arrival, or of the firing's write).
fn arrive(vault: &mut Vault, report: &Report) -> Result<CallChanged, String> {
    let outcomes = |vault: &mut Vault| {
        let rows = vault.rows_of::<number_provider::Outcome>(&number_provider::OUTCOME);
        vault.reopen();
        rows
    };
    let before = outcomes(vault).len();
    let _: () = vault.owner(number_provider::HOLD, report, home());
    let (_, refusals) = vault.ticks_and_refusals(1);
    // An arrival is never held: no ask stands after the bridge's report.
    assert!(vault.open_asks().is_empty(), "an arrival asks nobody");
    if let Some(refusal) = refusals.first() {
        return Err(refusal.word.as_str().to_owned());
    }
    let after = outcomes(vault);
    assert_eq!(after.len(), before + 1, "the bridge's job fired once");
    after[before].clone().map(|bytes| postcard::from_bytes(&bytes).expect("the answer's form"))
}

fn arrived(vault: &mut Vault, report: &Report) -> CallChanged {
    arrive(vault, report).expect("the line's own bridge reports the call")
}

fn calls(vault: &mut Vault, not_reviewed_only: bool) -> Calls {
    vault.owner(verbs::READ, &ReadArgs { line: None, not_reviewed_only }, home())
}

fn line_on(vault: &mut Vault, on: bool) {
    done(vault.set(None, keys::LINE_ON, Value::Bool(on)), &Name::new("setting.set"));
}

/// Every stored row of a call, read from the closed store; the vault is opened again after it.
fn call_rows(vault: &mut Vault) -> Vec<(RowKey, CallRow)> {
    let rows = vault.stored_rows().into_iter().filter(|(key, _)| key.table == kinds::CALL).map(|(key, row)| (key, row.read_in_form::<CallRow>().expect("the stored form"))).collect();
    vault.reopen();
    rows
}

#[test]
fn installed_and_used_with_no_step_by_hand_a_call_is_listed() {
    let (mut vault, _agent, line) = open();
    let changed = arrived(&mut vault, &report(line, "call-1", Some(CALLER), Reported::Rang));
    let listed = calls(&mut vault, true).calls;
    assert_eq!(listed.len(), 1, "{listed:?}");
    assert_eq!((listed[0].call.clone(), listed[0].caller.as_deref(), listed[0].line), (changed.call, Some(CALLER), line));
}

/// The arrival FAILS CLOSED (old `admitted_line_in_txn`): a report is taken only from the line's own bridge, the
/// provider of its number, acting as itself. The Owner, who holds every power, is no bridge: the entry of the pack's
/// own port is reached by no person's call (the Gate's `gate.no_such_verb`), the same word and text for a line and
/// for a number that is no line, so nothing of the line is told, and no row is written.
#[test]
fn a_report_from_anyone_but_the_lines_own_bridge_is_refused_and_tells_nothing_of_the_line() {
    let (mut vault, _agent, line) = open();
    let rang = report(line, "call-1", Some(CALLER), Reported::Rang);
    let by_owner = refused(vault.owner_answer(verbs::ARRIVE, &rang, home()));
    let no_line = report(Id::of(Purpose::new("phone.test"), &[b"no line"]), "call-1", Some(CALLER), Reported::Rang);
    let of_no_line = refused(vault.owner_answer(verbs::ARRIVE, &no_line, home()));
    assert_eq!((by_owner.word.clone(), by_owner.why), (of_no_line.word, of_no_line.why), "the refusal tells nothing of the line");
    assert_eq!(by_owner.word.as_str(), "gate.no_such_verb", "no person's call reaches the bridge's entry");
    assert!(call_rows(&mut vault).is_empty(), "a holder's report wrote nothing");
    assert_eq!(arrived(&mut vault, &rang).state, CallState::Missed, "the line's own bridge is taken");
}

/// Sentence 2, the part the core can carry today: with the line on the call rings and only the line's agent answers
/// it; without `voice` installed the answer is refused and the call rings on. NOT PASSED as a whole: the session and
/// the reach (waits for voice's landing; G31, G87).
#[test]
fn sentence_2_part_with_the_line_on_the_call_rings_and_without_voice_the_answer_ends_refused() {
    let (mut vault, agent, line) = open();
    line_on(&mut vault, true);
    let rang = arrived(&mut vault, &report(line, "call-1", Some(CALLER), Reported::Rang));
    assert_eq!(rang.state, CallState::Rang);
    let asked = CallRef { call: rang.call.clone(), sample_rate: 8_000, channels: 1, language: "en".into() };
    // The Owner is not the line's agent: the call is answered only for that agent.
    let owner = refused(vault.owner_answer(verbs::ANSWER, &asked, home()));
    assert_eq!(owner.word, words::NO_SUCH_LINE);
    // The agent, under the Owner's Grant of the verb, answers; its send asks the Owner first.
    vault.give(core_pack_api::decls::grant::Holder::person(agent.person), None, &[verbs::ANSWER, pack_channel_identity::verbs::READ_OWN], core_grant::Reach::At(home()));
    let frame = ActInput { args: postcard::to_allocvec(&asked).expect("a form"), audience: vec![Audience::Contact(Id::of(Purpose::new("phone.test"), &[b"caller"]))], ..ActInput::default() };
    let answered = vault.call(Some(agent.key.clone()), verbs::ANSWER, frame, home());
    let CallAnswer::Held { .. } = answered else { panic!("an agent's answer of a call asks the Owner: {answered:?}") };
    let (_, refusals) = vault.confirm_every_open_ask();
    assert_eq!(refusals.iter().map(|refusal| refusal.word.clone()).collect::<Vec<_>>(), vec![words::SESSION_REFUSED], "{refusals:?}");
    assert!(refusals[0].why.contains("voice.session"), "the refusal names the verb it waits for: {refusals:?}");
    assert_eq!(call_rows(&mut vault)[0].1.state, CallState::Rang, "the call rings on: nothing was answered");
}

/// The make of a number asked of this pack: nothing is made and nothing leaves while the rent has no hold.
#[test]
fn sentence_7_part_a_number_asked_of_this_pack_is_not_made_while_the_rent_has_no_hold() {
    let (mut vault, agent, _line) = open();
    let request = RequestArgs { provider: pack_phone_line::PACK, platform: Name::new("phone"), address: "+15550101".into(), shape: AddressShape::OwnAddress, face: Face::AgentNamedAddress, speaks_for: agent.person.id(), facet: None };
    let answer = vault.owner_answer(pack_channel_identity::verbs::REQUEST, &request, home());
    let refusal = refused(answer);
    assert_eq!(refusal.word, words::RENT_HAS_NO_HOLD, "{refusal:?}");
    // The refused request leaves no row of that number.
    let all = pack_channel_identity::forms::ReadArgs::Addresses;
    let pack_channel_identity::forms::ReadAnswer::Addresses(rows) = vault.owner(pack_channel_identity::verbs::READ, &all, home()) else { panic!("addresses") };
    assert!(rows.iter().all(|row| row.address != "+15550101"), "{rows:?}");
    // The same three steps called one by one: the reservation and the opening stand, the make is refused, and the
    // reservation is given up: this pack's `prove` answers `NotHeld` (it asked the bridge for nothing under any key).
    use pack_channel_identity::forms::{AddressRef, ReserveArgs, StateSeen};
    let reserved: Changed = vault.owner(pack_channel_identity::verbs::RESERVE, &ReserveArgs { request, key: Id::of(Purpose::new("phone.test"), &[b"reserve"]) }, home());
    let at = AddressRef { identity: reserved.identity };
    let _: Changed = vault.owner(pack_channel_identity::verbs::OPEN_MAKE, &at, home());
    assert_eq!(refused(vault.owner_answer(pack_channel_identity::verbs::MAKE, &at, home())).word, words::RENT_HAS_NO_HOLD);
    let withdrawn: Changed = vault.owner(pack_channel_identity::verbs::WITHDRAW, &at, home());
    assert_eq!(withdrawn.state, StateSeen::NotMade, "the make was opened and this provider proves nothing is held");
}
