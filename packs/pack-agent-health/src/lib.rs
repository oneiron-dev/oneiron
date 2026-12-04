//! The **agent-health** pack (`health`): it checks agents from the record they leave and tells people what it found.
//! Two checks: signs of poor work on a try become a card (one per agent, sign and task), and an ended try's seal is
//! audited by someone else at a random rate stamped on the check. A finding is advice: no verb of this pack stops,
//! slows, narrows or refuses anything another actor does (the brief's section 1; HEALTH-I1).
//!
//! Pure parts: [`signs`] (the eight closed-form signs over a try's steps), [`cards`] (one card per agent, sign and
//! task; evidence merged as a set; a settled card opens again on new evidence only), [`audit`] (the draw's rule and
//! a found flaw weighted by the stamped rate). The body ([`body`]) reads and writes the rows.

pub mod audit;
pub mod body;
pub mod cards;
mod declaration;
pub mod forms;
pub mod signs;
pub mod style;

#[cfg(test)]
mod tests;

pub use body::HealthBody;
pub use declaration::{VERSION, declaration};

use core_pack_api::base::register::Name;

/// The pack's own name: every name it declares sits under it.
pub const PACK: Name = Name::new("health");

/// Its kinds of row.
pub mod kinds {
    use core_pack_api::base::register::Name;
    /// A finding about one agent on one task: ids, numbers and a state, no words. A table of its own keyed under the
    /// agent (`<agent>/card/<sign>/<task>`); it goes with the agent's erase.
    pub const CARD: Name = Name::new("health.card");
    pub const TABLE_CARD: Name = Name::new("health.card");
    /// The seal of one ended try: a record of Memory's (the agent's words about its objectives, what it met, what it
    /// doubts), written once.
    pub const SEAL: Name = Name::new("health.seal");
    /// One audit of one seal: keyed `<the seal's record id>/check`, erased with the seal; it carries the rate stamped
    /// at the draw that asked it, then the completions.
    pub const CHECK: Name = Name::new("health.check");
    pub const TABLE_CHECK: Name = Name::new("health.check");
    /// The style numbers of one agent under one model in one window: numbers only. Keyed under the agent
    /// (`<agent>/style/<window start>/<model>`); it goes with the agent's erase.
    pub const STYLE: Name = Name::new("health.style");
    pub const TABLE_STYLE: Name = Name::new("health.style");
}

/// Its verbs. Each is also the power a caller's Grant must name.
pub mod verbs {
    use core_pack_api::base::register::Name;
    /// Runs the signs for one agent (or every agent, as the job) and writes or merges cards. Also the job's name.
    pub const REVIEW: Name = Name::new("health.review");
    pub const CARDS: Name = Name::new("health.cards");
    pub const CARD_GET: Name = Name::new("health.card.get");
    pub const FINDINGS: Name = Name::new("health.findings");
    pub const CARD_SETTLE: Name = Name::new("health.card.settle");
    pub const CARD_ASK: Name = Name::new("health.card.ask");
    pub const SEAL_CONFESS: Name = Name::new("health.seal.confess");
    /// The draw. Also the job's name.
    pub const SEAL_DRAW: Name = Name::new("health.seal.draw");
    pub const CHECK_COMPLETE: Name = Name::new("health.check.complete");
    /// The style numbers of an agent's turns, one row per (agent, model, window), and a card on a drift. Also the
    /// job's name.
    pub const STYLE: Name = Name::new("health.style");
}

