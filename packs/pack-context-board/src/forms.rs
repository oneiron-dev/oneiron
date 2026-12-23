//! The pack's published forms: the arguments and the output of each verb, and the request and the answer of the
//! port `board.section`. Every one is encoded with postcard, fields in the order written here. Another pack spells
//! these again in its own crate (a pack's crate names no other pack's crate): do not change one.

use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::rows::scope::Moment;
use core_pack_api::rows::store::RowKey;
use serde::{Deserialize, Serialize};

mod view;

pub use view::{
    BlockSeen, BlockState, BuildCall, Ceiling, Derivation, Explain, FrameAnswer, FrameMore,
    FrameReadCall, LayoutCall, RenderSeen, RoomSeen, ScopedEdit, Select, SizedBy, StartPlan,
    StartSlot, ViewAsked, ViewEdits, WhyOmitted, Window,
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

// ---------------------------------------------------------------------------------------------
// The port `board.section`, operation `board.section.fill`
// ---------------------------------------------------------------------------------------------

/// Which part of a frame is asked for. The state part reads no new message and makes no ranked search; the query
/// part holds what was read for the new message.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Part {
    State,
    Query,
}

/// The request a filler's entry is handed as the `args` of its frame. The READER and the PLACE are not in it: they
/// are the entry's own `cx.for_whom` and `cx.place`, which the Gate judged; a request names neither.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SectionRequest {
    /// The part the frame is built for. A section that rides the other part answers no rows.
    pub part: Part,
    /// The new message, on the query part only (`None` on the state part).
    pub message: Option<String>,
    /// The tokens this section may take: its share of the frame's cap. A filler need not count tokens: the board
    /// cuts what does not fit. It is told so that a filler sends no more than is of use.
    pub budget_tokens: u32,
    /// The most rows to answer (`board.rows.section` for this section). The board drops rows past it.
    pub rows_max: u32,
    /// `None`: the section's first rows. `Some(key)`: the rows that follow that row in the section's own order.
    pub after: Option<RowKey>,
    /// The reader's layout for this section.
    pub layout: SectionLayoutState,
}

/// The reader's layout for one section, as a filler needs it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SectionLayoutState {
    /// The section is folded to one line: answer the counts, and of the rows only those in `keep`.
    pub folded: bool,
    /// The rows a fold keeps open, by key.
    pub keep: Vec<RowKey>,
    /// Show only rows of these people.
    pub who: Option<WhoFilter>,
    /// Show only rows in one of these states (tokens of the section's own, as its counts label them); empty: all.
    pub status: Vec<String>,
}

/// Whose rows a section shows.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum WhoFilter {
    /// The reader's own.
    Mine,
    /// One person's or one agent's, by id.
    Actor(Id),
    /// Every human's, every agent's, or the system's.
    Class(ActorClass),
    /// The members of a group, by the group's id.
    Group(Id),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ActorClass {
    Human,
    Agent,
    System,
}

/// The answer of a filler's entry: typed rows, never text lines. The board draws them.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SectionAnswer {
    /// The rows, in the section's own order, at most `rows_max`. Empty with a zero `total`: the reader has nothing
    /// in this section, and the frame shows no heading for it.
    pub rows: Vec<TypedRow>,
    /// How many rows the section holds for this reader before the window and the filters.
    pub total: u64,
    /// Counts by state or sort, in the order to show them (a folded or collapsed section shows these alone).
    pub counts: Vec<Count>,
}

/// One count of a section, with the few rows that need attention.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Count {
    /// What is counted, a token: `running`, `failed`, `open`.
    pub label: String,
    pub count: u64,
    /// The rows that need attention among the counted, by key (the board names the first few).
    pub rows: Vec<RowKey>,
}

/// One typed row of a section: a row of the vault, by its key, and the cells to show of it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TypedRow {
    /// The row this line is about: a row the filler's own view gave it. The board reads it again through the
    /// caller's view; a row that view does not give is left out with no count, and the row's stamp (writer, place,
    /// version) is read from the core, never from a cell.
    pub key: RowKey,
    /// What to show of the row, in order.
    pub cells: Vec<Cell>,
    /// The verbs this line offers: full names of declared verbs of the filler's own pack (`<pack>.…`), each
    /// callable with this row's key. A name under another pack's name leaves the whole section out.
    pub verbs: Vec<Name>,
    /// The row is part of the section's pinned floor: it stays when the section collapses or is cut.
    pub pinned: bool,
}

/// One cell of a typed row.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Cell {
    /// The cell's label, a token (lower case letters, digits, `_`, `-`, `.`; at most 32 bytes).
    pub label: String,
    pub value: CellValue,
}

/// A cell's value. `Text` is content of the row: the board escapes it and draws it as quoted data.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum CellValue {
    Text(String),
    Int(i64),
    Flag(bool),
    At(Moment),
    /// Another row, by key (the board shows its handle only if the caller's view gives it).
    Row(RowKey),
    /// A person or an agent, by id (the board shows the person's handle).
    Person(Id),
    /// A declared word: a state, a sort.
    Word(Name),
}

