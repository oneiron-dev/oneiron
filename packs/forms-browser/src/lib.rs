//! The forms of the box that `browser` keeps: a seat, what is seen of a page, an act on it and its steps; and the
//! names of its kinds ([`kinds`]). With them stand the forms `browser` shares with the two packs it works for: those
//! of the port `web.render`, which `web` offers and `browser` fills, and the input of `views.activity.add`, a verb of
//! `views` that `browser` calls. Every other crate that sends or reads one names this crate: `pack-browser-automation`
//! is the publisher, and no other crate spells a type of it. Postcard, the fields and the cases in the order written
//! here.
//!
//! A field is added at the end of a form and a case at the end of an enum; nothing is taken out or moved. A form that
//! grew keeps its earlier bytes in `kept_bytes.tsv`, where each line is one value of one form: a line is added there and
//! none is ever changed (`tests/kept_bytes.rs`).

use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::rows::scope::Moment;
use core_pack_api::rows::store::{BlobHash, RowKey};
use serde::{Deserialize, Serialize};

/// The names of the kinds `browser` declares. A pack that hears or reads one names it here and spells it nowhere; a
/// name is no more than a name, so the pack that declares it need not be installed.
pub mod kinds {
    use core_pack_api::base::register::Name;
    /// One guest for one run: a row of the publisher's own table, keyed by its run's opening step (`<id>/seat`), so
    /// an erase of that step takes it.
    pub const SEAT: Name = Name::new("browser.seat");
    /// The table of [`SEAT`].
    pub const TABLE_SEAT: Name = SEAT;
    /// One effect, or the opening of a seat: a record of Memory's (evidence). A seat's first step is its run.
    pub const STEP: Name = Name::new("browser.step");
    /// A known control of one site and its class: a record of Memory's.
    pub const SITE_ACTION: Name = Name::new("browser.site_action");
    /// The state of one step: a row of the publisher's own table, keyed under its seat's run (`<id>/step/<n>`). It
    /// holds ids, a state and moments, and the step's picture is bound to it.
    pub const STEP_STATE: Name = Name::new("browser.step_state");
    /// The table of [`STEP_STATE`].
    pub const TABLE_STEP_STATE: Name = STEP_STATE;
}

/// A seat by its id (the id of its run's opening step): `browser.close`, `browser.takeover.take`,
/// `browser.step.list`, `browser.recorded.read`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SeatRef {
    pub seat: Id,
}

/// Who has the guest now.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum SeatHolder {
    /// The agent of the run.
    Agent,
    /// The agent asked for a person and waits: its calls are refused.
    Awaited,
    /// This person holds it: the agent's calls are refused.
    Person(Id),
    /// The seat has ended.
    Nobody,
}

/// What every verb on a seat answers: its id, state and holder. No word of a page.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SeatSeen {
    pub seat: Id,
    /// `browser.opened`, `browser.needs_person`, `browser.taken_over` or `browser.ended`.
    pub state: Name,
    pub holder: SeatHolder,
    /// `light` or `full`.
    pub engine: Name,
    /// How many steps the seat has.
    pub steps: u64,
    /// Whether the seat's guest is PROMISED to hold no cookie and no storage of an earlier run. `false` for every
    /// seat today: `browser.open` writes the seat's rows and starts no guest (the guest's start and end are the
    /// driver's host's), so nothing here can promise it. A caller that needs a fresh guest reads this and does
    /// not take a new seat for one.
    pub guest_fresh: bool,
}

/// `browser.observe`: the page of a seat. `full` asks for every row; `cursor` reads on where `Observed::next` ended.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ObserveArgs {
    pub seat: Id,
    pub full: bool,
    pub cursor: Option<String>,
}

/// One row of a page as an agent is shown it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ObservedRow {
    /// The live handle a click or a type names.
    pub target: String,
    pub locator: String,
    pub role: String,
    pub name: String,
    /// A secret field's value is its mark, never the secret.
    pub value: Option<String>,
    pub states: Vec<String>,
    pub depth: u16,
    pub href: Option<String>,
    /// The kind of secret the field holds: `card`, `cvv`, `otp` or `password`.
    pub secret: Option<Name>,
    /// The verb a click of this row goes under: `None` is `browser.act`.
    pub press: Option<Name>,
    /// The id the page gives the item this row shows (a message's, a post's); none where the page gives none. At
    /// most `ITEM_ATTRIBUTE_BYTES_CEILING` bytes, and masked by the rule of a field's value. With `item_from` it
    /// is what a caller reads back to prove that what it sent is there.
    pub item_id: Option<String>,
    /// Who the item is from, as the page names them; the same bounds and the same mask.
    pub item_from: Option<String>,
}

/// What `browser.observe` answers.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Observed {
    pub address: String,
    pub title: String,
    /// The page's origin (`scheme://host:port`); none for a page that has none.
    pub origin: Option<String>,
    pub rows: Vec<ObservedRow>,
    /// The cursor of the next page of rows; none on the last.
    pub next: Option<String>,
    /// How many values the client masked itself because the driver had left them readable.
    pub masked_here: u32,
}

/// The direction of a scroll.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ScrollDirection {
    Up,
    Down,
    Left,
    Right,
}