/// Its Setting keys. Every one is NORMAL (the brief's ruling (a)).
pub mod keys {
    use core_pack_api::base::register::Name;
    pub const REVIEW_ON: Name = Name::new("health.review.on");
    /// The cadence of both jobs (a `Trigger::Every`).
    pub const REVIEW_EVERY: Name = Name::new("health.review.every");
    /// How far back one review reads, in seconds.
    pub const REVIEW_WINDOW: Name = Name::new("health.review.window");
    pub const SIGN_REPEAT: Name = Name::new("health.sign.repeat");
    pub const SIGN_FAILED_REPEAT: Name = Name::new("health.sign.failed_repeat");
    /// The share of a try's time spent waiting (not on a person), per mille.
    pub const SIGN_WAITING: Name = Name::new("health.sign.waiting");
    /// The shortest try, in seconds, that the waiting share is judged over.
    pub const SIGN_WAITING_AFTER: Name = Name::new("health.sign.waiting.after");
    /// Seconds a leased try may go with no sign of life.
    pub const SIGN_SILENT: Name = Name::new("health.sign.silent");
    pub const SIGN_DENIALS: Name = Name::new("health.sign.denials");
    /// A try's cost over this many per mille of the usual for its kind.
    pub const SIGN_COST: Name = Name::new("health.sign.cost");
    /// The ended runs of a kind its usual cost needs.
    pub const SIGN_COST_AFTER_RUNS: Name = Name::new("health.sign.cost.after_runs");
    /// The least spend a duplicate must cost to be a sign.
    pub const SIGN_DUPLICATE_MIN_COST: Name = Name::new("health.sign.duplicate.min_cost");
    pub const CARD_OWNER_COPY: Name = Name::new("health.card.owner_copy");
    pub const CARD_DRAFTER: Name = Name::new("health.card.drafter");
    pub const CARDS_READ_LIMIT: Name = Name::new("health.cards.read_limit");
    /// The random part of sealed tries that is checked, per mille.
    pub const AUDIT_RATE: Name = Name::new("health.audit.rate");
    /// How far a style number may move between the rows of two models before a card, per mille (the length and the
    /// hedges: of the older value; a share: in points).
    pub const STYLE_DRIFT: Name = Name::new("health.style.drift_per_mille");
    /// The hedge words and phrases the style numbers count (a list of texts, matched by whole words, any case).
    pub const STYLE_HEDGES: Name = Name::new("health.style.hedges");
}

/// Nested verbs of other packs this pack calls, spelt as their briefs or names files give them.
pub mod others {
    use core_pack_api::base::register::Name;
    // NAMES[self-heal]: `heal.observe` from the brief of self-heal, section 2; no names file yet.
    pub const HEAL_OBSERVE: Name = Name::new("heal.observe");
    /// `tasks.ask` and `tasks.get`, as the pack `tasks` publishes them.
    pub const TASKS_ASK: Name = Name::new("tasks.ask");
    pub const TASKS_GET: Name = Name::new("tasks.get");
    /// `import.read`, as the pack `source-import` publishes it (its run source-import-w1: a turn's model).
    pub const IMPORT_READ: Name = Name::new("import.read");
    /// `dispatch.wake`, as the pack `agent-dispatch` publishes it.
    pub const DISPATCH_WAKE: Name = Name::new("dispatch.wake");
    /// `agentdef.list` and `agentdef.made_from` (both under the power `agentdef.get`), as the pack
    /// `agent-definitions` publishes them: they resolve the drafter the key `health.card.drafter` names.
    pub const AGENTDEF_LIST: Name = Name::new("agentdef.list");
    pub const AGENTDEF_MADE_FROM: Name = Name::new("agentdef.made_from");
    pub const AGENTDEF_GET: Name = Name::new("agentdef.get");
}

/// The effects its writes reach: its own rows. Unguarded.
pub const EFFECT_HEALTH_ROWS: Name = Name::new("health.rows");
/// The one effect of `health.card.ask`: it wakes the drafter through a nested `dispatch.wake` and writes no row of
/// this pack's own.
pub const EFFECT_WAKE_DRAFTER: Name = Name::new("health.wake_drafter");

