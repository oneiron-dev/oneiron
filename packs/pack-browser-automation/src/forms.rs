//! The pack's forms. Two groups.
//!
//! (1) The arguments and outputs of its verbs, encoded with postcard, fields in the order written. A write
//! answers ids, counts and states; only a read answers words of a page.
//!
//! (2) [`driver`]: what the client and the driver of a guest exchange, in JSON, with the field names of the old
//! contract (`crates/oneiron-browser/src/verbs.rs` in the old repository), so a driver copied from it answers
//! these forms as it is.

use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::rows::scope::Moment;
use core_pack_api::rows::store::BlobHash;
pub use crate::row::RowQuote;
use serde::{Deserialize, Serialize};

/// The names of the forms, as the declaration gives them.
pub mod names {
    use core_pack_api::base::register::Name;
    pub const NOTHING: Name = Name::new("browser.form.nothing");
    pub const OPEN_ARGS: Name = Name::new("browser.form.open_args");
    pub const SEAT_REF: Name = Name::new("browser.form.seat_ref");
    pub const SEAT_SEEN: Name = Name::new("browser.form.seat_seen");
    pub const OBSERVE_ARGS: Name = Name::new("browser.form.observe_args");
    pub const OBSERVED: Name = Name::new("browser.form.observed");
    pub const PICTURE_ARGS: Name = Name::new("browser.form.picture_args");
    pub const PICTURED: Name = Name::new("browser.form.pictured");
    pub const ACT_ARGS: Name = Name::new("browser.form.act_args");
    pub const PRESS_ARGS: Name = Name::new("browser.form.press_args");
    pub const PRESS_STEP: Name = Name::new("browser.form.press_step");
    pub const FILL_ARGS: Name = Name::new("browser.form.fill_args");
    pub const STEP_STARTED: Name = Name::new("browser.form.step_started");
    pub const OFFER_ARGS: Name = Name::new("browser.form.offer_args");
    pub const RELEASE_ARGS: Name = Name::new("browser.form.release_args");
    pub const SITE_ACTION: Name = Name::new("browser.form.site_action");
    pub const SITE_ACTION_PUT: Name = Name::new("browser.form.site_action_put");
    pub const STEPS: Name = Name::new("browser.form.steps");
    pub const RECORDED: Name = Name::new("browser.form.recorded");
    /// The core's `WorkTry` around an `AskToShow`.
    pub const ASK_TO_SHOW: Name = Name::new("browser.form.ask_to_show");
    /// The core's `OutcomeTold`, as the entry `browser.step.settle` reads it.
    pub const OUTCOME_TOLD: Name = Name::new("browser.form.outcome_told");
    /// The core's `RequestFrame` and `FarAnswer`, around the JSON of [`super::driver`].
    pub const DRIVER_REQUEST: Name = Name::new("browser.form.driver_request");
    pub const DRIVER_ANSWER: Name = Name::new("browser.form.driver_answer");
}

/// A verb that takes nothing.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct Nothing;

/// `browser.open`: the engine to start on; `None` reads `browser.engine.first`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct OpenArgs {
    pub engine: Option<Name>,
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
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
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

/// The most bytes of an item's id and of its sender in an observed row. Set high: it keeps a row small; an
/// attribute past it refuses the observation with `browser.too_large`.
pub const ITEM_ATTRIBUTE_BYTES_CEILING: usize = 512;

/// What `browser.observe` answers.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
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

/// Why a picture may be taken (the old `ScreenshotTrigger`). There is no picture by default: a step reads the
/// rows, and a picture needs one of these named reasons. The picture of an effect is the pack's own and is asked
/// for by no caller.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum PictureTrigger {
    /// The rows are too thin to act on.
    OutlineThin,
    /// The step's postcondition has no predicate to check.
    NoPostcondition,
    /// A routine choice answered "none" or "look again" for the second time.
    DeciderReobserve,
    /// The page has no accessibility tree.
    NoAccessibilityTree,
}

