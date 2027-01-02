//! The port `compute.rent`, version 1: how the scheduler asks ONE provider's pack for a quote, a box, its end, its
//! state and its meter. The scheduler offers the port and names the filler of every call; each operation answers
//! while the caller's body runs. `up_told` and `exec_told` go the other way, and the scheduler fills them itself.
//!
//! Both sides check who calls: a provider answers the pack `compute` alone, and the scheduler takes a word about a
//! create only from the pack that was asked for it, in that pack's own act.

use crate::seen::Blocked;
use crate::{
    Arch, BillUnit, Capacity, CashRisk, CodeTrust, ComputeSpec, FundingTier, IsolationTier,
    NetworkEgress, Os, PayerBinding, Revision, SettleBasis, Switch, TerminationMode, WorkloadKind,
    versioned,
};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::rows::scope::{Moment, Place};
use core_pack_api::rows::store::RowKey;
use serde::{Deserialize, Serialize};

/// Whom a request is about: the first field of every operation. The filler compares each part with its own row of the
/// account and answers nothing when one differs.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RequestCtx {
    pub v: u16,
    pub place: Place,
    pub provider: Name,
    pub account: Id,
    pub workspace: Id,
    pub project: Id,
    /// What the provider's pack answered for its account row when the Owner enrolled it: a changed row is another.
    pub binding_commit: Id,
    /// What the vault's tag on every resource is made from ([`crate::kit::label::vault_tag`]).
    pub scope: Id,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum ResourceKind {
    Box,
    Volume,
    Snapshot,
}

/// One thing a provider holds for us. A provider uses an id again: the incarnation tells the two apart.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResourceRef {
    pub kind: ResourceKind,
    /// The provider's own id.
    pub id: String,
    pub incarnation: String,
    /// The vault's tag it carries.
    pub owner_tag: String,
    pub create_key: Id,
    /// The effect it was made under, whose hold pays for it.
    pub original_effect: Id,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct QuoteAsk {
    pub v: u16,
    pub ctx: RequestCtx,
    pub spec: ComputeSpec,
    pub trust: CodeTrust,
    /// Empty: any.
    pub class: String,
    /// Empty: any.
    pub region: String,
    pub unit: BillUnit,
    pub funding: FundingTier,
    pub offers_max: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct QuoteReply {
    pub v: u16,
    pub capabilities: Caps,
    pub capacity: Vec<Capacity>,
    pub offers: Vec<ComputeOffer>,
    pub denials: Vec<Blocked>,
    pub as_of: Moment,
}

/// What a provider can do at all, for this account.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Caps {
    pub isolation: Vec<IsolationTier>,
    pub egress: Vec<NetworkEgress>,
    pub workloads: Vec<WorkloadKind>,
    pub arch: Vec<Arch>,
    pub os: Vec<Os>,
    pub devices: Vec<Name>,
    pub regions: Vec<String>,
    pub termination: Vec<TerminationMode>,
    pub settle: SettleBasis,
    pub run_ms_max: u64,
    pub storage_cap_bytes: Option<u64>,
    pub volumes: bool,
    pub exec: bool,
    pub warm_claim: bool,
    pub snapshot: bool,
}

/// One exact offer. What the Owner says yes to and what is rented is this value, byte for byte: its digest
/// ([`crate::kit::idem::offer_digest`]) names it, and another offer, a cheaper one too, is another offer.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ComputeOffer {
    pub v: u16,
    pub provider: Name,
    pub provider_pin: Id,
    pub account: Id,
    pub workspace: Id,
    pub project: Id,
    pub class: String,
    pub region: String,
    pub isolation: IsolationTier,
    pub preemptible: bool,
    pub egress: NetworkEgress,
    pub image: String,
    pub capacity: Capacity,
    pub unit: BillUnit,
    /// Everything it can cost until it is surely gone: what is held for it.
    pub maximum: u64,
    pub facts: OfferFacts,
    pub funding: FundingTier,
    pub cash: CashRisk,
    pub termination: TerminationMode,
    pub settle: SettleBasis,
    /// From the create to ready, at most; `None`: nobody proved one.
    pub start_bound_ms: Option<u64>,
    pub quoted_at: Moment,
    pub expires: Moment,
    /// The last moment a create may leave and still end in time.
    pub latest_accept: Moment,
    pub ends_at: Moment,
    /// The bucket and its period, and the line that pays: written in by the scheduler, absent from a provider.
    pub bucket: Option<(Id, Id)>,
    pub pay: Option<PayerBinding>,
}

