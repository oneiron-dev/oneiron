//! The **compliance** pack: rows of outreach law, and the judgement of a send against them before it leaves.
//! Which rows bind is decided by the receiver's place (a tree of law: `EU`, `EU/DE`) and the channel. The rules are
//! data (the kind [`kinds::RULE`]); no law is written in code. The pack sends nothing, and its pass is no approval:
//! it replaces neither the sender's Grant, nor the stop, nor Check-in.
//!
//! - The evaluator ([`judge`]) is a pure function over the rows in force and the facts handed in.
//! - The direction test of a change ([`direction`]) says, field by field, whether a change of the rows tightens,
//!   refreshes or loosens them; only the first two pass `compliance.rules.tighten`.
//! - The rows' validation and the shipped seed ([`seed`]).
//! - Three claims on a person's entity: [`kinds::GOVERNED`], [`kinds::BASIS`], [`kinds::PLACE`].
//! - One hook before the send verbs of `mail` and `channels` ([`HOOK_BEFORE_SEND`]).
// CHOICE[COMP-Q1]: answer A built, a pack of its own; under B this crate's modules move into `pack-crm` unchanged.

mod body;
mod declaration;
pub mod direction;
pub mod forms;
pub mod judge;
pub mod seed;

#[cfg(test)]
mod tests;

pub use body::ComplianceBody;
pub use declaration::{VERSION, declaration};

use core_pack_api::base::register::Name;

/// The pack's own name: every name it declares sits under it.
pub const PACK: Name = Name::new("compliance");

/// Its kinds of row.
pub mod kinds {
    use core_pack_api::base::register::Name;
    /// The WORDS of one row of outreach law, a Record of Memory's: its text is the requirement, the penalty note
    /// and the source's citation, found by the core's search and reached by an erase; its field
    /// `forms::FIELD_WORDS` holds them as `forms::RuleWords` (JSON). A change or a verification is a new record
    /// that names the one it replaces as its source. A record decides no send.
    pub const RULE: Name = Name::new("compliance.rule");
    /// The row in force of one identity (place of law, channel, kind) at a place, in the pack's own table, which
    /// only the pack's verbs write: every field the judge reads and the id of the record of its words
    /// (`forms::RuleInForce`; tokens, states, numbers and moments, no free text).
    pub const RULE_IN_FORCE: Name = Name::new("compliance.rule_in_force");
    pub const TABLE_RULE_IN_FORCE: Name = Name::new("compliance.rule_in_force");
    /// A claim on a person's entity: this person is being worked, by which pack, since when
    /// (`forms::GovernedValue` as the claim's value).
    pub const GOVERNED: Name = Name::new("compliance.governed");
    /// A claim on a person's entity: the lawful-basis facts for one channel, with its evidence rows as sources
    /// (`forms::BasisValue`).
    pub const BASIS: Name = Name::new("compliance.basis");
    /// A claim on a person's entity: the place of law observed, with how sure (`forms::PlaceValue`).
    pub const PLACE: Name = Name::new("compliance.place");
}

/// Its verbs. Each is also the power a caller's Grant must name.
pub mod verbs {
    use core_pack_api::base::register::Name;
    /// Read: the verdict for given receivers, channel and sender facts, and each row that decided it.
    pub const JUDGE: Name = Name::new("compliance.judge");
    /// Read: the rows in force at the call's place (its own rows and those of every wider place), and which of
    /// them have words that do not show to the reader.
    pub const RULES_READ: Name = Name::new("compliance.rules.read");
    /// Read: which places and channels the rows cover, the stale rows, and the warning to check.
    pub const COVERAGE: Name = Name::new("compliance.coverage");
    /// Write: put rows that tighten or refresh the rows in force; refused `compliance.not_tighter` otherwise.
    pub const RULES_TIGHTEN: Name = Name::new("compliance.rules.tighten");
    /// Write: put rows that may loosen the rows in force; an Owner is asked (its class).
    pub const RULES_LOOSEN: Name = Name::new("compliance.rules.loosen");
    /// Write: a person says they checked rows against their source on a date.
    pub const RULES_VERIFY: Name = Name::new("compliance.rules.verify");
    /// Write: state that a person is worked by a pack (a claim of kind `compliance.governed`): one standing mark
    /// for each person and worker; a person is governed while any stands.
    pub const GOVERNED_MARK: Name = Name::new("compliance.governed.mark");
    /// Write: state that a pack no longer works a person.
    pub const GOVERNED_UNMARK: Name = Name::new("compliance.governed.unmark");
    /// Write: state the lawful-basis facts of a person for one channel, from its evidence rows. Its undo
    /// (`memory.withdraw_claim`) closes the new claim and does not bring back a standing claim this put withdrew.
    pub const BASIS_PUT: Name = Name::new("compliance.basis.put");
    /// Write: state the place of law observed for a person.
    pub const PLACE_OBSERVE: Name = Name::new("compliance.place.observe");
}

