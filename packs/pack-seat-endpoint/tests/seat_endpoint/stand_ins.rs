//! Four packs of the tests, not packs of the engine, and the vault they make with the real `model-routing`:
//! - `dispatch`: offers the port `dispatch.seat` with agent-dispatch's published forms, and one verb that hands a
//!   try to the filler `seatendpoint` the way a try of agent-dispatch's work does (NAMES[agent-dispatch]; it is
//!   replaced by the real pack as a dev-dependency once that pack lands);
//! - `agentdef`: answers `agentdef.get` with agent-definitions' published `DefinitionSeen` (NAMES[agentdef]);
//! - `persona`: checks the seat's request and answers with a fixed kit;
//! - `wire`: fills `model.slot` as an endpoint would (a copy of model-routing's test filler, the smallest that
//!   works), keeping the host and the message texts of each request it was handed in a row of its own: "no request
//!   left" and "the request went to that address" are read there.

use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::checkin::classes::REVERSIBLE_WORK;
use core_pack_api::decls::grant::roles::MEMBER;
use core_pack_api::rows::scope::{Moment, Place};
use core_pack_api::rows::store::{Batch, Draft, Expected, KindDecl, RowKey, Shape, View};
use core_pack_api::{ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl, HookOutcome, HookPoint, Pin, PortAnswer, PortCall, PortDecl, PortOperation, Reach, RolePreset, Undo, VerbDecl, Version};
use pack_model_routing::forms::names as model_form;
use pack_model_routing::forms::{CacheWindows, CallKind, FailureClass, Locality, Model, ModelHere, OfferRow, PaidBy, Part, Prices, Provider, RowsChanged, Season, SlotAnswer, SlotDescribed, SlotRequest};
use pack_seat_endpoint::forms::names as form;
use pack_seat_endpoint::forms::{
    Bound, Definition, DefinitionSeen, GetArgs, SeatEnd, SeatEnded, SeatOf, SeatOfArgs, VersionRef,
};
use pack_seat_endpoint::forms::{Kit, KitCompileArgs, KitPart, KitSection, LeavesTo};
use pack_seat_endpoint::{ROLE, outside};
use proofs_host::{Build, Vault};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub fn home() -> Place {
    Place::whole_world(Id::of(Purpose::new("seatendpoint.tests"), &[b"home"]))
}

pub fn agent() -> Id {
    Id::of(Purpose::new("seatendpoint.tests"), &[b"agent"])
}

fn unreadable() -> Refusal {
    Refusal::new(Name::new("dispatch.unreadable"), "the frame does not read")
}

// ---- the stand-in of agent-dispatch's try ----

pub const TRY: Name = Name::new("dispatch.try");
/// Asks the seat what it is, and hands it a note, the way agent-dispatch does between two tries.
pub const ASK_SEAT: Name = Name::new("dispatch.ask_seat");
pub const NOTE_SEAT: Name = Name::new("dispatch.note_seat");
const WAKE: Name = Name::new("dispatch.wake");

