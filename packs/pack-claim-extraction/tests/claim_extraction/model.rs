use super::conversation::{self, Turn};
use super::gate::{home, note, page, pin};
use super::memory;
use super::test_model::{self, put, requests};
use Route::*;
use core_gate::core_body::part_a::memory::{PUT_RECORD, PutRecordInput};
use core_gate::types::{CallAnswer, Receipt, ReceiptEnd};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::memory::Source;
use core_pack_api::rows::scope::{Moment, Place, level};
use core_pack_api::rows::store::{KindDecl, RowKey, Shape};
use core_pack_api::{ActInput, Answer, CompiledBody, Declaration, Version};
use pack_claim_extraction::forms::{
    CandidatesAsked, CandidatesFound, SourceAt, Speaker, Subject, Unread, UnreadWhy,
};
use pack_claim_extraction::{declaration, theirs, verbs};
use pack_model_routing::forms::{
    Bind, CallAnswered, CallAsked, CallKind, FailureClass, Finish, Locality, PaidBy, Part,
    PassedOver, Role, RowsChanged, ServedBy, SlotAnswer, Unable,
};
use pack_model_routing::verbs as hub;
use proofs_host::{Build, Steered, Steps, Vault, decode, models::encode};
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

pub(super) const PROVIDER: &str = "extractor";
const REMOTE: &str = "extractor-cloud";
const MODEL_ID: &str = "family/extractor";
const HOME: &str = "offer-extractor";
const CLOUD: &str = "offer-extractor-cloud";
pub(super) const WORDS: &str =
    "Ingrid moved the heron survey to Tuesday because the marsh flooded.";
/// The provider's reply: one person declared from the source, one candidate quoting it twice (two places of its
/// words), and one that also cites a source the call never showed.
const REPLY: &str = r#"{"candidates":[{"subject":"new:P1","predicate":"moved","value":"the heron survey","confidence":0.7,"evidence_refs":[{"source":"S1","quote":"Ingrid moved the heron survey"},{"source":"S1","quote":"the marsh flooded"}],"prospective_queries":["who moved the heron survey"]},{"subject":"new:P1","predicate":"saw","value":"the marsh","confidence":0.5,"evidence_refs":[{"source":"S1","quote":"the marsh flooded"},{"source":"S9","quote":"the marsh"}]}],"persons":[{"id":"new:P1","name":"Ingrid","evidence_turn_refs":["S1"]}]}"#;
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Route {
    Local,
    Cloud,
    Cooling,
    Charged,
    Held,
}

// A send may need approval after the outer act resumes. Each ask must close once.
pub(super) fn approve(v: &mut Vault) -> (Vec<Receipt>, Vec<Refusal>) {
    let mut seen = std::collections::BTreeSet::new();
    let mut receipts = Vec::new();
    let mut refusals = Vec::new();
    loop {
        let asks = v.open_asks();
        if asks.is_empty() {
            return (receipts, refusals);
        }
        assert!(asks.iter().all(|a| seen.insert(a.ask)), "stalled {asks:?}");
        let (done, denied) = v.confirm_every_open_ask();
        receipts.extend(done);
        refusals.extend(denied);
    }
}

fn bind(v: &mut Vault, offers: &[&str]) {
    test_model::bind(
        v,
        home(),
        "extraction",
        offers.iter().map(|s| s.to_string()).collect(),
    );
}

pub(super) fn observed(
    router: impl CompiledBody + Send + Sync + 'static,
) -> (impl CompiledBody, Arc<Mutex<Vec<ActInput>>>) {
    let calls = Arc::new(Mutex::new(Vec::new()));
    let trace = Arc::clone(&calls);
    let d = pack_model_routing::declaration();
    let body = proofs_host::openings::overlaid(&d, router, move |_, verb, _, _, input, _| {
        if verb == &theirs::MODEL_GENERATE {
            trace.lock().unwrap().push(decode(input));
        }
        None
    });
    (body, calls)
}

