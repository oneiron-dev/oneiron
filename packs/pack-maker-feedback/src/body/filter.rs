//! The filter of a preview: every free text of a bundle is read by the tag slot of model routing (the nested
//! call `model.tag`), and the spans it recognises are replaced by their labels (`text_filter`, the old rule).
//! A filter that cannot run stops nothing here: the preview then says `NotFiltered` and shows the bytes as
//! written, and nothing leaves without a yes to exactly those bytes.

use crate::bundle_codec::FeedbackBundle;
use crate::text_filter::{FilterRefused, RecognisedSpan, apply_recognised_spans, filter_bundle};
use core_pack_api::base::register::Name;
use core_pack_api::rows::scope::Moment;
use core_pack_api::rows::store::RowKey;
use core_pack_api::{ActContext, ActInput, CoreCalls, HeldAct, InnerCall};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

// NAMES[model-routing]: the hub's verb and its forms, spelt again from its published names (postcard, fields and
// variants in this order); the tag slot's request and answer travel as JSON text in one text part.
const MODEL_TAG: Name = Name::new("model.tag");
const TAG_PURPOSE: &str = "tag";

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct CallAsked {
    bind: Bind,
    messages: Vec<Message>,
    tools: Vec<ToolSpec>,
    params: BTreeMap<String, String>,
    schema: Option<String>,
    deadline: Option<Moment>,
    nobody_waits: bool,
    voice: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
enum Bind {
    Role(String),
    Purpose(String),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Message {
    role: Role,
    parts: Vec<Part>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
enum Role {
    System,
    User,
    Assistant,
    Tool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
enum Part {
    Text { text: String, signature: Option<String> },
    Reasoning { text: String, signature: Option<String>, kind: ReasoningKind, data: Option<String> },
    ToolCall { call_id: String, name: String, input: String, signature: Option<String> },
    ToolResult { call_id: String, output: String, is_error: bool },
    Image { media_type: String, image: ImageContent },
    Audio { media_type: String, data: String },
    Vector { values: Vec<f32> },
    Score { index: u32, score: f32 },
    ImageMask { media_type: String, image: ImageContent },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
enum ReasoningKind {
    Full,
    Summary,
    Encrypted,
    Count,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
enum ImageContent {
    Base64 { data: String },
    Url { url: String },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct ToolSpec {
    name: String,
    description: String,
    input_schema: String,
}

/// The head of the hub's answer: its parts are all the filter reads.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct CallAnsweredHead {
    parts: Vec<Part>,
}

/// The tag slot's request, as its JSON: one turn of one message, the text the filter asks about.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
struct TagRequest {
    turn: String,
    messages: Vec<TagMessage>,
    context: Vec<TagMessage>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
struct TagMessage {
    id: String,
    text: String,
}

/// What the filter reads of the tag slot's answer: its spans. Everything else the tagger says is not the filter's.
#[derive(Clone, Debug, PartialEq, Deserialize)]
struct TagSpans {
    spans: Vec<TagSpan>,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
struct TagSpan {
    message: usize,
    start: usize,
    end: usize,
    label: String,
}

/// The spans the tag slot recognises in one text, sent as its request's only message. `Err(held)`: the hub's
/// act waits for a person, and so does the preview.
fn recognise(cx: &ActContext, core: &dyn CoreCalls, text: &str) -> Result<Result<Vec<RecognisedSpan>, FilterRefused>, HeldAct> {
    let request = TagRequest { turn: "feedback.filter".to_string(), messages: vec![TagMessage { id: "m0".to_string(), text: text.to_string() }], context: Vec::new() };
    let asked = CallAsked {
        bind: Bind::Purpose(TAG_PURPOSE.to_string()),
        messages: vec![Message { role: Role::User, parts: vec![Part::Text { text: serde_json::to_string(&request).expect("plain data"), signature: None }] }],
        tools: Vec::new(),
        params: BTreeMap::new(),
        schema: None,
        deadline: None,
        nobody_waits: false,
        voice: None,
    };
    // A caller of the hub that may be held first names the place's fill turn, so one yes covers the hub's walk.
    let fill_turn = RowKey::new(Name::new("model.fill"), postcard::to_allocvec(&cx.place).expect("plain data"));
    let input = ActInput { args: postcard::to_allocvec(&asked).expect("plain data"), binds: vec![fill_turn], ..ActInput::default() }.encode();
    match core.call_verb(&MODEL_TAG, &input) {
        InnerCall::Done(bytes) => {
            let answered = postcard::take_from_bytes::<CallAnsweredHead>(&bytes).ok().and_then(|(head, _)| match head.parts.into_iter().next() {
                Some(Part::Text { text, .. }) => serde_json::from_str::<TagSpans>(&text).ok(),
                _ => None,
            });
            Ok(answered.map(|read| read.spans.into_iter().map(|span| RecognisedSpan { message: span.message, start: span.start, end: span.end, label: span.label }).collect()).ok_or(FilterRefused::Unavailable))
        }
        InnerCall::Held(held) => Err(held),
        // No tagger here, a refusal, or an answer of an earlier run that is not at hand: the filter did not run.
        InnerCall::DoneNotAtHand(_) | InnerCall::Refused(_) => Ok(Err(FilterRefused::Unavailable)),
    }
}

/// The bundle with every free text filtered, or as built when the filter could not run on one of them (nothing
/// is half filtered). `Err(held)`: the hub's act waits for a person.
pub(super) fn filtered(cx: &ActContext, core: &dyn CoreCalls, bundle: &FeedbackBundle) -> Result<Option<FeedbackBundle>, HeldAct> {
    let mut held = None;
    let whole = filter_bundle(bundle.clone(), |text| match recognise(cx, core, text) {
        Ok(spans) => apply_recognised_spans(text, &spans?),
        Err(waits) => {
            held = Some(waits);
            Err(FilterRefused::Unavailable)
        }
    });
    match held {
        Some(held) => Err(held),
        None => Ok(whole.ok()),
    }
}
