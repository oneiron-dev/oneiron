//! The forms of a compute order and of the port `compute.rent`: what a workload needs of a place to run, the exact
//! offer of a provider, the lease and its meter, and what the scheduler answers. `pack-compute-scheduler` is the
//! publisher, and no other crate spells a type of it. Postcard, the fields and the cases in the order written here.
//!
//! - this page: what a workload needs, how it is paid for, and the keys and phases of one attempt;
//! - [`rent`]: the port between the scheduler and a provider's pack;
//! - [`seen`]: the inputs and the answers of the scheduler's own verbs;
//! - [`names`]: every name this crate publishes;
//! - [`kit`]: pure helpers a provider and the scheduler must do alike (labels, ids, money, moments, paths).
//!
//! A form that crosses a pack or is a verb's whole input or answer carries its version `v` first and is read with
//! [`read_whole`]: its own version, its own bytes and nothing after them. A field is never added at the end of a form
//! that stands inside another one: a change is a new version, or a new form or operation beside the old. Each form
//! keeps its bytes in `kept_bytes.tsv`, where a line is added and none is ever changed (`tests/kept_bytes.rs`).

use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::rows::scope::{Moment, Place};
use core_pack_api::rows::store::RowKey;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

pub mod kit;
pub mod names;
pub mod rent;
pub mod seen;

pub use forms_gpu::{DeviceClaim, Limits, OrderClass, Request, Sharing, Tool};

/// The version of every form of this crate that says one.
pub const V1: u16 = 1;

/// A form that says its version in its first field.
pub trait Versioned: Serialize + DeserializeOwned {
    fn v(&self) -> u16;
}

macro_rules! versioned {
    ($($form:ty),+ $(,)?) => {
        $(impl $crate::Versioned for $form { fn v(&self) -> u16 { self.v } })+
    };
}
pub(crate) use versioned;

/// The one way a form of this crate is written.
pub fn encode<T: Serialize>(form: &T) -> Vec<u8> {
    postcard::to_allocvec(form).expect("a form is plain data")
}

/// The form these bytes are: no byte after it, and written exactly as [`encode`] writes it (a number has one spelling).
pub fn read_exact<T: Serialize + DeserializeOwned>(bytes: &[u8]) -> Option<T> {
    let (form, rest) = postcard::take_from_bytes::<T>(bytes).ok()?;
    (rest.is_empty() && encode(&form) == bytes).then_some(form)
}

/// As [`read_exact`], for a form that says its version: a version this crate does not hold is no form.
pub fn read_whole<T: Versioned>(bytes: &[u8]) -> Option<T> {
    read_exact::<T>(bytes).filter(|form| form.v() == V1)
}

/// What one workload needs of the place it runs in.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ComputeSpec {
    /// Threads, memory, disk, devices, tools, and whether it takes the machine whole.
    pub resources: Request,
    pub ext: SpecExt,
}

/// What an order for a machine does not say: the fence, the network, the data and the time.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SpecExt {
    /// Matched exactly. The tiers have no order: a dedicated machine is no fence around foreign code.
    pub isolation_tier: IsolationTier,
    pub preemptible: Preemptible,
    /// `None`: any start will do. `Some(0)`: ready now.
    pub cold_start_ms_max: Option<u64>,
    pub network_egress: NetworkEgress,
    pub workload_kind: WorkloadKind,
    pub arch: Arch,
    pub os: Os,
    /// A neutral image key; empty takes the provider's default. A key a provider's table does not map is a blocker.
    pub image: String,
    pub volume_mounts: Vec<VolumeMount>,
    /// Disk that ends with the lease, beside `resources.disk_mib`.
    pub scratch_mib: u64,
    /// One of [`names::data`]; the caller says it, and nothing is assumed in its place.
    pub data_class: Name,
    /// The hard cutoff of the run, above 0.
    pub run_ms: u64,
    /// How long the outputs are kept after the run.
    pub keep_ms: u64,
    pub ready_by: Option<Moment>,
    /// The absolute end: work that is resumed does not move it.
    pub deadline: Moment,
}

/// The fence around a workload. Equal or not: no tier is "at least" another.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum IsolationTier {
    MicroVm,
    Container,
    InProgram,
    /// A machine of its own, which says where it runs and fences nothing inside.
    DedicatedVm,
    /// No fence: the vault's own code on an owned machine alone.
    Host,
}

/// Whether the provider may take the machine back.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Preemptible {
    Required,
    Allowed,
    Forbidden,
}

/// What a workload may reach. Matched exactly: an allowlist is never met by an open network.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum NetworkEgress {
    None,
    Relay,
    Allowlist { policy: Id, revision: Id },
    Direct,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum WorkloadKind {
    BatchJob,
    InteractiveSandbox,
    WarmPoolSlot,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Arch {
    Any,
    X86_64,
    Aarch64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Os {
    Any,
    Linux,
    Macos,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct VolumeMount {
    /// The volume, or the key of the one to make when `scratch`.
    pub volume: Id,
    pub version: Id,
    /// A path inside the guest, as [`kit::whole::guest_path`] takes it.
    pub target: String,
    pub mode: MountMode,
    /// Made for this lease, held by nobody else, and deleted once idle.
    pub scratch: bool,
    /// The most it may grow; 0 for [`MountMode::ReadOnly`].
    pub write_growth_mib: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum MountMode {
    ReadOnly,
    ReadWrite,
}

/// Whose code runs. Worked out from where the pinned workload came from; no caller says it of its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum CodeTrust {
    Own,
    Foreign,
}

/// One attempt of one order, as the scheduler matches it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkRequest {
    pub v: u16,
    pub order: Id,
    pub attempt: u32,
    /// The pinned workload.
    pub workload_pin: Id,
    pub spec: ComputeSpec,
    pub limits: Limits,
    pub class: OrderClass,
    /// The standing draw rule, or the explicit authorization, it draws under.
    pub draw_rule: Id,
    /// A short label for the reader of a list; no secret and no content.
    pub purpose: String,
    pub output_to: Option<Id>,
}

/// What a machine or a class has, as a workload is matched against it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Capacity {
    pub threads: u32,
    pub memory_mib: u64,
    pub disk_mib: u64,
    pub devices: Vec<DeviceSlot>,
    pub tools: Vec<Tool>,
    pub arch: Arch,
    pub os: Os,
    /// Nothing else runs there: it can be taken whole.
    pub empty: bool,
}

/// One device of a [`Capacity`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeviceSlot {
    pub id: String,
    pub kind: Name,
    pub memory_mib: u64,
    pub free_mib: u64,
    pub features: Vec<String>,
    pub shareable: bool,
    /// A workload that takes the device alone is on it.
    pub held_alone: bool,
    /// How many share it now.
    pub sharers: u32,
}

