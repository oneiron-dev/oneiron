//! Notion 10: **Grant** (DESIGN.md 3.6; step 2, 5.1 row 10, seams 1 and 3, 4.1 to 4.5; step 3, 1.8).
//!
//! The one decision it hides: what a yes means and how it is judged. A Grant is a written yes:
//! this holder (a person, a machine or an installed pack) may use these powers here, given by
//! someone, until it is taken back. A power is a verb's name; a role is a ready-made set of powers,
//! a row of one Setting (`grant.role_scope`). The core fixes one role by structure, the Owner,
//! where every chain ends.
//!
//! What Grant keeps (step 2, seam 3): the rules of its own kinds of signed act (Grants, one-time
//! passes, pacts with another vault) as [`fold_act`] over [`GrantPart`], and the ONE judgement
//! over the folded state ([`judge`]; with People, [`is_owner`]). It does not hold the log (Vault
//! frames it, the Gate folds it), reads no clock (time comes in as a `Moment`), reads no other
//! notion's rows, and writes nothing itself: a move answers with a `core_rows::store::Batch`.
//!
//! FIXED SURFACE (proposed by this crate's builder; the lead fixes it at the merge): [`Holder`],
//! [`HolderKind`], [`Reach`], [`Grant`], [`GrantId`], [`GrantKind`], [`Giver`], [`GrantPart`],
//! [`ACT_KINDS`], [`fold_act`], [`place_of_act`], [`judge`], [`judge_with`], [`judge_all`],
//! [`judge_own_data`], [`is_owner`], [`owners`], [`Verdict`], [`Allowed`], [`Basis`],
//! [`KEY_ROLE_TABLE`], [`RoleTable`], [`default_role_table`], [`Pass`], [`PassId`], the row moves of
//! [`pass`], [`rows::rewrite_rows`], [`rows::part_from_rows`], [`rows::first_commit`], [`kinds`],
//! [`words`], [`INVARIANTS`], [`GRANT_LIFE`], [`PASS_LIFE`].
//!
//! Second pass, added beside it (nothing above changed its name or signature; `NOTES.md`,
//! "Second pass"): [`Handed`], [`fold_act_handed`] and [`person_signing`] (our host's stand-in for
//! the first Owner), [`grants_of_holder`], [`take_back_drafts`], [`pack_give`],
//! [`pack_give_draft`], [`rows::rewrite_rows_with_deletes`], [`powers()`], [`GrantPart::stood_at`],
//! [`GrantPart::standing_acts`], [`judge_at`], [`judge_on_machine`] with [`AgentReach`],
//! [`pass::pass_of_ask`], [`fold::PassMakeForAsk`].

pub mod access;
pub mod act_power;
pub mod circles;
pub mod ends;
pub mod fold;
pub mod judge;
mod known;
pub mod replay;
pub mod rule;
pub mod pass;
pub mod pact;
pub mod role_table;
pub mod rows;
mod types;

#[cfg(test)]
mod tests;
#[cfg(test)]
mod wire_golden;
#[cfg(test)]
mod tests_second;
#[cfg(test)]
mod tests_merged;

