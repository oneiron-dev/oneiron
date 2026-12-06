//! The **egress** pack: where content and acts leave the vault, it judges the owner's own rules, each put as the owner
//! wrote it, and turns the verdict into one of a few outcomes: pass, warn, write again, route to help, stop, or hold
//! for a person. It ships no rule; with no rule in force nothing runs. A verdict only narrows: it grants nothing,
//! changes no text, and does not stand in for the Gate's own checks of the route and the audience.
//!
//! - the hook [`hooks::BEFORE_SEND`] stands before the sending verbs ([`SENDS_JUDGED`]);
//! - the verb [`verbs::JUDGE`] answers the verdict for a text a pack shows and does not send (`voice`, each spoken
//!   clause), and writes [`kinds::HELP`] for a verdict that routes to help;
//! - the pure verdict is [`verdict::judge`]: the owner's patterns first, the scorer only when a rule needs it, the
//!   strictest outcome stands, a rule that could not be judged reads as not judged and never as passed.
//!
//! The forms are in [`forms`]; the Setting values the owner writes are read in [`rules`].

mod body;
mod declaration;
pub mod forms;
pub mod rules;
pub mod verdict;

#[cfg(test)]
mod tests;

pub use body::{EgressBody, body};
pub use declaration::{VERSION, declaration};

use core_pack_api::base::register::Name;

/// The pack's own name: every name it declares sits under it.
pub const PACK: Name = Name::new("egress");

/// Its one kind of row.
pub mod kinds {
    use core_pack_api::base::register::Name;
    /// One row per verdict that routes to help: the judged act's id, the rule's name, the tier, the person concerned.
    /// No text. Heard by `trusted-contact` and `companion-care`. The kind's name is also its table's name.
    pub const HELP: Name = Name::new("egress.help");
}

/// Its verbs. Each is also the power a caller's Grant must name.
pub mod verbs {
    use core_pack_api::base::register::Name;
    /// The verdict for a text the caller shows and does not send through a verb.
    pub const JUDGE: Name = Name::new("egress.judge");
    /// The one read of `egress.help`: the rows as stored (the tier, the person concerned, the judged act; no word of the
    /// message), cut to the call's place. In no role preset: the power is the Owner's until he gives it.
    pub const HELP_READ: Name = Name::new("egress.help.read");
}

/// The one effect its verb reaches: rows of `egress.help` are written. Unguarded.
pub const EFFECT_HELP_ROWS: Name = Name::new("egress.help_rows");

/// Its hooks.
pub mod hooks {
    use core_pack_api::base::register::Name;
    /// Before each sending verb of [`crate::SENDS_JUDGED`]: an entry that keeps the send back is a skip that names it and its key.
    pub const BEFORE_SEND: Name = Name::new("egress.before_send");
}

/// Its Setting keys.
pub mod keys {
    use core_pack_api::base::register::Name;
    /// RISKY. The switch of the guard: false, no rule is judged.
    pub const ON: Name = Name::new("egress.on");
    /// RISKY. The owner's rules, each put as he wrote it ([`crate::rules::Rule`]).
    pub const RULES: Name = Name::new("egress.rules");
    /// RISKY. The owner's patterns, tried before any rule is put to the scorer ([`crate::rules::Pattern`]).
    pub const PATTERNS: Name = Name::new("egress.patterns");
    /// RISKY. The classes of verb the hook stands before; an empty list is the guard switched off.
    pub const REACH: Name = Name::new("egress.reach");
    /// The longest name a rule or a pattern may have, in bytes (old `POLICY_PATTERN_ID_MAX_LEN`, 64).
    pub const NAME_MAX_BYTES: Name = Name::new("egress.name_max_bytes");
    /// The longest expression a pattern may have, in bytes (old `POLICY_PATTERN_MAX_LEN`, 512).
    pub const PATTERN_MAX_BYTES: Name = Name::new("egress.pattern_max_bytes");
}

/// The words a verdict ends in (the outcome of [`verbs::JUDGE`] and the hook's note or reason), and its refusals.
pub mod words {
    use core_pack_api::base::register::Name;
    /// No rule fired.
    pub const PASSED: Name = Name::new("egress.passed");
    /// A rule warns: delivered, with the word.
    pub const WARNED: Name = Name::new("egress.warned");
    /// A rule asks for the text to be written again: not delivered.
    pub const WRITE_AGAIN: Name = Name::new("egress.write_again");
    /// A rule routes to help: not delivered; `egress.help` names the tier.
    pub const ROUTE_TO_HELP: Name = Name::new("egress.route_to_help");
    /// A rule stops it: not delivered.
    pub const STOPPED: Name = Name::new("egress.stopped");
    /// A rule holds it for a person.
    pub const HELD: Name = Name::new("egress.held");
    /// A rule in force could not be judged: delivered (or held where its rule says hold), never read as passed.
    pub const NOT_JUDGED: Name = Name::new("egress.not_judged");
    /// Refusal: an entry of `egress.rules` or `egress.patterns` does not read as a rule; the key is named.
    pub const RULE_UNREADABLE: Name = Name::new("egress.rule_unreadable");
    /// Refusal: the text is over the ceiling the pack reads ([`crate::verdict::TEXT_CEILING_BYTES`]).
    pub const TEXT_TOO_LONG: Name = Name::new("egress.text_too_long");
    /// Refusal: the body has no verb or hook of that name, or a hook was handed a point it does not stand at.
    pub const NO_SUCH_ENTRY: Name = Name::new("egress.no_such_entry");
    /// Refusal: the act of the pack's own verb was handed no key of the pack, so no rule was read; never "no rule".
    pub const RULES_NOT_HANDED: Name = Name::new("egress.rules_not_handed");
    /// Refusal: a rule routes to help and the input names no row the text comes from (`about`).
    pub const SOURCE_REQUIRED: Name = Name::new("egress.source_required");
    /// Refusal: a rule routes to help and the act is for a holder that is not a person (nor an agent).
    pub const NO_PERSON_CONCERNED: Name = Name::new("egress.no_person_concerned");
    /// The words a verdict ends in.
    pub const OUTCOMES: &[Name] = &[PASSED, WARNED, WRITE_AGAIN, ROUTE_TO_HELP, STOPPED, HELD, NOT_JUDGED];
    /// The words a refusal of this pack ends in.
    pub const REFUSALS: &[Name] = &[RULE_UNREADABLE, TEXT_TOO_LONG, NO_SUCH_ENTRY, RULES_NOT_HANDED, SOURCE_REQUIRED, NO_PERSON_CONCERNED];
}

/// The sending verbs the hook stands before, each with the class its own pack declares for it.
// CHOICE[reach-by-name]: until G33 a hook selects verbs by name and not by class; the class of each is read from the
// names its pack published (`mail.message.send`: the mail pack's NOTES.md; `channels.send`: the names of `channels`).
// NAMES[channels]: `channels.send` is built against its published names; that pack has not landed.
pub const SENDS_JUDGED: &[(Name, Name)] = &[
    (Name::new("mail.message.send"), core_pack_api::decls::checkin::classes::OUTBOUND_SEND),
    (Name::new("channels.send"), core_pack_api::decls::checkin::classes::OUTBOUND_SEND),
];
