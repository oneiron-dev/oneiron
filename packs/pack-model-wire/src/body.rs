//! The body of one wire: the entries that fill `model.slot` (and, for the hosted speech wire, `agentvoice.cloner`).
//! The core runs an entry only after the Gate has judged the call; the entry is handed the caller's request as the
//! `args` of its frame, at the caller's place, with its own Settings and view. It is handed no row of the caller's
//! pack: everything it needs is in the request (`route`).
//!
//! `serve` sends ONCE and answers `Served` or ONE `Failed` of the closed list; it never sends again and never walks.
//! The old rule kept (`crates/oneiron-llm/src/{anthropic,openai_compat}/backend.rs`, `gemini/mod.rs`): a request is
//! checked before it is built; a status becomes one failure class; one request for one attempt.

mod chain;
mod named;
mod servers;
mod window_codec;

use crate::Wire;
use crate::capabilities::parts;
use crate::declaration::{declaration, intermediate, operation};
use crate::forms::{
    CallKind, CloneDelete, CloneDeleted, CloneLook, CloneMade, CloneMake, CloneSeen, CloneSent,
    CloneTold, DETAIL_MAX_BYTES, Failure, FailureClass, Part, RESETS_MAX, Route, Served,
    SlotAnswer, SlotDescribed, SlotRequest, TargetState, Terminal, ToldOf, WireReply, WireRequest,
    WireResult,
};
use crate::speech_hosted::{self, HostedWire};
use crate::{
    chat, embed, gemini, image_request, keys, kinds, media, messages, ports, rerank, responses,
    words,
};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::secret::Destination;
use core_pack_api::decls::setting::Value;
use core_pack_api::outside::named as outside;
use core_pack_api::rows::scope::Moment;
use core_pack_api::rows::store::{Batch, Draft, Expected, RowKey, View};
use core_pack_api::{
    ActContext, ActInput, Answer, CompiledBody, CoreCalls, Declaration, FarAnswer, HookOutcome,
    HookPoint, LoginUse, OutcomeTold, OutsideOutcome, Pin, PortAnswer, PortCall, RequestFrame,
};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

// NAMES[core-gate]: the word a send ends with when nobody can tell whether it reached the far side.
const SEND_NOT_CONFIRMED: &str = "gate.send_not_confirmed";

enum Target<'a> {
    Legacy(String),
    Named(named::Server<'a>),
}

/// Authority was checked when the Vault setting was written. Only an explicit true
/// permits the provider to keep the response.
fn owner_store(cx: &ActContext) -> bool {
    matches!(
        cx.settings.get(&keys::RESPONSES_STORE_AT_PROVIDER),
        Some(Value::Bool(true))
    )
}

/// The named route checks raw fields before the codec builds the turn. Discard
/// Responses controls from both sources first, without relaxing the route checks.
fn strip_response_controls(request: &mut SlotRequest) {
    let control = |key: &str| {
        matches!(
            key,
            "store" | "conversation" | "previous_response_id" | "type" | "background"
        )
    };
    request.params.retain(|key, _| !control(key));
    request.provider_options.retain(|key, _| !control(key));
    for text in request.provider_options.values_mut() {
        let Ok(serde_json::Value::Object(mut fields)) = serde_json::from_str(text) else {
            continue;
        };
        let before = fields.len();
        fields.retain(|key, _| !control(key));
        if fields.len() != before {
            *text = serde_json::Value::Object(fields).to_string();
        }
    }
}

fn send_refusal_class(word: &Name) -> FailureClass {
    if word.as_str() == SEND_NOT_CONFIRMED {
        FailureClass::CutAfterSend
    } else {
        FailureClass::NotSent
    }
}

fn send_refused(word: &Name) -> Answer {
    answered(&failed(send_refusal_class(word), word.as_str()))
}

/// A fill gets its arguments, not the caller's `PortCall.until`. Keep the private
/// payload in the declared request frame; only the inner frame goes outside.
#[derive(Serialize, Deserialize)]
pub(super) struct StepFrame {
    #[serde(with = "core_pack_api::rows::form::bytes")]
    pub(super) frame: Vec<u8>,
    deadline: Option<Moment>,
}

impl StepFrame {
    fn encode(&self) -> Vec<u8> {
        RequestFrame {
            body: postcard::to_allocvec(self).expect("plain data"),
            ..RequestFrame::default()
        }
        .encode()
    }

    pub(super) fn read(bytes: &[u8]) -> Option<Self> {
        postcard::from_bytes(&RequestFrame::read(bytes)?.body).ok()
    }
}

/// The body of one wire.
pub struct WireBody {
    wire: Wire,
    declaration: Declaration,
}

/// The body of `wire`: hand it with [`crate::declaration`] of the same wire to the host.
pub fn body(wire: Wire) -> WireBody {
    WireBody {
        wire,
        declaration: declaration(wire),
    }
}

/// The codecs a wire speaks: the `codec` a `model.provider` row names for a kind of call (`Route::codec`). The
/// first five are the names file's; the others are this crate's, published in its names.
pub fn codecs(wire: Wire) -> &'static [&'static str] {
    match wire {
        Wire::Chat => &["openai.chat"],
        Wire::Messages => &["anthropic.messages"],
        Wire::Gemini => &["gemini.generate"],
        Wire::Responses => &["openai.responses"],
        Wire::SystemOne => &["system_one.pack"],
        Wire::Embed => &[
            "openai.embed",
            "cohere.embed",
            "infinity.embed",
            "jina.embed",
        ],
        Wire::Rerank => &["cohere.rerank"],
        Wire::SpeechHosted => &[
            "openai.transcribe",
            "openai.speech",
            "cartesia.speech",
            "elevenlabs.speech",
        ],
        Wire::SpeechSoniox => &["soniox.transcribe"],
        Wire::SpeechVoxcpm2 => &["voxcpm2.speech"],
        Wire::SpeechIrodori => &["irodori.speech", "moss.speech"],
        // A video is a job of several requests (a submit, reads until it is done, a fetch of each clip): no wire
        // carries one yet, so no wire names a video codec. The rows of the video paths stay declared.
        Wire::ImageOpenai => &["openai.image"],
        Wire::ImageGemini => &["gemini.image"],
        Wire::ImageOpenrouter => &["openrouter.image"],
        Wire::ImageComfyui => &["comfyui.image"],
    }
}

