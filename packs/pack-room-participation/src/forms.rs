//! The pack's input and output forms, encoded with postcard (fields in the order written), and the stored forms of
//! its four kinds of row. The core never reads them; their names in the declaration are [`names`]. Another pack's
//! builder spells a form again in its own crate (it cannot name this crate).

use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::rows::scope::Moment;
use core_pack_api::rows::store::RowKey;
use serde::{Deserialize, Serialize};

/// The names of the forms, as the verbs' declarations give them.
pub mod names {
    use core_pack_api::base::register::Name;
    pub const CLAIM_ARGS: Name = Name::new("room.form.claim_args");
    pub const CLAIMED: Name = Name::new("room.form.claimed");
    pub const RELEASE_ARGS: Name = Name::new("room.form.release_args");
    pub const RELEASED: Name = Name::new("room.form.released");
    pub const OFFER_POST_ARGS: Name = Name::new("room.form.offer_post_args");
    pub const OFFERED: Name = Name::new("room.form.offered");
    pub const OFFER_ANSWER_ARGS: Name = Name::new("room.form.offer_answer_args");
    pub const OFFER_VOTE_ARGS: Name = Name::new("room.form.offer_vote_args");
    pub const OFFER_REOPEN_ARGS: Name = Name::new("room.form.offer_reopen_args");
    pub const CARD_REF: Name = Name::new("room.form.card_ref");
    pub const CARD_MOVED: Name = Name::new("room.form.card_moved");
    pub const WHO_ARGS: Name = Name::new("room.form.who_args");
    pub const WHO: Name = Name::new("room.form.who");
    pub const HEARD: Name = Name::new("room.form.heard");
    pub const WAKES: Name = Name::new("room.form.wakes");
    pub const ARMED: Name = Name::new("room.form.armed");
}

/// The most bytes of the one line a card offers that a post is read with: a ceiling in code, set high (the old card
/// kept its line whole and had no cap; this one keeps the process alive and is no policy).
pub const OFFER_LINE_CEILING: usize = 1 << 16;
/// The most rows of one card (answers, votes) or of one turn's claim line a verb reads: a ceiling in code.
pub const ROWS_READ_CEILING: usize = 4096;

/// The id of a card: ONE current card for each agent and thread of a room.
pub const PURPOSE_CARD: Purpose = Purpose::new("room.offer.id");

// ---- `talk`'s forms, spelt again: NAMES[talk] ----

/// `talk`'s `OnceScope`: the one answer of its author, or of anybody.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum OnceScope {
    Author,
    All,
}

/// `talk`'s `OnceFor`: "this post is the one answer to `turn`".
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct OnceFor {
    pub turn: Id,
    pub scope: OnceScope,
}

// ---- the claim line ----

/// `room.claim`: the agent takes the line of `turn` (the row of `talk.turn` it answers). `room` and `thread` say
/// where the turn stands (the thread's trunk turn; `None`: the trunk).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClaimArgs {
    pub room: Id,
    pub thread: Option<Id>,
    pub turn: RowKey,
    pub agent: Id,
}

/// The slot the caller holds, as the `once_for` its post must carry: `(turn, Author)` when the turn names the agent,
/// `(turn, All)` when one answer of anybody is due. `generation` names the claim; a release hands it back.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Claimed {
    pub once_for: OnceFor,
    pub generation: u64,
}

/// `room.release`: the agent frees the line it holds at `generation`. Silence is a valid end: the slot stays open.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReleaseArgs {
    pub room: Id,
    pub thread: Option<Id>,
    pub turn: RowKey,
    pub agent: Id,
    pub generation: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Released {
    pub turn: Id,
    pub generation: u64,
}

/// The stored form of one row of the claim line: who took (or freed) the line of which turn, at which generation.
/// Ids and numbers: no word. (The try a claim belongs to joins it with the core's close hook of a try, need G89.)
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClaimStored {
    pub turn: Id,
    pub agent: Id,
    pub generation: u64,
    /// True for the row that frees the line.
    pub frees: bool,
    pub at: Moment,
    /// The scope of the slot the claim answered with.
    pub scope: OnceScope,
}

// ---- the offer card ----