pub use fold::{
    ACT_KINDS, GrantPart, Handed, ProvedBy, SignerProves, act_kinds, chain_to_owner, default_grants_digest, fold_act, fold_act_handed, fold_act_proved, grants_of_holder, lapse_due, pack_give,
    pack_give_draft, person_signing, place_of_act, take_back_drafts, would_leave_no_owner,
};
pub use ends::{ActAt, EndActMeta, EndCause, Ended, Ends, ProvedEnd, ends_of, stands_for};
pub use rule::{GrantRule, RuleHanded};
pub use judge::{
    Allowed, Basis, Under, Verdict, WorkBinding, admitted_grant, is_owner, judge, judge_act,
    judge_all, judge_all_with, judge_at, judge_guest, judge_on_machine, judge_own_data,
    judge_under, judge_unverified, judge_with, owner_grants_naming, owner_grants_naming_keys,
    owners, setting_key_power, setting_keys_named,
};
pub use pass::{Pass, PassEndReason, PassId, PassMove, PassState, pass_of_ask};
pub use role_table::{
    KEY_ROLE_TABLE, PowerMismatch, RoleTable, check_roles_against_verbs, default_role_table,
    powers, roles, with_presets, with_presets_ordinary,
};
pub use act_power::{
    ActPower, ActPowerAllowed, ActPowerBasis, ActPowerBinding, ActPowerContext,
    ActPowerDescriptor, ActPowerJudgement, ActPowerQuery, ActPowerRoute, ActPowerSource,
    LegacyOpeningGrant, RoleCellDecision, RoleCellEffective, RolePowerCell, RolePowerChange,
    RolePowerRow, TranslatedGrantPower, act_power_name, act_power_of_owner_open_key,
    is_valid_role_power_reach, judge_act_power, legacy_opening_grant_id,
    owner_open_key_of_act_power, verb_of_act_power, verb_of_owner_open_key,
};
pub use types::*;

use core_base::register::{Invariant, Life, Name, Row};
use core_rows::store::{KindDecl, OverLive, Shape};

