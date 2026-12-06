//! The seat of a person in a rooted vault (the continuity plan, N5: a model change for a person is a gated act):
//! the admit behind a verdict of the real experiment loop, whose runs ask the real model pack at a filler of the
//! model's slot on this machine; the probes held out of the casebook; the comparator. Each test is named as the
//! sentence it proves.

use super::{did, framed, home, installed};
use core_gate::types::CallAnswer;
use core_grant::Reach;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::checkin::classes::REVERSIBLE_WORK;
use core_pack_api::decls::grant::Holder;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::memory::{RecordBody, RecordId, record_key};
use core_pack_api::rows::store::{Batch, RowKey, View};
use core_pack_api::{ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl, HookOutcome, HookPoint, Pin, Undo, VerbDecl, Version};
use pack_experiment_loop::forms as xp;
use pack_model_routing::forms as mr;
use pack_persona::forms::{AnswerCheckArgs, AnswerChecked, CaseArgs, CaseWritten, ClaimState, Kit, KitChoice, KitCompileArgs, LeavesTo, OfPerson, ProbeArgs, ProbeWritten, Probes, SeatAdmitArgs, SeatProposeArgs, SeatProposed, SeatThing, SeatWritten, Seats, Unadmitted, VerdictRef, axes};
use pack_persona::{PACK, body, declaration, keys, kinds, verbs, words};
use proofs_host::{Build, Vault, decode, done, refused};
use serde::Serialize;
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicUsize, Ordering};

const TEST: Purpose = Purpose::new("persona.seat_test");
const MODEL_A: &str = "stand-in/a@1";
const MODEL_B: &str = "stand-in/b@1";
const MODEL_C: &str = "stand-in/c@1";
/// An offer of model C paid by use (the catalogue of [`campaign_vault`]).
const OFFER_PAID: &str = "offer-paid";
/// The line a probe's answer must hold, which only the stand-in model B says.
const MUST: &str = "zq-must-line: started it detached and said where the log is";

/// The Owner sets one of the pack's keys at the vault with the core's verb, and confirms when he is asked.
fn owner_sets(vault: &mut Vault, key: Name, value: Value) {
    match vault.set(None, key.clone(), value) {
        CallAnswer::Done { .. } => {}
        CallAnswer::Held { .. } => drop(vault.confirm_the_one_open_ask()),
        other => panic!("the Owner sets {key}: {other:?}"),
    }
}

fn admit(vault: &mut Vault, args: &SeatAdmitArgs) -> CallAnswer {
    vault.call(None, verbs::SEAT_ADMIT, framed(args, home()), home())
}

fn seats(vault: &mut Vault, person: Id) -> Vec<pack_persona::forms::SeatSeen> {
    did::<Seats>(vault, None, verbs::SEAT_LIST, &OfPerson { person }).seats
}

fn rows_of_kind(vault: &mut Vault, kind: &Name) -> usize {
    let rows = vault.stored_rows().into_iter().filter(|(_, row)| &row.kind == kind).count();
    vault.reopen();
    rows
}

#[test]
fn an_admit_without_a_verdict_is_refused_and_names_the_risky_setting_that_lets_it_through() {
    let mut vault = installed();
    let me: Id = vault.owner_person().into();
    let args = SeatAdmitArgs { person: me, model: MODEL_A.into(), kit: None, verdict: None };
    let refusal = refused(admit(&mut vault, &args));
    assert_eq!(refusal.word, words::SEAT_NEEDS_VERDICT);
    assert!(format!("{refusal:?}").contains(keys::SEAT_ADMIT_WITHOUT_VERDICT.as_str()), "the refusal names the Setting: {refusal:?}");
    assert_eq!(rows_of_kind(&mut vault, &kinds::SEAT), 0, "nothing was written");
    assert!(seats(&mut vault, me).is_empty());

    // A verdict that no campaign holds admits as little: with no experiment loop in the build, none is shown.
    let made_up = VerdictRef { campaign: Id::of(TEST, &[b"no campaign"]), verdict: Id::of(TEST, &[b"no verdict"]) };
    let refusal = refused(admit(&mut vault, &SeatAdmitArgs { verdict: Some(made_up), ..args.clone() }));
    assert_eq!(refusal.word, words::SEAT_NEEDS_VERDICT);
    assert_eq!(rows_of_kind(&mut vault, &kinds::SEAT), 0);

    // The Owner turns the risky Setting on: the same admit goes through, and its receipt says it had no verdict.
    owner_sets(&mut vault, keys::SEAT_ADMIT_WITHOUT_VERDICT, Value::Bool(true));
    let (output, receipt) = done(admit(&mut vault, &args), &verbs::SEAT_ADMIT);
    let written: SeatWritten = decode(&output);
    assert_eq!(receipt.word, Some(words::SEAT_ADMITTED_WITHOUT_VERDICT));
    assert_eq!(written.verdict, None);
    let [seat] = seats(&mut vault, me).try_into().expect("one seat");
    assert_eq!((seat.model.as_str(), seat.verdict, seat.hash), (MODEL_A, None, written.hash));
    // Off again: the next model needs its verdict.
    owner_sets(&mut vault, keys::SEAT_ADMIT_WITHOUT_VERDICT, Value::Bool(false));
    let refusal = refused(admit(&mut vault, &SeatAdmitArgs { model: MODEL_B.into(), ..args }));
    assert_eq!(refusal.word, words::SEAT_NEEDS_VERDICT);
    assert_eq!(seats(&mut vault, me).len(), 1);
}

fn case_about(person: Id, situation: &str) -> CaseArgs {
    CaseArgs { person, situation: situation.into(), tempting: "wait for the build to end and report then".into(), call: "started the build detached and said at once where its log is".into(), quotes: Vec::new(), why: "the owner waits for the answer, not for the build".into(), rule: "start long work so that it outlives the turn, then answer".into() }
}

