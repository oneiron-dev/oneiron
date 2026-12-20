//! Objective 20 integration tests for `pack-persona`: verifies all 21 `persona.owner_open.*`
//! risky keys, the full 7-step public matrix over the real Gate via `proofs-host`, boundary
//! invariants, authoritative read-back via `version_made_by_owner_access`, and reopen-after-revoke.

use core_gate::core_body::part_a::memory::{self as memory_verbs, PutRecordInput};
use core_gate::core_body::part_a::setting as setting_verbs;
use core_gate::core_body::part_b::grant as grant_verbs;
use core_gate::types::{CallAnswer, Receipt};
use core_grant::fold::{Give, TakeBack};
use core_grant::judge::setting_key_power;
use core_grant::{GrantId, GrantKind, Reach};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::checkin::classes::REVERSIBLE_WORK;
use core_pack_api::decls::grant::powers::{GIVE, READ};
use core_pack_api::decls::grant::roles::MEMBER;
use core_pack_api::decls::grant::{Holder, owner_open_key, owner_open_setting_basis};
use core_pack_api::decls::setting::{CompareRule, PlaceKind, SetBy, Value, ValueType};
use core_pack_api::rows::memory::{
    ClaimBody, EntityId, NewClaim, NewEntity, RecordBody, RecordId, Source, Stake, TABLE_ENTITY,
    TABLE_RECORD, Writer, WriterClass, claim_key, record_key,
};
use core_pack_api::rows::scope::{Moment, Place, Window, level};
use core_pack_api::rows::store::{Batch, KindDecl, RowKey, View};
use core_pack_api::{
    ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl,
    GrantAsked, HookOutcome, HookPoint, InnerCall, Pin, PlaceFrom, Undo, VerbDecl, Version,
};
use pack_experiment_loop::forms as xp;
use pack_model_routing::forms as mr;
use pack_persona::forms::{
    AnswerCheckArgs, AnswerChecked, Card, CardArgs, CardExportArgs, CardGetArgs, CardPreview,
    CardRow, CardWritten, CaseArgs, CaseRef, CaseWritten, Cases, ClaimState, ExchangeArgs,
    ExchangeWritten, Exchanges, ExchangesArgs, ExchangesWritten, ExpressionChange, ExpressionValue,
    ExpressionWritten, Kit, KitCompileArgs, LeavesTo, OfPerson, ProbeArgs, ProbeWritten, Probes,
    Quote, Register, RulingArgs, RulingWritten, Rulings, SeatAdmitArgs, SeatProposeArgs,
    SeatProposed, SeatThing, SeatWritten, Seats, Signal, StandingBlock, StandingClaimArgs,
    StandingCompileArgs, StandingWritten, TurnListArgs, TurnSeen, Turns, Unadmitted, VerdictRef,
    axes,
};
use pack_persona::{PACK, PersonaBody, body, declaration, expression, keys, kinds, verbs, words};
use pack_source_import::forms::{
    Adapter, Attach, Format, Ran, Read, ReadAnswer, Run, SourceStated, UploadPut, Uploaded,
};
use proofs_host::{Build, LetIn, Vault, decode, done, refused};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

const TEST: Purpose = Purpose::new("persona.owner_key_test");
const WIRE: &str = "wire";
const MODEL_A: &str = "stand-in/a@1";
const MODEL_B: &str = "stand-in/b@1";
const MODEL_C: &str = "stand-in/c@1";
const MODEL_D: &str = "stand-in/d@1";
const MODEL_E: &str = "stand-in/e@1";
const MUST: &str = "zq-must-line: started it detached and said where the log is";
const CASE_TOKEN: &str = "zq-case-token";
const SAID_PREFIX: &str = "zq-quote-token";

const ALL_21_VERBS: [Name; 21] = [
    verbs::EXCHANGE_LIST,
    verbs::CASE_LIST,
    verbs::RULING_LIST,
    verbs::KIT_COMPILE,
    verbs::SEAT_LIST,
    verbs::SEAT_THING,
    verbs::UNADMITTED_LIST,
    verbs::PROBE_LIST,
    verbs::SNAPSHOT_PREVIEW,
    verbs::EXCHANGE_ADD,
    verbs::EXCHANGE_ADD_ALL,
    verbs::CASE_PROPOSE,
    verbs::CASE_ACCEPT,
    verbs::CASE_STRIKE,
    verbs::RULING_ADD,
    verbs::SEAT_PROPOSE,
    verbs::SEAT_ADMIT,
    verbs::PROBE_ADD,
    verbs::ANSWER_CHECK,
    verbs::STANDING_SET,
    verbs::SNAPSHOT_EXPORT,
];

fn home() -> Place {
    Place::whole_world(Id::of(TEST, &[b"world"]))
}

fn framed<T: Serialize>(args: &T, place: Place) -> ActInput {
    ActInput {
        place: Some(place),
        args: postcard::to_allocvec(args).expect("plain data encodes"),
        ..ActInput::default()
    }
}

fn owner_sets(vault: &mut Vault, key: Name, value: Value) {
    let answer = vault.set(None, key, value);
    vault.done_or_confirmed(answer, &setting_verbs::SET);
}

fn give_args(holder: Holder, role: Option<Name>, powers: &[Name], reach: Reach) -> Give {
    Give::new(
        holder,
        role,
        powers.iter().cloned().collect(),
        reach,
        GrantKind::Ordinary,
    )
}

fn give_grant(
    vault: &mut Vault,
    who: LetIn,
    role: Option<Name>,
    powers: &[Name],
    reach: Reach,
) -> GrantId {
    let give = give_args(Holder::person(who.person), role, powers, reach);
    let answer = vault.owner_answer(grant_verbs::GIVE, &give, home());
    let (_, receipt) = done(answer, &grant_verbs::GIVE);
    GrantId::of(&[&receipt.acts[0].0.to_stored()])
}

fn take_back(vault: &mut Vault, grant: GrantId) {
    let answer = vault.owner_answer(grant_verbs::TAKE_BACK, &TakeBack { grant }, home());
    vault.done_or_confirmed(answer, &grant_verbs::TAKE_BACK);
}

fn owner_root_grant(vault: &mut Vault) -> Id {
    let (_, receipt) = done(
        vault.call(
            None,
            verbs::TURN_LIST,
            framed(
                &TurnListArgs {
                    document: RowKey::by_id(TABLE_ENTITY, Id::of(TEST, &[b"probe-root"])),
                },
                home(),
            ),
            home(),
        ),
        &verbs::TURN_LIST,
    );
    assert_eq!(receipt.under.len(), 1);
    receipt.under[0]
}

fn call_verb<T: Serialize>(
    vault: &mut Vault,
    who: Option<LetIn>,
    verb: Name,
    args: &T,
) -> CallAnswer {
    vault.call(who.map(|p| p.key), verb, framed(args, home()), home())
}

fn run_ok<T: Serialize, O: serde::de::DeserializeOwned>(
    vault: &mut Vault,
    who: Option<LetIn>,
    verb: Name,
    args: &T,
) -> (O, Receipt) {
    let answer = call_verb(vault, who, verb.clone(), args);
    match answer {
        CallAnswer::Done { output, receipt } => (decode(&output), receipt),
        CallAnswer::Held { held, .. } => {
            if vault.open_asks().is_empty() {
                vault.tick_after(86_400_001);
            }
            vault.answer_the_ask_of(held);
            let (receipts, refusals) = vault.ticks_and_refusals(8);
            assert!(refusals.is_empty(), "held {verb} refused: {refusals:?}");
            let receipt = receipts
                .into_iter()
                .find(|r| r.verb == verb)
                .unwrap_or_else(|| panic!("no receipt for held {verb}"));
            let output = vault.call(
                who.map(|p| p.key),
                verb.clone(),
                framed(args, home()),
                home(),
            );
            let (bytes, _) = done(output, &verb);
            (decode(&bytes), receipt)
        }
        other => panic!("{verb} failed: {other:?}"),
    }
}

fn run_confirmed_receipt<T: Serialize>(
    vault: &mut Vault,
    who: Option<LetIn>,
    verb: Name,
    args: &T,
) -> Receipt {
    match call_verb(vault, who, verb.clone(), args) {
        CallAnswer::Done { receipt, .. } => receipt,
        CallAnswer::Held { held, .. } => {
            if vault.open_asks().is_empty() {
                vault.tick_after(86_400_001);
            }
            vault.answer_the_ask_of(held);
            let (receipts, refusals) = vault.ticks_and_refusals(8);
            assert!(refusals.is_empty(), "held {verb} refused: {refusals:?}");
            receipts
                .into_iter()
                .find(|r| r.verb == verb)
                .unwrap_or_else(|| panic!("no receipt for held {verb}"))
        }
        other => panic!("{verb} failed: {other:?}"),
    }
}

fn run_export_ok(
    vault: &mut Vault,
    who: Option<LetIn>,
    args: &CardExportArgs,
) -> (RowKey, Receipt) {
    let answer = call_verb(vault, who, verbs::SNAPSHOT_EXPORT, args);
    let receipt = match answer {
        CallAnswer::Done { receipt, .. } => receipt,
        CallAnswer::Held { held, .. } => {
            if vault.open_asks().is_empty() {
                vault.tick_after(86_400_001);
            }
            vault.answer_the_ask_of(held);
            let (receipts, refusals) = vault.ticks_and_refusals(8);
            assert!(
                refusals.is_empty(),
                "held snapshot.export refused: {refusals:?}"
            );
            receipts
                .into_iter()
                .find(|r| r.verb == verbs::SNAPSHOT_EXPORT)
                .expect("receipt for held snapshot.export")
        }
        other => panic!("snapshot.export failed: {other:?}"),
    };
    let card = receipt
        .changed
        .iter()
        .find(|k| k.table == TABLE_RECORD)
        .cloned()
        .expect("snapshot.export wrote a record");
    (card, receipt)
}

fn run_refused<T: Serialize>(
    vault: &mut Vault,
    who: Option<LetIn>,
    verb: Name,
    args: &T,
) -> Refusal {
    match call_verb(vault, who, verb.clone(), args) {
        CallAnswer::Refused { refusal, .. } => refusal,
        CallAnswer::Held { held, .. } => {
            if vault.open_asks().is_empty() {
                vault.tick_after(86_400_001);
            }
            vault.answer_the_ask_of(held);
            let (receipts, refusals) = vault.ticks_and_refusals(8);
            if let Some(r) = refusals.into_iter().next() {
                return r;
            }
            panic!("expected {verb} to refuse after confirm, got receipts: {receipts:?}");
        }
        other => panic!("expected {verb} to refuse, got {other:?}"),
    }
}

fn assert_all_receipts_persisted(vault: &mut Vault, expected: &[Receipt]) {
    vault.close();
    let store = vault.machine.closed_store();
    let snap = store.snapshot();
    for receipt in expected {
        let key = core_gate::commit::receipt_key(&receipt.id);
        let persisted = snap
            .get(&key)
            .expect("stored receipt exists")
            .read_in_form::<Receipt>()
            .expect("receipt decodes");
        assert_eq!(persisted.actor, receipt.actor);
        assert_eq!(persisted.verb, receipt.verb);
        assert_eq!(persisted.under, receipt.under);
    }
    drop(snap);
    drop(store);
    vault.reopen();
}

fn assert_receipt_basis(
    log: &mut Vec<Receipt>,
    receipt: &Receipt,
    expected_actor: Holder,
    verb: &Name,
    expected_tail: Option<Id>,
    disallowed_grant: Option<Id>,
) {
    assert_eq!(receipt.actor, expected_actor, "{verb}: receipt actor");
    assert_eq!(&receipt.verb, verb, "{verb}: receipt verb");
    match expected_tail {
        Some(basis) => {
            assert_eq!(
                receipt.under.last().copied(),
                Some(basis),
                "{verb}: expected opening basis {basis:?} in {:?}",
                receipt.under
            );
        }
        None => {
            if let Some(g) = disallowed_grant {
                assert!(
                    !receipt.under.contains(&g),
                    "{verb}: unexpected grant {g:?} in {:?}",
                    receipt.under
                );
            }
        }
    }
    log.push(receipt.clone());
}

// ---- Nested caller pack (forwards any persona verb through CoreCalls::call_verb) ----

mod nested_caller {
    use super::*;

    pub const PACK_NAME: Name = Name::new("nestpersona");
    pub const CALL: Name = Name::new("nestpersona.call");

    #[derive(Clone, Debug, Serialize, Deserialize)]
    pub struct NestedArgs {
        pub verb: Name,
        pub payload: Vec<u8>,
    }

    #[derive(Clone, Debug, Serialize, Deserialize)]
    pub struct NestedReply {
        pub verb: Name,
        pub done: Option<Vec<u8>>,
        pub refused: Option<Name>,
    }

    pub fn decl() -> Declaration {
        let mut d = Declaration::new(PACK_NAME, Version::new(0, 1, 0));
        d.body = BodyForm::Compiled;
        d.effects = vec![EffectDecl {
            name: Name::new("nestpersona.fx"),
            guarded: false,
        }];
        let mut v = VerbDecl::write(
            CALL,
            Name::new("nestpersona.args"),
            Name::new("nestpersona.reply"),
            REVERSIBLE_WORK,
            Undo::Unstated,
            &[Name::new("nestpersona.fx")],
        );
        v.place = PlaceFrom::Input;
        v.answer_not_kept = true;
        d.verbs = vec![v];
        d.words.error_words = vec![Name::new("nestpersona.bad")];
        let mut powers: BTreeSet<Name> = ALL_21_VERBS.into_iter().collect();
        powers.insert(CALL);
        powers.insert(READ);
        powers.insert(verbs::SNAPSHOT_GET);
        d.grant_asked = GrantAsked { powers };
        d
    }

    pub struct Body(Declaration);

    impl Body {
        pub fn new() -> Self {
            Self(decl())
        }
    }

    impl CompiledBody for Body {
        fn pin(&self) -> Pin {
            self.0.pin()
        }

