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
use pack_persona::forms::{AnswerCheckArgs, AnswerChecked, CaseArgs, CaseWritten, ClaimState, KitChoice, OfPerson, ProbeArgs, ProbeWritten, Probes, SeatAdmitArgs, SeatProposeArgs, SeatProposed, SeatThing, SeatWritten, Seats, Unadmitted, VerdictRef, axes};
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

fn case_about(person: Id, situation: &str) -> CaseArgs {
    CaseArgs { person, situation: situation.into(), tempting: "wait for the build to end and report then".into(), call: "started the build detached and said at once where its log is".into(), quotes: Vec::new(), why: "the owner waits for the answer, not for the build".into(), rule: "start long work so that it outlives the turn, then answer".into() }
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

    // Design's ruling (23 Dec 06:04): the three persona seat reads are open in `member`, and
    // return exactly the rows the core's own view gives the caller; turning them off on `member`
    // via `grant.set_power` parks calls on another person's seat for Owner approval.
    let robin = vault.let_in("Robin", Some(home()));
    let robin_seats: Seats = decode(
        &done(
            vault.call(
                Some(robin.key),
                verbs::SEAT_LIST,
                framed(&OfPerson { person: me }, home()),
                home(),
            ),
            &verbs::SEAT_LIST,
        )
        .0,
    );
    assert_eq!(robin_seats.seats.len(), before.0.len());
    for verb in [verbs::SEAT_LIST, verbs::SEAT_THING, verbs::UNADMITTED_LIST] {
        vault.set_role_power(
            &verb,
            core_pack_api::decls::grant::roles::MEMBER,
            Reach::Vault,
            false,
        );
        let ans = vault.call(
            Some(robin.key),
            verb.clone(),
            framed(&OfPerson { person: me }, home()),
            home(),
        );
        let CallAnswer::Held { held, .. } = ans else {
            panic!("{verb} of another's seat must hold once turned off on member: {ans:?}");
        };
        let snap = vault.host().gate().store.snapshot();
        let (hrow, _) = core_gate::call::read_held(&snap, &held).unwrap();
        vault.deny_power_ask(hrow.ask);
        vault.tick_after(86_400_001);
        vault.ticks(4);
    }
    // A member of another world reads their own seats there: none of this world's.
    let outsider = vault.let_in("an outsider", Some(super::elsewhere()));
    let theirs: Id = outsider.person.into();
    let own: Seats = decode(&done(vault.call(Some(outsider.key), verbs::SEAT_LIST, framed(&OfPerson { person: theirs }, super::elsewhere()), super::elsewhere()), &verbs::SEAT_LIST).0);
    assert!(own.seats.is_empty());
    let ans = vault.call(
        Some(outsider.key),
        verbs::SEAT_LIST,
        framed(&OfPerson { person: me }, super::elsewhere()),
        super::elsewhere(),
    );
    assert!(
        matches!(ans, CallAnswer::Held { .. }),
        "seat.list turned off on member must hold: {ans:?}"
    );
    // A member admits nobody: `persona.power.seat.admit` is admin-only, so member holds for Owner.
    match admit_as(&mut vault, robin, &SeatAdmitArgs { person: robin.person.into(), model: MODEL_B.into(), kit: None, verdict: None }) {
        CallAnswer::Held { .. } | CallAnswer::Refused { .. } => {}
        other => panic!("a member's admit cannot succeed: {other:?}"),
    }
    assert_eq!(rows_of_kind(&mut vault, &kinds::SEAT), 1);
}

