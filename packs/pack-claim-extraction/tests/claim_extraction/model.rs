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
use pack_claim_extraction::forms::{CandidatesAsked, CandidatesFound, SourceAt};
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
    vault_serving(paid, &[(PROVIDER, Some("extractor.example.com"))])
}

/// A vault whose purpose `extraction` is bound to one offer of each `(provider, host)`, in that order: a provider with
/// no host runs its model on this machine (`Locality::OnDevice`), one with a host is a third party's. Every provider is
/// filled by the stand-in.
fn vault_serving(paid: PaidBy, providers: &[(&str, Option<&str>)]) -> Vault {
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
    let model = Model { id: MODEL_ID.into(), kinds: vec![CallKind::Generate], takes_images: false, takes_audio: false, context_tokens: 100_000, max_output_tokens: 1_000, prices: Prices::default(), descriptions: ["an extractor".to_string(), String::new(), String::new(), String::new()], scores: Vec::new(), retires_at: None, abilities: Vec::new() };
    put(&mut vault, pack_model_routing::verbs::MODEL_PUT, &model);
    let mut bound = Vec::new();
    for (name, host) in providers {
        let locality = if host.is_some() { Locality::ThirdParty } else { Locality::OnDevice };
        let provider = Provider { name: (*name).into(), filler: Name::new(PROVIDER), locality, host: host.map(str::to_owned), base_path: "/v1".into(), login: None, codecs: BTreeMap::from([(CallKind::Generate, "openai.chat".to_string())]), requests_a_minute: 0, cache: CacheWindows::default(), prepaid: false, sends_output_cap: false, max_output_tokens: 0 };
        let offer_name = if *name == PROVIDER { "offer-extractor".to_string() } else { format!("offer-{name}") };
        let offer = Offer { name: offer_name.clone(), model: MODEL_ID.into(), provider: (*name).into(), wire_model: "extractor-model".into(), kinds: vec![CallKind::Generate], paid };
        put(&mut vault, pack_model_routing::verbs::PROVIDER_PUT, &provider);
        put(&mut vault, pack_model_routing::verbs::OFFER_PUT, &offer);
        bound.push(offer_name);
    }
    // The purpose `extraction` is bound to the role of its own name by default.
    put(&mut vault, pack_model_routing::verbs::SEASON_PUT, &Season { name: "latest".into(), roles: BTreeMap::from([("extraction".to_string(), bound)]), replaced: None });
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
    note_at(vault, text, core_pack_api::rows::scope::level::PUBLIC)
}

