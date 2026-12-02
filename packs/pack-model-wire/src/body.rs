//! The body of one wire: the entries that fill `model.slot` (and, for the hosted speech wire, `agentvoice.cloner`).
//! The core runs an entry only after the Gate has judged the call; the entry is handed the caller's request as the
//! `args` of its frame, at the caller's place, with its own Settings and view. It is handed no row of the caller's
//! pack: everything it needs is in the request (`route`).
//!
//! `serve` sends ONCE and answers `Served` or ONE `Failed` of the closed list; it never sends again and never walks.
//! The old rule kept (`crates/oneiron-llm/src/{anthropic,openai_compat}/backend.rs`, `gemini/mod.rs`): a request is
//! checked before it is built; a status becomes one failure class; one request for one attempt.

use crate::Wire;
use crate::declaration::{declaration, operation};
use crate::forms::{
    CallKind, CloneLook, CloneSeen, DETAIL_MAX_BYTES, Failure, FailureClass, Part, RESETS_MAX, Served, SlotAnswer, SlotDescribed, SlotRequest, Terminal, WireReply, WireRequest,
    WireResult,
};
use crate::speech_hosted::{self, HostedWire};
use crate::{chat, embed, gemini, image_request, keys, media, messages, ports, rerank, responses, words};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::secret::Destination;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::store::View;
use core_pack_api::{ActContext, ActInput, Answer, CompiledBody, CoreCalls, Declaration, FarAnswer, HookOutcome, HookPoint, LoginUse, Pin, PortAnswer, PortCall, RequestFrame};
use serde::Serialize;
use serde::de::DeserializeOwned;

/// The body of one wire.
pub struct WireBody {
    wire: Wire,
    declaration: Declaration,
}

/// The body of `wire`: hand it with [`crate::declaration`] of the same wire to the host.
pub fn body(wire: Wire) -> WireBody {
    WireBody { wire, declaration: declaration(wire) }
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
        Wire::Embed => &["openai.embed", "cohere.embed"],
        Wire::Rerank => &["cohere.rerank"],
        Wire::SpeechHosted => &["openai.transcribe", "openai.speech", "cartesia.speech", "elevenlabs.speech"],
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
        Wire::ImageOpenai | Wire::ImageGemini | Wire::ImageOpenrouter | Wire::ImageComfyui => &[Image],
    }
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
    SlotAnswer::Failed(bounded(Failure { detail: detail.to_string(), ..Failure::of(class) }))
}

impl WireBody {
    fn refusal(&self, last: &str, why: impl Into<String>) -> Refusal {
        Refusal::new(self.wire.name(last), why.into())
    }

    fn decode<T: DeserializeOwned>(&self, entry: &Name, input: &[u8]) -> Result<T, Refusal> {
        let unreadable = || self.refusal(words::UNREADABLE, format!("the request of {entry} does not read as the port's form"));
        let args = postcard::from_bytes::<ActInput>(input).map_err(|_| unreadable())?.args;
        postcard::from_bytes(&args).map_err(|_| unreadable())
    }

    /// A Setting in force: the value the Gate handed in, else the key's default.
    fn number(&self, cx: &ActContext, key: &Name) -> u64 {
        let declared = self.declaration.keys.iter().find(|k| &k.name == key).and_then(|k| k.default.as_int());
        cx.settings.get(key).and_then(Value::as_int).or(declared).and_then(|n| u64::try_from(n).ok()).unwrap_or(0)
    }

    fn switch(&self, cx: &ActContext, key: &Name) -> bool {
        let declared = self.declaration.keys.iter().find(|k| &k.name == key).and_then(|k| k.default.as_bool());
        cx.settings.get(key).and_then(Value::as_bool).or(declared).unwrap_or(false)
    }

