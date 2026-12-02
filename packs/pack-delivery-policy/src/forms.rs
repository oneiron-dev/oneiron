//! The forms of the pack: the read verb's input and answer (postcard, fields in the order written), and the field
//! names of the members of its two List keys (Setting `Value::Map`s).

use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::scope::Moment;
use serde::{Deserialize, Serialize};

/// The form names a verb declaration carries.
pub mod names {
    use core_pack_api::base::register::Name;
    pub const JUDGE_ARGS: Name = Name::new("delivery.form.judge_args");
    pub const JUDGED: Name = Name::new("delivery.form.judged");
}

/// `delivery.judge`'s input: one send as it would be made now.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct JudgeArgs {
    /// The person of the vault the send would reach.
    pub receiver: Id,
    /// The platform pack's name (`mail` for mail).
    pub platform: Name,
    /// The address that would send (the identity's address at the platform); empty when none is named. NOT READ YET:
    /// the pace rows and the repeat key read it once the hook's half is built.
    pub from: String,
    /// The word of the send at the platform (`message`, `connect`, ...). NOT READ YET, as `from`.
    pub word: String,
    /// True when the send would interrupt (a buzz, a ring); false for an ambient send.
    pub interrupts: bool,
    /// True when the platform carries a quiet form of this word.
    pub quiet_form: bool,
    /// True when the sender picks the moment themselves (DELIV-I4): judged as an interrupt, so that the row that
    /// would hold it is named, and not held.
    pub picked_by_sender: bool,
}

/// How a judged send would end.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum JudgeEnd {
    /// It goes now, as it is.
    Now,
    /// It goes now in the platform's quiet form (`delivery.degraded`).
    Degraded,
    /// It waits for the window's edge (`delivery.held_until`).
    HeldUntil,
    /// It repeats the same thing inside the cooldown and is dropped (`delivery.suppressed_repeat`). NOT ANSWERED YET:
    /// `delivery.judge` reads no earlier delivery (the hook's half).
    SuppressedRepeat,
    /// It is over a pace row and waits for the next period (`delivery.paced`); the sender may send it anyway. NOT
    /// ANSWERED YET, as `SuppressedRepeat`.
    Paced,
}

/// How long a send about another person would wait, as a band: the asker learns no time of that person's window.
/// NOT ANSWERED YET: another person's window is not readable (G182); `delivery.judge` refuses.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum WaitBand {
    WithinAnHour,
    WithinSixHours,
    WithinADay,
    Longer,
    /// No end is known (a state holds it).
    NoKnownEnd,
}

/// `delivery.judge`'s answer.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Judged {
    /// Asked about oneself: the end, the key of the row that caused it, the moment it ends, and every member of the
    /// key's list that did not read (it restricts nothing).
    Own { end: JudgeEnd, key: Option<Name>, until: Option<Moment>, unread: Vec<Unread> },
    /// Asked about another person: the end and the key, the wait as a band only. NOT ANSWERED YET (G182).
    Banded { end: JudgeEnd, key: Option<Name>, band: Option<WaitBand> },
}

/// A member of `delivery.window` that does not read, or whose zone resolves to no minute: the member's own `from`,
/// `to` and `reason` as written (each `None` when absent or of another form), so that its writer finds it in the
/// vault's list or their own, and the word that says why (`delivery.window_member.*`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Unread {
    pub from: Option<i64>,
    pub to: Option<i64>,
    pub reason: Option<String>,
    pub word: Name,
}

impl Unread {
    /// The member `item` named by its own fields, with `word`.
    pub fn of(item: &Value, word: Name) -> Unread {
        let field = |key: &str| match item {
            Value::Map(map) => map.get(key),
            _ => None,
        };
        let int = |key: &str| match field(key) {
            Some(Value::Int(n)) => Some(*n),
            _ => None,
        };
        let reason = match field(window_fields::REASON) {
            Some(Value::Text(t)) => Some(t.clone()),
            _ => None,
        };
        Unread { from: int(window_fields::FROM), to: int(window_fields::TO), reason, word }
    }
}

/// The field names of one member of `delivery.window` (a `Value::Map`).
/// `from`, `to`: Int, minutes of the day 0 to 1439 in the person's zone, `from != to`; `to < from` wraps over midnight.
/// Both absent: the member holds while one of its states is active, with no known end.
/// `zone`: Text, a fixed offset (`+09:00`, `-05:30`) or `UTC`, read as it is; absent: `UTC`. Another text is a zone's name
/// (`Asia/Tokyo`): its own offsets are not walked yet (DELIV-N3); it is read at `offset`, with the window's nominal end,
/// and without `offset` it resolves to no minute: the span then holds an interrupt with no known end (the old door's
/// rule) and `delivery.judge` names the member. `offset`: Int, minutes east of UTC, -840 to 840, the zone's offset
/// when the member was written; read only for a name. `states`: List of Text, any of
/// `busy`, `focus`, `driving`, `asleep`; empty: by the clock alone. `platform`: Text, optional: the member holds
/// only sends on that platform. `stated`: Bool, default true; false: an inferred row. `reason`: Text, optional.
pub mod window_fields {
    pub const FROM: &str = "from";
    pub const TO: &str = "to";
    pub const ZONE: &str = "zone";
    pub const OFFSET: &str = "offset";
    pub const STATES: &str = "states";
    pub const PLATFORM: &str = "platform";
    pub const STATED: &str = "stated";
    pub const REASON: &str = "reason";
    /// The four states a member may hold for.
    pub const STATE_NAMES: &[&str] = &["busy", "focus", "driving", "asleep"];
}

/// The field names of one row of `delivery.pace` (a `Value::Map`).
/// `platform`: Text, the platform pack's name (required). `address`: Text, optional: one sending address at that
/// platform; absent: every address. `standing`: Text, optional: the standing of the address as `channel-identity`
/// keeps it; absent: any standing. `word`: Text, optional: the word of the send; absent: every word.
/// `sends`: Int >= 1, the most sends in the period. `period`: Int >= 1, seconds. `gap`: Int >= 0, the least seconds
/// between two sends; 0: none. `reason`: Text, one plain line (whose term, and why).
pub mod pace_fields {
    pub const PLATFORM: &str = "platform";
    pub const ADDRESS: &str = "address";
    pub const STANDING: &str = "standing";
    pub const WORD: &str = "word";
    pub const SENDS: &str = "sends";
    pub const PERIOD: &str = "period";
    pub const GAP: &str = "gap";
    pub const REASON: &str = "reason";
}

/// The two values of `delivery.window.closed`.
pub mod window_closed {
    /// The quiet form where the platform has one, else wait for the window's edge (the default).
    pub const QUIET_THEN_WAIT: &str = "quiet_then_wait";
    /// Wait for the window's edge, also where a quiet form exists.
    pub const WAIT: &str = "wait";
}

/// The one value of `delivery.pace.over`: wait for the next period; the sender may send anyway after the warning.
pub const PACE_OVER_WAIT_THEN_WARN: &str = "wait_then_warn";
