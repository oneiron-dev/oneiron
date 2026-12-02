//! The **delivery** pack: the rule of delivery (the pack design's chapter "delivery-policy"; the accepted page on
//! delivery windows, `#o3-window`). A send is already allowed when this pack meets it: the Grant covers it and the
//! ask, if any, was answered. One hook decides the one question left: does it go now, in a quieter form, later, or
//! not at all as a repeat; by the receiver's window, by repeats, and by the pace rows of the address that sends.
//!
//! It keeps no row and no count, never grants, and a send it holds can be let go by its sender.
//! Pure parts: [`ladder`] (now, quieter, later), [`repeat`] (the key of "the same thing"), [`pace`] (the rows of
//! `delivery.pace` over the deliveries read).

pub mod body;
mod declaration;
pub mod forms;
pub mod ladder;
pub mod pace;
pub mod repeat;

#[cfg(test)]
mod tests;

pub use body::DeliveryBody;
pub use declaration::{VERSION, declaration};

use core_pack_api::base::register::Name;

/// The pack's own name: every name it declares sits under it.
pub const PACK: Name = Name::new("delivery");

/// Its one verb, a read: what would happen to a send to this person from this address now.
pub const VERB_JUDGE: Name = Name::new("delivery.judge");

/// Its one hook: before a send verb of the packs that send.
pub const HOOK_BEFORE_SEND: Name = Name::new("delivery.before_send");

/// The send verbs the hook stands before, by name (the brief's G33: a selector by class is not built).
pub mod sends {
    use core_pack_api::base::register::Name;
    // NAMES[channels]: `channels.send`, from the channels pack's published names; that pack has not landed.
    pub const CHANNELS_SEND: Name = Name::new("channels.send");
    /// The mail pack's send verb (its NOTES.md, "The names others lean on").
    pub const MAIL_SEND: Name = Name::new("mail.message.send");
}

/// The rows a count is read from (the delivery rows of the packs that send). No count is kept (`CHOICE[deliv-2]`).
pub mod counted {
    use core_pack_api::base::register::Name;
    // NAMES[channels]: the kind `channels.delivery`, a plain table of that name.
    pub const CHANNELS_DELIVERY: Name = Name::new("channels.delivery");
    /// The mail pack's outgoing row (kind and table `mail.outgoing`).
    pub const MAIL_OUTGOING: Name = Name::new("mail.outgoing");
}

/// Its Setting keys. All five are NORMAL (the brief's ruling (a)): the pack reaches none of the four losses.
pub mod keys {
    use core_pack_api::base::register::Name;
    /// A person's windows: a List of Maps (a set: the core keeps its members in its own order), read as the union
    /// along the places (the core meets a key whose superset is stricter); the most restrictive member wins.
    pub const WINDOW: Name = Name::new("delivery.window");
    /// What a send that would interrupt inside a window becomes: `quiet_then_wait` (the default) or `wait`.
    pub const WINDOW_CLOSED: Name = Name::new("delivery.window.closed");
    /// Seconds inside which the same thing to the same person on the same channel is dropped; 0 is off.
    pub const REPEAT_COOLDOWN: Name = Name::new("delivery.repeat.cooldown");
    /// Pace rows: a List of Maps, each at most N sends in a period and a least gap, for an address or platform.
    pub const PACE: Name = Name::new("delivery.pace");
    /// What a send over a pace row does: `wait_then_warn` (the default).
    pub const PACE_OVER: Name = Name::new("delivery.pace.over");
}

/// The words a receipt's note ends in (the hook's `AddNote`, `Skip` and `Ask` carry one, then the key that caused it).
pub mod notes {
    use core_pack_api::base::register::Name;
    /// Held to the window's edge: the note names the edge and the key.
    pub const HELD_UNTIL: Name = Name::new("delivery.held_until");
    /// Sent in the platform's quiet form.
    pub const DEGRADED: Name = Name::new("delivery.degraded");
    /// Dropped as a repeat inside the cooldown.
    pub const SUPPRESSED_REPEAT: Name = Name::new("delivery.suppressed_repeat");
    /// Over a pace row: waits for the next period; the sender may send it anyway.
    pub const PACED: Name = Name::new("delivery.paced");

    pub const ALL: &[Name] = &[HELD_UNTIL, DEGRADED, SUPPRESSED_REPEAT, PACED];
}

/// The words that say why a member of `delivery.window` does not read (`delivery.judge` names each such member).
pub mod member_words {
    use core_pack_api::base::register::Name;
    /// `from` or `to` is not a minute of the day (0 to 1439).
    pub const MINUTE_OUT_OF_RANGE: Name = Name::new("delivery.window_member.minute_out_of_range");
    /// `from` equals `to`: the span holds no minute.
    pub const EMPTY_SPAN: Name = Name::new("delivery.window_member.empty_span");
    /// A state that is not one of `busy`, `focus`, `driving`, `asleep`.
    pub const UNKNOWN_STATE: Name = Name::new("delivery.window_member.unknown_state");
    /// Any other fault: not a Map, a field of another form, one of `from` and `to` alone, neither a span nor a
    /// state.
    pub const UNREADABLE: Name = Name::new("delivery.window_member.unreadable");
    /// The span reads and its zone resolves to no minute (a zone's name with no `offset`): the member HOLDS an
    /// interrupt, with no known end, and is named.
    pub const ZONE_NOT_RESOLVED: Name = Name::new("delivery.window_member.zone_not_resolved");

    pub const ALL: &[Name] = &[MINUTE_OUT_OF_RANGE, EMPTY_SPAN, UNKNOWN_STATE, UNREADABLE, ZONE_NOT_RESOLVED];
}

/// The words a refusal of this pack can end in.
pub mod words {
    use core_pack_api::base::register::Name;
    /// The input's arguments do not decode as the verb's input form.
    pub const INPUT_UNREADABLE: Name = Name::new("delivery.input_unreadable");
    /// The body was called with a name that is not one of its verbs or hooks.
    pub const NO_SUCH_ENTRY: Name = Name::new("delivery.no_such_entry");
    /// `delivery.judge` about another person: their window is not readable by this pack yet (need G182).
    pub const WINDOW_NOT_READABLE: Name = Name::new("delivery.window_not_readable");

    pub const ALL: &[Name] = &[INPUT_UNREADABLE, NO_SUCH_ENTRY, WINDOW_NOT_READABLE];
}

/// The compiled body a host adds beside [`declaration`].
pub fn body() -> DeliveryBody {
    DeliveryBody
}