/// Its Setting keys. None is risky: the pack reaches none of the four losses (brief, ruling a).
pub mod keys {
    use core_pack_api::base::register::Name;
    /// Text, default `EU/DE`: the place whose rows judge a receiver of unknown place (judged, not refused).
    pub const STRICT_PLACE: Name = Name::new("compliance.strict_place");
    /// Int, default 700, per mille: below it an observed place counts as unknown.
    pub const PLACE_FLOOR: Name = Name::new("compliance.place.floor");
    /// Int, default 31536000 (one year): a row not verified within it makes the hook ask; it does not refuse.
    pub const VERIFIED_MAX_AGE_SECS: Name = Name::new("compliance.verified_max_age_secs");
    /// Int, default 3000: complaints for each million sends above which the hook asks. A mail provider's
    /// threshold, kept as a default with that reason; `crm` reads it.
    pub const COMPLAINT_PAUSE_PPM: Name = Name::new("compliance.complaint_pause_ppm");
    /// Bool, default on: a basis resting on "no recorded objection" may pass where a row allows it; off, a governed
    /// send asks until the person has a recorded opt-in.
    pub const CONTACT_WITHOUT_RECORDED_OBJECTION: Name = Name::new("compliance.contact_without_recorded_objection");
}

/// The hook before every governed send.
pub const HOOK_BEFORE_SEND: Name = Name::new("compliance.before_send");

/// The send verbs the hook stands before, by name until the core binds a hook to a class of verbs (G33).
pub mod sends {
    use core_pack_api::base::register::Name;
    /// `mail`'s send verb, as `packs/pack-mail/NOTES.md` names it; its recipients are in the frame.
    pub const MAIL_SEND: Name = Name::new("mail.message.send");
    // NAMES[channels]: `channels` has published no names yet; its brief, section 2, names its send verb so.
    pub const CHANNELS_SEND: Name = Name::new("channels.send");
}

/// The one effect its writes reach: the pack's rows and claims change. Unguarded.
pub const EFFECT_ROWS: Name = Name::new("compliance.rows");

/// The words its refusals end in, and its receipts.
pub mod words {
    use core_pack_api::base::register::Name;
    /// A change through `compliance.rules.tighten` that is neither a tightening nor a refresh; the verb that lets
    /// it through is `compliance.rules.loosen`.
    pub const NOT_TIGHTER: Name = Name::new("compliance.not_tighter");
    /// The input's arguments do not decode as the verb's input form.
    pub const INPUT_UNREADABLE: Name = Name::new("compliance.input_unreadable");
    /// A row (or the rows in force with it) cannot be applied the same way every time; the reason names the defect.
    pub const ROWS_INVALID: Name = Name::new("compliance.rows_invalid");
    /// A verified date after the act's moment.
    pub const VERIFIED_IN_FUTURE: Name = Name::new("compliance.verified_in_future");
    /// No row of that place, channel and kind at the call's place.
    pub const NO_SUCH_RULE: Name = Name::new("compliance.no_such_rule");
    /// The body was called with a name that is not one of its entries.
    pub const NO_SUCH_ENTRY: Name = Name::new("compliance.no_such_entry");
    /// More items in one input than the pack takes in one call (a ceiling of the process, not a policy).
    pub const TOO_MANY: Name = Name::new("compliance.too_many");

    /// No claim of kind `compliance.governed` with that id on that person at the call's place: the one word for a
    /// claim that is not there, is of another kind, is on another person or is not shown.
    pub const NO_SUCH_CLAIM: Name = Name::new("compliance.no_such_claim");

    pub const ALL: &[Name] = &[NOT_TIGHTER, INPUT_UNREADABLE, ROWS_INVALID, VERIFIED_IN_FUTURE, NO_SUCH_RULE, NO_SUCH_ENTRY, TOO_MANY, NO_SUCH_CLAIM];

    pub const PASSED: Name = Name::new("compliance.passed");
    pub const HELD: Name = Name::new("compliance.held");
    pub const TIGHTENED: Name = Name::new("compliance.tightened");
    pub const LOOSENED: Name = Name::new("compliance.loosened");
    pub const VERIFIED: Name = Name::new("compliance.verified");
    pub const RECEIPTS: &[Name] = &[PASSED, HELD, TIGHTENED, LOOSENED, VERIFIED];
}

/// The compiled body a host adds beside [`declaration`].
pub fn body() -> ComplianceBody {
    ComplianceBody
}
