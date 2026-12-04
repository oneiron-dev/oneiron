//! The forms of the three kinds, as their writers write them into Memory's generic rows. A claim of Memory's holds
//! one text value; a record holds a text and a map of fields (`RecordBody { text, fields, .. }`). This file names
//! what goes where, and what each writer owes so that an erase reaches what it wrote (NAMES.md says the same).
//!
//! THE WRITERS AND WHAT THEY NAME IN `written_from` (an erase follows the sources):
//! - `ads.creative`: subject = the artifact's entity id (`RowKey::by_id(TABLE_ENTITY, id)` of `artifacts`), so the
//!   claim's key starts with the artifact's and goes with its erase; `written_from` = `[the artifact's row key]`.
//!   A move of state is a newer claim that supersedes the last; the first is never changed. A plain delete of the
//!   artifact through the core's verb is refused while such a claim stands (a pack's claim is that pack's to take
//!   out); an erase reaches it.
//! - `ads.result`: `written_from` = `[the artifact's row key, the creative claim's key]`: an erase of either takes it.
//!   Its writer is meant to be the platform's connector, but nothing guards that today: whoever holds Memory's write
//!   at the place can put one (ADS-RESULT-WRITER). The comparison leaves out a result whose stored writer is `Human`
//!   or `Agent`; among the others today's store cannot tell the platform's connector from another pack or a
//!   machine: that guard is the core's writer admission for a kind (G139), and until it lands a result is believed
//!   no further than its writer's class goes.
//! - `ads.reference`: `written_from` = `[the picture's artifact row key]`: an erase of the picture takes the
//!   reference; an erase of the reference by hand takes the reference alone.

/// The predicate of every `ads.creative` claim: the kind's own name.
pub const CREATIVE_PREDICATE: &str = "ads.creative";

/// The state of a creative. Draft: an agent or a person wrote it from a brief. Approved: a person approved it
/// (`approved` is believed only from a claim a person wrote: CHOICE ADS-5 in definitions/kinds.md). Running: the platform's connector
/// published it. Stopped: a person stopped it, or its flight ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum CreativeState {
    Draft,
    Approved,
    Running,
    Stopped,
}

impl CreativeState {
    pub const ALL: [CreativeState; 4] = [CreativeState::Draft, CreativeState::Approved, CreativeState::Running, CreativeState::Stopped];

    /// The word written in the claim's value.
    pub fn word(self) -> &'static str {
        match self {
            CreativeState::Draft => "draft",
            CreativeState::Approved => "approved",
            CreativeState::Running => "running",
            CreativeState::Stopped => "stopped",
        }
    }

    pub fn of_word(word: &str) -> Option<CreativeState> {
        CreativeState::ALL.into_iter().find(|s| s.word() == word)
    }
}

/// The value of an `ads.creative` claim. Its text form is four lines in this order, each `<field>: <value>`:
/// `state`, `platform`, `brief`, `hook`. `brief` is the hex id (`Id::to_hex`) of the brief it came from (the note of
/// `offer`'s brief), or empty; `hook` is the last field and runs to the end of the value. Made only by
/// [`Creative::new`], which refuses what [`Creative::of_value`] would read as nothing: no writer stores an unreadable
/// creative.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Creative {
    state: CreativeState,
    platform: String,
    brief: String,
    hook: String,
}

/// The field names of the claim's value, in the order of its text form.
pub mod creative_fields {
    pub const STATE: &str = "state";
    pub const PLATFORM: &str = "platform";
    pub const BRIEF: &str = "brief";
    pub const HOOK: &str = "hook";
    pub const ALL: [&str; 4] = [STATE, PLATFORM, BRIEF, HOOK];
}

impl Creative {
    /// A creative, or `None` when its value would not read back: a platform empty or of two lines (as its connector
    /// names itself, `meta`, `tiktok`), a brief neither empty nor 64 lower-case hex digits. The hook is any text.
    pub fn new(state: CreativeState, platform: &str, brief: &str, hook: &str) -> Option<Creative> {
        let hex_id = brief.is_empty() || (brief.len() == 64 && brief.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)));
        (!platform.is_empty() && !platform.contains('\n') && hex_id).then(|| Creative { state, platform: platform.into(), brief: brief.into(), hook: hook.into() })
    }

    pub fn state(&self) -> CreativeState {
        self.state
    }

    /// The platform it is for, as its connector names itself.
    pub fn platform(&self) -> &str {
        &self.platform
    }

    /// The hex id of the brief it came from, or empty.
    pub fn brief(&self) -> &str {
        &self.brief
    }

    /// The opening line.
    pub fn hook(&self) -> &str {
        &self.hook
    }

    /// The claim's value as written.
    pub fn to_value(&self) -> String {
        use creative_fields::*;
        format!("{STATE}: {}\n{PLATFORM}: {}\n{BRIEF}: {}\n{HOOK}: {}", self.state.word(), self.platform, self.brief, self.hook)
    }

    /// The claim's value read back; `None` for a value not in the form (a field missing, out of order, a state not
    /// one of the four) or one [`Creative::new`] refuses.
    pub fn of_value(value: &str) -> Option<Creative> {
        use creative_fields::*;
        let mut lines = value.splitn(4, '\n');
        let mut field = |name: &str| lines.next()?.strip_prefix(name)?.strip_prefix(": ");
        let state = CreativeState::of_word(field(STATE)?)?;
        let (platform, brief) = (field(PLATFORM)?, field(BRIEF)?);
        Creative::new(state, platform, brief, field(HOOK)?)
    }
}

/// The fields of an `ads.result` record (`RecordBody::fields`; its `text` is empty). Every field is written; a
/// number is a whole decimal (`spend` in the currency's minor unit), never a fraction.
pub mod result_fields {
    /// The platform the numbers were counted on, as its connector names itself.
    pub const PLATFORM: &str = "platform";
    /// The day counted, `YYYY-MM-DD`, in `zone`.
    pub const DATE: &str = "date";
    /// The event counted as a result, as the platform names it.
    pub const EVENT: &str = "event";
    /// The window after a click or a view in which an event is counted, as the platform names it.
    pub const WINDOW: &str = "window";
    /// What an event is counted on: `click` or `view`.
    pub const COUNTED_ON: &str = "counted_on";
    /// The currency of `spend`, ISO 4217.
    pub const CURRENCY: &str = "currency";
    /// The time zone the day is counted in, as IANA names it.
    pub const ZONE: &str = "zone";
    pub const SPEND: &str = "spend";
    pub const IMPRESSIONS: &str = "impressions";
    pub const CLICKS: &str = "clicks";
    pub const EVENTS: &str = "events";
    /// The five definitions the numbers were counted under (ADS-I1).
    pub const DEFINITIONS: [&str; 5] = [EVENT, WINDOW, COUNTED_ON, CURRENCY, ZONE];
    /// The four numbers.
    pub const NUMBERS: [&str; 4] = [SPEND, IMPRESSIONS, CLICKS, EVENTS];
    /// Every field, in the order written here.
    pub const ALL: [&str; 11] = [PLATFORM, DATE, EVENT, WINDOW, COUNTED_ON, CURRENCY, ZONE, SPEND, IMPRESSIONS, CLICKS, EVENTS];
}
