//! The lane economy (`lane`): who may take the next claim on a lane's compute, and for how many seconds.
//!
//! A lane is a project where the Owner set `lane.allowance`. A period's allowance of seconds is divided among the
//! seated families ([`division`], [`policy`]); an arm must earn each next rung ([`arm`]); a forecast is scored
//! ([`forecast_score`]). A host adds the pack with [`declaration`] and [`body`].
//!
//! NOT BUILT: the claim (a hold in seconds on a line of the core, need G57) with its cancel, settle and sweep. The
//! pure rules a claim will call are here already ([`room`], [`cohort`]).

pub mod arm;
mod body;
pub mod cohort;
mod declaration;
pub mod division;
pub mod forecast_score;
pub mod forms;
pub mod policy;
pub mod room;

#[cfg(test)]
mod tests;

pub use body::{LaneBody, offer_of_machine};
pub use declaration::{VERSION, declaration};

use core_pack_api::FormWalker;
use core_pack_api::base::register::Name;

/// The project's own read of its seats, by which a review is told the lane's lead.
pub(crate) const PROJECT_READ_SEATS: Name = Name::new("project.read_seats");
/// Project's read of a project's parents, nearest first: a seat's family is checked by it.
pub(crate) const PROJECT_READ_PARENT_CHAIN: Name = Name::new("project.read_parent_chain");

/// The pack's own name: every name it declares sits under it.
pub const PACK: Name = Name::new("lane");

/// Its kinds of row: each a plain table of its own name, every row at the lane's place.
pub mod kinds {
    use core_pack_api::base::register::Name;
    /// One period of one lane: the policy as it stood at the mint, the division, its bounds and its digest.
    pub const PERIOD: Name = Name::new("lane.period");
    /// A family's seat and its track.
    pub const SEAT: Name = Name::new("lane.seat");
    /// One experiment: its contract and runner as fixed at the admit, its rungs, each rung's forecast and outcome.
    pub const ARM: Name = Name::new("lane.arm");
    /// One claim. READ ONLY in this build (the forecast's late rule and the tallies read it); the verb that writes
    /// it waits for need G57.
    pub const CLAIM: Name = Name::new("lane.claim");
    /// An independent check of one rung.
    pub const REVIEW: Name = Name::new("lane.review");
    /// The proposed ceilings of the families for one period of one lane (#10524): one row, a later one replaces it.
    pub const PROPOSAL: Name = Name::new("lane.proposal");
    /// One thing a lead or an Owner should learn (#10468).
    pub const NOTICE: Name = Name::new("lane.notice");
}

/// Its verbs. Each is also the power a caller's Grant must name.
pub mod verbs {
    use core_pack_api::base::register::Name;
    pub const GET: Name = Name::new("lane.get");
    pub const PREVIEW: Name = Name::new("lane.preview");
    pub const ARM_LIST: Name = Name::new("lane.arm.list");
    pub const FORECAST_SCORE: Name = Name::new("lane.forecast.score");
    pub const SEAT: Name = Name::new("lane.family.seat");
    pub const UNSEAT: Name = Name::new("lane.family.unseat");
    pub const PROPOSE: Name = Name::new("lane.plan.propose");
    pub const ADMIT: Name = Name::new("lane.arm.admit");
    pub const FORECAST: Name = Name::new("lane.arm.forecast");
    pub const KILL: Name = Name::new("lane.arm.kill");
    pub const HOLD: Name = Name::new("lane.arm.hold");
    pub const INVALID: Name = Name::new("lane.arm.invalid");
    pub const PROMOTE: Name = Name::new("lane.arm.promote");
    pub const REVIEW_SETTLE: Name = Name::new("lane.review.settle");
}

/// Its jobs; each is also a write verb of the same name.
pub mod jobs {
    use core_pack_api::base::register::Name;
    /// Armed for one arm by `lane.arm.promote`: writes a notice when no review settled the rung in time (#10468).
    pub const REVIEW_OVERDUE: Name = Name::new("lane.review.overdue");
}

/// The port it offers and fills itself: one read that another pack's body calls.
pub mod ports {
    use core_pack_api::base::register::Name;
    /// What part of its allowance the lane of a project has used in its running period: request `forms::Runs`, which names
    /// the place it asks for, answer `Option<forms::ShareUsed>`, where `None` says that no allowance is set there. The
    /// port, its one operation and the entry that fills it have this one name.
    pub const SHARE_USED: Name = Name::new("lane.share_used");
}

/// Its hook before the two placing verbs of `gpu`.
pub mod hooks {
    use core_pack_api::base::register::Name;
    pub const MANAGED_OFFER: Name = Name::new("lane.managed_offer");
}

