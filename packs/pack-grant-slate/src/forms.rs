//! The pack's input and output forms and its stored rows, encoded with postcard. Other packs build against these
//! (`NOTES.md`, "Names others lean on"); a field added later is added with `#[serde(default)]` at the end.

use core_pack_api::base::fingerprint::Id;
use serde::{Deserialize, Serialize};

/// The names of the forms, as the verbs' declarations give them.
pub mod names {
    use core_pack_api::base::register::Name;
    pub const DRAFT_ARGS: Name = Name::new("slate.form.draft_args");
    pub const DIFF_ARGS: Name = Name::new("slate.form.diff_args");
    pub const EDIT_ARGS: Name = Name::new("slate.form.edit_args");
    pub const ACCEPT_ARGS: Name = Name::new("slate.form.accept_args");
    pub const SLATE_REF: Name = Name::new("slate.form.slate_ref");
    pub const CHARTER_ARGS: Name = Name::new("slate.form.charter_args");
    pub const READ_ARGS: Name = Name::new("slate.form.read_args");
    pub const SLATE_ANSWER: Name = Name::new("slate.form.slate_answer");
    pub const DIFF_ANSWER: Name = Name::new("slate.form.diff_answer");
    pub const CHARTER_ANSWER: Name = Name::new("slate.form.charter_answer");
    pub const READ_ANSWER: Name = Name::new("slate.form.read_answer");
}

/// The ceilings of the forms: a call past one is refused `slate.too_large`. In code, no Setting lifts them.
pub mod bounds {
    /// Things in one description. The old code refused no count (FIX 8684: the admission measures it); this ceiling
    /// is the five rules' bound on what a caller chooses, set far above any server seen.
    pub const THINGS: usize = 4_096;
    /// Bytes of a thing's name, of a header parameter's name and of a power's name.
    pub const NAME_BYTES: usize = 128;
    /// Header parameters of one thing.
    pub const HEADER_PARAMETERS: usize = 32;
    /// Powers a description asks for its Grant.
    pub const POWERS: usize = 256;
    /// Changes in one edit.
    pub const CHANGES: usize = 512;
    /// Bytes of a charter's text, and its lines.
    pub const CHARTER_BYTES: usize = 8_192;
    pub const CHARTER_LINES: usize = 128;
}

/// The four modes of a row. The order is strictness: each is stricter than the one before.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum Mode {
    /// No ask inside the bound ("never ask"); proposed only with `slate.offer_never_ask` on.
    AlwaysAllow,
    /// The verdict of each call; asks when unsure (`slate.default_mode`'s default).
    AskWhenUnsure,
    /// Asks at every call.
    AlwaysAsk,
    /// The thing is out of reach.
    NeverAllow,
}

/// The class of data a thing touches. The order is how private: a later class is wider to show.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum DataClass {
    Public,
    Personal,
    Secret,
    /// A parameter reaches the wire as a header: its own class.
    Header,
}

/// Who the actor is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ActorKind {
    /// A tool server with its tools. It gets no Grant (`// CHOICE[slate-3]`): its `powers` are empty.
    ToolServer,
    /// A foreign agent with its card.
    ForeignAgent,
    /// A pack with the powers it asks.
    Pack,
    /// One of our own agents with its charter.
    OwnAgent,
}

/// One thing the actor can do, as the caller resolved it (references followed, the screen passed or lifted).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Thing {
    /// Its name, unique in the description; 1 to 128 bytes.
    pub name: String,
    pub data_class: DataClass,
    /// The names of its parameters that reach the wire as headers; at most 32, each 1 to 128 bytes.
    pub header_parameters: Vec<String>,
    /// The actor's own hint that it changes nothing.
    pub read_only: bool,
    /// What it can do past a read: delete, spend, send outward. Any of these (or a header) keeps the mode of its
    /// class.
    pub destroys: bool,
    pub spends: bool,
    pub sends_outward: bool,
    /// The hash of the thing exactly as the caller's screen saw it (its text, schema and shapes). A changed hash
    /// is a widening.
    pub shape: Id,
    /// The Owner admitted it by hand past the screen (#8903): its row carries `shape`, and a changed shape is
    /// kept out again by the diff.
    pub admitted_by_hand: bool,
}