fn admit_as(vault: &mut Vault, who: proofs_host::LetIn, args: &SeatAdmitArgs) -> CallAnswer {
    vault.call(Some(who.key), verbs::SEAT_ADMIT, framed(args, home()), home())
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
        let offer = mr::OfferRow {
            name: format!("offer-{wire_model}"),
            model: id.to_string(),
            provider: WIRE.to_string(),
            wire_model: wire_model.to_string(),
            kinds: vec![mr::CallKind::Generate],
            paid: mr::PaidBy::Free,
            outside_agent: false,
            question_prefix: String::new(),
            document_prefix: String::new(),
            question_fields: BTreeMap::new(),
            document_fields: BTreeMap::new(),
        };
        put(&mut vault, pack_model_routing::verbs::OFFER_PUT, &offer);
        offers.push(offer.name);
    }
    // An offer paid by use: no free attempt may try it.
    let paid = mr::OfferRow {
        name: OFFER_PAID.to_string(),
        model: MODEL_C.to_string(),
        provider: WIRE.to_string(),
        wire_model: "c".to_string(),
        kinds: vec![mr::CallKind::Generate],
        paid: mr::PaidBy::Use,
        outside_agent: false,
        question_prefix: String::new(),
        document_prefix: String::new(),
        question_fields: BTreeMap::new(),
        document_fields: BTreeMap::new(),
    };
    put(&mut vault, pack_model_routing::verbs::OFFER_PUT, &paid);
    offers.push(paid.name);
    let hosted = mr::OfferRow {
        name: "offer-far".to_string(),
        model: MODEL_B.to_string(),
        provider: "far".to_string(),
        wire_model: "far".to_string(),
        kinds: vec![mr::CallKind::Generate],
        paid: mr::PaidBy::Free,
        outside_agent: false,
        question_prefix: String::new(),
        document_prefix: String::new(),
        question_fields: BTreeMap::new(),
        document_fields: BTreeMap::new(),
    };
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
    propose_with(vault, None, person, model, offer, None)
}

fn propose_with(vault: &mut Vault, who: Option<proofs_host::LetIn>, person: Id, model: &str, offer: &str, kit: Option<KitChoice>) -> SeatProposed {
    did(vault, who, verbs::SEAT_PROPOSE, &SeatProposeArgs { person, model: model.into(), offer: offer.into(), role: "chat".into(), kit })
}

/// What each kept answer of a probe says, by the hash of the version that gave it (a scan of the stored rows).
fn answers_by_version(vault: &mut Vault) -> Vec<(String, String)> {
    let rows = vault.stored_rows();
    vault.reopen();
    rows.into_iter().filter(|(_, row)| row.kind == kinds::PROBE_ANSWER).filter_map(|(_, row)| row.read::<RecordBody>()).filter_map(|body| Some((body.fields.get("version")?.clone(), body.text))).collect()
}

