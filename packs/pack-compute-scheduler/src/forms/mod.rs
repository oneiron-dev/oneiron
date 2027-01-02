//! The forms of the pack's verbs and of the port it offers. Every one is published: the types are the crate
//! `forms-compute`'s, handed on here. The pack's stored rows are its own: [`catalog`] holds what the Owner enrolled and
//! what the providers' meters said, [`work`] the attempts, the leases and what stands at a provider, and [`stored`]
//! the keys they stand under.

pub mod catalog;
pub mod gpu;
pub mod stored;
pub mod work;

pub use catalog::*;
pub use forms_compute::*;
pub use stored::{Kept, OfAccount};
pub use work::*;

use core_pack_api::FormWalker;
use core_pack_api::rows::store::RowKey;
use forms_compute::names::form;
use forms_compute::rent::{Ack, ExecTold, SnapshotAsk, UpTold, WarmClaim};
use forms_compute::seen::*;

macro_rules! walked {
    ($w:ident; $($name:ident: $form:ty),+) => {
        $($w.form::<$form>(form::$name);)+
    };
}

/// Every form the declaration names, once each.
pub fn walk<W: FormWalker>(w: &mut W) {
    rent::walk_box(w);
    rent::walk_exec(w);
    walked! { w;
        WARM_CLAIM: WarmClaim, SNAPSHOT_ASK: SnapshotAsk, UP_TOLD: UpTold, EXEC_TOLD: ExecTold, ACK: Ack,
        NOTHING: (), ARMED: RowKey, COMPUTE_ASK: ComputeAsk, PLAN: Plan, CASH_REQUEST: CashRequest,
        CASH_EXPLAIN: CashExplainArgs, ASK_EXPLAINED: AskExplained, RENT_CREDIT: RentCreditArgs,
        RENT_CASH: RentCashArgs, ORDER_SUBMIT: OrderSubmitArgs, ORDER_CANCEL: OrderCancelArgs,
        ORDER_ASK: OrderStatusArgs, ORDER_STATUS: OrderStatusSeen, LEASE_ASK: LeaseRefArgs,
        LEASE_DONE: LeaseDoneArgs, LEASE_RELEASE: LeaseReleaseArgs, LEASE_EXEC: LeaseExecArgs,
        EXEC_READ_ARGS: ExecReadArgs, LEASES_ASK: LeasesAsk, LEASE_SEEN: LeaseSeen, LEASES_SEEN: LeasesSeen,
        ACCOUNT_BIND: AccountBindArgs, BUCKET_ENROLL: BucketEnrollArgs, POLICY_PUT: PolicyPutArgs,
        POLICY_REVOKE: PolicyRevokeArgs, DRAW_RULE_PUT: DrawRulePutArgs, PROVIDER_DRAIN: ProviderDrainArgs,
        VOLUME_DESTROY: VolumeDestroyArgs, UNKNOWN_LET_GO: UnknownLetGoArgs, WRITTEN: Written,
        PASS_SEEN: PassSeen, CREDITS_ASK: CreditsAsk, CREDITS_SEEN: CreditsSeen, VOLUMES_ASK: VolumesAsk,
        VOLUMES_SEEN: VolumesSeen, PROVIDERS_SEEN: ProvidersSeen, SETUP_ASK: SetupAsk,
        SETUP_DRAFT: SetupDraft
    }
}