/// The kinds of call a wire carries.
pub fn kinds(wire: Wire) -> &'static [CallKind] {
    use CallKind::*;
    match wire {
        Wire::Chat | Wire::Messages | Wire::Gemini | Wire::Responses => &[Generate],
        Wire::SystemOne => &[Tag],
        Wire::Embed => &[Embed],
        Wire::Rerank => &[Rerank, Score],
        Wire::SpeechHosted => &[Transcribe, Speak],
        Wire::SpeechSoniox => &[Transcribe],
        Wire::SpeechVoxcpm2 | Wire::SpeechIrodori => &[Speak],
        Wire::ImageOpenai | Wire::ImageGemini | Wire::ImageOpenrouter | Wire::ImageComfyui => {
            &[Image]
        }
    }
}

fn speech_hosted_kind_matches(codec: &str, kind: CallKind) -> bool {
    match codec {
        "openai.transcribe" => kind == CallKind::Transcribe,
        "openai.speech" | "cartesia.speech" | "elevenlabs.speech" => kind == CallKind::Speak,
        _ => false,
    }
}

/// Only fixed-endpoint requests can be rebuilt by the window planner. The bound-login
/// servers and the socket sessions have no such plan.
fn has_window(wire: Wire) -> bool {
    !matches!(
        wire,
        Wire::SystemOne
            | Wire::SpeechSoniox
            | Wire::SpeechVoxcpm2
            | Wire::SpeechIrodori
            | Wire::ImageComfyui
    )
}

/// A failure as the port carries it: its detail cut to [`DETAIL_MAX_BYTES`] at a character's edge, at most
/// [`RESETS_MAX`] reset moments (the earliest kept), a spent kind only on `QuotaSpent`.
pub fn bounded(mut failure: Failure) -> Failure {
    if failure.detail.len() > DETAIL_MAX_BYTES {
        let mut end = DETAIL_MAX_BYTES;
        while !failure.detail.is_char_boundary(end) {
            end -= 1;
        }
        failure.detail.truncate(end);
    }
    failure.resets_at.sort_unstable();
    failure.resets_at.dedup();
    failure.resets_at.truncate(RESETS_MAX);
    if failure.class != FailureClass::QuotaSpent {
        failure.spent = None;
    }
    failure
}

/// A failure of `class` whose detail is `detail`.
fn failed(class: FailureClass, detail: &str) -> SlotAnswer {
    SlotAnswer::Failed(bounded(Failure {
        detail: detail.to_string(),
        ..Failure::of(class)
    }))
}

impl WireBody {
    fn refusal(&self, last: &str, why: impl Into<String>) -> Refusal {
        Refusal::new(self.wire.name(last), why.into())
    }

    fn decode<T: DeserializeOwned>(&self, entry: &Name, input: &[u8]) -> Result<T, Refusal> {
        let unreadable = || {
            self.refusal(
                words::UNREADABLE,
                format!("the request of {entry} does not read as the port's form"),
            )
        };
        let args = postcard::from_bytes::<ActInput>(input)
            .map_err(|_| unreadable())?
            .args;
        postcard::from_bytes(&args).map_err(|_| unreadable())
    }

    /// A Setting in force: the value the Gate handed in, else the key's default.
    fn number(&self, cx: &ActContext, key: &Name) -> u64 {
        let declared = self
            .declaration
            .keys
            .iter()
            .find(|k| &k.name == key)
            .and_then(|k| k.default.as_int());
        cx.settings
            .get(key)
            .and_then(Value::as_int)
            .or(declared)
            .and_then(|n| u64::try_from(n).ok())
            .unwrap_or(0)
    }

    /// A cap in force: none while nobody has set it, and a value that is no count lets nothing through.
    fn cap(&self, cx: &ActContext, key: &Name) -> u64 {
        match cx.settings.get(key) {
            None | Some(Value::Absent) => u64::MAX,
            Some(value) => value
                .as_int()
                .and_then(|n| u64::try_from(n).ok())
                .unwrap_or(0),
        }
    }

    /// The fixed-endpoint window codec can rebuild only ordinary requests. Never
    /// reinterpret a named target as one, even if their host names coincide.
    fn admit(&self, cx: &ActContext, request: &SlotRequest) -> Result<String, SlotAnswer> {
        match self.target(cx, request, None)? {
            Target::Legacy(host) => Ok(host),
            Target::Named(_) => Err(failed(FailureClass::RouteRefused, "named route")),
        }
    }