pub(super) fn open(
    build: Build,
    routes: &[Route],
    reply: &str,
    router: impl CompiledBody + Send + Sync + 'static,
    extraction: impl CompiledBody + Send + Sync + 'static,
) -> Vault {
    let mut build = build.with_pack(pack_model_routing::declaration(), router);
    let model = test_model::model(MODEL_ID, CallKind::Generate);
    let mut catalogue = Vec::new();
    for &route in routes {
        let (pack, host, name) = match route {
            Local | Held => (PROVIDER, None, HOME),
            Cloud | Cooling | Charged => (REMOTE, Some("cloud.example.com"), CLOUD),
        };
        let reply = reply.to_owned();
        let slot = test_model::counted(
            pack,
            CallKind::Generate,
            "extractor-model",
            route == Held,
            move |at| {
                if route == Cooling {
                    test_model::rate_limited(at)
                } else {
                    test_model::served(&reply, None)
                }
            },
        );
        build = build.with_pack(slot.declaration.clone(), slot);
        let provider = test_model::provider(pack, host);
        let mut offer = test_model::offer(name, pack, &model, "extractor-model");
        if route == Charged {
            offer.paid = PaidBy::Use;
        }
        catalogue.push((provider, offer));
    }
    let mut v = super::support::installed(build.with_pack(declaration(), extraction));
    put(&mut v, home(), hub::MODEL_PUT, &model);
    for (p, o) in &catalogue {
        put(&mut v, home(), hub::PROVIDER_PUT, p);
        put(&mut v, home(), hub::OFFER_PUT, o);
    }
    let offers = catalogue.iter().map(|(_, o)| o.name.clone()).collect();
    test_model::bind(&mut v, home(), "extraction", offers);
    let _: RowsChanged = v.owner(hub::HERE_REPORT, &(), home());
    v
}

fn records() -> Build {
    Build::default().with_pack(
        proofs_test_client::declaration(),
        proofs_test_client::body(),
    )
}

fn vault(routes: &[Route]) -> Vault {
    open(
        records(),
        routes,
        REPLY,
        pack_model_routing::body(),
        pack_claim_extraction::body(),
    )
}

fn counts(v: &mut Vault) -> (usize, usize) {
    (requests(v, PROVIDER), requests(v, REMOTE))
}

pub(super) fn note_at(v: &mut Vault, place: Place, text: &str, band: u8) -> SourceAt {
    let args = PutRecordInput {
        kind: proofs_test_client::kinds::NOTE,
        level: band,
        ..memory::record_input("", text)
    };
    let key: RowKey = v.owner_at(PUT_RECORD, &args, place);
    pin(v, key)
}

pub(super) fn candidates(v: &mut Vault, sources: Vec<SourceAt>) -> CandidatesFound {
    v.owner(verbs::CANDIDATES, &CandidatesAsked { sources }, home())
}

fn unread(v: &mut Vault, source: SourceAt, why: UnreadWhy) {
    let found = candidates(v, vec![source.clone()]);
    assert!(found.candidates.is_empty(), "{found:?}");
    assert_eq!(found.unread, [Unread { source, why }]);
}

#[test]
fn a_private_row_is_not_handed_to_a_model_while_no_route_is_proved_and_no_request_leaves() {
    let mut v = vault(&[Cloud]);
    v.never_ask_for_reversible_work();
    let key = note(&mut v, WORDS);
    let source = pin(&mut v, key);
    unread(&mut v, source, UnreadWhy::RouteNotProved);
    assert_eq!(counts(&mut v), (0, 0));
}