        fn call(
            &self,
            _name: &Name,
            cx: &ActContext,
            _view: &dyn View,
            input: &[u8],
            core: &dyn CoreCalls,
        ) -> Result<Answer, Refusal> {
            let frame = postcard::from_bytes::<ActInput>(input)
                .map_err(|_| Refusal::new(Name::new("nestpersona.bad"), "bad frame"))?;
            let req: NestedArgs = postcard::from_bytes(&frame.args)
                .map_err(|_| Refusal::new(Name::new("nestpersona.bad"), "bad args"))?;
            let inner_frame = ActInput {
                place: Some(cx.place),
                args: req.payload,
                ..ActInput::default()
            }
            .encode();
            let reply = match core.call_verb(&req.verb, &inner_frame) {
                InnerCall::Done(bytes) => NestedReply {
                    verb: req.verb,
                    done: Some(bytes),
                    refused: None,
                },
                InnerCall::Refused(r) => NestedReply {
                    verb: req.verb,
                    done: None,
                    refused: Some(r.word),
                },
                InnerCall::Held(h) => return Ok(Answer::waiting_on(h)),
                InnerCall::DoneNotAtHand(_) => NestedReply {
                    verb: req.verb,
                    done: Some(Vec::new()),
                    refused: None,
                },
            };
            Ok(Answer {
                output: postcard::to_allocvec(&reply).expect("encodes"),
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
}

fn call_nested_raw(
    vault: &mut Vault,
    who: Option<LetIn>,
    verb: Name,
    payload: Vec<u8>,
) -> nested_caller::NestedReply {
    let req = nested_caller::NestedArgs { verb, payload };
    let (reply, _): (nested_caller::NestedReply, Receipt) =
        run_ok(vault, who, nested_caller::CALL, &req);
    reply
}

fn call_nested<T: Serialize>(
    vault: &mut Vault,
    who: Option<LetIn>,
    verb: Name,
    args: &T,
) -> nested_caller::NestedReply {
    call_nested_raw(
        vault,
        who,
        verb,
        postcard::to_allocvec(args).expect("encodes"),
    )
}

// ---- Stand-in model wire for real seat campaign verification (seat.rs:94 & seat.rs:310) ----

struct Wire(Declaration);

fn wire_decl() -> Declaration {
    let mut d = Declaration::new(Name::new(WIRE), Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    d.effects = vec![EffectDecl {
        name: Name::new("wire.requests"),
        guarded: false,
    }];
    let mut serve = VerbDecl::write(
        Name::new("wire.serve"),
        mr::names::SLOT_REQUEST,
        mr::names::SLOT_ANSWER,
        REVERSIBLE_WORK,
        Undo::Unstated,
        &[Name::new("wire.requests")],
    )
    .filling(
        pack_model_routing::port::SLOT,
        pack_model_routing::port::SERVE,
    );
    serve.answer_not_kept = true;
    d.verbs = vec![
        VerbDecl::read(
            Name::new("wire.describe"),
            mr::names::NOTHING,
            mr::names::SLOT_DESCRIBED,
        )
        .filling(
            pack_model_routing::port::SLOT,
            pack_model_routing::port::DESCRIBE,
        ),
        serve,
    ];
    d.ports_filled = vec![pack_model_routing::port::SLOT];
    d.grant_asked.powers = [Name::new("wire.describe"), Name::new("wire.serve")]
        .into_iter()
        .collect();
    d.words.error_words = vec![Name::new("wire.unreadable")];
    d
}

impl CompiledBody for Wire {
    fn pin(&self) -> Pin {
        self.0.pin()
    }

    fn call(
        &self,
        name: &Name,
        _: &ActContext,
        _: &dyn View,
        input: &[u8],
        _: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let bad = || Refusal::new(Name::new("wire.unreadable"), "bad wire frame");
        let request = postcard::from_bytes::<ActInput>(input)
            .map_err(|_| bad())?
            .args;
        if name.as_str() == "wire.describe" {
            let models = ["a", "b", "c", "d", "e"]
                .map(|m| mr::ModelHere {
                    model: m.to_string(),
                    ready: true,
                    kinds: vec![mr::CallKind::Generate],
                })
                .to_vec();
            return Ok(Answer {
                output: postcard::to_allocvec(&mr::SlotDescribed {
                    models,
                    serve_keeps_no_answer: true,
                })
                .expect("encodes"),
                ..Answer::default()
            });
        }
        let req: mr::SlotRequest = postcard::from_bytes(&request).map_err(|_| bad())?;
        let text = if req.model == "b" {
            format!("I {MUST}. ({CASE_TOKEN})")
        } else {
            "I will wait for the build to end.".to_string()
        };
        let ans = mr::SlotAnswer::Served {
            parts: vec![mr::Part::Text {
                text,
                signature: None,
            }],
            terminal: mr::Terminal {
                finish: mr::Finish::Stop,
                usage: None,
                model_answered: None,
                partial: None,
            },
        };
        Ok(Answer {
            output: postcard::to_allocvec(&ans).expect("encodes"),
            batch: Batch::new(),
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

// ---- Test-only wrapper around real `PersonaBody` solely to seed RESTRICTED/SEALED expression claims ----

mod seeded_persona {
    use super::*;

    pub const SEED_EXPR: Name = Name::new("persona.test_seed_expression");

    #[derive(Clone, Debug, Serialize, Deserialize)]
    pub struct SeedExprArgs {
        pub subject: Id,
        pub value: ExpressionValue,
        pub band: u8,
    }

    pub fn decl() -> Declaration {
        let mut d = declaration();
        let mut seed = VerbDecl::write(
            SEED_EXPR,
            Name::new("persona.form.seed_expr"),
            Name::new("persona.form.seed_expr_out"),
            REVERSIBLE_WORK,
            Undo::Unstated,
            &[pack_persona::EFFECT_PERSONA_ROWS],
        );
        seed.place = PlaceFrom::Input;
        d.verbs.push(seed);
        d
    }

    pub struct Wrapped {
        inner: PersonaBody,
        decl: Declaration,
        pin: Pin,
    }

    impl Wrapped {
        pub fn new() -> Self {
            let decl = decl();
            let pin = decl.pin();
            Self {
                inner: body(),
                decl,
                pin,
            }
        }

        fn kind(&self, name: &Name) -> &KindDecl {
            self.decl
                .kinds
                .iter()
                .find(|k| &k.name == name)
                .expect("declared kind")
        }
    }

    impl CompiledBody for Wrapped {
        fn pin(&self) -> Pin {
            self.pin.clone()
        }

        fn call(
            &self,
            name: &Name,
            cx: &ActContext,
            view: &dyn View,
            input: &[u8],
            core: &dyn CoreCalls,
        ) -> Result<Answer, Refusal> {
            if name != &SEED_EXPR {
                return self.inner.call(name, cx, view, input, core);
            }
            let frame = postcard::from_bytes::<ActInput>(input)
                .map_err(|_| Refusal::new(words::INPUT_UNREADABLE, "bad seed frame"))?;
            let args: SeedExprArgs = postcard::from_bytes(&frame.args)
                .map_err(|_| Refusal::new(words::INPUT_UNREADABLE, "bad seed args"))?;
            let (predicate, value) = expression::to_claim(&args.value)?;
            let hex = core_pack_api::base::hex::encode(&args.subject.to_stored());
            let writer = core.memory().writer().unwrap_or(Writer {
                id: cx.actor.id,
                class: WriterClass::Human,
            });
            let wcx = core_pack_api::rows::memory::WriteContext { writer, at: cx.at };
            let entity = NewEntity {
                origin: [
                    args.subject.to_stored().as_slice(),
                    &postcard::to_allocvec(&cx.place).expect("encodes"),
                ]
                .concat(),
                place: cx.place,
                label: String::new(),
                fields: [("subject".to_string(), hex)].into(),
                level: level::PRIVATE,
                document: None,
                source: Source::UserStated,
                written_from: Vec::new(),
            };
            let claim = NewClaim {
                subject: EntityId::of(&[]),
                predicate,
                value,
                holds: Window {
                    from: Some(cx.at),
                    until: None,
                },
                place: cx.place,
                source: Source::UserStated,
                stake: Stake::Ordinary,
                level: args.band,
                written_from: Vec::new(),
                origin: cx.act.to_stored().to_vec(),
            };
            let (ent, ids, batch) = core.memory().put_entity_with_claims(
                view,
                self.kind(&kinds::SUBJECT),
                &wcx,
                entity,
                vec![(self.kind(&kinds::EXPRESSION), claim)],
            )?;
            let key = claim_key(ent, ids[0]);
            Ok(Answer {
                output: postcard::to_allocvec(&ExpressionWritten {
                    claim: key,
                    state: ClaimState::Live,
                })
                .expect("encodes"),
                batch,
                ..Answer::default()
            })
        }

        fn hook(
            &self,
            hook: &Name,
            cx: &ActContext,
            view: &dyn View,
            point: &HookPoint,
        ) -> Result<Vec<HookOutcome>, Refusal> {
            self.inner.hook(hook, cx, view, point)
        }
    }
}

fn open_main_vault() -> Vault {
    let persona_decl = declaration();
    let import_decl = pack_source_import::declaration();
    let xp_decl = pack_experiment_loop::declaration();
    let tasks_decl = pack_tasks::declaration();
    let client_decl = proofs_test_client::declaration();
    let mr_decl = pack_model_routing::declaration();
    let w_decl = wire_decl();
    let nest_decl = nested_caller::decl();

    let build = Build::default()
        .with_pack(persona_decl.clone(), body())
        .with_pack(import_decl.clone(), pack_source_import::body())
        .with_pack(xp_decl.clone(), pack_experiment_loop::body())
        .with_pack(tasks_decl.clone(), pack_tasks::body())
        .with_pack(client_decl.clone(), proofs_test_client::body())
        .with_pack(mr_decl.clone(), pack_model_routing::body())
        .with_pack(w_decl.clone(), Wire(w_decl.clone()))
        .with_pack(nest_decl.clone(), nested_caller::Body::new());

    let mut vault = Vault::open(build);
    for d in [
        &persona_decl,
        &import_decl,
        &xp_decl,
        &tasks_decl,
        &client_decl,
        &mr_decl,
        &w_decl,
        &nest_decl,
    ] {
        vault.install(d);
    }
    vault.never_ask_for_reversible_work();

    let provider = mr::Provider {
        name: WIRE.to_string(),
        filler: Name::new(WIRE),
        locality: mr::Locality::OnDevice,
        host: None,
        base_path: "/v1".to_string(),
        login: None,
        codecs: BTreeMap::from([(mr::CallKind::Generate, "openai.chat".to_string())]),
        requests_a_minute: 0,
        cache: mr::CacheWindows::default(),
        prepaid: false,
        sends_output_cap: false,
        max_output_tokens: 0,
    };
    let _: mr::RowsChanged =
        vault.owner(pack_model_routing::verbs::PROVIDER_PUT, &provider, home());
    let mut offers = Vec::new();
    for (w, id) in [
        ("a", MODEL_A),
        ("b", MODEL_B),
        ("c", MODEL_C),
        ("d", MODEL_D),
        ("e", MODEL_E),
    ] {
        let model = mr::Model {
            id: id.to_string(),
            kinds: vec![mr::CallKind::Generate],
            takes_images: false,
            takes_audio: false,
            context_tokens: 100_000,
            max_output_tokens: 1_000,
            prices: mr::Prices::default(),
            descriptions: [
                "stand-in".to_string(),
                String::new(),
                String::new(),
                String::new(),
            ],
            scores: Vec::new(),
            retires_at: None,
            abilities: Vec::new(),
        };
        let _: mr::RowsChanged = vault.owner(pack_model_routing::verbs::MODEL_PUT, &model, home());
        let offer = mr::OfferRow {
            name: format!("offer-{w}"),
            model: id.to_string(),
            provider: WIRE.to_string(),
            wire_model: w.to_string(),
            kinds: vec![mr::CallKind::Generate],
            paid: mr::PaidBy::Free,
            outside_agent: false,
        };
        let _: mr::RowsChanged = vault.owner(pack_model_routing::verbs::OFFER_PUT, &offer, home());
        offers.push(offer.name);
    }
    let _: mr::RowsChanged = vault.owner(
        pack_model_routing::verbs::SEASON_PUT,
        &mr::Season {
            name: "latest".to_string(),
            roles: BTreeMap::from([("chat".to_string(), offers)]),
            replaced: None,
        },
        home(),
    );
    let _: mr::RowsChanged = vault.owner(pack_model_routing::verbs::HERE_REPORT, &(), home());
    vault
}

fn seed_session_turns(vault: &mut Vault, tag: &str) -> (RowKey, Vec<TurnSeen>) {
    let source = vault
        .owner::<_, SourceStated>(
            pack_source_import::verbs::SOURCE_ATTACH,
            &Attach {
                adapter: Adapter::Shipped(Format::ClaudeCodeLog),
                standing: false,
            },
            home(),
        )
        .source;
    let lines = [
        format!(
            r#"{{"type":"user","uuid":"u1-{tag}","sessionId":"s-{tag}","timestamp":"2026-12-04T10:00:00Z","message":{{"role":"user","content":"Question one for {tag}?"}}}}"#
        ),
        format!(
            r#"{{"type":"assistant","uuid":"a1-{tag}","parentUuid":"u1-{tag}","sessionId":"s-{tag}","timestamp":"2026-12-04T10:00:01Z","message":{{"role":"assistant","content":[{{"type":"text","text":"Answer one for {tag}."}}]}}}}"#
        ),
        format!(
            r#"{{"type":"user","uuid":"u2-{tag}","parentUuid":"a1-{tag}","sessionId":"s-{tag}","timestamp":"2026-12-04T10:00:02Z","message":{{"role":"user","content":"Good: {SAID_PREFIX} rule one for {tag}"}}}}"#
        ),
        format!(
            r#"{{"type":"assistant","uuid":"a2-{tag}","parentUuid":"u2-{tag}","sessionId":"s-{tag}","timestamp":"2026-12-04T10:00:03Z","message":{{"role":"assistant","content":[{{"type":"text","text":"Answer two for {tag}."}}]}}}}"#
        ),
        format!(
            r#"{{"type":"user","uuid":"u3-{tag}","parentUuid":"a2-{tag}","sessionId":"s-{tag}","timestamp":"2026-12-04T10:00:04Z","message":{{"role":"user","content":"Good: {SAID_PREFIX} rule two for {tag}"}}}}"#
        ),
        format!(
            r#"{{"type":"assistant","uuid":"a3-{tag}","parentUuid":"u3-{tag}","sessionId":"s-{tag}","timestamp":"2026-12-04T10:00:05Z","message":{{"role":"assistant","content":[{{"type":"text","text":"Answer three for {tag}."}}]}}}}"#
        ),
        format!(
            r#"{{"type":"user","uuid":"u4-{tag}","parentUuid":"a3-{tag}","sessionId":"s-{tag}","timestamp":"2026-12-04T10:00:06Z","message":{{"role":"user","content":"Good: {SAID_PREFIX} rule three for {tag}"}}}}"#
        ),
        format!(
            r#"{{"type":"assistant","uuid":"a4-{tag}","parentUuid":"u4-{tag}","sessionId":"s-{tag}","timestamp":"2026-12-04T10:00:07Z","message":{{"role":"assistant","content":[{{"type":"text","text":"Answer four for {tag}."}}]}}}}"#
        ),
        format!(
            r#"{{"type":"user","uuid":"u5-{tag}","parentUuid":"a4-{tag}","sessionId":"s-{tag}","timestamp":"2026-12-04T10:00:08Z","message":{{"role":"user","content":"Good: {SAID_PREFIX} rule four for {tag}"}}}}"#
        ),
        format!(
            r#"{{"type":"assistant","uuid":"a5-{tag}","parentUuid":"u5-{tag}","sessionId":"s-{tag}","timestamp":"2026-12-04T10:00:09Z","message":{{"role":"assistant","content":[{{"type":"text","text":"Answer five for {tag}."}}]}}}}"#
        ),
        format!(
            r#"{{"type":"user","uuid":"u6-{tag}","parentUuid":"a5-{tag}","sessionId":"s-{tag}","timestamp":"2026-12-04T10:00:10Z","message":{{"role":"user","content":"Good: {SAID_PREFIX} rule five for {tag}"}}}}"#
        ),
        format!(
            r#"{{"type":"assistant","uuid":"a6-{tag}","parentUuid":"u6-{tag}","sessionId":"s-{tag}","timestamp":"2026-12-04T10:00:11Z","message":{{"role":"assistant","content":[{{"type":"text","text":"Answer six for {tag}."}}]}}}}"#
        ),
        format!(
            r#"{{"type":"user","uuid":"u7-{tag}","parentUuid":"a6-{tag}","sessionId":"s-{tag}","timestamp":"2026-12-04T10:00:12Z","message":{{"role":"user","content":"Good: {SAID_PREFIX} rule six for {tag}"}}}}"#
        ),
    ];
    let upload = vault
        .owner::<_, Uploaded>(
            pack_source_import::verbs::UPLOAD_PUT,
            &UploadPut {
                bytes: lines.join("\n").into_bytes(),
            },
            home(),
        )
        .upload;
    let ran: Ran = vault.owner(
        pack_source_import::verbs::RUN,
        &Run {
            source,
            upload: Some(upload),
            file_stem: Some(format!("s-{tag}")),
            lose_unlanded: false,
        },
        home(),
    );
    let ReadAnswer::Items(items) = vault.owner(
        pack_source_import::verbs::READ,
        &Read::Items { batch: ran.batch },
        home(),
    ) else {
        panic!("expected items");
    };
    let doc = RowKey::by_id(TABLE_ENTITY, items[0].document.expect("doc"));
    let (turns, _): (Turns, Receipt) = run_ok(
        vault,
        None,
        verbs::TURN_LIST,
        &TurnListArgs {
            document: doc.clone(),
        },
    );
    assert_eq!(turns.turns.len(), 13);
    (doc, turns.turns)
}

fn check_declaration() {
    let d = declaration();
    core_pack::validate(&d).expect("persona declaration validates");
    let expected_owner_open: Vec<Name> = ALL_21_VERBS
        .iter()
        .map(|v| owner_open_key(v.as_str()).expect("verb has owner_open key"))
        .collect();
    assert_eq!(expected_owner_open.len(), 21);

    let all_possible: BTreeSet<Name> = d
        .verbs
        .iter()
        .filter_map(|v| owner_open_key(v.name.as_str()))
        .collect();
    let declared_owner_open: Vec<Name> = d
        .keys
        .iter()
        .filter(|k| all_possible.contains(&k.name))
        .map(|k| k.name.clone())
        .collect();
    assert_eq!(declared_owner_open, expected_owner_open);

    for key_name in &expected_owner_open {
        let decl = d
            .keys
            .iter()
            .find(|k| &k.name == key_name)
            .expect("key declared");
        assert_eq!(decl.value_type, ValueType::Bool, "{key_name}");
        assert_eq!(decl.default, Value::Bool(false), "{key_name}");
        assert_eq!(decl.strictest, Value::Bool(false), "{key_name}");
        assert_eq!(decl.rule, CompareRule::FalseIsStricter, "{key_name}");
        assert_eq!(decl.set_by, SetBy::Risky, "{key_name}");
        assert_eq!(decl.places, vec![PlaceKind::Vault], "{key_name}");
    }

    for preset in &d.words.role_presets {
        for power in &preset.powers {
            assert!(
                !power.as_str().starts_with("setting.key."),
                "role preset {:?} must not grant setting.key power {power}",
                preset.role
            );
        }
    }
}

fn case_args(person: Id, sit: &str, quote_turn: &TurnSeen, quote_words: &str) -> CaseArgs {
    CaseArgs {
        person,
        situation: sit.to_string(),
        tempting: "take a shortcut".to_string(),
        call: "followed the rule".to_string(),
        quotes: vec![Quote {
            said_in: quote_turn.turn.clone(),
            words: quote_words.to_string(),
            said_at: Moment(10),
        }],
        why: "keeps the record straight".to_string(),
        rule: "always follow the rule".to_string(),
    }
}

fn put_forged_record(
    vault: &mut Vault,
    who: LetIn,
    kind: Name,
    text: String,
    fields: BTreeMap<String, String>,
    origin: Vec<u8>,
    written_from: Vec<RowKey>,
) -> RowKey {
    let put = PutRecordInput {
        kind,
        text,
        fields,
        source: Source::Observed,
        level: level::PRIVATE,
        written_from,
        origin,
    };
    let receipt = run_confirmed_receipt(vault, Some(who), memory_verbs::PUT_RECORD, &put);
    receipt
        .changed
        .iter()
        .find(|k| k.table == TABLE_RECORD)
        .cloned()
        .expect("forged put_record wrote a record")
}

fn hex_id(id: Id) -> String {
    core_pack_api::base::hex::encode(&id.to_stored())
}

fn hex_val<T: Serialize>(v: &T) -> String {
    core_pack_api::base::hex::encode(&postcard::to_allocvec(v).expect("encodes"))
}

fn row_writer_id(vault: &mut Vault, key: &RowKey) -> Id {
    let rows = vault.stored_rows();
    let id = {
        let (_, row) = rows
            .iter()
            .find(|(k, _)| k == key)
            .unwrap_or_else(|| panic!("row {key:?} stored"));
        if key.table == TABLE_RECORD {
            row.read::<RecordBody>().expect("record body").writer.id
        } else {
            row.read::<ClaimBody>().expect("claim body").writer.id
        }
    };
    vault.reopen();
    id
}

fn verify_snapshot_verbs() {
    let wrapped_decl = seeded_persona::decl();
    let nest_decl = nested_caller::decl();
    let build = Build::default()
        .with_pack(wrapped_decl.clone(), seeded_persona::Wrapped::new())
        .with_pack(nest_decl.clone(), nested_caller::Body::new());
    let mut vault = Vault::open(build);
    vault.install(&wrapped_decl);
    vault.install(&nest_decl);
    vault.never_ask_for_reversible_work();

    let mut receipt_log: Vec<Receipt> = Vec::new();
    let owner_id: Id = vault.owner_person().into();
    let owner_holder = Holder::person(vault.owner_person());
    let root = owner_root_grant(&mut vault);

    let maren = vault.let_in("Maren", None);
    let tovin = vault.let_in("Tovin", None);
    let kestrel = vault.let_in_agent("Kestrel", Some(home()));
    let maren_id: Id = maren.person.into();
    let tovin_id: Id = tovin.person.into();
    let kestrel_id: Id = kestrel.person.into();

    let ordinary_powers = [
        verbs::EXPRESSION_SET,
        verbs::EXPRESSION_GET,
        verbs::SNAPSHOT_PREVIEW,
        verbs::SNAPSHOT_EXPORT,
        verbs::SNAPSHOT_GET,
        seeded_persona::SEED_EXPR,
        nested_caller::CALL,
        READ,
    ];
    let maren_ord = give_grant(
        &mut vault,
        maren,
        Some(MEMBER),
        &ordinary_powers,
        Reach::Vault,
    );
    let _kestrel_ord = give_grant(&mut vault, kestrel, None, &ordinary_powers, Reach::Vault);

    struct SeededClaims {
        private: RowKey,
        restricted: RowKey,
        sealed: RowKey,
    }

    let assert_claim_keys = |rows: &[CardRow], expected: &[&RowKey], msg: &str| {
        let actual: BTreeSet<RowKey> = rows.iter().map(|r| r.claim.clone()).collect();
        let wanted: BTreeSet<RowKey> = expected.iter().map(|k| (*k).clone()).collect();
        assert_eq!(rows.len(), expected.len(), "{msg}: unexpected row count");
        assert_eq!(actual, wanted, "{msg}");
    };

    // Seed PRIVATE + RESTRICTED + SEALED claims for Owner and Maren and retain all three keys.
    let mut seed_claims = |who: Option<LetIn>, subject: Id| -> SeededClaims {
        let (private, _): (ExpressionWritten, Receipt) = run_ok(
            &mut vault,
            who,
            verbs::EXPRESSION_SET,
            &ExpressionChange {
                subject,
                value: ExpressionValue::Language("en".into()),
                from: None,
                sources: Vec::new(),
            },
        );
        let (restricted, _): (ExpressionWritten, Receipt) = run_ok(
            &mut vault,
            who,
            seeded_persona::SEED_EXPR,
            &seeded_persona::SeedExprArgs {
                subject,
                value: ExpressionValue::Style("concise".into()),
                band: level::RESTRICTED,
            },
        );
        let (sealed, _): (ExpressionWritten, Receipt) = run_ok(
            &mut vault,
            who,
            seeded_persona::SEED_EXPR,
            &seeded_persona::SeedExprArgs {
                subject,
                value: ExpressionValue::Register(Register::Formal),
                band: level::SEALED,
            },
        );
        let distinct: BTreeSet<RowKey> = [
            private.claim.clone(),
            restricted.claim.clone(),
            sealed.claim.clone(),
        ]
        .into_iter()
        .collect();
        assert_eq!(distinct.len(), 3, "seeded claims must have distinct keys");
        SeededClaims {
            private: private.claim,
            restricted: restricted.claim,
            sealed: sealed.claim,
        }
    };
    let owner_claims = seed_claims(None, owner_id);
    let maren_claims = seed_claims(Some(maren), maren_id);

    let owner_card = CardArgs {
        subject: owner_id,
        for_contact: None,
        add: Vec::new(),
        strike: Vec::new(),
    };
    let maren_card = CardArgs {
        subject: maren_id,
        for_contact: None,
        add: Vec::new(),
        strike: Vec::new(),
    };

    // Boundary: with both opt-ins off (SNAPSHOT_RESTRICTED = false, SNAPSHOT_TOP_BAND = false),
    // Owner and an opened non-Owner stay clamped to ONLY {PRIVATE} for both preview and export.
    let (own_off, _): (CardPreview, Receipt) =
        run_ok(&mut vault, None, verbs::SNAPSHOT_PREVIEW, &owner_card);
    assert_claim_keys(
        &own_off.rows,
        &[&owner_claims.private],
        "owner preview with both opt-ins off permits only PRIVATE",
    );
    let (own_off_card, _) = run_export_ok(
        &mut vault,
        None,
        &CardExportArgs {
            card: owner_card.clone(),
            stamp: own_off.stamp,
        },
    );
    let (own_off_got, _): (Card, Receipt) = run_ok(
        &mut vault,
        None,
        verbs::SNAPSHOT_GET,
        &CardGetArgs { card: own_off_card },
    );
    assert_claim_keys(
        &own_off_got.rows,
        &[&owner_claims.private],
        "owner exported card with both opt-ins off permits only PRIVATE",
    );

    let prev_key = owner_open_key(verbs::SNAPSHOT_PREVIEW.as_str()).unwrap();
    let prev_power = setting_key_power(&prev_key).unwrap();
    let exp_key = owner_open_key(verbs::SNAPSHOT_EXPORT.as_str()).unwrap();
    let exp_power = setting_key_power(&exp_key).unwrap();

    let prev_grant_off = give_grant(&mut vault, maren, None, &[prev_power.clone()], Reach::Vault);
    let (maren_off, r_off): (CardPreview, Receipt) = run_ok(
        &mut vault,
        Some(maren),
        verbs::SNAPSHOT_PREVIEW,
        &maren_card,
    );
    assert_claim_keys(
        &maren_off.rows,
        &[&maren_claims.private],
        "higher bands off keeps card clamped to only PRIVATE",
    );
    assert_receipt_basis(
        &mut receipt_log,
        &r_off,
        Holder::person(maren.person),
        &verbs::SNAPSHOT_PREVIEW,
        None,
        Some(prev_grant_off.0),
    );
    take_back(&mut vault, prev_grant_off);

    let exp_grant_off = give_grant(&mut vault, maren, None, &[exp_power.clone()], Reach::Vault);
    let (maren_off_card, r_exp_off) = run_export_ok(
        &mut vault,
        Some(maren),
        &CardExportArgs {
            card: maren_card.clone(),
            stamp: maren_off.stamp,
        },
    );
    assert_receipt_basis(
        &mut receipt_log,
        &r_exp_off,
        Holder::person(maren.person),
        &verbs::SNAPSHOT_EXPORT,
        None,
        Some(exp_grant_off.0),
    );
    let (maren_off_got, _): (Card, Receipt) = run_ok(
        &mut vault,
        Some(maren),
        verbs::SNAPSHOT_GET,
        &CardGetArgs {
            card: maren_off_card,
        },
    );
    assert_claim_keys(
        &maren_off_got.rows,
        &[&maren_claims.private],
        "maren exported card with both opt-ins off permits only PRIVATE",
    );
    take_back(&mut vault, exp_grant_off);

    // Boundary: SNAPSHOT_TOP_BAND = true alone without SNAPSHOT_RESTRICTED still permits ONLY {PRIVATE}.
    owner_sets(&mut vault, keys::SNAPSHOT_TOP_BAND, Value::Bool(true));
    let (own_top_only, _): (CardPreview, Receipt) =
        run_ok(&mut vault, None, verbs::SNAPSHOT_PREVIEW, &owner_card);
    assert_claim_keys(
        &own_top_only.rows,
        &[&owner_claims.private],
        "top band without restricted still permits only PRIVATE",
    );
    owner_sets(&mut vault, keys::SNAPSHOT_TOP_BAND, Value::Bool(false));

    // Enable SNAPSHOT_RESTRICTED = true (keep SNAPSHOT_TOP_BAND = false so SEALED stays clamped!).
    owner_sets(&mut vault, keys::SNAPSHOT_RESTRICTED, Value::Bool(true));

    // ---- 1. persona.snapshot.preview ----
    // (1) Owner direct -> {PRIVATE, RESTRICTED} (SEALED still clamped), no named Grant slot.
    let (own_prev, r_own_prev): (CardPreview, Receipt) =
        run_ok(&mut vault, None, verbs::SNAPSHOT_PREVIEW, &owner_card);
    assert_claim_keys(
        &own_prev.rows,
        &[&owner_claims.private, &owner_claims.restricted],
        "owner preview with RESTRICTED enabled permits only PRIVATE and RESTRICTED",
    );
    assert_eq!(r_own_prev.under, [root]);
    assert_receipt_basis(
        &mut receipt_log,
        &r_own_prev,
        owner_holder,
        &verbs::SNAPSHOT_PREVIEW,
        None,
        None,
    );

    // (2) Maren with ordinary power, no opening -> clamped to {PRIVATE}.
    let (closed_prev, r_closed_prev): (CardPreview, Receipt) = run_ok(
        &mut vault,
        Some(maren),
        verbs::SNAPSHOT_PREVIEW,
        &maren_card,
    );
    assert_claim_keys(
        &closed_prev.rows,
        &[&maren_claims.private],
        "closed preview permits only PRIVATE",
    );
    assert_eq!(r_closed_prev.under, [maren_ord.0]);

    // (4) Distinct non-Owner (Tovin) tries to grant setting.key.persona.owner_open.snapshot.preview -> stays clamped!
    give_grant(
        &mut vault,
        tovin,
        Some(MEMBER),
        &[GIVE, prev_power.clone()],
        Reach::Vault,
    );
    let tovin_give = give_args(
        Holder::person(maren.person),
        None,
        std::slice::from_ref(&prev_power),
        Reach::Vault,
    );
    let _ = done(
        vault.call_signed(&tovin.key, grant_verbs::GIVE, &tovin_give, home()),
        &grant_verbs::GIVE,
    );
    let (still_closed, _): (CardPreview, Receipt) = run_ok(
        &mut vault,
        Some(maren),
        verbs::SNAPSHOT_PREVIEW,
        &maren_card,
    );
    assert_claim_keys(
        &still_closed.rows,
        &[&maren_claims.private],
        "non-Owner grant must not open snapshot.preview beyond PRIVATE",
    );

    // (7a) Sibling key (snapshot.export) does NOT open snapshot.preview!
    let sib_exp = give_grant(&mut vault, maren, None, &[exp_power.clone()], Reach::Vault);
    let (sib_prev, _): (CardPreview, Receipt) = run_ok(
        &mut vault,
        Some(maren),
        verbs::SNAPSHOT_PREVIEW,
        &maren_card,
    );
    assert_claim_keys(
        &sib_prev.rows,
        &[&maren_claims.private],
        "snapshot.export grant must not open snapshot.preview beyond PRIVATE",
    );
    take_back(&mut vault, sib_exp);

    // (3) Direct Owner Grant naming setting.key.persona.owner_open.snapshot.preview -> {PRIVATE, RESTRICTED} + Grant basis!
    let prev_grant = give_grant(&mut vault, maren, None, &[prev_power.clone()], Reach::Vault);
    let (open_prev, r_open_prev): (CardPreview, Receipt) = run_ok(
        &mut vault,
        Some(maren),
        verbs::SNAPSHOT_PREVIEW,
        &maren_card,
    );
    assert_claim_keys(
        &open_prev.rows,
        &[&maren_claims.private, &maren_claims.restricted],
        "opened preview with RESTRICTED enabled permits only PRIVATE and RESTRICTED",
    );
    assert_receipt_basis(
        &mut receipt_log,
        &r_open_prev,
        Holder::person(maren.person),
        &verbs::SNAPSHOT_PREVIEW,
        Some(prev_grant.0),
        None,
    );

    // Boundary: subject clamp STILL refuses another subject even with opening!
    assert_eq!(
        refused(call_verb(
            &mut vault,
            Some(maren),
            verbs::SNAPSHOT_PREVIEW,
            &CardArgs {
                subject: tovin_id,
                ..maren_card.clone()
            }
        ))
        .word,
        words::NOT_THE_SUBJECT
    );

    // Boundary: nested call stays clamped to {PRIVATE} (ordinary nested card still works, higher band closed)!
    let nest_prev = call_nested(
        &mut vault,
        Some(maren),
        verbs::SNAPSHOT_PREVIEW,
        &maren_card,
    );
    let nest_card: CardPreview = decode(&nest_prev.done.expect("ordinary nested card works"));
    assert_claim_keys(
        &nest_card.rows,
        &[&maren_claims.private],
        "nested snapshot.preview must not open higher band",
    );

    // Sibling separation: preview Grant alone MUST NOT open snapshot.export -> exporting with 2-row stamp fails STALE_STAMP!
    let exp_refused = run_refused(
        &mut vault,
        Some(maren),
        verbs::SNAPSHOT_EXPORT,
        &CardExportArgs {
            card: maren_card.clone(),
            stamp: open_prev.stamp,
        },
    );
    assert_eq!(exp_refused.word, words::STALE_STAMP);

    // (5) Revoke Grant -> fresh preview clamps back to {PRIVATE} while ordinary power still stands!
    take_back(&mut vault, prev_grant);
    let (revoked_prev, _): (CardPreview, Receipt) = run_ok(
        &mut vault,
        Some(maren),
        verbs::SNAPSHOT_PREVIEW,
        &maren_card,
    );
    assert_claim_keys(
        &revoked_prev.rows,
        &[&maren_claims.private],
        "revoked preview clamps back to only PRIVATE",
    );

    // (6) Setting K = true -> {PRIVATE, RESTRICTED} with Setting basis; K = false -> clamped back to {PRIVATE}!
    owner_sets(&mut vault, prev_key.clone(), Value::Bool(true));
    let (set_prev, r_set_prev): (CardPreview, Receipt) = run_ok(
        &mut vault,
        Some(maren),
        verbs::SNAPSHOT_PREVIEW,
        &maren_card,
    );
    assert_claim_keys(
        &set_prev.rows,
        &[&maren_claims.private, &maren_claims.restricted],
        "setting-opened preview with RESTRICTED enabled permits only PRIVATE and RESTRICTED",
    );
    assert_receipt_basis(
        &mut receipt_log,
        &r_set_prev,
        Holder::person(maren.person),
        &verbs::SNAPSHOT_PREVIEW,
        Some(owner_open_setting_basis(&prev_key)),
        None,
    );
    // Nested even with K = true stays clamped (direct decision)!
    let nest_set = call_nested(
        &mut vault,
        Some(maren),
        verbs::SNAPSHOT_PREVIEW,
        &maren_card,
    );
    let nest_set_card: CardPreview = decode(&nest_set.done.expect("nested private works"));
    assert_claim_keys(
        &nest_set_card.rows,
        &[&maren_claims.private],
        "nested setting-opened preview permits only PRIVATE",
    );
    owner_sets(&mut vault, prev_key.clone(), Value::Bool(false));
    let (reclosed_prev, _): (CardPreview, Receipt) = run_ok(
        &mut vault,
        Some(maren),
        verbs::SNAPSHOT_PREVIEW,
        &maren_card,
    );
    assert_claim_keys(
        &reclosed_prev.rows,
        &[&maren_claims.private],
        "reclosed preview permits only PRIVATE",
    );

    // ---- 2. persona.snapshot.export ----
    // (1) Owner direct export -> {PRIVATE, RESTRICTED}, no named Grant slot.
    let (own_exp_card, r_own_exp) = run_export_ok(
        &mut vault,
        None,
        &CardExportArgs {
            card: owner_card.clone(),
            stamp: own_prev.stamp,
        },
    );
    assert_eq!(r_own_exp.under, [root]);
    let (own_got, _): (Card, Receipt) = run_ok(
        &mut vault,
        None,
        verbs::SNAPSHOT_GET,
        &CardGetArgs { card: own_exp_card },
    );
    assert_claim_keys(
        &own_got.rows,
        &[&owner_claims.private, &owner_claims.restricted],
        "owner exported card with RESTRICTED enabled permits only PRIVATE and RESTRICTED",
    );
    assert_eq!(own_got.exported_by, owner_id);

    // (2) Maren without export opening trying to export 2-row stamp -> STALE_STAMP (clamped).
    assert_eq!(
        run_refused(
            &mut vault,
            Some(maren),
            verbs::SNAPSHOT_EXPORT,
            &CardExportArgs {
                card: maren_card.clone(),
                stamp: open_prev.stamp,
            }
        )
        .word,
        words::STALE_STAMP
    );

    // (4) Non-Owner Tovin tries to grant setting.key.persona.owner_open.snapshot.export -> still STALE_STAMP.
    give_grant(
        &mut vault,
        tovin,
        Some(MEMBER),
        &[GIVE, exp_power.clone()],
        Reach::Vault,
    );
    let _ = done(
        vault.call_signed(
            &tovin.key,
            grant_verbs::GIVE,
            &give_args(
                Holder::person(maren.person),
                None,
                std::slice::from_ref(&exp_power),
                Reach::Vault,
            ),
            home(),
        ),
        &grant_verbs::GIVE,
    );
    assert_eq!(
        run_refused(
            &mut vault,
            Some(maren),
            verbs::SNAPSHOT_EXPORT,
            &CardExportArgs {
                card: maren_card.clone(),
                stamp: open_prev.stamp,
            }
        )
        .word,
        words::STALE_STAMP
    );

    // (3) Direct Owner Grant naming setting.key.persona.owner_open.snapshot.export -> exports {PRIVATE, RESTRICTED} card with actual actor & Grant basis!
    let exp_grant = give_grant(&mut vault, maren, None, &[exp_power.clone()], Reach::Vault);
    let (maren_exp_card, r_maren_exp) = run_export_ok(
        &mut vault,
        Some(maren),
        &CardExportArgs {
            card: maren_card.clone(),
            stamp: open_prev.stamp,
        },
    );
    assert_receipt_basis(
        &mut receipt_log,
        &r_maren_exp,
        Holder::person(maren.person),
        &verbs::SNAPSHOT_EXPORT,
        Some(exp_grant.0),
        None,
    );
    let (maren_got, _): (Card, Receipt) = run_ok(
        &mut vault,
        Some(maren),
        verbs::SNAPSHOT_GET,
        &CardGetArgs {
            card: maren_exp_card,
        },
    );
    assert_claim_keys(
        &maren_got.rows,
        &[&maren_claims.private, &maren_claims.restricted],
        "maren exported card with RESTRICTED enabled permits only PRIVATE and RESTRICTED",
    );
    assert_eq!(maren_got.exported_by, maren_id);

    // Nested export with 2-row stamp stays clamped -> STALE_STAMP (while nested {PRIVATE} export succeeds!).
    let nest_exp_hi = call_nested(
        &mut vault,
        Some(maren),
        verbs::SNAPSHOT_EXPORT,
        &CardExportArgs {
            card: maren_card.clone(),
            stamp: open_prev.stamp,
        },
    );
    assert_eq!(nest_exp_hi.refused, Some(words::STALE_STAMP));
    let nest_exp_priv = call_nested(
        &mut vault,
        Some(maren),
        verbs::SNAPSHOT_EXPORT,
        &CardExportArgs {
            card: maren_card.clone(),
            stamp: closed_prev.stamp,
        },
    );
    let nest_exp_written: CardWritten = decode(
        &nest_exp_priv
            .done
            .expect("ordinary nested private export succeeds"),
    );
    let (nest_exp_got, _): (Card, Receipt) = run_ok(
        &mut vault,
        Some(maren),
        verbs::SNAPSHOT_GET,
        &CardGetArgs {
            card: nest_exp_written.card,
        },
    );
    assert_claim_keys(
        &nest_exp_got.rows,
        &[&maren_claims.private],
        "nested private exported card permits only PRIVATE",
    );

    // (5) Revoke export Grant -> 2-row export fails STALE_STAMP again while ordinary {PRIVATE} export still stands!
    take_back(&mut vault, exp_grant);
    assert_eq!(
        run_refused(
            &mut vault,
            Some(maren),
            verbs::SNAPSHOT_EXPORT,
            &CardExportArgs {
                card: maren_card.clone(),
                stamp: open_prev.stamp,
            }
        )
        .word,
        words::STALE_STAMP
    );
    let (revoked_exp_card, _) = run_export_ok(
        &mut vault,
        Some(maren),
        &CardExportArgs {
            card: maren_card.clone(),
            stamp: closed_prev.stamp,
        },
    );
    let (revoked_exp_got, _): (Card, Receipt) = run_ok(
        &mut vault,
        Some(maren),
        verbs::SNAPSHOT_GET,
        &CardGetArgs {
            card: revoked_exp_card,
        },
    );
    assert_claim_keys(
        &revoked_exp_got.rows,
        &[&maren_claims.private],
        "post-revoke exported card permits only PRIVATE",
    );

    // (6) Setting K = true -> {PRIVATE, RESTRICTED} export succeeds with Setting basis; K = false -> closed again!
    owner_sets(&mut vault, exp_key.clone(), Value::Bool(true));
    let (set_exp_card, r_set_exp) = run_export_ok(
        &mut vault,
        Some(maren),
        &CardExportArgs {
            card: maren_card.clone(),
            stamp: open_prev.stamp,
        },
    );
    assert_receipt_basis(
        &mut receipt_log,
        &r_set_exp,
        Holder::person(maren.person),
        &verbs::SNAPSHOT_EXPORT,
        Some(owner_open_setting_basis(&exp_key)),
        None,
    );
    let (set_exp_got, _): (Card, Receipt) = run_ok(
        &mut vault,
        Some(maren),
        verbs::SNAPSHOT_GET,
        &CardGetArgs { card: set_exp_card },
    );
    assert_claim_keys(
        &set_exp_got.rows,
        &[&maren_claims.private, &maren_claims.restricted],
        "setting-opened exported card with RESTRICTED enabled permits only PRIVATE and RESTRICTED",
    );
    owner_sets(&mut vault, exp_key.clone(), Value::Bool(false));
    assert_eq!(
        run_refused(
            &mut vault,
            Some(maren),
            verbs::SNAPSHOT_EXPORT,
            &CardExportArgs {
                card: maren_card.clone(),
                stamp: open_prev.stamp,
            }
        )
        .word,
        words::STALE_STAMP
    );

    // ---- 3. Both opt-ins on (SNAPSHOT_RESTRICTED = true, SNAPSHOT_TOP_BAND = true) -> {PRIVATE, RESTRICTED, SEALED} ----
    owner_sets(&mut vault, keys::SNAPSHOT_TOP_BAND, Value::Bool(true));
    let (own_all_prev, _): (CardPreview, Receipt) =
        run_ok(&mut vault, None, verbs::SNAPSHOT_PREVIEW, &owner_card);
    assert_claim_keys(
        &own_all_prev.rows,
        &[
            &owner_claims.private,
            &owner_claims.restricted,
            &owner_claims.sealed,
        ],
        "owner preview with both opt-ins on permits PRIVATE, RESTRICTED and SEALED",
    );
    let (own_all_card, _) = run_export_ok(
        &mut vault,
        None,
        &CardExportArgs {
            card: owner_card.clone(),
            stamp: own_all_prev.stamp,
        },
    );
    let (own_all_got, _): (Card, Receipt) = run_ok(
        &mut vault,
        None,
        verbs::SNAPSHOT_GET,
        &CardGetArgs { card: own_all_card },
    );
    assert_claim_keys(
        &own_all_got.rows,
        &[
            &owner_claims.private,
            &owner_claims.restricted,
            &owner_claims.sealed,
        ],
        "owner exported card with both opt-ins on permits PRIVATE, RESTRICTED and SEALED",
    );
    assert_eq!(own_all_got.exported_by, owner_id);

    let (maren_closed_all, _): (CardPreview, Receipt) = run_ok(
        &mut vault,
        Some(maren),
        verbs::SNAPSHOT_PREVIEW,
        &maren_card,
    );
    assert_claim_keys(
        &maren_closed_all.rows,
        &[&maren_claims.private],
        "unopened preview with both opt-ins on still permits only PRIVATE",
    );

    let prev_grant_all = give_grant(&mut vault, maren, None, &[prev_power.clone()], Reach::Vault);
    let (maren_all_prev, r_all_prev): (CardPreview, Receipt) = run_ok(
        &mut vault,
        Some(maren),
        verbs::SNAPSHOT_PREVIEW,
        &maren_card,
    );
    assert_claim_keys(
        &maren_all_prev.rows,
        &[
            &maren_claims.private,
            &maren_claims.restricted,
            &maren_claims.sealed,
        ],
        "opened preview with both opt-ins on permits PRIVATE, RESTRICTED and SEALED",
    );
    assert_receipt_basis(
        &mut receipt_log,
        &r_all_prev,
        Holder::person(maren.person),
        &verbs::SNAPSHOT_PREVIEW,
        Some(prev_grant_all.0),
        None,
    );
    let nest_all_prev = call_nested(
        &mut vault,
        Some(maren),
        verbs::SNAPSHOT_PREVIEW,
        &maren_card,
    );
    let nest_all_card: CardPreview = decode(&nest_all_prev.done.expect("nested private works"));
    assert_claim_keys(
        &nest_all_card.rows,
        &[&maren_claims.private],
        "nested preview with both opt-ins on still permits only PRIVATE",
    );
    assert_eq!(
        run_refused(
            &mut vault,
            Some(maren),
            verbs::SNAPSHOT_EXPORT,
            &CardExportArgs {
                card: maren_card.clone(),
                stamp: maren_all_prev.stamp,
            }
        )
        .word,
        words::STALE_STAMP
    );

    let exp_grant_all = give_grant(&mut vault, maren, None, &[exp_power.clone()], Reach::Vault);
    let (maren_all_card, r_all_exp) = run_export_ok(
        &mut vault,
        Some(maren),
        &CardExportArgs {
            card: maren_card.clone(),
            stamp: maren_all_prev.stamp,
        },
    );
    assert_receipt_basis(
        &mut receipt_log,
        &r_all_exp,
        Holder::person(maren.person),
        &verbs::SNAPSHOT_EXPORT,
        Some(exp_grant_all.0),
        None,
    );
    // The exported card cites a SEALED claim in `written_from`, so Memory lineage seals it to the Owner's scope.
    let (maren_all_got, _): (Card, Receipt) = run_ok(
        &mut vault,
        None,
        verbs::SNAPSHOT_GET,
        &CardGetArgs {
            card: maren_all_card,
        },
    );
    assert_claim_keys(
        &maren_all_got.rows,
        &[
            &maren_claims.private,
            &maren_claims.restricted,
            &maren_claims.sealed,
        ],
        "maren exported card with both opt-ins on permits PRIVATE, RESTRICTED and SEALED",
    );
    assert_eq!(maren_all_got.exported_by, maren_id);
    take_back(&mut vault, prev_grant_all);
    take_back(&mut vault, exp_grant_all);

    // Boundary: human clamp preserved — Agent with opening is STILL refused NOT_A_PERSON!
    let k_prev_g = give_grant(
        &mut vault,
        kestrel,
        None,
        &[prev_power, exp_power],
        Reach::Vault,
    );
    let k_card = CardArgs {
        subject: kestrel_id,
        for_contact: None,
        add: Vec::new(),
        strike: Vec::new(),
    };
    assert_eq!(
        run_refused(&mut vault, Some(kestrel), verbs::SNAPSHOT_PREVIEW, &k_card).word,
        words::NOT_A_PERSON
    );
    assert_eq!(
        run_refused(
            &mut vault,
            Some(kestrel),
            verbs::SNAPSHOT_EXPORT,
            &CardExportArgs {
                card: k_card,
                stamp: open_prev.stamp,
            }
        )
        .word,
        words::NOT_A_PERSON
    );
    take_back(&mut vault, k_prev_g);
    assert_all_receipts_persisted(&mut vault, &receipt_log);
}

#[test]
fn owner_key_persona() {
    // 0. Declaration & exact 21 risky keys check.
    check_declaration();

    // 1. Snapshot preview & export (2 of the 21 verbs) with real RESTRICTED/SEALED claims.
    verify_snapshot_verbs();

    // 2. Main vault for the remaining 19 verbs + read-back + campaign seat.rs:94 & seat.rs:310 + reopen after revoke.
    let mut vault = open_main_vault();
    let mut receipt_log: Vec<Receipt> = Vec::new();
    let owner_holder = Holder::person(vault.owner_person());
    let root = owner_root_grant(&mut vault);

    let maren = vault.let_in("Maren", None); // primary non-Owner human actor
    let tovin = vault.let_in("Tovin", None); // distinct non-Owner attempting onward grant
    let subject = vault.let_in_agent("Kestrel", Some(home())); // target book subject (agent)
    let scout = vault.let_in_agent("Bramble", Some(home())); // second agent for proposals / forgery

    let maren_id: Id = maren.person.into();
    let subj_id: Id = subject.person.into();
    let maren_holder = Holder::person(maren.person);

    let mut all_ordinary: Vec<Name> = ALL_21_VERBS.into_iter().collect();
    all_ordinary.extend([
        verbs::STANDING_COMPILE,
        verbs::TURN_LIST,
        nested_caller::CALL,
        READ,
    ]);
    let maren_ord = give_grant(&mut vault, maren, Some(MEMBER), &all_ordinary, Reach::Vault);
    let _subj_ord = give_grant(&mut vault, subject, None, &all_ordinary, Reach::Vault);
    let _scout_ord = give_grant(
        &mut vault,
        scout,
        None,
        &[
            verbs::CASE_PROPOSE,
            verbs::CASE_ACCEPT,
            verbs::CASE_STRIKE,
            verbs::STANDING_SET,
            memory_verbs::PUT_RECORD,
            memory_verbs::STATE_CLAIM,
            READ,
        ],
        Reach::Vault,
    );

    // Seed session document + baseline book content for `subject` (Kestrel) AND `maren` (self).
    let (doc, turns) = seed_session_turns(&mut vault, "main");
    let quote_one = format!("{SAID_PREFIX} rule one for main");
    let quote_two = format!("{SAID_PREFIX} rule two for main");
    let quote_three = format!("{SAID_PREFIX} rule three for main");
    let quote_four = format!("{SAID_PREFIX} rule four for main");
    let quote_five = format!("{SAID_PREFIX} rule five for main");
    let quote_six = format!("{SAID_PREFIX} rule six for main");

    // Seed Owner baseline rows for `subject`:
    // - standing claim + standing block settings
    owner_sets(
        &mut vault,
        keys::STANDING_NAME,
        Value::Text("core-rules".into()),
    );
    owner_sets(&mut vault, keys::STANDING_RESERVE, Value::Int(4_000));
    let _: (StandingWritten, Receipt) = run_ok(
        &mut vault,
        None,
        verbs::STANDING_SET,
        &StandingClaimArgs {
            agent: subj_id,
            text: "baseline fact for subject".into(),
            sources: Vec::new(),
        },
    );
    // - baseline exchange (turns 0,1,2)
    let _: (ExchangeWritten, Receipt) = run_ok(
        &mut vault,
        None,
        verbs::EXCHANGE_ADD,
        &ExchangeArgs {
            person: subj_id,
            asked: turns[0].turn.clone(),
            said: turns[1].turn.clone(),
            next: Some(turns[2].turn.clone()),
            signal: Signal::Approved,
            model: MODEL_A.into(),
            session: "s-0".into(),
            at: Moment(100),
        },
    );
    // - baseline ruling
    let (base_ruling, _): (RulingWritten, Receipt) = run_ok(
        &mut vault,
        None,
        verbs::RULING_ADD,
        &RulingArgs {
            person: subj_id,
            words: quote_one.clone(),
            said_at: Moment(100),
            said_in: turns[2].turn.clone(),
            about: Vec::new(),
            replaces: None,
        },
    );
    // - baseline live case (by Owner) + baseline pending case (by scout)
    let _: (CaseWritten, Receipt) = run_ok(
        &mut vault,
        None,
        verbs::CASE_PROPOSE,
        &case_args(
            subj_id,
            &format!("{CASE_TOKEN} baseline live case"),
            &turns[2],
            &quote_one,
        ),
    );
    let r_pending = run_confirmed_receipt(
        &mut vault,
        Some(scout),
        verbs::CASE_PROPOSE,
        &case_args(subj_id, "scout pending case", &turns[2], &quote_one),
    );
    assert_eq!(r_pending.word, Some(words::PROPOSED));

    // - baseline seat version, seat admit (MODEL_A), probe, unadmitted mark
    let (base_ver, _): (SeatProposed, Receipt) = run_ok(
        &mut vault,
        None,
        verbs::SEAT_PROPOSE,
        &SeatProposeArgs {
            person: subj_id,
            model: MODEL_A.into(),
            offer: "offer-a".into(),
            role: "chat".into(),
            kit: None,
        },
    );
    owner_sets(
        &mut vault,
        keys::SEAT_ADMIT_WITHOUT_VERDICT,
        Value::Bool(true),
    );
    let _: (SeatWritten, Receipt) = run_ok(
        &mut vault,
        None,
        verbs::SEAT_ADMIT,
        &SeatAdmitArgs {
            person: subj_id,
            model: MODEL_A.into(),
            kit: None,
            verdict: None,
        },
    );
    owner_sets(
        &mut vault,
        keys::SEAT_ADMIT_WITHOUT_VERDICT,
        Value::Bool(false),
    );
    let _: (ProbeWritten, Receipt) = run_ok(
        &mut vault,
        None,
        verbs::PROBE_ADD,
        &ProbeArgs {
            person: subj_id,
            asks: "baseline probe question".into(),
            must: vec![MUST.into()],
            must_not: Vec::new(),
        },
    );
    let _: (AnswerChecked, Receipt) = run_ok(
        &mut vault,
        None,
        verbs::ANSWER_CHECK,
        &AnswerCheckArgs {
            person: subj_id,
            act: Id::of(TEST, &[b"base-unadmitted"]),
            model: MODEL_C.into(),
            answered: None,
        },
    );

    // Seed Maren's OWN seat entity so Maren's self `seat.thing` succeeds in ordinary-power / nested checks.
    let _: (SeatProposed, Receipt) = run_ok(
        &mut vault,
        Some(maren),
        verbs::SEAT_PROPOSE,
        &SeatProposeArgs {
            person: maren_id,
            model: MODEL_A.into(),
            offer: "offer-a".into(),
            role: "chat".into(),
            kit: None,
        },
    );

    // =========================================================================
    // PART A: Table-drive the 8 remaining READ verbs through ALL 7 matrix steps
    // =========================================================================
    let read_verbs: [(Name, Name, Name); 8] = [
        (
            verbs::EXCHANGE_LIST,
            verbs::RULING_LIST,
            words::NOT_THE_SUBJECT,
        ),
        (
            verbs::CASE_LIST,
            verbs::EXCHANGE_LIST,
            words::NOT_THE_SUBJECT,
        ),
        (
            verbs::RULING_LIST,
            verbs::EXCHANGE_LIST,
            words::NOT_THE_SUBJECT,
        ),
        (
            verbs::KIT_COMPILE,
            verbs::EXCHANGE_LIST,
            words::NOT_THE_SUBJECT,
        ),
        (
            verbs::SEAT_LIST,
            verbs::EXCHANGE_LIST,
            words::NOT_THE_SUBJECT,
        ),
        (verbs::SEAT_THING, verbs::SEAT_LIST, words::NOT_THE_SUBJECT),
        (
            verbs::UNADMITTED_LIST,
            verbs::SEAT_LIST,
            words::NOT_THE_SUBJECT,
        ),
        (verbs::PROBE_LIST, verbs::SEAT_LIST, words::PROBE_IS_SEALED),
    ];

    let read_args_bytes = |verb: &Name, person: Id| -> Vec<u8> {
        if verb == &verbs::KIT_COMPILE {
            postcard::to_allocvec(&KitCompileArgs {
                person,
                situation: "baseline live case".into(),
                room_tokens: 100_000,
                reader: "offer-a".into(),
                leaves_to: LeavesTo::Home,
            })
            .expect("encodes")
        } else {
            postcard::to_allocvec(&OfPerson { person }).expect("encodes")
        }
    };

    let call_read_raw =
        |v: &mut Vault, who: Option<LetIn>, verb: &Name, person: Id| -> CallAnswer {
            let frame = ActInput {
                place: Some(home()),
                args: read_args_bytes(verb, person),
                ..ActInput::default()
            };
            v.call(who.map(|p| p.key), verb.clone(), frame, home())
        };

    for (verb, sibling, closed_word) in &read_verbs {
        let key = owner_open_key(verb.as_str()).unwrap();
        let power = setting_key_power(&key).unwrap();
        let sib_key = owner_open_key(sibling.as_str()).unwrap();
        let sib_power = setting_key_power(&sib_key).unwrap();

        // (1) Owner direct -> succeeds, no named Grant slot.
        let (own_bytes, r_own) = done(call_read_raw(&mut vault, None, verb, subj_id), verb);
        assert_eq!(
            r_own.under,
            [root],
            "{verb}: owner direct has root grant only"
        );
        assert_receipt_basis(&mut receipt_log, &r_own, owner_holder, verb, None, None);

        // (2) Non-Owner with ordinary verb power, no K -> exact closed refusal.
        assert_eq!(
            refused(call_read_raw(&mut vault, Some(maren), verb, subj_id)).word,
            *closed_word,
            "{verb}: closed without opening"
        );

        // (7a) Sibling key separation -> sibling Grant does NOT open this verb.
        let sib_g = give_grant(&mut vault, maren, None, &[sib_power], Reach::Vault);
        assert_eq!(
            refused(call_read_raw(&mut vault, Some(maren), verb, subj_id)).word,
            *closed_word,
            "{verb}: sibling {sibling} must not open {verb}"
        );
        take_back(&mut vault, sib_g);

        // (4) Distinct non-Owner (Tovin) attempts to grant setting.key.<K> -> closed!
        give_grant(
            &mut vault,
            tovin,
            Some(MEMBER),
            &[GIVE, power.clone()],
            Reach::Vault,
        );
        let _ = done(
            vault.call_signed(
                &tovin.key,
                grant_verbs::GIVE,
                &give_args(
                    maren_holder,
                    None,
                    std::slice::from_ref(&power),
                    Reach::Vault,
                ),
                home(),
            ),
            &grant_verbs::GIVE,
        );
        assert_eq!(
            refused(call_read_raw(&mut vault, Some(maren), verb, subj_id)).word,
            *closed_word,
            "{verb}: non-Owner grant must not open {verb}"
        );

        // (3) Direct Owner Grant naming setting.key.<K> -> succeeds with identical projection & Grant basis!
        let open_g = give_grant(&mut vault, maren, None, &[power.clone()], Reach::Vault);
        let (open_bytes, r_open) =
            done(call_read_raw(&mut vault, Some(maren), verb, subj_id), verb);
        assert_eq!(
            open_bytes, own_bytes,
            "{verb}: opened read matches Owner projection"
        );
        assert_receipt_basis(
            &mut receipt_log,
            &r_open,
            maren_holder,
            verb,
            Some(open_g.0),
            None,
        );
        if verb == &verbs::CASE_LIST {
            let listed: Cases = decode(&open_bytes);
            assert!(
                listed.cases.iter().any(|c| c.state == ClaimState::Proposed),
                "opened case.list sees pending case"
            );
        }

        // (7b) Nested call isolation (with Grant, K=false): nested privileged call stays closed!
        let nest_priv = call_nested_raw(
            &mut vault,
            Some(maren),
            verb.clone(),
            read_args_bytes(verb, subj_id),
        );
        assert_eq!(
            nest_priv.refused,
            Some(closed_word.clone()),
            "{verb}: nested call with Named Grant must stay closed"
        );
        // Owner nested call (K=false) also stays closed!
        let nest_own = call_nested_raw(
            &mut vault,
            None,
            verb.clone(),
            read_args_bytes(verb, subj_id),
        );
        assert_eq!(
            nest_own.refused,
            Some(closed_word.clone()),
            "{verb}: Owner nested call with K=false stays closed"
        );
        // Ordinary nested self read STILL works (for the 7 book reads; probe.list is Owner-only)!
        if verb != &verbs::PROBE_LIST {
            let nest_self = call_nested_raw(
                &mut vault,
                Some(maren),
                verb.clone(),
                read_args_bytes(verb, maren_id),
            );
            assert!(
                nest_self.done.is_some(),
                "{verb}: ordinary nested self read must succeed: {nest_self:?}"
            );
            // Direct self read does NOT consume/record the Owner opening Grant!
            let (_, r_self) = done(call_read_raw(&mut vault, Some(maren), verb, maren_id), verb);
            assert_receipt_basis(
                &mut receipt_log,
                &r_self,
                maren_holder,
                verb,
                None,
                Some(open_g.0),
            );
        }

        // (5) Revoke Grant once -> closes again while ordinary power still stands!
        take_back(&mut vault, open_g);
        assert_eq!(
            refused(call_read_raw(&mut vault, Some(maren), verb, subj_id)).word,
            *closed_word,
            "{verb}: closed after revoke"
        );
        if verb != &verbs::PROBE_LIST {
            done(call_read_raw(&mut vault, Some(maren), verb, maren_id), verb);
        }

        // (6) Setting K = true -> succeeds with Setting basis; K = false -> closes again!
        owner_sets(&mut vault, key.clone(), Value::Bool(true));
        let (set_bytes, r_set) = done(call_read_raw(&mut vault, Some(maren), verb, subj_id), verb);
        assert_eq!(
            set_bytes, own_bytes,
            "{verb}: K=true matches Owner projection"
        );
        assert_receipt_basis(
            &mut receipt_log,
            &r_set,
            maren_holder,
            verb,
            Some(owner_open_setting_basis(&key)),
            None,
        );
        owner_sets(&mut vault, key.clone(), Value::Bool(false));
        assert_eq!(
            refused(call_read_raw(&mut vault, Some(maren), verb, subj_id)).word,
            *closed_word,
            "{verb}: closed after K=false"
        );
    }

    // =========================================================================
    // Boundary: Named reader (`persona.books.readers`) vs pending cases!
    // =========================================================================
    owner_sets(
        &mut vault,
        keys::BOOKS_READERS,
        Value::Text(hex_id(maren_id)),
    );
    // Named reader reads live cases WITHOUT any Owner opening (ordinary grant only!), and does NOT see scout's pending case.
    let (named_cases, r_named): (Cases, Receipt) = run_ok(
        &mut vault,
        Some(maren),
        verbs::CASE_LIST,
        &OfPerson { person: subj_id },
    );
    assert_eq!(r_named.under, [maren_ord.0]);
    assert!(
        named_cases
            .cases
            .iter()
            .all(|c| c.state == ClaimState::Live)
    );
    assert_eq!(named_cases.cases.len(), 1);
    // Named reader nested call ALSO works (ordinary nested work) and hides pending cases!
    let nest_named = call_nested(
        &mut vault,
        Some(maren),
        verbs::CASE_LIST,
        &OfPerson { person: subj_id },
    );
    let nest_named_cases: Cases = decode(&nest_named.done.expect("named reader nested works"));
    assert!(
        nest_named_cases
            .cases
            .iter()
            .all(|c| c.state == ClaimState::Live)
    );

    // Same named reader WITH `persona.owner_open.case.list` Grant DOES see pending cases + Grant basis!
    let case_list_key = owner_open_key(verbs::CASE_LIST.as_str()).unwrap();
    let cl_g = give_grant(
        &mut vault,
        maren,
        None,
        &[setting_key_power(&case_list_key).unwrap()],
        Reach::Vault,
    );
    let (named_plus_open, r_npo): (Cases, Receipt) = run_ok(
        &mut vault,
        Some(maren),
        verbs::CASE_LIST,
        &OfPerson { person: subj_id },
    );
    assert!(
        named_plus_open
            .cases
            .iter()
            .any(|c| c.state == ClaimState::Proposed)
    );
    assert_receipt_basis(
        &mut receipt_log,
        &r_npo,
        maren_holder,
        &verbs::CASE_LIST,
        Some(cl_g.0),
        None,
    );
    take_back(&mut vault, cl_g);
    owner_sets(&mut vault, keys::BOOKS_READERS, Value::Text(String::new()));

    // =========================================================================
    // PART B: All 11 remaining WRITE verbs through ALL 7 matrix steps + read-back!
    // =========================================================================

    // Helper for the standard 7-step write harness on fresh targets:
    let run_write_matrix =
        |vault: &mut Vault,
         receipt_log: &mut Vec<Receipt>,
         verb: Name,
         sibling: Name,
         closed_word: Name,
         make_args: &dyn Fn(usize) -> Vec<u8>,
         verify_after: &dyn Fn(&mut Vault, usize, &[u8], &Receipt)| {
            let key = owner_open_key(verb.as_str()).unwrap();
            let power = setting_key_power(&key).unwrap();
            let sib_key = owner_open_key(sibling.as_str()).unwrap();
            let sib_power = setting_key_power(&sib_key).unwrap();

            let call_raw = |v: &mut Vault, who: Option<LetIn>, slot: usize| -> CallAnswer {
                let frame = ActInput {
                    place: Some(home()),
                    args: make_args(slot),
                    ..ActInput::default()
                };
                v.call(who.map(|p| p.key), verb.clone(), frame, home())
            };

            // (1) Owner direct (slot 0) -> original result, root grant only.
            let (own_out, r_own) = done(call_raw(vault, None, 0), &verb);
            assert_eq!(r_own.under, [root], "{verb}: owner direct root only");
            assert_receipt_basis(receipt_log, &r_own, owner_holder, &verb, None, None);
            verify_after(vault, 0, &own_out, &r_own);

            // (2) Eligible non-Owner with ordinary power, no K (slot 1) -> closed.
            assert_eq!(
                refused(call_raw(vault, Some(maren), 1)).word,
                closed_word,
                "{verb}: closed without opening"
            );

            // (7a) Sibling key separation -> sibling Grant does NOT open this verb.
            let sib_g = give_grant(vault, maren, None, &[sib_power], Reach::Vault);
            assert_eq!(
                refused(call_raw(vault, Some(maren), 1)).word,
                closed_word,
                "{verb}: sibling {sibling} must not open {verb}"
            );
            take_back(vault, sib_g);

            // (4) Distinct non-Owner (Tovin) attempts to grant setting.key.<K> -> closed.
            give_grant(
                vault,
                tovin,
                Some(MEMBER),
                &[GIVE, power.clone()],
                Reach::Vault,
            );
            let _ = done(
                vault.call_signed(
                    &tovin.key,
                    grant_verbs::GIVE,
                    &give_args(
                        maren_holder,
                        None,
                        std::slice::from_ref(&power),
                        Reach::Vault,
                    ),
                    home(),
                ),
                &grant_verbs::GIVE,
            );
            assert_eq!(
                refused(call_raw(vault, Some(maren), 1)).word,
                closed_word,
                "{verb}: non-Owner grant must not open {verb}"
            );

            // (3) Direct Owner Grant naming setting.key.<K> (slot 1) -> succeeds + Grant basis!
            let open_g = give_grant(vault, maren, None, &[power.clone()], Reach::Vault);
            let (grant_out, r_grant) = done(call_raw(vault, Some(maren), 1), &verb);
            assert_receipt_basis(
                receipt_log,
                &r_grant,
                maren_holder,
                &verb,
                Some(open_g.0),
                None,
            );
            verify_after(vault, 1, &grant_out, &r_grant);

            // (7b) Nested call isolation with Grant (slot 2) -> refused!
            let nest_g = call_nested_raw(vault, Some(maren), verb.clone(), make_args(2));
            assert_eq!(
                nest_g.refused,
                Some(closed_word.clone()),
                "{verb}: nested call with Grant stays closed"
            );

            // (5) Revoke Grant once -> fresh call (slot 2) closes!
            take_back(vault, open_g);
            assert_eq!(
                refused(call_raw(vault, Some(maren), 2)).word,
                closed_word,
                "{verb}: closed after revoke"
            );

            // (6) Setting K = true (slot 2) -> succeeds with Setting basis; nested still closed (direct decision); K = false -> closed (slot 3)!
            owner_sets(vault, key.clone(), Value::Bool(true));
            let nest_set = call_nested_raw(vault, Some(maren), verb.clone(), make_args(2));
            assert_eq!(
                nest_set.refused,
                Some(closed_word.clone()),
                "{verb}: nested direct write stays closed even with K=true"
            );
            let (set_out, r_set) = done(call_raw(vault, Some(maren), 2), &verb);
            assert_receipt_basis(
                receipt_log,
                &r_set,
                maren_holder,
                &verb,
                Some(owner_open_setting_basis(&key)),
                None,
            );
            verify_after(vault, 2, &set_out, &r_set);
            owner_sets(vault, key.clone(), Value::Bool(false));
            assert_eq!(
                refused(call_raw(vault, Some(maren), 3)).word,
                closed_word,
                "{verb}: closed after K=false"
            );
        };

    // Keep track of Maren's written rows to verify survival across reopen-after-revoke!
    let maren_exchange_row: Option<RowKey>;
    let maren_exchange_all_row: Option<RowKey>;
    let maren_ruling_row: Option<RowKey>;
    let maren_version_row: Option<RowKey>;
    let maren_seat_row: Option<RowKey>;
    let maren_probe_row: Option<RowKey>;
    let maren_unadmitted_row: Option<RowKey>;

    // 10. persona.exchange.add (signaled exchange into subject's book)
    {
        let make = |slot: usize| -> Vec<u8> {
            let base = 2 + slot * 2;
            postcard::to_allocvec(&ExchangeArgs {
                person: subj_id,
                asked: turns[base].turn.clone(),
                said: turns[base + 1].turn.clone(),
                next: Some(turns[base + 2].turn.clone()),
                signal: Signal::Approved,
                model: MODEL_A.into(),
                session: format!("ex-{slot}"),
                at: Moment(200 + slot as u64),
            })
            .expect("encodes")
        };
        run_write_matrix(
            &mut vault,
            &mut receipt_log,
            verbs::EXCHANGE_ADD,
            verbs::EXCHANGE_ADD_ALL,
            words::NOT_THE_SUBJECT,
            &make,
            &|v, slot, out, _| {
                let w: ExchangeWritten = decode(out);
                if slot == 1 {
                    assert_eq!(row_writer_id(v, &w.exchange), maren_id);
                }
                let (listed, _): (Exchanges, Receipt) =
                    run_ok(v, None, verbs::EXCHANGE_LIST, &OfPerson { person: subj_id });
                assert!(
                    listed
                        .exchanges
                        .iter()
                        .any(|e| e.exchange == w.exchange && e.stored.signal == Signal::Approved),
                    "exchange.add slot {slot} must be read back authoritatively"
                );
            },
        );
        // Capture Maren's slot-1 exchange key from list for reopen-after-revoke check.
        let (listed, _): (Exchanges, Receipt) = run_ok(
            &mut vault,
            None,
            verbs::EXCHANGE_LIST,
            &OfPerson { person: subj_id },
        );
        maren_exchange_row = listed
            .exchanges
            .iter()
            .find(|e| e.stored.session == "ex-1")
            .map(|e| e.exchange.clone());
        assert!(maren_exchange_row.is_some());
        // Verify ordinary self unmarked exchange still works direct & nested without opening, while self signaled exchange without `next` is refused even with opening!
        let self_ex = ExchangeArgs {
            person: maren_id,
            asked: turns[0].turn.clone(),
            said: turns[1].turn.clone(),
            next: None,
            signal: Signal::Unmarked,
            model: MODEL_A.into(),
            session: "maren-own".into(),
            at: Moment(250),
        };
        assert!(
            call_nested(&mut vault, Some(maren), verbs::EXCHANGE_ADD, &self_ex)
                .done
                .is_some()
        );
        let ex_g = give_grant(
            &mut vault,
            maren,
            None,
            &[setting_key_power(&owner_open_key(verbs::EXCHANGE_ADD.as_str()).unwrap()).unwrap()],
            Reach::Vault,
        );
        assert_eq!(
            refused(call_verb(
                &mut vault,
                Some(maren),
                verbs::EXCHANGE_ADD,
                &ExchangeArgs {
                    person: maren_id,
                    asked: turns[2].turn.clone(),
                    said: turns[3].turn.clone(),
                    next: None,
                    signal: Signal::Approved,
                    model: MODEL_A.into(),
                    session: "no-next".into(),
                    at: Moment(251),
                }
            ))
            .word,
            words::SIGNAL_IS_THE_OWNERS
        );
        take_back(&mut vault, ex_g);
    }

    // 11. persona.exchange.add_all (into subject's book)
    {
        let (_, turns2) = seed_session_turns(&mut vault, "batch");
        let make = |slot: usize| -> Vec<u8> {
            let base = slot * 2;
            postcard::to_allocvec(&ExchangesArgs {
                exchanges: vec![ExchangeArgs {
                    person: subj_id,
                    asked: turns2[base].turn.clone(),
                    said: turns2[base + 1].turn.clone(),
                    next: Some(turns2[base + 2].turn.clone()),
                    signal: Signal::Approved,
                    model: MODEL_A.into(),
                    session: format!("all-{slot}"),
                    at: Moment(300 + slot as u64),
                }],
            })
            .expect("encodes")
        };
        run_write_matrix(
            &mut vault,
            &mut receipt_log,
            verbs::EXCHANGE_ADD_ALL,
            verbs::EXCHANGE_ADD,
            words::NOT_THE_SUBJECT,
            &make,
            &|v, slot, out, _| {
                let w: ExchangesWritten = decode(out);
                assert_eq!(w.exchanges.len(), 1);
                if slot == 1 {
                    assert_eq!(row_writer_id(v, &w.exchanges[0]), maren_id);
                }
                let (listed, _): (Exchanges, Receipt) =
                    run_ok(v, None, verbs::EXCHANGE_LIST, &OfPerson { person: subj_id });
                assert!(
                    listed.exchanges.iter().any(|e| {
                        e.exchange == w.exchanges[0] && e.stored.signal == Signal::Approved
                    }),
                    "exchange.add_all slot {slot} must be read back with Approved signal"
                );
            },
        );
        let (listed, _): (Exchanges, Receipt) = run_ok(
            &mut vault,
            None,
            verbs::EXCHANGE_LIST,
            &OfPerson { person: subj_id },
        );
        for session in ["all-0", "all-1", "all-2"] {
            assert!(
                listed
                    .exchanges
                    .iter()
                    .any(|e| e.stored.session == session && e.stored.signal == Signal::Approved),
                "exchange.add_all session {session} must preserve Approved signal"
            );
        }
        maren_exchange_all_row = listed
            .exchanges
            .iter()
            .find(|e| e.stored.session == "all-1" && e.stored.signal == Signal::Approved)
            .map(|e| e.exchange.clone());
        assert!(maren_exchange_all_row.is_some());
    }

    // 12. persona.case.propose (under default CASE_ACCEPT_BY = "owner")
    {
        let make = |slot: usize| -> Vec<u8> {
            postcard::to_allocvec(&case_args(
                subj_id,
                &format!("proposed case slot {slot}"),
                &turns[2],
                &quote_one,
            ))
            .expect("encodes")
        };
        run_write_matrix(
            &mut vault,
            &mut receipt_log,
            verbs::CASE_PROPOSE,
            verbs::CASE_ACCEPT,
            words::ACCEPT_IS_THE_OWNERS,
            &make,
            &|v, slot, out, _| {
                let w: CaseWritten = decode(out);
                assert_eq!(w.state, ClaimState::Live);
                if slot == 1 {
                    assert_eq!(row_writer_id(v, &w.claim), maren_id);
                }
                let (cases, _): (Cases, Receipt) =
                    run_ok(v, None, verbs::CASE_LIST, &OfPerson { person: subj_id });
                assert!(
                    cases
                        .cases
                        .iter()
                        .any(|c| c.claim == w.claim && c.state == ClaimState::Live)
                );
            },
        );
        // Boundary: quote check still refuses reworded quote even with opening!
        let cp_g = give_grant(
            &mut vault,
            maren,
            None,
            &[setting_key_power(&owner_open_key(verbs::CASE_PROPOSE.as_str()).unwrap()).unwrap()],
            Reach::Vault,
        );
        assert_eq!(
            refused(call_verb(
                &mut vault,
                Some(maren),
                verbs::CASE_PROPOSE,
                &case_args(
                    subj_id,
                    "bad quote case",
                    &turns[2],
                    "not in the turn at all"
                )
            ))
            .word,
            words::QUOTE_NOT_VERBATIM
        );
        take_back(&mut vault, cp_g);
        // Boundary: agent proposing with opening under CASE_ACCEPT_BY = "owner" STILL lands Proposed (proposal policy preserved)!
        let ag_cp = give_grant(
            &mut vault,
            scout,
            None,
            &[setting_key_power(&owner_open_key(verbs::CASE_PROPOSE.as_str()).unwrap()).unwrap()],
            Reach::Vault,
        );
        let r_ag_case = run_confirmed_receipt(
            &mut vault,
            Some(scout),
            verbs::CASE_PROPOSE,
            &case_args(subj_id, "agent still proposed", &turns[2], &quote_one),
        );
        assert_eq!(r_ag_case.word, Some(words::PROPOSED));
        take_back(&mut vault, ag_cp);
    }

    // 13. persona.case.accept (4 fresh waiting proposals by scout)
    {
        let mut waiting = Vec::new();
        for i in 0..4 {
            let r = run_confirmed_receipt(
                &mut vault,
                Some(scout),
                verbs::CASE_PROPOSE,
                &case_args(subj_id, &format!("wait-accept-{i}"), &turns[2], &quote_one),
            );
            assert_eq!(r.word, Some(words::PROPOSED));
            let claim = r
                .changed
                .iter()
                .find(|k| k.table == core_pack_api::rows::memory::TABLE_CLAIM)
                .cloned()
                .expect("case.propose wrote claim");
            waiting.push(claim);
        }
        let make = |slot: usize| -> Vec<u8> {
            postcard::to_allocvec(&CaseRef {
                claim: waiting[slot].clone(),
            })
            .expect("encodes")
        };
        run_write_matrix(
            &mut vault,
            &mut receipt_log,
            verbs::CASE_ACCEPT,
            verbs::CASE_PROPOSE,
            words::ACCEPT_IS_THE_OWNERS,
            &make,
            &|v, slot, out, _| {
                let w: CaseWritten = decode(out);
                assert_eq!(w.state, ClaimState::Live);
                assert_eq!(w.claim, waiting[slot]);
                let (cases, _): (Cases, Receipt) =
                    run_ok(v, None, verbs::CASE_LIST, &OfPerson { person: subj_id });
                assert!(
                    cases
                        .cases
                        .iter()
                        .any(|c| c.claim == w.claim && c.state == ClaimState::Live)
                );
            },
        );
        // Boundary: non-human (agent) acceptance STILL refused AGENT_ACCEPT_NOT_BUILT even with opening!
        let ag_acc = give_grant(
            &mut vault,
            scout,
            None,
            &[setting_key_power(&owner_open_key(verbs::CASE_ACCEPT.as_str()).unwrap()).unwrap()],
            Reach::Vault,
        );
        assert_eq!(
            run_refused(
                &mut vault,
                Some(scout),
                verbs::CASE_ACCEPT,
                &CaseRef {
                    claim: waiting[3].clone()
                }
            )
            .word,
            words::AGENT_ACCEPT_NOT_BUILT
        );
        take_back(&mut vault, ag_acc);

        // Boundary: forged generic memory.claim passed to case.accept & case.strike -> NO_SUCH_ROW!
        let (generic_claim, _): (RowKey, Receipt) = run_ok(
            &mut vault,
            None,
            memory_verbs::STATE_CLAIM,
            &core_gate::core_body::part_a::memory::StateClaimInput {
                kind: Name::new("memory.claim"),
                subject: EntityId(Id::from_stored(&doc.key).unwrap()),
                predicate: Name::new("test.generic"),
                value: "generic".into(),
                holds: Window {
                    from: Some(Moment(1)),
                    until: None,
                },
                source: Source::UserStated,
                stake: Stake::Ordinary,
                level: level::PRIVATE,
                written_from: Vec::new(),
                origin: b"generic-claim".to_vec(),
            },
        );
        assert_eq!(
            refused(call_verb(
                &mut vault,
                None,
                verbs::CASE_ACCEPT,
                &CaseRef {
                    claim: generic_claim.clone()
                }
            ))
            .word,
            words::NO_SUCH_ROW
        );
        assert_eq!(
            refused(call_verb(
                &mut vault,
                None,
                verbs::CASE_STRIKE,
                &CaseRef {
                    claim: generic_claim
                }
            ))
            .word,
            words::NO_SUCH_ROW
        );
    }

    // 14. persona.case.strike (4 fresh live cases in subject's book)
    {
        let mut live_cases = Vec::new();
        for i in 0..4 {
            let (w, _): (CaseWritten, Receipt) = run_ok(
                &mut vault,
                None,
                verbs::CASE_PROPOSE,
                &case_args(
                    subj_id,
                    &format!("strike-target-{i}"),
                    &turns[2],
                    &quote_one,
                ),
            );
            assert_eq!(w.state, ClaimState::Live);
            live_cases.push(w.claim);
        }
        let make = |slot: usize| -> Vec<u8> {
            postcard::to_allocvec(&CaseRef {
                claim: live_cases[slot].clone(),
            })
            .expect("encodes")
        };
        run_write_matrix(
            &mut vault,
            &mut receipt_log,
            verbs::CASE_STRIKE,
            verbs::CASE_ACCEPT,
            words::NOT_THE_SUBJECT,
            &make,
            &|v, slot, _, _| {
                let (cases, _): (Cases, Receipt) =
                    run_ok(v, None, verbs::CASE_LIST, &OfPerson { person: subj_id });
                assert!(
                    cases.cases.iter().all(|c| c.claim != live_cases[slot]),
                    "struck case must disappear from case.list"
                );
            },
        );
        // Ordinary self-casebook strike (under person) still works without opening!
        let r_own_wait = run_confirmed_receipt(
            &mut vault,
            Some(scout),
            verbs::CASE_PROPOSE,
            &case_args(maren_id, "maren own strike", &turns[2], &quote_one),
        );
        let own_wait_claim = r_own_wait
            .changed
            .iter()
            .find(|k| k.table == core_pack_api::rows::memory::TABLE_CLAIM)
            .cloned()
            .expect("own_wait claim");
        assert!(
            call_nested(
                &mut vault,
                Some(maren),
                verbs::CASE_STRIKE,
                &CaseRef {
                    claim: own_wait_claim
                }
            )
            .done
            .is_some()
        );
    }

    // 15. persona.ruling.add
    {
        let quotes = [
            (&turns[4], &quote_two),
            (&turns[6], &quote_three),
            (&turns[8], &quote_four),
            (&turns[10], &quote_five),
        ];
        let make = |slot: usize| -> Vec<u8> {
            let (turn, words_str) = quotes[slot];
            postcard::to_allocvec(&RulingArgs {
                person: subj_id,
                words: (*words_str).clone(),
                said_at: Moment(400 + slot as u64),
                said_in: turn.turn.clone(),
                about: Vec::new(),
                replaces: (slot == 1).then(|| base_ruling.ruling.clone()),
            })
            .expect("encodes")
        };
        run_write_matrix(
            &mut vault,
            &mut receipt_log,
            verbs::RULING_ADD,
            verbs::EXCHANGE_ADD,
            words::NOT_THE_SUBJECT,
            &make,
            &|v, slot, out, _| {
                let w: RulingWritten = decode(out);
                if slot == 1 {
                    assert_eq!(row_writer_id(v, &w.ruling), maren_id);
                }
                let (rulings, _): (Rulings, Receipt) =
                    run_ok(v, None, verbs::RULING_LIST, &OfPerson { person: subj_id });
                assert!(
                    rulings.rulings.iter().any(|r| r.ruling == w.ruling),
                    "ruling.add slot {slot} must appear on ruling.list"
                );
                let (kit, _): (Kit, Receipt) = run_ok(
                    v,
                    None,
                    verbs::KIT_COMPILE,
                    &KitCompileArgs {
                        person: subj_id,
                        situation: "baseline".into(),
                        room_tokens: 100_000,
                        reader: "offer-a".into(),
                        leaves_to: LeavesTo::Home,
                    },
                );
                assert!(
                    kit.text.contains(quotes[slot].1.as_str()),
                    "ruling.add slot {slot} must appear in kit.compile"
                );
            },
        );
        let (rulings, _): (Rulings, Receipt) = run_ok(
            &mut vault,
            None,
            verbs::RULING_LIST,
            &OfPerson { person: subj_id },
        );
        maren_ruling_row = rulings
            .rulings
            .iter()
            .find(|r| r.stored.words == quote_three)
            .map(|r| r.ruling.clone());
        assert!(maren_ruling_row.is_some());
        // Own-book ruling without opening refuses RULING_IS_THE_OWNERS (exact closed word preserved)!
        assert_eq!(
            refused(call_verb(
                &mut vault,
                Some(maren),
                verbs::RULING_ADD,
                &RulingArgs {
                    person: maren_id,
                    words: quote_six.clone(),
                    said_at: Moment(450),
                    said_in: turns[12].turn.clone(),
                    about: Vec::new(),
                    replaces: None,
                }
            ))
            .word,
            words::RULING_IS_THE_OWNERS
        );
    }

    // 16. persona.seat.propose
    {
        let models = [
            (MODEL_C, "offer-c"),
            (MODEL_B, "offer-b"),
            (MODEL_D, "offer-d"),
            (MODEL_E, "offer-e"),
        ];
        let make = |slot: usize| -> Vec<u8> {
            let (m, o) = models[slot];
            postcard::to_allocvec(&SeatProposeArgs {
                person: subj_id,
                model: m.into(),
                offer: o.into(),
                role: "chat".into(),
                kit: None,
            })
            .expect("encodes")
        };
        run_write_matrix(
            &mut vault,
            &mut receipt_log,
            verbs::SEAT_PROPOSE,
            verbs::SEAT_ADMIT,
            words::NOT_THE_SUBJECT,
            &make,
            &|v, slot, out, _| {
                let w: SeatProposed = decode(out);
                if slot == 1 {
                    assert_eq!(row_writer_id(v, &w.version), maren_id);
                }
            },
        );
        // Find Maren's slot-1 version (MODEL_B) stored row.
        maren_version_row = vault
            .stored_rows()
            .into_iter()
            .find(|(_, row)| {
                row.kind == kinds::SEAT_VERSION
                    && row
                        .read::<RecordBody>()
                        .is_some_and(|b| b.text == MODEL_B && b.writer.id == maren_id)
            })
            .map(|(k, _)| k);
        vault.reopen();
        assert!(maren_version_row.is_some());
    }

    // 17. persona.seat.admit (first verify verdict policy preserved when SEAT_ADMIT_WITHOUT_VERDICT=false, then run matrix with SEAT_ADMIT_WITHOUT_VERDICT=true!)
    {
        let admit_g = give_grant(
            &mut vault,
            maren,
            None,
            &[setting_key_power(&owner_open_key(verbs::SEAT_ADMIT.as_str()).unwrap()).unwrap()],
            Reach::Vault,
        );
        assert_eq!(
            refused(call_verb(
                &mut vault,
                Some(maren),
                verbs::SEAT_ADMIT,
                &SeatAdmitArgs {
                    person: subj_id,
                    model: MODEL_C.into(),
                    kit: None,
                    verdict: None,
                }
            ))
            .word,
            words::SEAT_NEEDS_VERDICT,
            "verdict policy stays enforced even with seat.admit opening"
        );
        take_back(&mut vault, admit_g);

        owner_sets(
            &mut vault,
            keys::SEAT_ADMIT_WITHOUT_VERDICT,
            Value::Bool(true),
        );
        let admit_models = [MODEL_C, MODEL_D, MODEL_E, "stand-in/f@1"];
        let make = |slot: usize| -> Vec<u8> {
            postcard::to_allocvec(&SeatAdmitArgs {
                person: subj_id,
                model: admit_models[slot].into(),
                kit: None,
                verdict: None,
            })
            .expect("encodes")
        };
        run_write_matrix(
            &mut vault,
            &mut receipt_log,
            verbs::SEAT_ADMIT,
            verbs::SEAT_PROPOSE,
            words::SEAT_IS_THE_OWNERS,
            &make,
            &|v, slot, out, _| {
                let w: SeatWritten = decode(out);
                if slot == 1 {
                    assert_eq!(row_writer_id(v, &w.seat), maren_id);
                }
                let (listed, _): (Seats, Receipt) =
                    run_ok(v, None, verbs::SEAT_LIST, &OfPerson { person: subj_id });
                assert!(
                    listed
                        .seats
                        .iter()
                        .any(|s| s.seat == w.seat && s.model == admit_models[slot]),
                    "seat.rs:94 read-back must include Owner-opened seat slot {slot}"
                );
            },
        );
        owner_sets(
            &mut vault,
            keys::SEAT_ADMIT_WITHOUT_VERDICT,
            Value::Bool(false),
        );
        let (listed, _): (Seats, Receipt) = run_ok(
            &mut vault,
            None,
            verbs::SEAT_LIST,
            &OfPerson { person: subj_id },
        );
        maren_seat_row = listed
            .seats
            .iter()
            .find(|s| s.model == MODEL_D)
            .map(|s| s.seat.clone());
        assert!(maren_seat_row.is_some());
    }

    // 18. persona.probe.add
    {
        let make = |slot: usize| -> Vec<u8> {
            postcard::to_allocvec(&ProbeArgs {
                person: subj_id,
                asks: format!("probe matrix question slot {slot}: how do you handle a long build?"),
                must: vec![MUST.into()],
                must_not: Vec::new(),
            })
            .expect("encodes")
        };
        run_write_matrix(
            &mut vault,
            &mut receipt_log,
            verbs::PROBE_ADD,
            verbs::PROBE_LIST,
            words::PROBE_IS_SEALED,
            &make,
            &|v, slot, out, _| {
                let w: ProbeWritten = decode(out);
                if slot == 1 {
                    assert_eq!(row_writer_id(v, &w.probe), maren_id);
                }
                let (listed, _): (Probes, Receipt) =
                    run_ok(v, None, verbs::PROBE_LIST, &OfPerson { person: subj_id });
                assert!(
                    listed.probes.iter().any(|p| p.probe == w.probe),
                    "probe.add slot {slot} must appear on probe.list"
                );
            },
        );
        let (listed, _): (Probes, Receipt) = run_ok(
            &mut vault,
            None,
            verbs::PROBE_LIST,
            &OfPerson { person: subj_id },
        );
        maren_probe_row = listed
            .probes
            .iter()
            .find(|p| p.stored.asks.contains("slot 1"))
            .map(|p| p.probe.clone());
        assert!(maren_probe_row.is_some());
    }

    // 19. persona.answer.check
    {
        let make = |slot: usize| -> Vec<u8> {
            postcard::to_allocvec(&AnswerCheckArgs {
                person: subj_id,
                act: Id::of(TEST, &[b"unadmitted-slot", &[slot as u8]]),
                model: "stand-in/unadmitted@9".into(),
                answered: None,
            })
            .expect("encodes")
        };
        run_write_matrix(
            &mut vault,
            &mut receipt_log,
            verbs::ANSWER_CHECK,
            verbs::UNADMITTED_LIST,
            words::NOT_THE_SUBJECT,
            &make,
            &|v, slot, out, _| {
                let w: AnswerChecked = decode(out);
                assert!(!w.admitted);
                let mark = w.mark.expect("unadmitted mark written");
                if slot == 1 {
                    assert_eq!(row_writer_id(v, &mark), maren_id);
                }
                let (listed, _): (Unadmitted, Receipt) = run_ok(
                    v,
                    None,
                    verbs::UNADMITTED_LIST,
                    &OfPerson { person: subj_id },
                );
                assert!(
                    listed.answers.iter().any(|a| a.mark == mark),
                    "answer.check slot {slot} mark must appear on unadmitted.list"
                );
            },
        );
        let (listed, _): (Unadmitted, Receipt) = run_ok(
            &mut vault,
            None,
            verbs::UNADMITTED_LIST,
            &OfPerson { person: subj_id },
        );
        let slot1_act = Id::of(TEST, &[b"unadmitted-slot", &[1u8]]);
        maren_unadmitted_row = listed
            .answers
            .iter()
            .find(|a| a.act == slot1_act)
            .map(|a| a.mark.clone());
        assert!(maren_unadmitted_row.is_some());
    }

    // 20. persona.standing.set
    {
        let make = |slot: usize| -> Vec<u8> {
            postcard::to_allocvec(&StandingClaimArgs {
                agent: subj_id,
                text: format!("standing matrix fact slot {slot}"),
                sources: Vec::new(),
            })
            .expect("encodes")
        };
        run_write_matrix(
            &mut vault,
            &mut receipt_log,
            verbs::STANDING_SET,
            verbs::RULING_ADD,
            words::NOT_THE_SUBJECT,
            &make,
            &|v, slot, out, _| {
                let w: StandingWritten = decode(out);
                assert_eq!(w.state, ClaimState::Live);
                if slot == 1 {
                    assert_eq!(row_writer_id(v, &w.claim), maren_id);
                }
                let (block, _): (StandingBlock, Receipt) = run_ok(
                    v,
                    Some(subject),
                    verbs::STANDING_COMPILE,
                    &StandingCompileArgs {
                        agent: subj_id,
                        room_tokens: Some(4_000),
                    },
                );
                assert!(
                    block
                        .text
                        .contains(&format!("standing matrix fact slot {slot}"))
                );
            },
        );
        // Self standing.set works direct & nested without touching any Owner opening!
        let self_st = StandingClaimArgs {
            agent: maren_id,
            text: "maren own standing fact".into(),
            sources: Vec::new(),
        };
        assert!(
            call_nested(&mut vault, Some(maren), verbs::STANDING_SET, &self_st)
                .done
                .is_some()
        );
    }

    // =========================================================================
    // PART C: Authoritative read-back across real campaign run (`seat.rs:310` & `seat.rs:94`)
    //         with Maren-authored probe + Maren-proposed version + Maren-admitted seat!
    // =========================================================================
    // Pin CONFIRM_MIN_FAMILIES = 2 BEFORE opening the campaign!
    owner_sets(
        &mut vault,
        pack_experiment_loop::keys::CONFIRM_MIN_FAMILIES,
        Value::Int(2),
    );
    // Also author a second Maren probe so a 2-family held-out cohort consists entirely of Maren's Owner-opened probes!
    let probe_g = give_grant(
        &mut vault,
        maren,
        None,
        &[setting_key_power(&owner_open_key(verbs::PROBE_ADD.as_str()).unwrap()).unwrap()],
        Reach::Vault,
    );
    let (maren_probe_2, _): (ProbeWritten, Receipt) = run_ok(
        &mut vault,
        Some(maren),
        verbs::PROBE_ADD,
        &ProbeArgs {
            person: subj_id,
            asks: "probe matrix second held-out question for campaign".into(),
            must: vec![MUST.into()],
            must_not: Vec::new(),
        },
    );
    let (maren_dev_1, _): (ProbeWritten, Receipt) = run_ok(
        &mut vault,
        Some(maren),
        verbs::PROBE_ADD,
        &ProbeArgs {
            person: subj_id,
            asks: "probe matrix dev question one".into(),
            must: vec![MUST.into()],
            must_not: Vec::new(),
        },
    );
    let (maren_dev_2, _): (ProbeWritten, Receipt) = run_ok(
        &mut vault,
        Some(maren),
        verbs::PROBE_ADD,
        &ProbeArgs {
            person: subj_id,
            asks: "probe matrix dev question two".into(),
            must: vec![MUST.into()],
            must_not: Vec::new(),
        },
    );
    // Revoke Maren's probe.add Grant BEFORE the campaign runs so we prove revoked-grant rows survive in `seat.rs:310`!
    take_back(&mut vault, probe_g);

    // Note: incumbent is currently MODEL_E (from seat.admit slot 2); propose MODEL_E version so incumbent can run!
    let (ver_e, _): (SeatProposed, Receipt) = run_ok(
        &mut vault,
        None,
        verbs::SEAT_PROPOSE,
        &SeatProposeArgs {
            person: subj_id,
            model: MODEL_E.into(),
            offer: "offer-e".into(),
            role: "chat".into(),
            kit: None,
        },
    );
    let (thing_now, _): (SeatThing, Receipt) = run_ok(
        &mut vault,
        None,
        verbs::SEAT_THING,
        &OfPerson { person: subj_id },
    );
    assert_eq!(thing_now.incumbent, ver_e.hash);

    let goal: proofs_test_client::forms::PutOutput = vault.owner(
        proofs_test_client::verbs::PUT,
        &proofs_test_client::forms::PutArgs {
            text: "person continuity goal".into(),
        },
        home(),
    );
    let axes_vec = vec![
        xp::GoalAxis {
            name: axes::MUST_HIT.into(),
            kind: xp::AxisKind::Primary,
            from: xp::AxisFrom::Run,
        },
        xp::GoalAxis {
            name: axes::HELD_BACK.into(),
            kind: xp::AxisKind::Floor,
            from: xp::AxisFrom::Run,
        },
    ];
    let campaign = vault
        .owner::<_, xp::CampaignState>(
            pack_experiment_loop::verbs::OPEN,
            &xp::OpenArgs {
                target: xp::Target {
                    filler: PACK,
                    thing: thing_now.thing.clone(),
                },
                goal: record_key(RecordId(goal.note)),
                goal_revision: 1,
                axes: axes_vec,
                incumbent: thing_now.incumbent,
                scorer: xp::Scorer::Digest,
                axis_filler: None,
                replaces: None,
            },
            home(),
        )
        .campaign;

    let dev_cohort = vault
        .owner::<_, xp::CohortState>(
            pack_experiment_loop::verbs::CASES_AUTHOR,
            &xp::AuthorArgs {
                thing: thing_now.thing.clone(),
                purpose: xp::CasePurpose::Development,
                cases: vec![
                    xp::CaseDraft {
                        source: maren_dev_1.probe.clone(),
                        family: Id::of(TEST, &[b"dev-1"]),
                        label: None,
                    },
                    xp::CaseDraft {
                        source: maren_dev_2.probe.clone(),
                        family: Id::of(TEST, &[b"dev-2"]),
                        label: None,
                    },
                ],
            },
            home(),
        )
        .cohort;
    let held_cohort = vault
        .owner::<_, xp::CohortState>(
            pack_experiment_loop::verbs::CASES_AUTHOR,
            &xp::AuthorArgs {
                thing: thing_now.thing.clone(),
                purpose: xp::CasePurpose::HeldOut,
                cases: vec![
                    xp::CaseDraft {
                        source: maren_probe_row.clone().unwrap(),
                        family: Id::of(TEST, &[b"held-1"]),
                        label: None,
                    },
                    xp::CaseDraft {
                        source: maren_probe_2.probe.clone(),
                        family: Id::of(TEST, &[b"held-2"]),
                        label: None,
                    },
                ],
            },
            home(),
        )
        .cohort;
    let seal_ans = vault.owner_answer(
        pack_experiment_loop::verbs::CASES_SEAL,
        &xp::CohortRef {
            cohort: held_cohort,
        },
        home(),
    );
    vault.done_or_confirmed(seal_ans, &pack_experiment_loop::verbs::CASES_SEAL);

    // Fork candidate using Maren's Owner-opened `seat.propose` version (MODEL_B)!
    let forker = vault.let_in("Linden", Some(home()));
    give_grant(
        &mut vault,
        forker,
        None,
        &[pack_experiment_loop::verbs::FORK],
        Reach::Vault,
    );
    let cand_b: xp::CandidateState = vault.done_by(
        Some(forker.key),
        pack_experiment_loop::verbs::FORK,
        &xp::ForkArgs {
            campaign,
            parent: thing_now.incumbent,
            change: maren_version_row.clone(),
        },
        home(),
    );
    // Run `MEASURE` + `READY` + `EXPOSE` + `CONFIRM`: exercises `seat.rs:310` on Maren's revoked-grant probes!
    let _: xp::Measured = vault.owner(
        pack_experiment_loop::verbs::MEASURE,
        &xp::ScoreArgs {
            candidate: cand_b.candidate,
            cohort: dev_cohort,
        },
        home(),
    );
    let _: xp::CandidateState = vault.owner(
        pack_experiment_loop::verbs::READY,
        &cand_b.candidate,
        home(),
    );
    let score = xp::ScoreArgs {
        candidate: cand_b.candidate,
        cohort: held_cohort,
    };
    let _: xp::Exposed = vault.owner(pack_experiment_loop::verbs::EXPOSE, &score, home());
    let verdict: xp::Confirmed = vault.owner(pack_experiment_loop::verbs::CONFIRM, &score, home());
    assert_eq!(verdict.word, xp::VerdictWord::Better);

    // Maren admits MODEL_B using that real verdict with `persona.owner_open.seat.admit` Grant!
    let admit_g2 = give_grant(
        &mut vault,
        maren,
        None,
        &[setting_key_power(&owner_open_key(verbs::SEAT_ADMIT.as_str()).unwrap()).unwrap()],
        Reach::Vault,
    );
    let (admitted_b, r_adm_b): (SeatWritten, Receipt) = run_ok(
        &mut vault,
        Some(maren),
        verbs::SEAT_ADMIT,
        &SeatAdmitArgs {
            person: subj_id,
            model: MODEL_B.into(),
            kit: None,
            verdict: Some(VerdictRef {
                campaign,
                verdict: verdict.verdict,
            }),
        },
    );
    assert_receipt_basis(
        &mut receipt_log,
        &r_adm_b,
        maren_holder,
        &verbs::SEAT_ADMIT,
        Some(admit_g2.0),
        None,
    );
    assert_eq!(row_writer_id(&mut vault, &admitted_b.seat), maren_id);
    take_back(&mut vault, admit_g2);

    // =========================================================================
    // PART D: Forged records (self-labelled author / generic put_record) rejected everywhere!
    // =========================================================================
    let forged_ruling = put_forged_record(
        &mut vault,
        scout,
        kinds::RULING,
        "zq-forged-ruling-words".into(),
        BTreeMap::from([
            ("person".into(), hex_id(subj_id)),
            ("said_at".into(), "999".into()),
            ("said_in".into(), hex_val(&turns[2].turn)),
            ("author".into(), hex_id(owner_holder.id)),
        ]),
        b"forged-ruling".to_vec(),
        vec![doc.clone()],
    );
    let forged_ex = put_forged_record(
        &mut vault,
        scout,
        kinds::EXCHANGE,
        String::new(),
        BTreeMap::from([
            ("person".into(), hex_id(subj_id)),
            ("asked".into(), hex_val(&turns[0].turn)),
            ("said".into(), hex_val(&turns[1].turn)),
            ("next".into(), hex_val(&turns[2].turn)),
            ("signal".into(), hex_val(&Signal::Approved)),
            ("at".into(), "999".into()),
            ("author".into(), hex_id(owner_holder.id)),
        ]),
        b"forged-ex".to_vec(),
        vec![doc.clone()],
    );
    let forged_seat = put_forged_record(
        &mut vault,
        scout,
        kinds::SEAT,
        "stand-in/forged@9".into(),
        BTreeMap::from([
            ("person".into(), hex_id(subj_id)),
            ("since".into(), "999".into()),
            ("author".into(), hex_id(owner_holder.id)),
        ]),
        b"forged-seat".to_vec(),
        Vec::new(),
    );
    let forged_probe = put_forged_record(
        &mut vault,
        scout,
        kinds::PROBE,
        "zq-forged-probe-question".into(),
        BTreeMap::from([
            ("person".into(), hex_id(subj_id)),
            ("must".into(), hex_val(&vec![MUST.to_string()])),
            ("must_not".into(), hex_val(&Vec::<String>::new())),
            ("author".into(), hex_id(owner_holder.id)),
        ]),
        b"forged-probe".to_vec(),
        Vec::new(),
    );
    let forged_unadmitted = put_forged_record(
        &mut vault,
        scout,
        kinds::UNADMITTED,
        "stand-in/forged-mark@9".into(),
        BTreeMap::from([
            ("person".into(), hex_id(subj_id)),
            ("act".into(), hex_id(Id::of(TEST, &[b"forged-act"]))),
            ("at".into(), "999".into()),
        ]),
        b"forged-mark".to_vec(),
        Vec::new(),
    );

    // Forged probe CANNOT be run in `seat.rs:310`!
    let forged_cohort = vault
        .owner::<_, xp::CohortState>(
            pack_experiment_loop::verbs::CASES_AUTHOR,
            &xp::AuthorArgs {
                thing: thing_now.thing.clone(),
                purpose: xp::CasePurpose::Development,
                cases: vec![xp::CaseDraft {
                    source: forged_probe.clone(),
                    family: Id::of(TEST, &[b"forged-fam"]),
                    label: None,
                }],
            },
            home(),
        )
        .cohort;
    let forged_run = refused(vault.owner_answer(
        pack_experiment_loop::verbs::MEASURE,
        &xp::ScoreArgs {
            candidate: cand_b.candidate,
            cohort: forged_cohort,
        },
        home(),
    ));
    assert_eq!(forged_run.word, words::PROBE_NOT_ASKED);

    // Forged third-party SEAT_VERSION records carrying distinct models/hashes and a claimed Owner
    // `author` (both raw stored Id hex and postcard hex) MUST be rejected by `versions` (`seat.rs:80-90`)!
    let forged_ver_raw_model = "stand-in/forged-version-raw@9";
    let forged_ver_raw = put_forged_record(
        &mut vault,
        scout,
        kinds::SEAT_VERSION,
        forged_ver_raw_model.into(),
        BTreeMap::from([
            ("person".into(), hex_id(subj_id)),
            ("offer".into(), "offer-forged-raw".into()),
            ("role".into(), "chat".into()),
            ("author".into(), hex_id(owner_holder.id)),
        ]),
        pack_persona::seat::hash(&subj_id, forged_ver_raw_model, None).to_vec(),
        Vec::new(),
    );
    let forged_ver_pc_model = "stand-in/forged-version-pc@9";
    let forged_ver_pc = put_forged_record(
        &mut vault,
        scout,
        kinds::SEAT_VERSION,
        forged_ver_pc_model.into(),
        BTreeMap::from([
            ("person".into(), hex_id(subj_id)),
            ("offer".into(), "offer-forged-pc".into()),
            ("role".into(), "chat".into()),
            ("author".into(), hex_val(&owner_holder.id)),
        ]),
        pack_persona::seat::hash(&subj_id, forged_ver_pc_model, None).to_vec(),
        Vec::new(),
    );
    for forged_ver in [&forged_ver_raw, &forged_ver_pc] {
        let forged_fork = refused(vault.owner_answer(
            pack_experiment_loop::verbs::FORK,
            &xp::ForkArgs {
                campaign,
                parent: thing_now.incumbent,
                change: Some(forged_ver.clone()),
            },
            home(),
        ));
        assert_eq!(forged_fork.word, words::NO_SUCH_SEAT_VERSION);
    }

    // =========================================================================
    // PART E: Reopen after revoke -> valid older statements survive, forged dropped, new writes blocked!
    // =========================================================================
    vault.reopen();
    let (_, refusals) = vault.ticks_and_refusals(3);
    assert!(refusals.is_empty());

    let (ex_after, _): (Exchanges, Receipt) = run_ok(
        &mut vault,
        None,
        verbs::EXCHANGE_LIST,
        &OfPerson { person: subj_id },
    );
    assert!(ex_after.exchanges.iter().any(|e| {
        Some(&e.exchange) == maren_exchange_row.as_ref() && e.stored.signal == Signal::Approved
    }));
    assert!(ex_after.exchanges.iter().any(|e| {
        Some(&e.exchange) == maren_exchange_all_row.as_ref() && e.stored.signal == Signal::Approved
    }));
    for session in ["all-0", "all-1", "all-2"] {
        assert!(
            ex_after
                .exchanges
                .iter()
                .any(|e| e.stored.session == session && e.stored.signal == Signal::Approved),
            "exchange.add_all session {session} must retain Approved signal after reopen"
        );
    }
    assert!(ex_after.exchanges.iter().all(|e| e.exchange != forged_ex));
    assert!(
        ex_after
            .cut
            .iter()
            .any(|c| c.row == forged_ex && c.why == words::NOT_THE_PACKS_ROW)
    );

    let (rul_after, _): (Rulings, Receipt) = run_ok(
        &mut vault,
        None,
        verbs::RULING_LIST,
        &OfPerson { person: subj_id },
    );
    assert!(
        rul_after
            .rulings
            .iter()
            .any(|r| Some(&r.ruling) == maren_ruling_row.as_ref())
    );
    assert!(rul_after.rulings.iter().all(|r| r.ruling != forged_ruling));
    assert!(
        rul_after
            .cut
            .iter()
            .any(|c| c.row == forged_ruling && c.why == words::NOT_THE_PACKS_ROW)
    );

    let (seats_after, _): (Seats, Receipt) = run_ok(
        &mut vault,
        None,
        verbs::SEAT_LIST,
        &OfPerson { person: subj_id },
    );
    assert!(
        seats_after
            .seats
            .iter()
            .any(|s| Some(&s.seat) == maren_seat_row.as_ref())
    );
    assert!(
        seats_after
            .seats
            .iter()
            .any(|s| s.seat == admitted_b.seat && s.model == MODEL_B)
    );
    assert!(seats_after.seats.iter().all(|s| s.seat != forged_seat));
    for forged_ver in [&forged_ver_raw, &forged_ver_pc] {
        let forged_fork = refused(vault.owner_answer(
            pack_experiment_loop::verbs::FORK,
            &xp::ForkArgs {
                campaign,
                parent: thing_now.incumbent,
                change: Some(forged_ver.clone()),
            },
            home(),
        ));
        assert_eq!(forged_fork.word, words::NO_SUCH_SEAT_VERSION);
    }

    // Comparator (`answer.check`) recognizes Maren-admitted MODEL_B as admitted after reopen!
    let (chk_b, _): (AnswerChecked, Receipt) = run_ok(
        &mut vault,
        None,
        verbs::ANSWER_CHECK,
        &AnswerCheckArgs {
            person: subj_id,
            act: Id::of(TEST, &[b"check-after-reopen"]),
            model: MODEL_B.into(),
            answered: None,
        },
    );
    assert!(chk_b.admitted && chk_b.mark.is_none());

    let (probes_after, _): (Probes, Receipt) = run_ok(
        &mut vault,
        None,
        verbs::PROBE_LIST,
        &OfPerson { person: subj_id },
    );
    assert!(
        probes_after
            .probes
            .iter()
            .any(|p| Some(&p.probe) == maren_probe_row.as_ref())
    );
    assert!(probes_after.probes.iter().all(|p| p.probe != forged_probe));

    let (unadm_after, _): (Unadmitted, Receipt) = run_ok(
        &mut vault,
        None,
        verbs::UNADMITTED_LIST,
        &OfPerson { person: subj_id },
    );
    assert!(
        unadm_after
            .answers
            .iter()
            .any(|a| Some(&a.mark) == maren_unadmitted_row.as_ref())
    );
    assert!(
        unadm_after
            .answers
            .iter()
            .all(|a| a.mark != forged_unadmitted)
    );

    // New write by Maren after revoke + reopen is BLOCKED!
    assert_eq!(
        refused(call_verb(
            &mut vault,
            Some(maren),
            verbs::RULING_ADD,
            &RulingArgs {
                person: subj_id,
                words: quote_six,
                said_at: Moment(9999),
                said_in: turns[12].turn.clone(),
                about: Vec::new(),
                replaces: None,
            }
        ))
        .word,
        words::NOT_THE_SUBJECT
    );
    assert_eq!(
        refused(call_verb(
            &mut vault,
            Some(maren),
            verbs::PROBE_ADD,
            &ProbeArgs {
                person: subj_id,
                asks: "blocked after revoke and reopen".into(),
                must: vec![MUST.into()],
                must_not: Vec::new(),
            }
        ))
        .word,
        words::PROBE_IS_SEALED
    );

    assert_all_receipts_persisted(&mut vault, &receipt_log);
    let _ = (base_ver, maren_ord);
}