impl PictureTrigger {
    /// The trigger's name as the driver's contract spells it.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::OutlineThin => "outline_thin",
            Self::NoPostcondition => "no_postcondition",
            Self::DeciderReobserve => "decider_reobserve",
            Self::NoAccessibilityTree => "no_accessibility_tree",
        }
    }
}

/// `browser.picture.read`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PictureArgs {
    pub seat: Id,
    pub trigger: PictureTrigger,
}

/// A picture of the page: its bytes as the driver took and masked them. Nothing of it is kept in the vault.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Pictured {
    pub media_type: String,
    pub width: u32,
    pub height: u32,
    pub bytes: Vec<u8>,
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
    Type { target: String, text: String, clear: bool },
    /// Pick an option of a select.
    Select { target: String, option: String },
    Scroll { direction: ScrollDirection, amount: u32, target: Option<String> },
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

/// `browser.fill_secret`: the kept login by its handle, the field, and the origin the login is bound to.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FillArgs {
    pub seat: Id,
    pub target: String,
    pub login: Id,
    /// `scheme://host:port`: the fill is refused with `browser.origin_differs` on a page of another origin.
    pub origin: String,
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

/// `browser.takeover.offer`: the agent asks a person to take the guest, and says why in one line.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OfferArgs {
    pub seat: Id,
    pub reason: String,
}

/// `browser.takeover.release`: the person hands the guest back. `signed_in`: the origin (`scheme://host:port`)
/// they signed in to, which counts as signed in from now. It says what kind of thing was done, never what was typed.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReleaseArgs {
    pub seat: Id,
    pub signed_in: Option<String>,
}

/// `browser.site_action.put`: a known control of one site. `class`: `None` for a control of no class (a click
/// of it goes under `browser.act` on a signed-in origin too), else one of `browser.send`, `browser.pay`,
/// `browser.account`, `browser.publish`, `browser.destructive`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SiteAction {
    pub origin: String,
    /// The control's name as a row shows it; compared by its words, ignoring case.
    pub control: String,
    pub class: Option<Name>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SiteActionPut {
    pub action: Id,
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

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct Steps {
    pub steps: Vec<StepSeen>,
}

/// `browser.recorded.read`: the recorder's trail, as the JSON of `driver::RecordedTrail` (`{"steps":[step, ..]}`,
/// each step with the fields of `driver::EffectReceipt` and, beside them, the operands of `driver::RecordedStep`).
/// The client reads the driver's answer as that form and writes it again: a field the contract does not have is
/// not handed on, and the text of a typed secret is never handed on.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct Recorded {
    pub trail: Vec<u8>,
}

/// The row of a seat, in the stored form by name.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SeatRow {
    pub engine: Name,
    pub holder: SeatHolder,
    pub state: Name,
    /// Who opened it: the run's agent or person.
    pub opener: Id,
    /// Whom the run is for, where that is not the opener: the person an agent acts for. With the opener, the
    /// holder and the vault's Owners these are the callers of the run; nobody else is answered for the seat.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub for_whom: Option<Id>,
    pub opened_at: Moment,
    /// When the agent asked for a person; none while nobody is awaited.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asked_at: Option<Moment>,
    /// When the person who holds it took it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub taken_at: Option<Moment>,
    /// The origins a person said they signed in to, each as a fingerprint (`purposes::ORIGIN`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub signed_in: Vec<Id>,
    /// When a person last handed the guest back. A step prepared at or before that moment is not pressed: what was
    /// seen before a person had the guest is no ground for an act after it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub handed_back_at: Option<Moment>,
}