#[test]
fn only_an_entirely_local_route_reads_private_or_unstamped_text_and_none_reads_restricted_text() {
    for routes in [&[Local][..], &[Cloud], &[Local, Cloud]] {
        let mut v = vault(routes);
        v.never_ask_for_reversible_work();
        let mut local_calls = 0;
        for band in [level::PRIVATE, level::UNSTAMPED, level::RESTRICTED] {
            let source = note_at(&mut v, home(), WORDS, band);
            if routes == [Local] && band != level::RESTRICTED {
                let found = candidates(&mut v, vec![source]);
                assert!(
                    found.unread.is_empty() && !found.candidates.is_empty(),
                    "{found:?}"
                );
                local_calls += 1;
            } else {
                unread(&mut v, source, UnreadWhy::RouteNotProved);
            }
            assert_eq!(counts(&mut v), (local_calls, 0));
        }
    }
}
#[test]
fn the_forms_of_model_generate_are_byte_for_byte_the_landed_model_routing_packs() {
    use pack_claim_extraction::model_forms as mine;
    use pack_model_routing::forms as theirs;
    let asked = theirs::CallAsked {
        bind: theirs::Bind::Purpose("extraction".into()),
        messages: vec![theirs::Message {
            role: theirs::Role::System,
            parts: vec![theirs::Part::Text {
                text: "t".into(),
                signature: Some("s".into()),
            }],
        }],
        tools: vec![theirs::ToolSpec {
            name: "n".into(),
            description: "d".into(),
            input_schema: "{}".into(),
        }],
        params: BTreeMap::from([("a".to_string(), "b".to_string())]),
        schema: Some("{}".into()),
        deadline: Some(Moment(9)),
        nobody_waits: true,
        voice: Some("v".into()),
    };
    let bytes = postcard::to_allocvec(&asked).unwrap();
    let read: mine::CallAsked = postcard::from_bytes(&bytes).expect("reads as this pack's form");
    assert_eq!(postcard::to_allocvec(&read).unwrap(), bytes);
    let answered = theirs::CallAnswered {
        parts: vec![
            theirs::Part::ImageMask {
                media_type: "m".into(),
                image: theirs::ImageContent::Url { url: "u".into() },
            },
            theirs::Part::Text {
                text: "x".into(),
                signature: None,
            },
        ],
        finish: theirs::Finish::Other { name: "o".into() },
        usage: Some(theirs::Usage {
            input: theirs::InputUsage {
                total: 1,
                cache_read: 2,
                cache_write: 3,
            },
            output: theirs::OutputUsage {
                total: 4,
                text: 5,
                reasoning: 6,
            },
        }),
        served: theirs::ServedBy {
            offer: "o".into(),
            model: "m".into(),
            locality: theirs::Locality::OwnServer,
            passed_over: vec![theirs::PassedOver {
                offer: "p".into(),
                why: theirs::Unable::AnswerKept,
            }],
            cost: Some(7),
            attempt: Id::of(Purpose::new("extract.test"), &[b"a"]),
            model_answered: Some("ma".into()),
        },
        partial: Some(theirs::Failure {
            resets_at: vec![8],
            ..theirs::Failure::of(theirs::FailureClass::CutAfterSend)
        }),
    };
    let bytes = postcard::to_allocvec(&answered).unwrap();
    let read: mine::CallAnswered = postcard::from_bytes(&bytes).expect("reads as this pack's form");
    assert_eq!(postcard::to_allocvec(&read).unwrap(), bytes);
}

#[test]
fn money_leaving_a_reading_by_a_model_whose_call_would_be_paid_is_not_started_and_no_ask_stands() {
    let mut v = vault(&[Charged]);
    let source = note_at(&mut v, home(), WORDS, level::PUBLIC);
    unread(&mut v, source, UnreadWhy::NotRead);
    assert!(v.open_asks().is_empty());
    assert_eq!(counts(&mut v), (0, 0));
}

