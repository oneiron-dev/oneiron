//! Notion 17: **Check-in**, the one ask (DESIGN.md 3.7; step 2, 5.1 row 17 and seam 5; step 3,
//! 1.15; ARCH-0082).
//!
//! The one decision it hides: who is asked, in what order, for how long, and what counts as an
//! answer: the three modes ([`Mode`]), the rows that say which holds and how they compose
//! ([`mode_in_force`]), the nine guarded acts bound to the effect ([`GuardedEffect`]), the ladder
//! ([`ladder()`]), the six variants of [`ProofKind`] (H, K, Q, D, M from the act table plus
//! `FreshLogin` for sudo mode), the decision "does this act wait" ([`decide`]), the life of one ask
//! ([`ASK_LIFE`] and its moves), and what ends an ask when nobody answers ([`end_of_silence`]).
//!
//! What it does not do:
//! - It never supplies a missing power: Grant judges the power first and hands its verdict in as a
//!   value (CK-7). Asking someone for a Grant is another act.
//! - It never applies an effect. A settlement commits a marker ([`WORK_SETTLED`]) for the Gate; the
//!   held act is the Gate's row; only the Gate spends a go, once, with [`bind`] and [`spend`] in
//!   the commit of the effect (step 2, seam 5; CK-5).
//! - It starts nothing: the ends of its waits are due rows of the Schedule; the model that says
//!   sure or unsure and the notifier are ports ([`port`]) the Gate calls; time comes in as a
//!   `Moment`.
//! - A task's question to a person ("never authorises an effect", ARCH-0067) is not a check-in and
//!   has nothing here.
//!
//! FIXED SURFACE: none yet. The lead fixes at the merge what the Gate and Pack build against.
// OPEN[D2-01]: "check-in" is also proposed for an occurrence of a recurring task; if he gives the word that meaning, this notion takes another name and nothing else changes.

pub mod act;
pub mod activity;
pub mod ask;
pub mod decide;
pub mod ladder;
pub mod mode;
pub mod once_yes;
pub mod port;
pub mod room_add;
pub mod silence;
pub mod sudo;

#[cfg(test)]
mod tests;
#[cfg(test)]
mod wire_golden;

pub use act::{
    Act, ActClassDecl, Actor, Contributor, ContributorBasis, ContributorKind, FLOOR_VERSION,
    GuardedEffect, ModelUse, OwnData, OwnerOwnAct, ProofKind, Undo, act_classes, classes, effects,
    setting_change_reaches, undeclared_guarded,
};
pub use activity::{
    EraseEntry, Erased, KIND_ERASE_ENTRY, TABLE_ACTIVITY, erase_entry_key, read_erase_entries,
    record_erase,
};
pub use ask::{
    ASK_LIFE, ASKS_BY_PERSON, AnswerGiven, AnswerOutcome, AnswererNow, AskId, AskMove, AskReceipt,
    AskRow, AskState, Asker, GateWithdrawReason, Here, JOB_CUTOFF, JOB_RUNG_WAIT, JOB_WINDOW,
    KIND_ANSWER_GIVEN, KIND_ASK, ObjectionEnd, OpenAsk, Opened, PowerAsk, PowerEvidence, Reply,
    RiskCause, SettledBy, SettledGo, Settlement, TABLE_ANSWER_GIVEN, TABLE_ASK, WORK_NOTICE,
    WORK_SETTLED, WithdrawReason, answer, answer_for, answer_with, answer_with_owner,
    answers_passed_on, ask_id, ask_key, ask_of_due, bind, close_covered_by_standing, end_objection,
    erase_person, erased_stand_in, give_more_time, jobs, notice, object, on_due, open, open_asks,
    open_asks_for, open_for_power, owed_markers,
    pass_answer_on, read_ask, receipt_of, settled_go, spend, withdraw, withdraw_as, withdraw_by_gate,
};
pub use decide::{
    AskPlan, AskTo, ContributorEvaluation, ContributorSubject, DecideIn, Decision, GoBasis, Guards,
    ProofWanted, Silence, ask_the_payer, decide, decide_with_contributors, decide_with_guards,
    own_proofs,
};
pub use ladder::{
    Candidate, Ladder, LadderValues, Rung, RungKind, RungWaits, holders_of_power, ladder,
    ladder_with_waits, may_answer, payer_to_ask,
};
pub use mode::{
    Author, ChangeVerdict, Changer, KIND_MODE_ROW, Mode, ModeInForce, ModeRow, ModeRowId, ModeRows,
    RoleDefaults, RowChange, Start, Subject, TABLE_MODE_ROW, Whom, judge_row_change, mode_in_force,
    mode_in_force_by_row_or_role, mode_in_force_under_standing_grant, mode_row_id, mode_row_key,
    read_mode_rows, row_change_reaches, shipped_role_defaults, standing_grant_covers, standing_row,
    write_row,
};
pub use once_yes::{
    ACT_KINDS, ACT_ONCE_YES, CountedOnceYes, OnceYes, OnceYesPart, PURPOSE_ONCE_TARGET,
};
pub use room_add::{RoomAdd, closed_room_ask, room_add_reaches};
pub use silence::{AskKind, AtTop, End, SilenceEnd, WhyNoEnd, end_of_silence, kind_of};
pub use sudo::{
    FRESH_LOGIN_WINDOW_MS, KIND_SUDO, SudoRow, TABLE_SUDO, open_sudo, read_sudo, sudo_in_force,
    sudo_key, use_sudo,
};

