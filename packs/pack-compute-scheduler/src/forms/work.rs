//! The attempts, the leases and what stands at a provider.

use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::rows::scope::{Moment, Place};
use forms_compute::rent::{ComputeOffer, ExecState, RentState, ResourceRef};
use forms_compute::{
    AttemptKey, AttemptPhase, BillUnit, CodeTrust, DenialAt, IsolationTier, MeterLink, Revision,
    WorkRequest,
};
use serde::{Deserialize, Serialize};

/// One attempt of one order (`compute.permit`, by [`AttemptKey`]): the one row that says what may be asked for it. It
/// holds the order itself.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PermitRow {
    pub key: AttemptKey,
    pub work: WorkRequest,
    /// Worked out at the submit, from who called it and how.
    pub trust: CodeTrust,
    /// Counts the choices of this attempt: each denial starts another round.
    pub round: u32,
    pub phase: AttemptPhase,
    /// Counts the writes of the order by the one who placed it.
    pub order_version: u64,
    pub draw_rule_rev: Revision,
    pub actor: Id,
    pub beneficiary: Id,
    pub submitted_at: Moment,
    pub since: Moment,
    /// The exact offer of this round, with its bucket and its line.
    pub plan: Option<ComputeOffer>,
    pub effect: Option<Id>,
    /// The shared balances, quotas and storage caps this round holds, in order.
    pub domains: Vec<Id>,
    pub meter: Option<MeterLink>,
    pub yes: Option<Revision>,
    pub rejected: Vec<DenialAt>,
    /// It was cancelled while something may stand: it ends, and asks for nothing more.
    pub cancel: Option<Name>,
}

/// Which of the two ways an attempt went (`compute.route`, by [`AttemptKey`]). It is written once, before anything is
/// asked.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RouteRow {
    pub key: AttemptKey,
    pub to: Route,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Route {
    /// An order of the pack `gpu`, on the machine chosen.
    LocalGpu {
        gpu_order: Id,
        machine: Id,
    },
    RemoteCompute {
        permit_round: u32,
    },
}

/// The Owner's one yes to one exact offer (`compute.cash_yes`, by attempt and round).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CashYesRow {
    pub key: AttemptKey,
    pub round: u32,
    pub offer_digest: Id,
    pub effect: Id,
    pub owner: Id,
    /// The act that asked.
    pub request_act: Id,
    pub answerers: Vec<Id>,
    pub expires: Moment,
    /// The act that used it up.
    pub consumed_by: Option<Id>,
}

/// What was rented, for whom (`compute.lease`, by lease). Written once.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LeaseRow {
    pub lease: Id,
    pub key: AttemptKey,
    pub round: u32,
    pub effect: Id,
    pub create_key: Id,
    /// Whom it is for.
    pub holder: Id,
    pub provider: Name,
    pub account: Id,
    pub class: String,
    pub region: String,
    pub isolation: IsolationTier,
    pub unit: BillUnit,
    pub maximum: u64,
    pub purpose: String,
    pub made_at: Moment,
    /// Nothing moves it: it is gone by then.
    pub stop_by: Moment,
}

/// Where a lease stands (`compute.lease_state`, under its lease).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LeaseStateRow {
    pub lease: Id,
    pub state: RentState,
    pub started_at: Option<Moment>,
    /// The last use by the one it is for. No meter and no poll moves it.
    pub last_used: Moment,
    pub done: bool,
    /// Why it is being ended.
    pub ending: Option<Name>,
}

/// One command of a lease (`compute.exec`, under its lease), by the id its provider knows it by ([`crate::body::exec_id`]). Its output is the provider's to keep.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExecRow {
    pub lease: Id,
    pub exec_id: Id,
    pub asked_by: Id,
    pub asked_at: Moment,
    /// Until when it may run: as long as its end is not told, the box is in use.
    pub until: Moment,
    pub state: ExecState,
    pub exit: Option<i32>,
    pub took_ms: Option<u64>,
    pub out_len: u64,
}

/// What one create may have made and may cost (`compute.box_usage`, by create). It outlives the lease, and is no
/// content: a lease that is erased leaves it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BoxUsageRow {
    pub create_key: Id,
    pub effect: Id,
    pub lease: Id,
    pub key: AttemptKey,
    pub provider: Name,
    pub account: Id,
    pub billing_domain: Id,
    pub storage_domain: Id,
    pub quota_domain: Id,
    pub unit: BillUnit,
    /// What is held for it until it is closed.
    pub maximum: u64,
    pub peak_per_hour: u64,
    pub vcpus: u32,
    pub slots: u32,
    pub resource: Option<ResourceRef>,
    /// A machine of the vault that runs in it, which is then no owned one.
    pub machine: Option<Id>,
    pub made_at: Moment,
    pub stop_by: Moment,
    /// The policy it was made under.
    pub policy: Revision,
    /// When the provider proved it gone.
    pub gone_at: Option<Moment>,
    pub billed_ms: Option<u64>,
    /// What the provider asks for it, as far as it said so.
    pub invoice: Option<Invoice>,
    pub closed: Option<Closed>,
}

/// What a create comes to by the provider's own word: the sum of what it posted under the lease's label, or its
/// tariff over the time it billed. The issuer charges the hold with the last one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Invoice {
    pub amount: u64,
    /// Nothing more is posted for it: the box is gone, and every charge up to its end is final.
    pub last: bool,
    pub as_of: Moment,
    pub evidence: Id,
}

/// How the issuer closed the hold of a create.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Closed {
    /// It was proved that nothing was sent or made.
    Returned { at: Moment },
    /// The Gate says that a hold was charged and not how much of it: this is the whole of what was held, which counts
    /// against the balance until a reading holds the charge itself.
    Charged { at: Moment, amount: u64 },
}

/// One volume or snapshot (`compute.volume_usage`, by storage domain, id and incarnation).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct VolumeUsageRow {
    pub storage_domain: Id,
    pub provider: Name,
    pub account: Id,
    pub resource: ResourceRef,
    /// The most it was seen at, or is held to by the provider.
    pub peak_bytes: u64,
    pub phase: VolumePhase,
    pub scratch: bool,
    pub mounted: Option<bool>,
    pub made_at: Option<Moment>,
    pub last_used_at: Option<Moment>,
    pub seen_at: Moment,
    pub word: Option<Name>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum VolumePhase {
    Planned,
    Creating,
    Mounted,
    Detached,
    /// Held on purpose: it is no scratch.
    Retained,
    ReapDue,
    Deleting,
    Gone,
    Doubt,
    Quarantined,
}

/// A thing under the vault's tag that no row knows (`compute.unknown`, by storage domain, id and incarnation).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct UnknownRow {
    pub provider: Name,
    pub account: Id,
    pub billing_domain: Id,
    pub storage_domain: Id,
    pub resource: ResourceRef,
    pub bytes: u64,
    pub first_seen: Moment,
    pub last_seen: Moment,
    /// The Owner let it go, and its delete was asked for.
    pub let_go: bool,
}

/// One thing the Owner should read (`compute.notice`, by what it is about and its word).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NoticeRow {
    pub about: Id,
    pub place: Place,
    pub word: Name,
    pub provider: Option<Name>,
    pub account: Option<Id>,
    pub first_at: Moment,
    pub last_at: Moment,
}