#[test]
fn cooling_cloud_blocks_private_readings_until_the_role_excludes_it() {
    use core_pack_api::decls::setting::Value;
    use pack_model_routing::forms::{
        AttemptAnsweredWithHost, AttemptAsked, Message, OffersAsked, OffersShown,
    };

    let mut v = vault(&[Cooling, Local]);
    v.never_ask_for_reversible_work();
    let binding = Bind::Purpose("extraction".into());
    let probe = AttemptAsked {
        offer: CLOUD.into(),
        kind: CallKind::Generate,
        call: CallAsked {
            bind: binding.clone(),
            messages: vec![Message {
                role: Role::User,
                parts: vec![Part::Text {
                    text: "public probe".into(),
                    signature: None,
                }],
            }],
            tools: vec![],
            params: BTreeMap::new(),
            schema: None,
            deadline: None,
            nobody_waits: false,
            voice: None,
        },
        ends_when_held: false,
    };
    let attempt: AttemptAnsweredWithHost = v.owner(hub::ATTEMPT_FREE, &probe, home());
    assert!(matches!(attempt.answer, SlotAnswer::Failed(f) if f.class == FailureClass::RateLimited));
    assert_eq!(counts(&mut v), (0, 1));
    let offers = OffersAsked {
        bind: binding,
        kind: CallKind::Generate,
    };
    let cloud = |v: &mut Vault| {
        let shown: OffersShown = v.owner(hub::OFFERS, &offers, home());
        assert_eq!(shown.able.len(), 1, "{shown:?}");
        assert_eq!(shown.able[0].locality, Locality::OnDevice);
        assert_eq!(shown.unable.len(), 1, "{shown:?}");
        assert_eq!(shown.unable[0].offer, CLOUD);
        shown.unable.into_iter().next().unwrap().why
    };
    assert!(matches!(cloud(&mut v), Unable::Cooling { .. }));
    let private = note_at(&mut v, home(), WORDS, level::PRIVATE);
    let unstamped = note_at(&mut v, home(), WORDS, level::UNSTAMPED);
    for source in [private.clone(), unstamped] {
        unread(&mut v, source, UnreadWhy::RouteNotProved);
    }
    assert_eq!(counts(&mut v), (0, 1));
    v.put_setting(
        pack_model_routing::keys::LOCAL_ONLY,
        Value::List(vec![Value::Text("extraction".into())]),
    );
    assert_eq!(cloud(&mut v), Unable::Failed(FailureClass::RouteRefused));
    assert!(!candidates(&mut v, vec![private]).candidates.is_empty());
    assert_eq!(counts(&mut v), (1, 1));
}

#[test]
fn a_held_private_extraction_call_never_sends_to_a_cloud_offer_added_before_approval() {
    let mut v = vault(&[Local, Cloud]);
    v.always_ask_for_effect(pack_model_routing::effects::WALK_BOUND);
    let member = v.let_in("member-a", Some(home()));
    let again = "Ingrid moved the heron survey to Tuesday because the marsh flooded again.";
    for (text, offers, end, local_calls) in [
        (WORDS, &[CLOUD][..], ReceiptEnd::Refused, 0),
        (again, &[CLOUD, HOME][..], ReceiptEnd::Applied, 1),
    ] {
        bind(&mut v, &[HOME]);
        let source = note_at(&mut v, home(), text, level::PRIVATE);
        let args = CandidatesAsked {
            sources: vec![source],
        };
        let answer = v.call_as(&member.key, verbs::CANDIDATES, &args, home());
        assert!(matches!(answer, CallAnswer::Held { .. }), "{answer:?}");
        assert!(!v.open_asks().is_empty());
        assert_eq!(counts(&mut v), (0, 0));
        bind(&mut v, offers);
        let (receipts, refusals) = approve(&mut v);
        assert!(
            receipts.iter().any(|r| r.verb == hub::GENERATE_UNKEPT
                && r.end == end
                && (end != ReceiptEnd::Refused
                    || r.word == Some(FailureClass::RouteRefused.word()))),
            "{offers:?}: {receipts:?} {refusals:?}"
        );
        assert_eq!(counts(&mut v), (local_calls, 0));
    }
}

