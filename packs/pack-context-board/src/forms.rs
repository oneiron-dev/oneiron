//! The pack's published forms: the arguments and the output of each verb, and the request and the answer of the
//! port `board.section`. Every one is encoded with postcard, fields in the order written here: do not change one. Those
//! that another pack sends or reads are written in the crate `forms-board`, which every such pack names.

use core_pack_api::base::fingerprint::Id;
use core_pack_api::rows::scope::Moment;
use core_pack_api::rows::store::RowKey;
use serde::{Deserialize, Serialize};

mod view;

pub use view::{
    BlockSeen, BlockState, BuildCall, Ceiling, Derivation, Explain, FrameAnswer, FrameMore,
    FrameReadCall, LayoutCall, RenderSeen, RoomSeen, ScopedEdit, Select, SizedBy, StartPlan,
    StartSlot, ViewAsked, ViewEdits, WhyOmitted, Window,
};

// The port `board.section` (its one operation `board.section.fill`), and the forms of the verbs other packs call.
pub use forms_board::{
    ActorClass, BuildArgs, Cell, CellValue, Count, FoldArgs, Folded, FrameLine, FrameSection, Part,
    SectionAnswer, SectionLayoutState, SectionRequest, SectionView, TypedRow, WhoFilter,
};

/// The names of the forms, as the declaration gives them.
pub mod names {
    use core_pack_api::base::register::Name;
    pub const BUILD_ARGS: Name = Name::new("board.form.build_args");
    pub const FRAME: Name = Name::new("board.form.frame");
    pub const FRAME_REF: Name = Name::new("board.form.frame_ref");
    pub const FOLD_ARGS: Name = Name::new("board.form.fold_args");
    pub const FOLDED: Name = Name::new("board.form.folded");
    pub const DROPPED: Name = Name::new("board.form.dropped");
    pub const EXPAND_ARGS: Name = Name::new("board.form.expand_args");
    pub const EXPANDED: Name = Name::new("board.form.expanded");
    pub const LAYOUT_EDITS: Name = Name::new("board.form.layout_edits");
    pub const LAYOUT_STAGED: Name = Name::new("board.form.layout_staged");
    pub const PIN_ARGS: Name = Name::new("board.form.pin_args");
    pub const PIN_REF: Name = Name::new("board.form.pin_ref");
    pub const PINNED: Name = Name::new("board.form.pinned");
    pub const ROOM_PIN_PUT_ARGS: Name = Name::new("board.form.room_pin_put_args");
    pub const ROOM_PIN: Name = Name::new("board.form.room_pin");
    pub const ROOM_PIN_DROP_ARGS: Name = Name::new("board.form.room_pin_drop_args");
    pub const ROOM_PIN_DROPPED: Name = Name::new("board.form.room_pin_dropped");
    pub const ROOM_PIN_READ_ARGS: Name = Name::new("board.form.room_pin_read_args");
    pub const ROOM_PINS: Name = Name::new("board.form.room_pins");
    pub const ROOM_PIN_POLICY_SET_ARGS: Name = Name::new("board.form.room_pin_policy_set_args");
    pub const ROOM_PIN_POLICY_READ_ARGS: Name = Name::new("board.form.room_pin_policy_read_args");
    pub const ROOM_PIN_POLICY: Name = Name::new("board.form.room_pin_policy");
    pub const SECTION_REQUEST: Name = Name::new("board.form.section_request");
    pub const SECTION_ANSWER: Name = Name::new("board.form.section_answer");
}

include!("../../forms-board/src/frame.rs");

/// The arguments of `board.frame.read` and `board.frame.drop`: a kept frame of the caller's own, by its run and
/// its id (a frame row's key starts with its reader and its run).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FrameRef {
    pub run: Id,
    pub frame: Id,
}

/// What `board.frame.drop` answers.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Dropped {
    pub frame: Id,
    /// False: no such frame stood at the call's place (the drop is done all the same).
    pub was_there: bool,
}

/// The arguments of `board.expand`: one line of the reader's last frame, by the row it shows.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExpandArgs {
    pub run: Id,
    pub frame: Id,
    pub row: RowKey,
}

/// What `board.expand` answers: the line in full.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Expanded {
    pub line: FrameLine,
}

/// The arguments of `board.layout.set`: edits of the caller's own layout, staged for the next turn.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LayoutEdits {
    pub edits: Vec<LayoutEdit>,
}

/// One edit of a layout. `section` is a section key.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum LayoutEdit {
    /// The section's share of the cap, in percent; `None` takes the share away.
    Share {
        section: String,
        percent: Option<u8>,
    },
    /// Fold the section to one line, with a note of the agent's own and the rows to keep open.
    Fold {
        section: String,
        note: Option<String>,
        keep: Vec<RowKey>,
    },
    Unfold {
        section: String,
    },
    /// Show only these people's rows and rows in these states; `None` and empty take the filter away.
    Filter {
        section: String,
        who: Option<WhoFilter>,
        status: Vec<String>,
    },
    /// Take every setting of the section away.
    Reset {
        section: String,
    },
}