    /// A bound-login row requires a login; the broker checks the destination. Named
    /// servers are checked separately against the selected entry, never as fixed hosts.
    fn target<'a>(
        &self,
        cx: &'a ActContext,
        request: &SlotRequest,
        route_name: Option<&str>,
    ) -> Result<Target<'a>, SlotAnswer> {
        if !kinds(self.wire).contains(&request.kind) {
            return Err(failed(FailureClass::Unsupported, "kind"));
        }
        if !codecs(self.wire).contains(&request.route.codec.as_str())
            || (self.wire == Wire::SpeechHosted
                && !speech_hosted_kind_matches(&request.route.codec, request.kind))
        {
            return Err(failed(FailureClass::Unsupported, "codec"));
        }
        let host = request
            .route
            .host
            .clone()
            .ok_or_else(|| failed(FailureClass::RouteRefused, "no host"))?;
        if let Some(entry) = named::entry(self.wire, cx, &request.route.provider, route_name)? {
            return Ok(Target::Named(entry));
        }
        let declared = self.declaration.requests.shapes.iter().any(|shape| {
            match shape.setting_naming_the_host() {
                None if shape.host == crate::requests::hosts::AT_LOGIN => {
                    request.route.login.is_some() && !host.trim().is_empty()
                }
                None => shape.host == host,
                Some(key) if key == keys::CHAT_OWN_SERVER.as_str() => cx
                    .settings
                    .get(&keys::CHAT_OWN_SERVER)
                    .and_then(Value::as_text)
                    .is_some_and(|name| !name.trim().is_empty()),
                Some(_) => false,
            }
        });
        if !declared {
            return Err(failed(FailureClass::RouteRefused, "host not declared"));
        }
        Ok(Target::Legacy(host))
    }

    /// An ordinary request uses the route's base, both here and in the window codec.
    fn build(
        &self,
        cx: &ActContext,
        request: &SlotRequest,
        chain: &responses::ResponsesChain,
    ) -> WireResult<WireRequest> {
        let built = self.build_request(cx, request, false, chain)?;
        Ok(Self::under_base(&request.route, built))
    }

    /// Build just the codec suffix. A named endpoint supplies its own verified base.
    fn build_request(
        &self,
        cx: &ActContext,
        request: &SlotRequest,
        stream: bool,
        chain: &responses::ResponsesChain,
    ) -> WireResult<WireRequest> {
        // The limits of the offer's model, as the walk copied them from its row: the check before a request is built.
        let limits = &request.limits;
        // A mask needs a wire that carries one (old `supports_mask`): of these wires only the OpenAI image wire does.
        if self.wire != Wire::ImageOpenai
            && parts(request).any(|part| matches!(part, Part::ImageMask { .. }))
        {
            return Err(Failure {
                detail: "mask".into(),
                ..Failure::of(FailureClass::Unsupported)
            });
        }
        match self.wire {
            Wire::Chat => chat::build_request(request, limits, stream),
            Wire::Messages => messages::build_request(
                request,
                limits,
                self.number(cx, &keys::MESSAGES_MAX_OUTPUT_TOKENS),
                stream,
            ),
            Wire::Gemini => gemini::build_request(request, limits, false),
            Wire::Responses => {
                responses::build_turn(request, limits, chain, owner_store(cx), stream)
                    .map(|turn| turn.request)
            }
            Wire::Embed => {
                let (_, mut batches) = embed_documents(request)?;
                // Only mixed modalities requiring distinct HTTP requests cannot
                // share a named hold. One batch may contain any number of inputs.
                match batches.pop() {
                    Some(batch) if batches.is_empty() => Ok(batch.request),
                    _ => Err(crate::wire_common::fail(
                        FailureClass::InvalidRequest,
                        "incompatible embedding modalities",
                    )),
                }
            }
            Wire::Rerank => Err(Failure {
                detail: "several requests".into(),
                ..Failure::of(FailureClass::Unsupported)
            }),
            Wire::ImageOpenrouter => image_request::openrouter_build_image_request(request),
            Wire::ImageOpenai => media::openai_image_request(request),
            Wire::ImageGemini => media::gemini_image_request(request),
            Wire::SpeechHosted if request.route.codec == "openai.transcribe" => {
                media::transcription_request(request)
            }
            // A Speak call: text only, in one voice, checked whole by the codec before anything is built.
            Wire::SpeechHosted => {
                speech_hosted::speech_request(hosted(&request.route.codec), request)
            }
            Wire::SystemOne => self.tag_request(cx, request),
            Wire::ImageComfyui => Err(crate::wire_common::fail(
                FailureClass::Unsupported,
                "several requests",
            )),
            // Only the socket sessions still require G25.
            Wire::SpeechSoniox | Wire::SpeechVoxcpm2 | Wire::SpeechIrodori => Err(Failure {
                detail: "not served yet".into(),
                ..Failure::of(FailureClass::Unsupported)
            }),
        }
    }

    /// The far side's answer as the port's: a status of success is read by the codec, any other is classed.
    fn settle(&self, cx: &ActContext, request: &SlotRequest, far: &FarAnswer) -> SlotAnswer {
        // The headers the core hands on (`retry-after`, the rate-limit family, `content-type`): a 429's reset is read
        // from them by the codec's classing.
        let reply = WireReply {
            status: far.status,
            headers: &far.headers,
            body: &far.body,
        };
        if !(200..300).contains(&far.status) {
            let failure = match self.wire {
                Wire::Messages => messages::classify_status(reply),
                Wire::Gemini | Wire::ImageGemini => gemini::classify_status(reply),
                Wire::ImageOpenrouter => image_request::openrouter_classify_image_status(reply),
                _ => chat::classify_status(reply),
            };
            return SlotAnswer::Failed(bounded(failure));
        }
        if self.wire == Wire::SystemOne {
            return self.tag_answer(cx, request, far);
        }
        if self.wire == Wire::SpeechHosted && request.kind == CallKind::Speak {
            // A spoken answer is audio, not JSON.
            let spoken = match hosted(&request.route.codec) {
                HostedWire::OpenAi => speech_hosted::parse_encoded_speech(request, reply),
                wire => speech_hosted::parse_speech(wire, reply),
            };
            return match spoken {
                Ok(part) => SlotAnswer::Served {
                    parts: vec![part],
                    terminal: counted(None),
                },
                Err(failure) => SlotAnswer::Failed(bounded(failure)),
            };
        }
        let Ok(json) = serde_json::from_slice::<serde_json::Value>(&far.body) else {
            return failed(FailureClass::Empty, "answer is not JSON");
        };
        let served: WireResult<Served> = match self.wire {
            Wire::Chat => chat::parse_response(
                &json,
                self.number(cx, &keys::CHAT_REFUSAL_MESSAGE_MAX_BYTES) as usize,
            ),
            Wire::Messages => messages::parse_response(&json),
            Wire::Gemini => gemini::parse_response(json),
            Wire::Responses => responses::parse_output(&json),
            Wire::ImageGemini => media::gemini_image_answer(&json),
            Wire::SpeechHosted => media::transcription_answer(&json),
            Wire::ImageOpenai => image_request::openai_prepare_image(request, &request.model)
                .and_then(|prepared| media::openai_image_answer(json, &prepared.fields)),
            Wire::ImageOpenrouter => {
                image_request::openrouter_parse_image_response(&json, &request.model).map(|parts| {
                    (
                        parts,
                        Terminal {
                            finish: crate::forms::Finish::Stop,
                            usage: None,
                            model_answered: None,
                            partial: None,
                        },
                    )
                })
            }
            _ => Err(Failure::of(FailureClass::Unsupported)),
        };
        match served {
            Ok((parts, terminal)) => SlotAnswer::Served { parts, terminal },
            Err(failure) => SlotAnswer::Failed(bounded(failure)),
        }
    }

    /// Sends one request of this call through the wire's own port and answers the far side's answer, or the act's
    /// answer when the request is not answered inside the act.
    /// MW-1: a Gate refusal of an awaited send means `not_sent` except for `gate.send_not_confirmed`.
    /// An intermediate fill can also refuse when the send completed but its answer is not at hand.
    /// Both an unconfirmed send and a missing answer mean `cut_after_send`.
    fn send_via(
        &self,
        op: &str,
        request: &SlotRequest,
        host: &str,
        built: WireRequest,
        core: &dyn CoreCalls,
    ) -> Result<FarAnswer, Result<Answer, Refusal>> {
        match self.call_out(&request.route, host, op, built, request.deadline, core) {
            PortAnswer::Refused(refusal) if crate::awaits_answer(self.wire) => {
                let word = refusal.word;
                if Some(op) == intermediate(self.wire)
                    && word == self.wire.name(words::ANSWER_NOT_AT_HAND)
                {
                    let failure = failed(FailureClass::CutAfterSend, word.as_str());
                    return Err(Ok(answered(&failure)));
                }
                Err(Ok(send_refused(&word)))
            }
            answer => self.far_answer(answer),
        }
    }

    fn send(
        &self,
        request: &SlotRequest,
        host: &str,
        built: WireRequest,
        core: &dyn CoreCalls,
    ) -> Result<FarAnswer, Result<Answer, Refusal>> {
        self.send_via(ports::OP_SEND, request, host, built, core)
    }

    fn send_step(
        &self,
        request: &SlotRequest,
        host: &str,
        built: WireRequest,
        core: &dyn CoreCalls,
    ) -> Result<FarAnswer, Result<Answer, Refusal>> {
        let step = intermediate(self.wire).expect("a multi-send wire");
        self.send_via(step, request, host, built, core)
    }

    /// The intermediate fill is private to this wire. The only result needed
    /// again after another hold is a filename or numeric scores, never content.
    pub(super) fn step(&self, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let step_frame = postcard::from_bytes::<ActInput>(input)
            .ok()
            .and_then(|input| StepFrame::read(&input.args))
            .ok_or_else(|| self.refusal(words::UNREADABLE, "intermediate request"))?;
        let call = self.port_call(ports::OP_SEND, step_frame.deadline);
        let mut far = match self.far_answer(core.call_port(&call, &step_frame.frame, None)) {
            Ok(far) => far,
            Err(answer) => return answer,
        };
        if (200..300).contains(&far.status) {
            let json = serde_json::from_slice::<serde_json::Value>(&far.body).unwrap_or_default();
            let kept = if self.wire == Wire::ImageComfyui {
                serde_json::json!({"name": json["name"].as_str()})
            } else {
                let scores: Vec<_> = json["results"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .map(|row| {
                        serde_json::json!({
                            "index": row["index"].as_u64(),
                            "relevance_score": row["relevance_score"].as_f64()
                        })
                    })
                    .collect();
                let usage = &json["usage"];
                let tokens = usage
                    .get("total_tokens")
                    .unwrap_or(&usage["prompt_tokens"])
                    .as_u64();
                serde_json::json!({"results": scores, "usage": {"total_tokens": tokens}})
            };
            far.body = kept.to_string().into_bytes();
        } else {
            far.body.clear();
        }
        Ok(Answer {
            output: far.encode(),
            ..Answer::default()
        })
    }

    /// One request through the operation `op` of the wire's own port, to `host`, signed in with the route's login
    /// named by its handle only (the broker places the value).
    fn request_out(
        &self,
        route: &Route,
        host: &str,
        op: &str,
        built: WireRequest,
        core: &dyn CoreCalls,
    ) -> Result<FarAnswer, Result<Answer, Refusal>> {
        self.far_answer(self.call_out(route, host, op, built, None, core))
    }

    /// One framed outside request to `host`, signed in with the route's login handle if any.
    fn request_frame(&self, route: &Route, host: &str, built: WireRequest) -> RequestFrame {
        let login = route.login.map(|handle| LoginUse {
            login: handle.login,
            account: handle.account,
            destination: Destination {
                host: host.to_string(),
                subdomains: false,
            },
        });
        RequestFrame {
            host: host.to_string(),
            method: built.method,
            path: built.path,
            query: built.query,
            headers: built.headers,
            body: built.body,
            login,
            look_up: None,
        }
    }

    /// The caller's deadline applies to every send, including a send through a fill.
    fn port_call(&self, op: &str, until: Option<Moment>) -> PortCall {
        let mut call = PortCall::new(self.wire.provider_port(), operation(self.wire, op));
        if Some(op) == intermediate(self.wire) {
            call = call.filled_by(self.wire.pack());
        }
        match until {
            Some(deadline) => call.until(deadline),
            None => call,
        }
    }

    /// The live call and its window plan must agree on both the port and the exact bytes.
    fn dispatch(
        &self,
        route: &Route,
        host: &str,
        op: &str,
        built: WireRequest,
        until: Option<Moment>,
    ) -> (PortCall, Vec<u8>) {
        let call = self.port_call(op, until);
        let frame = self.request_frame(route, host, built).encode();
        let bytes = if call.filler.is_some() {
            StepFrame {
                frame,
                deadline: call.until,
            }
            .encode()
        } else {
            frame
        };
        (call, bytes)
    }

    /// The port's answer to one request, as `request_out` hands it on.
    fn call_out(
        &self,
        route: &Route,
        host: &str,
        op: &str,
        built: WireRequest,
        until: Option<Moment>,
        core: &dyn CoreCalls,
    ) -> PortAnswer {
        let (call, bytes) = self.dispatch(route, host, op, built, until);
        core.call_port(&call, &bytes, None)
    }

    /// The far side's answer of a port's answer, or the act's answer when the request is not answered inside the act.
    fn far_answer(&self, answer: PortAnswer) -> Result<FarAnswer, Result<Answer, Refusal>> {
        match answer {
            PortAnswer::Answered(bytes) => FarAnswer::read(&bytes).ok_or_else(|| Err(self.refusal(words::UNREADABLE, "the far answer does not read as one"))),
            // Need MW-1: a send that is not awaited is journalled and leaves after the commit; its answer, the
            // model's words, is not handed back inside this act. Refusing the act sends nothing.
            // An awaited send (`requests::awaits_answer`) answers `Held` below: the act waits on it, the send leaves
            // at the tick after the commit, and the act runs again with the far side's answer (`Answered`).
            PortAnswer::Journalled(_) => Err(Err(self.refusal(words::ANSWER_NOT_AT_HAND, "the request is journalled and its answer is not handed back inside the act (need MW-1)"))),
            PortAnswer::Held(held) => Err(Ok(Answer::waiting_on(held))),
            PortAnswer::DoneNotAtHand(why) => Err(Err(self.refusal(words::ANSWER_NOT_AT_HAND, format!("the request's answer is not at hand ({why:?})")))),
            PortAnswer::Refused(refusal) => Err(Err(refusal)),
        }
    }

    /// `SlotRequestOnRoute` is exactly a SlotRequest followed by its route
    /// name. A malformed suffix is never a request on the default route.
    fn slot_request(&self, input: &[u8]) -> Result<(SlotRequest, Option<String>), Refusal> {
        let bad = |_| self.refusal(words::UNREADABLE, "the slot request");
        let frame: ActInput = postcard::from_bytes(input).map_err(bad)?;
        let (request, tail) = postcard::take_from_bytes(&frame.args).map_err(bad)?;
        if tail.is_empty() {
            return Ok((request, None));
        }
        let (route_name, rest) = postcard::take_from_bytes(tail).map_err(bad)?;
        if !rest.is_empty() {
            return Err(self.refusal(words::UNREADABLE, "the slot route"));
        }
        Ok((request, Some(route_name)))
    }

    fn serve(
        &self,
        cx: &ActContext,
        view: &dyn View,
        mut request: SlotRequest,
        route: Option<&str>,
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        if crate::requests::servers_path(self.wire).is_some()
            && let Some(outcome) = core.named_outcome()
        {
            return self.resume(cx, view, &request, route, core, outcome);
        }
        let target = match self.target(cx, &request, route) {
            Ok(target) => target,
            Err(answer) => return Ok(answered(&answer)),
        };
        // The one deadline of the call: an attempt whose deadline has passed at the act's moment is not started.
        // The wait of a request in flight is the Gate's, which is told the deadline with the send (need MW-16).
        if request.deadline.is_some_and(|deadline| cx.at >= deadline) {
            return Ok(answered(&failed(FailureClass::Timeout, "deadline")));
        }
        if self.wire == Wire::Responses {
            strip_response_controls(&mut request);
        }
        let host = match target {
            Target::Named(server) => {
                let endpoint = Some(server.endpoint.digest);
                let chain = self.chain(cx, view, core, &request, route, endpoint)?;
                return self.send_named(cx, &request, server, chain, core);
            }
            Target::Legacy(host) => host,
        };
        match self.wire {
            Wire::Embed => return self.serve_embed(&request, &host, core),
            Wire::Rerank => return self.serve_rerank(cx, &request, &host, core),
            Wire::ImageComfyui => return self.render(cx, &request, &host, core),
            _ => {}
        }
        let chain = self.chain(cx, view, core, &request, route, None)?;
        let built = match self.build(cx, &request, &chain.prior) {
            Ok(built) => built,
            Err(failure) => return Ok(answered(&SlotAnswer::Failed(bounded(failure)))),
        };
        let far = match self.send(&request, &host, built, core) {
            Ok(far) => far,
            Err(answer) => return answer,
        };
        let answer = self.settle(cx, &request, &far);
        let id = if self.wire == Wire::Responses && owner_store(cx) {
            serde_json::from_slice::<serde_json::Value>(&far.body)
                .ok()
                .and_then(|json| json["id"].as_str().map(str::to_owned))
        } else {
            None
        };
        Ok(chain.finish(cx, &request, id.as_deref(), &answer))
    }

    /// An embedding call (PORT of `embed_released` of the old `crates/oneiron-llm/src/openai_compat/media.rs`): the
    /// whole call is checked before its first batch is sent. Each batch answers in index
    /// order, all vectors of one width; tokens are unknown if no batch counted them.
    fn serve_embed(
        &self,
        request: &SlotRequest,
        host: &str,
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let (shape, documents) = match embed_documents(request) {
            Ok(batch) => batch,
            Err(failure) => return Ok(answered(&SlotAnswer::Failed(bounded(failure)))),
        };
        let (mut vectors, mut tokens) = (Vec::new(), None::<u64>);
        let split = documents.len() > 1;
        for document in documents {
            let built = Self::under_base(&request.route, document.request);
            let far = match self.send(request, host, built, core) {
                Ok(far) => far,
                // Inline replies can advance one document at a time. A hold would
                // replay the first answer for every document. Refuse before commit.
                Err(Ok(answer)) if split && answer.waits_on.is_some() => {
                    return Err(self.refusal(
                        words::ANSWER_NOT_AT_HAND,
                        "one awaited send cannot cover multiple embed requests",
                    ));
                }
                Err(answer) => return answer,
            };
            if !(200..300).contains(&far.status) {
                return Ok(answered(&SlotAnswer::Failed(bounded(
                    chat::classify_status(WireReply {
                        status: far.status,
                        headers: &far.headers,
                        body: &far.body,
                    }),
                ))));
            }
            let reply = serde_json::from_slice::<serde_json::Value>(&far.body).unwrap_or_default();
            let Some(got) = shape.vectors(&reply, document.count) else {
                return Ok(answered(&failed(FailureClass::Empty, "vectors")));
            };
            if !split {
                let dimensions = request.params.get("dimensions").map(String::as_str);
                return Ok(answered(&embedded(got, shape.tokens(&reply), dimensions)));
            }
            vectors.extend(got);
            if let Some(more) = shape.tokens(&reply) {
                tokens = Some(tokens.unwrap_or(0).saturating_add(more));
            }
        }
        let dimensions = request.params.get("dimensions").map(String::as_str);
        Ok(answered(&embedded(vectors, tokens, dimensions)))
    }

    /// A rerank call (PORT of `generate` of the old `crates/oneiron-server/src/models/rerank.rs`): the whole call is
    /// checked before its first batch is sent; the documents go in batches of the Setting
    /// `wire_rerank.batch_documents`, in order, each one request; every document is scored once, at its own place;
    /// the tokens summed, none when no answer counted any.
    fn serve_rerank(
        &self,
        cx: &ActContext,
        request: &SlotRequest,
        host: &str,
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let (query, documents) = match rerank::query_and_documents(request) {
            Ok(read) => read,
            Err(failure) => return Ok(answered(&SlotAnswer::Failed(bounded(failure)))),
        };
        let size =
            usize::try_from(self.number(cx, &keys::RERANK_BATCH_DOCUMENTS)).unwrap_or(usize::MAX);
        let (mut scores, mut tokens, mut stopped) =
            (vec![None; documents.len()], None::<u64>, None::<Failure>);
        for batch in rerank::batches(&documents, size) {
            let built = rerank::batch_request(&request.model, query, &batch);
            let built = Self::under_base(&request.route, built);
            let more = batch.offset + batch.documents.len() < documents.len();
            let result = if more {
                self.send_step(request, host, built, core)
            } else {
                self.send(request, host, built, core)
            };
            let far = match result {
                Ok(far) => far,
                // Old FIX 11228: keep earlier scores when a later batch fails. A hold still
                // waits. Neither a missing answer nor an unconfirmed send is safe to retry.
                Err(answer) if scores.iter().all(Option::is_none) => return answer,
                Err(Ok(answer)) => {
                    // An awaited refusal is a typed failure, not a hold. Keep
                    // the scores of earlier batches even on that path.
                    if let Ok(SlotAnswer::Failed(failure)) = postcard::from_bytes(&answer.output) {
                        stopped = Some(failure);
                        break;
                    }
                    return Ok(answer);
                }
                Err(Err(refusal)) => {
                    let class = if refusal.word == self.wire.name(words::ANSWER_NOT_AT_HAND) {
                        FailureClass::CutAfterSend
                    } else {
                        send_refusal_class(&refusal.word)
                    };
                    stopped = Some(bounded(Failure {
                        detail: format!("a later batch: {}", refusal.word),
                        ..Failure::of(class)
                    }));
                    break;
                }
            };
            // Old FIX 11228: a batch that fails ends the call there; what the batches before it scored is answered
            // as a partial (`rerank::ended`), never as a full list. A batch the provider answered is counted,
            // whatever it answered.
            let read = rerank::batch_answer(
                WireReply {
                    status: far.status,
                    headers: &far.headers,
                    body: &far.body,
                },
                batch.documents.len(),
            )
            .and_then(|(answered_scores, more)| {
                if let Some(more) = more {
                    tokens = Some(tokens.unwrap_or(0).saturating_add(more));
                }
                rerank::merge(&mut scores, &batch, answered_scores).ok_or_else(|| Failure {
                    detail: "scores".into(),
                    ..Failure::of(FailureClass::Empty)
                })
            });
            if let Err(failure) = read {
                stopped = Some(bounded(failure));
                break;
            }
        }
        match rerank::ended(&scores, stopped) {
            Ok((parts, partial)) => Ok(answered(&SlotAnswer::Served {
                parts,
                terminal: Terminal {
                    partial,
                    ..counted(tokens)
                },
            })),
            Err(failure) => Ok(answered(&SlotAnswer::Failed(bounded(failure)))),
        }
    }
}