/// The state of one step, in the stored form by name. No word of a page.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StepStateRow {
    /// The step's record.
    pub step: Id,
    /// The step is a press of a classed control (else an act of no class).
    pub press: bool,
    pub state: Name,
    /// The act and the number of the request the step left under, while its outcome is not told.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sent_under: Option<(Id, u32)>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub picture: Option<Picture>,
    pub at: Moment,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub settled_at: Option<Moment>,
    /// The driver took a picture as the step's evidence and it was not kept; the word of why: the refusal's own
    /// word (the port's, the large bytes'), `browser.driver_failed` for a picture the driver no longer gives,
    /// `browser.held_by_person` where a person holds the guest and nothing of the screen is kept. The outcome of
    /// the step does not depend on it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub picture_not_kept: Option<Name>,
    /// The step waits for the Owner's eye, and the word of why: `browser.receipt_of_another_act` where the answer
    /// told for the step carried the receipt of another act (or of none). Such a step is NOT closed: it stays
    /// unknown and keeps `sent_under`, so that an answer for its own act can still settle it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub flagged: Option<Name>,
    /// The act the step left under, kept for good (`sent_under` goes once the outcome is told): the id the driver
    /// writes on the step's receipt. The recorded trail hands on a typed text and a chosen option only for a step
    /// whose receipt names one of these. None for a press that is prepared and has not left.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub left_under: Option<Id>,
}

// NAMES[web-access]: the forms of `web.render.render`, spelt again from that pack's names page.
pub mod web {
    use core_pack_api::base::register::Name;
    use serde::{Deserialize, Serialize};

    #[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub struct RenderRequest {
        pub address: String,
        /// `scheme://host:port` every navigation must stay in.
        pub pinned_origin: Option<String>,
        pub max_bytes: u64,
    }

    #[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub struct Rendered {
        pub text: String,
        pub title: String,
        pub address: String,
        pub final_address: Option<String>,
        pub links: Vec<String>,
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub enum RenderFailure {
        Transport,
        Extraction,
        InvalidResponse,
        DestinationRefused,
        OtherSite,
    }

    #[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub enum RenderAnswer {
        Rendered(Rendered),
        Failed { failure: RenderFailure, word: Name },
    }
}

// NAMES[vault-views]: the input of `views.activity.add`, spelt again from that pack's names page.
pub mod views {
    use core_pack_api::base::fingerprint::Id;
    use core_pack_api::base::register::Name;
    use core_pack_api::rows::store::RowKey;
    use serde::{Deserialize, Serialize};

    #[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub struct ActivityAddArgs {
        pub about: RowKey,
        pub what: Name,
        pub event: Id,
        pub line: String,
        pub concerns: Vec<Id>,
    }
}

/// One piece of the work `browser.takeover.ask`: ids and a moment, no word of the reason.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AskToShow {
    pub seat: Id,
    /// The record that holds the reason.
    pub reason: Id,
    pub asked_at: Moment,
    pub concerns: Vec<Id>,
}

/// What the client and the driver of a guest exchange: JSON, in the old contract's field names.
pub mod driver {
    use crate::row::Row;
    use serde::{Deserialize, Serialize};

    /// The host name the driver of this machine's guests is reached under. The base host's row for it says how a
    /// request leaves (on this machine: the driver's own socket).
    pub const HOST: &str = "browser-driver.localhost";
    pub const PATH_OBSERVE: &str = "/observe";
    pub const PATH_ACT: &str = "/act";
    pub const PATH_PRESS: &str = "/press";
    pub const PATH_RECEIPT: &str = "/receipt";
    pub const PATH_RENDER: &str = "/render";
    pub const PATH_RECORDED: &str = "/recorded";
    pub const PATH_IMAGE: &str = "/image";
    pub const PATH_SCREENSHOT: &str = "/screenshot";
    /// The class an act of no class was judged at, as its request names it (`DriverAct::effect_class`).
    pub const CLASS_NONE: &str = "none";

