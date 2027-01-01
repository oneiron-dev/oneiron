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
pub use stored::Kept;
pub use work::*;

use core_pack_api::FormWalker;
use core_pack_api::rows::store::RowKey;
use forms_compute::names::form;
use forms_compute::rent::{Ack, ExecTold, SnapshotAsk, UpTold, WarmClaim};
use forms_compute::seen::*;

/// Every form the declaration names, once each.
pub fn walk<W: FormWalker>(w: &mut W) {
    rent::walk_box(w);
    rent::walk_exec(w);
    w.form::<WarmClaim>(form::WARM_CLAIM);
    w.form::<SnapshotAsk>(form::SNAPSHOT_ASK);
    w.form::<UpTold>(form::UP_TOLD);
    w.form::<ExecTold>(form::EXEC_TOLD);
    w.form::<Ack>(form::ACK);
    w.form::<()>(form::NOTHING);
    w.form::<RowKey>(form::ARMED);
    w.form::<ComputeAsk>(form::COMPUTE_ASK);
    w.form::<Plan>(form::PLAN);
    w.form::<CashRequest>(form::CASH_REQUEST);
    w.form::<CashExplainArgs>(form::CASH_EXPLAIN);
    w.form::<AskExplained>(form::ASK_EXPLAINED);
    w.form::<RentCreditArgs>(form::RENT_CREDIT);
    w.form::<RentCashArgs>(form::RENT_CASH);
    w.form::<OrderSubmitArgs>(form::ORDER_SUBMIT);
    w.form::<OrderCancelArgs>(form::ORDER_CANCEL);
    w.form::<OrderStatusArgs>(form::ORDER_ASK);
    w.form::<OrderStatusSeen>(form::ORDER_STATUS);
    w.form::<LeaseRefArgs>(form::LEASE_ASK);
    w.form::<LeaseDoneArgs>(form::LEASE_DONE);
    w.form::<LeaseReleaseArgs>(form::LEASE_RELEASE);
    w.form::<LeaseExecArgs>(form::LEASE_EXEC);
    w.form::<ExecReadArgs>(form::EXEC_READ_ARGS);
    w.form::<LeasesAsk>(form::LEASES_ASK);
    w.form::<LeaseSeen>(form::LEASE_SEEN);
    w.form::<LeasesSeen>(form::LEASES_SEEN);
    w.form::<AccountBindArgs>(form::ACCOUNT_BIND);
    w.form::<BucketEnrollArgs>(form::BUCKET_ENROLL);
    w.form::<PolicyPutArgs>(form::POLICY_PUT);
    w.form::<PolicyRevokeArgs>(form::POLICY_REVOKE);
    w.form::<DrawRulePutArgs>(form::DRAW_RULE_PUT);
    w.form::<ProviderDrainArgs>(form::PROVIDER_DRAIN);
    w.form::<VolumeDestroyArgs>(form::VOLUME_DESTROY);
    w.form::<UnknownLetGoArgs>(form::UNKNOWN_LET_GO);
    w.form::<Written>(form::WRITTEN);
    w.form::<PassSeen>(form::PASS_SEEN);
    w.form::<CreditsAsk>(form::CREDITS_ASK);
    w.form::<CreditsSeen>(form::CREDITS_SEEN);
    w.form::<VolumesAsk>(form::VOLUMES_ASK);
    w.form::<VolumesSeen>(form::VOLUMES_SEEN);
    w.form::<ProvidersSeen>(form::PROVIDERS_SEEN);
    w.form::<SetupAsk>(form::SETUP_ASK);
    w.form::<SetupDraft>(form::SETUP_DRAFT);
}