/// What [`ComputeOffer::maximum`] is made of, and the tariff it was read from.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OfferFacts {
    pub run_max: u64,
    pub startup_max: u64,
    pub storage_max: u64,
    pub teardown_max: u64,
    /// The highest it can bill in one hour.
    pub peak_per_hour: u64,
    pub rounding_ms: u64,
    pub least_billed_ms: u64,
    pub vcpus: u32,
    pub slots: u32,
    pub tariff: Id,
    pub tariff_as_of: Moment,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Up {
    pub v: u16,
    pub ctx: RequestCtx,
    /// One key makes at most one box.
    pub create_key: Id,
    pub effect: Id,
    pub offer: ComputeOffer,
    pub spec: ComputeSpec,
    /// The pairing link a machine boots with; empty for a sandbox.
    pub link: Vec<u8>,
}

/// Each says one thing: a stop is no delete.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum DownAction {
    Stop,
    DeleteBox,
    DeleteVolume,
    DeleteSnapshot,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Down {
    pub v: u16,
    pub ctx: RequestCtx,
    pub op_id: Id,
    pub resource: ResourceRef,
    pub action: DownAction,
    /// A request that did not leave by then does not leave.
    pub not_after: Moment,
    /// The row that lets the data go, where there is no other copy of it.
    pub disposal_rev: Option<Revision>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LookUp {
    pub v: u16,
    pub ctx: RequestCtx,
    pub create_key: Id,
    /// The end it asks about, when it asks about one.
    pub op_id: Option<Id>,
    pub resource: Option<ResourceRef>,
    /// What the scheduler was told of the create, when it was told.
    pub up_told: Option<UpOutcome>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LookupReply {
    pub v: u16,
    pub state: RentState,
    pub as_of: Moment,
    /// The listing it was read from was whole.
    pub whole: bool,
    /// The digest of the provider's answer.
    pub evidence: Id,
}

/// The state of one box, volume or snapshot at its provider. `Gone` and `NeverCreated` are said on proof alone.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum RentState {
    /// The create or the end was journalled, and nothing is known of it.
    Requested,
    Starting {
        resource: ResourceRef,
    },
    Up {
        resource: ResourceRef,
        address: String,
        started_at: Moment,
    },
    Stopping {
        resource: ResourceRef,
    },
    /// Stopped and held: its disk still bills.
    Stopped {
        resource: ResourceRef,
        since: Moment,
    },
    /// The provider took it away.
    TakenAway {
        resource: ResourceRef,
        at: Moment,
    },
    Gone {
        at: Moment,
        billed_ms: Option<u64>,
    },
    NeverCreated,
    /// The provider refused, and made nothing.
    Refused {
        word: Name,
    },
    CannotTell {
        word: Name,
    },
}

/// One page of the meter of ONE account.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MeterAsk {
    pub v: u16,
    pub ctx: RequestCtx,
    pub period: Id,
    pub period_start: Moment,
    /// The last reading kept.
    pub after_sequence: u64,
    /// Empty: the first page.
    pub cursor: String,
}

/// A reading counts only once every page of it was read and each said `whole`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MeterPage {
    pub v: u16,
    pub sequence: u64,
    pub as_of: Moment,
    /// Every charge up to here is posted and final, as the provider itself certifies. Never worked out from a clock.
    pub through: Moment,
    pub funds: Vec<FundReading>,
    pub postings: Vec<PostingObs>,
    pub quota: Vec<QuotaReading>,
    pub boxes: Vec<BoxObs>,
    pub volumes: Vec<VolumeObs>,
    pub flags: Vec<Name>,
    pub cash: CashRisk,
    pub auto_top_up: Switch,
    pub tariff: Id,
    pub whole: bool,
    pub next: Option<String>,
    pub evidence: Id,
}

/// One tranche of a balance as the provider states it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FundReading {
    pub tranche: String,
    pub unit: BillUnit,
    pub granted: Option<u64>,
    pub remaining: Option<u64>,
    /// The place in the order the provider draws them down, from 1.
    pub drain_order: u16,
    pub ends_at: Option<Moment>,
}

