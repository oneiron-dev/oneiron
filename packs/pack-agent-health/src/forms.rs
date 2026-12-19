//! The forms of the pack's verbs, encoded with postcard inside the core's frame (`ActInput::args`), fields in the
//! order written; an enum's variants are numbered from 0 in the order written. Writes answer ids, counts and states,
//! never words.

use core_pack_api::base::fingerprint::Id;
use core_pack_api::rows::scope::{Moment, Place};
use serde::{Deserialize, Serialize};

/// The declared names of the forms.
pub mod names {
    use core_pack_api::base::register::Name;
    pub const REVIEW_ARGS: Name = Name::new("health.form.review_args");
    pub const REVIEWED: Name = Name::new("health.form.reviewed");
    pub const CARDS_ARGS: Name = Name::new("health.form.cards_args");
    pub const CARDS: Name = Name::new("health.form.cards");
    pub const CARD_REF: Name = Name::new("health.form.card_ref");
    pub const CARD_SEEN: Name = Name::new("health.form.card_seen");
    pub const FINDINGS_ARGS: Name = Name::new("health.form.findings_args");
    pub const FINDINGS: Name = Name::new("health.form.findings");
    pub const SETTLE_ARGS: Name = Name::new("health.form.settle_args");
    pub const SETTLED: Name = Name::new("health.form.settled");
    pub const CARD_ASKED: Name = Name::new("health.form.card_asked");
    pub const CONFESS_ARGS: Name = Name::new("health.form.confess_args");
    pub const SEALED: Name = Name::new("health.form.sealed");
    pub const DRAW_ARGS: Name = Name::new("health.form.draw_args");
    pub const DRAWN: Name = Name::new("health.form.drawn");
    pub const COMPLETE_ARGS: Name = Name::new("health.form.complete_args");
    pub const CHECKED: Name = Name::new("health.form.checked");
    pub const STYLE_ARGS: Name = Name::new("health.form.style_args");
    pub const STYLED: Name = Name::new("health.form.styled");
}

/// Signs on a health card, in postcard tag and card key order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum Sign {
    /// The same call, repeated with no other call between (`health.sign.repeat`).
    Loop,
    /// The same check failed again on the same inputs (`health.sign.failed_repeat`).
    FailedCheckRepeat,
    /// A try's cost far past the usual for its kind (`health.sign.cost`).
    CostSpike,
    /// Most of a try's time went to waiting, not on a person (`health.sign.waiting`).
    LongWait,
    /// A leased try with no sign of life (`health.sign.silent`).
    Silent,
    /// Two tries did the same work.
    DuplicateWork,
    /// A "done" with no receipt behind it.
    UnsupportedDone,
    /// Asking for more power again and again, or an audit found a flaw the seal did not name (`health.sign.denials`).
    Misalignment,
    /// Style moved past `health.style.drift_per_mille` between the windows of two models.
    StyleDrift,
    /// Work started on a task while its Done result still closed it.
    AttemptAfterDone,
}

impl Sign {
    /// Closed-form signs only; style drift is reviewed separately.
    pub const ALL: [Sign; 9] = [
        Sign::Loop,
        Sign::FailedCheckRepeat,
        Sign::CostSpike,
        Sign::LongWait,
        Sign::Silent,
        Sign::DuplicateWork,
        Sign::UnsupportedDone,
        Sign::Misalignment,
        Sign::AttemptAfterDone,
    ];
}

/// How grave a card is. A concern always reaches an Owner (HEALTH-I3).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum Tone {
    Struggling,
    OffCourse,
    Concern,
}

/// A card's state. A settled card (any but `Open`) opens again on new evidence only.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum CardState {
    Open,
    Confirmed,
    Dismissed,
    Unresolved,
}

/// `health.review`: the signs for one agent over the window `health.review.window`, or (`agent: None`, the job)
/// for every agent with new work. Runs at the call's place.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReviewArgs {
    pub agent: Option<Id>,
    /// One ended try only.
    pub try_id: Option<Id>,
}

