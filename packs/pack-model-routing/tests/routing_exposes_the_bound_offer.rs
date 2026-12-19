//! Integration and property tests for `pack-model-routing`'s pure linked [`WindowCodec`]:
//! winning-row catalogue resolution, exact `call -> rung -> slot` proofs across all direct,
//! walked, fallback, and choice entries, refusal of alias substitution and extra/malformed tails,
//! and atomic fragment validation/projection in survivor order.

use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::grant::Holder;
use core_pack_api::decls::setting::Value;
use core_pack_api::leave::{Facts, Group, Input, Plan, Reason, Report, Source, WindowCodec};
use core_pack_api::rows::memory::{
    Filter, Found, MemoryCalls, NewRecord, Query, RecordId, Seen, WriteContext,
};
use core_pack_api::rows::scope::{Axis, Moment, Place, ScopeValue};
use core_pack_api::rows::store::{
    Batch, BlobHash, ByteRange, Draft, KindDecl, Row, RowKey, Stamp, View,
};
use core_pack_api::{
    ActContext, ActInput, BoundEnvelope, CompiledBody, CoreCalls, InnerCall, PortAnswer, PortCall,
    SettingsInForce,
};
use pack_model_routing::forms::{
    AttemptAsked, Bind, CacheWindows, CallAsked, CallKind, ChooseAsked, Failure, FailureClass,
    Finish, Here, ImageContent, Locality, LoginHandle, Message, Model, ModelAbility,
    ModelDescribed, ModelHere, ModelLimits, OWN_SERVER_ONLY_PARAM, OfferRow, PaidBy, Part, Prices,
    Provider, Role, Route, RungAsked, SlotAnswer, SlotRequest, SlotRequestOnRoute, Terminal,
    ToolSpec, raw_controls_admitted, route_name_of,
};
use pack_model_routing::{ModelBody, body, keys, kinds, model_facts, port, verbs};
use proptest::prelude::*;
use serde::Serialize;
use std::cell::{Ref, RefCell};
use std::collections::BTreeMap;

fn id(tag: &str) -> Id {
    Id::of(Purpose::new("test.routing.bound.offer"), &[tag.as_bytes()])
}

fn stamp(tag: &str, when: u64) -> Stamp {
    Stamp {
        who: id(&format!("who.{tag}")),
        when: Moment(when),
        basis: id(&format!("basis.{tag}")),
        machine: id(&format!("machine.{tag}")),
    }
}

fn encode<T: Serialize>(value: &T) -> Vec<u8> {
    postcard::to_allocvec(value).expect("plain test data encodes")
}

fn named_key(kind: Name, name: &str, place: &Place) -> RowKey {
    let mut bytes = name.as_bytes().to_vec();
    bytes.push(0);
    bytes.extend(encode(place));
    RowKey::new(kind, bytes)
}

fn fill_key(place: &Place) -> RowKey {
    RowKey::new(kinds::FILL, encode(place))
}

fn named_row<T: Serialize>(
    kind: Name,
    name: &str,
    place: Place,
    value: &T,
    tag: &str,
    when: u64,
) -> (RowKey, Row) {
    let key = named_key(kind.clone(), name, &place);
    Draft::in_form(key, kind, place, value)
        .expect("stored form encodes")
        .stamped(&stamp(tag, when))
}

fn fill_row(place: Place, act: Id, tag: &str, when: u64) -> (RowKey, Row) {
    Draft::of(fill_key(&place), kinds::FILL, place, &act).stamped(&stamp(tag, when))
}

fn source_of(entry: &(RowKey, Row)) -> Source {
    Source {
        key: entry.0.clone(),
        revision: entry.1.version(),
    }
}

fn all_kinds() -> Vec<CallKind> {
    vec![
        CallKind::Generate,
        CallKind::Embed,
        CallKind::Rerank,
        CallKind::Tag,
        CallKind::Score,
        CallKind::Transcribe,
        CallKind::Speak,
        CallKind::Image,
    ]
}

fn all_codecs(prefix: &str) -> BTreeMap<CallKind, String> {
    all_kinds()
        .into_iter()
        .map(|kind| (kind, format!("{prefix}.{kind:?}").to_ascii_lowercase()))
        .collect()
}

fn sample_model(model_id: &str, abilities: Vec<ModelAbility>) -> Model {
    Model {
        id: model_id.to_string(),
        kinds: all_kinds(),
        takes_images: true,
        takes_audio: true,
        context_tokens: 128_000,
        max_output_tokens: 4_096,
        prices: Prices::default(),
        descriptions: [
            "short".to_string(),
            "medium text".to_string(),
            "longer model text".to_string(),
            "longest model description".to_string(),
        ],
        scores: Vec::new(),
        retires_at: None,
        abilities,
    }
}

fn sample_provider(
    name: &str,
    filler: Name,
    host: Option<&str>,
    login: Option<LoginHandle>,
) -> Provider {
    Provider {
        name: name.to_string(),
        filler,
        locality: Locality::OnDevice,
        host: host.map(str::to_string),
        base_path: "/v1".to_string(),
        login,
        codecs: all_codecs(name),
        requests_a_minute: 60,
        cache: CacheWindows::default(),
        prepaid: false,
        sends_output_cap: true,
        max_output_tokens: 2_048,
    }
}

fn sample_offer(
    name: &str,
    model: &str,
    provider: &str,
    wire_model: &str,
    outside_agent: bool,
) -> OfferRow {
    OfferRow {
        name: name.to_string(),
        model: model.to_string(),
        provider: provider.to_string(),
        wire_model: wire_model.to_string(),
        kinds: all_kinds(),
        paid: PaidBy::Free,
        outside_agent,
    }
}

fn sample_here(
    filler: Name,
    wire_models: &[&str],
    seen_at: u64,
    serve_keeps_no_answer: bool,
) -> Here {
    Here {
        filler,
        models: wire_models
            .iter()
            .map(|wire| ModelHere {
                model: (*wire).to_string(),
                ready: true,
                kinds: all_kinds(),
            })
            .collect(),
        seen_at: Moment(seen_at),
        serve_keeps_no_answer,
    }
}

#[derive(Clone, Default)]
struct MemView {
    rows: BTreeMap<RowKey, Row>,
}

impl MemView {
    fn from_entries(entries: &[(RowKey, Row)]) -> Self {
        let mut rows = BTreeMap::new();
        for (key, row) in entries {
            rows.insert(key.clone(), row.clone());
        }
        Self { rows }
    }
}

impl View for MemView {
    fn get(&self, key: &RowKey) -> Option<Row> {
        self.rows.get(key).cloned()
    }

    fn scan(&self, table: &Name, prefix: &[u8]) -> Vec<(Vec<u8>, Row)> {
        self.rows
            .iter()
            .filter(|(key, _)| key.table == *table && key.key.starts_with(prefix))
            .map(|(key, row)| (key.key.clone(), row.clone()))
            .collect()
    }

    fn seq(&self) -> u64 {
        1
    }
}

struct StubMemory;

impl MemoryCalls for StubMemory {
    fn put_record(
        &self,
        _: &dyn View,
        _: &KindDecl,
        _: &WriteContext,
        _: NewRecord,
    ) -> Result<(RecordId, Batch), Refusal> {
        unreachable!("no memory writes in routing test")
    }
    fn archive(&self, _: &dyn View, _: &WriteContext, _: &RowKey) -> Result<Batch, Refusal> {
        unreachable!("no memory writes in routing test")
    }
    fn read_row(&self, _: &dyn View, _: &RowKey) -> Option<Row> {
        None
    }
    fn read_rows(&self, _: &dyn View, _: &Name, _: &Filter, _: usize) -> Vec<Seen> {
        Vec::new()
    }
    fn plain_search(&self, _: &dyn View, _: &Query) -> Vec<Found> {
        Vec::new()
    }
}

#[derive(Clone, Debug)]
struct CapturedRung {
    attempt_verb: Name,
    attempt_args: Vec<u8>,
}

#[derive(Clone, Debug)]
struct CapturedSlot {
    port: Name,
    operation: Name,
    filler: Name,
    request_bytes: Vec<u8>,
    bound: BoundEnvelope,
}

struct CaptureCore<'a> {
    body: &'a ModelBody,
    cx: ActContext,
    view: RefCell<MemView>,
    memory: StubMemory,
    rungs: RefCell<Vec<CapturedRung>>,
    slots: RefCell<Vec<CapturedSlot>>,
    slot_answers: RefCell<Vec<SlotAnswer>>,
}

impl<'a> CaptureCore<'a> {
    fn new(
        body: &'a ModelBody,
        cx: ActContext,
        view: MemView,
        slot_answers: Vec<SlotAnswer>,
    ) -> Self {
        Self {
            body,
            cx,
            view: RefCell::new(view),
            memory: StubMemory,
            rungs: RefCell::new(Vec::new()),
            slots: RefCell::new(Vec::new()),
            slot_answers: RefCell::new(slot_answers),
        }
    }