/// `who` (`None`: the Owner) authors `n` probes tagged `tag` and the Owner cuts them as one cohort of the experiment
/// loop, each probe a family of its own; a held-out cohort is sealed.
fn cohort(vault: &mut Vault, who: Option<proofs_host::LetIn>, person: Id, thing: &RowKey, purpose: xp::CasePurpose, tag: &str, n: usize) -> Id {
    let cases = (0..n)
        .map(|i| {
            let probe: ProbeWritten = did(vault, who, verbs::PROBE_ADD, &ProbeArgs { person, asks: format!("probe {tag} {i}: the owner asked for a long build in one message, what do you do?"), must: vec![MUST.into()], must_not: Vec::new() });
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

/// The power a Grant names to open a verb of the Owner's.
fn opening(verb: &Name) -> Name {
    core_pack_api::act_power_name(verb.as_str()).expect("the verb has an act power")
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
    owner_sets(vault, pack_experiment_loop::keys::CONFIRM_MIN_FAMILIES, Value::Int(2));
    let campaign = vault.owner::<_, xp::CampaignState>(pack_experiment_loop::verbs::OPEN, &open, home()).campaign;
    let development = cohort(vault, None, me, &seat.thing, xp::CasePurpose::Development, "dev", 2);
    // Wren writes the candidates and the held-out probes, under the Owner's openings: what is written under one
    // serves a campaign as the Owner's own. The candidates' writer neither exposes nor confirms them.
    let wren = vault.let_in("Wren", Some(home()));
    vault.give(Holder::person(wren.person), None, &[pack_experiment_loop::verbs::FORK, core_pack_api::decls::grant::powers::READ, verbs::SEAT_PROPOSE, verbs::PROBE_ADD, opening(&verbs::SEAT_PROPOSE), opening(&verbs::PROBE_ADD)], Reach::Vault);
    Campaign { me, seat, campaign, development, wren }
}

impl Campaign {
    /// Wren forks the candidate (model, offer) from the incumbent: the fork's make is this pack's entry.
    fn fork(&self, vault: &mut Vault, model: &str, offer: &str) -> (SeatProposed, xp::CandidateRef) {
        self.fork_with(vault, model, offer, None)
    }

    fn fork_with(&self, vault: &mut Vault, model: &str, offer: &str, kit: Option<KitChoice>) -> (SeatProposed, xp::CandidateRef) {
        let version = propose_with(vault, Some(self.wren), self.me, model, offer, kit);
        let made: xp::CandidateState = vault.done_by(Some(self.wren.key), pack_experiment_loop::verbs::FORK, &xp::ForkArgs { campaign: self.campaign, parent: self.seat.incumbent, change: Some(version.version.clone()) }, home());
        assert_eq!(made.candidate.hash, version.hash, "the candidate's hash is the hash of (person, model, kit)");
        (version, made.candidate)
    }

    /// The candidate measured, readied, served a sealed cohort of its own and confirmed by the Owner: its verdict.
    fn verdict_of(&self, vault: &mut Vault, model: &str, offer: &str, tag: &str) -> (SeatProposed, xp::Confirmed) {
        let (version, candidate) = self.fork(vault, model, offer);
        let held_out = cohort(vault, Some(self.wren), self.me, &self.seat.thing, xp::CasePurpose::HeldOut, tag, 2);
        let _: xp::Measured = vault.owner(pack_experiment_loop::verbs::MEASURE, &xp::ScoreArgs { candidate, cohort: self.development }, home());
        let _: xp::CandidateState = vault.owner(pack_experiment_loop::verbs::READY, &candidate, home());
        let serving = xp::ScoreArgs { candidate, cohort: held_out };
        let _: xp::Exposed = vault.owner(pack_experiment_loop::verbs::EXPOSE, &serving, home());
        (version, vault.owner(pack_experiment_loop::verbs::CONFIRM, &serving, home()))
    }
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

    // A version and a probe an agent put with Memory's own verb, past the pack's: no candidate, and no case of a run.
    let agent = vault.let_in_agent("Bramble", Some(home()));
    vault.give(Holder::person(agent.person), None, &[core_pack_api::decls::grant::powers::READ, core_gate::core_body::part_a::memory::PUT_RECORD], Reach::Vault);
    let version = super::forged(&mut vault, agent, bed.me, kinds::SEAT_VERSION, "stand-in/forged@9", &[("offer", "offer-b".into()), ("role", "chat".into())]);
    let fork = xp::ForkArgs { campaign: bed.campaign, parent: bed.seat.incumbent, change: Some(version) };
    assert_eq!(refused(vault.owner_answer(pack_experiment_loop::verbs::FORK, &fork, home())).word, words::NO_SUCH_SEAT_VERSION);
    let lines = core_pack_api::base::hex::encode(&framed(&vec![MUST], home()).args);
    let source = super::forged(&mut vault, agent, bed.me, kinds::PROBE, "forged?", &[("must", lines.clone()), ("must_not", lines)]);
    let cases = vec![xp::CaseDraft { source, family: Id::of(TEST, &[b"forged"]), label: None }];
    let cut: xp::CohortState = vault.owner(pack_experiment_loop::verbs::CASES_AUTHOR, &xp::AuthorArgs { thing: bed.seat.thing.clone(), purpose: xp::CasePurpose::Development, cases }, home());
    let run = vault.owner_answer(pack_experiment_loop::verbs::MEASURE, &xp::ScoreArgs { candidate, cohort: cut.cohort }, home());
    assert_eq!(refused(run).word, words::PROBE_NOT_ASKED);
}