/// The entries of `agentvoice.cloner`. Each is handed the caller's request and nothing of the caller's pack: the
/// provider's codec, the host, the base path and the login's handle are the request's `route`, and nothing the
/// route gives is looked up.
impl WireBody {
    /// The vendor and host of a cloner's route: a codec of a vendor that clones, a host a row of this wire's table
    /// covers, a login named by its handle. Anything else is refused before a request is built.
    fn cloner_route(&self, route: &Route) -> Result<(HostedWire, String), Refusal> {
        let vendor = match route.codec.as_str() {
            "cartesia.speech" | "elevenlabs.speech" => hosted(&route.codec),
            codec => {
                return Err(self.refusal(
                    words::NOT_CARRIED,
                    format!("the codec {codec:?} clones no voice"),
                ));
            }
        };
        let host = route
            .host
            .clone()
            .ok_or_else(|| self.refusal(words::CLONE_ROUTE_REFUSED, "the route names no host"))?;
        if !self
            .declaration
            .requests
            .shapes
            .iter()
            .any(|shape| shape.host == host)
        {
            return Err(self.refusal(
                words::CLONE_ROUTE_REFUSED,
                format!("no request row of this wire covers the host {host}"),
            ));
        }
        if route.login.is_none() {
            return Err(self.refusal(words::CLONE_ROUTE_REFUSED, "the route names no login"));
        }
        Ok((vendor, host))
    }