use core_base::register::{Invariant, Name};
use core_decls::setting::{AbsentEnd, CompareRule, KeyDecl, PlaceKind, Value, ValueType};
use core_rows::store::{KindDecl, OverLive, Shape};

/// The words a refusal of Check-in can end in. A missing power ends in Grant's own word.
pub mod words {
    use core_base::register::Name;
    pub const NO_SUCH_ASK: Name = Name::new("checkin.no_such_ask");
    pub const UNREADABLE: Name = Name::new("checkin.unreadable");
    pub const ASK_EXISTS: Name = Name::new("checkin.ask_exists");
    /// CK-11: the move is made on the machine that decides the ask.
    pub const WRONG_MACHINE: Name = Name::new("checkin.wrong_machine");
    /// CK-10: the first valid answer landed.
    pub const ALREADY_SETTLED: Name = Name::new("checkin.already_settled");
    /// CK-12: let go, withdrawn or replaced.
    pub const CLOSED: Name = Name::new("checkin.closed");
    pub const HELD_BY_OBJECTION: Name = Name::new("checkin.held_by_objection");
    pub const NOT_HELD_BY_OBJECTION: Name = Name::new("checkin.not_held_by_objection");
    /// CK-4: an answer or a spend for another effect.
    pub const OTHER_EFFECT: Name = Name::new("checkin.other_effect");
    /// GA-9: a go is spent by no other act.
    pub const OTHER_ACT: Name = Name::new("checkin.other_act");
    /// CK-2: nobody settles their own ask.
    pub const OWN_ASK: Name = Name::new("checkin.own_ask");
    pub const NOT_ON_RUNG: Name = Name::new("checkin.not_on_rung");
    /// On the payer's own rung the answer is for the one pending request; a standing yes is Line's.
    pub const PAYER_PERMITS_ON_THE_LINE: Name = Name::new("checkin.payer_permits_on_the_line");
    /// "a holder may answer only what it could do itself without asking".
    pub const ANSWERER_WOULD_ASK: Name = Name::new("checkin.answerer_would_ask");
    pub const MODEL_IS_NO_PROOF: Name = Name::new("checkin.model_is_no_proof");
    pub const PROOF_NOT_ACCEPTED: Name = Name::new("checkin.proof_not_accepted");
    pub const NO_ANSWER_WANTED: Name = Name::new("checkin.no_answer_wanted");
    pub const NO_CUTOFF_ON_OWN_DATA: Name = Name::new("checkin.no_cutoff_on_own_data");
    pub const NO_WAIT_TO_EXTEND: Name = Name::new("checkin.no_wait_to_extend");
    pub const SHORTER_WAIT: Name = Name::new("checkin.shorter_wait");
    pub const GO_BOUND: Name = Name::new("checkin.go_bound");
    pub const NOTHING_TO_WITHDRAW: Name = Name::new("checkin.nothing_to_withdraw");
    /// `checkin.withdraw` by a caller who is not an Owner, of an ask another person made.
    pub const NOT_OWN_ASK: Name = Name::new("checkin.not_own_ask");
    pub const NOT_A_GO: Name = Name::new("checkin.not_a_go");
    pub const ALREADY_SPENT: Name = Name::new("checkin.already_spent");
    pub const NO_WINDOW: Name = Name::new("checkin.no_window");
    pub const NOT_AN_OWNER: Name = Name::new("checkin.not_an_owner");
    /// A guarded act moves only by an Owner's explicit row; no stop-asking reaches it.
    pub const FLOOR_NOT_LOOSENED: Name = Name::new("checkin.floor_not_loosened");
    pub const NEVER_THE_VAULT: Name = Name::new("checkin.never_the_vault");
    pub const WIDENING_NEVER_LOOSENED: Name = Name::new("checkin.widening_never_loosened");
    pub const OWNER_ONLY: Name = Name::new("checkin.owner_only");
    pub const NOT_A_POLICY_HOLDER: Name = Name::new("checkin.not_a_policy_holder");
    pub const NOT_YOUR_ROW: Name = Name::new("checkin.not_your_row");
    pub const NOT_THE_SAME_ROW: Name = Name::new("checkin.not_the_same_row");
    pub const STOP_ASKING_BY_ANSWER: Name = Name::new("checkin.stop_asking_by_answer");
    /// A proposal to a holder: "Loosen your own row: nobody, for themself".
    pub const LOOSENING_OWN_ROW: Name = Name::new("checkin.loosening_own_row");
    /// "an agent's loosening needs his signed yes" (DESIGN.md 5).
    pub const AGENT_LOOSENING_ASKS: Name = Name::new("checkin.agent_loosening_asks");
    /// The words an ask closes with.
    pub const LET_GO: Name = Name::new("checkin.let_go");
    pub const REPLACED: Name = Name::new("checkin.replaced");
    pub const WITHDRAWN_RUN_CANCELLED: Name = Name::new("checkin.withdrawn.run_cancelled");
    pub const WITHDRAWN_FORK_ENDED: Name = Name::new("checkin.withdrawn.fork_ended");
    pub const WITHDRAWN_PACK_OFF: Name = Name::new("checkin.withdrawn.pack_off");
    /// The Gate dropped the held act while its ask still waited (gate-g6-12).
    pub const WITHDRAWN_HELD_ACT_DROPPED: Name = Name::new("checkin.withdrawn.held_act_dropped");
    /// The held act was resumed by a matching live standing permission.
    pub const WITHDRAWN_STANDING: Name = Name::new("checkin.withdrawn.standing");
    /// Card T23-FIRST-KEY: no sudo mode is in force; a fresh login or a key of the person's own opens one.
    pub const SUDO_LAPSED: Name = Name::new("checkin.sudo_lapsed");
    /// Card T23-FIRST-KEY: a sudo mode is opened by a fresh login or a key of the person's own, by no other proof.
    pub const NOT_A_SUDO_PROOF: Name = Name::new("checkin.not_a_sudo_proof");
    /// A request of this person for this key and reach is already waiting.
    pub const OPENING_REQUEST_WAITS: Name = Name::new("checkin.opening_request_waits");
    /// A new request arrived before `checkin.opening_reask_ms` elapsed since the last denial.
    pub const OPENING_ASKED_TOO_SOON: Name = Name::new("checkin.opening_asked_too_soon");
    /// The requested Owner-access key is already open for this caller at this reach.
    pub const OPENING_ALREADY_OPEN: Name = Name::new("checkin.opening_already_open");
    /// The attached target act is absent, incompatible, or invalid.
    pub const OPENING_INVALID_TARGET: Name = Name::new("checkin.opening_invalid_target");
    /// The named key is not a registered vault-level risky Owner-access Setting key.
    pub const OPENING_KEY_INVALID: Name = Name::new("checkin.opening_key_invalid");
    /// The caller is not a direct live person acting for itself.
    pub const OPENING_CALLER_INELIGIBLE: Name = Name::new("checkin.opening_caller_ineligible");
}

