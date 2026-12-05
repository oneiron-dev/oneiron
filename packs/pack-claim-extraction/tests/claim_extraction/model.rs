//! The reading by a model, against the landed pack `model-routing` and a stand-in provider behind its port
//! `model.slot` (its shapes copied from that pack's own test filler, `packs/pack-model-routing/tests/model_routing/
//! fillers.rs`). The catalogue is put by the Owner through the serving pack's verbs. The provider keeps one row for
//! each request it is handed, so a door counts what left.

use super::gate::home;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::checkin::classes::REVERSIBLE_WORK;
use core_pack_api::rows::memory::{RecordId, record_key};
use core_pack_api::rows::scope::Moment;
use core_pack_api::rows::store::{Batch, Draft, KindDecl, RowKey, Shape, View};
use core_pack_api::{ActContext, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl, HookOutcome, HookPoint, Pin, Undo, VerbDecl, Version};
use pack_claim_extraction::forms::{CandidatesAsked, CandidatesFound, MadeFrom, SourceAt, Speaker, Subject};
use pack_claim_extraction::{declaration, verbs};
use pack_model_routing::forms::names as form;
use pack_model_routing::forms::{CacheWindows, CallKind, Finish, Locality, Model, ModelHere, Offer, PaidBy, Part, Prices, Provider, RowsChanged, Season, SlotAnswer, SlotDescribed, Terminal};
use pack_model_routing::port;
use proofs_test_client::forms::{PutArgs, PutOutput};
use proofs_host::{Build, Vault};
use std::collections::BTreeMap;

const PROVIDER: &str = "extractor";
const MODEL_ID: &str = "family/extractor";
const WORDS: &str = "Ingrid moved the heron survey to Tuesday because the marsh flooded.";
/// The provider's reply: one person declared from the source, one candidate quoting it twice (two places of its
/// words), and one that also cites a source the call never showed.
const REPLY: &str = r#"{"candidates":[{"subject":"new:P1","predicate":"moved","value":"the heron survey","confidence":0.7,"evidence_refs":[{"source":"S1","quote":"Ingrid moved the heron survey"},{"source":"S1","quote":"the marsh flooded"}],"prospective_queries":["who moved the heron survey"]},{"subject":"new:P1","predicate":"saw","value":"the marsh","confidence":0.5,"evidence_refs":[{"source":"S1","quote":"the marsh flooded"},{"source":"S9","quote":"the marsh"}]}],"persons":[{"id":"new:P1","name":"Ingrid","evidence_turn_refs":["S1"]}]}"#;

pub struct Extractor(Declaration);

/// One row for each request the provider was handed.
const CALLS: Name = Name::new("extractor.calls");