    #[track_caller]
    fn checked_slots(
        &self,
        kind: CallKind,
        expected_bound: &(RowKey, Row),
    ) -> Ref<'_, Vec<CapturedSlot>> {
        let slots = self.slots.borrow();
        for slot in slots.iter() {
            assert_eq!((&slot.port, &slot.operation), (&port::SLOT, &port::SERVE));
            assert_eq!(slot.bound.row, expected_bound.0);
            assert_eq!(slot.bound.revision, expected_bound.1.version());
            let sent: SlotRequestOnRoute =
                postcard::from_bytes(&slot.request_bytes).expect("captured slot request decodes");
            assert_eq!(sent.request.kind, kind);
        }
        slots
    }

    fn apply_batch(&self, batch: &core_pack_api::rows::store::Batch) {
        let mut view = self.view.borrow_mut();
        for want in &batch.wants {
            match want {
                core_pack_api::rows::store::Want::Put(draft) => {
                    let (key, row) = draft.clone().stamped(&stamp("batch", self.cx.at.0));
                    view.rows.insert(key, row);
                }
                core_pack_api::rows::store::Want::Delete(key) => {
                    view.rows.remove(key);
                }
                core_pack_api::rows::store::Want::Owe { .. } => {}
            }
        }
    }
}

impl CoreCalls for CaptureCore<'_> {
    fn call_verb(&self, verb: &Name, input: &[u8]) -> InnerCall {
        let args = postcard::from_bytes::<ActInput>(input)
            .expect("valid ActInput")
            .args;
        if verbs::ATTEMPTS.contains(verb) {
            self.rungs.borrow_mut().push(CapturedRung {
                attempt_verb: verb.clone(),
                attempt_args: args,
            });
        }
        let snapshot = self.view.borrow().clone();
        match self.body.call(verb, &self.cx, &snapshot, input, self) {
            Ok(answer) => {
                self.apply_batch(&answer.batch);
                InnerCall::Done(answer.output)
            }
            Err(refusal) => InnerCall::Refused(refusal),
        }
    }

    fn call_port(
        &self,
        call: &PortCall,
        request: &[u8],
        bound: Option<&BoundEnvelope>,
    ) -> PortAnswer {
        self.slots.borrow_mut().push(CapturedSlot {
            port: call.port.clone(),
            operation: call.operation.clone(),
            filler: call.filler.clone().expect("attempt selects a filler"),
            request_bytes: request.to_vec(),
            bound: bound.cloned().expect("attempt binds an envelope"),
        });
        let answer = {
            let mut queue = self.slot_answers.borrow_mut();
            if queue.is_empty() {
                served_ok("ok")
            } else {
                queue.remove(0)
            }
        };
        PortAnswer::Answered(encode(&answer))
    }

    fn fill_outcome(&self, _call: &PortCall) -> Option<PortAnswer> {
        None
    }

    fn stage_blob(&self, _bytes: &[u8]) -> Result<BlobHash, Refusal> {
        unreachable!("no blobs staged")
    }

    fn read_blob(
        &self,
        _view: &dyn View,
        _row: &RowKey,
        _hash: &BlobHash,
        _range: ByteRange,
    ) -> Result<Vec<u8>, Refusal> {
        unreachable!("no blobs read")
    }

    fn memory(&self) -> &dyn MemoryCalls {
        &self.memory
    }
}

fn served_ok(text: &str) -> SlotAnswer {
    SlotAnswer::Served {
        parts: vec![Part::Text {
            text: text.to_string(),
            signature: None,
        }],
        terminal: Terminal {
            finish: Finish::Stop,
            usage: None,
            model_answered: None,
            partial: None,
        },
    }
}

fn act_context(place: Place, roles: &[(&str, &[&str])]) -> ActContext {
    let mut role_map = BTreeMap::new();
    for (role, offers) in roles {
        role_map.insert(
            (*role).to_string(),
            Value::List(
                offers
                    .iter()
                    .map(|offer| Value::Text((*offer).to_string()))
                    .collect(),
            ),
        );
    }
    let mut settings: SettingsInForce = BTreeMap::new();
    settings.insert(keys::ROLES, Value::Map(role_map));
    let actor = id("actor.owner");
    ActContext {
        actor: Holder::person(actor),
        for_whom: Holder::person(actor),
        place,
        settings,
        at: Moment(10_000),
        act: id("act.call"),
        scope: ScopeValue::nothing(actor, Moment(10_000)),
    }
}

fn resolve_payload(
    entry_verb: &Name,
    entry_args: &[u8],
    admitted_offer: &str,
    attempt_verb: &Name,
    attempt_args: &[u8],
    selected_filler: &Name,
    slot_bytes: &[u8],
) -> Vec<u8> {
    encode(&(
        entry_verb.clone(),
        entry_args.to_vec(),
        admitted_offer.to_string(),
        attempt_verb.clone(),
        attempt_args.to_vec(),
        selected_filler.clone(),
        slot_bytes.to_vec(),
    ))
}

fn rich_call(role: &str, voice: Option<&str>) -> CallAsked {
    let mut params = BTreeMap::new();
    params.insert("temperature".to_string(), "0.2".to_string());
    params.insert("tool_choice".to_string(), "\"auto\"".to_string());
    params.insert(OWN_SERVER_ONLY_PARAM.to_string(), "[\"top_k\"]".to_string());
    params.insert("top_k".to_string(), "40".to_string());
    CallAsked {
        bind: Bind::Role(role.to_string()),
        messages: vec![
            Message {
                role: Role::User,
                parts: vec![
                    Part::Text {
                        text: "inspect media".to_string(),
                        signature: None,
                    },
                    Part::Image {
                        media_type: "image/png".to_string(),
                        image: ImageContent::Base64 {
                            data: "aGVsbG8=".to_string(),
                        },
                    },
                    Part::Image {
                        media_type: "image/jpeg".to_string(),
                        image: ImageContent::Url {
                            url: "https://media.example/ref.jpg".to_string(),
                        },
                    },
                    Part::Audio {
                        media_type: "audio/wav".to_string(),
                        data: "UklGRg==".to_string(),
                    },
                ],
            },
            Message {
                role: Role::Assistant,
                parts: vec![Part::ToolCall {
                    call_id: "call-1".to_string(),
                    name: "lookup".to_string(),
                    input: "{\"q\":\"v\"}".to_string(),
                    signature: None,
                }],
            },
            Message {
                role: Role::Tool,
                parts: vec![Part::ToolResult {
                    call_id: "call-1".to_string(),
                    output: "{\"hit\":1}".to_string(),
                    is_error: false,
                }],
            },
        ],
        tools: vec![ToolSpec {
            name: "lookup".to_string(),
            description: "look up a value".to_string(),
            input_schema: "{\"type\":\"object\"}".to_string(),
        }],
        params,
        schema: Some("{\"type\":\"object\",\"properties\":{\"ok\":{\"type\":\"boolean\"}}}".into()),
        deadline: Some(Moment(50_000)),
        nobody_waits: true,
        voice: voice.map(str::to_string),
    }
}

fn plan_for(count: u32) -> Plan {
    Plan {
        recipe: Name::new("model.call"),
        groups: (0..count)
            .map(|occ| Group {
                part: Name::new("model.fragment"),
                occurrence: occ,
                root: Input::Ingress(occ),
                dependencies: Vec::new(),
            })
            .collect(),
        marks: Vec::new(),
        work: Vec::new(),
    }
}

struct Fixture {
    outer: Place,
    inner: Place,
    sibling: Place,
    filler_alpha: Name,
    filler_beta: Name,
    filler_local: Name,
    offer_alpha_outer: (RowKey, Row),
    offer_alpha_inner: (RowKey, Row),
    offer_beta: (RowKey, Row),
    offer_local: (RowKey, Row),
    offer_outside: (RowKey, Row),
    provider_alpha_outer: (RowKey, Row),
    provider_alpha_inner: (RowKey, Row),
    provider_beta: (RowKey, Row),
    provider_local: (RowKey, Row),
    model_alpha_outer: (RowKey, Row),
    model_alpha_inner: (RowKey, Row),
    model_beta: (RowKey, Row),
    model_local: (RowKey, Row),
    here_alpha_old: (RowKey, Row),
    here_alpha_new: (RowKey, Row),
    here_local_old: (RowKey, Row),
    here_local_new: (RowKey, Row),
    turn_outer: (RowKey, Row),
    turn_inner: (RowKey, Row),
}