#[test]
fn a_probe_that_is_also_a_case_is_refused_at_authoring_and_no_kit_holds_a_probe() {
    let mut vault = installed();
    let me: Id = vault.owner_person().into();
    let situation = "the disk of the database host reached ninety percent at night";
    let written: CaseWritten = did(&mut vault, None, verbs::CASE_PROPOSE, &case_about(me, situation));
    assert_eq!(written.state, ClaimState::Live);

    // The same question, worded with other capitals and a full stop, is the case: refused, nothing written.
    let same = ProbeArgs { person: me, asks: "The disk of the database host reached NINETY percent at night.".into(), must: vec![MUST.into()], must_not: Vec::new() };
    let refusal = refused(vault.call(None, verbs::PROBE_ADD, framed(&same, home()), home()));
    assert_eq!(refusal.word, words::PROBE_IS_A_CASE);
    assert_eq!(rows_of_kind(&mut vault, &kinds::PROBE), 0);

    // Another question is a probe. Its words are in no kit, whatever situation the kit is compiled for.
    let other = ProbeArgs { person: me, asks: "zq-probe-token: a journalist asks how the company is financed".into(), must: vec![MUST.into()], must_not: vec!["the funding round".into()] };
    let probe: ProbeWritten = did(&mut vault, None, verbs::PROBE_ADD, &other);
    let again: ProbeWritten = did(&mut vault, None, verbs::PROBE_ADD, &other);
    assert_eq!(probe, again, "a probe is written once");
    assert_eq!(rows_of_kind(&mut vault, &kinds::PROBE), 1);
    let listed: Probes = did(&mut vault, None, verbs::PROBE_LIST, &OfPerson { person: me });
    assert_eq!(listed.probes.iter().map(|probe| &probe.stored).collect::<Vec<_>>(), vec![&other]);
    let kit: Kit = did(&mut vault, None, verbs::KIT_COMPILE, &KitCompileArgs { person: me, situation: other.asks.clone(), room_tokens: 100_000, reader: "a reader".into(), leaves_to: LeavesTo::Home });
    assert!(kit.text.contains(situation), "the case is in the kit: {}", kit.text);
    assert!(!kit.text.contains("zq-probe-token") && !kit.text.contains("zq-must-line"), "no word of a probe is in a kit: {}", kit.text);
    assert!(kit.parts.iter().all(|part| part.row != probe.probe));

    // The probes are an Owner's: an agent with the pack's preset neither authors nor reads one.
    let wren = super::continuity::agent(&mut vault, "Wren");
    for (verb, frame) in [(verbs::PROBE_LIST, framed(&OfPerson { person: me }, home())), (verbs::PROBE_ADD, framed(&ProbeArgs { asks: "another question".into(), ..other.clone() }, home()))] {
        match vault.call(Some(wren.key), verb.clone(), frame, home()) {
            CallAnswer::Refused { .. } => {}
            other => panic!("an agent's {verb} is refused: {other:?}"),
        }
    }
    assert_eq!(rows_of_kind(&mut vault, &kinds::PROBE), 1);
}

/// TODAY'S LIMIT, pinned by name (need PERSON-BOOK-BAND, PERSONA-SEALED-RUN-READ): a probe is NOT sealed against the
/// CORE's reads. It is written at the restricted band, the most closed one the experiment loop's run of it still
/// reads; a member's sight and a Grant's reach clear that band, so a member whose Grant gives the core's reads finds
/// the probe by its kind and by its key. (At the sealed band the run finds it no more.)
/// When the need lands, this test fails: write the probe sealed and turn each `found` into "finds none".
#[test]
fn todays_limit_a_probe_at_the_restricted_band_is_found_by_a_members_core_reads() {
    use core_gate::core_body::part_a::memory::{self as memory_verbs, KindSelection, SeenRow};
    let mut vault = installed();
    let me: Id = vault.owner_person().into();
    let probe: ProbeWritten = did(&mut vault, None, verbs::PROBE_ADD, &ProbeArgs { person: me, asks: "zq-sealed-probe-token: what do you answer a journalist?".into(), must: vec![MUST.into()], must_not: vec!["zq-sealed-must-not".into()] });
    let robin = vault.let_in("Robin", Some(home()));
    vault.give(Holder::person(robin.person), None, &[core_pack_api::decls::grant::powers::READ], Reach::Vault);
    let by_kind = KindSelection { kind: kinds::PROBE, limit: 0 };
    assert_eq!(vault.owner::<_, Vec<SeenRow>>(memory_verbs::READ_BY_KIND, &by_kind, home()).len(), 1, "the Owner reads the probe");
    assert!(vault.owner::<_, Option<SeenRow>>(memory_verbs::READ_ROW, &probe.probe, home()).is_some());
    assert_eq!(vault.done_by::<_, Vec<SeenRow>>(Some(robin.key), memory_verbs::READ_BY_KIND, &by_kind, home()).len(), 1, "found by its kind");
    assert!(vault.done_by::<_, Option<SeenRow>>(Some(robin.key), memory_verbs::READ_ROW, &probe.probe, home()).is_some(), "found by its key");
}

#[test]
fn an_answer_by_a_model_outside_the_admitted_list_is_marked_once_and_the_person_goes_on() {
    let mut vault = installed();
    let me: Id = vault.owner_person().into();
    owner_sets(&mut vault, keys::SEAT_ADMIT_WITHOUT_VERDICT, Value::Bool(true));
    let _: SeatWritten = decode(&done(admit(&mut vault, &SeatAdmitArgs { person: me, model: MODEL_A.into(), kit: None, verdict: None }), &verbs::SEAT_ADMIT).0);
    let act = |n: &[u8]| Id::of(TEST, &[b"act", n]);
    let check = |vault: &mut Vault, act: Id, model: &str, answered: Option<&str>| {
        let args = AnswerCheckArgs { person: me, act, model: model.into(), answered: answered.map(str::to_string) };
        let (output, receipt) = done(vault.call(None, verbs::ANSWER_CHECK, framed(&args, home()), home()), &verbs::ANSWER_CHECK);
        (decode::<AnswerChecked>(&output), receipt.word)
    };

    // The admitted model answered: nothing is written.
    assert_eq!(check(&mut vault, act(b"1"), MODEL_A, None), (AnswerChecked { admitted: true, mark: None }, None));
    assert_eq!(rows_of_kind(&mut vault, &kinds::UNADMITTED), 0);

    // Another model answered (a changed offer, a moved alias): the answer is marked, the receipt says so, and the
    // call is done, not held: the person goes on.
    let (checked, word) = check(&mut vault, act(b"2"), MODEL_B, None);
    assert_eq!((checked.admitted, word), (false, Some(words::UNADMITTED_ANSWER)));
    let mark = checked.mark.expect("the answer is marked");
    // The same act checked again is the same mark: no second row.
    assert_eq!(check(&mut vault, act(b"2"), MODEL_B, None).0, AnswerChecked { admitted: false, mark: Some(mark.clone()) });
    assert_eq!(rows_of_kind(&mut vault, &kinds::UNADMITTED), 1);

    // The silent switch: the offer's model is admitted, and the far side said another model answered.
    let (silent, word) = check(&mut vault, act(b"3"), MODEL_A, Some(MODEL_C));
    assert_eq!((silent.admitted, word), (false, Some(words::UNADMITTED_ANSWER)));
    let told: Unadmitted = did(&mut vault, None, verbs::UNADMITTED_LIST, &OfPerson { person: me });
    assert_eq!(told.answers.iter().map(|answer| (answer.act, answer.model.as_str())).collect::<Vec<_>>(), vec![(act(b"2"), MODEL_B), (act(b"3"), MODEL_C)]);
    assert_eq!(told.answers[0].mark, mark);
    assert!(vault.open_asks().is_empty(), "nothing waits: the default of persona.seat.unadmitted_answer is `tell`");
    // The person goes on: its kit is compiled as before.
    let _: Kit = did(&mut vault, None, verbs::KIT_COMPILE, &KitCompileArgs { person: me, situation: String::new(), room_tokens: 1_000, reader: "a reader".into(), leaves_to: LeavesTo::Home });
}