    /// The page as rows (old `Observation`, the fields the client reads; a field it does not read is skipped).
    #[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub struct Observation {
        pub seq: u64,
        pub url: String,
        pub title: String,
        #[serde(default)]
        pub full: bool,
        #[serde(default)]
        pub rows: Vec<Row>,
        /// What the rows were read from (old `Observation::scope`): `page:` and the session, the tab and the
        /// documents they came from.
        #[serde(default)]
        pub scope: String,
        /// The guest's generation (the old manifest's): it changes when the guest was started again or restored.
        #[serde(default)]
        pub generation: u64,
        /// The cursor of the next page (old `ObservationPage::next`).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub next: Option<String>,
        /// The receipt of the effect that produced this observation (old `Observation::receipt`).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub receipt: Option<EffectReceipt>,
    }

    /// One effect's receipt (old `EffectReceipt`, the fields the client keeps).
    #[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub struct EffectReceipt {
        pub seq: u64,
        pub verb: String,
        pub url: String,
        pub title: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub target_name: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub effect_class: Option<String>,
        /// The id of the picture taken as the effect's evidence (old `screenshot`): the driver holds its PNG bytes
        /// and gives them by this id (old `BrowserDriver::image_bytes`).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub screenshot: Option<String>,
        /// The act's input was sent and what it came to is not known (old `ReceiptOutcome::Unknown`, FIX 10426):
        /// `unknown`. It is never sent again.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub outcome: Option<String>,
        /// The act this receipt is of, as the client named it in its request (`DriverAct::act`).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub act: Option<String>,
    }

    /// The body of an act or a press the client asks for: the old verb's name and its input in the old form
    /// (`OpenInput`, `ClickInput`, `TypeInput`, `SelectInput`, `ScrollInput`).
    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
    pub struct DriverAct {
        /// The seat, as the hexadecimal form of its id.
        pub seat: String,
        /// The id of the client's act. AN ACT ID IS CARRIED OUT AT MOST ONCE FOR A SEAT, FOR GOOD: the driver keeps
        /// it with the first outcome, across its own restarts, and a repeat of it answers that first outcome and
        /// does nothing on the page. The driver writes it on the receipt, and a look-up of a receipt by an act id
        /// answers the receipt of THAT act or a failure, never another act's.
        pub act: String,
        /// `open`, `click`, `type`, `select` or `scroll`.
        pub verb: String,
        pub input: serde_json::Value,
        /// THE CLASS THE CLIENT JUDGED THE ACT AT, on every request that names a row: one of the five classes or
        /// `browser.unknown` for a press, `none` ([`CLASS_NONE`]) for an act of no class. THE DRIVER REFUSES A
        /// CLICK OF THE CLASS `none` ON A CONTROL THAT IT SEES AS A SEND, A PUBLICATION, AN ACCOUNT, A DESTRUCTIVE
        /// OR A PAY CONTROL: it sends no input and answers `needs_press` (old `BrowserError::NeedsPress`). A class
        /// that is one of the five is written on the receipt (old `EffectReceipt::effect_class`); `none` is not.
        /// Absent only on a request that names no row (an address opened, the page scrolled).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub effect_class: Option<String>,
        /// Whether a picture is taken as the effect's evidence (`browser.step.picture`).
        #[serde(default)]
        pub screenshot: bool,
        /// EVERY ACT THAT NAMES A ROW CARRIES WHAT WAS SEEN OF IT: a press what it was admitted for, a click, a
        /// type, a select and a scroll to a row what the client's look showed. `input.ref` is that row's live
        /// handle, never a locator (a locator is resolved by the client, at its look). THE DRIVER COMPARES IT AT
        /// DISPATCH with the page as it is (old `press_or_hold`: the same role, name and locator under the same
        /// ref, on the same page, tab, document and generation, reaching the same counterparty) and on ANY change
        /// sends no input and answers `browser_stale_ref`. A request whose input names a row and that carries
        /// none, or another row's, is not made (`browser_stale_ref`).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub frozen: Option<Frozen>,
        /// A pay press carries the amount the Gate holds for it, in the currency of the quote its step froze.
        /// THE DRIVER READS THE CONTROL'S QUOTE AGAIN AT DISPATCH and presses only when it reads one, in this
        /// currency, of at most this amount; else it sends no input and answers `browser_quote_differs`. A press
        /// of the class `browser.pay` that carries none is not made.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub held: Option<crate::row::RowQuote>,
    }

    /// What an act or a press is about, as it was seen: the control, the page, the tab and the document (the
    /// observation's scope) and the guest's generation. For a press: what it was prepared and admitted for.
    #[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub struct Frozen {
        #[serde(rename = "ref")]
        pub target: String,
        pub locator: String,
        pub role: String,
        pub name: String,
        pub url: String,
        pub scope: String,
        pub generation: u64,
        /// Whom the press reaches (old `press_or_hold`'s audience, FIX 11907 and FIX 12395): the recipient a
        /// `mailto:` or `tel:` link's href names, else the origin of the page; empty where neither resolves (an
        /// act of no class only: such a press is refused before it is prepared). The driver resolves it again at
        /// dispatch, by the same rule, and compares.
        pub counterparty: String,
    }

    /// A screenshot the driver holds (old `ScreenshotOutput`, the fields the client reads): `image` names its bytes
    /// for a read of the image.
    #[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub struct Screenshot {
        pub image: String,
        pub media_type: String,
        pub width: u32,
        pub height: u32,
        pub bytes: u64,
    }

    /// The longest operand of a recorded step (a role, a locator, an option, a typed text), in bytes, and the most
    /// steps of one trail. Both are set high: they keep the process alive and are no policy. A trail past either
    /// is refused whole (`browser.too_large`).
    pub const OPERAND_BYTES_CEILING: usize = 16_384;
    pub const RECORDED_STEPS_AT_MOST: usize = 4_096;

    /// One step of the recorder's trail: the receipt of the effect and, beside its fields, the act's OPERANDS, from
    /// which a replay is drafted. Only the recorder's trail carries operands; the receipt of an act does not.
    /// A PERSON'S INPUT IS NEVER IN THE TRAIL (old `session/demonstration.rs`): THE RECORDER KEEPS THE CLIENT'S ACTS
    /// AND NOTHING A PERSON TYPES, CHOOSES OR CLICKS. A RECORDING ENDS AT A HAND-OVER TO A PERSON AND STARTS AGAIN
    /// ONLY AFTER THE RELEASE. The client does not lean on it: it hands on a typed text and a chosen option only
    /// for a step whose receipt names (`act`) one of the seat's own journalled acts, which it checked against the
    /// live row when it made them; for every other step it withholds both and says so (`withheld`).
    #[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub struct RecordedStep {
        #[serde(flatten)]
        pub receipt: EffectReceipt,
        /// The role of the control the act touched (`Row::role`); absent where the act named no row.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub target_role: Option<String>,
        /// The control's semantic locator (`Row::locator`): what a replay stores and resolves on the page then.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub target_locator: Option<String>,
        /// The option a select chose, of one of the seat's own acts only.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub option: Option<String>,
        /// The text a type typed, of one of the seat's own acts only, and ONLY where the field was neither masked
        /// nor a secret: the driver's recorder leaves it out of such a field, and the client leaves it out again
        /// wherever `target_secret` or `secret_typed` is set or the one classifier reads the text as a secret
        /// under the control's role and name.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub text: Option<String>,
        /// THE FIELD'S OWN SECRET MARK, as the recorder read the field before the act (`Row::secret` is some, or
        /// the field is protected): it is taken FIRST, before any label and whatever the text reads as (old
        /// `session/trail.rs`, `typed_secret_kind`).
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        pub target_secret: bool,
        /// A secret was typed: its text is never in the trail.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        pub secret_typed: bool,
        /// The step's receipt names none of the seat's own acts, and a text or an option the recorder kept for it
        /// was withheld. The driver never sets it.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        pub withheld: bool,
    }

    /// What the driver's recorder kept of a seat: the client's effects, oldest first, and never a person's input.
    /// The client reads the recorder's answer as this form and hands on these fields and no other.
    #[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
    pub struct RecordedTrail {
        #[serde(default)]
        pub steps: Vec<RecordedStep>,
    }

    /// A failure of the driver: one of the old stable codes (`BrowserError::code` in the old `lib.rs`) and a line.
    #[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub struct DriverFailure {
        pub code: String,
        #[serde(default)]
        pub message: String,
    }

    /// A page rendered with its scripts run, as the driver's read gives it.
    #[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub struct RenderedPage {
        pub url: String,
        pub title: String,
        pub text: String,
        #[serde(default)]
        pub links: Vec<String>,
        /// The address the page names as its own (its canonical address), where the driver read one. `url` is
        /// where the render landed, which the driver witnessed.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub canonical: Option<String>,
    }
}