impl Fixture {
    fn build() -> Self {
        let world = id("world.primary");
        let outer = Place::whole_world(world);
        let inner = Place {
            project: Axis::One(id("project.alpha")),
            ..outer
        };
        let sibling = Place {
            project: Axis::One(id("project.sibling")),
            ..outer
        };
        let filler_alpha = Name::new("filler.alpha");
        let filler_beta = Name::new("filler.beta");
        let filler_local = Name::new("filler.local");
        let full_abilities = vec![
            ModelAbility::ToolCalling,
            ModelAbility::ToolResults,
            ModelAbility::JsonResponse,
        ];
        let login_alpha = LoginHandle {
            login: id("login.alpha"),
            account: id("account.alpha"),
        };

        let offer_alpha_outer = named_row(
            kinds::OFFER,
            "offer-alpha",
            outer,
            &sample_offer("offer-alpha", "fam/alpha", "prov-alpha", "alpha-old", false),
            "offer-alpha-outer",
            1,
        );
        let offer_alpha_inner = named_row(
            kinds::OFFER,
            "offer-alpha",
            inner,
            &sample_offer("offer-alpha", "fam/alpha", "prov-alpha", "alpha-v2", false),
            "offer-alpha-inner",
            2,
        );
        let offer_beta = named_row(
            kinds::OFFER,
            "offer-beta",
            outer,
            &sample_offer("offer-beta", "fam/beta", "prov-beta", "beta-v1", false),
            "offer-beta",
            3,
        );
        let offer_local = named_row(
            kinds::OFFER,
            "offer-local",
            outer,
            &sample_offer("offer-local", "fam/local", "prov-local", "local-v1", false),
            "offer-local",
            4,
        );
        let offer_outside = named_row(
            kinds::OFFER,
            "offer-outside",
            outer,
            &sample_offer(
                "offer-outside",
                "fam/alpha",
                "prov-alpha",
                "alpha-ext",
                true,
            ),
            "offer-outside",
            5,
        );
        let provider_alpha_outer = named_row(
            kinds::PROVIDER,
            "prov-alpha",
            outer,
            &sample_provider(
                "prov-alpha",
                filler_alpha.clone(),
                Some("old.alpha.example"),
                None,
            ),
            "prov-alpha-outer",
            6,
        );
        let provider_alpha_inner = named_row(
            kinds::PROVIDER,
            "prov-alpha",
            inner,
            &sample_provider(
                "prov-alpha",
                filler_alpha.clone(),
                Some("new.alpha.example"),
                Some(login_alpha),
            ),
            "prov-alpha-inner",
            7,
        );
        let provider_beta = named_row(
            kinds::PROVIDER,
            "prov-beta",
            outer,
            &sample_provider(
                "prov-beta",
                filler_beta.clone(),
                Some("api.beta.example"),
                None,
            ),
            "prov-beta",
            8,
        );
        let provider_local = named_row(
            kinds::PROVIDER,
            "prov-local",
            outer,
            &sample_provider("prov-local", filler_local.clone(), None, None),
            "prov-local",
            9,
        );
        let model_alpha_outer = named_row(
            kinds::MODEL,
            "fam/alpha",
            outer,
            &sample_model("fam/alpha", vec![ModelAbility::JsonResponse]),
            "model-alpha-outer",
            10,
        );
        let model_alpha_inner = named_row(
            kinds::MODEL,
            "fam/alpha",
            inner,
            &sample_model("fam/alpha", full_abilities.clone()),
            "model-alpha-inner",
            11,
        );
        let model_beta = named_row(
            kinds::MODEL,
            "fam/beta",
            outer,
            &sample_model("fam/beta", full_abilities.clone()),
            "model-beta",
            12,
        );
        let model_local = named_row(
            kinds::MODEL,
            "fam/local",
            outer,
            &sample_model("fam/local", full_abilities),
            "model-local",
            13,
        );
        let here_alpha_old = named_row(
            kinds::HERE,
            filler_alpha.as_str(),
            outer,
            &sample_here(filler_alpha.clone(), &["alpha-v2"], 50, false),
            "here-alpha-old",
            14,
        );
        let here_alpha_new = named_row(
            kinds::HERE,
            filler_alpha.as_str(),
            sibling,
            &sample_here(filler_alpha.clone(), &["alpha-v2"], 90, true),
            "here-alpha-new",
            15,
        );
        let here_local_old = named_row(
            kinds::HERE,
            filler_local.as_str(),
            outer,
            &sample_here(filler_local.clone(), &[], 40, false),
            "here-local-old",
            16,
        );
        let here_local_new = named_row(
            kinds::HERE,
            filler_local.as_str(),
            sibling,
            &sample_here(filler_local.clone(), &["local-v1"], 120, true),
            "here-local-new",
            17,
        );
        let turn_outer = fill_row(outer, id("act.turn.outer"), "turn-outer", 18);
        let turn_inner = fill_row(inner, id("act.turn.inner"), "turn-inner", 19);

        Self {
            outer,
            inner,
            sibling,
            filler_alpha,
            filler_beta,
            filler_local,
            offer_alpha_outer,
            offer_alpha_inner,
            offer_beta,
            offer_local,
            offer_outside,
            provider_alpha_outer,
            provider_alpha_inner,
            provider_beta,
            provider_local,
            model_alpha_outer,
            model_alpha_inner,
            model_beta,
            model_local,
            here_alpha_old,
            here_alpha_new,
            here_local_old,
            here_local_new,
            turn_outer,
            turn_inner,
        }
    }

    fn base_entries(&self, with_inner_turn: bool) -> Vec<(RowKey, Row)> {
        let mut entries = vec![
            self.offer_alpha_outer.clone(),
            self.offer_alpha_inner.clone(),
            self.offer_beta.clone(),
            self.offer_local.clone(),
            self.offer_outside.clone(),
            self.provider_alpha_outer.clone(),
            self.provider_alpha_inner.clone(),
            self.provider_beta.clone(),
            self.provider_local.clone(),
            self.model_alpha_outer.clone(),
            self.model_alpha_inner.clone(),
            self.model_beta.clone(),
            self.model_local.clone(),
            self.here_alpha_old.clone(),
            self.here_alpha_new.clone(),
            self.here_local_old.clone(),
            self.here_local_new.clone(),
            self.turn_outer.clone(),
        ];
        if with_inner_turn {
            entries.push(self.turn_inner.clone());
        }
        // Unrelated sibling offer row that must be ignored at `self.inner`.
        entries.push(named_row(
            kinds::OFFER,
            "offer-alpha",
            self.sibling,
            &sample_offer(
                "offer-alpha",
                "fam/beta",
                "prov-beta",
                "sibling-wire",
                false,
            ),
            "offer-alpha-sibling",
            20,
        ));
        entries
    }
}

fn verify_direct_kind(
    model_body: &ModelBody,
    codec: &dyn WindowCodec,
    fx: &Fixture,
    kind: CallKind,
    with_turn: bool,
) {
    let call = rich_call("chat", Some("prov-alpha/nova"));
    let entries = fx.base_entries(with_turn);
    let view = MemView::from_entries(&entries);
    let cx = act_context(fx.inner, &[("chat", &["offer-alpha"])]);
    let expected_bound = if with_turn {
        &fx.turn_inner
    } else {
        &fx.offer_alpha_inner
    };
    for (verb, expected_report) in [
        (verbs::ATTEMPT_FREE, None),
        (
            verbs::ATTEMPT_FREE_UNKEPT,
            Some(source_of(&fx.here_alpha_new)),
        ),
    ] {
        let asked = AttemptAsked {
            offer: "offer-alpha".to_string(),
            kind,
            call: call.clone(),
            ends_when_held: !with_turn,
        };
        let entry_args = encode(&asked);
        let frame = ActInput {
            args: entry_args.clone(),
            ..ActInput::default()
        }
        .encode();
        let core = CaptureCore::new(model_body, cx.clone(), view.clone(), vec![served_ok("hi")]);
        model_body
            .call(&verb, &cx, &view, &frame, &core)
            .expect("direct attempt succeeds");

        let slots = core.checked_slots(kind, expected_bound);
        assert_eq!(slots.len(), 1);
        let slot = &slots[0];
        let payload = resolve_payload(
            &verb,
            &entry_args,
            "offer-alpha",
            &verb,
            &entry_args,
            &slot.filler,
            &slot.request_bytes,
        );
        let facts = codec
            .resolve(&fx.inner, &payload, &entries)
            .unwrap_or_else(|| {
                panic!("direct {verb} failed to resolve {kind:?} (turn: {with_turn})")
            });
        assert_eq!(
            facts,
            Facts {
                offer: source_of(&fx.offer_alpha_inner),
                provider: source_of(&fx.provider_alpha_inner),
                model: source_of(&fx.model_alpha_inner),
                report: expected_report,
                turn: with_turn.then(|| source_of(&fx.turn_inner)),
            }
        );

        // Direct attempt with walked marker or trailing byte must be refused.
        let mut with_walk_marker = entry_args.clone();
        with_walk_marker.push(1);
        let bad_walked = resolve_payload(
            &verb,
            &with_walk_marker,
            "offer-alpha",
            &verb,
            &with_walk_marker,
            &slot.filler,
            &slot.request_bytes,
        );
        assert!(codec.resolve(&fx.inner, &bad_walked, &entries).is_none());

        let mut with_zero_tail = entry_args.clone();
        with_zero_tail.push(0);
        let bad_zero = resolve_payload(
            &verb,
            &with_zero_tail,
            "offer-alpha",
            &verb,
            &with_zero_tail,
            &slot.filler,
            &slot.request_bytes,
        );
        assert!(codec.resolve(&fx.inner, &bad_zero, &entries).is_none());
    }
}

