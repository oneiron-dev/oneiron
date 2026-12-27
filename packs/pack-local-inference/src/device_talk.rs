// NEW (the wire is locked in WIRE-LOCKED.md, sections i and j: the contract is each recorded frame's `json_utf8`)
//! ONE CALL TO A DEVICE WORKER, as values: the frame the host sends, what it may hear back, and the call's end. A
//! device worker holds several loaded models, each under a handle. A `generate` names one of them, and streams unless
//! the call's parameter `stream` is `false`.
//!
//! THE ANSWER HAS ONE SOURCE, the `final` frame's `message.content`, for `text_json` and `chat_json` alike and as the
//! worker wrote it (a U+FFFD in it is the model's own). The texts of the `token` frames are read past: [`Talk`] has
//! no place for one, so no broken, refused or cancelled call can leave a part of an answer behind.
//!
//! THE STREAM IS EXACT: `accepted`, `admitted`, `first_token`, `token`..., `final`, each `seq` one above the last,
//! from 0. A call that does not stream is spoken no `token`. A frame that is not the next one ends the call by name
//! ([`Unserved`]). What the worker says after it can no longer be told apart, so whoever holds the socket drops it on
//! an error of [`Talk::hear`], and only then.

use crate::exl3_frame::{
    CHAT_JSON, OutgoingFrame, SCHEMA_VERSION, TEXT_JSON, decode_payload, refusal_code,
    refusal_is_request, region as input_region,
};
use crate::forms::slot::{Failure, FailureClass, Message, Part, Role, SlotAnswer, SlotRequest};
use crate::organ_entry::{
    TextFinish, TextGenerateOutcome, slot_request_to_text_generate, text_generate_to_slot_answer,
};
use crate::slot_failure::{Unserved, unserved_answer};
use core_pack_api::body::MODEL_NAME_BYTES;
use serde::Serialize;
use serde_json::{Map, Value as JsonValue, json};

/// What a loaded model takes as its input.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InputEncoding {
    /// `{"text"}`: a continuation, without a chat template.
    TextJson,
    /// `{"messages"}`: a conversation, which the worker renders itself.
    ChatJson,
}

/// One call to a loaded model: its parameters, and the input that travels beside the frame as a file.
#[derive(Clone, Debug)]
pub struct DeviceCall {
    handle: String,
    encoding: InputEncoding,
    max_tokens: u64,
    params: Map<String, JsonValue>,
    /// Whether the worker speaks the tokens as they come. Without them it is quiet from `first_token` to `final`.
    stream: bool,
    input: Vec<u8>,
}

/// A message as the worker reads it, its keys in the order of the record.
#[derive(Serialize)]
struct ChatLine {
    role: &'static str,
    content: String,
}

#[derive(Serialize)]
struct Chat {
    messages: Vec<ChatLine>,
}