/// The resolved description of an actor: the input of `slate.draft` and of `slate.diff`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Description {
    /// The actor's id, as the caller keeps it (a server's, an agent's, a pack's). Data, not proof.
    pub actor: Id,
    pub kind: ActorKind,
    /// At most 4,096 things; a tool server has at least one.
    pub things: Vec<Thing>,
    /// The actor may ask questions in the middle of a call (elicitation): one row by rule only.
    pub elicitation: bool,
    /// The powers its Grant would name; empty for a tool server. At most 256, each 1 to 128 bytes.
    pub powers: Vec<String>,
}

/// `slate.draft`: a slate in the state `drafted` for this description, at the call's place.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DraftArgs {
    pub description: Description,
}

/// `slate.diff`: after a drift, a new slate for `description` against the actor's NEWEST accepted slate, which the
/// body finds itself. `from` is the slate the caller read as that one: any other is refused `slate.not_newest`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiffArgs {
    pub from: Id,
    pub description: Description,
}

/// What a row is about.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum Subject {
    Thing(String),
    /// The actor's asks in the middle of a call.
    Elicitation,
}

/// `slate.edit`: the Owner changes rows of a drafted slate; `rows_hash` is the hash he saw.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EditArgs {
    pub slate: Id,
    pub rows_hash: Id,
    /// At most 512. `None`: the mode of its class (no mode row).
    pub changes: Vec<(Subject, Option<Mode>)>,
}

/// `slate.accept`: the one yes, naming both hashes the person saw.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AcceptArgs {
    pub slate: Id,
    pub description_hash: Id,
    pub rows_hash: Id,
    /// On the slate of one of our own agents: the staged charter he reviewed. `None` stamps no charter. With a
    /// charter, `slate` may be the agent's slate in force: the charter is stamped and that slate stands unchanged.
    pub charter: Option<CharterYes>,
}

/// The staged charter a yes stamps: its id and both hashes as he read them (`slate.read`). Hashes that are not the
/// staged ones are refused `slate.hash_differs`; a charter of another agent than the slate's is not found.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CharterYes {
    pub charter: Id,
    pub text_hash: Id,
    pub rows_hash: Id,
}

/// `slate.discard`: a drafted slate, or the id of a charter, whose staged proposal is then declined (its block in
/// force stands). For a charter the answer names its id, `discarded`, the proposal's two hashes and its rows.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SlateRef {
    pub slate: Id,
}

/// `slate.charter.compile`: the text of an agent's charter; at most 8,192 bytes and 128 lines. It stages a proposal
/// (text and rows) beside the rows in force and changes none of them, nor the charter's document. One charter for
/// each agent at each place; a new compile replaces the proposal that waits.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CharterArgs {
    pub agent: Id,
    pub text: String,
}

/// The states of a slate.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum SlateState {
    Drafted,
    Accepted,
    Discarded,
}

/// How a row stands against the slate it revises.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum RowAsk {
    /// First drafted (no earlier slate).
    New,
    /// Wider than the accepted row, or not there before: the yes is asked again.
    AskedAgain,
    /// The same or narrower: carried with the accepted mode.
    Carried,
}

/// One row of a slate.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SlateRow {
    pub subject: Subject,
    /// The proposed mode; `None`: the mode of its class stands (no mode row is proposed).
    pub mode: Option<Mode>,
    /// The class of data it may be shown.
    pub shown: DataClass,
    /// Why, in one line.
    pub reason: String,
    /// The Owner changed it from the draft.
    pub changed_by_owner: bool,
    /// The shape he admitted by hand past the screen (#8903).
    pub admitted_shape: Option<Id>,
    pub ask: RowAsk,
}

/// What a write of a slate answers: ids, counts and states.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SlateAnswer {
    pub slate: Id,
    pub state: SlateState,
    pub description_hash: Id,
    pub rows_hash: Id,
    pub rows: u32,
}

/// What `slate.diff` answers.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiffAnswer {
    /// The new slate: `drafted`, or `accepted` when it reaches no further than `from` (FIX 8681, FIX 6041).
    pub slate: Id,
    pub state: SlateState,
    pub description_hash: Id,
    pub rows_hash: Id,
    pub asked_again: u32,
    pub carried: u32,
    pub dropped: u32,
    /// The description asks a power the accepted one did not: the yes is asked again for the Grant.
    pub powers_widened: bool,
}