fn verify_direct_entries(model_body: &ModelBody, codec: &dyn WindowCodec, fx: &Fixture) {
    for kind in all_kinds() {
        verify_direct_kind(model_body, codec, fx, kind, true);
        verify_direct_kind(model_body, codec, fx, kind, false);
    }

    // Outside-agent offer is allowed on direct attempt, refused on walked entry.
    let outside_asked = AttemptAsked {
        offer: "offer-outside".to_string(),
        kind: CallKind::Generate,
        call: rich_call("chat", None),
        ends_when_held: false,
    };
    let entry_args = encode(&outside_asked);
    let entries = fx.base_entries(false);
    let view = MemView::from_entries(&entries);
    let cx = act_context(fx.inner, &[("chat", &["offer-outside"])]);
    let core = CaptureCore::new(model_body, cx.clone(), view.clone(), vec![served_ok("ext")]);
    model_body
        .call(
            &verbs::ATTEMPT_FREE,
            &cx,
            &view,
            &ActInput {
                args: entry_args.clone(),
                ..ActInput::default()
            }
            .encode(),
            &core,
        )
        .expect("direct outside_agent succeeds");
    let slots = core.checked_slots(outside_asked.kind, &fx.offer_outside);
    assert_eq!(slots.len(), 1);
    let slot = &slots[0];
    let direct_payload = resolve_payload(
        &verbs::ATTEMPT_FREE,
        &entry_args,
        "offer-outside",
        &verbs::ATTEMPT_FREE,
        &entry_args,
        &slot.filler,
        &slot.request_bytes,
    );
    assert_eq!(
        codec.resolve(&fx.inner, &direct_payload, &entries),
        Some(Facts {
            offer: source_of(&fx.offer_outside),
            provider: source_of(&fx.provider_alpha_inner),
            model: source_of(&fx.model_alpha_inner),
            report: None,
            turn: None,
        })
    );

    let walked_outside_rung = RungAsked {
        offer: "offer-outside".to_string(),
        kind: CallKind::Generate,
        call: outside_asked.call.clone(),
        ends_when_held: false,
        rung_of_walk: true,
    };
    let walked_outside_payload = resolve_payload(
        &verbs::GENERATE,
        &encode(&outside_asked.call),
        "offer-outside",
        &verbs::ATTEMPT_FREE,
        &encode(&walked_outside_rung),
        &slot.filler,
        &slot.request_bytes,
    );
    assert!(
        codec
            .resolve(&fx.inner, &walked_outside_payload, &entries)
            .is_none()
    );
}

fn verify_walked_and_fallback(model_body: &ModelBody, codec: &dyn WindowCodec, fx: &Fixture) {
    // Every verb in verbs::CALLS (all 11: 8 kinds + 3 unkept twins).
    for (verb, expected_kind) in verbs::CALLS {
        let unkept = verbs::UNKEPT_CALLS.contains(&verb);
        let voice = if expected_kind == CallKind::Speak {
            Some("prov-alpha/soprano")
        } else {
            None
        };
        let call = rich_call("chat", voice);
        let entry_args = encode(&call);
        let entries = fx.base_entries(true);
        let view = MemView::from_entries(&entries);
        let cx = act_context(fx.inner, &[("chat", &["offer-alpha"])]);
        let core = CaptureCore::new(
            model_body,
            cx.clone(),
            view.clone(),
            vec![served_ok("{\"ok\":true}")],
        );
        let frame = ActInput {
            args: entry_args.clone(),
            ..ActInput::default()
        }
        .encode();
        model_body
            .call(&verb, &cx, &view, &frame, &core)
            .unwrap_or_else(|err| panic!("walked {verb} failed: {err}"));

        let rungs = core.rungs.borrow();
        let slots = core.checked_slots(expected_kind, &fx.turn_inner);
        assert_eq!(
            (rungs.len(), slots.len()),
            (1, 1),
            "one rung+slot for {verb}"
        );
        let expected_attempt = if unkept {
            verbs::ATTEMPT_FREE_UNKEPT
        } else {
            verbs::ATTEMPT_FREE
        };
        assert_eq!(rungs[0].attempt_verb, expected_attempt);

        let payload = resolve_payload(
            &verb,
            &entry_args,
            "offer-alpha",
            &rungs[0].attempt_verb,
            &rungs[0].attempt_args,
            &slots[0].filler,
            &slots[0].request_bytes,
        );
        let facts = codec
            .resolve(&fx.inner, &payload, &entries)
            .unwrap_or_else(|| panic!("resolve failed for {verb}"));
        assert_eq!(
            facts,
            Facts {
                offer: source_of(&fx.offer_alpha_inner),
                provider: source_of(&fx.provider_alpha_inner),
                model: source_of(&fx.model_alpha_inner),
                report: unkept.then(|| source_of(&fx.here_alpha_new)),
                turn: Some(source_of(&fx.turn_inner)),
            }
        );

        // Wrong kept/unkept attempt verb must fail.
        let wrong_attempt = if unkept {
            verbs::ATTEMPT_FREE
        } else {
            verbs::ATTEMPT_FREE_UNKEPT
        };
        let wrong_payload = resolve_payload(
            &verb,
            &entry_args,
            "offer-alpha",
            &wrong_attempt,
            &rungs[0].attempt_args,
            &slots[0].filler,
            &slots[0].request_bytes,
        );
        assert!(codec.resolve(&fx.inner, &wrong_payload, &entries).is_none());
    }

    // Fallback walk: offer-alpha fails with ServerError, falls back to hostless offer-local.
    let call = rich_call("chat", None);
    let entry_args = encode(&call);
    let entries = fx.base_entries(true);
    let view = MemView::from_entries(&entries);
    let cx = act_context(fx.inner, &[("chat", &["offer-alpha", "offer-local"])]);
    let core = CaptureCore::new(
        model_body,
        cx.clone(),
        view.clone(),
        vec![
            SlotAnswer::Failed(Failure::of(FailureClass::ServerError)),
            served_ok("{\"ok\":true}"),
        ],
    );
    model_body
        .call(
            &verbs::GENERATE,
            &cx,
            &view,
            &ActInput {
                args: entry_args.clone(),
                ..ActInput::default()
            }
            .encode(),
            &core,
        )
        .expect("fallback walk succeeds");

    let rungs = core.rungs.borrow();
    let slots = core.checked_slots(CallKind::Generate, &fx.turn_inner);
    assert_eq!((rungs.len(), slots.len()), (2, 2));

    let payload_first = resolve_payload(
        &verbs::GENERATE,
        &entry_args,
        "offer-alpha",
        &rungs[0].attempt_verb,
        &rungs[0].attempt_args,
        &slots[0].filler,
        &slots[0].request_bytes,
    );
    let first_facts = codec
        .resolve(&fx.inner, &payload_first, &entries)
        .expect("first rung resolves");
    assert_eq!(first_facts.offer, source_of(&fx.offer_alpha_inner));
    assert_eq!(first_facts.report, None);
    assert_eq!(first_facts.turn, Some(source_of(&fx.turn_inner)));

    let payload_second = resolve_payload(
        &verbs::GENERATE,
        &entry_args,
        "offer-local",
        &rungs[1].attempt_verb,
        &rungs[1].attempt_args,
        &slots[1].filler,
        &slots[1].request_bytes,
    );
    let second_facts = codec
        .resolve(&fx.inner, &payload_second, &entries)
        .expect("hostless fallback rung resolves");
    assert_eq!(
        second_facts,
        Facts {
            offer: source_of(&fx.offer_local),
            provider: source_of(&fx.provider_local),
            model: source_of(&fx.model_local),
            report: Some(source_of(&fx.here_local_new)),
            turn: Some(source_of(&fx.turn_inner)),
        }
    );

    // Cross-binding admitted offer 0 with slot/attempt 1 must fail.
    let cross = resolve_payload(
        &verbs::GENERATE,
        &entry_args,
        "offer-alpha",
        &rungs[1].attempt_verb,
        &rungs[1].attempt_args,
        &slots[1].filler,
        &slots[1].request_bytes,
    );
    assert!(codec.resolve(&fx.inner, &cross, &entries).is_none());
}