/// Who ends a lease when nobody else does.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum TerminationMode {
    /// The provider takes the cutoff and the delete with the create.
    ProviderHardEnd { run_ms: u64 },
    /// The provider stops an idle box and deletes a stopped one; the scheduler's own armed end stands beside it.
    IdleStopPlusArmedGuard {
        idle_stop_ms: u64,
        delete_after_stop_ms: u64,
    },
    /// The scheduler's armed end alone: for credit, and where the Owner allowed it for the account.
    ArmedGuardOptIn { guard_every_ms: u64 },
}

/// What the final charge of a lease is read from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum SettleBasis {
    /// The provider posts the charge of each lease.
    PerEffectPosting,
    /// It posts none: the pinned tariff over the provider's own clock, rounded up, and never above what was held.
    TariffTimesProviderClock,
}

/// The sort of money a bucket holds.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum FundingTier {
    /// An owned machine.
    FreeLocal,
    GrantPool {
        period_end: Moment,
    },
    FreeMonthly {
        resets_day: u8,
        period_end: Moment,
    },
    PromoGrant {
        expires_at: Moment,
        sku_policy: Name,
    },
    PrepaidCredit {
        auto_top_up_must_be_off: bool,
    },
    /// Never chosen by the scheduler: the Owner pays each one himself.
    OnDemandCash {
        billing_stop_proved: bool,
    },
}

/// The class of a unit, in the words of the lines of the core.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum BillUnitClass {
    Credit,
    ComputeSeconds,
    Cash,
}

/// The unit an amount is in. Two amounts are compared only when both parts are equal: a name alone proves no class.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct BillUnit {
    pub class: BillUnitClass,
    pub name: Name,
}

/// Whether using an account can cost money. What nobody can say is not "impossible".
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum CashRisk {
    Impossible,
    Possible,
    Unknown,
}

/// A switch at a provider, as its own answer shows it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Switch {
    Off,
    On,
    Unknown,
}

/// Where the pack that fills the port came from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum FillerTrust {
    /// Linked into this build.
    Linked,
    /// Installed while the vault runs, by its pin.
    External,
}

/// How a bucket's balance is known.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum MeterSource {
    Live,
    Lagging {
        lag_ms: u64,
    },
    /// The Owner's word; the account is then used by this vault alone.
    Attested,
}

/// What the Owner states of an account that no answer of the provider proves.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OwnerAttests {
    pub no_card_on_file: bool,
    pub auto_top_up_off: bool,
    pub billing_stop_proved: bool,
}

/// A line of the core, by its id. The line's own row says its class, its cap and what is spent; no form here does.
pub type LineRef = Id;

/// The exact line an act is paid from.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PayerBinding {
    pub line: LineRef,
    pub unit: BillUnit,
    /// The person who pays, never the provider's account.
    pub payer: Id,
    /// The machine that alone issues the line's holds.
    pub issuer: Id,
    pub generation: u64,
}

/// A row as it stood: its key and the version the Gate gave it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Revision {
    pub row: RowKey,
    pub version: Id,
}

/// The key of one attempt. At most one provider or machine is asked for it at a time.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct AttemptKey {
    pub place: Place,
    pub order: Id,
    pub attempt: u32,
}

/// Where an attempt stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum AttemptPhase {
    /// Nothing was chosen, or every choice was denied.
    Waiting,
    /// An owned machine was chosen, and its order placed.
    LocalChosen,
    Proposed,
    /// Cash was asked for, and the Owner has not answered.
    AwaitYes,
    /// Chosen and not yet reserved.
    Issuing,
    /// Reserved, and the create journalled.
    Requested,
    Active,
    /// Nobody can say whether the create made anything: the hold stays and nobody else is asked.
    Doubt,
    Ending,
    /// Gone, and its final charge not read.
    AwaitInvoice,
    Finished,
    Cancelled,
}

/// Whether anything new may draw on a balance, a quota or a storage cap that accounts share.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum DomainStatus {
    Open,
    StopNew,
    /// Every lease on it is ended now.
    EndAll,
    Quarantined,
    Retired,
}

/// One denial of an attempt, kept to the domain it came from.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DenialAt {
    pub round: u32,
    pub domain: Id,
    pub provider: Name,
    pub account: Id,
    /// One of [`names::words`].
    pub word: Name,
    pub at: Moment,
    pub clears_at: Option<Moment>,
}

/// The hold an attempt runs under, as the issuer wrote it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MeterLink {
    pub line: LineRef,
    pub generation: u64,
    pub hold: Id,
    pub take: u32,
    pub effect: Id,
}

versioned!(WorkRequest);