/// Every word of [`words`], for the build's check that no word is declared twice.
pub fn words() -> Vec<Name> {
    use words::*;
    vec![
        NO_SUCH_ASK,
        UNREADABLE,
        ASK_EXISTS,
        WRONG_MACHINE,
        ALREADY_SETTLED,
        CLOSED,
        HELD_BY_OBJECTION,
        NOT_HELD_BY_OBJECTION,
        OTHER_EFFECT,
        OTHER_ACT,
        OWN_ASK,
        NOT_ON_RUNG,
        ANSWERER_WOULD_ASK,
        MODEL_IS_NO_PROOF,
        PROOF_NOT_ACCEPTED,
        NO_ANSWER_WANTED,
        NO_CUTOFF_ON_OWN_DATA,
        NO_WAIT_TO_EXTEND,
        SHORTER_WAIT,
        GO_BOUND,
        NOTHING_TO_WITHDRAW,
        NOT_OWN_ASK,
        NOT_A_GO,
        ALREADY_SPENT,
        NO_WINDOW,
        NOT_AN_OWNER,
        FLOOR_NOT_LOOSENED,
        NEVER_THE_VAULT,
        WIDENING_NEVER_LOOSENED,
        OWNER_ONLY,
        NOT_A_POLICY_HOLDER,
        NOT_YOUR_ROW,
        NOT_THE_SAME_ROW,
        STOP_ASKING_BY_ANSWER,
        LOOSENING_OWN_ROW,
        AGENT_LOOSENING_ASKS,
        LET_GO,
        REPLACED,
        WITHDRAWN_RUN_CANCELLED,
        WITHDRAWN_FORK_ENDED,
        WITHDRAWN_PACK_OFF,
        WITHDRAWN_HELD_ACT_DROPPED,
        WITHDRAWN_STANDING,
        PAYER_PERMITS_ON_THE_LINE,
        SUDO_LAPSED,
        NOT_A_SUDO_PROOF,
        OPENING_REQUEST_WAITS,
        OPENING_ASKED_TOO_SOON,
        OPENING_ALREADY_OPEN,
        OPENING_INVALID_TARGET,
        OPENING_KEY_INVALID,
        OPENING_CALLER_INELIGIBLE,
    ]
}