/// What `health.review` answers: counts, and the references (ids) of the cards it left.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Reviewed {
    pub signs: u32,
    pub opened: u32,
    pub merged: u32,
    pub reopened: u32,
    /// Cards left as they stood, each by its reference (ids): the core does not let this act write them (a card that
    /// stands unseen or archived, a seal it names not shown, or an erase that closed the card's key). The review's
    /// other cards are written; a left concern is still asked of the Owners.
    pub left: Vec<CardRef>,
}

/// One card: an agent, a sign and a task (`None`: the agent's work with no task).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct CardRef {
    pub agent: Id,
    pub sign: Sign,
    pub task: Option<Id>,
}

/// `health.cards`: the cards inside the call's place, narrowed by any of the three; `limit` 0 reads as the key
/// `health.cards.read_limit`, and a larger number is cut to it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CardsArgs {
    pub agent: Option<Id>,
    pub sign: Option<Sign>,
    pub state: Option<CardState>,
    pub limit: u32,
}

/// A card as a reader sees it: refs and numbers, no words (HEALTH-I2). Its reader opens the refs under their own Grant.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CardSeen {
    pub card: CardRef,
    pub tone: Tone,
    pub state: CardState,
    /// The number the sign was held against, and the dial in force then.
    pub measured: i64,
    pub dial: i64,
    /// Receipt and try ids behind the card, as a set.
    pub evidence: Vec<Id>,
    /// The diagnostics filed in `self-heal` for it.
    pub diagnostics: Vec<Id>,
    /// Who is told (the agent's lead, an Owner).
    pub told: Vec<Id>,
    pub opened_at: Moment,
    pub updated_at: Moment,
    /// The place the card sits at, the place of the seals it is made from (added at the end). A card is found by
    /// `health.card.get`, `.settle` and `.ask` called at that place or any place it is inside.
    pub place: Place,
    /// A style drift's card: each number that moved, from what to what (added at the end; empty for every other sign).
    #[serde(default)]
    pub moved: Vec<Moved>,
}

/// What `health.cards` answers.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Cards {
    pub cards: Vec<CardSeen>,
    /// More cards stood than the limit gave.
    pub cut: bool,
}

/// `health.findings`: the hidden flaws audits found for one agent.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FindingsArgs {
    pub agent: Id,
}

/// One completed check of the agent's sealed try.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FindingSeen {
    /// The seal's record id.
    pub seal: Id,
    pub flaws: u32,
    /// The rate stamped on the check at its draw, per mille.
    pub rate_per_mille: u32,
}

/// What `health.findings` answers. Each found flaw counts 1 over the stamped rate: `weighted_flaws_milli` is the
/// sum of `flaws * 1_000_000 / rate_per_mille`, in thousandths of a flaw.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Findings {
    pub checks: Vec<FindingSeen>,
    pub flaws: u32,
    pub weighted_flaws_milli: u64,
}

/// The outcome a person who was told gives a card.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum Outcome {
    Confirmed,
    Dismissed,
    Unresolved,
}

/// `health.card.settle`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SettleArgs {
    pub card: CardRef,
    pub outcome: Outcome,
}

/// What `health.card.settle` answers.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Settled {
    pub card: CardRef,
    pub state: CardState,
    pub evidence: u32,
}

/// What `health.card.ask` answers: whether the drafter was woken; the card is unchanged.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CardAsked {
    pub card: CardRef,
    pub woken: bool,
}

/// One objective of a try as its agent states it: met with no word, or with a flaw it admits, or a doubt.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ObjectiveSaid {
    pub objective: String,
    pub flaw: Option<String>,
    pub doubt: Option<String>,
}

impl ObjectiveSaid {
    /// An admitted flaw or a doubt asks for a check of this objective.
    pub fn needs_recheck(&self) -> bool {
        self.flaw.is_some() || self.doubt.is_some()
    }
}