fn provider() -> (Declaration, Extractor) {
    let mut d = Declaration::new(Name::new(PROVIDER), Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    d.kinds = vec![KindDecl::new(CALLS, CALLS, Shape::Table)];
    d.effects = vec![EffectDecl { name: Name::new("extractor.request_rows"), guarded: false }];
    let mut serve = VerbDecl::write(Name::new("extractor.serve"), form::SLOT_REQUEST, form::SLOT_ANSWER, REVERSIBLE_WORK, Undo::Unstated, &[Name::new("extractor.request_rows")]).filling(port::SLOT, port::SERVE);
    serve.answer_not_kept = true;
    d.verbs = vec![VerbDecl::read(Name::new("extractor.describe"), form::NOTHING, form::SLOT_DESCRIBED).filling(port::SLOT, port::DESCRIBE), serve];
    d.ports_filled = vec![port::SLOT];
    d.grant_asked.powers = [Name::new("extractor.describe"), Name::new("extractor.serve")].into_iter().collect();
    (d.clone(), Extractor(d))
}

impl CompiledBody for Extractor {
    fn pin(&self) -> Pin {
        self.0.pin()
    }

    fn call(&self, name: &Name, cx: &ActContext, _view: &dyn View, _input: &[u8], _core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        if name.as_str() == "extractor.describe" {
            let output = postcard::to_allocvec(&SlotDescribed { models: vec![ModelHere { model: "extractor-model".into(), ready: true, kinds: vec![CallKind::Generate] }], serve_keeps_no_answer: true });
            return Ok(Answer { output: output.expect("plain data"), ..Answer::default() });
        }
        let output = postcard::to_allocvec(&SlotAnswer::Served { parts: vec![Part::Text { text: REPLY.into(), signature: None }], terminal: Terminal { finish: Finish::Stop, usage: None, model_answered: None, partial: None } });
        // The request handed: counted by its act, its words kept nowhere.
        let batch = Batch::new().put(Draft::of(RowKey::new(CALLS, cx.act.to_stored().to_vec()), CALLS, cx.place, &cx.at.0));
        Ok(Answer { output: output.expect("plain data"), batch, ..Answer::default() })
    }

    fn hook(&self, _: &Name, _: &ActContext, _: &dyn View, _: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

fn put<T: serde::Serialize>(vault: &mut Vault, verb: Name, row: &T) {
    let changed: RowsChanged = vault.owner(verb, row, home());
    assert_eq!(changed, RowsChanged { put: 1, removed: 0 });
}

fn vault() -> Vault {
    vault_paid(PaidBy::Free)
}

fn vault_paid(paid: PaidBy) -> Vault {
    let (filler, filler_body) = provider();
    let notes = proofs_test_client::declaration();
    let build = Build::default()
        .with_pack(notes.clone(), proofs_test_client::body())
        .with_pack(pack_model_routing::declaration(), pack_model_routing::body())
        .with_pack(filler.clone(), filler_body)
        .with_pack(declaration(), pack_claim_extraction::body());
    let mut vault = Vault::open(build);
    for d in [notes, pack_model_routing::declaration(), filler, declaration()] {
        vault.install(&d);
    }
    let provider = Provider { name: PROVIDER.into(), filler: Name::new(PROVIDER), locality: Locality::ThirdParty, host: Some("extractor.example.com".into()), base_path: "/v1".into(), login: None, codecs: BTreeMap::from([(CallKind::Generate, "openai.chat".to_string())]), requests_a_minute: 0, cache: CacheWindows::default(), prepaid: false, sends_output_cap: false, max_output_tokens: 0 };
    let model = Model { id: MODEL_ID.into(), kinds: vec![CallKind::Generate], takes_images: false, takes_audio: false, context_tokens: 100_000, max_output_tokens: 1_000, prices: Prices::default(), descriptions: ["an extractor".to_string(), String::new(), String::new(), String::new()], scores: Vec::new(), retires_at: None, abilities: Vec::new() };
    let offer = Offer { name: "offer-extractor".into(), model: MODEL_ID.into(), provider: PROVIDER.into(), wire_model: "extractor-model".into(), kinds: vec![CallKind::Generate], paid };
    put(&mut vault, pack_model_routing::verbs::PROVIDER_PUT, &provider);
    put(&mut vault, pack_model_routing::verbs::MODEL_PUT, &model);
    put(&mut vault, pack_model_routing::verbs::OFFER_PUT, &offer);
    // The purpose `extraction` is bound to the role of its own name by default.
    put(&mut vault, pack_model_routing::verbs::SEASON_PUT, &Season { name: "latest".into(), roles: BTreeMap::from([("extraction".to_string(), vec!["offer-extractor".to_string()])]), replaced: None });
    // The serving pack's report of this machine's fillers (that the provider keeps no answer), by its own verb.
    let _: RowsChanged = vault.owner(Name::new("model.here.report"), &(), home());
    vault
}

/// The requests the provider was handed so far.
fn requests(vault: &mut Vault) -> usize {
    let n = vault.stored_rows().into_iter().filter(|(key, _)| key.table == CALLS).count();
    vault.reopen();
    n
}

/// A note of the Owner's own words at the public level, put by the core's `memory.put_record`, at its version.
fn public_note(vault: &mut Vault, text: &str) -> SourceAt {
    use core_gate::core_body::part_a::memory::{PUT_RECORD, PutRecordInput};
    let args = PutRecordInput { kind: Name::new("notes.note"), text: text.into(), fields: Default::default(), source: core_pack_api::rows::memory::Source::UserStated, level: core_pack_api::rows::scope::level::PUBLIC, written_from: vec![], origin: format!("extract-test-public-{}", text.len()).into_bytes() };
    let frame = core_pack_api::ActInput { place: Some(home()), args: postcard::to_allocvec(&args).expect("plain"), ..core_pack_api::ActInput::default() };
    let key: RowKey = proofs_host::decode(&proofs_host::done(vault.owner_frame(PUT_RECORD, frame, home()), &PUT_RECORD).0);
    let version = vault.stored_rows().into_iter().find(|(k, _)| k == &key).map(|(_, row)| row.version()).expect("the note");
    vault.reopen();
    SourceAt { key, version }
}

/// A reading by a model of a row with no saved tags: under the Owner's row "reversible work never asks" (the
/// default asking policy holds the nested call, and a call that does not wait is need G41). Group D of the second
/// mend, the send that is allowed: a public note's words go to the model ONCE, though the call names it twice (group
/// C: one serving attempt per key and version), and the provider was handed one request.
#[test]
fn a_row_with_no_saved_tags_is_read_by_a_model_whose_quotes_and_people_are_bound_by_code() {
    let mut vault = vault();
    vault.never_ask_for_reversible_work();
    let source = public_note(&mut vault, WORDS);
    assert_eq!(requests(&mut vault), 0);
    let found: CandidatesFound = vault.owner(verbs::CANDIDATES, &CandidatesAsked { sources: vec![source.clone(), source.clone()] }, home());
    assert_eq!(requests(&mut vault), 1, "one request for the source named twice");
    let [one] = found.candidates.as_slice() else { panic!("one candidate: {found:?}") };
    assert_eq!(one.subject, Subject::Named { kind: "person".into(), name: "Ingrid".into() });
    assert_eq!((one.predicate.as_str(), one.value.as_str(), one.confidence, one.made_from), ("moved", "the heron survey", 700, MadeFrom::Model));
    assert_eq!(&WORDS[one.quote.start as usize..one.quote.end as usize], "Ingrid moved the heron survey", "the quote's offsets are bound by code");
    assert_eq!((one.speaker, one.hints.clone()), (Speaker::Person, vec!["who moved the heron survey".to_string()]));
    // Group E of the second mend: EVERY quote it cites, and the row that witnesses its person, with the version read.
    let quoted: Vec<(&str, SourceAt)> = one.evidence.iter().map(|c| (&WORDS[c.quote.start as usize..c.quote.end as usize], c.text.clone())).collect();
    assert_eq!(quoted, vec![("Ingrid moved the heron survey", source.clone()), ("the marsh flooded", source.clone())]);
    assert_eq!(one.witnesses, vec![source.clone()], "the person's witness row, at its version");
    assert_eq!(found.left_out.iter().map(|l| l.why).collect::<Vec<_>>(), vec![pack_claim_extraction::forms::LeftOutWhy::QuoteNotFound], "a citation of a source never shown leaves its candidate out");
    assert!(!vault.tables_holding(b"heron survey").iter().any(|t| t.starts_with("gate.") || t.starts_with("extract.")), "no kept answer and no row of the pack holds the words");
}

/// Group D of the second mend, FAIL CLOSED: while no route is proved allowed for a row's words (G109), a private
/// note is not handed to the third party the purpose binds: answered `RouteNotProved`, and the provider was handed
/// ZERO requests.
#[test]
fn a_private_row_is_not_handed_to_a_model_while_no_route_is_proved_and_no_request_leaves() {
    let mut vault = vault();
    vault.never_ask_for_reversible_work();
    let put: PutOutput = vault.owner(proofs_test_client::verbs::PUT, &PutArgs { text: WORDS.into() }, home());
    let key = record_key(RecordId(put.note));
    let version = vault.stored_rows().into_iter().find(|(k, _)| k == &key).map(|(_, row)| row.version()).expect("the note");
    vault.reopen();
    let found: CandidatesFound = vault.owner(verbs::CANDIDATES, &CandidatesAsked { sources: vec![SourceAt { key, version }] }, home());
    assert!(found.candidates.is_empty(), "{found:?}");
    assert_eq!(found.unread.iter().map(|u| u.why).collect::<Vec<_>>(), vec![pack_claim_extraction::forms::UnreadWhy::RouteNotProved]);
    assert_eq!(requests(&mut vault), 0, "nothing left the vault");
}

/// The guide's mistake 15: the call's forms are byte for byte the landed pack's.
#[test]
fn the_forms_of_model_generate_are_byte_for_byte_the_landed_model_routing_packs() {
    use pack_claim_extraction::model_forms as mine;
    use pack_model_routing::forms as theirs;
    let asked = theirs::CallAsked { bind: theirs::Bind::Purpose("extraction".into()), messages: vec![theirs::Message { role: theirs::Role::System, parts: vec![theirs::Part::Text { text: "t".into(), signature: Some("s".into()) }] }], tools: vec![theirs::ToolSpec { name: "n".into(), description: "d".into(), input_schema: "{}".into() }], params: BTreeMap::from([("a".to_string(), "b".to_string())]), schema: Some("{}".into()), deadline: Some(Moment(9)), nobody_waits: true, voice: Some("v".into()) };
    let bytes = postcard::to_allocvec(&asked).unwrap();
    let read: mine::CallAsked = postcard::from_bytes(&bytes).expect("reads as this pack's form");
    assert_eq!(postcard::to_allocvec(&read).unwrap(), bytes);
    let answered = theirs::CallAnswered {
        parts: vec![theirs::Part::ImageMask { media_type: "m".into(), image: theirs::ImageContent::Url { url: "u".into() } }, theirs::Part::Text { text: "x".into(), signature: None }],
        finish: theirs::Finish::Other { name: "o".into() },
        usage: Some(theirs::Usage { input: theirs::InputUsage { total: 1, cache_read: 2, cache_write: 3 }, output: theirs::OutputUsage { total: 4, text: 5, reasoning: 6 } }),
        served: theirs::ServedBy { offer: "o".into(), model: "m".into(), locality: theirs::Locality::OwnServer, passed_over: vec![theirs::PassedOver { offer: "p".into(), why: theirs::Unable::AnswerKept }], cost: Some(7), attempt: Id::of(Purpose::new("extract.test"), &[b"a"]), model_answered: Some("ma".into()) },
        partial: Some(theirs::Failure { resets_at: vec![8], ..theirs::Failure::of(theirs::FailureClass::CutAfterSend) }),
    };
    let bytes = postcard::to_allocvec(&answered).unwrap();
    let read: mine::CallAnswered = postcard::from_bytes(&bytes).expect("reads as this pack's form");
    assert_eq!(postcard::to_allocvec(&read).unwrap(), bytes);
}

/// Sentence 8, the half that can be shown (NOT PASSED: MW-1 and G41). With the role bound to an offer paid by use
/// alone, the reading is not started: the serving pack passes the offer over (a paid request is not carried inside
/// an act yet), no ask stands, and the row answers `NotRead`. Not shown: a call that would ASK being refused instead
/// of held (G41); under the default policy the Owner's reading at a free offer goes with no ask (the test above).
#[test]
fn money_leaving_a_reading_by_a_model_whose_call_would_be_paid_is_not_started_and_no_ask_stands() {
    let mut vault = vault_paid(PaidBy::Use);
    let source = public_note(&mut vault, WORDS);
    let found: CandidatesFound = vault.owner(verbs::CANDIDATES, &CandidatesAsked { sources: vec![source] }, home());
    assert!(found.candidates.is_empty());
    assert_eq!(found.unread.iter().map(|u| u.why).collect::<Vec<_>>(), vec![pack_claim_extraction::forms::UnreadWhy::NotRead]);
    assert!(vault.open_asks().is_empty(), "no ask stands");
    assert_eq!(requests(&mut vault), 0, "no request left");
}
