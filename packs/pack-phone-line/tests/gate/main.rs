//! The pack in a real, rooted vault through the base host and the Gate: one binary. The real `identity` holds the
//! line (a number given by the test provider `numbers`, which is also the line's bridge: its own job reports each
//! call; the door in from the network is G24).

mod number_provider;
mod voice_stand_in;

use core_gate::types::CallAnswer;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::memory::TABLE_ENTITY;
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::RowKey;
use core_pack_api::{ActInput, Audience};
use pack_channel_identity::forms::{AddressShape, Changed, Face, RequestArgs};
use pack_phone_line::forms::{CallChanged, CallRef, CallRow, CallState, Calls, ReadArgs, Report, Reported, ReviewArgs};
use pack_phone_line::{keys, kinds, verbs, words};
use proofs_host::{Build, LetIn, Vault, done, refused};

fn home() -> Place {
    Place::whole_world(Id::of(Purpose::new("phone.test"), &[b"home"]))
}

fn elsewhere() -> Place {
    Place::whole_world(Id::of(Purpose::new("phone.test"), &[b"elsewhere"]))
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

/// The tables of every stored row that holds `bytes`, but the stand-in bridge's own (the far side's store: it keeps
/// the report the network gave it); the vault is opened again after the scan.
fn tables_holding(vault: &mut Vault, bytes: &[u8]) -> Vec<String> {
    let tables: Vec<String> = vault.tables_holding(bytes).into_iter().filter(|table| !table.starts_with("numbers.")).collect();
    vault.reopen();
    tables
}

#[test]
fn installed_and_used_with_no_step_by_hand_a_call_is_listed() {
    let (mut vault, _agent, line) = open();
    let changed = arrived(&mut vault, &report(line, "call-1", Some(CALLER), Reported::Rang));
    let listed = calls(&mut vault, true).calls;
    assert_eq!(listed.len(), 1, "{listed:?}");
    assert_eq!((listed[0].call.clone(), listed[0].caller.as_deref(), listed[0].line), (changed.call, Some(CALLER), line));
}

/// Sentence 1, the part the core can carry today: the call while the line is off, kept once, the same id with other
/// content refused. NOT PASSED as a whole: the bridge's door in and its signature (G24, G5), the event of `channels`
/// (`channels.land` is not declared).
#[test]
fn sentence_1_part_a_call_while_the_line_is_off_is_missed_with_line_off_listed_and_kept_once() {
    let (mut vault, _agent, line) = open();
    let rang = report(line, "call-1", Some(CALLER), Reported::Rang);
    let first = arrived(&mut vault, &rang);
    assert_eq!(first.state, CallState::Missed);
    let again = arrived(&mut vault, &rang);
    assert_eq!(again, first, "the same report again answers the first result");
    let rows = call_rows(&mut vault);
    assert_eq!(rows.len(), 1, "one call for two reports");
    assert_eq!((rows[0].1.state, rows[0].1.why.clone(), rows[0].1.reviewed), (CallState::Missed, Some(words::LINE_OFF), false));
    // The same id with another caller is refused, and writes nothing.
    let other = arrive(&mut vault, &report(line, "call-1", Some("+15550198"), Reported::Rang)).expect_err("other content");
    assert_eq!(other, words::ARRIVAL_DIFFERS.as_str());
    assert_eq!(call_rows(&mut vault).len(), 1);
    // A number that is no line of the vault's: refused, no row.
    let stranger = arrive(&mut vault, &report(Id::of(Purpose::new("phone.test"), &[b"no line"]), "call-2", None, Reported::Rang)).expect_err("no line");
    assert_eq!(stranger, words::NO_SUCH_LINE.as_str());
    assert_eq!(calls(&mut vault, false).calls.len(), 1, "still listed while the line is off, and only it");
}

/// The lead's ruling on PHONE-ARRIVE-ASKS: an arrival is never held. The line's own bridge, its own job acting as
/// itself, reports a call through the pack's own port `phone.bridge` and is answered at once: no ask stands, the
/// row is there, and the arrival's answer, as the bridge kept it, says rang (the tick hands the job's receipt, not
/// the inner fill's).
#[test]
fn an_arrival_from_the_lines_own_bridge_is_never_held_and_its_answer_says_rang() {
    let (mut vault, _agent, line) = open();
    line_on(&mut vault, true);
    let _: () = vault.owner(number_provider::HOLD, &report(line, "call-1", Some(CALLER), Reported::Rang), home());
    let (_, refusals) = vault.ticks_and_refusals(1);
    assert!(refusals.is_empty(), "{refusals:?}");
    assert!(vault.open_asks().is_empty(), "no ask stands after an arrival");
    let kept = vault.rows_of::<number_provider::Outcome>(&number_provider::OUTCOME);
    vault.reopen();
    let answered: Vec<CallChanged> = kept.into_iter().map(|outcome| postcard::from_bytes(&outcome.expect("answered at once")).expect("the answer's form")).collect();
    assert_eq!(answered.iter().map(|changed| changed.state).collect::<Vec<_>>(), vec![CallState::Rang], "one arrival, answered rang");
    let rows = call_rows(&mut vault);
    assert_eq!((rows.len(), &rows[0].0, rows[0].1.state), (1, &answered[0].call, CallState::Rang), "the row is there");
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

/// Sentence 4: the line's switch and its reach are the Owner's. An agent that holds `setting.set` is refused both
/// (the risky mark), while the same agent changes a NORMAL key of the pack; the Owner changes both. The plain warning
/// for a reach wider than the caller's history is NOT PASSED (PHONE-N2), so is "in the list of changes" (not read here).
#[test]
fn sentence_4_part_an_agent_holding_setting_set_is_refused_the_line_switch_and_the_reach() {
    let (mut vault, agent, _line) = open();
    let set = Name::new("setting.set");
    vault.give(core_pack_api::decls::grant::Holder::person(agent.person), None, &[set.clone()], core_grant::Reach::At(core_vault::log::log_place()));
    let normal = vault.set_signed(Some(agent.key.clone()), keys::RECORDING, Value::Bool(false));
    assert!(matches!(normal, CallAnswer::Done { .. } | CallAnswer::Held { .. }), "a NORMAL key is the agent's to change: {normal:?}");
    let switch = refused(vault.set_signed(Some(agent.key.clone()), keys::LINE_ON, Value::Bool(true)));
    let reach = refused(vault.set_signed(Some(agent.key.clone()), keys::REACH, Value::Name(pack_phone_line::reach::WHOLE_VAULT)));
    let risky = Name::new("setting.risky_needs_owner");
    assert_eq!((switch.word, reach.word), (risky.clone(), risky), "both keys are the Owner's");
    done(vault.set(None, keys::REACH, Value::Name(pack_phone_line::reach::WHOLE_VAULT)), &set);
    line_on(&mut vault, true);
}

/// Sentence 5, the part the core can carry today: a call that rang and ended unanswered is missed, the review marks
/// it, and a close, a reopen and a tick change nothing. NOT PASSED as a whole: an answered call and its turns of talk
/// (waits for voice's landing).
#[test]
fn sentence_5_part_review_marks_a_call_and_a_close_reopen_and_tick_leave_it_as_it_was() {
    let (mut vault, _agent, line) = open();
    line_on(&mut vault, true);
    let rang = arrived(&mut vault, &report(line, "call-1", Some(CALLER), Reported::Rang));
    let ended = arrived(&mut vault, &report(line, "call-1", Some(CALLER), Reported::Ended));
    assert_eq!(ended.state, CallState::Missed, "a call nobody answered is missed when it ends");
    let marked: ReviewArgs = vault.owner(verbs::REVIEW, &ReviewArgs { call: rang.call.clone(), reviewed: true }, home());
    assert!(marked.reviewed);
    assert!(calls(&mut vault, true).calls.is_empty(), "a reviewed call is not among those not reviewed");
    let before = call_rows(&mut vault);
    vault.close();
    vault.reopen();
    vault.ticks(2);
    assert_eq!(call_rows(&mut vault), before, "unchanged after a close, a reopen and a tick");
    let again = arrived(&mut vault, &report(line, "call-1", Some(CALLER), Reported::Ended));
    assert_eq!(again.state, CallState::Missed, "the same end again is one end");
}

/// Sentence 6, the part the core can carry today: a member with no `phone.read` reads no call, nor a member with it at
/// another place; an erase of the line's agent takes the call row with the pack's body switched off. NOT PASSED as a
/// whole: an erase of the SESSION (waits for voice's landing; the brief's NEW need: a row names its sources).
#[test]
fn sentence_6_part_a_member_without_the_power_reads_no_call_and_the_agents_erase_takes_the_row() {
    let (mut vault, agent, line) = open();
    arrived(&mut vault, &report(line, "call-1", Some(CALLER), Reported::Rang));
    let member = vault.let_in("Member", Some(home()));
    let asked = ReadArgs { line: None, not_reviewed_only: false };
    let without = refused(vault.call_as(&member.key, verbs::READ, &asked, home()));
    assert_eq!(without.word, Name::new("grant.missing_power"), "{without:?}");
    let away = vault.let_in("Member elsewhere", Some(elsewhere()));
    vault.give(core_pack_api::decls::grant::Holder::person(away.person), None, &[verbs::READ], core_grant::Reach::At(elsewhere()));
    let seen: Calls = proofs_host::decode(&done(vault.call_as(&away.key, verbs::READ, &asked, elsewhere()), &verbs::READ).0);
    assert!(seen.calls.is_empty(), "a reader at another place reads no call of this one");
    assert!(!tables_holding(&mut vault, CALLER.as_bytes()).is_empty(), "before the erase the caller's number sits in a stored row");
    let off = Name::new("pack.switch_off");
    let switched = vault.owner_answer(off.clone(), &pack_phone_line::PACK, core_vault::log::log_place());
    vault.done_or_confirmed(switched, &off);
    vault.erase(&RowKey::by_id(TABLE_ENTITY, agent.person.id()), core_vault::log::log_place());
    assert!(call_rows(&mut vault).is_empty(), "the call row went with its agent");
    let left = tables_holding(&mut vault, CALLER.as_bytes());
    assert!(left.is_empty(), "no stored row holds the caller's number: {left:?}");
}

/// The Owner erases the line's number while its call is kept. The core does not carry that erase to the call's row
/// (PHONE-N6: sentence 6 stays NOT PASSED); what the old rule can keep today is kept: the call reads as no call, and
/// the next review that meets it deletes it, so no stored row holds the caller's number after it.
#[test]
fn sentence_6_part_a_call_of_an_erased_number_reads_as_no_call_and_the_next_review_deletes_it() {
    let (mut vault, _agent, line) = open();
    let rang = arrived(&mut vault, &report(line, "call-1", Some(CALLER), Reported::Rang));
    assert_eq!(calls(&mut vault, false).calls.len(), 1);
    vault.erase(&pack_channel_identity::address_key(line), home());
    assert!(calls(&mut vault, false).calls.is_empty(), "a call of an erased number reads as no call");
    let review = vault.owner_answer(verbs::REVIEW, &ReviewArgs { call: rang.call, reviewed: true }, home());
    assert_eq!(done(review, &verbs::REVIEW).1.word, Some(words::DROPPED));
    assert!(call_rows(&mut vault).is_empty(), "the review deleted the call");
    let left = tables_holding(&mut vault, CALLER.as_bytes());
    assert!(left.is_empty(), "no stored row holds the caller's number: {left:?}");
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

/// The port `channels.platform`: `channels` reads what the medium "call" carries from this pack, and it carries no
/// word, so no call out is sent through it (a call out is NOT built: G105, G73, the bridge's request undocumented).
#[test]
fn the_medium_call_is_described_to_channels_and_carries_no_word() {
    let (mut vault, _agent, _line) = open();
    let asked = pack_channels::forms::ReadArgs::Carried { platform: pack_phone_line::PACK };
    let pack_channels::forms::ReadAnswer::Carried(described) = vault.owner(pack_channels::verbs::READ, &asked, home()) else { panic!("what a platform carries") };
    assert_eq!((described.platform, described.pushes, described.words.len()), (pack_phone_line::PACK, true, 0));
}

/// The agent, under the Owner's Grant of `phone.answer` and of `voice.session` (every holder on the chain holds the
/// power of the nested call: the agent's Grant bounds the session), answers the call: its send asks the Owner, who
/// says yes to every ask it opens; the refusals, how many asks were answered, and the rows those asks named with the
/// version each was shown at (`None`: not there for the caller).
fn answered_by_the_agent(vault: &mut Vault, agent: &LetIn, call: &RowKey) -> (Vec<core_pack_api::base::register::Refusal>, usize, Vec<(RowKey, Option<Id>)>) {
    vault.give(core_pack_api::decls::grant::Holder::person(agent.person), None, &[verbs::ANSWER, pack_channel_identity::verbs::READ_OWN, voice_stand_in::SESSION], core_grant::Reach::At(home()));
    let asked = CallRef { call: call.clone(), sample_rate: 8_000, channels: 1, language: "en".into() };
    let frame = ActInput { args: postcard::to_allocvec(&asked).expect("a form"), ..ActInput::default() };
    let answered = vault.call(Some(agent.key.clone()), verbs::ANSWER, frame, home());
    let CallAnswer::Held { .. } = answered else { panic!("an agent's answer of a call asks the Owner: {answered:?}") };
    let (mut refusals, mut asks, mut named) = (Vec::new(), 0, Vec::new());
    while !vault.open_asks().is_empty() && asks < 4 {
        let open = vault.open_asks();
        asks += open.len();
        named.extend(open.into_iter().flat_map(|ask| ask.named).map(|row| (row.key, row.shown)));
        refusals.extend(vault.confirm_every_open_ask().1);
    }
    (refusals, asks, named)
}

/// The stand-in's rows: who each session it started was shown to.
fn sessions_started(vault: &mut Vault) -> Vec<voice_stand_in::Started> {
    let rows = vault.rows_of::<voice_stand_in::Started>(&voice_stand_in::STARTED);
    vault.reopen();
    rows
}

/// Sentence 2 against a stand-in of `voice` built from its names page: the agent's answer starts ONE session, at the
/// rate the bridge named, shown to the caller alone as a contact, and the call is answered under the reach of the
/// caller's history. NOT PASSED: it waits for voice's landing, and the read narrowed to the reach is G31 (the caller
/// is a contact Memory does not hold, G87: a view narrowed to it gives nothing at all).
#[test]
fn sentence_2_part_with_a_stand_in_of_voice_the_answer_starts_one_session_shown_to_the_caller() {
    let (mut vault, agent, line) = open_with(true);
    line_on(&mut vault, true);
    let rang = arrived(&mut vault, &report(line, "call-1", Some(CALLER), Reported::Rang));
    let (refusals, asks, _) = answered_by_the_agent(&mut vault, &agent, &rang.call);
    assert!(refusals.is_empty(), "{refusals:?}");
    // TODAY: the Owner is asked twice, for the answer (a send, G10) and for the agent's session (one yes covers acts
    // of the held act's own pack only). A pin of the core as it stands: it turns round when one yes covers both.
    assert_eq!(asks, 2, "two asks for one answer");
    let rows = call_rows(&mut vault);
    assert_eq!((rows[0].1.state, rows[0].1.reach_at_answer.clone()), (CallState::Answered, Some(pack_phone_line::reach::CALLER_HISTORY)));
    let started = sessions_started(&mut vault);
    assert_eq!(started.len(), 1, "one session for one answer");
    assert_eq!(started[0].sample_rate, 8_000);
    assert!(matches!(started[0].audience.as_slice(), [Audience::Contact(_)]), "the caller alone, as a contact: {:?}", started[0].audience);
}

/// The chief's rule of landing 61 (PHONE-N4, closed by landing 70): the answer's call of `voice.session`, which may be
/// held, names in `binds` the call row the request is made from (the caller's audience), and the ask shows that row
/// as the CALLER's view gave it (a version, through no other pack): the yes is a yes to the session on that call.
#[test]
fn the_answer_names_the_call_row_and_the_ask_shows_it_as_the_callers_view_gave_it() {
    let (mut vault, agent, line) = open_with(true);
    line_on(&mut vault, true);
    let rang = arrived(&mut vault, &report(line, "call-1", Some(CALLER), Reported::Rang));
    let (refusals, _, named) = answered_by_the_agent(&mut vault, &agent, &rang.call);
    assert!(refusals.is_empty(), "{refusals:?}");
    let of_the_call: Vec<_> = named.iter().filter(|(key, _)| key == &rang.call).collect();
    assert_eq!(of_the_call.len(), 1, "the session's ask names the call row once: {named:?}");
    assert!(of_the_call[0].1.is_some(), "shown as the caller's view gave it: {named:?}");
    assert_eq!(sessions_started(&mut vault).len(), 1, "the session started after the yes");
}

/// The answer reads the line again (old `answer_line_in_txn`): a number released while its call rings is held back,
/// and the call is not answered: refused `phone.no_such_line`, no session starts, and the call rings on.
#[test]
fn a_call_whose_number_is_released_while_it_rings_is_not_answered_and_no_session_starts() {
    let (mut vault, agent, line) = open_with(true);
    line_on(&mut vault, true);
    let rang = arrived(&mut vault, &report(line, "call-1", Some(CALLER), Reported::Rang));
    let release = pack_channel_identity::verbs::RELEASE;
    let released = vault.owner_answer(release.clone(), &pack_channel_identity::forms::AddressRef { identity: line }, home());
    vault.done_or_confirmed(released, &release);
    let (refusals, _, _) = answered_by_the_agent(&mut vault, &agent, &rang.call);
    assert_eq!(refusals.iter().map(|refusal| refusal.word.clone()).collect::<Vec<_>>(), vec![words::NO_SUCH_LINE], "{refusals:?}");
    assert!(sessions_started(&mut vault).is_empty(), "no session started");
    assert_eq!(call_rows(&mut vault)[0].1.state, CallState::Rang, "the call was not answered");
}

/// Sentences 3 and 5 against the stand-in, the parts this pack holds: the line switched off during a call does not
/// end it; its end makes the row `ended`; the next call is missed; the ended call is reviewed; after a close, a
/// reopen and a tick the rows are unchanged and nothing is answered twice. NOT PASSED: the reach narrowed during the
/// call (G31) and the transcript as turns of talk (waits for voice's landing).
#[test]
fn sentences_3_and_5_part_a_call_goes_on_to_its_end_when_the_line_is_switched_off_and_the_next_is_missed() {
    let (mut vault, agent, line) = open_with(true);
    line_on(&mut vault, true);
    let rang = arrived(&mut vault, &report(line, "call-1", Some(CALLER), Reported::Rang));
    assert!(answered_by_the_agent(&mut vault, &agent, &rang.call).0.is_empty());
    line_on(&mut vault, false);
    let ended = arrived(&mut vault, &report(line, "call-1", Some(CALLER), Reported::Ended));
    assert_eq!(ended.state, CallState::Ended, "the call went on to its end");
    let next = arrived(&mut vault, &report(line, "call-2", Some(CALLER), Reported::Rang));
    assert_eq!(next.state, CallState::Missed);
    let _: ReviewArgs = vault.owner(verbs::REVIEW, &ReviewArgs { call: rang.call.clone(), reviewed: true }, home());
    let before = call_rows(&mut vault);
    vault.close();
    vault.reopen();
    vault.ticks(2);
    assert_eq!(call_rows(&mut vault), before, "unchanged after a close, a reopen and a tick");
    assert_eq!(sessions_started(&mut vault).len(), 1, "no session started again");
    line_on(&mut vault, true);
    let asked = CallRef { call: rang.call.clone(), sample_rate: 8_000, channels: 1, language: "en".into() };
    let frame = ActInput { args: postcard::to_allocvec(&asked).expect("a form"), ..ActInput::default() };
    let again = vault.call(Some(agent.key.clone()), verbs::ANSWER, frame, home());
    let refusals = match again {
        CallAnswer::Held { .. } => vault.confirm_every_open_ask().1,
        other => vec![refused(other)],
    };
    assert_eq!(refusals.iter().map(|refusal| refusal.word.clone()).collect::<Vec<_>>(), vec![words::NOT_RINGING], "nothing is answered twice");
    assert_eq!(sessions_started(&mut vault).len(), 1);
}

/// Old `StoredArrival::Erased`: a replay of an erased call does not bring it back; the core keeps an erased key shut.
#[test]
fn an_erased_call_stays_erased_on_a_replay() {
    let (mut vault, _agent, line) = open();
    let rang = report(line, "call-1", Some(CALLER), Reported::Rang);
    let first = arrived(&mut vault, &rang);
    vault.erase(&first.call, home());
    assert!(call_rows(&mut vault).is_empty(), "the Owner's erase took the call");
    let replay = arrive(&mut vault, &rang).expect_err("an erased call");
    // The bridge is not shown the erased key, and its put there is refused: the key stays shut.
    assert!(["memory.row_erased", "memory.not_shown"].contains(&replay.as_str()), "the erased key stays shut: {replay}");
    assert!(call_rows(&mut vault).is_empty(), "the replay wrote nothing");
    assert!(tables_holding(&mut vault, CALLER.as_bytes()).is_empty(), "no stored row holds the caller's number");
}
