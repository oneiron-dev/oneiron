//! The port `model.slot` is spelled twice: by the offering pack and, again, in this crate's `forms.rs` (a pack's
//! crate names no other pack). The two spellings must be one form: postcard writes a struct by the order of its
//! fields and an enum by the number of its variant, so a field added in one of them, or two swapped, would be read
//! as other values and never refused.

use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::rows::scope::Moment;
use pack_agent_voices::forms as cloner;
use pack_model_routing::forms as offered;
use pack_model_wire::forms::{
    CallKind, Clip, CloneDelete, CloneDeleted, CloneLook, CloneMade, CloneMake, CloneSeen, CloneTold, TargetState, ToldOf, Failure, FailureClass, Finish, ImageContent, InputUsage, LoginHandle, Message, ModelHere, ModelLimits, OutputUsage, Part, ReasoningKind, Role, Route, SlotAnswer, SlotDescribed, SlotRequest,
    SpentKind, Terminal, ToolSpec, Usage,
};
use serde::Serialize;
use serde::de::DeserializeOwned;
use std::fmt::Debug;

/// What this crate writes reads as the offering pack's form, and that form writes the same bytes and prints the
/// same fields under the same names, in the same order; the offerer's value is handed back. Only the type names of
/// one form spelled under two names are set aside: the offerer's `ProviderRoute` and `ProviderLogin` are this
/// crate's `Route` and `LoginHandle`.
fn one_form<Mine: Serialize + Debug, Theirs: Serialize + DeserializeOwned + Debug>(mine: &Mine) -> Theirs {
    let bytes = postcard::to_allocvec(mine).expect("plain data");
    let theirs: Theirs = postcard::from_bytes(&bytes).unwrap_or_else(|error| panic!("the offering pack does not read {mine:?}: {error}"));
    assert_eq!(postcard::to_allocvec(&theirs).expect("plain data"), bytes, "{mine:?}");
    let named = format!("{theirs:?}").replace("ProviderRoute {", "Route {").replace("ProviderLogin {", "LoginHandle {");
    assert_eq!(named, format!("{mine:?}"), "the names and the order of the fields");
    theirs
}

fn every_part() -> Vec<Part> {
    let text = |words: &str| words.to_string();
    vec![
        Part::Text { text: text("words"), signature: Some(text("s")) },
        Part::Reasoning { text: text("thought"), signature: None, kind: ReasoningKind::Full, data: Some(text("d")) },
        Part::Reasoning { text: text(""), signature: None, kind: ReasoningKind::Summary, data: None },
        Part::Reasoning { text: text(""), signature: None, kind: ReasoningKind::Encrypted, data: None },
        Part::Reasoning { text: text(""), signature: None, kind: ReasoningKind::Count, data: None },
        Part::ToolCall { call_id: text("call-1"), name: text("look"), input: text("{}"), signature: None },
        Part::ToolResult { call_id: text("call-1"), output: text("{}"), is_error: true },
        Part::Image { media_type: text("image/png"), image: ImageContent::Base64 { data: text("AQID") } },
        Part::Image { media_type: text("image/png"), image: ImageContent::Url { url: text("https://example.com/a.png") } },
        Part::Audio { media_type: text("audio/wav"), data: text("BAUG") },
        Part::Vector { values: vec![0.5, -1.0] },
        Part::Score { index: 3, score: 0.25 },
        Part::ImageMask { media_type: text("image/png"), image: ImageContent::Base64 { data: text("AQID") } },
    ]
}