/// A note of the Owner's own words at `band`, put by the core's `memory.put_record`, at its version.
fn note_at(vault: &mut Vault, text: &str, band: u8) -> SourceAt {
    use core_gate::core_body::part_a::memory::{PUT_RECORD, PutRecordInput};
    let args = PutRecordInput {
        kind: Name::new("notes.note"),
        text: text.into(),
        fields: Default::default(),
        source: core_pack_api::rows::memory::Source::UserStated,
        level: band,
        written_from: vec![],
        origin: format!("extract-test-{band}-{}", text.len()).into_bytes(),
        occurred: None,
    };
    let frame = core_pack_api::ActInput { place: Some(home()), args: postcard::to_allocvec(&args).expect("plain"), ..core_pack_api::ActInput::default() };
    let key: RowKey = proofs_host::decode(&proofs_host::done(vault.owner_frame(PUT_RECORD, frame, home()), &PUT_RECORD).0);
    let version = vault.stored_rows().into_iter().find(|(k, _)| k == &key).map(|(_, row)| row.version()).expect("the note");
    vault.reopen();
    SourceAt { key, version }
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

/// G109 opened at home (good defaults B11, 28 Dec 2026): with the purpose `extraction` served on this machine only (its
/// one offer's provider names no host), a private note and an unstamped one are read by the model, one request each.
#[test]
fn a_private_or_unstamped_row_is_read_by_a_model_on_this_machine() {
    use core_pack_api::rows::scope::level;
    let mut vault = vault_serving(PaidBy::Free, &[(PROVIDER, None)]);
    vault.never_ask_for_reversible_work();
    for (n, band) in [level::PRIVATE, level::UNSTAMPED].into_iter().enumerate() {
        let source = note_at(&mut vault, WORDS, band);
        let found: CandidatesFound = vault.owner(verbs::CANDIDATES, &CandidatesAsked { sources: vec![source] }, home());
        assert!(found.unread.iter().all(|u| u.why != pack_claim_extraction::forms::UnreadWhy::RouteNotProved), "band {band}: {found:?}");
        assert!(!found.candidates.is_empty(), "band {band} is read at home: {found:?}");
        assert_eq!(requests(&mut vault), n + 1, "one request to the model on this machine");
    }
}

/// B11, the strict negative: a cloud offer (its provider names a host) is handed no private and no unstamped words.
/// Each row answers `RouteNotProved`, and the provider is handed ZERO requests.
#[test]
fn a_private_or_unstamped_row_is_never_handed_to_a_cloud_model() {
    use core_pack_api::rows::scope::level;
    let mut vault = vault_serving(PaidBy::Free, &[(PROVIDER, Some("extractor.example.com"))]);
    vault.never_ask_for_reversible_work();
    for band in [level::PRIVATE, level::UNSTAMPED, level::RESTRICTED] {
        let source = note_at(&mut vault, WORDS, band);
        let found: CandidatesFound = vault.owner(verbs::CANDIDATES, &CandidatesAsked { sources: vec![source] }, home());
        assert!(found.candidates.is_empty(), "band {band}: {found:?}");
        assert_eq!(found.unread.iter().map(|u| u.why).collect::<Vec<_>>(), vec![pack_claim_extraction::forms::UnreadWhy::RouteNotProved], "band {band}");
    }
    assert_eq!(requests(&mut vault), 0, "nothing left the vault");
}

/// B11, the negative beside a home offer: one cloud offer the walk could fall to proves the binding is not served on
/// this machine, so a private note is still refused; and restricted words stay home even when every offer runs here.
#[test]
fn one_cloud_offer_beside_a_home_one_keeps_private_words_and_restricted_words_stay_with_no_model() {
    use core_pack_api::rows::scope::level;
    let mut mixed = vault_serving(PaidBy::Free, &[(PROVIDER, None), ("extractor-cloud", Some("cloud.example.com"))]);
    mixed.never_ask_for_reversible_work();
    let source = note_at(&mut mixed, WORDS, level::PRIVATE);
    let found: CandidatesFound = mixed.owner(verbs::CANDIDATES, &CandidatesAsked { sources: vec![source] }, home());
    assert!(found.candidates.is_empty(), "{found:?}");
    assert_eq!(found.unread.iter().map(|u| u.why).collect::<Vec<_>>(), vec![pack_claim_extraction::forms::UnreadWhy::RouteNotProved]);
    assert_eq!(requests(&mut mixed), 0, "nothing left the vault");

    let mut home_only = vault_serving(PaidBy::Free, &[(PROVIDER, None)]);
    home_only.never_ask_for_reversible_work();
    let source = note_at(&mut home_only, WORDS, level::RESTRICTED);
    let found: CandidatesFound = home_only.owner(verbs::CANDIDATES, &CandidatesAsked { sources: vec![source] }, home());
    assert_eq!(found.unread.iter().map(|u| u.why).collect::<Vec<_>>(), vec![pack_claim_extraction::forms::UnreadWhy::RouteNotProved]);
    assert_eq!(requests(&mut home_only), 0, "restricted words go to no model");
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

const CLOUD_PROVIDER: &str = "extractor-cloud";
const CLOUD_CALLS: Name = Name::new("extractor-cloud.calls");

struct CloudExtractor {
    declaration: Declaration,
    rate_limit: bool,
}

fn cloud_provider(rate_limit: bool) -> (Declaration, CloudExtractor) {
    let mut d = Declaration::new(Name::new(CLOUD_PROVIDER), Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    d.kinds = vec![KindDecl::new(CLOUD_CALLS, CLOUD_CALLS, Shape::Table)];
    d.effects = vec![EffectDecl {
        name: Name::new("extractor-cloud.request_rows"),
        guarded: false,
    }];
    let mut serve = VerbDecl::write(
        Name::new("extractor-cloud.serve"),
        form::SLOT_REQUEST,
        form::SLOT_ANSWER,
        REVERSIBLE_WORK,
        Undo::Unstated,
        &[Name::new("extractor-cloud.request_rows")],
    )
    .filling(port::SLOT, port::SERVE);
    serve.answer_not_kept = true;
    d.verbs = vec![
        VerbDecl::read(
            Name::new("extractor-cloud.describe"),
            form::NOTHING,
            form::SLOT_DESCRIBED,
        )
        .filling(port::SLOT, port::DESCRIBE),
        serve,
    ];
    d.ports_filled = vec![port::SLOT];
    d.grant_asked.powers = [
        Name::new("extractor-cloud.describe"),
        Name::new("extractor-cloud.serve"),
    ]
    .into_iter()
    .collect();
    (
        d.clone(),
        CloudExtractor {
            declaration: d,
            rate_limit,
        },
    )
}

impl CompiledBody for CloudExtractor {
    fn pin(&self) -> Pin {
        self.declaration.pin()
    }

    fn call(
        &self,
        name: &Name,
        cx: &ActContext,
        _view: &dyn View,
        _input: &[u8],
        _core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        if name.as_str() == "extractor-cloud.describe" {
            let output = postcard::to_allocvec(&SlotDescribed {
                models: vec![ModelHere {
                    model: "extractor-model".into(),
                    ready: true,
                    kinds: vec![CallKind::Generate],
                }],
                serve_keeps_no_answer: true,
            });
            return Ok(Answer {
                output: output.expect("plain data"),
                ..Answer::default()
            });
        }
        let answer = if self.rate_limit {
            SlotAnswer::Failed(pack_model_routing::forms::Failure {
                resets_at: vec![cx.at.0 / 1000 + 3600],
                ..pack_model_routing::forms::Failure::of(
                    pack_model_routing::forms::FailureClass::RateLimited,
                )
            })
        } else {
            SlotAnswer::Served {
                parts: vec![Part::Text {
                    text: REPLY.into(),
                    signature: None,
                }],
                terminal: Terminal {
                    finish: Finish::Stop,
                    usage: None,
                    model_answered: None,
                    partial: None,
                },
            }
        };
        let output = postcard::to_allocvec(&answer).expect("plain data");
        let batch = Batch::new().put(Draft::of(
            RowKey::new(CLOUD_CALLS, cx.act.to_stored().to_vec()),
            CLOUD_CALLS,
            cx.place,
            &cx.at.0,
        ));
        Ok(Answer {
            output,
            batch,
            ..Answer::default()
        })
    }

    fn hook(
        &self,
        _: &Name,
        _: &ActContext,
        _: &dyn View,
        _: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

fn cloud_requests(vault: &mut Vault) -> usize {
    let n = vault
        .stored_rows()
        .into_iter()
        .filter(|(key, _)| key.table == CLOUD_CALLS)
        .count();
    vault.reopen();
    n
}

fn vault_home_and_cloud(cloud_rate_limits: bool, initial_bound: &[&str]) -> Vault {
    let (home_decl, home_body) = provider();
    let (cloud_decl, cloud_body) = cloud_provider(cloud_rate_limits);
    let notes = proofs_test_client::declaration();
    let build = Build::default()
        .with_pack(notes.clone(), proofs_test_client::body())
        .with_pack(pack_model_routing::declaration(), pack_model_routing::body())
        .with_pack(home_decl.clone(), home_body)
        .with_pack(cloud_decl.clone(), cloud_body)
        .with_pack(declaration(), pack_claim_extraction::body());
    let mut vault = Vault::open(build);
    for d in [
        notes,
        pack_model_routing::declaration(),
        home_decl,
        cloud_decl,
        declaration(),
    ] {
        vault.install(&d);
    }
    let model = Model {
        id: MODEL_ID.into(),
        kinds: vec![CallKind::Generate],
        takes_images: false,
        takes_audio: false,
        context_tokens: 100_000,
        max_output_tokens: 1_000,
        prices: Prices::default(),
        descriptions: [
            "an extractor".to_string(),
            String::new(),
            String::new(),
            String::new(),
        ],
        scores: Vec::new(),
        retires_at: None,
        abilities: Vec::new(),
    };
    put(&mut vault, pack_model_routing::verbs::MODEL_PUT, &model);
    let home_provider = Provider {
        name: PROVIDER.into(),
        filler: Name::new(PROVIDER),
        locality: Locality::OnDevice,
        host: None,
        base_path: "/v1".into(),
        login: None,
        codecs: BTreeMap::from([(CallKind::Generate, "openai.chat".to_string())]),
        requests_a_minute: 0,
        cache: CacheWindows::default(),
        prepaid: false,
        sends_output_cap: false,
        max_output_tokens: 0,
    };
    let cloud_prov = Provider {
        name: CLOUD_PROVIDER.into(),
        filler: Name::new(CLOUD_PROVIDER),
        locality: Locality::ThirdParty,
        host: Some("cloud.example.com".into()),
        base_path: "/v1".into(),
        login: None,
        codecs: BTreeMap::from([(CallKind::Generate, "openai.chat".to_string())]),
        requests_a_minute: 0,
        cache: CacheWindows::default(),
        prepaid: false,
        sends_output_cap: false,
        max_output_tokens: 0,
    };
    let home_offer = Offer {
        name: "offer-extractor".into(),
        model: MODEL_ID.into(),
        provider: PROVIDER.into(),
        wire_model: "extractor-model".into(),
        kinds: vec![CallKind::Generate],
        paid: PaidBy::Free,
    };
    let cloud_offer = Offer {
        name: "offer-extractor-cloud".into(),
        model: MODEL_ID.into(),
        provider: CLOUD_PROVIDER.into(),
        wire_model: "extractor-model".into(),
        kinds: vec![CallKind::Generate],
        paid: PaidBy::Free,
    };
    put(
        &mut vault,
        pack_model_routing::verbs::PROVIDER_PUT,
        &home_provider,
    );
    put(
        &mut vault,
        pack_model_routing::verbs::PROVIDER_PUT,
        &cloud_prov,
    );
    put(&mut vault, pack_model_routing::verbs::OFFER_PUT, &home_offer);
    put(
        &mut vault,
        pack_model_routing::verbs::OFFER_PUT,
        &cloud_offer,
    );
    put(
        &mut vault,
        pack_model_routing::verbs::SEASON_PUT,
        &Season {
            name: "latest".into(),
            roles: BTreeMap::from([(
                "extraction".to_string(),
                initial_bound.iter().map(|s| (*s).to_string()).collect(),
            )]),
            replaced: None,
        },
    );
    let _: RowsChanged = vault.owner(Name::new("model.here.report"), &(), home());
    vault
}

/// G109 defense in depth: a resting (`Unable::Cooling`) cloud offer beside an able home offer must fail closed
/// (`RouteNotProved`) for private and unstamped extraction; locking the role with `model.roles.local_only` turns the
/// cloud offer into `RouteRefused` and lets private extraction run at home with zero cloud calls.
#[test]
fn a_resting_cloud_offer_beside_a_home_offer_refuses_private_extraction_fail_closed() {
    use core_pack_api::decls::setting::Value;
    use core_pack_api::rows::scope::level;
    use pack_model_routing::forms::{
        AttemptAnsweredWithHost, AttemptAsked, Bind, CallAsked, FailureClass, Message,
        OffersAsked, OffersShown, Role, Unable,
    };

    let mut vault = vault_home_and_cloud(true, &["offer-extractor-cloud", "offer-extractor"]);
    vault.never_ask_for_reversible_work();

    // Put the cloud offer into `Unable::Cooling` via a direct attempt on a public prompt.
    let probe = AttemptAsked {
        offer: "offer-extractor-cloud".into(),
        kind: CallKind::Generate,
        call: CallAsked {
            bind: Bind::Purpose("extraction".into()),
            messages: vec![Message {
                role: Role::User,
                parts: vec![Part::Text {
                    text: "public probe".into(),
                    signature: None,
                }],
            }],
            tools: Vec::new(),
            params: BTreeMap::new(),
            schema: None,
            deadline: None,
            nobody_waits: false,
            voice: None,
        },
        ends_when_held: false,
    };
    let probed: AttemptAnsweredWithHost =
        vault.owner(pack_model_routing::verbs::ATTEMPT_FREE, &probe, home());
    assert!(matches!(probed.answer, SlotAnswer::Failed(_)));
    assert_eq!(cloud_requests(&mut vault), 1, "cloud probe recorded");

    // Verify `model.offers` now shows the home offer able and the cloud offer cooling in `unable`.
    let shown: OffersShown = vault.owner(
        pack_model_routing::verbs::OFFERS,
        &OffersAsked {
            bind: Bind::Purpose("extraction".into()),
            kind: CallKind::Generate,
        },
        home(),
    );
    assert_eq!(shown.able.len(), 1, "{shown:?}");
    assert_eq!(shown.able[0].locality, Locality::OnDevice);
    assert!(
        shown.unable.iter().any(|p| {
            p.offer == "offer-extractor-cloud" && matches!(p.why, Unable::Cooling { .. })
        }),
        "cloud offer must be cooling in shown.unable: {shown:?}"
    );

    // Private and unstamped sources must fail closed as `RouteNotProved`.
    let private_source = note_at(&mut vault, WORDS, level::PRIVATE);
    let unstamped_source = note_at(&mut vault, WORDS, level::UNSTAMPED);
    for (band, source) in [
        (level::PRIVATE, private_source.clone()),
        (level::UNSTAMPED, unstamped_source),
    ] {
        let found: CandidatesFound = vault.owner(
            verbs::CANDIDATES,
            &CandidatesAsked {
                sources: vec![source],
            },
            home(),
        );
        assert!(found.candidates.is_empty(), "band {band}: {found:?}");
        assert_eq!(
            found.unread.iter().map(|u| u.why).collect::<Vec<_>>(),
            vec![pack_claim_extraction::forms::UnreadWhy::RouteNotProved],
            "band {band}"
        );
    }
    assert_eq!(
        requests(&mut vault),
        0,
        "local offer not called while resting cloud stands"
    );
    assert_eq!(cloud_requests(&mut vault), 1, "no private words sent to cloud");

    // Locking `extraction` in `model.roles.local_only` moves the cloud offer to `RouteRefused`,
    // allowing local extraction of the same private source.
    vault.put_setting(
        pack_model_routing::keys::LOCAL_ONLY,
        Value::List(vec![Value::Text("extraction".into())]),
    );
    let locked_shown: OffersShown = vault.owner(
        pack_model_routing::verbs::OFFERS,
        &OffersAsked {
            bind: Bind::Purpose("extraction".into()),
            kind: CallKind::Generate,
        },
        home(),
    );
    assert!(
        locked_shown.unable.iter().all(|p| {
            matches!(p.why, Unable::Failed(FailureClass::RouteRefused))
        }),
        "local_only turns cloud into RouteRefused: {locked_shown:?}"
    );
    let found: CandidatesFound = vault.owner(
        verbs::CANDIDATES,
        &CandidatesAsked {
            sources: vec![private_source],
        },
        home(),
    );
    assert!(!found.candidates.is_empty(), "locked home extraction succeeds: {found:?}");
    assert_eq!(requests(&mut vault), 1, "served locally");
    assert_eq!(cloud_requests(&mut vault), 1, "still zero private calls to cloud");
}

/// G109 defense in depth: a private extraction call carries `Bind::OnDevice`, so even if it is held for Owner approval
/// and a cloud offer is bound to `extraction` before approval (without `model.roles.local_only`), zero private words
/// leave this machine.
#[test]
fn a_held_private_extraction_call_never_sends_to_a_cloud_offer_added_before_approval() {
    use core_gate::types::ReceiptEnd;
    use core_pack_api::rows::scope::level;
    use pack_model_routing::forms::FailureClass;

    let mut vault = vault_home_and_cloud(false, &["offer-extractor"]);
    vault.always_ask_for_effect(pack_model_routing::effects::WALK_BOUND);
    let member = vault.let_in("member-a", Some(home()));

    // Case 1: only the cloud offer stands when the held private extraction call is approved.
    let source1 = note_at(&mut vault, WORDS, level::PRIVATE);
    let ans = vault.call_as(
        &member.key,
        verbs::CANDIDATES,
        &CandidatesAsked {
            sources: vec![source1],
        },
        home(),
    );
    assert!(
        matches!(ans, core_gate::types::CallAnswer::Held { .. }),
        "extract.candidates must wait on held private model call: {ans:?}"
    );
    assert!(
        !vault.open_asks().is_empty(),
        "private model.generate.unkept call must be held for Owner approval"
    );
    assert_eq!(requests(&mut vault), 0);
    assert_eq!(cloud_requests(&mut vault), 0);

    // Replace the local offer with the cloud offer before approval (no `LOCAL_ONLY` setting).
    put(
        &mut vault,
        pack_model_routing::verbs::SEASON_PUT,
        &Season {
            name: "latest".into(),
            roles: BTreeMap::from([(
                "extraction".to_string(),
                vec!["offer-extractor-cloud".to_string()],
            )]),
            replaced: None,
        },
    );
    let mut receipts = Vec::new();
    while !vault.open_asks().is_empty() {
        let (r, _) = vault.confirm_every_open_ask();
        receipts.extend(r);
    }
    let route_refused = receipts.iter().any(|receipt| {
        receipt.verb == pack_model_routing::verbs::GENERATE_UNKEPT
            && receipt.end == ReceiptEnd::Refused
            && receipt.word == Some(FailureClass::RouteRefused.word())
    });
    assert!(
        route_refused,
        "approved held private call must end RouteRefused when only cloud stands: {receipts:?}"
    );
    assert_eq!(cloud_requests(&mut vault), 0, "zero private words sent to cloud");
    assert_eq!(requests(&mut vault), 0);

    // Case 2: cloud offer is added FIRST ahead of the local offer before approval.
    put(
        &mut vault,
        pack_model_routing::verbs::SEASON_PUT,
        &Season {
            name: "latest".into(),
            roles: BTreeMap::from([(
                "extraction".to_string(),
                vec!["offer-extractor".to_string()],
            )]),
            replaced: None,
        },
    );
    let source2 = note_at(
        &mut vault,
        "Ingrid moved the heron survey to Tuesday because the marsh flooded again.",
        level::PRIVATE,
    );
    let ans = vault.call_as(
        &member.key,
        verbs::CANDIDATES,
        &CandidatesAsked {
            sources: vec![source2],
        },
        home(),
    );
    assert!(
        matches!(ans, core_gate::types::CallAnswer::Held { .. }),
        "second extract.candidates call must wait on held private model call: {ans:?}"
    );
    assert!(!vault.open_asks().is_empty(), "second private call must be held");

    put(
        &mut vault,
        pack_model_routing::verbs::SEASON_PUT,
        &Season {
            name: "latest".into(),
            roles: BTreeMap::from([(
                "extraction".to_string(),
                vec![
                    "offer-extractor-cloud".to_string(),
                    "offer-extractor".to_string(),
                ],
            )]),
            replaced: None,
        },
    );
    let mut receipts = Vec::new();
    while !vault.open_asks().is_empty() {
        let (r, _) = vault.confirm_every_open_ask();
        receipts.extend(r);
    }
    let applied = receipts.iter().any(|receipt| {
        receipt.verb == pack_model_routing::verbs::GENERATE_UNKEPT
            && receipt.end == ReceiptEnd::Applied
    });
    assert!(
        applied,
        "approved held private call should skip cloud and run locally: {receipts:?}"
    );
    assert_eq!(cloud_requests(&mut vault), 0, "still zero private words sent to cloud");
    assert_eq!(requests(&mut vault), 1, "served locally only");
}

#[test]
fn sweep_and_candidates_classify_human_turn_as_person_under_agent_or_background_act() {
    use core_grant::{Holder, Reach};
    use core_pack_api::decls::setting::Value;
    use core_pack_api::rows::conversation::*;
    use core_pack_api::rows::scope::level;
    use core_pack_api::rows::store::Expected;
    use pack_claim_extraction::forms::{OwedPage, OwedPageAsked, Speaker, UnreadWhy};
    use pack_claim_extraction::keys;
    use proofs_host::{Steered, Steps, calling_pack};

    let mut vault = vault();
    let (mut keeper, caller) = calling_pack::calling_any([]);
    keeper.ports_filled.push(PORT_CONVERSATION_KEEPER);
    let steps = Steps::default();
    let body = Steered::pinned(keeper.pin(), caller, steps.clone());
    vault.build = vault.build.clone().with_pack(keeper.clone(), body);
    vault.reopen();
    vault.install(&keeper);
    vault.never_ask_for_reversible_work();
    let agent = vault.let_in_agent("Reader", Some(home()));
    vault.name_agent(agent.person);
    let connector = vault.let_in("Connector", Some(home()));
    vault.give(
        Holder::person(connector.person),
        None,
        &[calling_pack::CALL],
        Reach::At(home()),
    );
    vault.put_setting(
        keys::SPEAKERS,
        Value::List(vec![Value::Text("person".into())]),
    );

    // The keeper lets a different writer repeat the same author field. Even a human
    // connector's own writer class is not proof of the named person's words.
    let conversation = ConversationId::of(&[b"survey"]);
    let session = SessionId::of(&[b"morning"]);
    let person = vault.owner_person().0;
    let own = TurnId::of(&[b"own"]);
    let forged = TurnId::of(&[b"forged"]);
    for (who, id) in [(None, own), (Some(connector.key), forged)] {
        steps.next(calling_pack::CALL, move |call| {
            let at = call.cx.at;
            let level = level::PUBLIC;
            let mut batch = Batch::new();
            if id == own {
                let thread = ConversationBody {
                    person,
                    at,
                    level,
                    within: None,
                    kept: vec![],
                };
                let opened = SessionBody {
                    conversation,
                    at,
                    anchor: None,
                    seated: None,
                    level,
                    kept: vec![],
                };
                let root = conversation_key(conversation);
                let start = session_key(conversation, session);
                batch = batch
                    .expect(root.clone(), Expected::Absent)
                    .put(Draft::in_form(root, TABLE_CONVERSATION, home(), &thread).unwrap())
                    .expect(start.clone(), Expected::Absent)
                    .put(Draft::in_form(start, TABLE_SESSION, home(), &opened).unwrap());
            }
            let turn = TurnBody {
                conversation,
                session,
                author: person,
                at,
                follows: None,
                thread: None,
                text: WORDS.into(),
                level,
                kept: vec![],
            };
            let key = turn_key(conversation, id);
            let row = Draft::in_form(key.clone(), TABLE_TURN, home(), &turn).unwrap();
            Ok(Answer {
                batch: batch.expect(key, Expected::Absent).put(row),
                ..Answer::default()
            })
        });
        let _: () = vault.done_by(who, calling_pack::CALL, &(), home());
    }
    let receipts = vault.ticks(4);
    assert!(receipts.iter().any(|r| r.verb == verbs::SWEEP));
    let page: OwedPage = vault.owner(
        verbs::OWED_PAGE,
        &OwedPageAsked {
            state: None,
            after: None,
            limit: 0,
        },
        home(),
    );
    let span = |id| {
        page.spans
            .iter()
            .find(|s| s.source.key == turn_key(conversation, id))
            .unwrap()
    };
    let (real, fake) = (span(own), span(forged));
    assert!(
        real.score > fake.score,
        "only the proved speaker scores as human: {page:?}"
    );
    let read = |vault: &mut Vault, sources| -> CandidatesFound {
        vault.done_by(
            Some(agent.key),
            verbs::CANDIDATES,
            &CandidatesAsked { sources },
            home(),
        )
    };
    let found = read(&mut vault, vec![real.source.clone(), fake.source.clone()]);
    assert_eq!(found.candidates.len(), 1, "{found:?}");
    assert_eq!(found.candidates[0].source, real.source);
    assert_eq!(found.candidates[0].speaker, Speaker::Person);
    assert_eq!(found.unread[0].source, fake.source);
    assert_eq!(found.unread[0].why, UnreadWhy::SpeakerNotAdmitted);
    vault.clear_setting(keys::SPEAKERS);
    let unknown = read(&mut vault, vec![fake.source.clone()]);
    assert_eq!(unknown.candidates[0].speaker, Speaker::Unknown);
}

#[test]
fn candidates_reads_non_note_entity_document_text() {
    use core_gate::core_body::part_a::memory::{
        EDIT_DOCUMENT, EditDocumentInput, PUT_ENTITY, PutEntityInput,
    };
    use core_pack_api::rows::memory::{
        EntityId, KIND_ARCHIVE_MARK, KIND_LINEAGE, Source, TABLE_ENTITY,
    };
    use core_pack_api::rows::scope::level;
    use core_pack_api::rows::store::DocumentForm;
    use pack_claim_extraction::forms::Speaker;

    let mut vault = vault();
    let mut import = Declaration::new(Name::new("import"), Version::new(0, 1, 0));
    let kind = Name::new("import.document");
    let shape = Shape::Entity {
        document: Some(DocumentForm::Text),
    };
    let mut document = KindDecl::new(kind.clone(), TABLE_ENTITY, shape);
    document.erased_with = vec![KIND_LINEAGE, KIND_ARCHIVE_MARK];
    import.kinds.push(document);
    vault.build = vault.build.clone().with_declaration(import.clone());
    vault.reopen();
    vault.install(&import);
    vault.never_ask_for_reversible_work();
    let entity = PutEntityInput {
        kind,
        origin: vec![],
        label: "Survey".into(),
        fields: BTreeMap::new(),
        level: level::PUBLIC,
        written_from: vec![],
    };
    let key: RowKey = vault.owner_at(PUT_ENTITY, &entity, home());
    let edit = EditDocumentInput {
        entity: EntityId(Id::from_stored(&key.key).unwrap()),
        offset: 0,
        remove: 0,
        insert: WORDS.into(),
        source: Source::Imported,
        written_from: vec![],
    };
    let _: RowKey = vault.owner_at(EDIT_DOCUMENT, &edit, home());
    let (_, row) = vault
        .rows_and_reopen()
        .into_iter()
        .find(|(k, _)| k == &key)
        .unwrap();
    let source = SourceAt {
        key,
        version: row.version(),
    };
    let asked = CandidatesAsked {
        sources: vec![source.clone()],
    };
    let found: CandidatesFound = vault.owner(verbs::CANDIDATES, &asked, home());
    let [candidate] = found.candidates.as_slice() else {
        panic!("{found:?}")
    };
    assert_eq!(candidate.speaker, Speaker::Unknown);
    assert_eq!(candidate.evidence[0].text, source);
    let quote = candidate.quote;
    assert_eq!(
        &WORDS[quote.start as usize..quote.end as usize],
        "Ingrid moved the heron survey"
    );
}

#[test]
fn model_reading_passes_known_entities_and_novelty_and_binds_listed_subject() {
    use core_gate::core_body::part_a::memory::{
        PUT_ENTITY, PutEntityInput, STATE_CLAIM, StateClaimInput,
    };
    use core_pack_api::rows::memory::{EntityId, Source, Stake, claim_of_key};
    use core_pack_api::rows::scope::{Axis, Place, Window, level};
    use forms_model_call::{CallAnswered, CallAsked, OfferAble, OffersShown, Role, ServedBy};
    use pack_claim_extraction::{forms::Subject, theirs};
    use proofs_host::{decode, models::encode, openings::overlaid};

    let mut vault = super::gate::vault();
    vault.never_ask_for_reversible_work();
    // Empty origins let Memory use the writing acts, independently of the display words.
    let mut state = |label: &str, value: &str, place| {
        let contact = PutEntityInput {
            kind: Name::new("memory.contact"), origin: vec![], label: label.into(),
            fields: BTreeMap::new(), level: level::PRIVATE, written_from: vec![],
        };
        let entity: RowKey = vault.owner_at(PUT_ENTITY, &contact, place);
        let belief = StateClaimInput {
            kind: Name::new("memory.claim"),
            subject: EntityId(Id::from_stored(&entity.key).unwrap()),
            predicate: Name::new("fact.says"), value: value.into(), holds: Window::ALWAYS,
            source: Source::UserStated, stake: Stake::Ordinary, level: level::PRIVATE,
            written_from: vec![], origin: vec![],
        };
        let claim: RowKey = vault.owner_at(STATE_CLAIM, &belief, place);
        (entity, claim)
    };
    let (entity, claim) = state("Ingrid", "counts herons", home());
    let desk = Place { facet: Axis::One(proofs_host::models::id("desk")), ..home() };
    state("Elsewhere", "desk only", desk);
    let (topic, fact) = claim_of_key(&claim).unwrap();
    let source = public_note(&mut vault, WORDS);
    let (_, row) = vault.rows_and_reopen().into_iter().find(|(k, _)| k == &entity).unwrap();
    let witness = SourceAt { key: entity.clone(), version: row.version() };
    let source_id = Id::from_stored(&source.key.key).unwrap();

    let listed = entity.clone();
    let routing = pack_model_routing::declaration();
    let model = overlaid(&routing, pack_model_routing::body(), move |_, verb, cx, _, input, _| {
        if verb == &theirs::MODEL_OFFERS {
            let local = OfferAble {
                offer: PROVIDER.into(), model: MODEL_ID.into(), provider: PROVIDER.into(),
                locality: Locality::OnDevice, paid: PaidBy::Free,
            };
            let shown = OffersShown {
                role: "extraction".into(), able: vec![local], unable: vec![],
            };
            return Some(Ok(Answer { output: encode(&shown), ..Answer::default() }));
        }
        if verb != &theirs::MODEL_GENERATE {
            return None;
        }
        let frame: core_pack_api::ActInput = decode(input);
        let call: CallAsked = decode(&frame.args);
        assert!(call.bind.is_on_device(), "private context restricts even a public note");
        let user = call.messages.iter().find(|m| m.role == Role::User).unwrap();
        let [Part::Text { text, .. }] = user.parts.as_slice() else { panic!("expected prompt") };
        let prompt: serde_json::Value = serde_json::from_str(text).unwrap();
        let known = prompt["known_entities"].as_array().unwrap();
        assert_eq!(known.len(), 1, "a narrower place isn't the call's place");
        assert_eq!(known[0], serde_json::json!({"ref": "P1", "label": "Ingrid"}));
        let prior = &prompt["novelty_window"][0];
        assert_eq!(prior["ref"], "C1");
        assert_eq!(prior["subject"], "P1");
        assert_eq!(prior["predicate"], "fact.says");
        assert_eq!(prior["value"], "counts herons");
        assert!(!text.contains("desk only"));
        for id in [topic.0, fact.0, source_id, home().world] {
            assert!(!text.contains(&id.to_hex()) && !text.contains(&id.short()));
        }
        assert!(frame.binds.contains(&listed));
        assert!(frame.binds.contains(&claim));
        let reply = serde_json::json!({"candidates": [{
            "subject": "P1", "predicate": "moved", "value": "the heron survey", "confidence": 0.7,
            "evidence_refs": [{"source": "S1", "quote": "Ingrid moved the heron survey"}]
        }]});
        let answer = CallAnswered {
            parts: vec![Part::Text { text: reply.to_string(), signature: None }],
            finish: Finish::Stop, usage: None, partial: None,
            served: ServedBy {
                offer: PROVIDER.into(), model: MODEL_ID.into(), locality: Locality::OnDevice,
                passed_over: vec![], cost: None, attempt: cx.act, model_answered: None,
            },
        };
        Some(Ok(Answer { output: encode(&answer), ..Answer::default() }))
    });
    vault.build = vault.build.clone().with_pack(routing.clone(), model);
    vault.reopen();
    vault.install(&routing);
    let asked = CandidatesAsked { sources: vec![source.clone()] };
    let found: CandidatesFound = vault.owner(verbs::CANDIDATES, &asked, home());
    assert!(found.left_out.is_empty(), "{found:?}");
    let [candidate] = found.candidates.as_slice() else { panic!("{found:?}") };
    assert_eq!(candidate.subject, Subject::Entity { entity });
    assert_eq!(candidate.witnesses, vec![witness]);
    assert_eq!(candidate.evidence[0].text, source);
}

#[test]
fn extract_hold_narrower_place_source_uses_own_known_entities_without_dropping_wider() {
    use core_gate::core_body::part_a::memory::{
        PUT_ENTITY, PUT_RECORD, PutEntityInput, PutRecordInput, STATE_CLAIM, StateClaimInput,
    };
    use core_pack_api::rows::memory::{EntityId, Source, Stake};
    use core_pack_api::rows::scope::{Axis, Place, Window, level};
    use forms_model_call::{CallAnswered, CallAsked, OfferAble, OffersShown, Role, ServedBy};
    use pack_claim_extraction::{forms::Subject, theirs};
    use proofs_host::{decode, done, models::encode, openings::overlaid};

    const DESK_WORDS: &str = "Sven logged three herons while Ingrid moved the marsh survey.";

    let mut vault = super::gate::vault();
    vault.never_ask_for_reversible_work();
    let desk = Place {
        facet: Axis::One(proofs_host::models::id("desk")),
        ..home()
    };

    let mut state = |label: &str, value: &str, place: Place| {
        let contact = PutEntityInput {
            kind: Name::new("memory.contact"),
            origin: vec![],
            label: label.into(),
            fields: BTreeMap::new(),
            level: level::PRIVATE,
            written_from: vec![],
        };
        let entity: RowKey = vault.owner_at(PUT_ENTITY, &contact, place);
        let belief = StateClaimInput {
            kind: Name::new("memory.claim"),
            subject: EntityId(Id::from_stored(&entity.key).unwrap()),
            predicate: Name::new("fact.says"),
            value: value.into(),
            holds: Window::ALWAYS,
            source: Source::UserStated,
            stake: Stake::Ordinary,
            level: level::PRIVATE,
            written_from: vec![],
            origin: vec![],
        };
        let claim: RowKey = vault.owner_at(STATE_CLAIM, &belief, place);
        (entity, claim)
    };
    let (ingrid_entity, ingrid_claim) = state("Ingrid", "counts herons", home());
    let (sven_entity, sven_claim) = state("Sven", "repairs nets", desk);
    let (_, sven_row) = vault
        .rows_and_reopen()
        .into_iter()
        .find(|(k, _)| k == &sven_entity)
        .unwrap();
    let sven_witness = SourceAt {
        key: sven_entity.clone(),
        version: sven_row.version(),
    };

    let put_args = PutRecordInput {
        kind: Name::new("notes.note"),
        text: DESK_WORDS.into(),
        fields: Default::default(),
        source: Source::UserStated,
        level: level::PUBLIC,
        written_from: vec![],
        origin: b"extract-hold-desk-note".to_vec(),
        occurred: None,
    };
    let put_frame = core_pack_api::ActInput {
        place: Some(desk),
        args: postcard::to_allocvec(&put_args).expect("plain"),
        ..core_pack_api::ActInput::default()
    };
    let (desk_bytes, _) = done(vault.owner_frame(PUT_RECORD, put_frame, desk), &PUT_RECORD);
    let desk_key: RowKey = decode(&desk_bytes);
    let desk_version = vault
        .stored_rows()
        .into_iter()
        .find(|(k, _)| k == &desk_key)
        .map(|(_, row)| row.version())
        .expect("desk note");
    vault.reopen();
    let desk_source = SourceAt {
        key: desk_key,
        version: desk_version,
    };

    let sven_listed = sven_entity.clone();
    let sven_fact = sven_claim.clone();
    let ingrid_wider = ingrid_entity.clone();
    let ingrid_fact = ingrid_claim.clone();
    let home_fill = RowKey::new(
        Name::new("model.fill"),
        postcard::to_allocvec(&home()).expect("place encodes"),
    );
    let desk_fill = RowKey::new(
        Name::new("model.fill"),
        postcard::to_allocvec(&desk).expect("place encodes"),
    );
    let routing = pack_model_routing::declaration();
    let model = overlaid(
        &routing,
        pack_model_routing::body(),
        move |_, verb, cx, _, input, _| {
            if verb == &theirs::MODEL_OFFERS {
                let local = OfferAble {
                    offer: PROVIDER.into(),
                    model: MODEL_ID.into(),
                    provider: PROVIDER.into(),
                    locality: Locality::OnDevice,
                    paid: PaidBy::Free,
                };
                let shown = OffersShown {
                    role: "extraction".into(),
                    able: vec![local],
                    unable: vec![],
                };
                return Some(Ok(Answer {
                    output: encode(&shown),
                    ..Answer::default()
                }));
            }
            if verb != &theirs::MODEL_GENERATE {
                return None;
            }
            let frame: core_pack_api::ActInput = decode(input);
            let call: CallAsked = decode(&frame.args);
            assert!(
                call.bind.is_on_device(),
                "private desk context must still restrict bind on device"
            );
            let user = call.messages.iter().find(|m| m.role == Role::User).unwrap();
            let [Part::Text { text, .. }] = user.parts.as_slice() else {
                panic!("expected prompt");
            };
            let prompt: serde_json::Value = serde_json::from_str(text).unwrap();
            let known = prompt["known_entities"].as_array().unwrap();
            assert_eq!(
                known.len(),
                1,
                "prompt must list only the source's own desk known entities: {prompt:?}"
            );
            assert_eq!(known[0], serde_json::json!({"ref": "P1", "label": "Sven"}));
            let novelty = prompt["novelty_window"].as_array().unwrap();
            assert_eq!(novelty.len(), 1, "{novelty:?}");
            assert_eq!(novelty[0]["subject"], "P1");
            assert_eq!(novelty[0]["value"], "repairs nets");
            assert!(
                !prompt["novelty_window"].to_string().contains("counts herons"),
                "wider place facts must be omitted: {prompt:?}"
            );
            assert!(frame.binds.contains(&sven_listed));
            assert!(frame.binds.contains(&sven_fact));
            assert!(!frame.binds.contains(&ingrid_wider));
            assert!(!frame.binds.contains(&ingrid_fact));
            assert!(
                frame.binds.contains(&home_fill),
                "fill_turn must stay keyed by cx.place (home)"
            );
            assert!(!frame.binds.contains(&desk_fill));

            let reply = serde_json::json!({
                "candidates": [
                    {
                        "subject": "P1",
                        "predicate": "logged",
                        "value": "three herons",
                        "confidence": 0.8,
                        "evidence_refs": [{"source": "S1", "quote": "Sven logged three herons"}]
                    },
                    {
                        "subject": "new:P1",
                        "predicate": "moved",
                        "value": "the marsh survey",
                        "confidence": 0.7,
                        "evidence_refs": [{"source": "S1", "quote": "Ingrid moved the marsh survey"}]
                    }
                ],
                "persons": [
                    {"id": "new:P1", "name": "Ingrid", "evidence_turn_refs": ["S1"]}
                ]
            });
            let answer = CallAnswered {
                parts: vec![Part::Text {
                    text: reply.to_string(),
                    signature: None,
                }],
                finish: Finish::Stop,
                usage: None,
                partial: None,
                served: ServedBy {
                    offer: PROVIDER.into(),
                    model: MODEL_ID.into(),
                    locality: Locality::OnDevice,
                    passed_over: vec![],
                    cost: None,
                    attempt: cx.act,
                    model_answered: None,
                },
            };
            Some(Ok(Answer {
                output: encode(&answer),
                ..Answer::default()
            }))
        },
    );
    vault.build = vault.build.clone().with_pack(routing.clone(), model);
    vault.reopen();
    vault.install(&routing);

    // Call `extract.candidates` at wider `home()` on the narrower `desk` source.
    let asked = CandidatesAsked {
        sources: vec![desk_source.clone()],
    };
    let found: CandidatesFound = vault.owner(verbs::CANDIDATES, &asked, home());
    assert!(
        found.left_out.is_empty(),
        "zero LeftOutWhy::NoSubject drops allowed: {found:?}"
    );
    assert!(found.unread.is_empty(), "{found:?}");
    assert_eq!(found.candidates.len(), 2, "{found:?}");

    let sven_cand = &found.candidates[0];
    assert_eq!(sven_cand.place, desk);
    assert_eq!(sven_cand.subject, Subject::Entity { entity: sven_entity });
    assert_eq!(sven_cand.witnesses, vec![sven_witness]);
    assert_eq!(sven_cand.predicate, "logged");
    assert_eq!(sven_cand.value, "three herons");

    let ingrid_cand = &found.candidates[1];
    assert_eq!(ingrid_cand.place, desk);
    assert_eq!(
        ingrid_cand.subject,
        Subject::Named {
            kind: "person".into(),
            name: "Ingrid".into(),
        }
    );
    assert_eq!(ingrid_cand.witnesses, vec![desk_source]);
    assert_eq!(ingrid_cand.predicate, "moved");
    assert_eq!(ingrid_cand.value, "the marsh survey");
}