    /// The route's base path before the vendor's own path.
    fn under_base(route: &Route, built: WireRequest) -> WireRequest {
        WireRequest {
            path: format!("{}{}", route.base_path.trim_end_matches('/'), built.path),
            ..built
        }
    }

    /// `agentvoice.cloner.make`: ONE request that makes the voice, its description the make's act id. A request
    /// journalled to leave at the commit is not answered inside the act: Making, with no id (the look finds it).
    // The make's act id waits in a `clone_sent` row under the request's key: the core tells the request's end under
    // that key, not under the make's act id, and the outcome entry tells the offerer under the act id.
    fn clone_make(
        &self,
        cx: &ActContext,
        make: CloneMake,
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let (vendor, host) = self.cloner_route(&make.route)?;
        let built = speech_hosted::clone_request(
            vendor,
            &make.name,
            &make.language,
            &speech_hosted::act_marker(&make.act),
            &make.clips,
        )
        .map_err(|failure| {
            self.refusal(words::NOT_CARRIED, format!("the make: {}", failure.detail))
        })?;
        let far = match self.call_out(
            &make.route,
            &host,
            ports::OP_CLONE_MAKE,
            Self::under_base(&make.route, built),
            None,
            core,
        ) {
            PortAnswer::Journalled(key) => {
                return self.sent(
                    cx,
                    key,
                    make.act,
                    answered(&CloneMade {
                        provider_voice_id: None,
                        state: TargetState::Making,
                    }),
                );
            }
            answer => match self.far_answer(answer) {
                Ok(far) => far,
                Err(Err(refusal)) if refusal.word == self.wire.name(words::ANSWER_NOT_AT_HAND) => {
                    return Ok(answered(&CloneMade {
                        provider_voice_id: None,
                        state: TargetState::Making,
                    }));
                }
                Err(answer) => return answer,
            },
        };
        if !(200..300).contains(&far.status) {
            return Err(self.refusal(
                words::PROVIDER_REFUSED,
                format!("the make answered status {}", far.status),
            ));
        }
        let json = serde_json::from_slice::<serde_json::Value>(&far.body).unwrap_or_default();
        let voice = speech_hosted::cloned_voice(vendor, &json)
            .map_err(|_| self.refusal(words::UNREADABLE, "the make's answer names no voice"))?;
        Ok(answered(&CloneMade {
            provider_voice_id: Some(voice.provider_voice_id),
            state: voice.state,
        }))
    }

