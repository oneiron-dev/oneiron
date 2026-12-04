//! A campaign over a model seat: the target's run asks the pack `model` (a stand-in with the published names and
//! classes of its read and its attempt verbs), as a seat's probes do. The loop's own Grant stands on the way of
//! the run, and it names the read of the offers and the free attempt whose answer is not kept: a measure passes
//! the Grant, and the free attempt SENDS the run's request (the case) to the model's filler. A run that asks a
//! PAID attempt is still refused, by the power the loop's Grant does not name.

use crate::set_up::*;
use core_grant::words::MISSING_POWER;
use core_pack_api::decls::checkin::classes;
use core_pack_api::decls::grant::{Holder, Reach, pack_holder, powers};
use core_pack_api::decls::setting::Loss;
use core_pack_api::rows::memory::record_key;
use core_pack_api::rows::store::{Batch, Draft, KindDecl, RowKey, Shape, View};
use core_pack_api::{ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl, HookOutcome, HookPoint, InnerCall, MoneyOut, PayerLine, Pin, Quote, Undo, VerbDecl, Version};
use core_gate::types::CallAnswer;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use pack_experiment_loop::forms::{names as form, *};
use pack_experiment_loop::{PACK, keys, model, target, verbs};
use pack_model_routing::verbs::ATTEMPT_PAID_UNKEPT;
use proofs_host::{Build, Vault, refused};
use std::sync::{Arc, Mutex};

/// The stand-in of the pack `model`: its read of the offers and two of its attempt verbs, by the real pack's
/// names, each with the real class, undo, effects, money and "answer not kept" (a write, one-way, its answer not
/// kept, effects `model.request_sent` and `model.rows`; the paid one with money leaving). One difference: the real
/// attempts also declare `.calling(model.slot, serve)` and hand the request to the slot's filler; the stand-in
/// declares no port, keeps each request it is handed (`Sent`) and answers a fixed text. A port's fill is judged as
/// its filler's power (need G1), so the loop's Grant meets the same verbs either way.
const MODEL: Name = Name::new("model");
const REQUEST_SENT: Name = Name::new("model.request_sent");
const MODEL_ROWS: Name = Name::new("model.rows");
const STAND_IN_OFFER: &str = "stand-in-offer-0001";
const STAND_IN_ANSWER: &str = "a stand-in model's answer";

/// The requests the stand-in's attempts were handed, in order: the verb and the request's bytes.
type Sent = Arc<Mutex<Vec<(Name, Vec<u8>)>>>;

struct StandInModel(Declaration, Sent);