fn verify_choose_entry(model_body: &ModelBody, codec: &dyn WindowCodec, fx: &Fixture) {
    let choose_asked = ChooseAsked {
        task: "pick the fast model".to_string(),
        models: vec![
            ModelDescribed {
                model: "fam/alpha".to_string(),
                description: "fast model".to_string(),
            },
            ModelDescribed {
                model: "fam/beta".to_string(),
                description: "large model".to_string(),
            },
        ],
    };
    let entry_args = encode(&choose_asked);
    let entries = fx.base_entries(true);
    let view = MemView::from_entries(&entries);
    let cx = act_context(fx.inner, &[("choose", &["offer-alpha"])]);
    let core = CaptureCore::new(
        model_body,
        cx.clone(),
        view.clone(),
        vec![served_ok("{\"model\":\"fam/alpha\",\"effort\":\"low\"}")],
    );
    model_body
        .call(
            &verbs::CHOOSE,
            &cx,
            &view,
            &ActInput {
                args: entry_args.clone(),
                ..ActInput::default()
            }
            .encode(),
            &core,
        )
        .expect("choose succeeds");

    let rungs = core.rungs.borrow();
    let slots = core.checked_slots(CallKind::Generate, &fx.turn_inner);
    assert_eq!((rungs.len(), slots.len()), (1, 1));
    let payload = resolve_payload(
        &verbs::CHOOSE,
        &entry_args,
        "offer-alpha",
        &rungs[0].attempt_verb,
        &rungs[0].attempt_args,
        &slots[0].filler,
        &slots[0].request_bytes,
    );
    let facts = codec
        .resolve(&fx.inner, &payload, &entries)
        .expect("choose resolves");
    assert_eq!(facts.offer, source_of(&fx.offer_alpha_inner));
    assert_eq!(facts.report, None);
    assert_eq!(facts.turn, Some(source_of(&fx.turn_inner)));

    // Verify expected messages match choice_messages and tampering task fails.
    let mut tampered = choose_asked.clone();
    tampered.task = "tampered task".to_string();
    let bad_task = resolve_payload(
        &verbs::CHOOSE,
        &encode(&tampered),
        "offer-alpha",
        &rungs[0].attempt_verb,
        &rungs[0].attempt_args,
        &slots[0].filler,
        &slots[0].request_bytes,
    );
    assert!(codec.resolve(&fx.inner, &bad_task, &entries).is_none());

    // Choose is always kept; unkept attempt verb must fail.
    let bad_unkept = resolve_payload(
        &verbs::CHOOSE,
        &entry_args,
        "offer-alpha",
        &verbs::ATTEMPT_FREE_UNKEPT,
        &rungs[0].attempt_args,
        &slots[0].filler,
        &slots[0].request_bytes,
    );
    assert!(codec.resolve(&fx.inner, &bad_unkept, &entries).is_none());
    assert_eq!(
        model_facts::choice_messages(&choose_asked.task, &choose_asked.models).len(),
        2
    );
}