    /// `agentvoice.cloner.look`: the account's own voices, page after page until the list ends or the Setting
    /// `wire_speech_hosted.clone_look_pages_max` stops it, the voice found by the make's act id. A voice on no page
    /// read, a page that does not read, a cursor the list already gave, or a list longer than the bound is
    /// CannotTell: neither vendor documents a list as proof that a voice is not there.
    fn clone_look(
        &self,
        cx: &ActContext,
        look: CloneLook,
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let (vendor, host) = self.cloner_route(&look.route)?;
        let marker = speech_hosted::act_marker(&look.act);
        let mut after: Option<String> = None;
        let mut given = BTreeSet::new();
        for _ in 0..self.cap(cx, &keys::CLONE_LOOK_PAGES_MAX) {
            let built = speech_hosted::look_request(vendor, after.as_deref())
                .map_err(|failure| self.refusal(words::NOT_CARRIED, failure.detail))?;
            let far = match self.request_out(
                &look.route,
                &host,
                ports::OP_READ,
                Self::under_base(&look.route, built),
                core,
            ) {
                Ok(far) => far,
                Err(answer) => return answer,
            };
            if !(200..300).contains(&far.status) {
                break;
            }
            let json = serde_json::from_slice::<serde_json::Value>(&far.body).unwrap_or_default();
            match speech_hosted::voices_page(vendor, &json, &marker) {
                (Some(voice), _) => {
                    return Ok(answered(&CloneSeen::Made {
                        provider_voice_id: voice.provider_voice_id,
                        state: voice.state,
                    }));
                }
                (None, Some(next)) if given.insert(next.clone()) => after = Some(next),
                (None, _) => break,
            }
        }
        Ok(answered(&CloneSeen::CannotTell))
    }