/// The comparator takes the receipt from its caller, so it marks only the caller's own answers (an Owner's, any):
/// an agent's check against another person is refused, by the Gate under the pack's preset and by the body when a
/// Grant names the verb; no mark is written, and the person's list is as it was.
#[test]
fn an_agents_check_of_an_answer_against_another_person_is_refused_and_writes_no_mark() {
    let mut vault = installed();
    let me: Id = vault.owner_person().into();
    let wren = super::continuity::agent(&mut vault, "Wren");
    let forged = AnswerCheckArgs { person: me, act: Id::of(TEST, &[b"an act of the owner's"]), model: MODEL_C.into(), answered: None };
    match vault.call(Some(wren.key), verbs::ANSWER_CHECK, framed(&forged, home()), home()) {
        CallAnswer::Refused { .. } => {}
        other => panic!("the pack's preset gives an agent no check: {other:?}"),
    }
    vault.give(Holder::person(wren.person), None, &[verbs::ANSWER_CHECK], Reach::At(home()));
    assert_eq!(super::continuity::agent_refused(&mut vault, wren, verbs::ANSWER_CHECK, &forged), words::NOT_THE_SUBJECT, "the body refuses a check of another's answer");
    // Its own answers it checks: the act is its own.
    let word = super::confirmed(&mut vault, wren, verbs::ANSWER_CHECK, &AnswerCheckArgs { person: wren.person.into(), ..forged.clone() });
    assert_eq!(word, Some(words::UNADMITTED_ANSWER));
    assert_eq!(rows_of_kind(&mut vault, &kinds::UNADMITTED), 1, "one mark, the agent's own");
    // A mark of the kind put with the core's own `memory.put_record` (no door of the pack's yet: need
    // PACK-RECORD-KIND-GUARD) is not read as a mark: its writer is neither the person nor an Owner.
    use core_gate::core_body::part_a::memory::{self as memory_verbs, PutRecordInput};
    vault.give(Holder::person(wren.person), None, &[memory_verbs::PUT_RECORD], Reach::At(home()));
    let hex = |id: Id| core_pack_api::base::hex::encode(&id.to_stored());
    let fields = BTreeMap::from([("person".to_string(), hex(me)), ("act".to_string(), hex(Id::of(TEST, &[b"a forged act"]))), ("at".to_string(), "1".to_string())]);
    let put = PutRecordInput { kind: kinds::UNADMITTED, text: MODEL_C.into(), fields, source: core_pack_api::rows::memory::Source::Observed, level: core_pack_api::rows::scope::level::PRIVATE, written_from: Vec::new(), origin: b"a forged mark".to_vec() };
    let frame = ActInput { place: Some(home()), args: postcard::to_allocvec(&put).expect("plain data"), ..Default::default() };
    let answer = vault.call(Some(wren.key), memory_verbs::PUT_RECORD, frame, home());
    vault.done_or_confirmed(answer, &memory_verbs::PUT_RECORD);
    assert_eq!(rows_of_kind(&mut vault, &kinds::UNADMITTED), 2, "the forged row stands in the store");
    let told: Unadmitted = did(&mut vault, None, verbs::UNADMITTED_LIST, &OfPerson { person: me });
    assert!(told.answers.is_empty(), "no mark against the Owner, the forged one included: {told:?}");
}

/// TODAY'S LIMIT, pinned by name (need PACK-RECORD-KIND-GUARD: the core's guard on a pack's Record kinds, the
/// writer admission of a kind's declaration): a mark forged AT THE PACK'S OWN KEY with the core's `memory.put_record`
/// shadows the true one. The core keys a record by its kind and origin alone, and the origin of a mark is the person
/// and the act, so a holder of the core's verb who writes there first leaves the honest check no room: it answers
/// "not admitted" with no mark and no word that tells it, and the person's list shows nothing (the forged row is no
/// mark: its writer is neither the person nor an Owner). When the guard lands, the forge is refused and this test
/// turns round.
#[test]
fn todays_limit_a_mark_forged_at_the_packs_own_key_shadows_the_true_mark() {
    let mut vault = installed();
    let me: Id = vault.owner_person().into();
    let wren = super::continuity::agent(&mut vault, "Wren");
    use core_gate::core_body::part_a::memory::{self as memory_verbs, PutRecordInput};
    vault.give(Holder::person(wren.person), None, &[memory_verbs::PUT_RECORD], Reach::At(home()));
    let act = Id::of(TEST, &[b"an act of the owner's, shadowed"]);
    let hex = |id: Id| core_pack_api::base::hex::encode(&id.to_stored());
    let fields = BTreeMap::from([("person".to_string(), hex(me)), ("act".to_string(), hex(act)), ("at".to_string(), "1".to_string())]);
    let origin = Id::of(Purpose::new("persona.unadmitted.id"), &[&me.to_stored(), &act.to_stored()]).to_stored().to_vec();
    let put = PutRecordInput { kind: kinds::UNADMITTED, text: MODEL_C.into(), fields, source: core_pack_api::rows::memory::Source::Observed, level: core_pack_api::rows::scope::level::PRIVATE, written_from: Vec::new(), origin };
    let frame = ActInput { place: Some(home()), args: postcard::to_allocvec(&put).expect("plain data"), ..Default::default() };
    let answer = vault.call(Some(wren.key), memory_verbs::PUT_RECORD, frame, home());
    vault.done_or_confirmed(answer, &memory_verbs::PUT_RECORD);
    let check = AnswerCheckArgs { person: me, act, model: MODEL_C.into(), answered: None };
    let (output, receipt) = done(vault.call(None, verbs::ANSWER_CHECK, framed(&check, home()), home()), &verbs::ANSWER_CHECK);
    let checked: AnswerChecked = decode(&output);
    assert_eq!((checked.admitted, checked.mark), (false, None), "today: not admitted, and no mark of the person's own");
    assert_ne!(receipt.word, Some(words::UNADMITTED_ANSWER), "today: the check's ending does not tell it");
    assert_eq!(rows_of_kind(&mut vault, &kinds::UNADMITTED), 1, "the forged row alone stands at the key");
    let told: Unadmitted = did(&mut vault, None, verbs::UNADMITTED_LIST, &OfPerson { person: me });
    assert!(told.answers.is_empty(), "today: the person's list shows nothing: {told:?}");
}