/// What `board.layout.set` answers: how many edits now wait for the next turn.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LayoutStaged {
    pub staged: u32,
}

/// The arguments of `board.pin.put`: a row the caller may already read, and why it is pinned.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PinArgs {
    pub row: RowKey,
    pub reason: String,
}

/// The arguments of `board.pin.drop`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PinRef {
    pub row: RowKey,
}

/// What `board.pin.put` and `board.pin.drop` answer: the pinned row's key.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Pinned {
    pub row: RowKey,
}

/// The arguments of `board.room_pin.put`. The Gate supplies the pinner, not the request.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RoomPinPutArgs {
    pub room: Id,
    pub row: RowKey,
    pub reason: String,
}

/// The pin shared by the room, as stored and returned by `board.room_pin.put`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RoomPin {
    pub room: Id,
    pub row: RowKey,
    pub reason: String,
    pub pinned_by: Id,
    pub via_agent: Option<Id>,
    pub pinned_at: Moment,
}

/// The arguments of `board.room_pin.drop`: the room and the target of its shared pin.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RoomPinDropArgs {
    pub room: Id,
    pub row: RowKey,
}

/// What `board.room_pin.drop` answers, even if the pin was already absent.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RoomPinDropped {
    pub room: Id,
    pub row: RowKey,
    pub was_there: bool,
}

/// The arguments of `board.room_pin.read`: the room whose shared pins a current member reads.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RoomPinReadArgs {
    pub room: Id,
}

/// What `board.room_pin.read` answers: the room's shared pins, each with its byline, oldest first.
/// A pin whose pinned row the reader may not read now is left out whole.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RoomPins {
    pub room: Id,
    pub pins: Vec<RoomPin>,
}

/// The arguments of `board.room_pin_policy.set`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RoomPinPolicySetArgs {
    pub room: Id,
    pub managers_only: bool,
}

/// The arguments of `board.room_pin_policy.read`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RoomPinPolicyReadArgs {
    pub room: Id,
}

/// Both policy verbs answer this. By default every current member can pin.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RoomPinPolicy {
    pub room: Id,
    pub managers_only: bool,
}

/// Walks every form the declaration names, once each, with its Rust type.
/// An input is the args inside the core's frame; an output is the answer.
pub fn walk<W: core_pack_api::FormWalker>(w: &mut W) {
    w.form::<BuildCall>(names::BUILD_ARGS);
    w.form::<FrameAnswer>(names::FRAME);
    w.form::<FrameReadCall>(names::FRAME_REF);
    w.form::<FoldArgs>(names::FOLD_ARGS);
    w.form::<Folded>(names::FOLDED);
    w.form::<Dropped>(names::DROPPED);
    w.form::<ExpandArgs>(names::EXPAND_ARGS);
    w.form::<Expanded>(names::EXPANDED);
    w.form::<LayoutCall>(names::LAYOUT_EDITS);
    w.form::<LayoutStaged>(names::LAYOUT_STAGED);
    w.form::<PinArgs>(names::PIN_ARGS);
    w.form::<PinRef>(names::PIN_REF);
    w.form::<Pinned>(names::PINNED);
    w.form::<RoomPinPutArgs>(names::ROOM_PIN_PUT_ARGS);
    w.form::<RoomPin>(names::ROOM_PIN);
    w.form::<RoomPinDropArgs>(names::ROOM_PIN_DROP_ARGS);
    w.form::<RoomPinDropped>(names::ROOM_PIN_DROPPED);
    w.form::<RoomPinReadArgs>(names::ROOM_PIN_READ_ARGS);
    w.form::<RoomPins>(names::ROOM_PINS);
    w.form::<RoomPinPolicySetArgs>(names::ROOM_PIN_POLICY_SET_ARGS);
    w.form::<RoomPinPolicyReadArgs>(names::ROOM_PIN_POLICY_READ_ARGS);
    w.form::<RoomPinPolicy>(names::ROOM_PIN_POLICY);
    w.form::<SectionRequest>(names::SECTION_REQUEST);
    w.form::<SectionAnswer>(names::SECTION_ANSWER);
}

#[cfg(test)]
mod walked {
    /// The door reads a verb through the form its declaration names: every
    /// form is walked, none twice, and nothing is walked that it does not name.
    #[test]
    fn every_form_the_declaration_names_is_walked_once() {
        let mut walked = core_pack_api::FormNames::default();
        crate::forms(&mut walked);
        let check = walked.against(&crate::declaration());
        assert!(check.is_ok(), "{check:?}");
    }
}