#[test]
fn sweep_and_candidates_classify_human_turn_as_person_under_agent_or_background_act() {
    use core_grant::{Holder, Reach};
    use core_pack_api::decls::setting::Value;
    use pack_claim_extraction::keys;
    let mut v = vault(&[Cloud]);
    let (keeper, body) = conversation::keeper();
    v.build = v.build.clone().with_pack(keeper.clone(), body);
    v.reopen();
    v.install(&keeper);
    v.never_ask_for_reversible_work();
    let agent = v.let_in_agent("Reader", Some(home()));
    v.name_agent(agent.person);
    let connector = v.let_in("Connector", Some(home()));
    v.give(
        Holder::person(connector.person),
        None,
        &[conversation::POST],
        Reach::At(home()),
    );
    v.put_setting(
        keys::SPEAKERS,
        Value::List(vec![Value::Text("person".into())]),
    );

    // The connector quotes the owner's name without proving the owner wrote the turn.
    let author = Some(v.owner_person().0);
    let keys = [("own", None), ("quoted", Some(connector))].map(|(label, who)| {
        Turn {
            author,
            level: level::PUBLIC,
            ..Turn::new(label, WORDS)
        }
        .post(&mut v, who, home())
        .turn
    });
    assert!(v.ticks(4).iter().any(|r| r.verb == verbs::SWEEP));
    let page = page(&mut v, home());
    let [real, fake] = keys.map(|key| page.spans.iter().find(|s| s.source.key == key).unwrap());
    assert!(real.score > fake.score, "{page:?}");
    let read = |v: &mut Vault, sources| -> CandidatesFound {
        v.done_by(
            Some(agent.key),
            verbs::CANDIDATES,
            &CandidatesAsked { sources },
            home(),
        )
    };
    let found = read(&mut v, vec![real.source.clone(), fake.source.clone()]);
    assert_eq!(found.candidates.len(), 1, "{found:?}");
    assert_eq!(found.candidates[0].source, real.source);
    assert_eq!(found.candidates[0].speaker, Speaker::Person);
    assert_eq!(
        found.unread,
        [Unread {
            source: fake.source.clone(),
            why: UnreadWhy::SpeakerNotAdmitted
        }]
    );
    v.clear_setting(keys::SPEAKERS);
    let unknown = read(&mut v, vec![fake.source.clone()]);
    assert_eq!(unknown.candidates[0].speaker, Speaker::Unknown);
}