    /// The check before a request is built: the kind and codec this wire carries, a host its table declares. A
    /// request this wire cannot carry ends the call (`unsupported`); a host it has no row for is a route refused
    /// (it hands on; need G19 for a host known only at run time).
    fn admit(&self, request: &SlotRequest) -> Result<String, SlotAnswer> {
        if !kinds(self.wire).contains(&request.kind) {
            return Err(failed(FailureClass::Unsupported, "kind"));
        }
        if !codecs(self.wire).contains(&request.route.codec.as_str()) {
            return Err(failed(FailureClass::Unsupported, "codec"));
        }
        let host = request.route.host.clone().ok_or_else(|| failed(FailureClass::RouteRefused, "no host"))?;
        if !self.declaration.requests.shapes.iter().any(|shape| shape.host == host) {
            return Err(failed(FailureClass::RouteRefused, "host not declared"));
        }
        Ok(host)
    }

    /// The request of the call, shaped by this wire's codec.
    fn build(&self, cx: &ActContext, request: &SlotRequest) -> WireResult<WireRequest> {
        // The limits of the offer's model, as the walk copied them from its row: the check before a request is built.
        let limits = &request.limits;
        // A mask needs a wire that carries one (old `supports_mask`): of these wires only the OpenAI image wire does.
        if self.wire != Wire::ImageOpenai && parts(request).any(|part| matches!(part, Part::ImageMask { .. })) {
            return Err(Failure { detail: "mask".into(), ..Failure::of(FailureClass::Unsupported) });
        }
        let built = match self.wire {
            Wire::Chat => chat::build_request(request, limits, false),
            Wire::Messages => messages::build_request(request, limits, self.number(cx, &keys::MESSAGES_MAX_OUTPUT_TOKENS), false),
            Wire::Gemini => gemini::build_request(request, limits, false),
            Wire::Responses => {
                let store = self.switch(cx, &keys::RESPONSES_STORE_AT_PROVIDER);
                responses::build_turn(request, limits, &responses::ResponsesChain::default(), store, false).map(|turn| turn.request)
            }
            // An embedding call and a rerank call are several requests: `serve_embed`, `serve_rerank`.
            Wire::Embed | Wire::Rerank => Err(Failure { detail: "several requests".into(), ..Failure::of(FailureClass::Unsupported) }),
            Wire::ImageOpenrouter => image_request::openrouter_build_image_request(request),
            Wire::ImageOpenai => media::openai_image_request(request),
            Wire::ImageGemini => media::gemini_image_request(request),
            Wire::SpeechHosted if request.route.codec == "openai.transcribe" => media::transcription_request(request),
            // A Speak call: text only, in one voice, checked whole by the codec before anything is built.
            Wire::SpeechHosted => speech_hosted::speech_request(hosted(&request.route.codec), request),
            // Need G19 (a host of the owner's own) and G25 (a session held by the broker): no row, no request.
            Wire::SystemOne | Wire::SpeechSoniox | Wire::SpeechVoxcpm2 | Wire::SpeechIrodori | Wire::ImageComfyui => Err(Failure { detail: "no row".into(), ..Failure::of(FailureClass::Unsupported) }),
        }?;
        Ok(WireRequest { path: format!("{}{}", request.route.base_path.trim_end_matches('/'), built.path), ..built })
    }