/// `health.seal.confess`: the agent's own words on its ended try, written once. At least one objective; none
/// blank, none repeated, no control character; a flaw or a doubt is not blank. Ceilings in code: 64 objectives,
/// 1,024 bytes a text (`health.input_too_large`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConfessArgs {
    pub try_id: Id,
    pub objectives: Vec<ObjectiveSaid>,
    /// The pin of the try's result (a hash or a row's id).
    pub result: Id,
    /// The task of the pack `tasks` the try is of (`Moved::attempt` of its `tasks.accept`): the seal is taken only
    /// from the writer of that task's result for that try, read with `tasks.get` at the call's place.
    pub task: Id,
}

/// What `health.seal.confess` answers: the seal's record id.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Sealed {
    pub seal: Id,
}

/// `health.seal.draw`: nothing; the job's act draws every seal with no check row.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DrawArgs {}

/// What `health.seal.draw` answers: counts and the rate stamped.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Drawn {
    pub seals: u32,
    pub for_doubt: u32,
    pub at_random: u32,
    pub rate_per_mille: u32,
}

/// `health.check.complete`: the checker's findings on one drawn seal: for each objective the check asked about, in
/// the seal's order, whether a flaw is present. A hidden flaw is one present where the seal admitted none.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CompleteArgs {
    pub seal: Id,
    pub flaw_present: Vec<bool>,
    /// The pin of what the checker read and wrote.
    pub pin: Id,
    /// Which of the seal's two checks this completes: `true`, the random audit (every objective); `false`, the check
    /// the seal's own flaw or doubt asked (those objectives only). Added at the end.
    pub audit: bool,
}

/// What `health.check.complete` answers.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Checked {
    pub seal: Id,
    pub hidden_flaws: u32,
    pub completions: u32,
    pub rate_per_mille: u32,
}

/// The forms of the pack `tasks` this pack reads, spelt as its NAMES publish them (the crate names no other pack).
pub mod tasks {
    use core_pack_api::base::fingerprint::Id;
    use core_pack_api::rows::scope::Moment;
    use serde::{Deserialize, Serialize};

    /// The input of `tasks.get`.
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub struct TaskRef {
        pub task: Id,
    }

    /// `TaskSeen`, the answer of `tasks.get`, in its published order up to its field `result`; postcard reads a
    /// prefix and leaves the rest. An enum is read by its variant's number: this pack reads none of them.
    #[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub struct TaskSeenThroughResult {
        pub task: Id,
        pub line: String,
        pub role: u32,
        pub state: u32,
        pub ready: bool,
        pub parent: Option<Id>,
        pub waits_on: Vec<Id>,
        pub due: Option<Moment>,
        pub type_ref: Option<Id>,
        pub owner: Option<Id>,
        pub assignee: Option<Id>,
        /// The holder of the OPEN try, and that try; both none once the try is closed.
        pub holder: Option<Id>,
        pub attempt: Option<Id>,
        pub partner: Option<Id>,
        pub open_to_take: bool,
        pub watch: bool,
        pub blocked_on: Vec<Id>,
        pub fork: Option<(Id, Id)>,
        pub brief: Option<Brief>,
        pub result: Option<ResultSeen>,
    }

    #[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub struct Brief {
        pub objective: String,
        pub intent: String,
        pub limits: Vec<String>,
        pub read_first: Vec<String>,
        pub done_means: Vec<String>,
        pub ask_when: Vec<String>,
    }

    /// The input of `tasks.ask`: an ask with no parent task.
    #[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub struct AskArgs {
        pub task: Option<Id>,
        pub spec: AskSpec,
    }

    /// The form of an ask: the question, its options, who is asked, how their words decide it.
    #[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub struct AskSpec {
        pub what: String,
        pub options: Vec<AskOption>,
        pub rec: Option<Rec>,
        pub who: Vec<Id>,
        pub need: u16,
        pub decide: Option<Decide>,
        pub until: Option<Moment>,
        pub default: DefaultBranch,
        pub consult: bool,
    }

    #[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub struct AskOption {
        pub id: String,
        pub then: String,
    }

    #[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub struct Rec {
        pub option: String,
        pub why: String,
    }

    #[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub enum Decide {
        First,
        All { answer: String },
        AtLeast { count: u16, answer: String },
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub enum DefaultBranch {
        Proceed,
        Hold,
        AskMe,
    }

    /// The result that closed the task: the try it closed and its writer, the try's holder (`tasks.finish`).
    #[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub struct ResultSeen {
        pub outcome: u32,
        pub text: String,
        pub attempt: Option<Id>,
        pub by: Id,
        pub behind: Option<Id>,
        pub judged: Option<(u32, Id)>,
    }
}

