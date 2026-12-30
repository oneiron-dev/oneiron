//! End-to-end tests through `proofs_host::Vault` for:
//! 1. Real `notes.note` rows in `TABLE_ENTITY` with Text `Document`s (owed, extracted, marked read,
//!    and policy-excluded notes kept out).
//! 2. Live room `memory.turn` + `memory.message` rows from `pack-talk` heard by `extract.sweep` at
//!    the vault place (tied via `extract.turn_of`, read by key, owed, and extracted).
//! 3. `extract.candidates` waiting cleanly on a held `model.generate.unkept` reading and finishing
//!    with candidates once confirmed.

use core_gate::types::{CallAnswer, ReceiptEnd};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::checkin::classes::{OUTBOUND_SEND, REVERSIBLE_WORK};
use core_pack_api::rows::conversation::TurnBody;
use core_pack_api::rows::memory::{
    NewEntity, Source, TABLE_ENTITY, WriteContext, Writer, WriterClass,
};
use core_pack_api::rows::scope::{Place, level};
use core_pack_api::rows::store::{
    Batch, DocumentForm, Draft, KindDecl, ReaderRule, RowKey, Shape, View,
};
use core_pack_api::{
    ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl,
    HookOutcome, HookPoint, Pin, Undo, VerbDecl, Version,
};
use pack_claim_extraction::forms::{
    CandidatesAsked, CandidatesFound, OwedPage, OwedPageAsked, OwedState, SourceAt, SpansChanged,
    SpansNamed, UnreadWhy,
};
use pack_claim_extraction::{declaration, kinds, verbs, words};
use pack_model_routing::forms::names as form;
use pack_model_routing::forms::{
    CacheWindows, CallKind, Finish, Locality, Model, ModelHere, Offer, PaidBy, Part, Prices,
    Provider, RowsChanged, Season, SlotAnswer, SlotDescribed, Terminal,
};
use pack_model_routing::port;
use pack_talk::forms::{End, PartArgs, PostArgs, Posted, TurnPlacing};
use proofs_host::{Build, Vault};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

const TEST_PURPOSE: Purpose = Purpose::new("extract.dreamer.test");
const PROVIDER: &str = "dreamer-extractor";
const MODEL_ID: &str = "family/dreamer-extractor";
const CALLS: Name = Name::new("dreamer-extractor.calls");
const NOTES_NOTE: Name = Name::new("notes.note");
const NOTES_PRIVATE: Name = Name::new("notes.private_note");
const NOTES_PUT: Name = Name::new("notes.put");
const WORDS: &str = "Ingrid moved the heron survey to Tuesday because the marsh flooded.";
const REPLY: &str = concat!(
    r#"{"candidates":[{"subject":"new:P1","predicate":"fact.moved","#,
    r#""value":"the heron survey","confidence":0.8,"#,
    r#""evidence_refs":[{"source":"S1","quote":"Ingrid moved the heron survey"}],"#,
    r#""prospective_queries":["when is the heron survey"]}],"#,
    r#""persons":[{"id":"new:P1","name":"Ingrid","evidence_turn_refs":["S1"]}]}"#,
);

