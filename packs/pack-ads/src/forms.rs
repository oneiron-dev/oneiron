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
//! - `ads.reference`: `written_from` = `[the picture's artifact row key]`: an erase of the picture takes the
//!   reference; an erase of the reference by hand takes the reference alone.

use std::collections::BTreeMap;

/// The predicate of every `ads.creative` claim: the kind's own name.
pub const CREATIVE_PREDICATE: &str = "ads.creative";

/// The state of a creative. Draft: an agent or a person wrote it from a brief. Approved: a person approved it
/// (only a person's claim says approved: [`Creative::state_is_believed_from`]). Running: the platform's connector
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
/// `offer`'s brief), or empty; `hook` is the last field and runs to the end of the value.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Creative {
    pub state: CreativeState,
    /// The platform it is for, as its connector names itself (`meta`, `tiktok`): one line, not empty.
    pub platform: String,
    /// The hex id of the brief it came from, or empty.
    pub brief: String,
    /// The opening line of the creative.
    pub hook: String,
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
    /// The claim's value as written.
    pub fn to_value(&self) -> String {
        use creative_fields::*;
        format!("{STATE}: {}\n{PLATFORM}: {}\n{BRIEF}: {}\n{HOOK}: {}", self.state.word(), self.platform, self.brief, self.hook)
    }

    /// The claim's value read back; `None` for a value not in the form (a field missing, out of order, a state not
    /// one of the four, a platform empty or of two lines, a brief that is no hex id).
    pub fn of_value(value: &str) -> Option<Creative> {
        use creative_fields::*;
        let mut lines = value.splitn(4, '\n');
        let mut field = |name: &str| lines.next()?.strip_prefix(name)?.strip_prefix(": ");
        let state = CreativeState::of_word(field(STATE)?)?;
        let platform = field(PLATFORM)?.to_string();
        let brief = field(BRIEF)?.to_string();
        let hook = field(HOOK)?.to_string();
        let hex_id = brief.is_empty() || (brief.len() == 64 && brief.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)));
        (!platform.is_empty() && hex_id).then_some(Creative { state, platform, brief, hook })
    }

    /// `// CHOICE[ADS-5]` The rule a reader of a creative's state keeps (data is not proof): the state `approved` is
    /// believed only from a claim a PERSON wrote; every other state from any writer the core admitted.
    /// `written_by_a_person` is the claim's `Writer` class as Memory stored it from the Gate's proof, never a word of
    /// the value. (The design's other reading, Memory's accept of a draft, is the same rule kept by Memory.)
    pub fn state_is_believed_from(&self, written_by_a_person: bool) -> bool {
        self.state != CreativeState::Approved || written_by_a_person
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

/// The fields of an `ads.reference` record (`RecordBody::fields`; its `text` is what makes it an example, in the
/// words of whoever kept it). `// CHOICE[ADS-4]` no number about how the ad performed: no field of
/// [`result_fields::NUMBERS`] is one of these.
pub mod reference_fields {
    /// The public address of the ad.
    pub const ADDRESS: &str = "address";
    /// The platform it ran on.
    pub const PLATFORM: &str = "platform";
    /// The day it was kept, `YYYY-MM-DD`.
    pub const KEPT_ON: &str = "kept_on";
    pub const ALL: [&str; 3] = [ADDRESS, PLATFORM, KEPT_ON];
}

/// The definitions one result's numbers were counted under (ADS-I1): two results may be added up only when every
/// one of these matches.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Definitions(pub [String; 5]);

impl Definitions {
    /// The definitions of one result's fields; `None` when one is missing or empty (a result without its
    /// definitions is added to nothing: two empty currencies are not one currency).
    pub fn of(fields: &BTreeMap<String, String>) -> Option<Definitions> {
        let mut out: [String; 5] = Default::default();
        for (slot, name) in out.iter_mut().zip(result_fields::DEFINITIONS) {
            *slot = fields.get(name).filter(|v| !v.is_empty())?.clone();
        }
        Some(Definitions(out))
    }
}

/// ADS-I1, the rule the later read `ads.compare` keeps and the skill `ads-comparison` states: a total over results
/// is allowed only when each result carries its definitions and every definition matches across all of them. A
/// result missing one forbids the total; so does one definition that differs, whatever the platforms.
pub fn total_allowed(results: &[BTreeMap<String, String>]) -> bool {
    let mut defs = results.iter().map(Definitions::of);
    match defs.next() {
        Some(Some(first)) => defs.all(|d| d.as_ref() == Some(&first)),
        _ => false,
    }
}