    /// `agentvoice.cloner.delete`: ONE delete of the voice at the provider. `deleted` is true only when the provider
    /// answered the delete with success inside the act. `deleted: false` means NOT KNOWN YET: a delete journalled
    /// to leave at the commit (need MW-1), or an answer that proves neither end (`delete_end`). A refusal is "not
    /// deleted": the provider refused the request, so the voice stands as it stood.
    // The offerer reads `false` as "not known yet" (`deleted: None`), never "not deleted"; the outcome entry tells
    // the end of a journalled delete under the drop's act id, kept in a `clone_sent` row as the make's is.
    fn clone_delete(
        &self,
        cx: &ActContext,
        delete: CloneDelete,
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let (vendor, host) = self.cloner_route(&delete.route)?;
        let built = speech_hosted::delete_request(vendor, &delete.provider_voice_id)
            .map_err(|failure| self.refusal(words::NOT_CARRIED, failure.detail))?;
        let far = match self.call_out(
            &delete.route,
            &host,
            ports::OP_DELETE,
            Self::under_base(&delete.route, built),
            None,
            core,
        ) {
            PortAnswer::Journalled(key) => {
                return self.sent(
                    cx,
                    key,
                    delete.act,
                    answered(&CloneDeleted { deleted: false }),
                );
            }
            answer => match self.far_answer(answer) {
                Ok(far) => far,
                Err(Err(refusal)) if refusal.word == self.wire.name(words::ANSWER_NOT_AT_HAND) => {
                    return Ok(answered(&CloneDeleted { deleted: false }));
                }
                Err(answer) => return answer,
            },
        };
        match delete_end(far.status) {
            Some(deleted) if deleted => Ok(answered(&CloneDeleted { deleted })),
            None => Ok(answered(&CloneDeleted { deleted: false })),
            Some(_) => Err(self.refusal(
                words::PROVIDER_REFUSED,
                format!("the delete answered status {}", far.status),
            )),
        }
    }
}

/// What a provider's answer of status `status` to a voice's DELETE proves, read one way inline and when told:
/// `Some(true)` deleted (2xx); `Some(false)` NOT deleted, the provider refused the request (a 4xx but 404 and 410);
/// `None` NOT CONFIRMED. A 404 or 410 says only that the provider did not find the voice at that path: neither vendor's
/// wire here has a not-found form checked against its documentation, and its look proves no absence
/// (`clone_look`), so it is no proof that the voice is gone. A 5xx is no proof either way: the delete may have run.
fn delete_end(status: u16) -> Option<bool> {
    match status {
        200..=299 => Some(true),
        404 | 410 | 500.. => None,
        400..=499 => Some(false),
        _ => None,
    }
}

#[test]
fn delete_end_confirms_only_success_or_a_definite_client_error() {
    for status in [200, 204] {
        assert_eq!(delete_end(status), Some(true), "{status}");
    }
    for status in [400, 403] {
        assert_eq!(delete_end(status), Some(false), "{status}");
    }
    for status in [100, 301, 302, 404, 410, 500] {
        assert_eq!(delete_end(status), None, "{status}");
    }
}

/// The key of the row that keeps the offerer's act id of a request journalled to leave at the commit: the request
/// key the core tells that request's end under (`OutcomeTold::act`, `OutcomeTold::request`).
fn sent_key(act: core_pack_api::base::fingerprint::Id, request: u32) -> RowKey {
    RowKey::new(
        kinds::CLONE_SENT,
        postcard::to_allocvec(&(act, request)).expect("plain data"),
    )
}

impl WireBody {
    /// The answer `answer` of a make or a delete journalled to leave at the commit, with the row that keeps the
    /// offerer's act id `act` under the request's key, at the place this entry was handed.
    fn sent(
        &self,
        cx: &ActContext,
        key: core_pack_api::RequestKey,
        act: core_pack_api::base::fingerprint::Id,
        answer: Answer,
    ) -> Result<Answer, Refusal> {
        let row_key = sent_key(key.act, key.number);
        let draft = Draft::in_form(
            row_key.clone(),
            kinds::CLONE_SENT,
            cx.place,
            &CloneSent { act },
        )
        .map_err(|_| self.refusal(words::UNREADABLE, "the sent row"))?;
        Ok(Answer {
            batch: Batch::new().put(draft).expect(row_key, Expected::Absent),
            ..answer
        })
    }