/// `room.offer.post`: the agent asks to come into `thread` of `room` (`None`: into the room, a room-wide card).
/// `source` is the row the card is written from, whose readers read the card and whose erase takes it: the
/// thread's trunk turn for a thread's card, the row the offer answers for a room-wide one. `offers` is one sentence
/// on one line (trimmed; not empty, no line break); `artifact` a reference. `share` (thousandths of the payer's line)
/// is 0: a card carries no share until the Gate can settle its payer, and a share above 0 is refused; `deadline` is the poster's own fixed deadline in place of the idle time: a future moment, on a
/// room-wide card only (a thread's card ends with its thread).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OfferPostArgs {
    pub room: Id,
    pub thread: Option<Id>,
    pub source: RowKey,
    pub agent: Id,
    pub offers: String,
    pub artifact: Option<RowKey>,
    pub share: u32,
    pub deadline: Option<Moment>,
}

/// The card's id and the epoch that is open now. Ids and numbers, never the line.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Offered {
    pub card: Id,
    pub epoch: u32,
}

/// `room.offer.answer`: one person's yes or no on one card and epoch. `with_history`: on a yes, the agent is to see
/// the thread from its start and not from the add on.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OfferAnswerArgs {
    pub card: CardRef,
    pub epoch: u32,
    pub yes: bool,
    pub with_history: bool,
}

/// An advisory ballot: join, or not now. It keeps the card open and admits no one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Ballot {
    For,
    Against,
}

/// `room.offer.vote`: a member's advisory vote on a room-wide card; a changed vote of the same member replaces the
/// old one, the same vote again changes nothing, and a card that has ended takes none and is answered as it stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OfferVoteArgs {
    pub card: CardRef,
    pub epoch: u32,
    pub ballot: Ballot,
}

/// A card, named by what makes its id: the room, the thread (`None`: a room-wide card) and the agent. It is the
/// whole input of `room.offer.withdraw`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CardRef {
    pub room: Id,
    pub thread: Option<Id>,
    pub agent: Id,
}

/// `room.offer.reopen`: an aged-out room-wide card opens again from now, for the idle time or to the fixed deadline
/// named here (a future moment); the old deadline is never carried over.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OfferReopenArgs {
    pub card: CardRef,
    pub deadline: Option<Moment>,
}

/// What a card reads as, from its rows (nothing of it is stored).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum CardState {
    Open,
    /// A yes stands.
    Joined,
    /// A yes that met a no: the yes stands, with a no to look at.
    JoinedWithANo,
    /// Only a no stands.
    NotNow,
    AgedOut,
    Withdrawn,
}

/// The answer of every write on a card after its post: the card, the epoch it stands at, and what it reads as.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CardMoved {
    pub card: Id,
    pub epoch: u32,
    pub state: CardState,
}

/// The stored form of a card. `offers` is its one line: the row is written from its sources and goes with them.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OfferStored {
    pub room: Id,
    pub thread: Option<Id>,
    pub agent: Id,
    pub offers: String,
    pub artifact: Option<RowKey>,
    pub epoch: u32,
    /// The row the card is written from: named again at every write of the card.
    pub source: RowKey,
    pub posted_at: Moment,
    /// The card's post or reopening, or the last new or changed vote that engaged it since.
    pub engaged_at: Moment,
    pub deadline: Option<Moment>,
    /// The end the pack wrote, where it wrote one: aged out (by the job) or withdrawn (by the poster).
    pub ended: Option<CardEnd>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum CardEnd {
    AgedOut,
    Withdrawn,
}

/// The stored form of one person's answer on one card and epoch.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AnswerStored {
    pub card: Id,
    pub epoch: u32,
    pub by: Id,
    pub yes: bool,
    pub with_history: bool,
    pub at: Moment,
}

/// The stored form of one member's vote on one card and epoch.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct VoteStored {
    pub card: Id,
    pub epoch: u32,
    pub by: Id,
    pub ballot: Ballot,
    /// One above the ballot it replaced, so an older copy carried in later is told from it.
    pub revision: u32,
    pub at: Moment,
}

// ---- `room.who` ----

/// `room.who`: the room, one thread of it (`None`: every thread the reader is shown), and the turns the reader asks
/// about, newest first (the rows of `talk.turn`; at most `room.who.turns_max` are read).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WhoArgs {
    pub room: Id,
    pub thread: Option<Id>,
    pub turns: Vec<RowKey>,
}

/// A turn that waits for its answer: with the holder of its line, or with none while it names the reader and
/// nobody claimed it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AwaitedSeen {
    pub turn: Id,
    pub holder: Option<Id>,
}

/// One card, as the reader's own view gives it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CardSeen {
    pub card: Id,
    pub agent: Id,
    pub thread: Option<Id>,
    pub epoch: u32,
    pub state: CardState,
    pub offers: String,
    pub yes: u32,
    pub no: u32,
    pub votes_for: u32,
    pub votes_against: u32,
}