/// What `slate.charter.compile` answers: the charter's id, both hashes and how many rows; staged for the Owner.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CharterAnswer {
    pub charter: Id,
    pub text_hash: Id,
    pub rows_hash: Id,
    pub rows: u32,
}

/// `slate.read`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ReadArgs {
    Slate { slate: Id },
    SlatesOf { actor: Id },
    /// By the id `slate.charter.compile` answered.
    Charter { charter: Id },
    Rulings,
}

/// One slate as a read gives it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SlateSeen {
    pub slate: Id,
    pub actor: Id,
    pub kind: ActorKind,
    pub state: SlateState,
    pub description_hash: Id,
    pub rows_hash: Id,
    pub rows: Vec<SlateRow>,
    pub powers: Vec<String>,
    /// The accepted slate this one revises.
    pub revises: Option<Id>,
    /// The rows of `revises` that are gone from the description.
    pub dropped: Vec<Subject>,
    /// The description asks a power `revises` did not.
    pub powers_widened: bool,
    /// Whether its words were read and are the ones its hashes bind. Any state but `Read`: `rows`, `powers` and
    /// `dropped` are empty, and the ids, hashes and state are those of its row.
    #[serde(default)]
    pub words: WordsState,
}

/// A slate's words (a record of Memory's) against the two hashes its row holds, worked out again at each read.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum WordsState {
    /// The record reads and both hashes, worked out from it now, are the row's.
    #[default]
    Read,
    /// The record is not at hand (archived, or not shown to the reader). The row stands: a slate in force stays in
    /// force; an accept, an edit and a diff from it are refused `slate.words_not_at_hand`.
    NotAtHand,
    /// The record reads as other words than the hashes bind (another hand changed it). The slate gives nothing:
    /// none of it counts as in force, and an accept, an edit and a diff from it are refused `slate.hash_differs`.
    Broken,
}

/// One compiled row of a charter (the grammar, `charter.rs`). An act is judged by these rows, never by the text.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum CharterRow {
    /// `never <verb>` (channel `*`) or `never <verb> on <channel>`: a mode row (never allow).
    Never { channel: String, verb: String },
    /// `cap <n> sends per <window> on <channel>`: a row of `delivery.pace` (not kept here).
    CapSends { count: u64, window: Window, channel: String },
    /// `cap spend <n> <unit> per <day|week|month> on <channel>`: a maximum on a line (G152); shown, not in force.
    CapSpend { amount: u64, unit: String, period: Period, channel: String },
    /// `rate <n> per <m>s on <channel>`.
    Rate { count: u64, per_seconds: u64, channel: String },
}

/// The calendar periods of a cap.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Period {
    Day,
    Week,
    Month,
}

/// The window of a sends cap: a calendar period, or a rolling stretch of seconds.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Window {
    Calendar(Period),
    Rolling { seconds: u64 },
}

/// The compiled rows of one text of a charter, with the hash of that text and of the rows.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CharterBlock {
    pub rows: Vec<CharterRow>,
    pub text_hash: Id,
    pub rows_hash: Id,
}

/// A charter as a read gives it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CharterSeen {
    pub charter: Id,
    pub agent: Id,
    /// The block the Owner's yes stamped: the rows in force (FIX 8753). `None`: nothing is in force.
    pub in_force: Option<CharterBlock>,
    /// A proposal that waits for his yes beside it; it changes no enforcement.
    pub staged: Option<CharterBlock>,
    /// The proposal's text, for his review: the charter's document is the text last stamped.
    pub staged_text: Option<String>,
    /// `NotAtHand`: the charter's document is not given (its entity archived); the stamped block stands by its row.
    /// A document that reads as another text than the stamped one leaves `in_force` empty (FIX 8753), as before.
    #[serde(default)]
    pub document: WordsState,
}

/// One earlier answer, by trait.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RulingSeen {
    pub trait_of_row: Trait,
    pub chose: Mode,
    /// On how many actors' newest accepted slate he kept that mode for the trait.
    pub actors: u32,
}

/// The trait of a row the Owner's earlier answers are counted by.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum Trait {
    Read,
    Destroys,
    Spends,
    SendsOutward,
    Header,
    Elicitation,
    Personal,
    Secret,
}

/// What `slate.read` answers.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ReadAnswer {
    Slates(Vec<SlateSeen>),
    Charter(Option<CharterSeen>),
    Rulings(Vec<RulingSeen>),
}