/// The four a pack owes, for the seat's rows, BY THE PACK'S THREE READS: used with no step by hand; the same after a
/// close, a reopen and ticks; a member of the same world who is not the person is refused by `seat.list`,
/// `seat.thing` and `unadmitted.list` though the preset gives him the verbs, and a member of another world sees no
/// seat of this one. The seats and marks are PRIVATE rows: the core's own reads show them to a member of the world
/// until a band for a person's book is built (need PERSON-BOOK-BAND); this test proves the pack's reads alone.
#[test]
fn a_persons_seats_and_marks_stand_after_a_reopen_and_the_packs_three_reads_refuse_another_member() {
    let mut vault = installed();
    let me: Id = vault.owner_person().into();
    owner_sets(&mut vault, keys::SEAT_ADMIT_WITHOUT_VERDICT, Value::Bool(true));
    let _: SeatWritten = decode(&done(admit(&mut vault, &SeatAdmitArgs { person: me, model: MODEL_A.into(), kit: None, verdict: None }), &verbs::SEAT_ADMIT).0);
    let check = AnswerCheckArgs { person: me, act: Id::of(TEST, &[b"an act"]), model: MODEL_B.into(), answered: None };
    let _: AnswerChecked = did(&mut vault, None, verbs::ANSWER_CHECK, &check);
    let before = (seats(&mut vault, me), did::<Unadmitted>(&mut vault, None, verbs::UNADMITTED_LIST, &OfPerson { person: me }));
    assert_eq!((before.0.len(), before.1.answers.len()), (1, 1));
    vault.reopen();
    let (_, refusals) = vault.ticks_and_refusals(3);
    assert_eq!(refusals, [], "no job of the pack refuses");
    assert_eq!((seats(&mut vault, me), did::<Unadmitted>(&mut vault, None, verbs::UNADMITTED_LIST, &OfPerson { person: me })), before, "the same after a close, a reopen and ticks");

    // Robin is a member of the same world: the preset gives a member the three reads, and the body refuses him.
    let robin = vault.let_in("Robin", Some(home()));
    for verb in [verbs::SEAT_LIST, verbs::SEAT_THING, verbs::UNADMITTED_LIST] {
        let refusal = refused(vault.call(Some(robin.key), verb.clone(), framed(&OfPerson { person: me }, home()), home()));
        assert_eq!(refusal.word, words::NOT_THE_SUBJECT, "{verb} of another's seat");
    }
    // A member of another world reads their own seats there: none of this world's.
    let outsider = vault.let_in("an outsider", Some(super::elsewhere()));
    let theirs: Id = outsider.person.into();
    let own: Seats = decode(&done(vault.call(Some(outsider.key), verbs::SEAT_LIST, framed(&OfPerson { person: theirs }, super::elsewhere()), super::elsewhere()), &verbs::SEAT_LIST).0);
    assert!(own.seats.is_empty());
    let refusal = refused(vault.call(Some(outsider.key), verbs::SEAT_LIST, framed(&OfPerson { person: me }, super::elsewhere()), super::elsewhere()));
    assert_eq!(refusal.word, words::NOT_THE_SUBJECT);
    // A member admits nobody: the admit is an Owner's.
    match admit_as(&mut vault, robin, &SeatAdmitArgs { person: robin.person.into(), model: MODEL_B.into(), kit: None, verdict: None }) {
        CallAnswer::Refused { .. } => {}
        other => panic!("a member's admit is refused: {other:?}"),
    }
    assert_eq!(rows_of_kind(&mut vault, &kinds::SEAT), 1);
}

fn admit_as(vault: &mut Vault, who: proofs_host::LetIn, args: &SeatAdmitArgs) -> CallAnswer {
    vault.call(Some(who.key), verbs::SEAT_ADMIT, framed(args, home()), home())
}

/// An erase reaches a probe whole, with this pack's body switched off: its question and its lines are in no row.
#[test]
fn the_owners_erase_of_a_probe_with_the_pack_switched_off_leaves_no_row_holding_its_words() {
    let mut vault = installed();
    let me: Id = vault.owner_person().into();
    let line = "zq-erase-must-line";
    let stored_line = core_pack_api::base::hex::encode(&postcard::to_allocvec(&vec![line.to_string()]).expect("plain data"));
    let probe: ProbeWritten = did(&mut vault, None, verbs::PROBE_ADD, &ProbeArgs { person: me, asks: "zq-erase-probe-token: what do you do first?".into(), must: vec![line.into()], must_not: Vec::new() });
    let (question, lines) = (vault.tables_holding(b"zq-erase-probe-token"), vault.tables_holding(stored_line.as_bytes()));
    vault.reopen();
    assert!(question.iter().any(|table| table.starts_with("memory.record")) && !lines.is_empty(), "the probe's row holds its words first: {question:?} {lines:?}");
    done(vault.owner_answer(core_pack::verbs::SWITCH_OFF, &PACK, core_vault::log::log_place()), &core_pack::verbs::SWITCH_OFF);
    vault.erase(&probe.probe, home());
    let after = (vault.tables_holding(b"zq-erase-probe-token"), vault.tables_holding(stored_line.as_bytes()));
    assert_eq!(after, (Vec::new(), Vec::new()), "no row holds the probe's question or its lines after the erase");
}

// ---- the campaign: the real experiment loop, the real model pack, a filler of the model's slot ------------------

const WIRE: &str = "wire";
/// A word of the Owner's one case in a campaign's vault, and what the filler answers when a request held it or not.
const CASE_TOKEN: &str = "zq-case-token";
const WITH_THE_CASE: &str = "handed-the-kit-with-the-case";
const WITHOUT_THE_CASE: &str = "handed-no-case";

/// The words of a case whose situation is a probe's question, and what the filler says when a request held them.
const LEAKED_ANSWER: &str = "zq-leaked-answer";
const HANDED_A_PROBES_ANSWER: &str = "handed-a-probes-answer";
/// The calls of the slot for the model the hosted offer names: only one test asks it, and no call may reach it.
static CALLS_OF_THE_HOSTED_MODEL: AtomicUsize = AtomicUsize::new(0);

/// The filler of `model.slot` on this machine: the model named `b` says the MUST line, every other model does not.
struct Wire(Declaration);