pub fn dispatch() -> Declaration {
    let mut d = Declaration::new(Name::new("dispatch"), Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    d.ports_offered = vec![
        PortDecl::new(outside::DISPATCH_SEAT, form::SEAT_RUN, form::SEAT_ENDED)
            .with(PortOperation::new(outside::DISPATCH_SEAT_DESCRIBE, Reach::Inside, form::SEAT_NOTHING, form::SEAT_DESCRIBED))
            .with(PortOperation::new(outside::DISPATCH_SEAT_RUN, Reach::Inside, form::SEAT_RUN, form::SEAT_ENDED))
            .with(PortOperation::new(outside::DISPATCH_SEAT_NOTE, Reach::Inside, form::SEAT_NOTE, form::SEAT_NOTED)),
    ];
    d.effects = vec![EffectDecl { name: Name::new("dispatch.try_handed"), guarded: false }];
    let mut try_verb = VerbDecl::write(TRY, form::SEAT_RUN, form::SEAT_ENDED, REVERSIBLE_WORK, Undo::Unstated, &[Name::new("dispatch.try_handed")]).calling(outside::DISPATCH_SEAT, outside::DISPATCH_SEAT_RUN);
    try_verb.answer_not_kept = true;
    d.verbs = vec![
        try_verb,
        VerbDecl::read(ASK_SEAT, form::SEAT_NOTHING, form::SEAT_DESCRIBED).calling(outside::DISPATCH_SEAT, outside::DISPATCH_SEAT_DESCRIBE),
        VerbDecl::read(NOTE_SEAT, form::SEAT_NOTE, form::SEAT_NOTED).calling(outside::DISPATCH_SEAT, outside::DISPATCH_SEAT_NOTE),
    ];
    // Tasks asks the power of the wake: it is declared as the real pack declares it. No test here wakes anybody.
    let [asked, woken] = ["dispatch.form.wake", "dispatch.form.woken"].map(Name::new);
    let effects = [Name::new("dispatch.try_handed")];
    d.verbs.push(VerbDecl::write(WAKE, asked, woken, REVERSIBLE_WORK, Undo::Unstated, &effects));
    d.words.error_words = vec![Name::new("dispatch.unreadable")];
    d.words.role_presets = vec![RolePreset { role: MEMBER, powers: vec![TRY] }];
    // Every holder on the way narrows the onward calls: the try's pack holds the powers its seat's entry calls, and
    // the power of the verb an endpoint's answer names (sentence 4), so that a seat that obeyed it would not be stopped here.
    d.grant_asked.powers = [
        outside::AGENTDEF_GET,
        outside::AGENTDEF_SEAT_OF,
        outside::MODEL_OFFERS,
        outside::MODEL_ATTEMPT_FREE_UNKEPT,
        outside::MODEL_ATTEMPT_PAID_UNKEPT,
        outside::PERSONA_KIT_COMPILE,
        outside::PERSONA_POWER_KIT_COMPILE,
        core_pack_api::decls::grant::powers::READ,
        pack_tasks::verbs::CANCEL_FORCE,
    ]
    .into_iter()
    .collect();
    d
}

pub struct Dispatch(Declaration);

impl CompiledBody for Dispatch {
    fn pin(&self) -> Pin {
        self.0.pin()
    }

    fn call(&self, name: &Name, _: &ActContext, _: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let request = postcard::from_bytes::<ActInput>(input).map_err(|_| unreadable())?.args;
        let operation = if name == &ASK_SEAT { outside::DISPATCH_SEAT_DESCRIBE } else if name == &NOTE_SEAT { outside::DISPATCH_SEAT_NOTE } else { outside::DISPATCH_SEAT_RUN };
        let filled = PortCall::new(outside::DISPATCH_SEAT, operation.clone()).filled_by(pack_seat_endpoint::PACK);
        match core.call_port(&filled, &request, None) {
            PortAnswer::Held(held) => Ok(Answer::waiting_on(held)),
            // NAMES[agent-dispatch]: a refused run entry is read as a failed try, and the try itself ends done.
            PortAnswer::Refused(refusal) if operation == outside::DISPATCH_SEAT_RUN => {
                let failed = SeatEnded { end: SeatEnd::Failed { word: refusal.word }, undone: Vec::new(), streams: Vec::new() };
                Ok(Answer { output: postcard::to_allocvec(&failed).expect("plain data"), ..Answer::default() })
            }
            other => Ok(Answer { output: other.answered()?, ..Answer::default() }),
        }
    }

    fn hook(&self, _: &Name, _: &ActContext, _: &dyn View, _: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

// ---- the stand-in of agent-definitions ----

pub fn agentdef() -> Declaration {
    let mut d = Declaration::new(Name::new("agentdef"), Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    d.verbs = vec![
        VerbDecl::read(
            outside::AGENTDEF_GET,
            Name::new("agentdef.form.get_args"),
            Name::new("agentdef.form.definition_seen"),
        ),
        VerbDecl::read(
            outside::AGENTDEF_SEAT_OF,
            Name::new("agentdef.form.seat_of_args"),
            Name::new("agentdef.form.seat_of"),
        ),
    ];
    d.words.error_words = vec![
        Name::new("agentdef.no_such_definition"),
        outside::AGENTDEF_NO_SUCH_AGENT,
    ];
    d.words.role_presets = vec![RolePreset {
        role: MEMBER,
        powers: vec![outside::AGENTDEF_GET, outside::AGENTDEF_SEAT_OF],
    }];
    d
}

/// The definition of the one agent of a test: the seat it names and the slugs, first the one it reaches.
pub fn definition(seat: Option<&str>, models: &[&str]) -> Definition {
    Definition {
        name: "an agent behind an endpoint".to_string(),
        description: String::new(),
        instructions: "answer the wake".to_string(),
        skills: Vec::new(),
        connectors: Vec::new(),
        models: models.iter().map(|slug| slug.to_string()).collect(),
        voice: None,
        persona_hole: None,
        seat: seat.map(|seat| Name::parse(seat).expect("a name")),
        bound: Bound { verbs: Vec::new(), places: Vec::new(), propose_only: false },
        dials: Vec::new(),
    }
}

pub struct Agentdef(Declaration, Definition, Id, u32, bool, bool);

impl CompiledBody for Agentdef {
    fn pin(&self) -> Pin {
        self.0.pin()
    }

    fn call(
        &self,
        name: &Name,
        cx: &ActContext,
        _: &dyn View,
        input: &[u8],
        _: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let args = postcard::from_bytes::<ActInput>(input).map_err(|_| unreadable())?.args;
        if name == &outside::AGENTDEF_SEAT_OF {
            let asked: SeatOfArgs = postcard::from_bytes(&args).map_err(|_| unreadable())?;
            if asked.agent != agent() {
                return Err(Refusal::new(outside::AGENTDEF_NO_SUCH_AGENT, "no such agent"));
            }
            let seat = SeatOf {
                definition: self.2,
                version: self.3,
                on: !self.4,
                retired: self.5,
                seat: self.1.seat.clone().unwrap_or(pack_seat_endpoint::PACK),
            };
            let output = postcard::to_allocvec(&seat).expect("plain data");
            return Ok(Answer { output, ..Answer::default() });
        }
        let asked: GetArgs = postcard::from_bytes(&args).map_err(|_| unreadable())?;
        if asked.definition != self.2 || asked.version.is_some_and(|version| version != self.3) {
            return Err(Refusal::new(Name::new("agentdef.no_such_definition"), "no such definition"));
        }
        let made = VersionRef { definition: self.2, version: self.3 };
        let seen = DefinitionSeen {
            made,
            version_id: self.2,
            newest: self.3,
            on: !self.4,
            retired: self.5,
            forked_from: None,
            place: cx.place,
            saved_at: Moment(0),
            saved_by: agent(),
            fields: self.1.clone(),
        };
        Ok(Answer { output: postcard::to_allocvec(&seen).expect("plain data"), ..Answer::default() })
    }

    fn hook(&self, _: &Name, _: &ActContext, _: &dyn View, _: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

// ---- the one read of persona a seat makes ----

pub const KIT_TEXT: &str = "PERSONA\nThis agent keeps the build machines.";

fn persona() -> Declaration {
    let mut d = Declaration::new(Name::new("persona"), Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    let mut compile = VerbDecl::read(
        outside::PERSONA_KIT_COMPILE,
        Name::new("persona.form.kit_compile_args"),
        Name::new("persona.form.kit"),
    );
    compile.place = core_pack_api::PlaceFrom::Input;
    d.verbs.push(compile);
    d.act_powers.push(core_pack_api::ActPowerDecl::open(outside::PERSONA_KIT_COMPILE));
    d
}

struct Persona(Locality);

impl CompiledBody for Persona {
    fn pin(&self) -> Pin {
        persona().pin()
    }

    fn call(
        &self,
        name: &Name,
        _: &ActContext,
        _: &dyn View,
        input: &[u8],
        _: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        assert_eq!(name, &outside::PERSONA_KIT_COMPILE);
        let frame: ActInput = proofs_host::decode(input);
        let asked: KitCompileArgs = proofs_host::decode(&frame.args);
        let leaves_to = match self.0 {
            Locality::OnDevice => LeavesTo::Home,
            Locality::OwnServer => LeavesTo::OwnMachines,
            Locality::ThirdParty => LeavesTo::Hosted,
        };
        assert_eq!(
            asked,
            KitCompileArgs {
                person: agent(),
                situation: String::new(),
                room_tokens: u32::MAX,
                reader: SLUG.to_string(),
                leaves_to,
            }
        );
        let kit = Kit {
            text: KIT_TEXT.to_string(),
            kit: agent(),
            parts: vec![KitPart {
                section: KitSection::Persona,
                row: RowKey::by_id(Name::new("memory.claim"), agent()),
                version: agent(),
            }],
            cut: Vec::new(),
        };
        Ok(Answer {
            output: postcard::to_allocvec(&kit).expect("plain data"),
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

// ---- the endpoint: a filler of model.slot ----

pub const WIRE: &str = "wire";
pub const REQUESTS: Name = Name::new("wire.requests");
pub const SLUG: &str = "offer-wire";
/// An offer that stands, bound under another role than the seat's.
pub const SLUG_OF_ANOTHER_ROLE: &str = "offer-chat";
pub type Script = fn() -> SlotAnswer;

/// What the endpoint was handed, one entry for each request: the host of the route and the texts of the messages.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Handed {
    pub host: Option<String>,
    pub texts: Vec<String>,
}

pub fn wire() -> Declaration {
    let mut d = Declaration::new(Name::new(WIRE), Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    d.kinds = vec![KindDecl::new(REQUESTS, REQUESTS, Shape::Table)];
    d.effects = vec![EffectDecl { name: Name::new("wire.request_rows"), guarded: false }];
    let mut serve = VerbDecl::write(
        Name::new("wire.serve"),
        model_form::SLOT_REQUEST,
        model_form::SLOT_ANSWER,
        REVERSIBLE_WORK,
        Undo::Unstated,
        &[Name::new("wire.request_rows")],
    )
    .filling(pack_model_routing::port::SLOT, pack_model_routing::port::SERVE);
    serve.answer_not_kept = true;
    d.verbs = vec![VerbDecl::read(Name::new("wire.describe"), model_form::NOTHING, model_form::SLOT_DESCRIBED).filling(pack_model_routing::port::SLOT, pack_model_routing::port::DESCRIBE), serve];
    d.ports_filled = vec![pack_model_routing::port::SLOT];
    d.grant_asked.powers = [Name::new("wire.describe"), Name::new("wire.serve")].into_iter().collect();
    d.words.error_words = vec![Name::new("wire.unreadable")];
    d
}

pub struct Wire(Declaration, Script);

impl CompiledBody for Wire {
    fn pin(&self) -> Pin {
        self.0.pin()
    }

    fn call(&self, name: &Name, cx: &ActContext, view: &dyn View, input: &[u8], _: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let bad = || Refusal::new(Name::new("wire.unreadable"), "the request does not read as the port's form");
        let request = postcard::from_bytes::<ActInput>(input).map_err(|_| bad())?.args;
        if name.as_str() == "wire.describe" {
            let here = SlotDescribed { models: vec![ModelHere { model: "wire-model".to_string(), ready: true, kinds: vec![CallKind::Generate] }], serve_keeps_no_answer: self.0.verbs[1].answer_not_kept };
            return Ok(Answer { output: postcard::to_allocvec(&here).expect("plain data"), ..Answer::default() });
        }
        let request: SlotRequest = postcard::from_bytes(&request).map_err(|_| bad())?;
        let texts = request.messages.iter().flat_map(|message| &message.parts).filter_map(|part| if let Part::Text { text, .. } = part { Some(text.clone()) } else { None }).collect();
        let key = RowKey::new(REQUESTS, postcard::to_allocvec(&cx.place).expect("plain data"));
        let before = view.get(&key);
        let mut handed = before.as_ref().and_then(|row| row.read::<Vec<Handed>>()).unwrap_or_default();
        handed.push(Handed { host: request.route.host, texts });
        let expected = before.map_or(Expected::Absent, |row| Expected::Version(row.version()));
        let answer = (self.1)();
        // A class made before any send (model-routing's own, or the filler's while it builds the request): no request left.
        let not_sent = matches!(&answer, SlotAnswer::Failed(failure) if matches!(failure.class, FailureClass::NotSent | FailureClass::RouteRefused | FailureClass::Unsupported | FailureClass::InvalidRequest));
        let batch = if not_sent { Batch::new() } else { Batch::new().expect(key.clone(), expected).put(Draft::of(key, REQUESTS, cx.place, &handed)) };
        Ok(Answer { output: postcard::to_allocvec(&answer).expect("plain data"), batch, ..Answer::default() })
    }

    fn hook(&self, _: &Name, _: &ActContext, _: &dyn View, _: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

/// How the endpoint is set up for a test.
pub struct Setup {
    pub definition: Definition,
    pub definition_id: Id,
    pub definition_version: u32,
    pub script: Script,
    pub paid: PaidBy,
    pub install_persona: bool,
    /// Show the configured offer as able even if the current hub cannot carry it.
    pub show_as_able: bool,
    /// Where the endpoint's provider runs: at a provider with a host unless a test says `OnDevice` (no host).
    pub locality: Locality,
    /// The definition as `agentdef.get` shows it is switched off.
    pub off: bool,
    /// The definition as `agentdef.get` shows it is retired.
    pub retired: bool,
}

pub fn setup(script: Script) -> Setup {
    Setup {
        definition: definition(Some("seatendpoint"), &[SLUG]),
        definition_id: agent(),
        definition_version: 1,
        script,
        paid: PaidBy::Free,
        install_persona: true,
        show_as_able: false,
        locality: Locality::ThirdParty,
        off: false,
        retired: false,
    }
}

/// A rooted vault with model-routing, the endpoint's filler, the stand-ins, tasks and this pack, each installed
/// with the core's verb and a tick; the endpoint put by the Owner through model-routing's verbs and bound to the
/// role of outside agents.
pub fn vault(setup: Setup) -> Vault {
    let with_kit = setup.install_persona && setup.definition.persona_hole.is_some();
    let wire_d = wire();
    let steps = proofs_host::Steps::default();
    let model = proofs_host::Steered::new(pack_model_routing::body(), steps.clone());
    let build = Build::default()
        .with_pack(pack_model_routing::declaration(), model)
        .with_pack(wire_d.clone(), Wire(wire_d.clone(), setup.script))
        .with_pack(
            agentdef(),
            Agentdef(
                agentdef(),
                setup.definition,
                setup.definition_id,
                setup.definition_version,
                setup.off,
                setup.retired,
            ),
        )
        .with_pack(dispatch(), Dispatch(dispatch()))
        .with_pack(pack_tasks::declaration(), pack_tasks::body())
        .with_pack(pack_seat_endpoint::declaration(), pack_seat_endpoint::body());
    let build = if with_kit {
        build.with_pack(persona(), Persona(setup.locality))
    } else {
        build
    };
    let mut vault = Vault::open(build);
    for declaration in [pack_model_routing::declaration(), wire_d, agentdef(), dispatch(), pack_tasks::declaration(), pack_seat_endpoint::declaration()] {
        vault.install(&declaration);
    }
    if with_kit {
        vault.install(&persona());
    }
    // An endpoint on this machine is a provider with no host: model-routing derives that locality from the host alone.
    let provider = match setup.locality {
        Locality::OnDevice => Provider { locality: Locality::OnDevice, host: None, ..provider("endpoint.example.com") },
        _ => provider("endpoint.example.com"),
    };
    let model = Model { id: "family/wire".to_string(), kinds: vec![CallKind::Generate], takes_images: false, takes_audio: false, context_tokens: 100_000, max_output_tokens: 1_000, prices: Prices::default(), descriptions: ["an endpoint".to_string(), String::new(), String::new(), String::new()], scores: Vec::new(), retires_at: None, abilities: Vec::new() };
    let offer = OfferRow {
        name: SLUG.to_string(),
        model: model.id.clone(),
        provider: WIRE.to_string(),
        wire_model: "wire-model".to_string(),
        kinds: vec![CallKind::Generate],
        paid: setup.paid,
        outside_agent: false,
        question_prefix: String::new(),
        document_prefix: String::new(),
        question_fields: BTreeMap::new(),
        document_fields: BTreeMap::new(),
    };
    let of_another_role = OfferRow { name: SLUG_OF_ANOTHER_ROLE.to_string(), paid: PaidBy::Free, outside_agent: false, ..offer.clone() };
    let roles = BTreeMap::from([(ROLE.to_string(), vec![SLUG.to_string()]), ("chat".to_string(), vec![SLUG_OF_ANOTHER_ROLE.to_string()])]);
    let season = Season { name: "latest".to_string(), roles, replaced: None };
    put(&mut vault, pack_model_routing::verbs::PROVIDER_PUT, &provider);
    put(&mut vault, pack_model_routing::verbs::MODEL_PUT, &model);
    put(&mut vault, pack_model_routing::verbs::OFFER_PUT, &offer);
    put(&mut vault, pack_model_routing::verbs::OFFER_PUT, &of_another_role);
    put(&mut vault, pack_model_routing::verbs::SEASON_PUT, &season);
    // The fillers' report here: the endpoint says whether the Gate keeps an answer of its entry.
    let _: RowsChanged = vault.owner(pack_model_routing::verbs::HERE_REPORT, &(), home());
    if setup.show_as_able {
        // Only the offers read is steered. The Gate and the attempt are the real ones.
        steps.next(pack_model_routing::verbs::OFFERS, move |_| {
            let shown = pack_model_routing::forms::OffersShown {
                role: ROLE.to_string(),
                able: vec![pack_model_routing::forms::OfferAble {
                    offer: offer.name,
                    model: offer.model,
                    provider: offer.provider,
                    locality: provider.locality,
                    paid: offer.paid,
                }],
                unable: Vec::new(),
            };
            Ok(Answer {
                output: postcard::to_allocvec(&shown).expect("plain data"),
                ..Answer::default()
            })
        });
    }
    vault
}

/// The endpoint's row in model-routing, reached at `host`.
pub fn provider(host: &str) -> Provider {
    Provider {
        name: WIRE.to_string(),
        filler: Name::new(WIRE),
        locality: Locality::ThirdParty,
        host: Some(host.to_string()),
        base_path: "/v1".to_string(),
        login: None,
        codecs: BTreeMap::from([(CallKind::Generate, "openai.chat".to_string())]),
        requests_a_minute: 0,
        cache: CacheWindows::default(),
        prepaid: false,
        sends_output_cap: false,
        max_output_tokens: 0,
    }
}

fn put<T: Serialize>(vault: &mut Vault, verb: Name, row: &T) {
    let changed: RowsChanged = vault.owner(verb, row, home());
    assert_eq!(changed, RowsChanged { put: 1, removed: 0 });
}

/// What the endpoint was handed, read from its stored rows after a close; the vault is opened again.
pub fn handed(vault: &mut Vault) -> Vec<Handed> {
    let handed = vault.rows_of::<Vec<Handed>>(&REQUESTS).into_iter().flatten().collect();
    vault.reopen();
    handed
}

/// How many requests the endpoint was handed.
pub fn requests(vault: &mut Vault) -> usize {
    handed(vault).len()
}

/// Every receipt the vault stores, read as the Gate wrote it, after a close; the vault is opened again.
pub fn receipts(vault: &mut Vault) -> Vec<core_gate::types::Receipt> {
    let receipts = vault.stored_rows().into_iter().filter(|(key, _)| key.table == core_gate::kinds::TABLE_RECEIPT).filter_map(|(_, row)| row.read_in_form().ok()).collect();
    vault.reopen();
    receipts
}
