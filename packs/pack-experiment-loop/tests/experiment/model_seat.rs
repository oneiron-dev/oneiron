//! A campaign over a model seat: the target's run asks the pack `model` (a stand-in with the published names and
//! classes of its read and its attempt verbs), as a seat's probes do. The loop's own Grant stands on the way of
//! the run, and it names the read of the offers and the free attempt whose answer is not kept: a measure passes
//! the Grant. A run that asks a PAID attempt is still refused, by the power the loop's Grant does not name.

use crate::set_up::*;
use core_grant::words::MISSING_POWER;
use core_pack_api::decls::checkin::classes;
use core_pack_api::decls::grant::powers;
use core_pack_api::decls::setting::Loss;
use core_pack_api::rows::memory::record_key;
use core_pack_api::rows::store::{Batch, Draft, KindDecl, RowKey, Shape, View};
use core_pack_api::{ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl, HookOutcome, HookPoint, InnerCall, MoneyOut, PayerLine, Pin, Quote, Undo, VerbDecl, Version};
use core_gate::types::CallAnswer;
use core_pack_api::base::register::{Name, Refusal};
use pack_experiment_loop::forms::{names as form, *};
use pack_experiment_loop::{model, target, verbs};
use proofs_host::{Build, Vault, refused};

/// The stand-in of the pack `model`: its read of the offers and three of its attempt verbs, by their published
/// names, each declared as the real pack declares it (a write, one-way, its answer not kept; the paid one with
/// money leaving). Its attempts answer a fixed text and send nothing anywhere.
const MODEL: Name = Name::new("model");
const ATTEMPT_PAID_UNKEPT: Name = Name::new("model.attempt.paid.unkept");
const REQUEST_SENT: Name = Name::new("model.request_sent");
const STAND_IN_OFFER: &str = "stand-in-offer-0001";
const STAND_IN_ANSWER: &str = "a stand-in model's answer";

struct StandInModel(Declaration);

fn stand_in_model() -> (Declaration, StandInModel) {
    let mut d = Declaration::new(MODEL, Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    d.effects = vec![EffectDecl { name: REQUEST_SENT, guarded: false }];
    let (asked, answered) = (Name::new("model.form.asked"), Name::new("model.form.answered"));
    let attempt = |name: Name| {
        let mut verb = VerbDecl::write(name.clone(), asked.clone(), answered.clone(), classes::REVERSIBLE_WORK, Undo::OneWay, &[REQUEST_SENT]);
        verb.answer_not_kept = true;
        if name == ATTEMPT_PAID_UNKEPT {
            verb.losses = vec![Loss::MoneyLeaving];
            verb.money = Some(MoneyOut { quote: Quote::Input { unit: Name::new("model.unit.micro_usd") }, payer: PayerLine::OfPlace });
        }
        verb
    };
    d.verbs = vec![VerbDecl::read(model::OFFERS, asked.clone(), answered.clone()), attempt(model::ATTEMPT_FREE_UNKEPT), attempt(ATTEMPT_PAID_UNKEPT)];
    (d.clone(), StandInModel(d))
}

impl CompiledBody for StandInModel {
    fn pin(&self) -> Pin {
        self.0.pin()
    }

    fn call(&self, name: &Name, _cx: &ActContext, _view: &dyn View, _input: &[u8], _core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let output = if *name == model::OFFERS { bytes(&vec![STAND_IN_OFFER.to_string()]) } else { bytes(&STAND_IN_ANSWER.to_string()) };
        Ok(Answer { output, batch: Batch::new(), ..Answer::default() })
    }

    fn hook(&self, _hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

/// `seat`: a filler of `experiment.target` whose run is a seat's probe. It asks the offers, then one attempt: the
/// free one whose answer is not kept, or the paid one for a version made from the change named "paid". Its own
/// Grant names all three, so what refuses a paid run is the loop's Grant.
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

fn bytes<T: serde::Serialize>(value: &T) -> Vec<u8> {
    postcard::to_allocvec(value).expect("plain data")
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
                for verb in [model::OFFERS, attempt] {
                    // A paid attempt carries its quote in the frame, as the model pack's walk sends it.
                    let amount = (verb == ATTEMPT_PAID_UNKEPT).then_some(1_000);
                    match core.call_verb(&verb, &ActInput { args: bytes(&()), amount, ..ActInput::default() }.encode()) {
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
/// one candidate made from `change` and a development cohort of one case. The measure's answer, its hold confirmed
/// by the Owner when the Gate asks him.
fn measure_a_candidate_made_from(change: &str) -> CallAnswer {
    let (model_declaration, model_body) = stand_in_model();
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
    let made: CandidateState = vault.owner(verbs::FORK, &ForkArgs { campaign: opened.campaign, parent: INCUMBENT, change: Some(RowKey::new(SEAT_VERSION, change.as_bytes().to_vec())) }, home());
    let source = note(&mut vault, "the task of the one case", home());
    let case = CaseDraft { source, family: core_pack_api::base::fingerprint::Id::of(core_pack_api::base::fingerprint::Purpose::new("experiment.real_vault_test"), &[b"seat family"]), label: Some(digest_of(STAND_IN_ANSWER)) };
    let cut: CohortState = vault.owner(verbs::CASES_AUTHOR, &AuthorArgs { thing, purpose: CasePurpose::Development, cases: vec![case] }, home());
    let args = ScoreArgs { candidate: made.candidate, cohort: cut.cohort };
    let mut measured = vault.owner_answer(verbs::MEASURE, &args, home());
    // A one-way attempt under the Owner's own measure may wait for his confirm: he gives it, and says it again.
    for _ in 0..4 {
        let CallAnswer::Held { .. } = measured else { break };
        drop(vault.confirm_the_one_open_ask());
        measured = vault.owner_answer(verbs::MEASURE, &args, home());
    }
    measured
}

#[test]
fn a_campaign_whose_targets_run_asks_the_model_offers_and_a_free_unkept_attempt_passes_the_loops_grant_and_measures() {
    let measured = proofs_host::done(measure_a_candidate_made_from("free"), &verbs::MEASURE).0;
    let measured: Measured = proofs_host::decode(&measured);
    // Both versions ran through the stand-in model, and the output each kept is the model's answer: the case passes.
    assert_eq!((measured.cases, measured.axes), (1, vec![AxisMeasured { name: QUALITY.into(), kind: AxisKind::Primary, before: MILLION, after: MILLION }]));
}

#[test]
fn a_campaign_whose_targets_run_asks_a_paid_attempt_is_refused_by_the_power_the_loops_grant_does_not_name() {
    let refusal = refused(measure_a_candidate_made_from("paid"));
    assert_eq!(refusal.word, MISSING_POWER, "{refusal:?}");
    assert!(refusal.why.contains(ATTEMPT_PAID_UNKEPT.as_str()), "the refusal names the paid attempt: {refusal:?}");
}

/// What the loop asks of the pack `model`, and nothing more: the read of the offers and the free attempt whose
/// answer is not kept. No paid attempt, no kept answer, no call that walks and sends.
#[test]
fn the_loops_grant_asks_of_the_model_pack_its_read_and_its_free_unkept_attempt_and_no_paid_attempt_kept_answer_or_send() {
    let asked: Vec<String> = pack_experiment_loop::declaration().grant_asked.powers.iter().map(|power| power.as_str().to_string()).filter(|power| power.starts_with("model.")).collect();
    assert_eq!(asked, vec![model::ATTEMPT_FREE_UNKEPT.as_str().to_string(), model::OFFERS.as_str().to_string()]);
}