// ---------------------------------------------------------------------------------------------
// The verbs
// ---------------------------------------------------------------------------------------------

/// The arguments of `board.frame.build` and of `board.frame.peek`. The place is the call's place; the reader is
/// the one the call is for.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BuildArgs {
    /// The run the frame is built for.
    pub run: Id,
    /// The step of that run (one model call). One frame row stands for one step.
    pub step: Id,
    /// The row of the turn this step answers, when there is one: the frame goes with it.
    pub turn: Option<RowKey>,
    pub part: Part,
    /// The new message: `Some` on the query part, `None` on the state part.
    pub message: Option<String>,
    /// A cap of the caller's own, in tokens; the smaller of it and `board.budget.total` holds.
    pub budget_tokens: Option<u32>,
    /// An earlier frame of this run to answer a delta against; unknown, folded or sealed: a full frame.
    pub base: Option<Id>,
    /// The ONE pack whose section is asked through the port `board.section` for this frame; `None`: no section
    /// of another pack. (Calling every installed filler waits for the core.)
    pub filler: Option<Name>,
}

/// The output of `board.frame.build`, `board.frame.peek` and `board.frame.read`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Frame {
    /// The kept frame's id; `None` from a peek, and when there was nothing to read.
    pub frame: Option<Id>,
    /// True: the caller has nothing to read here (`board.none`): no section, no text, no row.
    pub none: bool,
    /// The typed sections, in the frame's order.
    pub sections: Vec<FrameSection>,
    /// The rendered state part.
    pub state_text: String,
    /// The rendered query part, when a section rides it.
    pub query_text: Option<String>,
    /// The fingerprint of the rendered text (the state part, then a line feed and the query part).
    pub text_hash: Id,
    /// `Some`: the lines that changed against the base the caller named; `None`: this is a full frame.
    pub delta: Option<Delta>,
    /// The cap that held, and what the text counts, in tokens.
    pub budget_tokens: u32,
    pub rendered_tokens: u32,
    /// What the cap cost.
    pub cut: Cut,
}

/// One section of a frame.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FrameSection {
    /// The section's key, as a layout names it (`worlds`, `memories`; a filler's section: the filler's pack name).
    pub key: String,
    /// The heading line as rendered.
    pub heading: String,
    pub part: Part,
    pub view: SectionView,
    pub lines: Vec<FrameLine>,
    /// How many rows the section holds for this reader.
    pub total: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum SectionView {
    /// Every row of the window.
    Full,
    /// Collapsed under the cap: the pinned floor and the counts.
    Counts,
    /// Folded by the reader's layout: one line, and the rows kept open.
    Folded,
}

/// One line of a section.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FrameLine {
    /// The row the line shows, and the version served; `None` for a line with no address (a count, a cut mark).
    pub row: Option<RowKey>,
    pub version: Option<Id>,
    /// The line as rendered, escaped.
    pub text: String,
    /// The verbs the line offers.
    pub verbs: Vec<Name>,
    pub pinned: bool,
}

/// The lines that changed against a base frame.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Delta {
    pub base: Id,
    pub lines: Vec<DeltaLine>,
}

/// One changed line of a delta: the line's key in the frame and its new text.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct DeltaLine {
    pub key: String,
    pub line: String,
}

/// What the cap cost a frame. A frame is never refused for its size: it is cut, and it says so here.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Cut {
    /// The steps of the collapse order that were applied, in order, by their names in `board.collapse_order`.
    pub collapsed: Vec<String>,
    /// Rows below a pinned floor cut from the end, by section key, last rendered first.
    pub rows_cut: Vec<RowsCut>,
    /// The shares of `board.budget.section` summed past the cap and were scaled down in proportion.
    pub shares_scaled: bool,
    /// The pinned floor alone is over the cap: nothing more could be cut.
    pub floor_exceeds_cap: bool,
    /// Sections of other packs that were left out (the filler absent, off, refused, or its rows refused), by key.
    pub sections_left_out: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RowsCut {
    pub section: String,
    pub rows: u32,
}

/// The arguments of `board.frame.read` and `board.frame.drop`: a kept frame of the caller's own, by its run and
/// its id (a frame row's key starts with its reader and its run).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FrameRef {
    pub run: Id,
    pub frame: Id,
}

/// The arguments of `board.frame.fold`: the turns an epoch folded, by the keys of their rows, in one reader's run.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FoldArgs {
    /// The reader whose kept frames are folded; `None`: the reader the call is for.
    pub reader: Option<Id>,
    pub run: Id,
    pub turns: Vec<RowKey>,
}

/// What `board.frame.fold` answers: how many kept frames it marked folded.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Folded {
    pub frames: u32,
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