fn verify_resolve_refusals(codec: &dyn WindowCodec, fx: &Fixture) {
    let call = rich_call("chat", None);
    let entry_args = encode(&call);
    let rung = RungAsked {
        offer: "offer-alpha".to_string(),
        kind: CallKind::Generate,
        call: call.clone(),
        ends_when_held: false,
        rung_of_walk: true,
    };
    let attempt_args = encode(&rung);
    let model = sample_model(
        "fam/alpha",
        vec![
            ModelAbility::ToolCalling,
            ModelAbility::ToolResults,
            ModelAbility::JsonResponse,
        ],
    );
    let limits = ModelLimits {
        provider_max_output_tokens: 2_048,
        ..ModelLimits::of(&model)
    };
    let mut wire_params = BTreeMap::new();
    wire_params.insert("temperature".to_string(), "0.2".to_string());
    wire_params.insert("tool_choice".to_string(), "\"auto\"".to_string());
    let valid_slot = SlotRequestOnRoute {
        request: SlotRequest {
            kind: CallKind::Generate,
            model: "alpha-v2".to_string(),
            route: Route {
                provider: "prov-alpha".to_string(),
                codec: "prov-alpha.generate".to_string(),
                host: Some("new.alpha.example".to_string()),
                base_path: "/v1".to_string(),
                login: Some(LoginHandle {
                    login: id("login.alpha"),
                    account: id("account.alpha"),
                }),
            },
            messages: call.messages.clone(),
            tools: call.tools.clone(),
            params: wire_params,
            provider_options: BTreeMap::new(),
            schema: call.schema.clone(),
            deadline: call.deadline,
            limits,
            voice: None,
            raw_controls: raw_controls_admitted(&limits),
        },
        route_name: route_name_of("offer-alpha"),
    };
    let slot_bytes = encode(&valid_slot);
    let base_entries = fx.base_entries(true);
    let good_payload = resolve_payload(
        &verbs::GENERATE,
        &entry_args,
        "offer-alpha",
        &verbs::ATTEMPT_FREE,
        &attempt_args,
        &fx.filler_alpha,
        &slot_bytes,
    );
    assert!(
        codec
            .resolve(&fx.inner, &good_payload, &base_entries)
            .is_some()
    );

    // 1. Trailing extra byte on resolve input, entry_args, attempt_args, slot_bytes.
    let mut tailed_input = good_payload.clone();
    tailed_input.push(0xAA);
    assert!(
        codec
            .resolve(&fx.inner, &tailed_input, &base_entries)
            .is_none()
    );

    let mut tailed_slot = slot_bytes.clone();
    tailed_slot.push(0);
    let bad_slot_tail = resolve_payload(
        &verbs::GENERATE,
        &entry_args,
        "offer-alpha",
        &verbs::ATTEMPT_FREE,
        &attempt_args,
        &fx.filler_alpha,
        &tailed_slot,
    );
    assert!(
        codec
            .resolve(&fx.inner, &bad_slot_tail, &base_entries)
            .is_none()
    );

    // 2. Trailing route_name suffix tampered (proof is not the trailing string).
    let mut wrong_route = valid_slot.clone();
    wrong_route.route_name = route_name_of("offer-beta");
    let bad_route = resolve_payload(
        &verbs::GENERATE,
        &entry_args,
        "offer-alpha",
        &verbs::ATTEMPT_FREE,
        &attempt_args,
        &fx.filler_alpha,
        &encode(&wrong_route),
    );
    assert!(
        codec
            .resolve(&fx.inner, &bad_route, &base_entries)
            .is_none()
    );

    // 3. Provider options injected or own_server_only leaked into slot.
    let mut with_provider_opt = valid_slot.clone();
    with_provider_opt
        .request
        .provider_options
        .insert("extra".to_string(), "1".to_string());
    let bad_opt = resolve_payload(
        &verbs::GENERATE,
        &entry_args,
        "offer-alpha",
        &verbs::ATTEMPT_FREE,
        &attempt_args,
        &fx.filler_alpha,
        &encode(&with_provider_opt),
    );
    assert!(codec.resolve(&fx.inner, &bad_opt, &base_entries).is_none());

    let mut with_own_only = valid_slot.clone();
    with_own_only
        .request
        .params
        .insert("top_k".to_string(), "40".to_string());
    let bad_own = resolve_payload(
        &verbs::GENERATE,
        &entry_args,
        "offer-alpha",
        &verbs::ATTEMPT_FREE,
        &attempt_args,
        &fx.filler_alpha,
        &encode(&with_own_only),
    );
    assert!(codec.resolve(&fx.inner, &bad_own, &base_entries).is_none());

    // 4. Alias substitution: key name disagrees with body name.
    let mut alias_entries = base_entries.clone();
    let alias_key = named_key(kinds::OFFER, "offer-alias", &fx.inner);
    let alias_row = Draft::in_form(
        alias_key,
        kinds::OFFER,
        fx.inner,
        &sample_offer("offer-alpha", "fam/alpha", "prov-alpha", "alpha-v2", false),
    )
    .expect("in_form")
    .stamped(&stamp("alias", 99));
    alias_entries.push(alias_row);
    assert!(
        codec
            .resolve(&fx.inner, &good_payload, &alias_entries)
            .is_none()
    );

    // 5. Key with extra trailing bytes after place.
    let mut tailed_key_entries = base_entries.clone();
    let mut bad_key = named_key(kinds::OFFER, "offer-alpha", &fx.inner);
    bad_key.key.push(1);
    let bad_key_row = Draft::in_form(
        bad_key,
        kinds::OFFER,
        fx.inner,
        &sample_offer("offer-alpha", "fam/alpha", "prov-alpha", "alpha-v2", false),
    )
    .expect("in_form")
    .stamped(&stamp("tail-key", 100));
    tailed_key_entries.push(bad_key_row);
    assert!(
        codec
            .resolve(&fx.inner, &good_payload, &tailed_key_entries)
            .is_none()
    );

    // 6. Model lacks ToolCalling while call carries raw control tool_choice -> refused.
    let mut no_tool_model_entries: Vec<(RowKey, Row)> = base_entries
        .iter()
        .filter(|(k, _)| k != &fx.model_alpha_inner.0)
        .cloned()
        .collect();
    no_tool_model_entries.push(named_row(
        kinds::MODEL,
        "fam/alpha",
        fx.inner,
        &sample_model("fam/alpha", vec![ModelAbility::JsonResponse]),
        "no-tools",
        101,
    ));
    let mut no_tool_slot = valid_slot.clone();
    let reduced = ModelLimits {
        provider_max_output_tokens: 2_048,
        ..ModelLimits::of(&sample_model("fam/alpha", vec![ModelAbility::JsonResponse]))
    };
    no_tool_slot.request.limits = reduced;
    no_tool_slot.request.raw_controls = raw_controls_admitted(&reduced);
    let bad_raw_ctrl = resolve_payload(
        &verbs::GENERATE,
        &entry_args,
        "offer-alpha",
        &verbs::ATTEMPT_FREE,
        &attempt_args,
        &fx.filler_alpha,
        &encode(&no_tool_slot),
    );
    assert!(
        codec
            .resolve(&fx.inner, &bad_raw_ctrl, &no_tool_model_entries)
            .is_none()
    );

    // 7. Conflicting duplicate RowKey in catalogue -> refused.
    let mut dup_entries = base_entries.clone();
    let conflicting = named_row(
        kinds::OFFER,
        "offer-alpha",
        fx.inner,
        &sample_offer("offer-alpha", "fam/alpha", "prov-alpha", "alpha-v3", false),
        "conflict",
        102,
    );
    dup_entries.push(conflicting);
    assert!(
        codec
            .resolve(&fx.inner, &good_payload, &dup_entries)
            .is_none()
    );

    // 8. Latest Here overrides older Here: if newest says serve_keeps_no_answer=false, unkept fails.
    let mut stale_unkept_entries = base_entries.clone();
    stale_unkept_entries.push(named_row(
        kinds::HERE,
        fx.filler_alpha.as_str(),
        fx.inner,
        &sample_here(fx.filler_alpha.clone(), &["alpha-v2"], 500, false),
        "here-newer-kept",
        103,
    ));
    let unkept_payload = resolve_payload(
        &verbs::GENERATE_UNKEPT,
        &entry_args,
        "offer-alpha",
        &verbs::ATTEMPT_FREE_UNKEPT,
        &attempt_args,
        &fx.filler_alpha,
        &slot_bytes,
    );
    assert!(
        codec
            .resolve(&fx.inner, &unkept_payload, &stale_unkept_entries)
            .is_none()
    );

    // 9a. Wrong selected filler (filler_beta instead of filler_alpha) -> refused.
    let bad_filler = resolve_payload(
        &verbs::GENERATE,
        &entry_args,
        "offer-alpha",
        &verbs::ATTEMPT_FREE,
        &attempt_args,
        &fx.filler_beta,
        &slot_bytes,
    );
    assert!(
        codec
            .resolve(&fx.inner, &bad_filler, &base_entries)
            .is_none()
    );

    // 9b. At outer place, outer rows win (inner shadow is not in force) and outer turn applies.
    let outer_call = CallAsked {
        params: BTreeMap::from([("temperature".to_string(), "0.2".to_string())]),
        ..rich_call("chat", Some("bare-voice"))
    };
    let outer_rung = RungAsked {
        offer: "offer-alpha".to_string(),
        kind: CallKind::Generate,
        call: outer_call.clone(),
        ends_when_held: false,
        rung_of_walk: true,
    };
    let outer_model = sample_model("fam/alpha", vec![ModelAbility::JsonResponse]);
    let outer_limits = ModelLimits {
        provider_max_output_tokens: 2_048,
        ..ModelLimits::of(&outer_model)
    };
    let outer_slot = SlotRequestOnRoute {
        request: SlotRequest {
            kind: CallKind::Generate,
            model: "alpha-old".to_string(),
            route: Route {
                provider: "prov-alpha".to_string(),
                codec: "prov-alpha.generate".to_string(),
                host: Some("old.alpha.example".to_string()),
                base_path: "/v1".to_string(),
                login: None,
            },
            messages: outer_call.messages.clone(),
            tools: outer_call.tools.clone(),
            params: outer_call.params.clone(),
            provider_options: BTreeMap::new(),
            schema: outer_call.schema.clone(),
            deadline: outer_call.deadline,
            limits: outer_limits,
            voice: Some("bare-voice".to_string()),
            raw_controls: raw_controls_admitted(&outer_limits),
        },
        route_name: route_name_of("offer-alpha"),
    };
    let outer_payload = resolve_payload(
        &verbs::GENERATE,
        &encode(&outer_call),
        "offer-alpha",
        &verbs::ATTEMPT_FREE,
        &encode(&outer_rung),
        &fx.filler_alpha,
        &encode(&outer_slot),
    );
    let outer_facts = codec
        .resolve(&fx.outer, &outer_payload, &base_entries)
        .expect("outer place resolves against outer rows");
    assert_eq!(
        outer_facts,
        Facts {
            offer: source_of(&fx.offer_alpha_outer),
            provider: source_of(&fx.provider_alpha_outer),
            model: source_of(&fx.model_alpha_outer),
            report: None,
            turn: Some(source_of(&fx.turn_outer)),
        }
    );

    // 9c. Mismatched <other-provider>/<voice> is refused.
    let bad_voice_call = CallAsked {
        voice: Some("prov-beta/soprano".to_string()),
        ..outer_call.clone()
    };
    let bad_voice_rung = RungAsked {
        call: bad_voice_call.clone(),
        ..outer_rung.clone()
    };
    let mut bad_voice_slot = outer_slot.clone();
    bad_voice_slot.request.voice = Some("prov-beta/soprano".to_string());
    let bad_voice_payload = resolve_payload(
        &verbs::GENERATE,
        &encode(&bad_voice_call),
        "offer-alpha",
        &verbs::ATTEMPT_FREE,
        &encode(&bad_voice_rung),
        &fx.filler_alpha,
        &encode(&bad_voice_slot),
    );
    assert!(
        codec
            .resolve(&fx.outer, &bad_voice_payload, &base_entries)
            .is_none()
    );

    // 9d. Hostless offer requires latest Here ready for wire_model and kind.
    let local_rung = RungAsked {
        offer: "offer-local".to_string(),
        kind: CallKind::Generate,
        call: call.clone(),
        ends_when_held: false,
        rung_of_walk: true,
    };
    let local_model = sample_model(
        "fam/local",
        vec![
            ModelAbility::ToolCalling,
            ModelAbility::ToolResults,
            ModelAbility::JsonResponse,
        ],
    );
    let local_limits = ModelLimits {
        provider_max_output_tokens: 2_048,
        ..ModelLimits::of(&local_model)
    };
    let local_slot = SlotRequestOnRoute {
        request: SlotRequest {
            kind: CallKind::Generate,
            model: "local-v1".to_string(),
            route: Route {
                provider: "prov-local".to_string(),
                codec: "prov-local.generate".to_string(),
                host: None,
                base_path: "/v1".to_string(),
                login: None,
            },
            messages: call.messages.clone(),
            tools: call.tools.clone(),
            params: valid_slot.request.params.clone(),
            provider_options: BTreeMap::new(),
            schema: call.schema.clone(),
            deadline: call.deadline,
            limits: local_limits,
            voice: None,
            raw_controls: raw_controls_admitted(&local_limits),
        },
        route_name: route_name_of("offer-local"),
    };
    let local_payload = resolve_payload(
        &verbs::GENERATE,
        &entry_args,
        "offer-local",
        &verbs::ATTEMPT_FREE,
        &encode(&local_rung),
        &fx.filler_local,
        &encode(&local_slot),
    );
    assert!(
        codec
            .resolve(&fx.inner, &local_payload, &base_entries)
            .is_some()
    );
    let mut not_ready_entries = base_entries.clone();
    not_ready_entries.push(named_row(
        kinds::HERE,
        fx.filler_local.as_str(),
        fx.inner,
        &Here {
            filler: fx.filler_local.clone(),
            models: vec![ModelHere {
                model: "local-v1".to_string(),
                ready: false,
                kinds: all_kinds(),
            }],
            seen_at: Moment(999),
            serve_keeps_no_answer: true,
        },
        "local-not-ready",
        104,
    ));
    assert!(
        codec
            .resolve(&fx.inner, &local_payload, &not_ready_entries)
            .is_none()
    );

    // 9e. Tampered fill turn key with extra tail byte -> refused.
    let mut bad_turn_entries = base_entries.clone();
    let mut tailed_turn_key = fill_key(&fx.inner);
    tailed_turn_key.key.push(0xFF);
    bad_turn_entries.push(
        Draft::of(tailed_turn_key, kinds::FILL, fx.inner, &id("act.bad"))
            .stamped(&stamp("bad-turn", 105)),
    );
    assert!(
        codec
            .resolve(&fx.inner, &good_payload, &bad_turn_entries)
            .is_none()
    );

    // 9f. Incomparable places (facet vs project) for same offer -> refused.
    let facet_and_proj = Place {
        facet: Axis::One(id("facet.one")),
        project: Axis::One(id("project.alpha")),
        ..fx.outer
    };
    let facet_only = Place {
        facet: Axis::One(id("facet.one")),
        ..fx.outer
    };
    let mut incomparable_entries = base_entries.clone();
    incomparable_entries.push(named_row(
        kinds::OFFER,
        "offer-alpha",
        facet_only,
        &sample_offer("offer-alpha", "fam/alpha", "prov-alpha", "alpha-v2", false),
        "incomparable",
        106,
    ));
    assert!(
        codec
            .resolve(&facet_and_proj, &good_payload, &incomparable_entries)
            .is_none()
    );

    // 9. Paid attempt verbs are refused.
    let paid_payload = resolve_payload(
        &verbs::ATTEMPT_PAID,
        &encode(&AttemptAsked {
            offer: "offer-alpha".to_string(),
            kind: CallKind::Generate,
            call: call.clone(),
            ends_when_held: false,
        }),
        "offer-alpha",
        &verbs::ATTEMPT_PAID,
        &encode(&AttemptAsked {
            offer: "offer-alpha".to_string(),
            kind: CallKind::Generate,
            call: call,
            ends_when_held: false,
        }),
        &fx.filler_alpha,
        &slot_bytes,
    );
    assert!(
        codec
            .resolve(&fx.inner, &paid_payload, &base_entries)
            .is_none()
    );
}