/// One act of no class.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Act {
    /// Open an address (http or https).
    Open { address: String },
    /// Click a row of no class. A classed row is refused with `browser.use_press_verb`.
    Click { target: String },
    /// Type plain text. Text that reads as a secret is refused with `browser.use_fill_secret`.
    Type {
        target: String,
        text: String,
        clear: bool,
    },
    /// Pick an option of a select.
    Select { target: String, option: String },
    Scroll {
        direction: ScrollDirection,
        amount: u32,
        target: Option<String>,
    },
}

/// `browser.act`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ActArgs {
    pub seat: Id,
    pub act: Act,
}

/// `browser.press.prepare`: the row a press will click. The answer names the step that froze what was seen.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PressArgs {
    pub seat: Id,
    pub target: String,
}

/// The five press verbs: the prepared step to press. The caller names the step's record in the frame of the call,
/// `ActInput::binds = vec![record_key(RecordId(step))]`: an ask then freezes it, and a yes is for that step as it
/// was. `browser.press.pay` names its amount and its payer in the frame as well (`ActInput::amount`, in the
/// smallest unit of the page's currency, and `ActInput::payer`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PressStep {
    pub seat: Id,
    pub step: Id,
}

/// What an act, a press and a fill answer: the step that was started. Its outcome is on the step
/// (`browser.step.list`) once the driver has answered.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StepStarted {
    pub step: Id,
    pub seat: Id,
    /// The step's place in the seat's one sequence, from 1.
    pub sequence: u64,
    /// `browser.prepared` for a press that was prepared and has not left; `browser.unknown` once it left, until
    /// the outcome is told.
    pub state: Name,
}

/// The picture of the page a step kept: large bytes bound to the step's row.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Picture {
    pub hash: BlobHash,
    pub len: u64,
}

/// One step as `browser.step.list` answers it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StepSeen {
    pub step: Id,
    pub sequence: u64,
    /// The verb the step ran under: it is what set its press.
    pub verb: Name,
    /// The class the client read from the control: `browser.send` ...; none for an act of no class.
    pub class: Option<Name>,
    pub origin: Option<String>,
    /// The control's name; none for an act with no target.
    pub control: Option<String>,
    /// `browser.prepared`, `browser.unknown`, `browser.acted`, `browser.pressed` or `browser.not_made`.
    pub state: Name,
    pub picture: Option<Picture>,
    pub at: Moment,
    /// The quote the driver read for the control when a pay press was prepared: what the press may charge at most.
    pub quote: Option<RowQuote>,
    /// Why the step keeps no picture although the driver took one (`StepStateRow::picture_not_kept`).
    pub picture_not_kept: Option<Name>,
    /// Whom a press reaches, resolved when it was prepared: the recipient a `mailto:` or `tel:` link names
    /// (`mailto:pat@example.org`), else the origin of the page. None for an act of no class.
    pub counterparty: Option<String>,
    /// The step is flagged for the Owner, and the word of why (`StepStateRow::flagged`):
    /// `browser.receipt_of_another_act`. None for a step nothing is to be said about.
    pub flagged: Option<Name>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Steps {
    pub steps: Vec<StepSeen>,
}

/// The request of `web.render.render`: one address, and what the renderer must hold to.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RenderRequest {
    pub address: String,
    /// The origin (`scheme://host:port`) every navigation must stay inside; `None`: a single page, its redirects
    /// free of an origin.
    pub pinned_origin: Option<String>,
    /// The most bytes of one page the renderer reads (`web.fetch.max_bytes`); `u64::MAX` while that is not set.
    pub max_bytes: u64,
}

/// A page as a renderer gives it: more than the six fields of `web.fetch`, for the walk.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rendered {
    pub text: String,
    pub title: String,
    /// The address the page names as its own.
    pub address: String,
    /// The address the renderer really reached after its redirects; `None` when it cannot witness it (a walk then
    /// does not take the page).
    pub final_address: Option<String>,
    /// The links the page holds, absolute, in the order they stand.
    pub links: Vec<String>,
}

/// How a renderer failed. The ladder goes on to the next renderer on any of these but `DestinationRefused`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum RenderFailure {
    Transport,
    Extraction,
    InvalidResponse,
    /// A hop reached an address of `web.destinations.floor`: the ladder ends on it.
    DestinationRefused,
    /// A hop left the pinned origin.
    OtherSite,
}

/// The answer of `web.render.render`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum RenderAnswer {
    Rendered(Rendered),
    Failed { failure: RenderFailure, word: Name },
}

/// `views.activity.add`: one event of the calling pack. The item is written at the call's place (call it at the
/// place of the row it is about) and shown to those who may read that row there.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ActivityAddArgs {
    /// The row the item is about; the caller's act must be shown it. An erase of it takes the item.
    pub about: RowKey,
    /// What happened, as a word of the calling pack (`browser.takeover_asked`, `federation.outbox_copy_kept`).
    pub what: Name,
    /// The producer's id of the event: the same event added again at the same place about the same row finds its
    /// item and changes no mark; at another place, or about another row, it is another item.
    pub event: Id,
    /// One line for a reader; content of the row it is about only.
    pub line: String,
    /// The people it concerns (an owner who should see it); empty: everyone who may read the row.
    pub concerns: Vec<Id>,
}

/// A price as a page shows it: the amount in the smallest unit of its currency, and the currency's code.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RowQuote {
    pub amount: u64,
    pub currency: String,
}