impl DeviceCall {
    /// The call of an admitted request to the model loaded as `request.model`. What this path does not carry (a
    /// tool, a part that is no text) is answered as a failure, never left out of what the model is told.
    pub fn of(request: &SlotRequest, encoding: InputEncoding) -> Result<DeviceCall, SlotAnswer> {
        let ask = slot_request_to_text_generate(request)?;
        let of_a_tool = |message: &Message| message.role == Role::Tool;
        if !request.tools.is_empty() || request.messages.iter().any(of_a_tool) {
            return Err(unserved_answer(Unserved::KindNotTaken));
        }
        let given = |name: &str| request.params.get(name);
        let return_token_ids = given("return_token_ids")
            .map(|raw| raw.parse::<bool>())
            .transpose()
            .map_err(|_| wrong_request("local.invalid_return_token_ids"))?;
        let stream = given("stream").map_or(Ok(true), |raw| raw.parse::<bool>());
        let stream = stream.map_err(|_| wrong_request("local.invalid_stream"))?;
        // What the caller tells the model's chat template, whether it thinks before it answers among it. A continuation
        // has no template.
        let chat_template_kwargs = given("chat_template_kwargs")
            .map(|raw| serde_json::from_str::<Map<String, JsonValue>>(raw))
            .transpose()
            .map_err(|_| wrong_request("local.invalid_chat_template_kwargs"))?
            .filter(|_| encoding == InputEncoding::ChatJson);
        // A parameter the caller did not give is not sent: the worker's own default stands.
        let params = [
            ("max_tokens", Some(json!(ask.max_tokens))),
            (
                "temperature",
                given("temperature").map(|_| json!(ask.temperature)),
            ),
            ("top_k", ask.top_k.map(JsonValue::from)),
            ("top_p", ask.top_p.map(JsonValue::from)),
            ("seed", ask.seed.map(JsonValue::from)),
            ("return_token_ids", return_token_ids.map(JsonValue::from)),
            (
                "chat_template_kwargs",
                chat_template_kwargs.map(JsonValue::from),
            ),
        ];
        let input = match encoding {
            InputEncoding::TextJson => plain(&json!({ "text": ask.text })),
            InputEncoding::ChatJson => plain(&Chat {
                messages: request.messages.iter().map(chat_line).collect(),
            }),
        };
        Ok(DeviceCall {
            handle: request.model.clone(),
            encoding,
            max_tokens: ask.max_tokens,
            params: params
                .into_iter()
                .filter_map(|(name, value)| Some((name.to_string(), value?)))
                .collect(),
            stream,
            input,
        })
    }

    /// The `generate` frame. Its request and its input share the number `id`.
    pub fn frame(&self, id: u64, epoch: &str) -> Vec<u8> {
        let encoding = match self.encoding {
            InputEncoding::TextJson => TEXT_JSON,
            InputEncoding::ChatJson => CHAT_JSON,
        };
        let input = input_region(id, self.input.len() as u64, encoding);
        plain(&OutgoingFrame {
            v: SCHEMA_VERSION,
            op: "generate",
            request_id: id,
            epoch: Some(epoch),
            body: json!({ "model": self.handle, "input": input, "params": self.params, "stream": self.stream }),
        })
    }

    /// The bytes of the file that travels beside the frame.
    pub fn input(&self) -> &[u8] {
        &self.input
    }

    /// The call as it is heard, once its frame was sent under this number to the worker of this epoch.
    pub fn talk(&self, id: u64, epoch: &str) -> Talk {
        Talk {
            id,
            epoch: epoch.to_string(),
            handle: self.handle.clone(),
            stage: Stage::Asked,
            next_seq: 0,
            tokens_left: if self.stream {
                self.max_tokens.saturating_add(SPARE_TOKEN_FRAMES)
            } else {
                0
            },
            cancel: Cancel::No,
        }
    }
}

/// How many `token` frames more than the tokens asked for a call may hear before it is out of place.
const SPARE_TOKEN_FRAMES: u64 = 64;

fn chat_line(message: &Message) -> ChatLine {
    let role = match message.role {
        Role::System => "system",
        Role::User => "user",
        Role::Assistant => "assistant",
        Role::Tool => "tool",
    };
    let text = |part: &Part| match part {
        Part::Text { text, .. } => text.clone(),
        _ => unreachable!("parts validated above"),
    };
    let content = message.parts.iter().map(text).collect();
    ChatLine { role, content }
}

fn plain(value: &impl Serialize) -> Vec<u8> {
    serde_json::to_vec(value).expect("a frame is plain data")
}

/// The answer to a request that is wrong at every offer: the call ends.
fn wrong_request(detail: &str) -> SlotAnswer {
    SlotAnswer::Failed(Failure {
        class: FailureClass::InvalidRequest,
        retry_after_secs: None,
        resets_at: Vec::new(),
        spent: None,
        detail: detail.into(),
    })
}

/// How far the worker is with a call.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Stage {
    Asked,
    Accepted,
    Admitted,
    Speaking,
    Over,
}

/// How far the host's cancel is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Cancel {
    No,
    Sent,
    Acknowledged,
}

/// One call as it is heard, frame by frame.
#[derive(Clone, Debug)]
pub struct Talk {
    id: u64,
    epoch: String,
    handle: String,
    stage: Stage,
    next_seq: u64,
    tokens_left: u64,
    cancel: Cancel,
}