#[test]
fn candidates_reads_non_note_entity_document_text() {
    use core_gate::core_body::part_a::memory::{
        EDIT_DOCUMENT, EditDocumentInput, PUT_ENTITY, PutEntityInput,
    };
    use core_pack_api::rows::memory::{EntityId, KIND_ARCHIVE_MARK, KIND_LINEAGE, TABLE_ENTITY};
    use core_pack_api::rows::store::DocumentForm;

    let mut v = vault(&[Cloud]);
    let mut import = Declaration::new(Name::new("import"), Version::new(0, 1, 0));
    let kind = Name::new("import.document");
    let shape = Shape::Entity {
        document: Some(DocumentForm::Text),
    };
    let mut document = KindDecl::new(kind.clone(), TABLE_ENTITY, shape);
    document.erased_with = vec![KIND_LINEAGE, KIND_ARCHIVE_MARK];
    import.kinds.push(document);
    v.build = v.build.clone().with_declaration(import.clone());
    v.reopen();
    v.install(&import);
    v.never_ask_for_reversible_work();
    let entity = PutEntityInput {
        level: level::PUBLIC,
        ..memory::entity(kind, "", "Survey")
    };
    let key: RowKey = v.owner_at(PUT_ENTITY, &entity, home());
    let edit = EditDocumentInput {
        entity: EntityId(Id::from_stored(&key.key).unwrap()),
        offset: 0,
        remove: 0,
        insert: WORDS.into(),
        source: Source::Imported,
        written_from: vec![],
    };
    let _: RowKey = v.owner_at(EDIT_DOCUMENT, &edit, home());
    let source = pin(&mut v, key);
    let found = candidates(&mut v, vec![source.clone()]);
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

pub(super) fn answered(
    attempt: Id,
    text: impl Into<String>,
    passed_over: Vec<PassedOver>,
) -> Answer {
    let output = encode(&CallAnswered {
        parts: vec![Part::Text {
            text: text.into(),
            signature: None,
        }],
        finish: Finish::Stop,
        usage: None,
        partial: None,
        served: ServedBy {
            offer: HOME.into(),
            model: MODEL_ID.into(),
            locality: Locality::OnDevice,
            passed_over,
            cost: None,
            attempt,
            model_answered: None,
        },
    });
    Answer {
        output,
        ..Default::default()
    }
}

#[test]
fn outside_agent_passthrough_keeps_valid_claim_and_reports_blank_predicate() {
    use pack_claim_extraction::forms::LeftOutWhy;
    use serde_json::json;

    let model = Steps::default();
    let mut v = open(
        records(),
        &[Local],
        REPLY,
        Steered::new(pack_model_routing::body(), model.clone()),
        pack_claim_extraction::body(),
    );
    v.never_ask_for_reversible_work();
    let agent = v.let_in_agent("Scout", Some(home()));
    v.name_agent(agent.person);
    let record = PutRecordInput {
        kind: proofs_test_client::kinds::NOTE,
        level: level::PUBLIC,
        source: Source::Generated,
        ..memory::record_input("", WORDS)
    };
    let call = v.call_at(Some(agent), PUT_RECORD, &record, home());
    let key = decode(&proofs_host::done(call, &PUT_RECORD).0);
    let source = pin(&mut v, key);
    model.next(theirs::MODEL_GENERATE, |call| {
        let mut reply: serde_json::Value = serde_json::from_str(REPLY).unwrap();
        reply["candidates"][1] = reply["candidates"][0].clone();
        reply["candidates"][0]["predicate"] = json!(" ");
        let outside = PassedOver {
            offer: "outside".into(),
            why: Unable::OutsideAgent,
        };
        Ok(answered(call.cx.act, reply.to_string(), vec![outside]))
    });
    let found = candidates(&mut v, vec![source]);
    assert!(found.unread.is_empty());
    assert_eq!(found.candidates.len(), 1, "{found:?}");
    assert_eq!(found.candidates[0].predicate, "moved");
    assert_eq!(found.left_out.len(), 1);
    assert_eq!(found.left_out[0].why, LeftOutWhy::Unstated);
}

#[test]
fn model_context_belongs_to_the_source_place_and_fill_belongs_to_the_caller() {
    use core_gate::core_body::part_a::memory::{PUT_ENTITY, STATE_CLAIM};
    use core_pack_api::rows::memory::claim_of_key;
    use core_pack_api::rows::scope::Axis;
    use serde_json::json;

    let desk = Place {
        facet: Axis::One(proofs_host::models::id("desk")),
        ..home()
    };
    for (place, label, value, words, quote, predicate, object) in [
        (
            home(),
            "Ingrid",
            "counts herons",
            WORDS,
            "Ingrid moved the heron survey",
            "moved",
            "the heron survey",
        ),
        (
            desk,
            "Sven",
            "repairs nets",
            "Sven logged three herons while Ingrid moved the marsh survey.",
            "Sven logged three herons",
            "logged",
            "three herons",
        ),
    ] {
        let mut reply = json!({"candidates":[{
            "subject": "P1", "predicate": predicate, "value": object, "confidence": 0.8,
            "evidence_refs":[{"source":"S1","quote":quote}]
        }]});
        if place == desk {
            reply["candidates"].as_array_mut().unwrap().push(json!({
                "subject":"new:P1","predicate":"moved","value":"the marsh survey","confidence":0.7,
                "evidence_refs":[{"source":"S1","quote":"Ingrid moved the marsh survey"}]
            }));
            reply["persons"] = json!([{"id":"new:P1","name":"Ingrid","evidence_turn_refs":["S1"]}]);
        }
        let (router, calls) = observed(pack_model_routing::body());
        let mut v = open(
            records(),
            &[Local],
            &reply.to_string(),
            router,
            pack_claim_extraction::body(),
        );
        v.never_ask_for_reversible_work();
        let mut state = |name: &str, belief: &str, place: Place| {
            let contact = memory::entity(Name::new("memory.contact"), "", name);
            let entity: RowKey = v.owner_at(PUT_ENTITY, &contact, place);
            let id = Id::from_stored(&entity.key).unwrap();
            let fact = memory::claim_input(id, "fact.says", belief, "");
            let claim: RowKey = v.owner_at(STATE_CLAIM, &fact, place);
            (entity, claim)
        };
        let ingrid = state("Ingrid", "counts herons", home());
        let sven = state("Sven", "repairs nets", desk);
        let ((entity, claim), (other, unrelated), omitted) = if place == home() {
            (ingrid, sven, "repairs nets")
        } else {
            (sven, ingrid, "counts herons")
        };
        let source = note_at(&mut v, place, words, level::PUBLIC);
        let witness = pin(&mut v, entity.clone());
        let key = source.key.clone();
        let found = candidates(&mut v, vec![source.clone()]);
        let calls = calls.lock().unwrap();
        let [frame] = calls.as_slice() else {
            panic!("expected one reading, got {}", calls.len())
        };
        let request: CallAsked = decode(&frame.args);
        assert!(
            request.bind.is_on_device(),
            "private context restricts a public note"
        );
        let user = request
            .messages
            .iter()
            .find(|m| m.role == Role::User)
            .unwrap();
        let [Part::Text { text, .. }] = user.parts.as_slice() else {
            panic!("expected prompt")
        };
        let prompt: serde_json::Value = serde_json::from_str(text).unwrap();
        assert_eq!(
            prompt["known_entities"],
            json!([{"ref":"P1","label":label}])
        );
        let prior = prompt["novelty_window"].as_array().unwrap();
        assert_eq!(prior.len(), 1);
        assert_eq!(prior[0]["ref"], "C1");
        assert_eq!(prior[0]["subject"], "P1");
        assert_eq!(prior[0]["predicate"], "fact.says");
        assert_eq!(prior[0]["value"], value);
        assert!(!text.contains(omitted));
        let (topic, fact) = claim_of_key(&claim).unwrap();
        for id in [
            topic.0,
            fact.0,
            Id::from_stored(&key.key).unwrap(),
            home().world,
        ] {
            assert!(!text.contains(&id.to_hex()) && !text.contains(&id.short()));
        }
        let fill = |place| RowKey::new(Name::new("model.fill"), encode(&place));
        for included in [entity.clone(), claim, key, fill(home())] {
            assert!(frame.binds.contains(&included));
        }
        for excluded in [other, unrelated, fill(desk)] {
            assert!(!frame.binds.contains(&excluded));
        }

        assert!(
            found.left_out.is_empty() && found.unread.is_empty(),
            "{found:?}"
        );
        assert_eq!(found.candidates.len(), if place == desk { 2 } else { 1 });
        let known = &found.candidates[0];
        assert_eq!(known.place, place);
        assert_eq!(known.subject, Subject::Entity { entity });
        assert_eq!(known.witnesses, [witness]);
        assert_eq!(known.evidence[0].text, source);
        assert_eq!(known.predicate, predicate);
        assert_eq!(known.value, object);
        if place == desk {
            let named = &found.candidates[1];
            assert_eq!(named.place, desk);
            assert_eq!(
                named.subject,
                Subject::Named {
                    kind: "person".into(),
                    name: "Ingrid".into()
                }
            );
            assert_eq!(named.witnesses, [source]);
            assert_eq!(named.predicate, "moved");
            assert_eq!(named.value, "the marsh survey");
        }
    }
}