fn stand_in_model(sent: Sent) -> (Declaration, StandInModel) {
    let mut d = Declaration::new(MODEL, Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    d.effects = vec![EffectDecl { name: REQUEST_SENT, guarded: false }, EffectDecl { name: MODEL_ROWS, guarded: false }];
    let (asked, answered) = (Name::new("model.form.asked"), Name::new("model.form.answered"));
    let attempt = |name: Name| {
        let mut verb = VerbDecl::write(name.clone(), asked.clone(), answered.clone(), classes::REVERSIBLE_WORK, Undo::OneWay, &[REQUEST_SENT, MODEL_ROWS]);
        verb.answer_not_kept = true;
        if name == ATTEMPT_PAID_UNKEPT {
            verb.losses = vec![Loss::MoneyLeaving];
            verb.money = Some(MoneyOut { quote: Quote::Input { unit: Name::new("model.unit.micro_usd") }, payer: PayerLine::OfPlace });
        }
        verb
    };
    d.verbs = vec![VerbDecl::read(model::OFFERS, asked.clone(), answered.clone()), attempt(model::ATTEMPT_FREE_UNKEPT), attempt(ATTEMPT_PAID_UNKEPT)];
    (d.clone(), StandInModel(d, sent))
}

impl CompiledBody for StandInModel {
    fn pin(&self) -> Pin {
        self.0.pin()
    }

    fn call(&self, name: &Name, _cx: &ActContext, _view: &dyn View, input: &[u8], _core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        if *name != model::OFFERS {
            let request = postcard::from_bytes::<ActInput>(input).map(|frame| frame.args).unwrap_or_default();
            self.1.lock().expect("one test thread").push((name.clone(), request));
        }
        let output = if *name == model::OFFERS { bytes(&vec![STAND_IN_OFFER.to_string()]) } else { bytes(&STAND_IN_ANSWER.to_string()) };
        Ok(Answer { output, batch: Batch::new(), ..Answer::default() })
    }

    fn hook(&self, _hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

/// `seat`: a filler of `experiment.target` whose run is a seat's probe. It asks the offers, then one attempt with
/// the run's case as its request: the free one whose answer is not kept, or the paid one for a version made from
/// the change named "paid". Its own Grant names all three, so what refuses a paid run is the loop's Grant.
const SEAT: Name = Name::new("seat");
const SEAT_VERSION: Name = Name::new("seat.version");
const SEAT_OUTPUT: Name = Name::new("seat.output");
const SEAT_ROWS: Name = Name::new("seat.rows");
const SEAT_UNREADABLE: Name = Name::new("seat.unreadable");

struct Seat(Declaration);

fn seat() -> (Declaration, Seat) {
    let mut d = Declaration::new(SEAT, Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    d.kinds = vec![KindDecl::new(SEAT_VERSION, SEAT_VERSION, Shape::Table), KindDecl::new(SEAT_OUTPUT, core_pack_api::rows::memory::TABLE_RECORD, Shape::Record)];
    d.effects = vec![EffectDecl { name: SEAT_ROWS, guarded: false }];
    let write = |name: &str, input: Name, output: Name| VerbDecl::write(Name::parse(name).expect("a name"), input, output, classes::REVERSIBLE_WORK, Undo::Unstated, &[SEAT_ROWS]);
    d.verbs = vec![
        write("seat.make", form::MAKE_REQUEST, form::MADE).filling(target::PORT, target::MAKE),
        write("seat.run", form::RUN_REQUEST, form::RAN).filling(target::PORT, target::RUN),
        VerbDecl::read(Name::new("seat.compare"), form::COMPARE_REQUEST, form::COMPARE_BYTES).filling(target::PORT, target::COMPARE),
    ];
    d.ports_filled = vec![target::PORT];
    d.grant_asked.powers = [Name::new("seat.make"), Name::new("seat.run"), Name::new("seat.compare"), powers::READ, model::OFFERS, model::ATTEMPT_FREE_UNKEPT, ATTEMPT_PAID_UNKEPT].into_iter().collect();
    d.words.error_words = vec![SEAT_UNREADABLE];
    (d.clone(), Seat(d))
}

impl CompiledBody for Seat {
    fn pin(&self) -> Pin {
        self.0.pin()
    }

    fn call(&self, name: &Name, cx: &ActContext, view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let unreadable = || Refusal::new(SEAT_UNREADABLE, format!("the request of {name} does not read as its form"));
        let request = postcard::from_bytes::<ActInput>(input).map_err(|_| unreadable())?.args;
        let answer = |output: Vec<u8>, batch: Batch| Ok(Answer { output, batch, ..Answer::default() });
        let made_from = |version: &VersionHash| view.get(&RowKey::new(SEAT_VERSION, version.to_vec())).and_then(|row| row.read::<Vec<u8>>()).unwrap_or_else(|| version.to_vec());
        match name.as_str() {
            "seat.make" => {
                let make: MakeRequest = postcard::from_bytes(&request).map_err(|_| unreadable())?;
                let change = make.change.map(|change| change.key).unwrap_or_default();
                let hash = made_hash(&make.parents, &Some(RowKey::new(SEAT_VERSION, change.clone())));
                let key = RowKey::new(SEAT_VERSION, hash.to_vec());
                answer(bytes(&Made { hash, version: key.clone() }), Batch::new().put(Draft::of(key, SEAT_VERSION, cx.place, &change)))
            }
            "seat.run" => {
                let run: RunRequest = postcard::from_bytes(&request).map_err(|_| unreadable())?;
                let attempt = if made_from(&run.version) == b"paid" { ATTEMPT_PAID_UNKEPT } else { model::ATTEMPT_FREE_UNKEPT };
                let mut text = String::new();
                for verb in [model::OFFERS, attempt.clone()] {
                    // A paid attempt carries its quote in the frame, as the model pack's walk sends it. The attempt's
                    // request is the run's case, as a probe hands its task to the model.
                    let amount = (verb == ATTEMPT_PAID_UNKEPT).then_some(1_000);
                    let args = if verb == attempt { bytes(&run.case) } else { bytes(&()) };
                    match core.call_verb(&verb, &ActInput { args, amount, ..ActInput::default() }.encode()) {
                        InnerCall::Done(said) => text = postcard::from_bytes::<Vec<String>>(&said).map(|offers| offers.join(" ")).or_else(|_| postcard::from_bytes::<String>(&said)).map_err(|_| unreadable())?,
                        InnerCall::Held(held) => return Ok(Answer::waiting_on(held)),
                        InnerCall::DoneNotAtHand(_) => return Err(unreadable()),
                        InnerCall::Refused(refusal) => return Err(refusal),
                    }
                }
                let kind = self.0.kinds.iter().find(|kind| kind.name == SEAT_OUTPUT).expect("declared");
                let writer = core_pack_api::rows::memory::WriteContext { writer: core_pack_api::rows::memory::Writer { id: cx.actor.id, class: core_pack_api::rows::memory::WriterClass::Agent }, at: cx.at };
                let new = core_pack_api::rows::memory::NewRecord { place: cx.place, text: text.clone(), fields: Default::default(), source: core_pack_api::rows::memory::Source::Generated, level: core_pack_api::rows::scope::level::PRIVATE, written_from: Vec::new(), origin: bytes(&(run.version, &run.case)) };
                let (kept, batch) = core.memory().put_record(view, kind, &writer, new)?;
                answer(bytes(&Ran { output: record_key(kept), digest: digest_of(&text), measures: Vec::new() }), batch)
            }
            "seat.compare" => {
                let compare: CompareRequest = postcard::from_bytes(&request).map_err(|_| unreadable())?;
                answer(bytes(&CompareBytes { bytes: made_from(&compare.version) }), Batch::new())
            }
            _ => Err(unreadable()),
        }
    }

    fn hook(&self, _hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

/// A rooted vault with the loop, the seat, the stand-in model and the notes pack; a campaign over the seat with
/// one candidate made from `change`, a development cohort of one case and a sealed held-out cohort of one case.
struct SeatBed {
    vault: Vault,
    sent: Sent,
    candidate: CandidateRef,
    development: Id,
    held_out: Id,
    sealed_case: RowKey,
}

fn seat_bed(change: &str) -> SeatBed {
    let sent = Sent::default();
    let (model_declaration, model_body) = stand_in_model(sent.clone());
    let (seat_declaration, seat_body) = seat();
    let build = Build::default()
        .with_pack(pack_experiment_loop::declaration(), pack_experiment_loop::body())
        .with_pack(seat_declaration.clone(), seat_body)
        .with_pack(model_declaration.clone(), model_body)
        .with_pack(proofs_test_client::declaration(), proofs_test_client::body());
    let mut vault = Vault::open(build);
    for declaration in [pack_experiment_loop::declaration(), seat_declaration, model_declaration, proofs_test_client::declaration()] {
        vault.install(&declaration);
    }
    vault.never_ask_for_reversible_work();
    let thing = note(&mut vault, "the model seat whose probes are measured", home());
    let goal = note(&mut vault, "the goal: the seat answers", home());
    let opened: CampaignState = vault.owner(
        verbs::OPEN,
        &OpenArgs { target: Target { filler: SEAT, thing: thing.clone() }, goal, goal_revision: GOAL_REVISION, axes: quality(), incumbent: INCUMBENT, scorer: Scorer::Digest, axis_filler: None, replaces: None },
        home(),
    );
    // A member forks the candidate, so that the Owner may expose and confirm it (its writer may do neither).
    let writer = vault.let_in("Wren", Some(home()));
    vault.give(Holder::person(writer.person), None, &[verbs::FORK], Reach::Vault);
    let made: CandidateState = vault.done_by(Some(writer.key), verbs::FORK, &ForkArgs { campaign: opened.campaign, parent: INCUMBENT, change: Some(RowKey::new(SEAT_VERSION, change.as_bytes().to_vec())) }, home());
    let cohort = |vault: &mut Vault, purpose: CasePurpose, task: &str| {
        let source = note(vault, task, home());
        let case = CaseDraft { source: source.clone(), family: core_pack_api::base::fingerprint::Id::of(core_pack_api::base::fingerprint::Purpose::new("experiment.real_vault_test"), &[task.as_bytes()]), label: Some(digest_of(STAND_IN_ANSWER)) };
        let cut: CohortState = vault.owner(verbs::CASES_AUTHOR, &AuthorArgs { thing: thing.clone(), purpose, cases: vec![case] }, home());
        (cut.cohort, source)
    };
    let (development, _) = cohort(&mut vault, CasePurpose::Development, "the task of the one shown case");
    let (held_out, sealed_case) = cohort(&mut vault, CasePurpose::HeldOut, "the task of the one sealed case");
    owner_confirming(&mut vault, verbs::CASES_SEAL, &CohortRef { cohort: held_out }, home());
    SeatBed { vault, sent, candidate: made.candidate, development, held_out, sealed_case }
}

/// The Owner's call of `verb`; a one-way attempt under it may wait for his confirm: he gives it, and says it again.
fn owner_answer_confirmed(vault: &mut Vault, verb: Name, args: &ScoreArgs) -> CallAnswer {
    let mut answered = vault.owner_answer(verb.clone(), args, home());
    for _ in 0..8 {
        let CallAnswer::Held { .. } = answered else { break };
        drop(vault.confirm_the_one_open_ask());
        answered = vault.owner_answer(verb.clone(), args, home());
    }
    answered
}

fn measure_on_development(bed: &mut SeatBed) -> CallAnswer {
    let args = ScoreArgs { candidate: bed.candidate, cohort: bed.development };
    owner_answer_confirmed(&mut bed.vault, verbs::MEASURE, &args)
}

#[test]
fn a_campaign_whose_targets_run_asks_the_model_offers_and_a_free_unkept_attempt_passes_the_loops_grant_and_measures() {
    let mut bed = seat_bed("free");
    let measured = proofs_host::done(measure_on_development(&mut bed), &verbs::MEASURE).0;
    let measured: Measured = proofs_host::decode(&measured);
    // Both versions ran through the stand-in model, and the output each kept is the model's answer: the case passes.
    assert_eq!((measured.cases, measured.axes), (1, vec![AxisMeasured { name: QUALITY.into(), kind: AxisKind::Primary, before: MILLION, after: MILLION }]));
}

/// The paid door and its green twin: the loop's Grant names no paid attempt, so a run that asks one is refused by
/// that power; given the paid attempt's power by the Owner, the loop's holder lets the same run past the Grant.
/// So the refusal is the loop's, not the Owner's or the seat's.
#[test]
fn a_campaign_whose_targets_run_asks_a_paid_attempt_is_refused_by_the_power_the_loops_grant_does_not_name_and_passes_once_the_loop_holds_it() {
    let mut bed = seat_bed("paid");
    let refusal = refused(measure_on_development(&mut bed));
    assert_eq!(refusal.word, MISSING_POWER, "{refusal:?}");
    assert!(refusal.why.contains(ATTEMPT_PAID_UNKEPT.as_str()), "the refusal names the paid attempt: {refusal:?}");
    assert!(!bed.sent.lock().expect("one test thread").iter().any(|(verb, _)| *verb == ATTEMPT_PAID_UNKEPT), "no paid attempt was handed a request");
    bed.vault.give(pack_holder(&PACK), None, &[ATTEMPT_PAID_UNKEPT], Reach::Vault);
    let passed = measure_on_development(&mut bed);
    // Past the Grant, the Gate's next judge is the money's: the stand-in place has no line to pay from.
    let refusal = refused(passed);
    assert_eq!(refusal.word.as_str(), "gate.no_line_of_place", "the loop's holder passed the Grant; the money's judge answers next: {refusal:?}");
}

/// What the loop asks of the pack `model`, and nothing more: the read of the offers and the free attempt whose
/// answer is not kept (the attempt SENDS the run's request to the model's filler). No paid attempt, no kept
/// answer, no walk (`model.generate` and its kin). The names are the real pack's.
#[test]
fn the_loops_grant_asks_of_the_model_pack_its_read_and_its_free_unkept_attempt_and_no_paid_attempt_kept_answer_or_walk() {
    assert_eq!((model::OFFERS, model::ATTEMPT_FREE_UNKEPT), (pack_model_routing::verbs::OFFERS, pack_model_routing::verbs::ATTEMPT_FREE_UNKEPT), "the loop spells the model pack's names as it publishes them");
    let asked: Vec<String> = pack_experiment_loop::declaration().grant_asked.powers.iter().map(|power| power.as_str().to_string()).filter(|power| power.starts_with("model.")).collect();
    assert_eq!(asked, vec![model::ATTEMPT_FREE_UNKEPT.as_str().to_string(), model::OFFERS.as_str().to_string()]);
}

/// OWED TO THE CORE (G6; the lead's line EXPLOOP-ROUTE-G6): "with the route closed no case leaves". The Gate binds
/// a call's audience with no route (core-gate, `judge_flight`, TRIAL[gate-g6-2]): no route is checked at the model
/// verb, so no route can be closed. This door PINS WHAT HAPPENS TODAY: a confirm's run on a SEALED held-out case
/// hands that case to the model's free attempt under the loop's Grant. When the core checks the route, this door
/// turns red and is written again as the sentence's own: with the route closed, the attempt is refused and the
/// sealed case is handed to no attempt.
#[test]
fn pinned_today_owed_to_the_core_g6_with_the_route_closed_no_case_leaves_no_route_is_checked_so_a_confirms_run_hands_the_sealed_case_to_the_free_attempt() {
    let mut bed = seat_bed("free");
    owner_sets(&mut bed.vault, keys::CONFIRM_MIN_FAMILIES, 1);
    proofs_host::done(measure_on_development(&mut bed), &verbs::MEASURE);
    let _: CandidateState = bed.vault.owner(verbs::READY, &bed.candidate, home());
    let args = ScoreArgs { candidate: bed.candidate, cohort: bed.held_out };
    owner_confirming(&mut bed.vault, verbs::EXPOSE, &args, home());
    let before = bed.sent.lock().expect("one test thread").len();
    proofs_host::done(owner_answer_confirmed(&mut bed.vault, verbs::CONFIRM, &args), &verbs::CONFIRM);
    let sent: Vec<(Name, Vec<u8>)> = bed.sent.lock().expect("one test thread")[before..].to_vec();
    let sealed = bytes(&bed.sealed_case);
    assert!(sent.iter().any(|(verb, request)| *verb == model::ATTEMPT_FREE_UNKEPT && *request == sealed), "TODAY the sealed case reaches the free attempt (no route is checked, G6): {sent:?}");
}