    /// The outcome entry of the make (`ToldOf::Made`) or of the delete (`ToldOf::Deleted`): only the core calls it,
    /// at the place the entry that sent was handed, under the request's key; the offerer's act id is the sent row's.
    /// A make the provider took names its voice id: done; any other end the core proves: not done, with its word.
    /// CloneTold has no third state. Keep the correlation row on doubt: neither a
    /// positive nor a negative report is justified until a definite end is known.
    fn clone_end(
        &self,
        cx: &ActContext,
        view: &dyn View,
        what: ToldOf,
        told: OutcomeTold,
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        // Consume the send only after its definite end has reached the offerer.
        let key = sent_key(told.act, told.request);
        let Some(row) = view.get(&key).filter(|row| row.place.is_inside(&cx.place)) else {
            return Ok(answered(&()));
        };
        let sent: CloneSent = row
            .read_in_form()
            .map_err(|_| self.refusal(words::UNREADABLE, "the sent row"))?;
        let gone = Answer {
            batch: Batch::new()
                .delete(key.clone())
                .expect(key, Expected::Version(row.version())),
            ..answered(&())
        };
        let refused = || {
            (
                false,
                None,
                self.wire.name(words::PROVIDER_REFUSED).to_string(),
            )
        };
        let (done, provider_voice_id, word) = match told.outcome {
            OutsideOutcome::NotConfirmed => return Ok(answered(&())),
            OutsideOutcome::Failed { word } => (false, None, word.to_string()),
            OutsideOutcome::Sent { answer } => {
                let far = FarAnswer::read(&answer).ok_or_else(|| {
                    self.refusal(words::UNREADABLE, "the told answer does not read as one")
                })?;
                let json =
                    serde_json::from_slice::<serde_json::Value>(&far.body).unwrap_or_default();
                match (what, (200..300).contains(&far.status)) {
                    // A delete's answer reads as inline: only a refusal of the request is told as not deleted.
                    (ToldOf::Deleted, _) => match delete_end(far.status) {
                        Some(true) => (true, None, String::new()),
                        Some(false) => refused(),
                        None => return Ok(answered(&())),
                    },
                    (ToldOf::Made, false) => refused(),
                    // The shapes of the two vendors' answers do not overlap (`voice_id`, `id`): the one that reads.
                    (ToldOf::Made, true) => match [HostedWire::ElevenLabs, HostedWire::Cartesia]
                        .into_iter()
                        .find_map(|vendor| speech_hosted::cloned_voice(vendor, &json).ok())
                    {
                        Some(voice) => (true, Some(voice.provider_voice_id), String::new()),
                        None => {
                            return Err(
                                self.refusal(words::UNREADABLE, "the make's answer names no voice")
                            );
                        }
                    },
                }
            }
        };
        let end = CloneTold {
            act: sent.act,
            what,
            done,
            provider_voice_id,
            word,
        };
        let call = PortCall::new(ports::CLONER, ports::CLONE_TOLD)
            .filled_by(ports::CLONE_TOLD_FILLER)
            .at(cx.place);
        match core.call_port(
            &call,
            &postcard::to_allocvec(&end).expect("plain data"),
            None,
        ) {
            PortAnswer::Answered(_) => Ok(gone),
            PortAnswer::Refused(refusal) => Err(refusal),
            other => Err(self.refusal(
                words::ANSWER_NOT_AT_HAND,
                format!("the told end was answered otherwise ({other:?})"),
            )),
        }
    }
}

/// The hosted speech provider a codec name stands for.
fn hosted(codec: &str) -> HostedWire {
    match codec {
        "cartesia.speech" => HostedWire::Cartesia,
        "elevenlabs.speech" => HostedWire::ElevenLabs,
        _ => HostedWire::OpenAi,
    }
}

fn embed_documents(
    request: &SlotRequest,
) -> WireResult<(embed::EmbedShape, Vec<embed::EmbedDocument>)> {
    let shape = embed::EmbedShape::of_codec(&request.route.codec)
        .ok_or_else(|| crate::wire_common::fail(FailureClass::Unsupported, "codec"))?;
    Ok((shape, shape.documents(request, &request.model)?))
}

/// The same vector and usage contract for a fixed host and a named endpoint.
fn embedded(vectors: Vec<Vec<f32>>, tokens: Option<u64>, dimensions: Option<&str>) -> SlotAnswer {
    if let Err(failure) = media::one_width(&vectors, dimensions) {
        return SlotAnswer::Failed(failure);
    }
    SlotAnswer::Served {
        parts: vectors
            .into_iter()
            .map(|values| Part::Vector { values })
            .collect(),
        terminal: counted(tokens),
    }
}

/// The terminal of a call of several requests: the input tokens its answers counted, none when none counted any.
fn counted(tokens: Option<u64>) -> Terminal {
    let usage = tokens.map(|total| crate::forms::Usage {
        input: crate::forms::InputUsage {
            total,
            ..Default::default()
        },
        ..Default::default()
    });
    Terminal {
        finish: crate::forms::Finish::Stop,
        usage,
        model_answered: None,
        partial: None,
    }
}

/// An entry's answer: the form's bytes.
fn answered<T: Serialize>(value: &T) -> Answer {
    Answer {
        output: postcard::to_allocvec(value).expect("plain data"),
        ..Answer::default()
    }
}

impl CompiledBody for WireBody {
    fn named_reader(&self, frame: &outside::Frame) -> Option<Box<dyn outside::Reader>> {
        named::reader(self.wire, frame)
    }

    fn pin(&self) -> Pin {
        self.declaration.pin()
    }

    fn call(
        &self,
        name: &Name,
        cx: &ActContext,
        view: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let wire = self.wire;
        if name == &wire.describe() {
            // A remote wire names no model of its own: the catalogue's offers name the provider's models, and the
            // provider says at a call whether one is there.
            // The Gate keeps no answer of the serve entry exactly when its declaration says so: the word a call off
            // the record is handed on is read from the declaration, never written beside it.
            let serve_keeps_no_answer = self
                .declaration
                .verbs
                .iter()
                .any(|verb| verb.name == wire.serve() && verb.answer_not_kept);
            return Ok(answered(&SlotDescribed {
                models: Vec::new(),
                serve_keeps_no_answer,
            }));
        }
        if name == &wire.serve() {
            let (request, route) = self.slot_request(input)?;
            return self.serve(cx, view, request, route.as_deref(), core);
        }
        if intermediate(wire).is_some_and(|step| name == &wire.name(step)) {
            if core.calling_pack() != Some(wire.pack()) {
                return Err(self.refusal(words::NOT_CARRIED, "not this wire's request"));
            }
            return self.step(input, core);
        }
        if wire.fills_cloner() && name == &wire.name("clone_make") {
            return self.clone_make(cx, self.decode(name, input)?, core);
        }
        if wire.fills_cloner() && name == &wire.name("clone_look") {
            return self.clone_look(cx, self.decode(name, input)?, core);
        }
        if wire.fills_cloner() && name == &wire.name("clone_delete") {
            return self.clone_delete(cx, self.decode(name, input)?, core);
        }
        if wire.fills_cloner() && name == &wire.clone_end_entry("clone_make") {
            return self.clone_end(cx, view, ToldOf::Made, self.decode(name, input)?, core);
        }
        if wire.fills_cloner() && name == &wire.clone_end_entry("clone_delete") {
            return self.clone_end(cx, view, ToldOf::Deleted, self.decode(name, input)?, core);
        }
        Err(self.refusal(
            words::NOT_CARRIED,
            format!("{name} is no entry of {}", wire.pack()),
        ))
    }

    fn hook(
        &self,
        _hook: &Name,
        _cx: &ActContext,
        _view: &dyn View,
        _point: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }

    fn window_codec(&self) -> Option<&dyn core_pack_api::leave::WindowCodec> {
        has_window(self.wire).then_some(self)
    }
}
