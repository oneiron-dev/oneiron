//! Real Gate, model-routing, tasks and endpoint pack. Only the dispatch, definition,
//! persona and model slot peers are simulated.

use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::checkin::classes::REVERSIBLE_WORK;
use core_pack_api::decls::grant::roles::MEMBER;
use core_pack_api::rows::scope::{Moment, Place};
use core_pack_api::rows::store::{RowKey, View};
use core_pack_api::{
    ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration,
    EffectDecl, HookOutcome, HookPoint, Pin, PortAnswer, PortCall, PortDecl,
    PortOperation, Reach, RolePreset, Undo, VerbDecl, Version,
};
use pack_model_routing::forms::{
    CacheWindows, CallKind, Finish, Locality, Model, OfferRow, PaidBy, Part,
    Prices, Provider, RowsChanged, Season, SlotAnswer, Terminal,
};
use pack_seat_endpoint::forms::names as form;
use pack_seat_endpoint::forms::{
    Definition, DefinitionSeen, GetArgs, SeatEnd, SeatEnded, SeatOf, SeatOfArgs, VersionRef,
};
use pack_seat_endpoint::forms::{Kit, KitCompileArgs, KitPart, KitSection, LeavesTo};
use pack_seat_endpoint::{ROLE, outside};
use proofs_host::{Build, Vault, decode, models::{encode, id}};
use serde::Serialize;
use proofs_host::models::text_server::{self, TextServer};
use std::collections::BTreeMap;

pub fn home() -> Place {
    Place::whole_world(id("home"))
}

pub fn agent() -> Id {
    id("agent")
}

pub const TRY: Name = Name::new("dispatch.try");
const WAKE: Name = Name::new("dispatch.wake");