/// The words a refusal of Grant can end in.
pub mod words {
    use core_base::register::Name;
    /// "A missing power is a missing verb" (ARCH-0082 `#powers-title`).
    pub const MISSING_POWER: Name = Name::new("grant.missing_power");
    /// The actor, or the holder, is not in the vault.
    pub const NOT_STANDING: Name = Name::new("grant.not_standing");
    pub const ROLE_TABLE_MISSING: Name = Name::new("grant.role_table_missing");
    pub const ROLE_TABLE_UNREADABLE: Name = Name::new("grant.role_table_unreadable");
    pub const UNKNOWN_ROLE: Name = Name::new("grant.unknown_role");
    /// Giving needs someone who holds what is given, there, and may pass it on.
    pub const GIVER_LACKS_POWER: Name = Name::new("grant.giver_lacks_power");
    /// Nobody widens their own Grant (GR-4).
    pub const OWN_WIDENING: Name = Name::new("grant.own_widening");
    pub const OWNER_ONLY: Name = Name::new("grant.owner_only");
    /// The Owner is fixed by structure: a person, the whole vault, no end, every power.
    pub const OWNER_BY_STRUCTURE: Name = Name::new("grant.owner_by_structure");
    pub const NOT_YOURS_TO_TAKE_BACK: Name = Name::new("grant.not_yours_to_take_back");
    /// The take-back of the last Owner's Grant (GR-5); no Setting lets it through.
    pub const LAST_OWNER: Name = Name::new("grant.last_owner");
    pub const CIRCULAR_OWNERS_ELECTORATE: Name = Name::new("grant.circular_owners_electorate");
    /// An end where the kind may carry none, or an end before the give (GR-7).
    pub const END_NOT_ALLOWED: Name = Name::new("grant.end_not_allowed");
    /// A Grant of an app or agent left unused past `grant.agent_access_pauses_after_unused_ms`: paused, not ended.
    pub const PAUSED: Name = Name::new("grant.paused");
    /// A lapse, or a pass's end, before the end it states.
    pub const LAPSE_EARLY: Name = Name::new("grant.lapse_early");
    pub const LINE_MAXIMUM_WIDER: Name = Name::new("grant.line_maximum_wider");
    /// A give made without knowing of a take-back of the same powers (GR-3).
    pub const CONCURRENT_TAKE_BACK: Name = Name::new("grant.concurrent_take_back");
    pub const UNKNOWN_GRANT: Name = Name::new("grant.unknown_grant");
    pub const EMPTY_GIVE: Name = Name::new("grant.empty_give");
    pub const PAYLOAD_UNREADABLE: Name = Name::new("grant.payload_unreadable");
    pub const NOT_A_KIND_OF_GRANT: Name = Name::new("grant.not_a_kind_of_grant");
    pub const SIGNER_UNKNOWN: Name = Name::new("grant.signer_unknown");
    pub const FIRST_GRANTS_TWICE: Name = Name::new("grant.first_grants_twice");
    /// Only the person the data is about says yes to it.
    pub const OWN_DATA_NOT_THEIRS: Name = Name::new("grant.own_data_not_theirs");
    pub const NO_CHAIN_TO_OWNER: Name = Name::new("grant.no_chain_to_owner");
    pub const UNKNOWN_PASS: Name = Name::new("grant.unknown_pass");
    pub const PASS_EXISTS: Name = Name::new("grant.pass_exists");
    /// Spent, taken back or ended: never lives again (OP-2).
    pub const PASS_NOT_LIVE: Name = Name::new("grant.pass_not_live");
    pub const PASS_BOUND: Name = Name::new("grant.pass_bound");
    pub const PASS_BOUND_ELSEWHERE: Name = Name::new("grant.pass_bound_elsewhere");
    /// Admitted on the one machine the pass names (OP-3).
    pub const PASS_WRONG_MACHINE: Name = Name::new("grant.pass_wrong_machine");
    pub const PASS_MOVES_BY_ROWS: Name = Name::new("grant.pass_moves_by_rows");
    pub const UNKNOWN_PACT: Name = Name::new("grant.unknown_pact");
    pub const PACT_NOT_STANDING: Name = Name::new("grant.pact_not_standing");
    pub const GUEST_NEVER_WIDENS: Name = Name::new("grant.guest_never_widens");
    pub const ROW_UNREADABLE: Name = Name::new("grant.row_unreadable");
    /// Our host's key signed, and the vault holds an owner key: our host's word stands for the
    /// Owner no more ("once a key exists it is the only one", CARRIER-HOSTED-WEB-ACTS = C).
    pub const OWNER_KEY_REQUIRED: Name = Name::new("grant.owner_key_required");
    /// Our host's key signed, and the first person is not in or no Owner: our host stands for
    /// nobody else.
    pub const HOST_STANDS_FOR_NOBODY: Name = Name::new("grant.host_stands_for_nobody");
    /// An agent acting on a machine not named for it: its writes wait as proposals (GR-8).
    pub const MACHINE_NOT_NAMED: Name = Name::new("grant.machine_not_named");
    /// A pass ended for an ask whose go it does not carry.
    pub const PASS_OF_ANOTHER_ASK: Name = Name::new("grant.pass_of_another_ask");
    /// A line named by a giver whose own Grants do not name it: its payer did not permit it.
    pub const LINE_NOT_THE_GIVERS: Name = Name::new("grant.line_not_the_givers");
    /// Deferred work is rebound only by its own holder (GR16).
    pub const NOT_THE_WORKS_HOLDER: Name = Name::new("grant.not_the_works_holder");
    /// The nonce of a presented proof was spent before: the request is a replay (GR11).
    pub const NONCE_SPENT: Name = Name::new("grant.nonce_spent");
    /// Pact terms that do not hold on their own: one vault twice, out of order, the other vault no party, epoch 0
    /// (need G52).
    pub const PACT_TERMS_MALFORMED: Name = Name::new("grant.pact_terms_malformed");
    /// A pact move without the Owner's own proof it needs, by the key record its terms name (need G52).
    pub const PACT_PROOF_INVALID: Name = Name::new("grant.pact_proof_invalid");

