//! The forms of `slate.draft`, `slate.diff` and `slate.read`: the description of an actor with the things it can do,
//! the slate drafted from it row by row, and the charters and the earlier rulings a read gives. Every other crate that
//! sends or reads one names this crate: `pack-grant-slate` is the publisher, and no other crate spells a type of it.
//! Postcard, the fields and the cases in the order written here.
//!
//! A field is added at the end of a form and a case at the end of an enum; nothing is taken out or moved. A form that
//! grew keeps its earlier bytes in `kept_bytes.tsv`, where each line is one value of one form: a line is added there and
//! none is ever changed (`tests/kept_bytes.rs`).
//!
//! The kinds of row `pack-grant-slate` keeps are in [`kinds`]: a pack that hears or reads one names the constant. To
//! name a kind loads nothing, so a pack may still hear a kind of a pack that is not installed.

use core_pack_api::base::fingerprint::Id;
use forms_tools::DataClass;
use serde::{Deserialize, Serialize};

/// The kinds of row `grant-slate` keeps.
pub mod kinds {
    use core_pack_api::base::register::Name;
    /// The words of one slate (the names of an actor's things, its powers, the reasons of the rows): a record of
    /// Memory's, which an erase reaches with `grant-slate` switched off.
    pub const DESCRIPTION: Name = Name::new("slate.description");
    /// One slate: ids, both hashes, the modes, the state, and no word. A table of its own, keyed
    /// `<the id of its description's record>/slate` and erased with that record.
    pub const SLATE: Name = Name::new("slate.slate");
    pub const TABLE_SLATE: Name = SLATE;
    /// The charter of one of our own agents: an Entity whose document is the text; its compiled rows and
    /// hashes sit in the table [`CHARTER_ROWS`], keyed under the entity's id (`/rows`: in force; `/staged`: a proposal),
    /// erased with it.
    pub const CHARTER: Name = Name::new("slate.charter");
    pub const CHARTER_ROWS: Name = Name::new("slate.charter_rows");
    pub const TABLE_CHARTER_ROWS: Name = CHARTER_ROWS;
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
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SlateAnswer {
    pub slate: Id,
    pub state: SlateState,
    pub description_hash: Id,
    pub rows_hash: Id,
    pub rows: u32,
}

/// What `slate.diff` answers.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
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

/// `slate.read`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ReadArgs {
    Slate {
        slate: Id,
    },
    SlatesOf {
        actor: Id,
    },
    /// By the id `slate.charter.compile` answered.
    Charter {
        charter: Id,
    },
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
    CapSends {
        count: u64,
        window: Window,
        channel: String,
    },
    /// `cap spend <n> <unit> per <day|week|month> on <channel>`: a maximum on a line (G152); shown, not in force.
    CapSpend {
        amount: u64,
        unit: String,
        period: Period,
        channel: String,
    },
    /// `rate <n> per <m>s on <channel>`.
    Rate {
        count: u64,
        per_seconds: u64,
        channel: String,
    },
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
