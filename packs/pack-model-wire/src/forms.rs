//! The forms the wires speak: the two ports they fill, the row of the Responses chain, and the names of the forms each
//! wire declares. The port `model.slot`'s are named from the crates of the forms `model-routing` publishes
//! (`forms-model-slot`, `forms-model-call`); no crate holds the cloner's yet, so those are spelled again here from
//! `agent-voices`' names file, and a test compares one request and one answer of each byte for byte.
//!
//! ENCODING: postcard, fields in the order written, enum variants numbered in the order written (from 0). A field
//! that is JSON travels as JSON text in a `String`.

use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::rows::scope::Moment;
pub use forms_model_call::{
    CallKind, Failure, FailureClass, Finish, ImageContent, InputUsage, Message, OutputUsage, Part,
    ReasoningKind, Role, SlotAnswer, SpentKind, Terminal, ToolSpec, Usage,
};
pub use forms_model_slot::{
    LoginHandle, ModelHere, ModelLimits, Route, SlotDescribed, SlotRequest, StreamEvent,
};
use serde::{Deserialize, Serialize};

/// The names of the forms. The port's forms are the offering pack's names; each wire's own forms sit under it.
pub mod names {
    use core_pack_api::base::register::Name;
    // NAMES[model-routing]
    pub const SLOT_REQUEST: Name = Name::new("model.form.slot_request");
    pub const SLOT_ANSWER: Name = Name::new("model.form.slot_answer");
    pub const NOTHING: Name = Name::new("model.form.nothing");
    pub const SLOT_DESCRIBED: Name = Name::new("model.form.slot_described");
    // NAMES[agent-voices]
    pub const CLONE_MAKE: Name = Name::new("agentvoice.form.clone_make");
    pub const CLONE_MADE: Name = Name::new("agentvoice.form.clone_made");
    pub const CLONE_LOOK: Name = Name::new("agentvoice.form.clone_look");
    pub const CLONE_SEEN: Name = Name::new("agentvoice.form.clone_seen");
    pub const CLONE_DELETE: Name = Name::new("agentvoice.form.clone_delete");
    pub const CLONE_DELETED: Name = Name::new("agentvoice.form.clone_deleted");
    /// The last segments of a wire's own forms (`<pack>.form.<last>`): the frame of an outside request and its answer.
    pub const REQUEST_FRAME: &str = "form.request_frame";
    pub const FAR_ANSWER: &str = "form.far_answer";
}

// ---------------------------------------------------------------------------------------------------------------
// NAMES[model-routing]: the port `model.slot`, from `shared/names/model-routing.md` section 1. Its forms are above.
// ---------------------------------------------------------------------------------------------------------------

/// The most reset moments a failure carries (names file, section 4).
pub const RESETS_MAX: usize = 8;
/// The most bytes of a failure's detail (names file, section 1).
pub const DETAIL_MAX_BYTES: usize = 200;

// ---------------------------------------------------------------------------------------------------------------
// NAMES[agent-voices]: the port `agentvoice.cloner`, from `shared/names/agent-voices.md`.
// ---------------------------------------------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Clip {
    pub media_type: String,
    pub audio: Vec<u8>,
    pub words: String,
}

/// The provider's own verification of a voice, relayed as it is (the ruling of Tue 1 Dec 2026: the vendor carries
/// its check; this wire adds none).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum TargetState {
    Making,
    Awaiting,
    Verified,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CloneMake {
    /// The make's act id: the provider finds the voice again by it.
    pub act: Id,
    pub provider: Name,
    /// The route and login handle the make's input named (the port's `ProviderRoute`, field by field this crate's
    /// [`Route`]): where the filler sends, signed in with the login named by its handle only.
    pub route: Route,
    pub name: String,
    pub language: String,
    pub clips: Vec<Clip>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CloneMade {
    pub provider_voice_id: Option<String>,
    pub state: TargetState,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CloneLook {
    pub act: Id,
    pub provider: Name,
    /// The make's own route, kept in the caller's pointer.
    pub route: Route,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum CloneSeen {
    Made {
        provider_voice_id: String,
        state: TargetState,
    },
    /// Only where the provider documents it as proof.
    NotThere,
    CannotTell,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CloneDelete {
    pub provider: Name,
    /// The make's own route, kept in the caller's pointer.
    pub route: Route,
    pub provider_voice_id: String,
    /// The drop's act id: the delete's end is told under it (`agentvoice.cloner.told`).
    pub act: Id,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CloneDeleted {
    pub deleted: bool,
}

/// A row of `wire_speech_hosted.clone_sent`: the offerer's act id of a make or a delete journalled to leave at the
/// commit, until the core tells its end. No content.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CloneSent {
    pub act: Id,
}

/// Which request of this filler a told end is of (`agentvoice.cloner.told`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ToldOf {
    Made,
    Deleted,
}

/// `agentvoice.cloner.told`: the end of a make or a delete that left after its act's commit. `act` is the make's
/// (`CloneMake::act`) or the drop's (`CloneDelete::act`); `word`, when not done, a name; empty when done.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CloneTold {
    pub act: Id,
    pub what: ToldOf,
    pub done: bool,
    pub provider_voice_id: Option<String>,
    pub word: String,
}

// ---------------------------------------------------------------------------------------------------------------
// This crate's own row.
// ---------------------------------------------------------------------------------------------------------------

/// The row of `wire_responses.chain`: where one run stands at one provider. It holds no content: the provider's id
/// of the earlier answer and the moment it answered. Written by name (`Draft::in_form`): a field may be added.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChainRow {
    /// The provider's id of the earlier answer (`previous_response_id`).
    pub provider_answer_id: String,
    /// When that answer came.
    pub answered_at: Moment,
}

// ---------------------------------------------------------------------------------------------------------------
// What every codec names: the request it shapes, the reply it reads, its one error type, what the model takes.
// The old engine's part and error types (`oneiron-model/src/llm/{protocol,error,call,catalog}.rs`) become these:
// a codec builds from a [`SlotRequest`] and answers [`Part`]s, a [`Terminal`] and [`StreamEvent`]s; every error
// it names is a [`Failure`] of the closed list.
// ---------------------------------------------------------------------------------------------------------------

/// What a codec returns: a value, or one failure of the closed list.
pub type WireResult<T> = Result<T, Failure>;

/// One request a codec shapes: the parts of the core's `RequestFrame` a wire chooses. The host and the kept login
/// are the route's, and the spine adds them; a codec never names an authorization header.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WireRequest {
    pub method: String,
    /// The path AFTER the route's base path (`/chat/completions`, `/messages`, `/models/<model>:generateContent`):
    /// the spine puts `Route::base_path` before it.
    pub path: String,
    /// The query, as pairs in the order they are sent.
    pub query: Vec<(String, String)>,
    /// The request's own headers (a version header, a content type). Never the login's.
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

/// One answer a codec reads: the status, the headers (lower-case names) and the body, as the far side sent them.
#[derive(Clone, Copy, Debug)]
pub struct WireReply<'a> {
    pub status: u16,
    pub headers: &'a [(String, String)],
    pub body: &'a [u8],
}