/// The names of the pack `gpu` this pack leans on.
// NAMES[gpu-jobs]: from the published names of `gpu` (its fifteenth issue).
pub mod gpu {
    use core_pack_api::base::register::Name;
    pub const ORDER_PLACE: Name = Name::new("gpu.order.place");
    pub const ORDER_PLACE_OPEN: Name = Name::new("gpu.order.place_open");
}

/// Its Setting keys: the policy of a lane, at the lane's project; and the one list of managed offers, at the vault.
pub mod keys {
    use core_pack_api::base::register::Name;
    /// The offers this lane manages: each must also stand in [`MANAGED_OFFERS`].
    pub const OFFERS: Name = Name::new("lane.offers");
    /// Every offer any lane of the vault manages: ONE list, at the vault and nowhere else. The hook judges every order
    /// by it, whatever the order's place.
    pub const MANAGED_OFFERS: Name = Name::new("lane.managed_offers");
    pub const PERIOD: Name = Name::new("lane.period");
    pub const ALLOWANCE: Name = Name::new("lane.allowance");
    pub const RUNGS: Name = Name::new("lane.rungs");
    pub const PINNED: Name = Name::new("lane.pinned");
    pub const PINNED_TRACK: Name = Name::new("lane.pinned.track");
    pub const SEAT_CAP: Name = Name::new("lane.seat_cap");
    pub const PINNED_SEAT_CAP: Name = Name::new("lane.pinned_seat_cap");
    pub const FLOOR_ARMS: Name = Name::new("lane.floor.arms");
    pub const RESERVE: Name = Name::new("lane.reserve");
    pub const NEW_IDEA_SLOTS: Name = Name::new("lane.new_idea.slots");
    pub const NEW_IDEA_PERIODS: Name = Name::new("lane.new_idea.periods");
    pub const RULE: Name = Name::new("lane.rule");
    pub const WINDOW_PERIODS: Name = Name::new("lane.window_periods");
    pub const POSTERIOR_SLOTS: Name = Name::new("lane.posterior.slots");
    pub const POSTERIOR_EVIDENCE: Name = Name::new("lane.posterior.evidence");
    pub const RUNNING_PER_FAMILY: Name = Name::new("lane.running_per_family");
    pub const REVIEW_SECONDS: Name = Name::new("lane.review.seconds");
    pub const FORECAST_REQUIRED: Name = Name::new("lane.forecast.required");
    pub const FORECAST_SCORE_AFTER: Name = Name::new("lane.forecast.score_after");
    pub const HOLD_TTL: Name = Name::new("lane.hold_ttl");
    pub const REVIEW_OVERDUE_AFTER: Name = Name::new("lane.review.overdue_after");
}

/// The one effect its writes reach: rows of its own tables change. Unguarded.
pub const EFFECT_ROWS: Name = Name::new("lane.rows");

/// The words a done act's receipt can end in.
pub mod receipts {
    use core_pack_api::base::register::Name;
    /// A review is overdue: the job wrote a notice.
    pub const REVIEW_OVERDUE: Name = Name::new("lane.review_overdue");
    pub const ALL: &[Name] = &[REVIEW_OVERDUE];
}