    pub const ALL: &[Name] = &[
        CIRCULAR_OWNERS_ELECTORATE,
        MISSING_POWER, NOT_STANDING, ROLE_TABLE_MISSING, ROLE_TABLE_UNREADABLE, UNKNOWN_ROLE, GIVER_LACKS_POWER,
        OWN_WIDENING, OWNER_ONLY, OWNER_BY_STRUCTURE, NOT_YOURS_TO_TAKE_BACK, LAST_OWNER, END_NOT_ALLOWED,
        PAUSED, LAPSE_EARLY, LINE_MAXIMUM_WIDER, CONCURRENT_TAKE_BACK, UNKNOWN_GRANT, EMPTY_GIVE,
        PAYLOAD_UNREADABLE, NOT_A_KIND_OF_GRANT, SIGNER_UNKNOWN, FIRST_GRANTS_TWICE, OWN_DATA_NOT_THEIRS,
        NO_CHAIN_TO_OWNER, UNKNOWN_PASS, PASS_EXISTS, PASS_NOT_LIVE, PASS_BOUND, PASS_BOUND_ELSEWHERE,
        PASS_WRONG_MACHINE, PASS_MOVES_BY_ROWS, UNKNOWN_PACT, PACT_NOT_STANDING, GUEST_NEVER_WIDENS, ROW_UNREADABLE,
        OWNER_KEY_REQUIRED, HOST_STANDS_FOR_NOBODY, MACHINE_NOT_NAMED, PASS_OF_ANOTHER_ASK, LINE_NOT_THE_GIVERS,
        NOT_THE_WORKS_HOLDER, NONCE_SPENT, PACT_TERMS_MALFORMED, PACT_PROOF_INVALID,
    ];
}

/// Every word a refusal of Grant can end in.
pub fn words() -> Vec<Name> {
    words::ALL.to_vec()
}

/// The invariants of step 3, 1.8 (GR-2 moved to Vault as VA-9 and is not Grant's).
pub const INVARIANTS: &[Invariant] = &[
    Invariant { id: "GR-1", says: "In a rooted vault, what someone may do is what the fold of signed acts says; a row gives nothing by itself; with no root, the rows of the one machine stand in" },
    Invariant { id: "GR-3", says: "A take-back is never undone by a give made without knowing of it, and a use made without knowing of a take-back does not count once the two meet" },
    Invariant { id: "GR-4", says: "Nobody widens their own Grant" },
    Invariant { id: "GR-5", says: "The last Owner can never be removed, on one machine or across two branches of the log" },
    Invariant { id: "GR-6", says: "Taking back twice is the same as once: the second writes nothing" },
    Invariant { id: "GR-7", says: "An ordinary Grant has no end date; where a Grant ends by time, the end is an entry in the log and no machine ends it early for the others" },
    Invariant { id: "GR-8", says: "An agent's Grant counts on a machine only where that machine is named for the agent" },
    Invariant { id: "GR-9", says: "Which clock ends a Grant is said per kind; a support Grant ends on the recording clock" },
    Invariant { id: "GR-10", says: "Every give traces back to an Owner's act, or to a default that arrives with a build" },
    Invariant { id: "OP-1", says: "A pass is spent at most once, and a bound pass only by its act; the spend or the bind and the admission are one transaction" },
    Invariant { id: "OP-2", says: "A spent, taken-back or ended pass never lives again" },
    Invariant { id: "OP-3", says: "A pass is admitted on one machine only: the one it names" },
    Invariant { id: "OP-4", says: "When the effect leaves the Store, the pass is bound before the effect and spent after it" },
];

/// Step 3, 1.8, the first table: a Grant's standing.
pub static GRANT_LIFE: Life<GrantState, GrantMove> = Life {
    of: "Grant, step 3 1.8",
    rows: &[
        Row { from: GrantState::None, by: GrantMove::Give, to: GrantState::Standing, keeps: &["GR-1", "GR-4", "GR-10"] },
        Row { from: GrantState::None, by: GrantMove::AskForOne, to: GrantState::None, keeps: &[] },
        Row { from: GrantState::Standing, by: GrantMove::Use, to: GrantState::Standing, keeps: &["GR-1", "GR-8"] },
        Row { from: GrantState::Standing, by: GrantMove::Narrow, to: GrantState::Standing, keeps: &["GR-1"] },
        Row { from: GrantState::Standing, by: GrantMove::Widen, to: GrantState::Standing, keeps: &["GR-4", "GR-10"] },
        Row { from: GrantState::Standing, by: GrantMove::TakeBack, to: GrantState::Ended, keeps: &["GR-3", "GR-5", "GR-6"] },
        Row { from: GrantState::Standing, by: GrantMove::RunOut, to: GrantState::Ended, keeps: &["GR-7", "GR-9"] },
    ],
};