/// Step 3's invariants of Check-in (part 1.15).
pub const INVARIANTS: &[Invariant] = &[
    Invariant {
        id: "CK-1",
        says: "A proposal has at most one settlement, and when it is closed by an answer it has exactly one.",
    },
    Invariant {
        id: "CK-2",
        says: "Nobody settles their own ask: not the opener, its lineage or its forks.",
    },
    Invariant {
        id: "CK-3",
        says: "Silence is never a yes, unless the proof asked for is a delay window.",
    },
    Invariant {
        id: "CK-4",
        says: "An answer is for the exact effect that was asked about. A changed act is a new ask.",
    },
    Invariant {
        id: "CK-5",
        says: "A go is spent at most once, by the Gate, with the effect it allows. The Check-in applies no effect.",
    },
    Invariant {
        id: "CK-6",
        says: "A settlement that arrives from another machine is data, never authority.",
    },
    Invariant {
        id: "CK-7",
        says: "An ask does not supply a missing power.",
    },
    Invariant {
        id: "CK-8",
        says: "A hold never ends the run that waits on it.",
    },
    Invariant {
        id: "CK-9",
        says: "A person's own data: only that person answers; no ladder climbs past them and no wait runs out on them. Such an ask has one rung and no cutoff.",
    },
    Invariant {
        id: "CK-10",
        says: "After the settlement, a second answer changes nothing. The same answer sent again returns the first settlement.",
    },
    Invariant {
        id: "CK-11",
        says: "An ask is decided on one machine: the one that holds the held act. An answer given on another machine is passed to it. If that machine is gone for good, the act is called again and asks again.",
    },
    Invariant {
        id: "CK-12",
        says: "An ask that was withdrawn, replaced or let go allows nothing afterwards, also when a go had landed and was not yet bound or spent.",
    },
];