fn peer(name: &'static str) -> Declaration {
    let mut d = Declaration::new(Name::new(name), Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    d
}

fn dispatch() -> Declaration {
    let mut d = peer("dispatch");
    let port = PortDecl::new(outside::DISPATCH_SEAT, form::SEAT_RUN, form::SEAT_ENDED)
        .with(PortOperation::new(outside::DISPATCH_SEAT_DESCRIBE, Reach::Inside, form::SEAT_NOTHING, form::SEAT_DESCRIBED))
        .with(PortOperation::new(outside::DISPATCH_SEAT_RUN, Reach::Inside, form::SEAT_RUN, form::SEAT_ENDED))
        .with(PortOperation::new(outside::DISPATCH_SEAT_NOTE, Reach::Inside, form::SEAT_NOTE, form::SEAT_NOTED));
    d.ports_offered.push(port);
    let effect = Name::new("dispatch.try_handed");
    d.effects.push(EffectDecl { name: effect.clone(), guarded: false });
    let mut run = VerbDecl::write(TRY, form::SEAT_RUN, form::SEAT_ENDED, REVERSIBLE_WORK, Undo::Unstated, &[effect])
        .calling(outside::DISPATCH_SEAT, outside::DISPATCH_SEAT_RUN);
    run.answer_not_kept = true;
    d.verbs.push(run);
    // Tasks requires the dispatch wake power.
    let [asked, woken] = ["dispatch.form.wake", "dispatch.form.woken"].map(Name::new);
    let effects = [Name::new("dispatch.try_handed")];
    d.verbs.push(VerbDecl::write(WAKE, asked, woken, REVERSIBLE_WORK, Undo::Unstated, &effects));
    d.words.error_words = vec![Name::new("dispatch.unreadable")];
    d.words.role_presets = vec![RolePreset { role: MEMBER, powers: vec![TRY] }];
    // Give dispatch the onward powers so it cannot mask a seat misusing the model's answer.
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

fn agentdef() -> Declaration {
    let mut d = peer("agentdef");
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

pub const KIT_TEXT: &str = "PERSONA\nThis agent keeps the build machines.";

fn persona() -> Declaration {
    let mut d = peer("persona");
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

pub const WIRE: &str = "wire";
pub const SLUG: &str = "offer-wire";
/// An offer that stands, bound under another role than the seat's.
const SLUG_OF_ANOTHER_ROLE: &str = "offer-chat";

const REPLY: &str = "the-endpoint-answer-5e31";

pub fn answers() -> SlotAnswer {
    SlotAnswer::Served {
        parts: vec![Part::Text { text: REPLY.into(), signature: None }],
        terminal: Terminal { finish: Finish::Stop, usage: None, model_answered: None, partial: None },
    }
}

pub struct Setup {
    pub seat: Name,
    pub made: VersionRef,
    pub paid: PaidBy,
    pub persona: Option<Locality>,
    pub install_persona: bool,
    pub off: bool,
    pub retired: bool,
}

impl Default for Setup {
    fn default() -> Self {
        Self {
            seat: pack_seat_endpoint::PACK,
            made: VersionRef { definition: agent(), version: 1 },
            paid: PaidBy::Free,
            persona: None,
            install_persona: true,
            off: false,
            retired: false,
        }
    }
}

enum Peer {
    Dispatch,
    Agent(Setup),
    Kit(Locality),
}

impl CompiledBody for Peer {
    fn pin(&self) -> Pin {
        match self {
            Self::Dispatch => dispatch(),
            Self::Agent(_) => agentdef(),
            Self::Kit(_) => persona(),
        }.pin()
    }

    fn call(
        &self, name: &Name, cx: &ActContext, _: &dyn View, input: &[u8], core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let args = decode::<ActInput>(input).args;
        let output = match self {
            Self::Dispatch => {
                assert_eq!(name, &TRY);
                let seat = PortCall::new(outside::DISPATCH_SEAT, outside::DISPATCH_SEAT_RUN)
                    .filled_by(pack_seat_endpoint::PACK);
                match core.call_port(&seat, &args, None) {
                    PortAnswer::Held(held) => return Ok(Answer::waiting_on(held)),
                    PortAnswer::Refused(r) => encode(&SeatEnded {
                        end: SeatEnd::Failed { word: r.word }, undone: vec![], streams: vec![],
                    }),
                    result => result.answered()?,
                }
            }
            Self::Agent(setup) if name == &outside::AGENTDEF_SEAT_OF => {
                let asked: SeatOfArgs = decode(&args);
                assert_eq!(asked.agent, agent());
                encode(&SeatOf {
                    definition: setup.made.definition, version: setup.made.version, on: !setup.off,
                    retired: setup.retired, seat: setup.seat.clone(),
                })
            }
            Self::Agent(setup) => {
                assert_eq!(name, &outside::AGENTDEF_GET);
                let asked: GetArgs = decode(&args);
                assert_eq!(asked.definition, setup.made.definition);
                assert_eq!(asked.version, Some(setup.made.version));
                let fields = Definition {
                    name: "an agent behind an endpoint".into(), seat: Some(setup.seat.clone()),
                    instructions: "answer the wake".into(), models: vec![SLUG.into()],
                    persona_hole: setup.persona.map(|_| "persona".into()), ..Default::default()
                };
                encode(&DefinitionSeen {
                    made: setup.made, version_id: setup.made.definition, newest: setup.made.version,
                    on: !setup.off, retired: setup.retired, forked_from: None, place: cx.place,
                    saved_at: Moment(0), saved_by: agent(), fields,
                })
            }
            Self::Kit(locality) => {
                assert_eq!(name, &outside::PERSONA_KIT_COMPILE);
                let leaves_to = match locality {
                    Locality::OnDevice => LeavesTo::Home,
                    Locality::OwnServer => LeavesTo::OwnMachines,
                    Locality::ThirdParty => LeavesTo::Hosted,
                };
                assert_eq!(decode::<KitCompileArgs>(&args), KitCompileArgs {
                    person: agent(), situation: String::new(), room_tokens: u32::MAX, reader: SLUG.into(), leaves_to,
                });
                let part = KitPart {
                    section: KitSection::Persona,
                    row: RowKey::by_id(Name::new("memory.claim"), agent()),
                    version: agent(),
                };
                encode(&Kit { text: KIT_TEXT.into(), kit: agent(), parts: vec![part], cut: vec![] })
            }
        };
        Ok(Answer { output, ..Answer::default() })
    }

    fn hook(&self, _: &Name, _: &ActContext, _: &dyn View, _: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

pub fn vault(setup: Setup) -> (Vault, TextServer) {
    let server = TextServer::default();
    server.says(REPLY);
    // A second call is visible in the request log and gets no further answer.
    server.falls_silent();
    let kit = setup.persona.filter(|_| setup.install_persona);
    let locality = setup.persona.unwrap_or(Locality::ThirdParty);
    let paid = setup.paid;
    let mut build = Build::default()
        .with_pack(pack_model_routing::declaration(), pack_model_routing::body())
        .with_pack(text_server::declaration(), server.clone())
        .with_pack(agentdef(), Peer::Agent(setup))
        .with_pack(dispatch(), Peer::Dispatch)
        .with_pack(pack_tasks::declaration(), pack_tasks::body())
        .with_pack(pack_seat_endpoint::declaration(), pack_seat_endpoint::body());
    if let Some(locality) = kit {
        build = build.with_pack(persona(), Peer::Kit(locality));
    }
    let packs = build.compiled.clone();
    let mut vault = Vault::open(build);
    for pack in packs {
        vault.install(&pack);
    }
    // An endpoint on this machine is a provider with no host: model-routing derives that locality from the host alone.
    let provider = match locality {
        Locality::OnDevice => Provider { locality: Locality::OnDevice, host: None, ..provider("endpoint.example.com") },
        _ => provider("endpoint.example.com"),
    };
    let model = Model { id: "family/wire".to_string(), kinds: vec![CallKind::Generate], takes_images: false, takes_audio: false, context_tokens: 100_000, max_output_tokens: 1_000, prices: Prices::default(), descriptions: ["an endpoint".to_string(), String::new(), String::new(), String::new()], scores: Vec::new(), retires_at: None, abilities: Vec::new() };
    let offer = OfferRow {
        name: SLUG.to_string(),
        model: model.id.clone(),
        provider: WIRE.to_string(),
        wire_model: text_server::MODEL.to_string(),
        kinds: vec![CallKind::Generate],
        paid,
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
    let _: RowsChanged = vault.owner(pack_model_routing::verbs::HERE_REPORT, &(), home());
    (vault, server)
}

/// The endpoint's row in model-routing, reached at `host`.
pub fn provider(host: &str) -> Provider {
    Provider {
        name: WIRE.to_string(),
        filler: text_server::PACK,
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

pub fn sent(server: &TextServer, host: Option<&str>, texts: &[&str]) {
    let request = server.heard().expect("one model call");
    assert_eq!(request.route.host.as_deref(), host);
    let actual = request.messages.into_iter().flat_map(|m| m.parts).map(|part| match part {
        Part::Text { text, .. } => text,
        part => panic!("unexpected endpoint input {part:?}"),
    }).collect::<Vec<_>>();
    assert_eq!(actual, texts);
    assert!(server.heard().is_none());
}

pub fn receipts(vault: &mut Vault) -> Vec<core_gate::types::Receipt> {
    vault.rows_and_reopen().into_iter()
        .filter(|(key, _)| key.table == core_gate::kinds::TABLE_RECEIPT)
        .map(|(_, row)| row.read_in_form().unwrap()).collect()
}