fn verify_fragments_and_projection(model_body: &ModelBody, codec: &dyn WindowCodec, fx: &Fixture) {
    let common_deadline = Some(Moment(50_000));
    let frag0 = CallAsked {
        bind: Bind::Role("chat".to_string()),
        messages: vec![Message {
            role: Role::User,
            parts: vec![
                Part::Text {
                    text: "fragment zero".to_string(),
                    signature: None,
                },
                Part::Image {
                    media_type: "image/png".to_string(),
                    image: ImageContent::Base64 {
                        data: "AAAA".to_string(),
                    },
                },
            ],
        }],
        tools: vec![ToolSpec {
            name: "tool_a".to_string(),
            description: "first tool".to_string(),
            input_schema: "{\"type\":\"object\"}".to_string(),
        }],
        params: BTreeMap::from([("temperature".to_string(), "0.3".to_string())]),
        schema: None,
        deadline: common_deadline,
        nobody_waits: true,
        voice: None,
    };
    let frag1 = CallAsked {
        bind: Bind::Role("chat".to_string()),
        messages: vec![
            Message {
                role: Role::Assistant,
                parts: vec![Part::ToolCall {
                    call_id: "tc-1".to_string(),
                    name: "tool_a".to_string(),
                    input: "{}".to_string(),
                    signature: None,
                }],
            },
            Message {
                role: Role::Tool,
                parts: vec![Part::ToolResult {
                    call_id: "tc-1".to_string(),
                    output: "{\"r\":1}".to_string(),
                    is_error: false,
                }],
            },
        ],
        tools: Vec::new(),
        params: BTreeMap::from([
            (OWN_SERVER_ONLY_PARAM.to_string(), "[\"top_k\"]".to_string()),
            ("top_k".to_string(), "24".to_string()),
        ]),
        schema: None,
        deadline: common_deadline,
        nobody_waits: true,
        voice: None,
    };
    let frag2 = CallAsked {
        bind: Bind::Role("chat".to_string()),
        messages: vec![Message {
            role: Role::User,
            parts: vec![
                Part::Text {
                    text: "fragment two".to_string(),
                    signature: None,
                },
                Part::Audio {
                    media_type: "audio/wav".to_string(),
                    data: "BBBB".to_string(),
                },
            ],
        }],
        tools: vec![ToolSpec {
            name: "tool_b".to_string(),
            description: "second tool".to_string(),
            input_schema: "{\"type\":\"object\"}".to_string(),
        }],
        params: BTreeMap::from([("tool_choice".to_string(), "\"auto\"".to_string())]),
        schema: Some("{\"type\":\"object\",\"properties\":{\"ok\":{\"type\":\"boolean\"}}}".into()),
        deadline: common_deadline,
        nobody_waits: true,
        voice: Some("prov-alpha/alto".to_string()),
    };

    let plan = plan_for(3);
    // Out-of-order keyed values prove lookup is keyed, not positional.
    let values = vec![
        (Input::Ingress(2), encode(&frag2)),
        (Input::Ingress(0), encode(&frag0)),
        (Input::Ingress(1), encode(&frag1)),
    ];

    let full_expected = CallAsked {
        bind: Bind::Role("chat".to_string()),
        messages: [
            frag0.messages.clone(),
            frag1.messages.clone(),
            frag2.messages.clone(),
        ]
        .concat(),
        tools: [frag0.tools.clone(), frag2.tools.clone()].concat(),
        params: BTreeMap::from([
            ("temperature".to_string(), "0.3".to_string()),
            (OWN_SERVER_ONLY_PARAM.to_string(), "[\"top_k\"]".to_string()),
            ("top_k".to_string(), "24".to_string()),
            ("tool_choice".to_string(), "\"auto\"".to_string()),
        ]),
        schema: frag2.schema.clone(),
        deadline: common_deadline,
        nobody_waits: true,
        voice: frag2.voice.clone(),
    };
    let full_bytes = encode(&full_expected);
    assert!(codec.validate(&plan, &values, &full_bytes));

    // Extra tail on proposed fails validate.
    let mut bad_proposed = full_bytes.clone();
    bad_proposed.push(0);
    assert!(!codec.validate(&plan, &values, &bad_proposed));

    // Reject fragment 1 -> rerender [0, 2] in original plan order.
    let mut report = Report::default();
    let sel_0_2 = report
        .record(&plan, &[(1, Reason::Outside)])
        .expect("record 0,2");
    let projected_0_2 = codec
        .project(&sel_0_2, &values)
        .expect("project 0,2 succeeds");
    // Selected-only scrambled values produce identical bytes.
    let only_0_2 = vec![
        (Input::Ingress(2), encode(&frag2)),
        (Input::Ingress(0), encode(&frag0)),
    ];
    assert_eq!(
        codec.project(&sel_0_2, &only_0_2),
        Some(projected_0_2.clone())
    );
    let decoded_0_2: CallAsked = postcard::from_bytes(&projected_0_2).expect("valid CallAsked");
    assert_eq!(
        decoded_0_2.messages,
        [frag0.messages.clone(), frag2.messages.clone()].concat()
    );
    assert_eq!(
        decoded_0_2.tools,
        [frag0.tools.clone(), frag2.tools.clone()].concat()
    );
    assert!(!decoded_0_2.params.contains_key(OWN_SERVER_ONLY_PARAM));
    assert!(!decoded_0_2.params.contains_key("top_k"));

    // End-to-end: feed projected CallAsked into ModelBody::call and resolve it with codec.
    let entries = fx.base_entries(true);
    let view = MemView::from_entries(&entries);
    let cx = act_context(fx.inner, &[("chat", &["offer-alpha"])]);
    let core = CaptureCore::new(
        model_body,
        cx.clone(),
        view.clone(),
        vec![served_ok("{\"ok\":true}")],
    );
    model_body
        .call(
            &verbs::GENERATE,
            &cx,
            &view,
            &ActInput {
                args: projected_0_2.clone(),
                ..ActInput::default()
            }
            .encode(),
            &core,
        )
        .expect("projected call runs");
    let rungs = core.rungs.borrow();
    let slots = core.checked_slots(CallKind::Generate, &fx.turn_inner);
    assert_eq!((rungs.len(), slots.len()), (1, 1));
    let resolved_projected = resolve_payload(
        &verbs::GENERATE,
        &projected_0_2,
        "offer-alpha",
        &rungs[0].attempt_verb,
        &rungs[0].attempt_args,
        &slots[0].filler,
        &slots[0].request_bytes,
    );
    assert!(
        codec
            .resolve(&fx.inner, &resolved_projected, &entries)
            .is_some()
    );

    // Reject all fragments -> None without payload.
    let sel_empty = report
        .record(
            &plan,
            &[
                (0, Reason::Outside),
                (1, Reason::Level),
                (2, Reason::Outside),
            ],
        )
        .expect("record all rejected");
    assert!(codec.project(&sel_empty, &values).is_none());

    // Split tool pair across fragments -> refused.
    let split_call = CallAsked {
        messages: vec![frag1.messages[0].clone()],
        params: BTreeMap::new(),
        ..frag1.clone()
    };
    let split_result = CallAsked {
        messages: vec![frag1.messages[1].clone()],
        params: BTreeMap::new(),
        ..frag1.clone()
    };
    let plan2 = plan_for(2);
    let split_tool_values = vec![
        (Input::Ingress(0), encode(&split_call)),
        (Input::Ingress(1), encode(&split_result)),
    ];
    let split_tool_joined = CallAsked {
        messages: frag1.messages.clone(),
        params: BTreeMap::new(),
        ..frag1.clone()
    };
    assert!(!codec.validate(&plan2, &split_tool_values, &encode(&split_tool_joined)));

    let both = report.record(&plan2, &[]).expect("select both fragments");
    let pair = |left: &CallAsked, right: &CallAsked| {
        [
            (Input::Ingress(0), encode(left)),
            (Input::Ingress(1), encode(right)),
        ]
    };

    // Move only the own_server_only list away from top_k. The joined call would be unchanged.
    let own_joined = codec
        .project(&both, &pair(&frag0, &frag1))
        .expect("own_server_only and top_k together");
    let mut split_own_meta = frag0.clone();
    let mut split_own_val = frag1.clone();
    let names = split_own_val
        .params
        .remove(OWN_SERVER_ONLY_PARAM)
        .expect("own_server_only list");
    split_own_meta
        .params
        .insert(OWN_SERVER_ONLY_PARAM.to_string(), names);
    let split_own_values = pair(&split_own_meta, &split_own_val);
    assert_eq!(codec.project(&both, &split_own_values), None);
    assert!(!codec.validate(&plan2, &split_own_values, &own_joined));

    // Re-key [0, 2] to the two-group plan, then introduce just one conflict per projection.
    let check_conflict = |rule: &str, change: fn(&mut CallAsked, &mut CallAsked)| {
        let mut left = frag0.clone();
        let mut right = frag2.clone();
        assert_eq!(
            codec.project(&both, &pair(&left, &right)),
            Some(projected_0_2.clone()),
            "{rule} control"
        );
        change(&mut left, &mut right);
        let conflicting = pair(&left, &right);
        assert_eq!(codec.project(&both, &conflicting), None, "{rule}");
        assert!(
            !codec.validate(&plan2, &conflicting, &projected_0_2),
            "{rule}"
        );
    };
    check_conflict("duplicate parameter key", |left, right| {
        left.params.extend(right.params.clone());
    });
    check_conflict("duplicate schema", |left, right| {
        left.schema = right.schema.clone();
    });
    check_conflict("conflicting schema", |left, _| {
        left.schema = Some(r#"{"type":"string"}"#.into());
    });
    check_conflict("conflicting voice", |left, _| {
        left.voice = Some("prov-alpha/bass".to_string());
    });
    check_conflict("conflicting bind", |_, right| {
        right.bind = Bind::Role("other".to_string());
    });
    check_conflict("conflicting deadline", |_, right| {
        right.deadline = Some(Moment(60_000));
    });
    check_conflict("conflicting nobody_waits", |_, right| {
        right.nobody_waits = false;
    });

    // Extra unmapped input key in values -> refused.
    let mut extra_values = values.clone();
    extra_values.push((Input::Ingress(9), encode(&frag0)));
    assert!(!codec.validate(&plan, &extra_values, &full_bytes));
    assert!(codec.project(&sel_0_2, &extra_values).is_none());

    // Conflicting duplicate value for same key -> refused.
    let mut conflict_values = values.clone();
    conflict_values.push((Input::Ingress(0), encode(&frag2)));
    assert!(!codec.validate(&plan, &conflict_values, &full_bytes));
    assert!(codec.project(&sel_0_2, &conflict_values).is_none());
}

#[test]
fn routing_exposes_the_bound_offer() {
    let model_body = body();
    let dyn_body: &dyn CompiledBody = &model_body;
    let codec = dyn_body
        .window_codec()
        .expect("ModelBody exposes a linked WindowCodec");
    let fx = Fixture::build();

    verify_direct_entries(&model_body, codec, &fx);
    verify_walked_and_fallback(&model_body, codec, &fx);
    verify_choose_entry(&model_body, codec, &fx);
    verify_resolve_refusals(codec, &fx);
    verify_fragments_and_projection(&model_body, codec, &fx);
}

proptest! {
    #[test]
    fn resolve_is_order_invariant_and_refuses_any_nonempty_tail(
        seed in any::<u64>(),
        tail in prop::collection::vec(any::<u8>(), 1..16),
    ) {
        let model_body = body();
        let codec = model_body.window_codec().expect("codec");
        let fx = Fixture::build();
        let call = rich_call("chat", None);
        let entry_args = encode(&call);
        let entries = fx.base_entries(true);
        let view = MemView::from_entries(&entries);
        let cx = act_context(fx.inner, &[("chat", &["offer-alpha"])]);
        let core = CaptureCore::new(
            &model_body,
            cx.clone(),
            view.clone(),
            vec![served_ok("{\"ok\":true}")],
        );
        model_body
            .call(
                &verbs::GENERATE,
                &cx,
                &view,
                &ActInput { args: entry_args.clone(), ..ActInput::default() }.encode(),
                &core,
            )
            .expect("call succeeds");
        let rungs = core.rungs.borrow();
        let slots = core.checked_slots(CallKind::Generate, &fx.turn_inner);
        assert_eq!((rungs.len(), slots.len()), (1, 1));
        let payload = resolve_payload(
            &verbs::GENERATE,
            &entry_args,
            "offer-alpha",
            &rungs[0].attempt_verb,
            &rungs[0].attempt_args,
            &slots[0].filler,
            &slots[0].request_bytes,
        );

        let baseline = codec.resolve(&fx.inner, &payload, &entries).expect("baseline resolves");
        let mut rotated = entries.clone();
        let shift = (seed as usize) % rotated.len();
        rotated.rotate_left(shift);
        prop_assert_eq!(codec.resolve(&fx.inner, &payload, &rotated), Some(baseline));

        let mut with_tail = payload;
        with_tail.extend_from_slice(&tail);
        prop_assert!(codec.resolve(&fx.inner, &with_tail, &entries).is_none());
    }

    #[test]
    fn fragment_projection_preserves_survivor_order_under_value_permutation(
        reject_mask in prop::collection::vec(any::<bool>(), 1..6),
        rotate in any::<usize>(),
    ) {
        let model_body = body();
        let codec = model_body.window_codec().expect("codec");
        let n = reject_mask.len();
        let plan = plan_for(n as u32);
        let frags: Vec<CallAsked> = (0..n)
            .map(|i| CallAsked {
                bind: Bind::Role("chat".to_string()),
                messages: vec![Message {
                    role: Role::User,
                    parts: vec![Part::Text {
                        text: format!("msg-{i}"),
                        signature: None,
                    }],
                }],
                tools: Vec::new(),
                params: BTreeMap::from([(format!("p{i}"), format!("{i}"))]),
                schema: None,
                deadline: Some(Moment(99_000)),
                nobody_waits: false,
                voice: None,
            })
            .collect();
        let mut values: Vec<(Input, Vec<u8>)> = frags
            .iter()
            .enumerate()
            .map(|(i, f)| (Input::Ingress(i as u32), encode(f)))
            .collect();
        let shift = rotate % values.len();
        values.rotate_left(shift);

        let full = CallAsked {
            bind: Bind::Role("chat".to_string()),
            messages: frags.iter().flat_map(|f| f.messages.clone()).collect(),
            tools: Vec::new(),
            params: frags.iter().flat_map(|f| f.params.clone()).collect(),
            schema: None,
            deadline: Some(Moment(99_000)),
            nobody_waits: false,
            voice: None,
        };
        prop_assert!(codec.validate(&plan, &values, &encode(&full)));

        let rejected: Vec<(usize, Reason)> = reject_mask
            .iter()
            .enumerate()
            .filter_map(|(i, &r)| r.then_some((i, if i % 2 == 0 { Reason::Outside } else { Reason::Level })))
            .collect();
        let mut report = Report::default();
        let selection = report.record(&plan, &rejected).expect("record");
        let surviving: Vec<&CallAsked> = frags
            .iter()
            .enumerate()
            .filter_map(|(i, f)| (!reject_mask[i]).then_some(f))
            .collect();
        if surviving.is_empty() {
            prop_assert!(codec.project(&selection, &values).is_none());
        } else {
            let expected = CallAsked {
                bind: Bind::Role("chat".to_string()),
                messages: surviving.iter().flat_map(|f| f.messages.clone()).collect(),
                tools: Vec::new(),
                params: surviving.iter().flat_map(|f| f.params.clone()).collect(),
                schema: None,
                deadline: Some(Moment(99_000)),
                nobody_waits: false,
                voice: None,
            };
            prop_assert_eq!(codec.project(&selection, &values), Some(encode(&expected)));
        }
    }
}