/// Check-in's kinds of row. An ask keeps one machine (CK-11): its row stays on the machine that
/// holds the held act, so a settlement never arrives from elsewhere as authority (CK-6). An answer
/// given elsewhere travels to it as data. The mode rows travel like any policy row.
// TRIAL[checkin-15]: with the ask on one machine, a machine gone for good takes its asks with it; CK-11's "the act is called again and asks again" is the Gate's, and nothing here tells the asked people the ask is gone.
pub fn kinds() -> Vec<KindDecl> {
    let ask = KindDecl::new(KIND_ASK, TABLE_ASK, Shape::Table).stays_on_one_machine(
        "CK-11: an ask is decided on the one machine that holds its held act",
    );
    let answer_given = KindDecl::new(KIND_ANSWER_GIVEN, TABLE_ANSWER_GIVEN, Shape::Table);
    let mode_row = KindDecl {
        over_live: OverLive::Live,
        ..KindDecl::new(KIND_MODE_ROW, TABLE_MODE_ROW, Shape::Table)
    };
    let sudo = KindDecl::new(KIND_SUDO, TABLE_SUDO, Shape::Table)
        .stays_on_one_machine("card T23-FIRST-KEY: a sudo mode stands for a login this machine judged; on another machine it proves nothing");
    let erase_entry = KindDecl::new(
        activity::KIND_ERASE_ENTRY,
        activity::TABLE_ACTIVITY,
        Shape::Table,
    );
    let handover = KindDecl::new(ask::KIND_HANDOVER, ask::TABLE_HANDOVER, Shape::Table)
        .stays_on_one_machine("CK-11: the exact request stays with the ask it belongs to");
    vec![ask, answer_given, mode_row, sudo, erase_entry, handover]
}

/// The Setting keys Check-in reads, handed in by the Gate as values in force.
/// The Grant powers over Check-in's mode rows that an Owner holds by structure and may give to anyone (a person or an
/// agent), with `grant.give`. No role holds them by default: the self-service `checkin.write_mode_row` (everyone's own
/// row) never stands for them.
pub mod powers {
    use core_base::register::Name;
    /// Write or clear a policy holder's row for an act (`Author::PolicyHolder`): the mode an act is asked in, never
    /// below the floor of a guarded act.
    pub const WRITE_POLICY_ROW: Name = Name::new("checkin.write_policy_row");
    /// Write or take back an explicit loosening row of a guarded act for one project or one thread, in one's own name
    /// (`Author::OwnerLoosening`), never for the whole vault. The write itself switches a security control off, so the
    /// Gate still holds it for a Check-in answer where the writer's own mode asks.
    pub const LOOSEN_GUARD: Name = Name::new("checkin.loosen_guard");
}

pub mod keys {
    use core_base::register::Name;
    /// The wait of a person rung, in milliseconds (ARCH-0082 R2: "the wait per person rung is 24 hours, and
    /// the Owner can change it").
    pub const RUNG_WAIT_MS: Name = Name::new("checkin.rung_wait_ms");
    /// The wait before an erase or a vault's delete in a vault with two or more Owners, in milliseconds. 0, the
    /// default, is no wait: the act goes on its ordinary confirm and its receipt is the entry the other Owners
    /// read (the owner's ruling ERASE-WAIT, 2 Dec 2026). A vault turns the wait on by giving it a length (the
    /// accepted page's "7 days with two or more Owners" is 7 days).
    pub const VETO_WINDOW_MS: Name = Name::new("checkin.veto_window_ms");
    pub const MULTI_OWNER_ERASE_VETO_MS: Name = Name::new("checkin.multi_owner_erase_veto_ms");
    pub const LAST_OWNER_LOCKOUT: Name = Name::new("checkin.guard.last_owner_lockout");
    /// The threshold of the model's calibrated chance of "go", in thousandths.
    pub const SURE_AT_PERMILLE: Name = Name::new("checkin.sure_at_permille");
    /// The wait of a rung on which everyone is an agent, in milliseconds. "No wait is ruled for an
    /// agent rung" (ARCH-0082 R2): absent by default, and then such a rung waits as a person rung
    /// does ([`RUNG_WAIT_MS`]; Design's ruling of 24 Dec, [`crate::RungWaits::in_force`]). An Owner
    /// sets any length.
    pub const AGENT_RUNG_WAIT_MS: Name = Name::new("checkin.agent_rung_wait_ms");
    /// The wait of a rung of agents as the core ships it (good defaults B17, 28 Dec 2026): 10 minutes, so an ask
    /// between agents climbs to a person in minutes, not a day. Absent, set by an Owner, is the person rung's wait.
    pub const AGENT_RUNG_WAIT_DEFAULT_MS: i64 = 600_000;
    /// How many distinct live holders make a quorum (the act table's Q); 0 or 1: no quorum wanted.
    pub const QUORUM_HOLDERS: Name = Name::new("checkin.quorum_holders");
    /// The length of a sudo mode without use, in milliseconds (card T23-FIRST-KEY): two hours by default.
    pub const SUDO_IDLE_MS: Name = Name::new("checkin.sudo_idle_ms");
    /// Wait in milliseconds before another opening request. Zero lets a new request be made
    /// immediately; it never counts as a yes.
    pub const OPENING_REASK_MS: Name = Name::new("checkin.opening_reask_ms");
}

