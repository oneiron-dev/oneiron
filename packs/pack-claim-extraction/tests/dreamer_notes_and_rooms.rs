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
        let mut origin = b"act/".to_vec();
        origin.extend_from_slice(&cx.act.to_stored());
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
    put_model_row(&mut vault, pack_model_routing::verbs::MODEL_PUT, &model);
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
    put_model_row(
        &mut vault,
        pack_model_routing::verbs::PROVIDER_PUT,
        &provider,
    );
    put_model_row(&mut vault, pack_model_routing::verbs::OFFER_PUT, &offer);
    put_model_row(
        &mut vault,
        pack_model_routing::verbs::SEASON_PUT,
        &Season {
            name: "latest".into(),
            roles: BTreeMap::from([("extraction".into(), vec!["offer-dreamer".into()])]),
            replaced: None,
        },
    );
    let _: RowsChanged = vault.owner(Name::new("model.here.report"), &(), home());
    vault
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

fn put_entity_note(
    vault: &mut Vault,
    label: &str,
    text: &str,
    private: bool,
    fields: &[(&str, &str)],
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
        },
        home(),
    );
    assert_eq!(key.table, TABLE_ENTITY);
    let version = version_of(vault, &key);
    SourceAt { key, version }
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