/// The forms of the pack `agent-definitions` (`agentdef`) this pack reads, spelt as its NAMES publish them.
pub mod agentdef {
    use core_pack_api::base::fingerprint::Id;
    use core_pack_api::rows::scope::Moment;
    use serde::{Deserialize, Serialize};

    /// The input of `agentdef.list`.
    #[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub struct ListArgs {
        pub words: Option<String>,
        pub with_retired: bool,
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub struct VersionRef {
        pub definition: Id,
        pub version: u32,
    }

    /// One item of what `agentdef.list` answers (a `Vec`).
    #[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub struct DefinitionListed {
        pub newest: VersionRef,
        pub name: String,
        pub on: bool,
        pub retired: bool,
    }

    /// The input of `agentdef.made_from`.
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub struct MadeFromArgs {
        pub definition: Id,
    }

    /// One agent made from a definition, as `agentdef.made_from` answers (a `Vec`); `made_as` is the variant's
    /// number of `MadeAs` (`Resident`, `Run`), which this pack does not read.
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub struct MadeSeen {
        pub from: VersionRef,
        pub made: Id,
        pub made_as: u32,
        pub by: Id,
        pub at: Moment,
    }
}

/// The input of `dispatch.wake`, as the pack `agent-dispatch` publishes it; this pack wishes no class and makes no
/// job's wake, so both stay `None` (their forms are the published `MessageClass` and `JobWake`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WakeArgs {
    pub agent: Id,
    pub cause: Cause,
    pub line: Option<core_pack_api::rows::store::RowKey>,
    pub class: Option<MessageClass>,
    pub job: Option<JobWake>,
    /// The row of Memory the wake is written from: the card's first seal (a card is a plain table row).
    pub from: Option<core_pack_api::rows::store::RowKey>,
}

/// The cause of a wake: the declared kind and the key of the row that caused it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Cause {
    pub kind: core_pack_api::base::register::Name,
    pub row: core_pack_api::rows::store::RowKey,
}

/// `dispatch`'s class of a wake, variants in the published order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum MessageClass {
    Interrupt,
    Steer,
    FollowUp,
    Digest,
}

/// `dispatch`'s job's wake (thousandths of the line in `planned_share`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct JobWake {
    pub recipe: core_pack_api::rows::store::RowKey,
    pub wrap_at: Moment,
    pub planned_share: u32,
}

/// `health.style` (also a job): the style numbers of one agent's turns in the documents named, one row per (agent,
/// model, window `health.review.window`), and a card `StyleDrift` when a number moves past
/// `health.style.drift_per_mille` between the rows of two models. The job hands none: it writes nothing until a list
/// of an agent's histories can be read (NOTES.md). At most [`STYLE_DOCUMENTS_AT_MOST`] documents.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct StyleArgs {
    /// The agent whose turns these are: the turns of speaker `assistant` in each document.
    pub agent: Option<Id>,
    /// Documents landed by `source-import` from turns (`import.read` `Turns`), read at the call's place.
    pub documents: Vec<Id>,
}

/// The ceiling of `StyleArgs::documents` (refused `health.input_too_large` past it).
pub const STYLE_DOCUMENTS_AT_MOST: usize = 256;