/// The answer of `room.who`, through the caller's own view: a row the caller is not shown is in none of the lists.
/// `host` and `taking_part` are `None` until the core's scoped roster read is there (NEED[ROSTER]).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Who {
    pub host: Option<Id>,
    pub taking_part: Option<Vec<Id>>,
    pub awaiting: Vec<AwaitedSeen>,
    pub cards: Vec<CardSeen>,
    /// `Some`: the refusal word of the cards part alone (`room.over_bound`: more cards than one read takes); then
    /// `cards` is empty and says nothing of the room, and the rest of the answer stands. (Added at the end.)
    pub cards_refused: Option<core_pack_api::base::register::Name>,
}

/// The answer of the entry that hears: how many turns of the stretch it read and how many wakes it asked for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Wakes {
    pub turns: u32,
    pub wakes: u32,
}

// ---- the forms of other packs this pack reads or sends, spelt again ----

/// `talk`'s `End`. NAMES[talk]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum End {
    Complete,
    Incomplete,
}

/// `talk`'s `AskHow` and `AskAgain`. NAMES[talk]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum AskHow {
    GoOn,
    MakeAgain,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AskAgain {
    pub turn: Id,
    pub how: AskHow,
}

/// `talk`'s row of one turn, as a hearer reads it: the stamped fields, no word of the text. NAMES[talk]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Turn {
    pub room: Id,
    pub session: Id,
    pub author: Id,
    pub at: Moment,
    pub follows: Option<Id>,
    pub thread: Option<Id>,
    pub answers: Option<Id>,
    pub addressed_to: Vec<Id>,
    pub once_for: Option<OnceFor>,
    pub regenerates: Option<Id>,
    pub asks_again: Option<AskAgain>,
    pub started_session: Option<Id>,
    pub end: End,
}

/// `talk`'s `Addressed`. NAMES[talk]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Addressed {
    Person(Id),
    Handle(String),
}

/// The first fields of `talk`'s `TurnPlacing`, which both `PostArgs` and `StreamBeginArgs` begin with: what the hook
/// reads of a post, up to its `once_for`. NAMES[talk]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlacingHead {
    pub room: Id,
    pub thread: Option<Id>,
    pub head: Option<Id>,
    pub answers: Option<Id>,
    pub addressed: Vec<Addressed>,
    pub once_for: Option<OnceFor>,
}

/// `tasks`' `ListArgs`: the open tasks of one person made from one thread. `role` is that pack's `Role` by its
/// number in the form ([`TASKS_ROLE_TASK`]). NAMES[tasks]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TasksListArgs {
    pub asked: Option<Id>,
    pub origin: Option<Id>,
    pub role: Option<u8>,
    pub live_only: bool,
    pub count: u32,
    pub after: Option<Id>,
}

/// `tasks`' `Role::Task`, the first of its roles: a task someone holds, which an ask is not. NAMES[tasks]
pub const TASKS_ROLE_TASK: u8 = 0;

/// The ceiling of the task ground's walk over the pages of `tasks.list`, in code and set high (4,096 pages of
/// 4,096 tasks each): past it a claim is refused with the word of the bound, never as "not addressed".
pub const TASK_PAGES_CEILING: usize = 4_096;

/// What the task ground reads of `tasks`' `TasksSeen { tasks, more, unreadable, next }`: the length of its list
/// and, where the list is empty (the three fields after it then follow the length at once), its `next`, the cursor
/// of the page after. `None`: the bytes do not read as that form. NAMES[tasks]
pub fn task_page(seen: &[u8]) -> Option<crate::claim_line::TaskPage<Id>> {
    use crate::claim_line::TaskPage;
    let (tasks, rest) = postcard::take_from_bytes::<u32>(seen).ok()?;
    if tasks > 0 {
        return Some(TaskPage::Holds);
    }
    let (_more, _unreadable, next) = postcard::from_bytes::<(bool, u32, Option<Id>)>(rest).ok()?;
    Some(next.map_or(TaskPage::End, TaskPage::GoOnAfter))
}

/// `agent-dispatch`'s `Cause` and `WakeArgs`. This pack names the agent and the cause; the line, the class, the
/// job and `from` are left `None` (their forms are that pack's; `None` is one byte whatever the form).
/// NAMES[agent-dispatch]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Cause {
    pub kind: core_pack_api::base::register::Name,
    pub row: RowKey,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WakeArgs {
    pub agent: Id,
    pub cause: Cause,
    pub line: Option<RowKey>,
    pub class: Option<u8>,
    pub job: Option<u8>,
    pub from: Option<RowKey>,
}