/// Step 3, 1.8, the second table: the one-time pass. The row "bound | (no take-back and no end by
/// time) | bound" is a row with no move, so it is written as the absence of any move out of
/// `Bound` but `Spend`.
pub static PASS_LIFE: Life<PassState, PassMove> = Life {
    of: "Grant, one-time pass, step 3 1.8",
    rows: &[
        Row { from: PassState::None, by: PassMove::Make, to: PassState::Live, keeps: &["OP-3"] },
        Row { from: PassState::Live, by: PassMove::Bind, to: PassState::Bound, keeps: &["OP-1", "OP-4"] },
        Row { from: PassState::Live, by: PassMove::Spend, to: PassState::Spent, keeps: &["OP-1"] },
        Row { from: PassState::Bound, by: PassMove::Spend, to: PassState::Spent, keeps: &["OP-1", "OP-4"] },
        Row { from: PassState::Live, by: PassMove::TakeBack, to: PassState::TakenBack, keeps: &["OP-2"] },
        Row { from: PassState::Live, by: PassMove::RunOut, to: PassState::Ended, keeps: &["OP-2"] },
    ],
};

/// Why `grant.grant` stays on one machine, in both kinds of vault (second pass, item 3).
pub const GRANT_ROWS_STAY: &str = "a view of the fold: in a rooted vault each machine makes it again from the log (GR-1, VA-12); \
     with no root there is one machine and nothing travels (step 2, 4.5 start C)";

/// Grant's kinds of row. A restore never rolls back live authority, so the live rows stand over an
/// image (step 1, 5 "Protections"; OP-2).
///
/// `grant.grant` stays on one machine (second pass; gate-j3-6). In a rooted vault its rows are a
/// view of the fold that every machine makes again from the log ("the fold view wins"), so sending
/// them costs a round and gives nothing; with no root there is one machine, no vault id, and
/// `receive` takes nothing. For an export this means the archive must carry the log, from which
/// the rows are made again; with no root there is no log and the rows are the state, so the
/// owner's archive must still carry them: it does (a kind that stays still lands from the owner's
/// own archive, replica-copies-11), but an image restored into an empty place leaves a kind that
/// stays out (grant-14).
///
/// Passes and guests travel: a pass row may run ahead of the part, and a row that arrives before
/// its act is inert until the act counts (ARCH-0097 1.4).
pub fn kinds() -> Vec<KindDecl> {
    let live = |mut k: KindDecl| {
        k.over_live = OverLive::Live;
        k
    };
    vec![
        // TRIAL[grant-14]: one travel class per kind; `grant.grant` is a view in a rooted vault and the state with no root, so an image restored into an empty place drops a vault-with-no-root's Grants.
        live(KindDecl::new(rows::KIND_GRANT, rows::TABLE_GRANT, Shape::Table).stays_on_one_machine(GRANT_ROWS_STAY)),
        live(KindDecl::new(rows::KIND_PASS, rows::TABLE_PASS, Shape::Table)),
        live(KindDecl::new(replay::KIND_NONCE, replay::TABLE_NONCE, Shape::Table).stays_on_one_machine(replay::NONCE_ROWS_STAY)),
        live(KindDecl::new(rows::KIND_GUEST, rows::TABLE_GUEST, Shape::Table)),
        // A Grant's last use travels: a use on any machine of the vault keeps its Grant from pausing on another.
        live(KindDecl::new(access::KIND_LAST_USE, access::TABLE_LAST_USE, Shape::Table)),
    ]
}