#[test]
fn the_ports_forms_spelled_again_here_are_byte_for_byte_the_offering_packs() {
    let id = |word: &[u8]| Id::of(Purpose::new("model-wire.tests"), &[word]);
    let limits = ModelLimits {
        streaming: true,
        tool_calling: false,
        tool_results: true,
        image_input: false,
        audio_input: true,
        json_response: false,
        reasoning: true,
        context_tokens: 200_000,
        max_output_tokens: 8192,
        prefill: true,
        reasoning_history: false,
        provider_max_output_tokens: 4096,
    };
    for (number, kind) in [CallKind::Generate, CallKind::Embed, CallKind::Rerank, CallKind::Tag, CallKind::Score, CallKind::Transcribe, CallKind::Speak, CallKind::Image].into_iter().enumerate() {
        let roles = [Role::System, Role::User, Role::Assistant, Role::Tool];
        let request = SlotRequest {
            kind,
            model: "stand-in-model".into(),
            route: Route {
                provider: "stand-in".into(),
                codec: "openai.chat".into(),
                host: (number % 2 == 0).then(|| "api.example.com".to_string()),
                base_path: "/v1".into(),
                login: (number % 2 == 0).then(|| LoginHandle { login: id(b"login"), account: id(b"account") }),
            },
            messages: roles.into_iter().map(|role| Message { role, parts: every_part() }).collect(),
            tools: vec![ToolSpec { name: "look".into(), description: "looks".into(), input_schema: "{}".into() }],
            params: [("temperature".to_string(), "0.5".to_string())].into(),
            provider_options: [("openai".to_string(), "{}".to_string())].into(),
            schema: Some("{}".into()),
            deadline: Some(Moment(1_800_000_000)),
            limits: limits.clone(),
            voice: Some("voice-1".into()),
            raw_controls: vec!["tool_choice".into(), "guided_json".into()],
        };
        one_form::<SlotRequest, offered::SlotRequest>(&request);
    }

    let classes = [
        FailureClass::RateLimited,
        FailureClass::QuotaSpent,
        FailureClass::ServerError,
        FailureClass::Timeout,
        FailureClass::NotSent,
        FailureClass::RouteRefused,
        FailureClass::Auth,
        FailureClass::SeatSignedOut,
        FailureClass::Empty,
        FailureClass::InvalidRequest,
        FailureClass::ContextExceeded,
        FailureClass::ContentFiltered,
        FailureClass::Unsupported,
        FailureClass::CutAfterSend,
    ];
    let failure = |class: FailureClass, spent: Option<SpentKind>| Failure { class, retry_after_secs: Some(30), resets_at: vec![1_800_000_000, 1_800_000_060], spent, detail: "code".into() };
    for class in classes {
        one_form::<SlotAnswer, offered::SlotAnswer>(&SlotAnswer::Failed(failure(class, None)));
    }
    let usage = Usage { input: InputUsage { total: 9, cache_read: 2, cache_write: 1 }, output: OutputUsage { total: 7, text: 4, reasoning: 3 } };
    let finishes = [Finish::Stop, Finish::Length, Finish::ToolCalls, Finish::ContentFiltered, Finish::Cancelled, Finish::Other { name: "provider:pause".into() }, Finish::Incomplete];
    for (number, finish) in finishes.into_iter().enumerate() {
        let spent = [None, Some(SpentKind::Window), Some(SpentKind::Credit)][number % 3];
        let terminal = Terminal {
            finish,
            usage: (number % 2 == 0).then_some(usage),
            model_answered: (number % 2 == 1).then(|| "echoed-model".to_string()),
            partial: (number % 3 != 0).then(|| failure(FailureClass::QuotaSpent, spent)),
        };
        one_form::<SlotAnswer, offered::SlotAnswer>(&SlotAnswer::Served { parts: every_part(), terminal });
    }

    let described = SlotDescribed { models: vec![ModelHere { model: "stand-in-model".into(), ready: true, kinds: vec![CallKind::Generate, CallKind::Image] }], serve_keeps_no_answer: true };
    one_form::<SlotDescribed, offered::SlotDescribed>(&described);
}

/// The port `agentvoice.cloner` as `shared/names/agent-voices.md` publishes it since its change MW-4: each of the
/// three requests carries the route, and one request and one answer of each operation are the real pack's bytes.
#[test]
fn the_cloners_three_requests_carry_the_route_and_each_request_and_answer_is_byte_for_byte_the_offering_packs() {
    let id = |word: &[u8]| Id::of(Purpose::new("model-wire.tests"), &[word]);
    let route = Route {
        provider: "stand-in-voices".into(),
        codec: "elevenlabs.speech".into(),
        host: Some("api.elevenlabs.io".into()),
        base_path: "".into(),
        login: Some(LoginHandle { login: id(b"login"), account: id(b"account") }),
    };
    let provider = core_pack_api::base::register::Name::new("stand-in-voices");
    let clip = Clip { media_type: "audio/wav".into(), audio: vec![1, 2, 3], words: "the words spoken".into() };
    let make = CloneMake { act: id(b"act"), provider: provider.clone(), route: route.clone(), name: "narrator".into(), language: "en".into(), clips: vec![clip] };
    let theirs: cloner::CloneMake = one_form(&make);
    assert_eq!((theirs.route.host.as_deref(), theirs.route.login.map(|login| login.account)), (Some("api.elevenlabs.io"), Some(id(b"account"))));
    one_form::<CloneMade, cloner::CloneMade>(&CloneMade { provider_voice_id: Some("voice-1".into()), state: TargetState::Awaiting });
    let look = CloneLook { act: id(b"act"), provider: provider.clone(), route: route.clone() };
    let theirs: cloner::CloneLook = one_form(&look);
    assert_eq!(theirs.route.codec, "elevenlabs.speech");
    for seen in [CloneSeen::Made { provider_voice_id: "voice-1".into(), state: TargetState::Verified }, CloneSeen::NotThere, CloneSeen::CannotTell] {
        one_form::<CloneSeen, cloner::CloneSeen>(&seen);
    }
    let delete = CloneDelete { provider, route, provider_voice_id: "voice-1".into(), act: id(b"drop") };
    let theirs: cloner::CloneDelete = one_form(&delete);
    assert_eq!((theirs.provider_voice_id.as_str(), theirs.act), ("voice-1", id(b"drop")));
    one_form::<CloneDeleted, cloner::CloneDeleted>(&CloneDeleted { deleted: true });
    // The told end, of a make and of a delete, done and not done: 0 Made, 1 Deleted.
    let made = CloneTold { act: id(b"act"), what: ToldOf::Made, done: true, provider_voice_id: Some("voice-1".into()), word: String::new() };
    let refused = CloneTold { act: id(b"drop"), what: ToldOf::Deleted, done: false, provider_voice_id: None, word: "model-wire.provider_refused".into() };
    for told in [made, refused] {
        one_form::<CloneTold, cloner::CloneTold>(&told);
    }
    // The state's variants in the published order: 0 Making, 1 Awaiting, 2 Verified.
    for (number, state) in [TargetState::Making, TargetState::Awaiting, TargetState::Verified].into_iter().enumerate() {
        assert_eq!(postcard::to_allocvec(&state).expect("plain data"), vec![number as u8]);
        one_form::<TargetState, cloner::TargetState>(&state);
    }
}