/// The day's length, the Schedule's (`core_decls::schedule::DAY_MS`), as the signed milliseconds of a key's value.
pub const DAY_MS: i64 = core_decls::schedule::DAY_MS as i64;

/// The guards the Owner switched off, from the values in force of their switches (card T10): a guard
/// is off when its key reads `false`; an absent or unreadable value reads as the default, on. The
/// Gate hands the values it read to [`guards_off_in`]; this form reads key by key.
pub fn guards_off(
    in_force: &dyn Fn(&Name) -> Option<Value>,
) -> std::collections::BTreeSet<GuardedEffect> {
    GuardedEffect::ALL
        .into_iter()
        .filter(|g| {
            g.switch_key()
                .is_some_and(|key| in_force(&key).and_then(|v| v.as_bool()) == Some(false))
        })
        .collect()
}

/// [`guards_off`] from the values in force of the switches, as the Gate read them: values in, and
/// nothing is called back.
pub fn guards_off_in(
    in_force: &std::collections::BTreeMap<Name, Value>,
) -> std::collections::BTreeSet<GuardedEffect> {
    guards_off(&|key| in_force.get(key).cloned())
}

/// The length `checkin.agent_rung_wait_ms` sets for an agent-only rung: `None` when the key is not
/// set ([`RungWaits::in_force`] then gives the rung a person rung's wait), else the configured wait
/// in milliseconds (an unreadable or negative value fails closed to `u64::MAX`, never climbing).
pub fn agent_rung_wait_of(value: &Value) -> Option<u64> {
    match value {
        Value::Absent => None,
        Value::Int(n) => Some(u64::try_from(*n).unwrap_or(u64::MAX)),
        _ => Some(u64::MAX),
    }
}

/// Fail-closed quorum conversion from an integer `checkin.quorum_holders` read: `None` (unreadable
/// or non-integer) and negative integers map to `Some(u32::MAX)` (never met -> holds), `0` or `1`
/// maps to `None` (no quorum wanted), and `n >= 2` maps to `Some(n)` saturated at `u32::MAX`.
pub fn quorum_of_int(value: Option<i64>) -> Option<u32> {
    match value {
        None => Some(u32::MAX),
        Some(n) if n < 0 => Some(u32::MAX),
        Some(n) if n <= 1 => None,
        Some(n) => Some(u32::try_from(n).unwrap_or(u32::MAX)),
    }
}

/// How many distinct live holders make a quorum (`checkin.quorum_holders`), for
/// [`ProofWanted::quorum`]: `None` for `0` or `1` (one answer is no quorum); `Some(n)` for
/// `n >= 2` (saturated at `u32::MAX`); `Some(u32::MAX)` fail-closed for negative integers or
/// non-integer values (never met -> holds).
pub fn quorum_of(value: &Value) -> Option<u32> {
    quorum_of_int(value.as_int())
}