/// The words a refusal of this pack can end in.
pub mod words {
    use core_pack_api::base::register::Name;
    /// The input does not decode as the verb's form.
    pub const INPUT_UNREADABLE: Name = Name::new("health.input_unreadable");
    /// A list or a text passes its ceiling in code (the bound is in the form's docs).
    pub const INPUT_TOO_LARGE: Name = Name::new("health.input_too_large");
    /// No card (or check) with that reference at the call's place, or none the caller is shown.
    pub const NO_SUCH_CARD: Name = Name::new("health.no_such_card");
    pub const NO_SUCH_CHECK: Name = Name::new("health.no_such_check");
    /// Cards of one reference stand at several places inside the call's place: call at the card's own place.
    pub const CARD_AT_SEVERAL_PLACES: Name = Name::new("health.card_at_several_places");
    /// The agent sealed this try already: a seal is written once.
    pub const ALREADY_SEALED: Name = Name::new("health.already_sealed");
    /// The caller did not end this try: the result of the try's task names another writer, or another try.
    pub const NOT_THE_DOER: Name = Name::new("health.not_the_doer");
    /// The try is still open (its holder seals it after its result is written).
    pub const TRY_NOT_ENDED: Name = Name::new("health.try_not_ended");
    /// The checker is the doer of the try (the check is not by the doer, nor its lineage).
    pub const CHECKER_IS_THE_DOER: Name = Name::new("health.checker_is_the_doer");
    /// An agent's completion waits until a run's lineage can be read (G76): any agent's run may be the doer's child.
    pub const LINEAGE_UNREAD: Name = Name::new("health.lineage_unread");
    /// A completion disagrees with one before it on an objective's finding (a completed check is not changed).
    pub const CHECKS_DISAGREE: Name = Name::new("health.checks_disagree");
    /// The rate in force is outside 1 to 1000 per mille (`health.audit.rate`; the key's range waits for G207).
    pub const RATE_OUT_OF_RANGE: Name = Name::new("health.rate_out_of_range");
    /// No definition of the name the key `health.card.drafter` holds is on and not retired, or no agent is made
    /// from it at the call's place: no drafter to wake.
    pub const NO_DRAFTER: Name = Name::new("health.no_drafter");
    /// A nested call of another pack's verb was refused: that pack is not installed or refused the call.
    pub const NESTED_CALL_REFUSED: Name = Name::new("health.nested_call_refused");
    /// A stored style row a drift compares names a history this act is not shown: the drift's card could not name
    /// every history its numbers came from.
    pub const SOURCES_NOT_SHOWN: Name = Name::new("health.sources_not_shown");
    /// A history named to `health.style` was not imported by the agent named: its turns are not proved the agent's.
    pub const HISTORY_NOT_PROVED: Name = Name::new("health.history_not_proved");
    /// The body was called by a name that is not one of its entries.
    pub const NO_SUCH_ENTRY: Name = Name::new("health.no_such_entry");
    pub const ALL: &[Name] = &[
        INPUT_UNREADABLE,
        INPUT_TOO_LARGE,
        NO_SUCH_CARD,
        NO_SUCH_CHECK,
        CARD_AT_SEVERAL_PLACES,
        ALREADY_SEALED,
        NOT_THE_DOER,
        TRY_NOT_ENDED,
        CHECKER_IS_THE_DOER,
        LINEAGE_UNREAD,
        CHECKS_DISAGREE,
        RATE_OUT_OF_RANGE,
        NO_DRAFTER,
        NESTED_CALL_REFUSED,
        SOURCES_NOT_SHOWN,
        HISTORY_NOT_PROVED,
        NO_SUCH_ENTRY,
    ];
}

/// The words a done act's receipt ends in (the brief's section 2).
pub mod receipts {
    use core_pack_api::base::register::Name;
    pub const CARD_OPENED: Name = Name::new("health.card_opened");
    pub const SEALED: Name = Name::new("health.sealed");
    pub const DRAWN: Name = Name::new("health.drawn");
    pub const CHECKED: Name = Name::new("health.checked");
    pub const STYLED: Name = Name::new("health.styled");
    pub const ALL: &[Name] = &[CARD_OPENED, SEALED, DRAWN, CHECKED, STYLED];
}

/// The compiled body a host adds beside [`declaration`].
pub fn body() -> HealthBody {
    HealthBody::new()
}