/// The end of a call.
#[derive(Clone, Debug, PartialEq)]
pub enum Ended {
    Answered(Answered),
    /// The worker is well and gave no answer: the failure the walk reads.
    NotServed(SlotAnswer),
    /// The worker released the call the host cancelled.
    Cancelled,
}

/// A call answered whole.
#[derive(Clone, Debug, PartialEq)]
pub struct Answered {
    pub text: String,
    pub receipt: CallReceipt,
}

/// What an answered call cost, how it finished and who made it, by its `final`: no word of the answer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CallReceipt {
    pub prompt_tokens: u64,
    pub completion_tokens: u64,
    pub finish: TextFinish,
    /// `usage.inference_calls[0].worker`, whole: the identity of the loaded model that answered.
    pub worker: JsonValue,
}

impl Answered {
    pub fn into_slot_answer(self) -> SlotAnswer {
        text_generate_to_slot_answer(TextGenerateOutcome {
            text: self.text,
            finish: self.receipt.finish,
            prompt_tokens: self.receipt.prompt_tokens,
            completion_tokens: self.receipt.completion_tokens,
        })
    }
}

impl CallReceipt {
    /// The name of the model for the act's own receipt: the handle, and the hash of the model's file as the worker's
    /// identity pins it. None where it pins no hash: no other word of a worker comes to stand on a receipt.
    pub fn model_name(&self, handle: &str) -> Option<String> {
        let pin = self.worker["identity"]["model"].as_str()?;
        let (hash, digits) = pin.split_once(':')?;
        let is_a_hash = ["blake3", "sha256"].contains(&hash)
            && digits.len() == 64
            && digits.bytes().all(|digit| digit.is_ascii_hexdigit());
        let name = format!("{handle}@{pin}");
        (is_a_hash && name.len() <= MODEL_NAME_BYTES).then_some(name)
    }
}

impl Talk {
    /// The frame that cancels the call, for the socket it was asked on. From here on the call ends only as
    /// [`Ended::Cancelled`]: an answer or a refusal that crossed the cancel is let go.
    pub fn cancel(&mut self) -> Vec<u8> {
        self.cancel = Cancel::Sent;
        plain(&OutgoingFrame {
            v: SCHEMA_VERSION,
            op: "cancel",
            request_id: self.id,
            epoch: None,
            body: json!({}),
        })
    }

    /// Hears the worker's next frame: the call's end when this is it.
    pub fn hear(&mut self, payload: &[u8]) -> Result<Option<Ended>, Unserved> {
        let frame = decode_payload(payload).ok_or(Unserved::FrameNotRead)?;
        if frame.request_id != self.id || frame.epoch.as_ref() != Some(&self.epoch) {
            return Err(Unserved::FrameNotRead);
        }
        let op = frame.op.as_str();
        // Two frames answer a request by themselves and may come without a number: a refusal (so the record has it),
        // and the acknowledgement of a cancel that came after the end.
        let alone = matches!(
            (self.stage, op),
            (Stage::Asked, "refused") | (Stage::Over, "cancel_ack")
        );
        if frame.seq != Some(self.next_seq) && !(alone && frame.seq.is_none()) {
            return Err(Unserved::SeqBroken);
        }
        self.next_seq += 1;
        let mut ended = None;
        match (self.stage, op) {
            (Stage::Asked, "accepted") => self.stage = Stage::Accepted,
            (Stage::Accepted, "admitted") => self.stage = Stage::Admitted,
            (Stage::Admitted, "first_token") => self.stage = Stage::Speaking,
            (Stage::Speaking, "token") if self.tokens_left > 0 => self.tokens_left -= 1,
            (Stage::Speaking, "final") => {
                ended = Some(match self.answered(&frame.body) {
                    Ok(answered) => Ended::Answered(answered),
                    Err(why) => Ended::NotServed(unserved_answer(why)),
                });
            }
            (Stage::Asked, "refused") => {
                ended = Some(Ended::NotServed(refused(refusal_code(&frame.body))));
            }
            (_, "cancel_ack") if self.cancel == Cancel::Sent => self.cancel = Cancel::Acknowledged,
            (_, "released")
                if self.cancel == Cancel::Acknowledged && frame.body["outcome"] == "cancelled" =>
            {
                ended = Some(Ended::Cancelled);
            }
            _ => return Err(Unserved::OpOutOfPlace),
        }
        if ended.is_some() {
            self.stage = Stage::Over;
        }
        Ok(match self.cancel {
            Cancel::No => ended,
            Cancel::Acknowledged if self.stage == Stage::Over => Some(Ended::Cancelled),
            Cancel::Sent | Cancel::Acknowledged => None,
        })
    }