/// The words a refusal of this pack can end in.
pub mod words {
    use core_pack_api::base::register::Name;
    pub const INPUT_UNREADABLE: Name = Name::new("lane.input_unreadable");
    pub const NO_SUCH_ENTRY: Name = Name::new("lane.no_such_entry");
    /// No `lane.allowance` is set at the call's place: set it, and `lane.period`.
    pub const NO_LANE: Name = Name::new("lane.no_lane");
    /// A key's value is outside its range; the refusal's detail names the key.
    pub const POLICY_REFUSED: Name = Name::new("lane.policy_refused");
    /// The seats in force are more than `lane.seat_cap` (or `lane.pinned_seat_cap`, `lane.new_idea.slots`) lets a lead fill.
    pub const NO_SEAT_FREE: Name = Name::new("lane.no_seat_free");
    /// A seat past the cap of the pinned track is given by a holder of the act power of `lane.family.seat` (every Owner,
    /// or anyone an Owner gave it to); the word keeps its first name.
    pub const PINNED_SEAT_IS_OWNERS: Name = Name::new("lane.pinned_seat_is_owners");
    pub const NO_SUCH_SEAT: Name = Name::new("lane.no_such_seat");
    /// The family holds a seat on another track.
    pub const SEAT_STANDS: Name = Name::new("lane.seat_stands");
    pub const NO_SUCH_ARM: Name = Name::new("lane.no_such_arm");
    /// No first allowance fits the period's room now: the refusal names the short pool and the largest amount that fits.
    /// Or a proposed share is larger than the lane's own allowance: it names the family and that.
    pub const NO_ROOM: Name = Name::new("lane.no_room");
    /// The division of a period was refused (too many seats, a pool short).
    pub const DIVISION_REFUSED: Name = Name::new("lane.division_refused");
    /// The shape of an admit, a forecast, a verdict or a review is outside its bounds.
    pub const ARM_SHAPE: Name = Name::new("lane.arm_shape");
    /// The admit breaks a rule of the family's arms (the contract, the seat, the superseded arm).
    pub const ADMIT_REFUSED: Name = Name::new("lane.admit_refused");
    /// The rung or the arm is not in a state that takes this write.
    pub const RUNG_STATE: Name = Name::new("lane.rung_state");
    /// A forecast after a claim was made at that rung (#10437).
    pub const FORECAST_LATE: Name = Name::new("lane.forecast_late");
    /// A second, different forecast for a rung that holds one.
    pub const FORECAST_REFUSED: Name = Name::new("lane.forecast_refused");
    /// A review by one of the actors who may not confirm the rung.
    pub const REVIEWER_NOT_INDEPENDENT: Name = Name::new("lane.reviewer_not_independent");
    /// An order on an offer `lane.offers` names that is no claim of that lane.
    pub const OFFER_MANAGED: Name = Name::new("lane.offer_managed");
    /// An offer `lane.offers` names that `lane.managed_offers` at the vault does not hold: no lane manages it.
    pub const OFFER_MANAGED_BY_NO_LANE: Name = Name::new("lane.offer_managed_by_no_lane");
    /// `lane.managed_offers` at the vault stands as its strictest (a slot that could not be read, or two heads of it at
    /// the vault): every offer is managed, and an order with no claim is skipped.
    pub const MANAGED_OFFERS_NOT_READ: Name = Name::new("lane.managed_offers_not_read");
    /// A seat names an id that is no project under the lane's project.
    pub const FAMILY_NOT_UNDER_LANE: Name = Name::new("lane.family_not_under_lane");
    /// The seats of the lane's project could not be read: a review is not confirmed unread.
    pub const SEATS_UNREADABLE: Name = Name::new("lane.seats_unreadable");
    /// A stored row of the pack's own kind does not read in its form: the refusal names the kind and the count.
    pub const ROW_UNREADABLE: Name = Name::new("lane.row_unreadable");
    pub const ALL: &[Name] = &[
        INPUT_UNREADABLE, NO_SUCH_ENTRY, NO_LANE, POLICY_REFUSED, NO_SEAT_FREE, PINNED_SEAT_IS_OWNERS, NO_SUCH_SEAT, SEAT_STANDS, NO_SUCH_ARM, NO_ROOM, DIVISION_REFUSED,
        ARM_SHAPE, ADMIT_REFUSED, RUNG_STATE, FORECAST_LATE, FORECAST_REFUSED, REVIEWER_NOT_INDEPENDENT, OFFER_MANAGED,
        OFFER_MANAGED_BY_NO_LANE, MANAGED_OFFERS_NOT_READ, FAMILY_NOT_UNDER_LANE, SEATS_UNREADABLE, ROW_UNREADABLE,
    ];
}

/// The compiled body a host adds beside [`declaration`].
pub fn body() -> LaneBody {
    LaneBody::new()
}

/// Every form of the pack's verbs, for the door.
pub fn forms<W: FormWalker>(w: &mut W) {
    forms::walk(w)
}

/// Every purpose the pack fingerprints under, once.
pub mod purposes {
    use core_pack_api::base::fingerprint::Purpose;
    pub use crate::cohort::{PURPOSE_COHORT_BLOCK, PURPOSE_COHORT_SEED_COMMIT};
    pub use crate::division::PURPOSE_POSTERIOR_DRAW;
    pub use crate::room::PURPOSE_MARKET_RULE;
    /// The id of a lane: of the place its Settings sit at.
    pub const LANE: Purpose = Purpose::new("lane.lane_id");
    /// The id of a family's seat: of the lane and the family.
    pub const SEAT: Purpose = Purpose::new("lane.seat_id");
    /// The id of an arm: of the lane, the family and the contract it pins (and the arm it supersedes).
    pub const ARM: Purpose = Purpose::new("lane.arm_id");
    /// The digest of a period: of its division.
    pub const PERIOD_DIGEST: Purpose = Purpose::new("lane.period_digest");
    pub const ALL: &[Purpose] = &[PURPOSE_POSTERIOR_DRAW, PURPOSE_MARKET_RULE, PURPOSE_COHORT_SEED_COMMIT, PURPOSE_COHORT_BLOCK, LANE, SEAT, ARM, PERIOD_DIGEST];
}