/// One charge the provider posted.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PostingObs {
    /// The provider's id of it: a charge read twice counts once.
    pub id: String,
    /// The lease label it is billed under; empty when it names none.
    pub lease_tag: String,
    pub unit: BillUnit,
    pub amount: u64,
    pub at: Moment,
    pub settled: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct QuotaReading {
    pub name: Name,
    pub used: u64,
    pub limit: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum BoxPhase {
    Starting,
    Running,
    Stopped,
    Deleting,
    Unknown,
}

/// One box of an account, ours or not: the labels say which.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BoxObs {
    pub id: String,
    pub incarnation: String,
    pub vault_tag: String,
    pub lease_tag: String,
    pub class: String,
    pub region: String,
    pub phase: BoxPhase,
    pub created_at: Option<Moment>,
    pub last_activity: Option<Moment>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct VolumeObs {
    pub id: String,
    pub incarnation: String,
    pub vault_tag: String,
    pub lease_tag: String,
    pub bytes: u64,
    /// The size the provider holds it to, when it holds it to one.
    pub bytes_max: Option<u64>,
    /// `None`: the provider does not say.
    pub mounted: Option<bool>,
    pub scratch: bool,
    pub created_at: Option<Moment>,
    pub last_used_at: Option<Moment>,
}

/// One command inside a box. It carries no environment: a secret has no field to stand in.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExecAsk {
    pub v: u16,
    pub ctx: RequestCtx,
    pub resource: ResourceRef,
    pub lease_rev: Revision,
    pub op_id: Id,
    pub command: Vec<String>,
    pub cwd: String,
    pub timeout_ms: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExecRead {
    pub v: u16,
    pub ctx: RequestCtx,
    pub resource: ResourceRef,
    pub exec_id: Id,
    pub from: u64,
    pub len: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ExecState {
    Asked,
    Running,
    Exited,
    TimedOut,
    /// It was refused, and nothing ran.
    Refused,
    CannotTell,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExecSeen {
    pub v: u16,
    pub exec_id: Id,
    pub state: ExecState,
    pub exit: Option<i32>,
    pub took_ms: Option<u64>,
    /// The stretch of output asked for, and where it starts.
    pub from: u64,
    pub out: Vec<u8>,
    /// The length of the whole output so far.
    pub out_len: u64,
}

/// One warm box taken for an order. The generation is the one it was cleaned at: a slot used since is another.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WarmClaim {
    pub v: u16,
    pub ctx: RequestCtx,
    pub create_key: Id,
    pub effect: Id,
    pub offer: ComputeOffer,
    pub spec: ComputeSpec,
    pub slot: ResourceRef,
    pub generation: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SnapshotAsk {
    pub v: u16,
    pub ctx: RequestCtx,
    pub op_id: Id,
    pub resource: ResourceRef,
    pub label: String,
    pub keep_until: Moment,
}

/// What became of a create that was journalled.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum UpOutcome {
    /// It did not leave, or was surely not taken.
    DefinitelyUnsent,
    Sent,
    /// It may have been taken.
    NotConfirmed,
    /// The provider refused for good, and made nothing.
    RejectedFinal,
}

/// The provider's word on a create. It frees no money: only the issuer's own close of the hold does.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct UpTold {
    pub v: u16,
    pub ctx: RequestCtx,
    pub create_key: Id,
    pub effect: Id,
    pub offer_digest: Id,
    pub intent_id: Id,
    pub outcome: UpOutcome,
    /// Why, for any outcome but [`UpOutcome::Sent`].
    pub word: Option<Name>,
    /// What was made, when the answer named it.
    pub resource: Option<ResourceRef>,
    pub as_of: Moment,
    pub evidence: Id,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExecTold {
    pub v: u16,
    pub ctx: RequestCtx,
    pub lease_key: RowKey,
    pub exec_id: Id,
    pub state: ExecState,
    pub exit: Option<i32>,
    pub took_ms: Option<u64>,
    pub out_len: u64,
    pub evidence: Id,
}

/// The scheduler's answer to a word told: `false` when it held it already.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Ack {
    pub v: u16,
    pub recorded: bool,
}

versioned!(
    RequestCtx,
    QuoteAsk,
    QuoteReply,
    ComputeOffer,
    Up,
    Down,
    LookUp,
    LookupReply,
    MeterAsk,
    MeterPage,
    ExecAsk,
    ExecRead,
    ExecSeen,
    WarmClaim,
    SnapshotAsk,
    UpTold,
    ExecTold,
    Ack,
);

/// The forms of the operations every provider fills: `quote`, `up`, `down`, `look_up` and `meter`.
pub fn walk_box<W: core_pack_api::FormWalker>(w: &mut W) {
    use crate::names::form;
    w.form::<QuoteAsk>(form::QUOTE_ASK);
    w.form::<QuoteReply>(form::QUOTE_REPLY);
    w.form::<Up>(form::UP);
    w.form::<RentState>(form::RENT_STATE);
    w.form::<Down>(form::DOWN);
    w.form::<LookUp>(form::LOOK_UP);
    w.form::<LookupReply>(form::LOOKUP_REPLY);
    w.form::<MeterAsk>(form::METER_ASK);
    w.form::<MeterPage>(form::METER_PAGE);
}

/// The forms of `exec` and `exec_read`, for a provider that fills them.
pub fn walk_exec<W: core_pack_api::FormWalker>(w: &mut W) {
    use crate::names::form;
    w.form::<ExecAsk>(form::EXEC_ASK);
    w.form::<ExecRead>(form::EXEC_READ);
    w.form::<ExecSeen>(form::EXEC_SEEN);
}