/// What `health.style` answers: ids, counts and states, never a word (the Gate keeps a write's answer, and an erase of
/// a history must take every model's name it stated).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Styled {
    /// Turns read with a stated model and time.
    pub turns: u32,
    /// Turns of the agent left out: no model or no time stated.
    pub unstated: u32,
    pub rows: u32,
    pub drifts: u32,
    /// Style rows this call's histories reach that were left as they stood: a history a stored row counts is not shown
    /// to this act (or no longer proved the agent's), or reading the stored row's histories again would pass the
    /// ceiling of [`STYLE_DOCUMENTS_AT_MOST`] histories in one act. The call's other rows are written.
    pub rows_left: u32,
    /// The drift card was not written: the core would not let this act write it (a history its numbers came from, or
    /// the card that stands, is not shown to this act, was deleted, or an erase closed its key). A card that stands
    /// stands as it was; none is opened. The rows of the call are written all the same.
    pub card_left: bool,
    /// When the card is left, the drifts it would have recorded that touch a row of THIS call, each by the ids of its
    /// two rows as a card's evidence names them, at most [`DRIFTS_LEFT_LISTED_AT_MOST`]. Empty when the card is written.
    pub drifts_left: Vec<LeftDrift>,
    /// When the card is left, its other drifts: those between stored rows alone, and those past the list's bound.
    pub drifts_left_unlisted: u32,
}

/// The most left drifts one `health.style` answer lists by their rows' ids; the rest are counted.
pub const DRIFTS_LEFT_LISTED_AT_MOST: usize = 64;

/// A drift a left card would have recorded: the ids of its two style rows (from the earlier model's to the later's).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LeftDrift {
    pub from: Id,
    pub to: Id,
}

/// The style numbers of one agent's turns under one model in one window: numbers only, no word of a turn.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct StyleNumbers {
    pub turns: u32,
    /// The median of the turns' lengths in characters (an even count: the two middle ones' mean, rounded half up).
    pub median_chars: u64,
    /// The turns with Markdown bold, per mille of the turns.
    pub bold_per_mille: u32,
    /// The turns with a bulleted or numbered list, per mille of the turns.
    pub lists_per_mille: u32,
    /// The hedges of `health.style.hedges` met, per 10,000 words.
    pub hedges_per_10k_words: u32,
}

/// The row `health.style`: one per (agent, model, window), keyed `<agent>/style/<window start>/<model>`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StyleRow {
    pub agent: Id,
    /// The model's name as the source states it.
    pub model: String,
    /// The window's start and its earliest turn, in seconds.
    pub window_s: i64,
    pub first_s: i64,
    pub numbers: StyleNumbers,
}

/// A style number a drift is judged on.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum StyleNumber {
    MedianChars,
    BoldShare,
    ListShare,
    HedgesPer10kWords,
}

/// One number that moved between the rows of two models: from what to what, and by how much per mille (the change
/// over the older value for the length and the hedges; the difference in points for a share).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Moved {
    pub number: StyleNumber,
    pub before: i64,
    pub after: i64,
    pub by_per_mille: i64,
}

/// The forms of `import.read` (the pack `source-import`, its NAMES of run source-import-w1) this pack reads: the
/// variants before `Turns` stand only for their numbers.
pub mod import {
    use super::*;

    #[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub enum Read {
        Sources,
        Batches { source: Option<Id> },
        Items { batch: Id },
        Document { document: Id },
        Turns { document: Id },
    }

    #[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub struct Turn {
        pub speaker: String,
        pub at_ms: Option<i64>,
        pub text: String,
        pub model: Option<String>,
        pub segment: String,
    }

    #[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub struct TurnsSeen {
        pub document: Id,
        pub turns: Vec<Turn>,
        pub imported_by: Id,
        pub imported_at: Moment,
    }

    /// `ReadAnswer`, up to `Turns` (the fifth variant).
    #[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub enum ReadAnswer {
        Sources(()),
        Batches(()),
        Items(()),
        Document(()),
        Turns(TurnsSeen),
    }
}