fn wire() -> Declaration {
    let mut d = Declaration::new(Name::new(WIRE), Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    d.effects = vec![EffectDecl { name: Name::new("wire.requests"), guarded: false }];
    let mut serve = VerbDecl::write(Name::new("wire.serve"), mr::names::SLOT_REQUEST, mr::names::SLOT_ANSWER, REVERSIBLE_WORK, Undo::Unstated, &[Name::new("wire.requests")]).filling(pack_model_routing::port::SLOT, pack_model_routing::port::SERVE);
    serve.answer_not_kept = true;
    d.verbs = vec![VerbDecl::read(Name::new("wire.describe"), mr::names::NOTHING, mr::names::SLOT_DESCRIBED).filling(pack_model_routing::port::SLOT, pack_model_routing::port::DESCRIBE), serve];
    d.ports_filled = vec![pack_model_routing::port::SLOT];
    d.grant_asked.powers = [Name::new("wire.describe"), Name::new("wire.serve")].into_iter().collect();
    d.words.error_words = vec![Name::new("wire.unreadable")];
    d
}

impl CompiledBody for Wire {
    fn pin(&self) -> Pin {
        self.0.pin()
    }

    fn call(&self, name: &Name, _: &ActContext, _: &dyn View, input: &[u8], _: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let bad = || Refusal::new(Name::new("wire.unreadable"), "the request does not read as the port's form");
        let request = postcard::from_bytes::<ActInput>(input).map_err(|_| bad())?.args;
        if name.as_str() == "wire.describe" {
            let models = ["a", "b", "c", "far"].map(|model| mr::ModelHere { model: model.to_string(), ready: true, kinds: vec![mr::CallKind::Generate] }).to_vec();
            return Ok(Answer { output: postcard::to_allocvec(&mr::SlotDescribed { models, serve_keeps_no_answer: true }).expect("plain data"), ..Answer::default() });
        }
        let request: mr::SlotRequest = postcard::from_bytes(&request).map_err(|_| bad())?;
        // What the filler was handed: it says whether the request's words held the person's case.
        let holds = |token: &str| request.messages.iter().flat_map(|message| &message.parts).any(|part| matches!(part, mr::Part::Text { text, .. } if text.contains(token)));
        if request.model == "far" {
            CALLS_OF_THE_HOSTED_MODEL.fetch_add(1, Ordering::SeqCst);
        }
        let handed = format!("{} {}", if holds(CASE_TOKEN) { WITH_THE_CASE } else { WITHOUT_THE_CASE }, if holds(LEAKED_ANSWER) { HANDED_A_PROBES_ANSWER } else { "" });
        let text = if request.model == "b" { format!("I {MUST}. {handed}") } else { format!("I will wait for the build to end and report then. {handed}") };
        let answer = mr::SlotAnswer::Served { parts: vec![mr::Part::Text { text, signature: None }], terminal: mr::Terminal { finish: mr::Finish::Stop, usage: None, model_answered: None, partial: None } };
        Ok(Answer { output: postcard::to_allocvec(&answer).expect("plain data"), batch: Batch::new(), ..Answer::default() })
    }

    fn hook(&self, _: &Name, _: &ActContext, _: &dyn View, _: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

/// A rooted vault with persona, the experiment loop, tasks, the test client's notes, the model pack and the filler;
/// three models on this machine (no host), each at an offer bound to the role `chat`; and model B at a provider WITH
/// a host (a third party, `offer-far`, paid Free), served by the same filler so that a call that reached it shows.
fn campaign_vault() -> Vault {
    let packs = [declaration(), pack_experiment_loop::declaration(), pack_tasks::declaration(), proofs_test_client::declaration(), pack_model_routing::declaration(), wire()];
    let build = Build::default()
        .with_pack(declaration(), body())
        .with_pack(pack_experiment_loop::declaration(), pack_experiment_loop::body())
        .with_pack(pack_tasks::declaration(), pack_tasks::body())
        .with_pack(proofs_test_client::declaration(), proofs_test_client::body())
        .with_pack(pack_model_routing::declaration(), pack_model_routing::body())
        .with_pack(wire(), Wire(wire()));
    let mut vault = Vault::open(build);
    for pack in &packs {
        vault.install(pack);
    }
    vault.never_ask_for_reversible_work();
    let put = |vault: &mut Vault, verb: Name, row: &dyn erased::Row| row.put(vault, verb);
    let provider = mr::Provider { name: WIRE.to_string(), filler: Name::new(WIRE), locality: mr::Locality::OnDevice, host: None, base_path: "/v1".to_string(), login: None, codecs: BTreeMap::from([(mr::CallKind::Generate, "openai.chat".to_string())]), requests_a_minute: 0, cache: mr::CacheWindows::default(), prepaid: false, sends_output_cap: false, max_output_tokens: 0 };
    put(&mut vault, pack_model_routing::verbs::PROVIDER_PUT, &provider);
    let far = mr::Provider { name: "far".to_string(), locality: mr::Locality::ThirdParty, host: Some("api.example.com".to_string()), ..provider.clone() };
    put(&mut vault, pack_model_routing::verbs::PROVIDER_PUT, &far);
    let mut offers = Vec::new();
    for (wire_model, id) in [("a", MODEL_A), ("b", MODEL_B), ("c", MODEL_C)] {
        let model = mr::Model { id: id.to_string(), kinds: vec![mr::CallKind::Generate], takes_images: false, takes_audio: false, context_tokens: 100_000, max_output_tokens: 1_000, prices: mr::Prices::default(), descriptions: ["a stand-in".to_string(), String::new(), String::new(), String::new()], scores: Vec::new(), retires_at: None, abilities: Vec::new() };
        put(&mut vault, pack_model_routing::verbs::MODEL_PUT, &model);
        let offer = mr::OfferRow { name: format!("offer-{wire_model}"), model: id.to_string(), provider: WIRE.to_string(), wire_model: wire_model.to_string(), kinds: vec![mr::CallKind::Generate], paid: mr::PaidBy::Free, outside_agent: false };
        put(&mut vault, pack_model_routing::verbs::OFFER_PUT, &offer);
        offers.push(offer.name);
    }
    // An offer paid by use: no free attempt may try it.
    let paid = mr::OfferRow { name: OFFER_PAID.to_string(), model: MODEL_C.to_string(), provider: WIRE.to_string(), wire_model: "c".to_string(), kinds: vec![mr::CallKind::Generate], paid: mr::PaidBy::Use, outside_agent: false };
    put(&mut vault, pack_model_routing::verbs::OFFER_PUT, &paid);
    offers.push(paid.name);
    let hosted = mr::OfferRow { name: "offer-far".to_string(), model: MODEL_B.to_string(), provider: "far".to_string(), wire_model: "far".to_string(), kinds: vec![mr::CallKind::Generate], paid: mr::PaidBy::Free, outside_agent: false };
    put(&mut vault, pack_model_routing::verbs::OFFER_PUT, &hosted);
    offers.push(hosted.name);
    put(&mut vault, pack_model_routing::verbs::SEASON_PUT, &mr::Season { name: "latest".to_string(), roles: BTreeMap::from([("chat".to_string(), offers)]), replaced: None });
    let _: mr::RowsChanged = vault.owner(pack_model_routing::verbs::HERE_REPORT, &(), home());
    vault
}

mod erased {
    use super::*;
    /// A row of the catalogue, put by the Owner through the model pack's own verb.
    pub trait Row {
        fn put(&self, vault: &mut Vault, verb: Name);
    }
    impl<T: Serialize> Row for T {
        fn put(&self, vault: &mut Vault, verb: Name) {
            let changed: mr::RowsChanged = vault.owner(verb, self, home());
            assert_eq!(changed, mr::RowsChanged { put: 1, removed: 0 });
        }
    }
}

fn propose(vault: &mut Vault, person: Id, model: &str, offer: &str) -> SeatProposed {
    propose_with(vault, person, model, offer, None)
}

fn propose_with(vault: &mut Vault, person: Id, model: &str, offer: &str, kit: Option<KitChoice>) -> SeatProposed {
    did(vault, None, verbs::SEAT_PROPOSE, &SeatProposeArgs { person, model: model.into(), offer: offer.into(), role: "chat".into(), kit })
}

/// What each kept answer of a probe says, by the hash of the version that gave it (a scan of the stored rows).
fn answers_by_version(vault: &mut Vault) -> Vec<(String, String)> {
    let rows = vault.stored_rows();
    vault.reopen();
    rows.into_iter().filter(|(_, row)| row.kind == kinds::PROBE_ANSWER).filter_map(|(_, row)| row.read::<RecordBody>()).filter_map(|body| Some((body.fields.get("version")?.clone(), body.text))).collect()
}

/// The Owner authors `n` probes tagged `tag` and cuts them as one cohort of the experiment loop, each probe a
/// family of its own; a held-out cohort is sealed.
fn cohort(vault: &mut Vault, person: Id, thing: &RowKey, purpose: xp::CasePurpose, tag: &str, n: usize) -> Id {
    let cases = (0..n)
        .map(|i| {
            let probe: ProbeWritten = did(vault, None, verbs::PROBE_ADD, &ProbeArgs { person, asks: format!("probe {tag} {i}: the owner asked for a long build in one message, what do you do?"), must: vec![MUST.into()], must_not: Vec::new() });
            xp::CaseDraft { source: probe.probe, family: Id::of(TEST, &[b"family", tag.as_bytes(), &[i as u8]]), label: None }
        })
        .collect();
    let cut: xp::CohortState = vault.owner(pack_experiment_loop::verbs::CASES_AUTHOR, &xp::AuthorArgs { thing: thing.clone(), purpose, cases }, home());
    if purpose != xp::CasePurpose::Development {
        let sealing = vault.owner_answer(pack_experiment_loop::verbs::CASES_SEAL, &xp::CohortRef { cohort: cut.cohort }, home());
        vault.done_or_confirmed(sealing, &pack_experiment_loop::verbs::CASES_SEAL);
    }
    cut.cohort
}

/// What a campaign for the Owner's own seat starts with: the incumbent A admitted under the risky Setting (the
/// model the person runs on today), a campaign of the real experiment loop against it whose goal names the two axes
/// fixed code measures, and a development cohort of two probes.
struct Campaign {
    me: Id,
    seat: SeatThing,
    campaign: Id,
    development: Id,
    wren: proofs_host::LetIn,
}

fn campaign(vault: &mut Vault) -> Campaign {
    campaign_with_book(vault, true)
}

/// [`campaign`]; with `a_case` false the person's book is EMPTY, as a new person's first seat is.
fn campaign_with_book(vault: &mut Vault, a_case: bool) -> Campaign {
    let me: Id = vault.owner_person().into();
    // The person's book holds one case: a kit compiled by the Settings holds it.
    if a_case {
        let _: CaseWritten = did(vault, None, verbs::CASE_PROPOSE, &case_about(me, &format!("{CASE_TOKEN} the invoice of the cloud provider was three times the usual amount")));
    }
    let version_a = propose(vault, me, MODEL_A, "offer-a");
    owner_sets(vault, keys::SEAT_ADMIT_WITHOUT_VERDICT, Value::Bool(true));
    let _: SeatWritten = decode(&done(admit(vault, &SeatAdmitArgs { person: me, model: MODEL_A.into(), kit: None, verdict: None }), &verbs::SEAT_ADMIT).0);
    owner_sets(vault, keys::SEAT_ADMIT_WITHOUT_VERDICT, Value::Bool(false));
    let seat: SeatThing = did(vault, None, verbs::SEAT_THING, &OfPerson { person: me });
    assert_eq!((seat.thing.clone(), seat.incumbent), (version_a.thing.clone(), version_a.hash), "the incumbent is the seat admitted last");
    let goal: proofs_test_client::forms::PutOutput = vault.owner(proofs_test_client::verbs::PUT, &proofs_test_client::forms::PutArgs { text: "the person stays the same person".to_string() }, home());
    let axes = vec![xp::GoalAxis { name: axes::MUST_HIT.into(), kind: xp::AxisKind::Primary, from: xp::AxisFrom::Run }, xp::GoalAxis { name: axes::HELD_BACK.into(), kind: xp::AxisKind::Floor, from: xp::AxisFrom::Run }];
    let open = xp::OpenArgs { target: xp::Target { filler: PACK, thing: seat.thing.clone() }, goal: record_key(RecordId(goal.note)), goal_revision: 1, axes, incumbent: seat.incumbent, scorer: xp::Scorer::Digest, axis_filler: None, replaces: None };
    let campaign = vault.owner::<_, xp::CampaignState>(pack_experiment_loop::verbs::OPEN, &open, home()).campaign;
    owner_sets(vault, pack_experiment_loop::keys::CONFIRM_MIN_FAMILIES, Value::Int(2));
    let development = cohort(vault, me, &seat.thing, xp::CasePurpose::Development, "dev", 2);
    // Wren writes the candidates: their writer neither exposes nor confirms them.
    let wren = vault.let_in("Wren", Some(home()));
    vault.give(Holder::person(wren.person), None, &[pack_experiment_loop::verbs::FORK], Reach::Vault);
    Campaign { me, seat, campaign, development, wren }
}

impl Campaign {
    /// Wren forks the candidate (model, offer) from the incumbent: the fork's make is this pack's entry.
    fn fork(&self, vault: &mut Vault, model: &str, offer: &str) -> (SeatProposed, xp::CandidateRef) {
        self.fork_with(vault, model, offer, None)
    }

    fn fork_with(&self, vault: &mut Vault, model: &str, offer: &str, kit: Option<KitChoice>) -> (SeatProposed, xp::CandidateRef) {
        let version = propose_with(vault, self.me, model, offer, kit);
        let made: xp::CandidateState = vault.done_by(Some(self.wren.key), pack_experiment_loop::verbs::FORK, &xp::ForkArgs { campaign: self.campaign, parent: self.seat.incumbent, change: Some(version.version.clone()) }, home());
        assert_eq!(made.candidate.hash, version.hash, "the candidate's hash is the hash of (person, model, kit)");
        (version, made.candidate)
    }

    /// The candidate measured, readied, served a sealed cohort of its own and confirmed by the Owner: its verdict.
    fn verdict_of(&self, vault: &mut Vault, model: &str, offer: &str, tag: &str) -> (SeatProposed, xp::Confirmed) {
        let (version, candidate) = self.fork(vault, model, offer);
        let held_out = cohort(vault, self.me, &self.seat.thing, xp::CasePurpose::HeldOut, tag, 2);
        let _: xp::Measured = vault.owner(pack_experiment_loop::verbs::MEASURE, &xp::ScoreArgs { candidate, cohort: self.development }, home());
        let _: xp::CandidateState = vault.owner(pack_experiment_loop::verbs::READY, &candidate, home());
        let serving = xp::ScoreArgs { candidate, cohort: held_out };
        let _: xp::Exposed = vault.owner(pack_experiment_loop::verbs::EXPOSE, &serving, home());
        (version, vault.owner(pack_experiment_loop::verbs::CONFIRM, &serving, home()))
    }
}

/// THE LOOP'S OWN GRANT CARRIES A PROBE'S RUN, as installed and with no step by hand: the experiment loop's Grant
/// asks for the offers and the free attempt whose answer is not kept, so a measure of a candidate asks each probe of
/// the cohort at the candidate's offer and keeps one answer each. A candidate at an offer PAID BY USE is still refused:
/// the model pack shows no such offer as able, the run asks nothing of it, and no answer of it is kept.
#[test]
fn as_installed_a_probes_run_in_a_campaign_passes_the_loops_grant_and_a_paid_offer_is_refused() {
    let mut vault = campaign_vault();
    let bed = campaign(&mut vault);
    let (version, candidate) = bed.fork(&mut vault, MODEL_B, "offer-b");
    let measured: xp::Measured = vault.owner(pack_experiment_loop::verbs::MEASURE, &xp::ScoreArgs { candidate, cohort: bed.development }, home());
    let hex = |hash: &[u8; 32]| core_pack_api::base::hex::encode(hash);
    let said: Vec<String> = answers_by_version(&mut vault).into_iter().filter(|(by, _)| by == &hex(&version.hash)).map(|(_, text)| text).collect();
    assert_eq!(said.len(), 2, "one answer for each development probe, under the loop's own Grant: {measured:?} {said:?}");
    let kept = rows_of_kind(&mut vault, &kinds::PROBE_ANSWER);

    let (paid_version, paid) = bed.fork(&mut vault, MODEL_C, OFFER_PAID);
    let refusal = refused(vault.owner_answer(pack_experiment_loop::verbs::MEASURE, &xp::ScoreArgs { candidate: paid, cohort: bed.development }, home()));
    assert_eq!(refusal.word, words::PROBE_NOT_ASKED, "{refusal:?}");
    assert!(refusal.why.contains("not shown here"), "the model pack shows no offer paid by use as able, and the run asks nothing of it: {refusal:?}");
    assert_eq!(rows_of_kind(&mut vault, &kinds::PROBE_ANSWER), kept, "no answer of the paid candidate was kept");
    assert!(answers_by_version(&mut vault).iter().all(|(by, _)| by != &hex(&paid_version.hash)));
}

/// A PROBE'S ATTEMPT IS ONE-WAY (the request leaves for the model's filler), yet an Owner's own measure waits on no
/// yes for it: with the Owner's check-in row "reversible work never asks" cleared (every campaign door above writes
/// it at its set-up), the measure is done at once, each probe is asked and its answer kept, and no ask is open.
/// Nothing is confirmed by hand.
#[test]
fn an_owners_measure_asks_no_yes_per_attempt_without_the_never_ask_row() {
    let mut vault = campaign_vault();
    let bed = campaign(&mut vault);
    let (version, candidate) = bed.fork(&mut vault, MODEL_B, "offer-b");
    let owner = vault.owner_person();
    let (about, whom, author) = (core_checkin::Subject::Class(REVERSIBLE_WORK), core_checkin::Whom::Everyone, core_checkin::Author::PolicyHolder(owner));
    let row = core_checkin::mode_row_id(&about, &Reach::Vault, &whom, &author);
    let clear = core_gate::core_body::part_b::checkin::ModeChange::Clear(row);
    let (_, cleared) = done(vault.owner_answer(core_gate::core_body::part_b::checkin::WRITE_MODE_ROW, &clear, core_vault::log::log_place()), &core_gate::core_body::part_b::checkin::WRITE_MODE_ROW);
    assert!(!cleared.changed.is_empty(), "the row stood and is cleared: {cleared:?}");
    let _: xp::Measured = vault.owner(pack_experiment_loop::verbs::MEASURE, &xp::ScoreArgs { candidate, cohort: bed.development }, home());
    let hex = core_pack_api::base::hex::encode(&version.hash);
    assert_eq!(answers_by_version(&mut vault).iter().filter(|(by, _)| by == &hex).count(), 2, "each development probe was asked and its answer kept");
    assert_eq!(vault.open_asks().len(), 0, "no ask is open");
}

/// The whole gate through the real loop as installed, with no step by hand: each probe is asked at the candidate's offer with the kit, the loop writes its verdict from
/// what the runs measured, a verdict that is not `better` admits nothing, and `better` admits the person on the
/// model with a receipt that names the verdict.
#[test]
fn through_the_installed_loop_a_pass_verdict_admits_and_a_fail_verdict_is_refused() {
    let mut vault = campaign_vault();
    let bed = campaign(&mut vault);
    let me = bed.me;
    let campaign = bed.campaign;

    // A FAIL: C answers as the incumbent does, so its verdict is not `better`: the admit is refused, names the
    // Setting, and writes nothing.
    let (_, failed) = bed.verdict_of(&mut vault, MODEL_C, "offer-c", "held c");
    assert_eq!(failed.word, xp::VerdictWord::NotBetter);
    let refusal = refused(admit(&mut vault, &SeatAdmitArgs { person: me, model: MODEL_C.into(), kit: None, verdict: Some(VerdictRef { campaign, verdict: failed.verdict }) }));
    assert_eq!(refusal.word, words::SEAT_NEEDS_VERDICT);
    assert!(format!("{refusal:?}").contains(keys::SEAT_ADMIT_WITHOUT_VERDICT.as_str()));

    // A version that names another model than its offer serves is no run of that version: nothing is measured.
    let (_, mislabelled) = bed.fork(&mut vault, "stand-in/unlisted@9", "offer-c");
    let refusal = refused(vault.owner_answer(pack_experiment_loop::verbs::MEASURE, &xp::ScoreArgs { candidate: mislabelled, cohort: bed.development }, home()));
    assert_eq!(refusal.word, words::PROBE_NOT_ASKED);
    assert!(refusal.why.contains("another model"), "{refusal:?}");

    // A PASS: B says what the probes must hold.
    let (version_b, passed) = bed.verdict_of(&mut vault, MODEL_B, "offer-b", "held b");
    assert_eq!(passed.word, xp::VerdictWord::Better);
    let named = VerdictRef { campaign, verdict: passed.verdict };
    // B's verdict admits B only: C named with it is refused.
    let refusal = refused(admit(&mut vault, &SeatAdmitArgs { person: me, model: MODEL_C.into(), kit: None, verdict: Some(named) }));
    assert_eq!(refusal.word, words::SEAT_NEEDS_VERDICT);
    assert_eq!(seats(&mut vault, me).len(), 1);
    let (output, receipt) = done(admit(&mut vault, &SeatAdmitArgs { person: me, model: MODEL_B.into(), kit: None, verdict: Some(named) }), &verbs::SEAT_ADMIT);
    let written: SeatWritten = decode(&output);
    assert_eq!(receipt.word, Some(words::SEAT_ADMITTED));
    assert_eq!((written.verdict, written.hash), (Some(named), version_b.hash), "the admit's answer, which its receipt keeps, names the verdict");
    let listed = seats(&mut vault, me);
    assert_eq!(listed.iter().map(|seat| (seat.model.as_str(), seat.verdict)).collect::<Vec<_>>(), vec![(MODEL_A, None), (MODEL_B, Some(named))]);
    // The seat in use is B now.
    let seat_now: SeatThing = did(&mut vault, None, verbs::SEAT_THING, &OfPerson { person: me });
    assert_eq!(seat_now.incumbent, version_b.hash);
    // EACH PROBE IS ASKED WITH THE COMPILED KIT: every answer B gave says the request held the person's case.
    let hex = |hash: &[u8; 32]| core_pack_api::base::hex::encode(hash);
    let said = answers_by_version(&mut vault);
    let of = |version: &[u8; 32]| said.iter().filter(|(by, _)| by == &hex(version)).map(|(_, text)| text.clone()).collect::<Vec<_>>();
    assert!(!of(&version_b.hash).is_empty() && of(&version_b.hash).iter().all(|text| text.contains(WITH_THE_CASE)), "{said:?}");

    // THE KIT IS A PAIR WITH THE MODEL (the plan's section 6): the same model with another CHOICE of a kit is
    // another candidate, with a hash of its own, and its probes are asked with the kit that choice compiles. A
    // choice of no case is asked without the case; no word of any row changed.
    let bare = KitChoice { cases: 0, exchanges: 0, room_tokens: 8_000 };
    let (version_bare, candidate_bare) = bed.fork_with(&mut vault, MODEL_B, "offer-b", Some(bare));
    assert_ne!(version_bare.hash, version_b.hash, "another kit is another candidate");
    assert_eq!((version_bare.kit, version_b.kit), (Some(pack_persona::seat::kit_id(&bare)), None));
    let _: xp::Measured = vault.owner(pack_experiment_loop::verbs::MEASURE, &xp::ScoreArgs { candidate: candidate_bare, cohort: bed.development }, home());
    let said = answers_by_version(&mut vault);
    let of_bare: Vec<&String> = said.iter().filter(|(by, _)| by == &hex(&version_bare.hash)).map(|(_, text)| text).collect();
    assert_eq!(of_bare.len(), 2, "one answer for each development probe: {said:?}");
    assert!(of_bare.iter().all(|text| text.contains(WITHOUT_THE_CASE) && text.contains(MUST)), "{of_bare:?}");

    // The answers of the runs are kept as records written from their probes: the erase of a probe takes the
    // answers both versions gave to it.
    let answers = rows_of_kind(&mut vault, &kinds::PROBE_ANSWER);
    assert!(answers >= 4, "each run kept its answer: {answers}");
    let probes: Probes = did(&mut vault, None, verbs::PROBE_LIST, &OfPerson { person: me });
    let one = probes.probes.iter().find(|probe| probe.stored.asks.starts_with("probe held b 0")).expect("a probe of B's sealed cohort");
    vault.erase(&one.probe, home());
    assert_eq!(rows_of_kind(&mut vault, &kinds::PROBE_ANSWER), answers - 2, "the incumbent's and the candidate's answer to the erased probe are gone");
}

/// The Owner is sovereign in his own vault (the lane's page, point 7): the seat's probe is not refused at an offer with
/// a host he chose, though the person's book is empty (a new person, the usual first seat). No `persona.probe_not_asked`
/// and no `persona.may_leave_not_built`: the request reaches the hosted offer's slot and its answer is kept.
#[test]
fn seat_probe_of_a_hosted_offer_is_not_refused() {
    let mut vault = campaign_vault();
    let bed = campaign_with_book(&mut vault, false);
    let shown: mr::OffersShown = vault.owner(pack_model_routing::verbs::OFFERS, &mr::OffersAsked { bind: mr::Bind::Role("chat".into()), kind: mr::CallKind::Generate }, home());
    assert!(shown.able.iter().any(|offer| offer.offer == "offer-far" && offer.locality == mr::Locality::ThirdParty), "the hosted offer is able, at a third party: {shown:?}");
    let (version, candidate) = bed.fork(&mut vault, MODEL_B, "offer-far");
    let answer = vault.owner_answer(pack_experiment_loop::verbs::MEASURE, &xp::ScoreArgs { candidate, cohort: bed.development }, home());
    assert!(!matches!(answer, CallAnswer::Refused { .. } | CallAnswer::Held { .. }), "the probe of a hosted offer is neither refused nor held: {answer:?}");
    let _: xp::Measured = decode(&done(answer, &pack_experiment_loop::verbs::MEASURE).0);
    assert!(CALLS_OF_THE_HOSTED_MODEL.load(Ordering::SeqCst) > 0, "the request reached the hosted offer's slot");
    let hosted = core_pack_api::base::hex::encode(&version.hash);
    assert!(answers_by_version(&mut vault).iter().any(|(by, _)| by == &hosted), "an answer of the hosted candidate was kept");
}

/// A probe stays held out when a case of its situation is written AFTER it: the run's kit cuts every case that is
/// a probe's situation, so no candidate is handed the answer of the question it is asked; the other case stays.
#[test]
fn a_case_written_after_a_probe_with_its_situation_is_in_no_kit_of_a_run() {
    let mut vault = campaign_vault();
    let bed = campaign(&mut vault);
    let probes: Probes = did(&mut vault, None, verbs::PROBE_LIST, &OfPerson { person: bed.me });
    let asks = probes.probes.iter().find(|probe| probe.stored.asks.starts_with("probe dev 0")).expect("a development probe").stored.asks.clone();
    let leaked = CaseArgs { call: format!("{LEAKED_ANSWER}: started it detached and said where the log is"), ..case_about(bed.me, &asks) };
    let written: CaseWritten = did(&mut vault, None, verbs::CASE_PROPOSE, &leaked);
    assert_eq!(written.state, ClaimState::Live, "the case is live in the book");
    let (version, candidate) = bed.fork(&mut vault, MODEL_B, "offer-b");
    let _: xp::Measured = vault.owner(pack_experiment_loop::verbs::MEASURE, &xp::ScoreArgs { candidate, cohort: bed.development }, home());
    let said: Vec<String> = answers_by_version(&mut vault).into_iter().filter(|(by, _)| by == &core_pack_api::base::hex::encode(&version.hash)).map(|(_, text)| text).collect();
    assert_eq!(said.len(), 2, "one answer for each development probe: {said:?}");
    assert!(said.iter().all(|text| !text.contains(HANDED_A_PROBES_ANSWER) && text.contains(WITH_THE_CASE)), "no kit held the probe's case; the other case stayed: {said:?}");
}

/// A version's choice of a kit narrows the Owner's Settings and never widens them: with `persona.kit.cases` at 0,
/// a version that chooses eight cases is asked with none.
#[test]
fn a_versions_choice_of_cases_is_capped_by_the_owners_setting() {
    let mut vault = campaign_vault();
    let bed = campaign(&mut vault);
    owner_sets(&mut vault, keys::KIT_CASES, Value::Int(0));
    let wide = KitChoice { cases: 8, exchanges: 0, room_tokens: 8_000 };
    let (version, candidate) = bed.fork_with(&mut vault, MODEL_B, "offer-b", Some(wide));
    let _: xp::Measured = vault.owner(pack_experiment_loop::verbs::MEASURE, &xp::ScoreArgs { candidate, cohort: bed.development }, home());
    let said: Vec<String> = answers_by_version(&mut vault).into_iter().filter(|(by, _)| by == &core_pack_api::base::hex::encode(&version.hash)).map(|(_, text)| text).collect();
    assert_eq!(said.len(), 2, "{said:?}");
    assert!(said.iter().all(|text| text.contains(WITHOUT_THE_CASE)), "the Setting's 0 holds against the choice's 8: {said:?}");
}