/// Every capability admitted and no bound drawn: for a codec's own tests.
pub fn limits_not_stated() -> ModelLimits {
    ModelLimits {
        streaming: true,
        tool_calling: true,
        tool_results: true,
        image_input: true,
        audio_input: true,
        json_response: true,
        reasoning: true,
        context_tokens: u64::MAX,
        max_output_tokens: u64::MAX,
        prefill: true,
        reasoning_history: true,
        provider_max_output_tokens: 0,
    }
}

/// The form a reply must have (old `oneiron-model/src/llm/call.rs` `ResponseFormat`), read from the request's
/// `schema`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ResponseFormat {
    Text,
    JsonObject,
    /// JSON text of the schema.
    JsonSchema {
        name: String,
        schema: String,
    },
}

/// The parts and the terminal a whole answer reads as.
pub type Served = (Vec<Part>, Terminal);

/// The forms of the slot port, named by every wire: its request and answer, and its description.
fn slot<W: core_pack_api::FormWalker>(w: &mut W) {
    w.form::<SlotRequest>(names::SLOT_REQUEST);
    w.form::<SlotAnswer>(names::SLOT_ANSWER);
    w.form::<()>(names::NOTHING);
    w.form::<SlotDescribed>(names::SLOT_DESCRIBED);
}

/// The forms of one wire's own: the frame and the far answer of its provider port, when it offers one (the core's
/// stored form, a version byte before the record: bytes taken as they come), and the cloner's, for the one wire that
/// fills it (the end of a send, told by the core, is `core_pack_api::OutcomeTold`).
fn own<W: core_pack_api::FormWalker>(wire: crate::Wire, w: &mut W) {
    if !crate::requests(wire).shapes.is_empty() {
        w.bytes(wire.name(names::REQUEST_FRAME));
        w.bytes(wire.name(names::FAR_ANSWER));
    }
    if wire.fills_cloner() {
        w.form::<CloneMake>(names::CLONE_MAKE);
        w.form::<CloneMade>(names::CLONE_MADE);
        w.form::<CloneLook>(names::CLONE_LOOK);
        w.form::<CloneSeen>(names::CLONE_SEEN);
        w.form::<CloneDelete>(names::CLONE_DELETE);
        w.form::<CloneDeleted>(names::CLONE_DELETED);
        w.form::<core_pack_api::OutcomeTold>(wire.name("form.outcome_told"));
    }
}

/// Walks every form one wire's declaration names, once each, with the Rust type its bytes are (the FormWalker seam,
/// `core_pack_api::forms`).
pub fn walk_wire<W: core_pack_api::FormWalker>(wire: crate::Wire, w: &mut W) {
    slot(w);
    own(wire, w);
}

/// Walks every form any wire's declaration names, once each: the slot port's once, then each wire's own.
pub fn walk<W: core_pack_api::FormWalker>(w: &mut W) {
    slot(w);
    for wire in crate::Wire::ALL {
        own(wire, w);
    }
}

#[cfg(test)]
mod walked {
    use crate::Wire;
    use core_pack_api::FormNames;

    /// The door reads a verb's arguments as text through the form its declaration names: for each wire, every form
    /// its declaration names is walked, none twice, and nothing is walked that it does not name; the walk of all
    /// the wires walks no form twice.
    #[test]
    fn every_form_the_declaration_names_is_walked_once() {
        let mut each = 0;
        for wire in Wire::ALL {
            let mut walked = FormNames::default();
            crate::wire_forms(wire, &mut walked);
            each += walked
                .against(&crate::declaration(wire))
                .unwrap_or_else(|why| panic!("{why}"));
        }
        let mut all = FormNames::default();
        crate::forms(&mut all);
        assert_eq!(
            all.twice(),
            Vec::new(),
            "the walk of every wire walks a form twice"
        );
        let named: std::collections::BTreeSet<_> = crate::declarations()
            .iter()
            .flat_map(core_pack_api::named_by)
            .collect();
        assert_eq!(
            all.names(),
            named,
            "the walk of every wire is the forms the wires' declarations name"
        );
        println!(
            "forms walked: {} over {} wires ({each} wire by wire)",
            all.0.len(),
            Wire::ALL.len()
        );
    }
}