    /// The far side's answer as the port's: a status of success is read by the codec, any other is classed.
    fn settle(&self, cx: &ActContext, request: &SlotRequest, far: &FarAnswer) -> SlotAnswer {
        // The headers the core hands on (`retry-after`, the rate-limit family, `content-type`): a 429's reset is read
        // from them by the codec's classing.
        let reply = WireReply { status: far.status, headers: &far.headers, body: &far.body };
        if !(200..300).contains(&far.status) {
            let failure = match self.wire {
                Wire::Messages => messages::classify_status(reply),
                Wire::Gemini | Wire::ImageGemini => gemini::classify_status(reply),
                Wire::ImageOpenrouter => image_request::openrouter_classify_image_status(reply),
                _ => chat::classify_status(reply),
            };
            return SlotAnswer::Failed(bounded(failure));
        }
        if self.wire == Wire::SpeechHosted && request.kind == CallKind::Speak {
            // A spoken answer is audio, not JSON.
            let spoken = match hosted(&request.route.codec) {
                HostedWire::OpenAi => speech_hosted::parse_encoded_speech(request, reply),
                wire => speech_hosted::parse_speech(wire, reply),
            };
            return match spoken {
                Ok(part) => SlotAnswer::Served { parts: vec![part], terminal: counted(None) },
                Err(failure) => SlotAnswer::Failed(bounded(failure)),
            };
        }
        let Ok(json) = serde_json::from_slice::<serde_json::Value>(&far.body) else {
            return failed(FailureClass::Empty, "answer is not JSON");
        };
        let served: WireResult<Served> = match self.wire {
            Wire::Chat => chat::parse_response(&json, self.number(cx, &keys::CHAT_REFUSAL_MESSAGE_MAX_BYTES) as usize),
            Wire::Messages => messages::parse_response(&json),
            Wire::Gemini => gemini::parse_response(json),
            Wire::Responses => responses::parse_output(&json),
            Wire::ImageGemini => media::gemini_image_answer(&json),
            Wire::SpeechHosted => media::transcription_answer(&json),
            Wire::ImageOpenai => image_request::openai_prepare_image(request, &request.model).and_then(|prepared| media::openai_image_answer(json, &prepared.fields)),
            Wire::ImageOpenrouter => {
                image_request::openrouter_parse_image_response(&json, &request.model).map(|parts| (parts, Terminal { finish: crate::forms::Finish::Stop, usage: None, model_answered: None, partial: None }))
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
    fn send(&self, request: &SlotRequest, host: &str, built: WireRequest, core: &dyn CoreCalls) -> Result<FarAnswer, Result<Answer, Refusal>> {
        let login = request.route.login.map(|handle| LoginUse { login: handle.login, account: handle.account, destination: Destination { host: host.to_string(), subdomains: false } });
        let frame = RequestFrame { host: host.to_string(), method: built.method, path: built.path, query: built.query, headers: built.headers, body: built.body, login, look_up: None };
        let call = PortCall::new(self.wire.provider_port(), operation(self.wire, ports::OP_SEND));
        match core.call_port(&call, &frame.encode(), None) {
            PortAnswer::Answered(bytes) => FarAnswer::read(&bytes).ok_or_else(|| Err(self.refusal(words::UNREADABLE, "the far answer does not read as one"))),
            // Need MW-1: a send is journalled and leaves after the commit; its answer, the model's words, is not
            // handed back inside this act. Refusing the act sends nothing.
            PortAnswer::Journalled(_) => Err(Err(self.refusal(words::ANSWER_NOT_AT_HAND, "the request is journalled and its answer is not handed back inside the act (need MW-1)"))),
            PortAnswer::Held(held) => Err(Ok(Answer::waiting_on(held))),
            PortAnswer::DoneNotAtHand(why) => Err(Err(self.refusal(words::ANSWER_NOT_AT_HAND, format!("the request's answer is not at hand ({why:?})")))),
            PortAnswer::Refused(refusal) => Err(Err(refusal)),
        }
    }

    /// The entry for `model.slot.serve`: one request, one answer (an embedding call: one request per document).
    fn serve(&self, cx: &ActContext, request: SlotRequest, core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let host = match self.admit(&request) {
            Ok(host) => host,
            Err(answer) => return Ok(answered(&answer)),
        };
        // The one deadline of the call: an attempt whose deadline has passed at the act's moment is not started.
        // The wait of a request in flight is the broker's, and the request frame carries no deadline (need MW-16).
        if request.deadline.is_some_and(|deadline| cx.at >= deadline) {
            return Ok(answered(&failed(FailureClass::Timeout, "deadline")));
        }
        if self.wire == Wire::Embed {
            return self.serve_embed(&request, &host, core);
        }
        if self.wire == Wire::Rerank {
            return self.serve_rerank(cx, &request, &host, core);
        }
        let built = match self.build(cx, &request) {
            Ok(built) => built,
            Err(failure) => return Ok(answered(&SlotAnswer::Failed(bounded(failure)))),
        };
        match self.send(&request, &host, built, core) {
            Ok(far) => Ok(answered(&self.settle(cx, &request, &far))),
            Err(answer) => answer,
        }
    }

    /// An embedding call (PORT of `embed_released` of the old `crates/oneiron-llm/src/openai_compat/media.rs`): the
    /// whole call is checked before its first document is sent; each document is one request; the vectors in
    /// order, all of one width; the tokens summed, none when no answer reported any.
    fn serve_embed(&self, request: &SlotRequest, host: &str, core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let shape = if request.route.codec == "cohere.embed" { embed::EmbedShape::Cohere } else { embed::EmbedShape::OpenAi };
        let documents = match shape.documents(request, &request.model) {
            Ok(documents) => documents,
            Err(failure) => return Ok(answered(&SlotAnswer::Failed(bounded(failure)))),
        };
        let (mut vectors, mut tokens) = (Vec::new(), None::<u64>);
        for document in documents {
            let base = request.route.base_path.trim_end_matches('/');
            let built = WireRequest { path: format!("{base}{}", document.request.path), ..document.request };
            let far = match self.send(request, host, built, core) {
                Ok(far) => far,
                Err(answer) => return answer,
            };
            if !(200..300).contains(&far.status) {
                return Ok(answered(&SlotAnswer::Failed(bounded(chat::classify_status(WireReply { status: far.status, headers: &far.headers, body: &far.body })))));
            }
            let reply = serde_json::from_slice::<serde_json::Value>(&far.body).unwrap_or_default();
            let Some(got) = shape.vectors(&reply, document.count) else {
                return Ok(answered(&failed(FailureClass::Empty, "vectors")));
            };
            vectors.extend(got);
            if let Some(more) = shape.tokens(&reply) {
                tokens = Some(tokens.unwrap_or(0).saturating_add(more));
            }
        }
        if let Err(failure) = media::one_width(&vectors, request.params.get("dimensions").map(String::as_str)) {
            return Ok(answered(&SlotAnswer::Failed(failure)));
        }
        let parts = vectors.into_iter().map(|values| crate::forms::Part::Vector { values }).collect();
        Ok(answered(&SlotAnswer::Served { parts, terminal: counted(tokens) }))
    }

    /// A rerank call (PORT of `generate` of the old `crates/oneiron-server/src/models/rerank.rs`): the whole call is
    /// checked before its first batch is sent; the documents go in batches of the Setting
    /// `wire_rerank.batch_documents`, in order, each one request; every document is scored once, at its own place;
    /// the tokens summed, none when no answer counted any.
    fn serve_rerank(&self, cx: &ActContext, request: &SlotRequest, host: &str, core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let (query, documents) = match rerank::query_and_documents(request) {
            Ok(read) => read,
            Err(failure) => return Ok(answered(&SlotAnswer::Failed(bounded(failure)))),
        };
        let size = usize::try_from(self.number(cx, &keys::RERANK_BATCH_DOCUMENTS)).unwrap_or(usize::MAX);
        let base = request.route.base_path.trim_end_matches('/');
        let (mut scores, mut tokens) = (vec![None; documents.len()], None::<u64>);
        for batch in rerank::batches(&documents, size) {
            let built = rerank::batch_request(&request.model, query, &batch);
            let far = match self.send(request, host, WireRequest { path: format!("{base}{}", built.path), ..built }, core) {
                Ok(far) => far,
                Err(answer) => return answer,
            };
            // NAMES[model-routing]: the port's answer has no partial (MW-11): a batch that fails fails the call, and
            // the scores of the batches before it are never shown as a full list (old FIX 11228 answered a partial).
            let (answered_scores, more) = match rerank::batch_answer(WireReply { status: far.status, headers: &far.headers, body: &far.body }, batch.documents.len()) {
                Ok(read) => read,
                Err(failure) => return Ok(answered(&SlotAnswer::Failed(bounded(failure)))),
            };
            if rerank::merge(&mut scores, &batch, answered_scores).is_none() {
                return Ok(answered(&failed(FailureClass::Empty, "scores")));
            }
            if let Some(more) = more {
                tokens = Some(tokens.unwrap_or(0).saturating_add(more));
            }
        }
        let Some(scores) = scores.into_iter().collect::<Option<Vec<f32>>>() else {
            return Ok(answered(&failed(FailureClass::Empty, "scores")));
        };
        let parts = scores.into_iter().enumerate().map(|(index, score)| crate::forms::Part::Score { index: u32::try_from(index).unwrap_or(u32::MAX), score }).collect();
        Ok(answered(&SlotAnswer::Served { parts, terminal: counted(tokens) }))
    }
}

/// Every part of a request, in order.
fn parts(request: &SlotRequest) -> impl Iterator<Item = &Part> {
    request.messages.iter().flat_map(|message| &message.parts)
}

/// The hosted speech provider a codec name stands for.
fn hosted(codec: &str) -> HostedWire {
    match codec {
        "cartesia.speech" => HostedWire::Cartesia,
        "elevenlabs.speech" => HostedWire::ElevenLabs,
        _ => HostedWire::OpenAi,
    }
}

/// The terminal of a call of several requests: the input tokens its answers counted, none when none counted any.
fn counted(tokens: Option<u64>) -> Terminal {
    let usage = tokens.map(|total| crate::forms::Usage { input: crate::forms::InputUsage { total, ..Default::default() }, ..Default::default() });
    Terminal { finish: crate::forms::Finish::Stop, usage, model_answered: None, partial: None }
}

/// An entry's answer: the form's bytes.
fn answered<T: Serialize>(value: &T) -> Answer {
    Answer { output: postcard::to_allocvec(value).expect("plain data"), ..Answer::default() }
}

impl CompiledBody for WireBody {
    fn pin(&self) -> Pin {
        self.declaration.pin()
    }

    fn call(&self, name: &Name, cx: &ActContext, _view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let wire = self.wire;
        if name == &wire.describe() {
            // A remote wire names no model of its own: the catalogue's offers name the provider's models, and the
            // provider says at a call whether one is there.
            // The Gate keeps no answer of the serve entry exactly when its declaration says so: the word a call off
            // the record is handed on is read from the declaration, never written beside it.
            let serve_keeps_no_answer = self.declaration.verbs.iter().any(|verb| verb.name == wire.serve() && verb.answer_not_kept);
            return Ok(answered(&SlotDescribed { models: Vec::new(), serve_keeps_no_answer }));
        }
        if name == &wire.serve() {
            let request: SlotRequest = self.decode(name, input)?;
            return self.serve(cx, request, core);
        }
        if wire.fills_cloner() && name == &wire.name("clone_look") {
            // NAMES[agent-voices]: the request names the provider by name only, with no route and no login: the
            // provider cannot be asked yet, and a look that cannot ask is "cannot tell", never "not there".
            let _look: CloneLook = self.decode(name, input)?;
            return Ok(answered(&CloneSeen::CannotTell));
        }
        if wire.fills_cloner() && (name == &wire.name("clone_make") || name == &wire.name("clone_delete")) {
            return Err(self.refusal(words::NOT_CARRIED, format!("{name}: the cloner's request names no route or login of the provider (a line for the lead)")));
        }
        Err(self.refusal(words::NOT_CARRIED, format!("{name} is no entry of {}", wire.pack())))
    }

    fn hook(&self, _hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}
