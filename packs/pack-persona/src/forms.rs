//! The pack's input and output forms: the arguments inside the core's frame (`core_pack_api::ActInput::args`) and the
//! output bytes of each verb, encoded with postcard, fields in the order written. Three other packs build against
//! these bytes (`agent-loop`, `outcome-attribution`, `trusted-contact`): a field is only ever added at the end, with a
//! default.

use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::rows::scope::Moment;
use core_pack_api::rows::store::RowKey;
use serde::{Deserialize, Serialize};

/// The names of the forms, as the verbs' declarations give them.
pub mod names {
    use core_pack_api::base::register::Name;
    pub const STANDING_CLAIM_ARGS: Name = Name::new("persona.form.standing_claim_args");
    pub const STANDING_WRITTEN: Name = Name::new("persona.form.standing_written");
    pub const STANDING_REF: Name = Name::new("persona.form.standing_ref");
    pub const STANDING_COMPILE_ARGS: Name = Name::new("persona.form.standing_compile_args");
    pub const STANDING_BLOCK: Name = Name::new("persona.form.standing_block");
    pub const EXPRESSION_CHANGE: Name = Name::new("persona.form.expression_change");
    pub const EXPRESSION_WRITTEN: Name = Name::new("persona.form.expression_written");
    pub const EXPRESSION_REF: Name = Name::new("persona.form.expression_ref");
    pub const EXPRESSION_RETRACTED: Name = Name::new("persona.form.expression_retracted");
    pub const EXPRESSION_GET_ARGS: Name = Name::new("persona.form.expression_get_args");
    pub const EXPRESSION_SET: Name = Name::new("persona.form.expression_set");
    pub const CARD_ARGS: Name = Name::new("persona.form.card_args");
    pub const CARD_PREVIEW: Name = Name::new("persona.form.card_preview");
    pub const CARD_EXPORT_ARGS: Name = Name::new("persona.form.card_export_args");
    pub const CARD_EDIT_ARGS: Name = Name::new("persona.form.card_edit_args");
    pub const CARD_WRITTEN: Name = Name::new("persona.form.card_written");
    pub const CARD_GET_ARGS: Name = Name::new("persona.form.card_get_args");
    pub const CARD: Name = Name::new("persona.form.card");
}

/// The predicates of the kind `persona.expression`, one live value each for a subject.
pub mod predicates {
    use core_pack_api::base::register::Name;
    pub const LANGUAGE: Name = Name::new("persona.expression.language");
    pub const REGISTER: Name = Name::new("persona.expression.register");
    pub const FORMALITY: Name = Name::new("persona.expression.formality");
    pub const STYLE: Name = Name::new("persona.expression.style");
    /// The one predicate of the kind `persona.standing`: a thing the agent holds about itself.
    pub const STANDING: Name = Name::new("persona.standing.holds");
}

// ---- What other packs call --------------------------------------------------------------------------------------

/// A claim's state as a write answers it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ClaimState {
    /// It is live: a read builds on it now.
    Live,
    /// It waits for a person's accept; a read does not build on it.
    Proposed,
}

/// How formal the words are.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Register {
    Casual,
    Neutral,
    Formal,
}

/// The level of honorific speech (Japanese keigo), the old family's fourth value.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Formality {
    None,
    Teineigo,
    Sonkeigo,
    Kenjogo,
    Adaptive,
}

/// One value of the expression family. `Language` is a language tag of at most 35 bytes (BCP 47's longest);
/// `Style` one token of at most 64 bytes.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ExpressionValue {
    Language(String),
    Register(Register),
    Formality(Formality),
    Style(String),
}

/// Who said a value, read from the claim's source: a person's own word, what an agent noticed, what was inferred.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum SaidBy {
    Stated,
    Observed,
    Inferred,
}

/// `persona.expression.set` and `persona.expression.propose`: a value of how `subject` wants to be spoken to. The
/// act's place is the person's place (the frame's `place`). Who said it is the caller the Gate proved, never a field:
/// a person about themselves states; an agent observes; `propose` infers. `from`: when it holds from (`None`: now;
/// never later than now). `sources`: the rows it was read from (a measured correction), shown to the caller.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExpressionChange {
    pub subject: Id,
    pub value: ExpressionValue,
    pub from: Option<Moment>,
    pub sources: Vec<RowKey>,
}

/// The answer of `set` and `propose`: the claim's key and whether it is live or waits.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExpressionWritten {
    pub claim: RowKey,
    pub state: ClaimState,
}

/// `persona.expression.retract` and `persona.expression.accept`: the claim to take back, or the proposed one to accept.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExpressionRef {
    pub claim: RowKey,
}

/// The answer of `retract`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExpressionRetracted {
    pub claim: RowKey,
}

/// `persona.expression.get`: whose values.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExpressionGetArgs {
    pub subject: Id,
}

/// One live value: the value, who said it, the claim it stands on and since when it holds.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExpressionLive {
    pub value: ExpressionValue,
    pub said_by: SaidBy,
    pub claim: RowKey,
    pub since: Moment,
}

/// The answer of `get`: at most one live value for each predicate, in the order language, register, formality,
/// style; a predicate with no live value the reader may see is left out.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct ExpressionSet {
    pub live: Vec<ExpressionLive>,
}