/// The declarations of Check-in's Setting keys. A longer wait and a higher threshold are stricter;
/// an unreadable row reads as the strictest value, which never climbs, never lets a window pass on
/// silence, and is never sure.
pub fn setting_keys() -> Vec<KeyDecl> {
    let at = [PlaceKind::Vault, PlaceKind::Project];
    let mut keys = vec![
        KeyDecl::new(
            keys::MULTI_OWNER_ERASE_VETO_MS,
            Value::Int(7 * DAY_MS),
            Value::Int(i64::MAX),
            CompareRule::LargerIsStricter,
        )
        .at(&at)
        .risky(),
        KeyDecl::new(keys::RUNG_WAIT_MS, Value::Int(DAY_MS), Value::Int(i64::MAX), CompareRule::LargerIsStricter).at(&at).risky(),
        // A guard before a loss that cannot be undone (a vault deleted, a person erased): risky (card T10); off by
        // default (the owner's ruling ERASE-WAIT, 2 Dec 2026).
        KeyDecl::new(
            keys::VETO_WINDOW_MS,
            Value::Int(0),
            Value::Int(i64::MAX),
            CompareRule::LargerIsStricter,
        )
        .at(&at)
        .risky(),
        // TRIAL[checkin-10]: the page gives every class a threshold "stricter for one-way acts" and no number; built as one key, default 950.
        KeyDecl::new(keys::SURE_AT_PERMILLE, Value::Int(950), Value::Int(1001), CompareRule::LargerIsStricter).at(&at).risky(),
        // Good defaults B17 (28 Dec 2026): a rung of agents waits 10 minutes before an ask climbs on. Absent (still
        // settable): the ladder's 24 hours.
        KeyDecl::new(
            keys::AGENT_RUNG_WAIT_MS,
            Value::Int(keys::AGENT_RUNG_WAIT_DEFAULT_MS),
            Value::Int(i64::MAX),
            CompareRule::LargerIsStricter,
        )
        .absent(AbsentEnd::Loosest, ValueType::Int)
        .at(&at)
        .risky(),
        // TRIAL[checkin-12]: the act table marks Q "yes" or "optional" and gives no number and no rule for when a quorum is wanted; built: a key whose default 0 wants none, and whose unreadable value is never met (it holds).
        KeyDecl::new(keys::QUORUM_HOLDERS, Value::Int(0), Value::Int(i64::MAX), CompareRule::LargerIsStricter).at(&at).risky(),
        // Card T23-FIRST-KEY: the shorter mode is the stricter, and 0 asks a fresh login for every risky change. Risky:
        // a longer mode loosens what stands before a risky change.
        KeyDecl::new(
            keys::SUDO_IDLE_MS,
            Value::Int(2 * 3_600_000),
            Value::Int(0),
            CompareRule::SmallerIsStricter,
        )
        .at(&[PlaceKind::Vault])
        .risky(),
        KeyDecl::new(
            keys::OPENING_REASK_MS,
            Value::Int(DAY_MS),
            Value::Int(i64::MAX),
            CompareRule::LargerIsStricter,
        )
        .at(&[PlaceKind::Vault])
        .risky(),
    ];
    // Card T10: each guard is a risky Setting, on by default.
    let switches = GuardedEffect::ALL
        .into_iter()
        .filter_map(GuardedEffect::switch_key)
        .chain([keys::LAST_OWNER_LOCKOUT]);
    keys.extend(switches.map(|key| {
        KeyDecl::new(
            key,
            Value::Bool(true),
            Value::Bool(true),
            CompareRule::TrueIsStricter,
        )
        .at(&at)
        .risky()
    }));
    keys
}

/// The purposes Check-in declares, for the build's check that none is declared twice.
pub fn purposes() -> Vec<(&'static str, core_base::fingerprint::Purpose)> {
    vec![
        ("checkin", AskId::PURPOSE),
        ("checkin", ModeRowId::PURPOSE),
        ("checkin", ask::PURPOSE_RUNG_WAIT),
        ("checkin", ask::PURPOSE_ERASED),
        ("checkin", activity::PURPOSE_ERASE_ENTRY),
        ("checkin", PURPOSE_ONCE_TARGET),
    ]
}