    /// What a `final` says: an answer only when it is done and gives its message's content.
    fn answered(&self, body: &JsonValue) -> Result<Answered, Unserved> {
        if body["outcome"] != "done" {
            return Err(Unserved::WorkerFailed);
        }
        let content = body["message"]["content"].as_str();
        let text = content.ok_or(Unserved::DoneWithoutMessage)?.to_string();
        let finish = match body["finish_reason"].as_str() {
            Some("stop") => TextFinish::Stop,
            Some("length") => TextFinish::Length,
            _ => return Err(Unserved::FrameNotRead),
        };
        let usage = &body["usage"];
        let counted = |name: &str| usage[name].as_u64().ok_or(Unserved::FrameNotRead);
        let receipt = CallReceipt {
            prompt_tokens: counted("prompt_tokens")?,
            completion_tokens: counted("completion_tokens")?,
            finish,
            worker: usage["inference_calls"][0]["worker"].clone(),
        };
        if body["model"] != self.handle.as_str() || !receipt.worker.is_object() {
            return Err(Unserved::FrameNotRead);
        }
        Ok(Answered { text, receipt })
    }
}

/// The answer to a call the worker refused. A handle it does not hold is a model that is not here: the walk tries the
/// next offer, and the worker is well as it stands.
fn refused(code: &str) -> SlotAnswer {
    match code {
        "unknown_model" => unserved_answer(Unserved::NotHere),
        code if refusal_is_request(code) => wrong_request(code),
        _ => unserved_answer(Unserved::NotReady),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::forms::slot::CallKind;
    use crate::slot_failure::tests::request;
    use proptest::prelude::*;
    use proptest::sample::Index;

    /// The ops of the wire, and one that is not of it.
    const OPS: [&str; 8] = [
        "accepted",
        "admitted",
        "first_token",
        "token",
        "final",
        "refused",
        "cancel_ack",
        "tool_call",
    ];

    /// A right stream of the call 7 with these token texts; its answer is not their texts joined.
    fn stream(tokens: &[String]) -> Vec<JsonValue> {
        let worker = json!({ "kind": "neon-decode" });
        let last = json!({
            "outcome": "done", "model": "a-handle", "finish_reason": "stop",
            "message": { "role": "assistant", "content": "the answer" },
            "usage": { "prompt_tokens": 5, "completion_tokens": 2, "inference_calls": [{ "worker": worker }] },
        });
        let begun = ["accepted", "admitted", "first_token"].map(|op| (op, json!({})));
        let spoken = tokens.iter().map(|text| ("token", json!({ "text": text })));
        begun
            .into_iter()
            .chain(spoken)
            .chain([("final", last)])
            .enumerate()
            .map(|(seq, (op, body))| {
                json!({ "v": 1, "op": op, "request_id": 7, "epoch": "e", "body": body, "seq": seq })
            })
            .collect()
    }

    fn heard(frames: &[JsonValue]) -> Result<Option<Ended>, Unserved> {
        let request = request(CallKind::Generate, "a-handle", None);
        let call = DeviceCall::of(&request, InputEncoding::ChatJson).expect("a call");
        let mut talk = call.talk(7, "e");
        for frame in frames {
            let ended = talk.hear(&plain(frame))?;
            if ended.is_some() {
                return Ok(ended);
            }
        }
        Ok(None)
    }

    /// A call streams unless its `stream` says `false`. Then its frame says so, a `token` before its final is out of
    /// place, and its final alone is in place.
    #[test]
    fn a_call_that_does_not_stream_says_so_and_is_spoken_no_token() {
        let mut asked = request(CallKind::Generate, "a-handle", None);
        for (given, streams) in [(None, true), (Some("true"), true), (Some("false"), false)] {
            let given = given.map(|given: &str| ("stream".to_string(), given.to_string()));
            asked.params.extend(given);
            let call = DeviceCall::of(&asked, InputEncoding::ChatJson).expect("a call");
            let frame: JsonValue = serde_json::from_slice(&call.frame(7, "e")).unwrap();
            assert_eq!(frame["body"]["stream"], streams);
            let fault = |tokens: &[String]| {
                let (mut talk, frames) = (call.talk(7, "e"), stream(tokens));
                let mut heard = frames.iter().map(|frame| talk.hear(&plain(frame)));
                heard.find_map(Result::err)
            };
            assert_eq!(fault(&[]), None);
            let at_a_token = (!streams).then_some(Unserved::OpOutOfPlace);
            assert_eq!(fault(&["a".to_string()]), at_a_token);
        }
        asked.params.insert("stream".into(), "perhaps".into());
        let refused = DeviceCall::of(&asked, InputEncoding::ChatJson).unwrap_err();
        assert_eq!(refused, wrong_request("local.invalid_stream"));
    }

    /// What a caller tells a model's chat template goes on to the worker as it stands, for a conversation alone; one
    /// that tells it nothing sends nothing, and one that is no object of JSON is refused.
    #[test]
    fn what_a_chat_template_is_told_goes_on_with_a_conversation() {
        let mut asked = request(CallKind::Generate, "a-handle", None);
        let sent = |asked: &SlotRequest, encoding| {
            let call = DeviceCall::of(asked, encoding).expect("a call");
            let frame: JsonValue = serde_json::from_slice(&call.frame(7, "e")).unwrap();
            frame["body"]["params"].get("chat_template_kwargs").cloned()
        };
        assert_eq!(sent(&asked, InputEncoding::ChatJson), None);
        let name = "chat_template_kwargs";
        let quiet = json!({"enable_thinking": false});
        asked.params.insert(name.into(), quiet.to_string());
        assert_eq!(sent(&asked, InputEncoding::ChatJson), Some(quiet));
        assert_eq!(sent(&asked, InputEncoding::TextJson), None);
        for wrong in ["false", "{enable_thinking: false}"] {
            asked.params.insert(name.into(), wrong.into());
            let refused = DeviceCall::of(&asked, InputEncoding::ChatJson).unwrap_err();
            let why = wrong_request("local.invalid_chat_template_kwargs");
            assert_eq!(refused, why);
        }
    }

    proptest! {
        /// The final's content is the answer whatever the tokens said, and one fault anywhere before it (a frame
        /// lost, said twice, of another call or start, or under any other op) is a failure by name.
        #[test]
        fn a_stream_answers_by_its_final_or_fails_by_name(
            tokens in prop::collection::vec(".{0,3}", 0..5), at: Index, fault in 0..12_usize,
        ) {
            let right = stream(&tokens);
            let Ok(Some(Ended::Answered(answered))) = heard(&right) else { panic!("it answers") };
            prop_assert_eq!(answered.text, "the answer");
            let at = at.index(right.len() - 1);
            let mut wrong = right.clone();
            match fault {
                0 => drop(wrong.remove(at)),
                1 => wrong.insert(at, right[at].clone()),
                2 => wrong[at]["request_id"] = json!(8),
                3 => wrong[at]["epoch"] = json!("another"),
                op => wrong[at]["op"] = json!(OPS[op - 4]),
            }
            prop_assume!(wrong != right);
            let ended = heard(&wrong);
            prop_assert!(matches!(ended, Err(_) | Ok(Some(Ended::NotServed(_)))), "{:?}", ended);
        }
    }
}