fn home() -> Place {
    Place::whole_world(Id::of(TEST_PURPOSE, &[b"home"]))
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct PutEntityNote {
    private: bool,
    label: String,
    text: String,
    fields: BTreeMap<String, String>,
    level: u8,
    #[serde(default)]
    origin: Option<String>,
}

struct EntityNotes(Declaration);

fn entity_notes_pack() -> (Declaration, EntityNotes) {
    let mut d = Declaration::new(Name::new("notes"), Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    let note = KindDecl::new(
        NOTES_NOTE,
        TABLE_ENTITY,
        Shape::Entity {
            document: Some(DocumentForm::Text),
        },
    );
    let private_note = KindDecl::new(
        NOTES_PRIVATE,
        TABLE_ENTITY,
        Shape::Entity {
            document: Some(DocumentForm::Text),
        },
    )
    .read_by(ReaderRule::Holders);
    d.kinds = vec![note, private_note];
    d.effects = vec![EffectDecl {
        name: Name::new("notes.rows"),
        guarded: false,
    }];
    d.verbs = vec![VerbDecl::write(
        NOTES_PUT,
        Name::new("notes.form.put"),
        Name::new("notes.form.put_out"),
        REVERSIBLE_WORK,
        Undo::Unstated,
        &[Name::new("notes.rows")],
    )];
    d.grant_asked.powers = [NOTES_PUT].into_iter().collect();
    (d.clone(), EntityNotes(d))
}

impl CompiledBody for EntityNotes {
    fn pin(&self) -> Pin {
        self.0.pin()
    }

    fn call(
        &self,
        name: &Name,
        cx: &ActContext,
        view: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        if name != &NOTES_PUT {
            return Err(Refusal::new(Name::new("notes.unknown"), "unknown verb"));
        }
        let frame: ActInput = postcard::from_bytes(input)
            .map_err(|_| Refusal::new(Name::new("notes.bad_input"), "bad frame"))?;
        let args: PutEntityNote = postcard::from_bytes(&frame.args)
            .map_err(|_| Refusal::new(Name::new("notes.bad_input"), "bad args"))?;
        let kind_name = if args.private {
            &NOTES_PRIVATE
        } else {
            &NOTES_NOTE
        };
        let kind = self
            .0
            .kinds
            .iter()
            .find(|k| &k.name == kind_name)
            .expect("declared kind");
        let wcx = WriteContext {
            writer: core.memory().writer().unwrap_or(Writer {
                id: cx.actor.id,
                class: WriterClass::Outside,
            }),
            at: cx.at,
        };
        let origin = match args.origin {
            Some(named) => [b"named/".as_slice(), named.as_bytes()].concat(),
            None => [b"act/".as_slice(), &cx.act.to_stored()].concat(),
        };
        let new = NewEntity {
            origin,
            place: cx.place,
            label: args.label,
            fields: args.fields,
            level: args.level,
            document: Some(args.text),
            source: Source::UserStated,
            written_from: Vec::new(),
        };
        let (id, batch) = core.memory().put_entity(view, kind, &wcx, new)?;
        let key = RowKey::by_id(TABLE_ENTITY, id.0);
        Ok(Answer {
            output: postcard::to_allocvec(&key).expect("plain"),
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

struct LocalExtractor(Declaration);

fn extractor_provider(asks_first: bool) -> (Declaration, LocalExtractor) {
    let mut d = Declaration::new(Name::new(PROVIDER), Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    d.kinds = vec![KindDecl::new(CALLS, CALLS, Shape::Table)];
    d.effects = vec![EffectDecl {
        name: Name::new("dreamer-extractor.request_rows"),
        guarded: false,
    }];
    let (class, undo) = if asks_first {
        (OUTBOUND_SEND, Undo::OneWay)
    } else {
        (REVERSIBLE_WORK, Undo::Unstated)
    };
    let mut serve = VerbDecl::write(
        Name::new("dreamer-extractor.serve"),
        form::SLOT_REQUEST,
        form::SLOT_ANSWER,
        class,
        undo,
        &[Name::new("dreamer-extractor.request_rows")],
    )
    .filling(port::SLOT, port::SERVE);
    serve.answer_not_kept = true;
    d.verbs = vec![
        VerbDecl::read(
            Name::new("dreamer-extractor.describe"),
            form::NOTHING,
            form::SLOT_DESCRIBED,
        )
        .filling(port::SLOT, port::DESCRIBE),
        serve,
    ];
    d.ports_filled = vec![port::SLOT];
    d.grant_asked.powers = [
        Name::new("dreamer-extractor.describe"),
        Name::new("dreamer-extractor.serve"),
    ]
    .into_iter()
    .collect();
    (d.clone(), LocalExtractor(d))
}

impl CompiledBody for LocalExtractor {
    fn pin(&self) -> Pin {
        self.0.pin()
    }

    fn call(
        &self,
        name: &Name,
        cx: &ActContext,
        _view: &dyn View,
        _input: &[u8],
        _core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        if name.as_str() == "dreamer-extractor.describe" {
            let output = postcard::to_allocvec(&SlotDescribed {
                models: vec![ModelHere {
                    model: "dreamer-model".into(),
                    ready: true,
                    kinds: vec![CallKind::Generate],
                }],
                serve_keeps_no_answer: true,
            })
            .expect("plain");
            return Ok(Answer {
                output,
                ..Answer::default()
            });
        }
        let output = postcard::to_allocvec(&SlotAnswer::Served {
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
        })
        .expect("plain");
        let batch = Batch::new().put(Draft::of(
            RowKey::new(CALLS, cx.act.to_stored().to_vec()),
            CALLS,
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

fn put_model_row<T: Serialize>(vault: &mut Vault, verb: Name, row: &T) {
    let changed: RowsChanged = vault.owner(verb, row, home());
    assert_eq!(changed, RowsChanged { put: 1, removed: 0 });
}

fn build_vault(with_notes: bool, with_talk: bool, asks_first: bool) -> Vault {
    let (filler_decl, filler_body) = extractor_provider(asks_first);
    let mut build = Build::default()
        .with_pack(
            pack_model_routing::declaration(),
            pack_model_routing::body(),
        )
        .with_pack(filler_decl.clone(), filler_body)
        .with_pack(declaration(), pack_claim_extraction::body());
    let mut to_install = vec![pack_model_routing::declaration(), filler_decl];
    if with_notes {
        let (notes_decl, notes_body) = entity_notes_pack();
        build = build.with_pack(notes_decl.clone(), notes_body);
        to_install.push(notes_decl);
    }
    if with_talk {
        build = build.with_pack(pack_talk::declaration(), pack_talk::body());
        to_install.push(pack_talk::declaration());
    }
    to_install.push(declaration());

    let mut vault = Vault::open(build);
    for decl in to_install {
        vault.install(&decl);
    }
    configure_extractor_models(&mut vault);
    vault
}

fn configure_extractor_models(vault: &mut Vault) {
    let model = Model {
        id: MODEL_ID.into(),
        kinds: vec![CallKind::Generate],
        takes_images: false,
        takes_audio: false,
        context_tokens: 100_000,
        max_output_tokens: 1_000,
        prices: Prices::default(),
        descriptions: [
            "a local extractor".into(),
            String::new(),
            String::new(),
            String::new(),
        ],
        scores: Vec::new(),
        retires_at: None,
        abilities: Vec::new(),
    };
    put_model_row(vault, pack_model_routing::verbs::MODEL_PUT, &model);
    let provider = Provider {
        name: PROVIDER.into(),
        filler: Name::new(PROVIDER),
        locality: Locality::OnDevice,
        host: None,
        base_path: "/v1".into(),
        login: None,
        codecs: BTreeMap::from([(CallKind::Generate, "openai.chat".into())]),
        requests_a_minute: 0,
        cache: CacheWindows::default(),
        prepaid: false,
        sends_output_cap: false,
        max_output_tokens: 0,
    };
    let offer = Offer {
        name: "offer-dreamer".into(),
        model: MODEL_ID.into(),
        provider: PROVIDER.into(),
        wire_model: "dreamer-model".into(),
        kinds: vec![CallKind::Generate],
        paid: PaidBy::Free,
    };
    put_model_row(vault, pack_model_routing::verbs::PROVIDER_PUT, &provider);
    put_model_row(vault, pack_model_routing::verbs::OFFER_PUT, &offer);
    put_model_row(
        vault,
        pack_model_routing::verbs::SEASON_PUT,
        &Season {
            name: "latest".into(),
            roles: BTreeMap::from([("extraction".into(), vec!["offer-dreamer".into()])]),
            replaced: None,
        },
    );
    let _: RowsChanged = vault.owner(Name::new("model.here.report"), &(), home());
}

fn version_of(vault: &mut Vault, key: &RowKey) -> Id {
    let version = vault
        .stored_rows()
        .into_iter()
        .find(|(k, _)| k == key)
        .expect("stored row")
        .1
        .version();
    vault.reopen();
    version
}

fn put_entity_note_with_origin(
    vault: &mut Vault,
    label: &str,
    text: &str,
    private: bool,
    fields: &[(&str, &str)],
    origin: Option<&str>,
) -> SourceAt {
    let key: RowKey = vault.owner(
        NOTES_PUT,
        &PutEntityNote {
            private,
            label: label.into(),
            text: text.into(),
            fields: fields
                .iter()
                .map(|(k, v)| ((*k).to_string(), (*v).to_string()))
                .collect(),
            level: level::PRIVATE,
            origin: origin.map(str::to_string),
        },
        home(),
    );
    assert_eq!(key.table, TABLE_ENTITY);
    let version = version_of(vault, &key);
    SourceAt { key, version }
}

fn put_entity_note(
    vault: &mut Vault,
    label: &str,
    text: &str,
    private: bool,
    fields: &[(&str, &str)],
) -> SourceAt {
    put_entity_note_with_origin(vault, label, text, private, fields, None)
}

fn requests(vault: &mut Vault) -> usize {
    let n = vault
        .stored_rows()
        .into_iter()
        .filter(|(k, _)| k.table == CALLS)
        .count();
    vault.reopen();
    n
}

#[test]
fn real_entity_note_document_is_owed_and_extracted() {
    let mut vault = build_vault(true, false, false);

    let eligible = put_entity_note(
        &mut vault,
        "Marsh Log",
        WORDS,
        false,
        &[("kind", "observation")],
    );
    let private_kind = put_entity_note(
        &mut vault,
        "Private",
        WORDS,
        true,
        &[("kind", "observation")],
    );
    let writer_only = put_entity_note(
        &mut vault,
        "Writer Only",
        WORDS,
        false,
        &[("kind", "observation"), ("level", "writer_only")],
    );
    let disabled = put_entity_note(
        &mut vault,
        "Disabled",
        WORDS,
        false,
        &[("kind", "observation"), ("extraction", "disabled")],
    );
    let private_only = put_entity_note(
        &mut vault,
        "Private Policy",
        WORDS,
        false,
        &[("kind", "observation"), ("extraction", "private_only")],
    );
    let diary = put_entity_note(
        &mut vault,
        "Diary Entry",
        WORDS,
        false,
        &[("kind", "diary")],
    );

    vault.ticks(4);

    let page: OwedPage = vault.owner(
        verbs::OWED_PAGE,
        &OwedPageAsked {
            state: None,
            after: None,
            limit: 0,
        },
        home(),
    );
    assert_eq!(
        page.spans.len(),
        1,
        "only the eligible TABLE_ENTITY note should be owed: {page:?}"
    );
    assert_eq!(page.spans[0].source, eligible);
    assert_eq!(page.spans[0].state, OwedState::Owed);

    let found: CandidatesFound = vault.owner(
        verbs::CANDIDATES,
        &CandidatesAsked {
            sources: vec![
                eligible.clone(),
                private_kind.clone(),
                writer_only.clone(),
                disabled.clone(),
                private_only.clone(),
                diary.clone(),
            ],
        },
        home(),
    );
    assert_eq!(found.candidates.len(), 1, "{found:?}");
    assert_eq!(found.candidates[0].source, eligible);
    assert_eq!(found.candidates[0].text_row, eligible.key);
    assert_eq!(found.candidates[0].predicate, "fact.moved");
    assert_eq!(found.candidates[0].value, "the heron survey");

    let unread: BTreeMap<RowKey, UnreadWhy> = found
        .unread
        .into_iter()
        .map(|u| (u.source.key, u.why))
        .collect();
    for excluded in [
        &private_kind,
        &writer_only,
        &disabled,
        &private_only,
        &diary,
    ] {
        assert_eq!(
            unread.get(&excluded.key),
            Some(&UnreadWhy::NotEligible),
            "excluded note {:?} must not be extracted: {unread:?}",
            excluded.key
        );
    }

    let marked: SpansChanged = vault.owner(
        verbs::OWED_DONE,
        &SpansNamed {
            spans: vec![eligible.clone()],
        },
        home(),
    );
    assert_eq!(marked.changed, 1);
    let after: OwedPage = vault.owner(
        verbs::OWED_PAGE,
        &OwedPageAsked {
            state: None,
            after: None,
            limit: 0,
        },
        home(),
    );
    assert_eq!(after.spans[0].state, OwedState::Read);
}

#[test]
fn live_room_turn_messages_heard_by_sweep_produce_owed_row() {
    let mut vault = build_vault(false, true, false);
    let room = vault.make_room(home(), &[]);
    let posted: Posted = vault.owner_at(
        pack_talk::verbs::TURN_POST,
        &PostArgs {
            placing: TurnPlacing {
                room,
                thread: None,
                head: None,
                answers: None,
                addressed: Vec::new(),
                once_for: None,
                continues: None,
                regenerates: None,
                started_session: None,
            },
            parts: vec![PartArgs {
                text: WORDS.into(),
                quote: None,
            }],
            end: End::Complete,
            level: Some(level::PRIVATE),
        },
        home(),
    );
    assert_eq!(posted.messages.len(), 1);
    let t_key = pack_talk::kept_forms::turn_row_key(room, posted.turn);
    let m_key = pack_talk::kept_forms::message_row_key(room, posted.turn, posted.messages[0]);

    // Confirm pack-talk stored empty text on memory.turn and placed the words in memory.message.
    let stored = vault.stored_rows();
    let turn_row = stored
        .iter()
        .find(|(k, _)| k == &t_key)
        .expect("turn row")
        .1
        .clone();
    let turn_body: TurnBody = turn_row.read_in_form().expect("turn body");
    assert!(
        turn_body.text.is_empty(),
        "live room turn keeps words in memory.message"
    );
    vault.reopen();

    vault.ticks(4);

    let page: OwedPage = vault.owner(
        verbs::OWED_PAGE,
        &OwedPageAsked {
            state: None,
            after: None,
            limit: 0,
        },
        home(),
    );
    assert_eq!(
        page.spans.len(),
        1,
        "extract.sweep must score live room turn from heard memory.message: {page:?}"
    );
    assert_eq!(page.spans[0].source.key, t_key);
    assert_eq!(page.spans[0].state, OwedState::Owed);

    let tie_present = vault
        .stored_rows()
        .into_iter()
        .any(|(k, _)| k == RowKey::new(kinds::TURN_OF, m_key.key.clone()));
    vault.reopen();
    assert!(
        tie_present,
        "extract.turn_of tie row must link live room message to its turn"
    );

    let found: CandidatesFound = vault.owner(
        verbs::CANDIDATES,
        &CandidatesAsked {
            sources: vec![page.spans[0].source.clone()],
        },
        home(),
    );
    assert_eq!(found.candidates.len(), 1, "{found:?}");
    assert_eq!(found.candidates[0].source.key, t_key);
    assert_eq!(found.candidates[0].text_row, m_key);
    assert_eq!(found.candidates[0].predicate, "fact.moved");

    let marked: SpansChanged = vault.owner(
        verbs::OWED_DONE,
        &SpansNamed {
            spans: vec![page.spans[0].source.clone()],
        },
        home(),
    );
    assert_eq!(marked.changed, 1);
}

#[test]
fn extract_candidates_waits_on_held_model_reading() {
    let mut vault = build_vault(true, false, true);
    let member = vault.let_in("member-a", Some(home()));
    let source = put_entity_note(
        &mut vault,
        "Held Note",
        WORDS,
        false,
        &[("kind", "observation")],
    );

    let answer = vault.call_as(
        &member.key,
        verbs::CANDIDATES,
        &CandidatesAsked {
            sources: vec![source],
        },
        home(),
    );
    let CallAnswer::Held {
        receipt: waiting, ..
    } = answer
    else {
        panic!(
            "extract.candidates must wait on held model reading instead of returning NotRead: {answer:?}"
        );
    };
    assert!(
        !vault.open_asks().is_empty(),
        "held model reading must leave an open ask"
    );
    assert_eq!(
        requests(&mut vault),
        0,
        "filler must not run before approval"
    );

    let mut receipts = Vec::new();
    while !vault.open_asks().is_empty() {
        let (batch, _) = vault.confirm_every_open_ask();
        receipts.extend(batch);
    }
    let finished = receipts.iter().find(|r| {
        r.call == waiting.call
            && r.verb == verbs::CANDIDATES
            && r.end == ReceiptEnd::Applied
            && r.word == Some(words::READ)
    });
    assert!(
        finished.is_some(),
        "awaited extract.candidates must resume and finish with extract.read: {receipts:?}"
    );
    assert_eq!(requests(&mut vault), 1, "awaited model reading ran once");
}

#[test]
fn extract_hold_multi_source_held_batch_keeps_completed_and_skips_extra_calls() {
    use pack_claim_extraction::forms::{Unread, UnreadWhy};
    use pack_claim_extraction::theirs;
    use pack_model_routing::forms::{CallAnswered, ServedBy};
    use proofs_host::{models::encode, openings::overlaid};
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::{Arc, Mutex};

    // Part A: real Gate `[s1, s2]` against an awaiting/holding model. Confirming `s1`'s hold
    // replays `extract.candidates`, returns `s1`'s candidate intact (not `NotRead`), and marks
    // `s2` as `UnreadWhy::NotRead` without starting a wasted/orphaned second model call.
    let captured: Arc<Mutex<Vec<CandidatesFound>>> = Arc::new(Mutex::new(Vec::new()));
    let captured_in = captured.clone();
    let (filler_decl, filler_body) = extractor_provider(true);
    let (notes_decl, notes_body) = entity_notes_pack();
    let extract_body = overlaid(
        &declaration(),
        pack_claim_extraction::body(),
        move |inner, name, cx, view, input, core| {
            if name != &verbs::CANDIDATES {
                return None;
            }
            let res = inner.call(name, cx, view, input, core);
            if let Ok(answer) = &res
                && answer.waits_on.is_none()
            {
                let found: CandidatesFound =
                    postcard::from_bytes(&answer.output).expect("candidates found");
                captured_in.lock().unwrap().push(found);
            }
            Some(res)
        },
    );
    let build = Build::default()
        .with_pack(
            pack_model_routing::declaration(),
            pack_model_routing::body(),
        )
        .with_pack(filler_decl.clone(), filler_body)
        .with_pack(notes_decl.clone(), notes_body)
        .with_pack(declaration(), extract_body);
    let mut vault = Vault::open(build);
    for decl in [
        pack_model_routing::declaration(),
        filler_decl,
        notes_decl,
        declaration(),
    ] {
        vault.install(&decl);
    }
    configure_extractor_models(&mut vault);

    let member = vault.let_in("member-batch-a", Some(home()));
    let s1 = put_entity_note(
        &mut vault,
        "Batch 1",
        WORDS,
        false,
        &[("kind", "observation")],
    );
    let s2 = put_entity_note(
        &mut vault,
        "Batch 2",
        WORDS,
        false,
        &[("kind", "observation")],
    );

    let answer = vault.call_as(
        &member.key,
        verbs::CANDIDATES,
        &CandidatesAsked {
            sources: vec![s1.clone(), s2.clone()],
        },
        home(),
    );
    let CallAnswer::Held {
        receipt: waiting, ..
    } = answer
    else {
        panic!("first held source must keep extract.candidates waiting: {answer:?}");
    };
    assert!(!vault.open_asks().is_empty());
    assert_eq!(requests(&mut vault), 0);

    let mut receipts = Vec::new();
    while !vault.open_asks().is_empty() {
        let (batch, refusals) = vault.confirm_every_open_ask();
        assert!(refusals.is_empty(), "{refusals:?}");
        receipts.extend(batch);
    }
    assert!(
        receipts.iter().any(|r| {
            r.call == waiting.call
                && r.verb == verbs::CANDIDATES
                && r.end == ReceiptEnd::Applied
                && r.word == Some(words::READ)
        }),
        "resumed multi-source extract.candidates must apply with extract.read: {receipts:?}"
    );
    assert_eq!(
        requests(&mut vault),
        1,
        "resumed batch must not start a wasted second model call for s2"
    );
    assert!(vault.open_asks().is_empty(), "no orphaned open asks");
    let answers = captured.lock().unwrap();
    assert_eq!(answers.len(), 1, "{answers:?}");
    assert_eq!(answers[0].candidates.len(), 1, "{answers:?}");
    assert_eq!(answers[0].candidates[0].source, s1);
    assert_eq!(answers[0].candidates[0].predicate, "fact.moved");
    assert_eq!(
        answers[0].unread,
        vec![Unread {
            source: s2,
            why: UnreadWhy::NotRead,
        }]
    );

    // Part B: `[n1, n2, n3]` where `n1` completes immediately and `n2` holds. `n1`'s candidate
    // is returned intact, `n2` and `n3` are reported `NotRead`, and `n3` is never started.
    let model_calls = Arc::new(AtomicUsize::new(0));
    let model_calls_in = model_calls.clone();
    let (filler_decl, filler_body) = extractor_provider(true);
    let (notes_decl, notes_body) = entity_notes_pack();
    let routing_decl = pack_model_routing::declaration();
    let routing_body = overlaid(
        &routing_decl,
        pack_model_routing::body(),
        move |_, verb, cx, _, _, _| {
            if verb != &theirs::MODEL_GENERATE {
                return None;
            }
            let n = model_calls_in.fetch_add(1, Ordering::SeqCst) + 1;
            if n == 1 {
                let answered = CallAnswered {
                    parts: vec![Part::Text {
                        text: REPLY.into(),
                        signature: None,
                    }],
                    finish: Finish::Stop,
                    usage: None,
                    served: ServedBy {
                        offer: "offer-dreamer".into(),
                        model: MODEL_ID.into(),
                        locality: Locality::OnDevice,
                        passed_over: Vec::new(),
                        cost: None,
                        attempt: cx.act,
                        model_answered: None,
                    },
                    partial: None,
                };
                return Some(Ok(Answer {
                    output: encode(&answered),
                    ..Answer::default()
                }));
            }
            None
        },
    );
    let build = Build::default()
        .with_pack(routing_decl.clone(), routing_body)
        .with_pack(filler_decl.clone(), filler_body)
        .with_pack(notes_decl.clone(), notes_body)
        .with_pack(declaration(), pack_claim_extraction::body());
    let mut vault = Vault::open(build);
    for decl in [routing_decl, filler_decl, notes_decl, declaration()] {
        vault.install(&decl);
    }
    configure_extractor_models(&mut vault);

    let member = vault.let_in("member-batch-b", Some(home()));
    let n1 = put_entity_note(&mut vault, "N1", WORDS, false, &[("kind", "observation")]);
    let n2 = put_entity_note(&mut vault, "N2", WORDS, false, &[("kind", "observation")]);
    let n3 = put_entity_note(&mut vault, "N3", WORDS, false, &[("kind", "observation")]);

    let answer = vault.call_as(
        &member.key,
        verbs::CANDIDATES,
        &CandidatesAsked {
            sources: vec![n1.clone(), n2.clone(), n3.clone()],
        },
        home(),
    );
    let CallAnswer::Done { output, receipt } = answer else {
        panic!("must return completed n1 instead of waiting on held n2: {answer:?}");
    };
    assert_eq!(receipt.word, Some(words::READ));
    let found: CandidatesFound = postcard::from_bytes(&output).expect("candidates found");
    assert_eq!(found.candidates.len(), 1, "{found:?}");
    assert_eq!(found.candidates[0].source, n1);
    assert_eq!(found.candidates[0].predicate, "fact.moved");
    assert_eq!(
        found.unread,
        vec![
            Unread {
                source: n2,
                why: UnreadWhy::NotRead,
            },
            Unread {
                source: n3,
                why: UnreadWhy::NotRead,
            },
        ]
    );
    assert_eq!(
        model_calls.load(Ordering::SeqCst),
        2,
        "n3 must never start after n2 is held"
    );
}

#[test]
fn extract_hold_owed_note_policy_transition_deletes_stale_owed_row() {
    let mut vault = build_vault(true, false, false);
    let origin = Some("policy-transition-note");
    let page = |vault: &mut Vault| -> OwedPage {
        vault.owner(
            verbs::OWED_PAGE,
            &OwedPageAsked {
                state: None,
                after: None,
                limit: 0,
            },
            home(),
        )
    };
    let owed_row_count = |vault: &mut Vault| -> usize {
        let count = vault
            .stored_rows()
            .into_iter()
            .filter(|(k, _)| k.table == kinds::OWED)
            .count();
        vault.reopen();
        count
    };

    let initial = put_entity_note_with_origin(
        &mut vault,
        "Transition Note",
        WORDS,
        false,
        &[("kind", "observation")],
        origin,
    );
    vault.ticks(4);
    let listed = page(&mut vault);
    assert_eq!(listed.spans.len(), 1, "{listed:?}");
    assert_eq!(listed.spans[0].source, initial);
    assert_eq!(listed.spans[0].state, OwedState::Owed);

    type PolicyFields<'a> = &'a [(&'a str, &'a str)];
    let transitions: [(PolicyFields<'_>, PolicyFields<'_>); 4] = [
        (
            &[("kind", "observation"), ("level", "writer_only")],
            &[("kind", "observation")],
        ),
        (
            &[("kind", "observation"), ("extraction", "disabled")],
            &[("kind", "observation")],
        ),
        (
            &[("kind", "observation"), ("extraction", "private_only")],
            &[("kind", "observation")],
        ),
        (
            &[("kind", "diary")],
            &[("kind", "diary"), ("extraction", "enabled")],
        ),
    ];

    for (excluded_fields, reenabled_fields) in transitions {
        let excluded = put_entity_note_with_origin(
            &mut vault,
            "Transition Note",
            WORDS,
            false,
            excluded_fields,
            origin,
        );
        assert_eq!(excluded.key, initial.key);
        vault.ticks(4);

        let after_exclude = page(&mut vault);
        assert!(
            after_exclude.spans.is_empty(),
            "stale owed row must be deleted for excluded fields {excluded_fields:?}: {after_exclude:?}"
        );
        assert_eq!(
            owed_row_count(&mut vault),
            0,
            "no stale extract.owed row may remain in storage for {excluded_fields:?}"
        );

        let found: CandidatesFound = vault.owner(
            verbs::CANDIDATES,
            &CandidatesAsked {
                sources: vec![excluded.clone()],
            },
            home(),
        );
        assert!(found.candidates.is_empty(), "{found:?}");
        assert_eq!(found.unread.len(), 1);
        assert_eq!(found.unread[0].why, UnreadWhy::NotEligible);

        let reenabled = put_entity_note_with_origin(
            &mut vault,
            "Transition Note",
            WORDS,
            false,
            reenabled_fields,
            origin,
        );
        assert_eq!(reenabled.key, initial.key);
        assert_ne!(reenabled.version, excluded.version);
        vault.ticks(4);

        let after_reenable = page(&mut vault);
        assert_eq!(
            after_reenable.spans.len(),
            1,
            "re-enabled note must be re-scored cleanly for {reenabled_fields:?}: {after_reenable:?}"
        );
        assert_eq!(after_reenable.spans[0].source, reenabled);
        assert_eq!(after_reenable.spans[0].state, OwedState::Owed);
    }
}

#[test]
fn extract_hold_settle_read_pins_owed_span_and_refuses_later_message_or_edit() {
    use core_pack_api::rows::conversation::{
        ConversationBody, ConversationId, MessageBody, MessageId, PORT_CONVERSATION_KEEPER,
        SessionBody, SessionId, TABLE_CONVERSATION, TABLE_MESSAGE, TABLE_SESSION, TABLE_TURN,
        TurnId, conversation_key, message_key, session_key, turn_key,
    };
    use core_pack_api::rows::memory::TABLE_CLAIM;
    use core_pack_api::rows::store::Expected;
    use pack_claim_extraction::forms::{
        ByteSpan, Candidate, Cited, ItemOutcome, ItemSettled, MadeFrom, SettleAsked, Settled,
        Speaker, Subject,
    };
    use pack_claim_extraction::theirs;
    use proofs_host::{Steered, Steps, calling_pack, decode, models::encode, openings::overlaid};

    let mut vault = build_vault(true, false, false);
    vault.never_ask_for_reversible_work();

    // Install a conversation keeper stand-in so we can write turns and append later messages.
    let (mut keeper, keeper_caller) = calling_pack::calling_any([]);
    keeper.ports_filled.push(PORT_CONVERSATION_KEEPER);
    let steps = Steps::default();
    let keeper_body = Steered::pinned(keeper.pin(), keeper_caller, steps.clone());

    // Install a mock `consolidate.settle` pack that marks every candidate `Supported` so Gate
    // fires `extract.read_after_settle` with `extract`'s own view and queues `SETTLE_READ_WORK`.
    let mut settler_decl = Declaration::new(Name::new("consolidate"), Version::new(0, 1, 0));
    settler_decl.body = BodyForm::Compiled;
    let effect = Name::new("consolidate.belief");
    settler_decl.effects.push(EffectDecl {
        name: effect.clone(),
        guarded: false,
    });
    settler_decl.verbs.push(VerbDecl::write(
        theirs::CONSOLIDATE_SETTLE,
        Name::new("consolidate.form.settle_asked"),
        Name::new("consolidate.form.settled"),
        REVERSIBLE_WORK,
        Undo::Unstated,
        &[effect],
    ));
    let (_, settler_caller) = calling_pack::calling_any([]);
    let settler_body = overlaid(&settler_decl, settler_caller, |_, _, _, _, input, _| {
        let frame: ActInput = decode(input);
        let asked: SettleAsked = decode(&frame.args);
        let head = RowKey::by_id(TABLE_CLAIM, Id::of(TEST_PURPOSE, &[b"settled-head"]));
        let items = (0..asked.candidates.len())
            .map(|i| ItemSettled {
                candidate: i as u32,
                outcome: ItemOutcome::Supported { head: head.clone() },
            })
            .collect();
        Some(Ok(Answer {
            output: encode(&Settled { round: None, items }),
            ..Answer::default()
        }))
    });

    vault.build = vault
        .build
        .clone()
        .with_pack(keeper.clone(), keeper_body)
        .with_pack(settler_decl.clone(), settler_body);
    vault.reopen();
    vault.install(&keeper);
    vault.install(&settler_decl);

    let page = |vault: &mut Vault| -> OwedPage {
        vault.owner(
            verbs::OWED_PAGE,
            &OwedPageAsked {
                state: None,
                after: None,
                limit: 0,
            },
            home(),
        )
    };
    let span_of = |vault: &mut Vault, key: &RowKey| {
        page(vault)
            .spans
            .into_iter()
            .find(|s| &s.source.key == key)
            .expect("standing owed span")
    };
    let make_candidate = |source: SourceAt, text: SourceAt| {
        let quote = ByteSpan { start: 0, end: 29 };
        Candidate {
            source,
            place: home(),
            text_row: text.key.clone(),
            passage: quote,
            quote,
            whitespace_folded: false,
            subject: Subject::Named {
                kind: "person".into(),
                name: "Ingrid".into(),
            },
            predicate: "fact.moved".into(),
            value: "the heron survey".into(),
            confidence: 900,
            speaker: Speaker::Person,
            imported: false,
            made_from: MadeFrom::Model,
            hints: Vec::new(),
            evidence: vec![Cited {
                text,
                quote,
                whitespace_folded: false,
            }],
            witnesses: Vec::new(),
        }
    };

    // 0. Unchanged settled note transitions cleanly to `OwedState::Read`.
    let unchanged = put_entity_note_with_origin(
        &mut vault,
        "Unchanged Note",
        WORDS,
        false,
        &[("kind", "observation")],
        Some("settle-unchanged"),
    );
    vault.ticks(4);
    assert_eq!(span_of(&mut vault, &unchanged.key).state, OwedState::Owed);
    let _: Settled = vault.owner(
        theirs::CONSOLIDATE_SETTLE,
        &SettleAsked {
            candidates: vec![make_candidate(unchanged.clone(), unchanged.clone())],
        },
        home(),
    );
    let (receipts, refusals) = vault.ticks_and_refusals(8);
    assert!(refusals.is_empty(), "{refusals:?}");
    assert!(
        receipts
            .iter()
            .any(|r| r.verb == verbs::SETTLE_READ_WORK && r.end == ReceiptEnd::Applied),
        "{receipts:?}"
    );
    assert_eq!(span_of(&mut vault, &unchanged.key).state, OwedState::Read);

    // (a) Settled note edited v1 -> v2 AFTER settle (before SETTLE_READ_WORK runs) keeps its v2
    // owed row `OwedState::Owed`, while SETTLE_READ_WORK finishes cleanly as a terminal no-op.
    let edited_v1 = put_entity_note_with_origin(
        &mut vault,
        "Edited Note",
        WORDS,
        false,
        &[("kind", "observation")],
        Some("settle-edited"),
    );
    vault.ticks(4);
    assert_eq!(span_of(&mut vault, &edited_v1.key).state, OwedState::Owed);
    let _: Settled = vault.owner(
        theirs::CONSOLIDATE_SETTLE,
        &SettleAsked {
            candidates: vec![make_candidate(edited_v1.clone(), edited_v1.clone())],
        },
        home(),
    );
    // Edit before ticks run SETTLE_READ_WORK.
    let edited_v2 = put_entity_note_with_origin(
        &mut vault,
        "Edited Note v2",
        "Ingrid moved the heron survey to Wednesday because the rain held.",
        false,
        &[("kind", "observation"), ("rev", "2")],
        Some("settle-edited"),
    );
    assert_eq!(edited_v2.key, edited_v1.key);
    assert_ne!(edited_v2.version, edited_v1.version);

    let (receipts, refusals) = vault.ticks_and_refusals(8);
    assert!(refusals.is_empty(), "{refusals:?}");
    assert!(
        receipts
            .iter()
            .any(|r| r.verb == verbs::SETTLE_READ_WORK && r.end == ReceiptEnd::Applied),
        "moved span work item must finish cleanly as terminal no-op: {receipts:?}"
    );
    let after_edit = span_of(&mut vault, &edited_v2.key);
    assert_eq!(after_edit.source, edited_v2);
    assert_eq!(
        after_edit.state,
        OwedState::Owed,
        "v2 edited after settle must stay Owed: {after_edit:?}"
    );

    // Prepare a conversation + session for live turns with later messages.
    let person = vault.owner_person().0;
    let conversation = ConversationId::of(&[b"settle-turn-conv"]);
    let session = SessionId::of(&[b"settle-turn-sess"]);
    steps.next(calling_pack::CALL, move |call| {
        let at = call.cx.at;
        let thread = ConversationBody {
            person,
            at,
            level: level::PUBLIC,
            within: None,
            kept: Vec::new(),
        };
        let opened = SessionBody {
            conversation,
            at,
            anchor: None,
            seated: None,
            level: level::PUBLIC,
            kept: Vec::new(),
        };
        let root = conversation_key(conversation);
        let start = session_key(conversation, session);
        let batch = Batch::new()
            .expect(root.clone(), Expected::Absent)
            .put(Draft::in_form(root, TABLE_CONVERSATION, home(), &thread).unwrap())
            .expect(start.clone(), Expected::Absent)
            .put(Draft::in_form(start, TABLE_SESSION, home(), &opened).unwrap());
        Ok(Answer {
            batch,
            ..Answer::default()
        })
    });
    let _: () = vault.done_by(None, calling_pack::CALL, &(), home());

    let write_turn_m1 = |vault: &mut Vault, turn_tag: &[u8], msg_tag: &[u8], text: &str| {
        let turn = TurnId::of(&[turn_tag]);
        let msg = MessageId::of(&[msg_tag]);
        let text = text.to_string();
        steps.next(calling_pack::CALL, move |call| {
            let turn_body = TurnBody {
                conversation,
                session,
                author: person,
                at: call.cx.at,
                follows: None,
                thread: None,
                text: String::new(),
                level: level::PUBLIC,
                kept: Vec::new(),
            };
            let msg_body = MessageBody {
                conversation,
                turn,
                order: 0,
                text,
                level: level::PUBLIC,
                kept: Vec::new(),
            };
            let t_key = turn_key(conversation, turn);
            let m_key = message_key(conversation, turn, msg);
            let batch = Batch::new()
                .expect(t_key.clone(), Expected::Absent)
                .put(Draft::in_form(t_key, TABLE_TURN, home(), &turn_body).unwrap())
                .expect(m_key.clone(), Expected::Absent)
                .put(Draft::in_form(m_key, TABLE_MESSAGE, home(), &msg_body).unwrap());
            Ok(Answer {
                batch,
                ..Answer::default()
            })
        });
        let _: () = vault.done_by(None, calling_pack::CALL, &(), home());
        (
            turn,
            turn_key(conversation, turn),
            message_key(conversation, turn, msg),
        )
    };
    let append_message =
        |vault: &mut Vault, turn: TurnId, msg_tag: &[u8], order: u32, text: &str| {
            let msg = MessageId::of(&[msg_tag]);
            let text = text.to_string();
            steps.next(calling_pack::CALL, move |_| {
                let msg_body = MessageBody {
                    conversation,
                    turn,
                    order,
                    text,
                    level: level::PUBLIC,
                    kept: Vec::new(),
                };
                let m_key = message_key(conversation, turn, msg);
                let batch = Batch::new()
                    .expect(m_key.clone(), Expected::Absent)
                    .put(Draft::in_form(m_key, TABLE_MESSAGE, home(), &msg_body).unwrap());
                Ok(Answer {
                    batch,
                    ..Answer::default()
                })
            });
            let _: () = vault.done_by(None, calling_pack::CALL, &(), home());
        };

    // (b1) Turn where a later message lands AFTER extraction and BEFORE settle: the standing
    // owed row covers [M1, M2], so settling a candidate citing only M1 leaves it `OwedState::Owed`.
    let (t1, t1_key, t1_m1_key) = write_turn_m1(&mut vault, b"turn-before-settle", b"m1-a", WORDS);
    vault.ticks(4);
    let t1_span_m1 = span_of(&mut vault, &t1_key);
    assert_eq!(t1_span_m1.state, OwedState::Owed);
    let t1_m1 = SourceAt {
        version: version_of(&mut vault, &t1_m1_key),
        key: t1_m1_key,
    };
    append_message(
        &mut vault,
        t1,
        b"m2-a",
        1,
        "Sven also added a second message about the flood gauge.",
    );
    vault.ticks(4);
    let t1_span_m1_m2 = span_of(&mut vault, &t1_key);
    assert_ne!(t1_span_m1_m2.row, t1_span_m1.row);
    assert_eq!(t1_span_m1_m2.state, OwedState::Owed);

    let _: Settled = vault.owner(
        theirs::CONSOLIDATE_SETTLE,
        &SettleAsked {
            candidates: vec![make_candidate(t1_span_m1.source.clone(), t1_m1)],
        },
        home(),
    );
    let (receipts, refusals) = vault.ticks_and_refusals(8);
    assert!(refusals.is_empty(), "{refusals:?}");
    assert!(
        !receipts.iter().any(|r| r.verb == verbs::SETTLE_READ_WORK),
        "uncovered message must prevent SETTLE_READ_WORK enqueue: {receipts:?}"
    );
    assert_eq!(
        span_of(&mut vault, &t1_key).state,
        OwedState::Owed,
        "turn with unread pre-settle message must stay Owed"
    );

    // (b2) Turn where a later message lands AFTER settle and BEFORE SETTLE_READ_WORK runs:
    // the pinned owed key is for [M1], so the new [M1, M2] owed row stays `OwedState::Owed`.
    let (t2, t2_key, t2_m1_key) = write_turn_m1(&mut vault, b"turn-after-settle", b"m1-b", WORDS);
    vault.ticks(4);
    let t2_span_m1 = span_of(&mut vault, &t2_key);
    assert_eq!(t2_span_m1.state, OwedState::Owed);
    let t2_m1 = SourceAt {
        version: version_of(&mut vault, &t2_m1_key),
        key: t2_m1_key,
    };
    let _: Settled = vault.owner(
        theirs::CONSOLIDATE_SETTLE,
        &SettleAsked {
            candidates: vec![make_candidate(t2_span_m1.source.clone(), t2_m1)],
        },
        home(),
    );
    // Append M2 before ticks run SETTLE_READ_WORK.
    append_message(
        &mut vault,
        t2,
        b"m2-b",
        1,
        "Sven reported a fresh measurement after settlement.",
    );
    let (receipts, refusals) = vault.ticks_and_refusals(8);
    assert!(refusals.is_empty(), "{refusals:?}");
    assert!(
        receipts
            .iter()
            .any(|r| r.verb == verbs::SETTLE_READ_WORK && r.end == ReceiptEnd::Applied),
        "{receipts:?}"
    );
    let t2_after = span_of(&mut vault, &t2_key);
    assert_ne!(t2_after.row, t2_span_m1.row);
    assert_eq!(
        t2_after.state,
        OwedState::Owed,
        "turn with post-settle later message must stay Owed: {t2_after:?}"
    );

    // (b3) Unchanged single-message turn whose M1 was fully covered still transitions to `Read`.
    let (_, t3_key, t3_m1_key) = write_turn_m1(&mut vault, b"turn-unchanged", b"m1-c", WORDS);
    vault.ticks(4);
    let t3_span = span_of(&mut vault, &t3_key);
    assert_eq!(t3_span.state, OwedState::Owed);
    let t3_m1 = SourceAt {
        version: version_of(&mut vault, &t3_m1_key),
        key: t3_m1_key,
    };
    let _: Settled = vault.owner(
        theirs::CONSOLIDATE_SETTLE,
        &SettleAsked {
            candidates: vec![make_candidate(t3_span.source, t3_m1)],
        },
        home(),
    );
    let (receipts, refusals) = vault.ticks_and_refusals(8);
    assert!(refusals.is_empty(), "{refusals:?}");
    assert!(
        receipts
            .iter()
            .any(|r| r.verb == verbs::SETTLE_READ_WORK && r.end == ReceiptEnd::Applied),
        "{receipts:?}"
    );
    assert_eq!(span_of(&mut vault, &t3_key).state, OwedState::Read);
}