/// `persona.standing.propose` and `persona.standing.set`: one thing `agent` holds about itself at the world of the
/// call (the frame's `place`). `text` is the claim's words; `sources` the rows they were read from.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StandingClaimArgs {
    pub agent: Id,
    pub text: String,
    pub sources: Vec<RowKey>,
}

/// The answer of `propose` and `set`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StandingWritten {
    pub claim: RowKey,
    pub state: ClaimState,
}

/// `persona.standing.accept`: the standing claim that waits, by the key `propose` answered.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StandingRef {
    pub claim: RowKey,
}

/// `persona.standing.compile` (read by `agent-loop` at the start of a session): the block of `agent` at the world of
/// the call. `room_tokens`: the tokens the session has; the block takes the smaller of it and
/// `persona.standing.reserve`, and a reserve that does not fit is cut, never refused. The audience the block will be
/// spoken to is the frame's `audience`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StandingCompileArgs {
    pub agent: Id,
    pub room_tokens: Option<u32>,
}

/// The block. `name` empty: there is no block (no name set, or a reserve of 0), and `text` is empty. `claims`: the
/// live claims the text was compiled from, in the order used. `cut`: the claims left out for room. `tokens`: the
/// room the block was cut to.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct StandingBlock {
    pub name: String,
    pub text: String,
    pub claims: Vec<RowKey>,
    pub cut: u32,
    pub tokens: u32,
}

// ---- The card ---------------------------------------------------------------------------------------------------

/// `persona.snapshot.preview`: the card of `subject` (a person), for `for_contact` when named. `add`: rows struck by
/// default that the person puts in; `strike`: rows the person takes out.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CardArgs {
    pub subject: Id,
    pub for_contact: Option<Id>,
    pub add: Vec<RowKey>,
    pub strike: Vec<RowKey>,
}

/// One row of a card: the claim, its predicate, its words and its sources; `struck`: left out of both renderings.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CardRow {
    pub claim: RowKey,
    pub predicate: Name,
    pub value: String,
    pub sources: Vec<RowKey>,
    pub struck: bool,
}

/// The preview: the rows, the stamp of what they were compiled from, and the line that a copy handed on is a copy.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CardPreview {
    pub rows: Vec<CardRow>,
    pub stamp: Id,
    pub copy_line: String,
}

/// `persona.snapshot.export`: the same arguments as the preview and the stamp the yes was given to.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CardExportArgs {
    pub card: CardArgs,
    pub stamp: Id,
}

/// `persona.snapshot.edit`: a new record of a kept card with other strikes, bound to the stamp previewed.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CardEditArgs {
    pub card: RowKey,
    pub add: Vec<RowKey>,
    pub strike: Vec<RowKey>,
    pub stamp: Id,
}

/// The answer of `export` and `edit`: the kept card's key and its stamp.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CardWritten {
    pub card: RowKey,
    pub stamp: Id,
}

/// `persona.snapshot.get`: a kept card.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CardGetArgs {
    pub card: RowKey,
}

/// A kept card, rendered from its record at each read: with the refs, and the copy with the refs left out (the same
/// rows and stamp). `stale`: older than `persona.snapshot.stale_after` (a hint, no expiry).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Card {
    pub card: RowKey,
    pub subject: Id,
    pub stamp: Id,
    pub exported_by: Id,
    pub for_contact: Option<Id>,
    pub at: Moment,
    pub rows: Vec<CardRow>,
    pub with_refs: String,
    pub without_refs: String,
    pub stale: bool,
}

// ---- The board's port, spelt again from `context-board`'s published names ----------------------------------------

/// The forms of the port `board.section`, field for field as `context-board` publishes them.
pub mod board {
    use core_pack_api::base::fingerprint::Id;
    use core_pack_api::base::register::Name;
    use core_pack_api::rows::scope::Moment;
    use core_pack_api::rows::store::RowKey;
    use serde::{Deserialize, Serialize};

    #[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub enum Part {
        State,
        Query,
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub enum ActorClass {
        Human,
        Agent,
        System,
    }

    #[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub enum WhoFilter {
        Mine,
        Actor(Id),
        Class(ActorClass),
        Group(Id),
    }

    #[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
    pub struct SectionLayoutState {
        pub folded: bool,
        pub keep: Vec<RowKey>,
        pub who: Option<WhoFilter>,
        pub status: Vec<String>,
    }

    #[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub struct SectionRequest {
        pub part: Part,
        pub message: Option<String>,
        pub budget_tokens: u32,
        pub rows_max: u32,
        pub after: Option<RowKey>,
        pub layout: SectionLayoutState,
    }

    #[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub struct Count {
        pub label: String,
        pub count: u64,
        pub rows: Vec<RowKey>,
    }

    #[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
    pub struct SectionAnswer {
        pub rows: Vec<TypedRow>,
        pub total: u64,
        pub counts: Vec<Count>,
    }

    #[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub enum CellValue {
        Text(String),
        Int(i64),
        Flag(bool),
        At(Moment),
        Row(RowKey),
        Person(Id),
        Word(Name),
    }

    #[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub struct Cell {
        pub label: String,
        pub value: CellValue,
    }

    #[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub struct TypedRow {
        pub key: RowKey,
        pub cells: Vec<Cell>,
        pub verbs: Vec<Name>,
        pub pinned: bool,
    }
}
