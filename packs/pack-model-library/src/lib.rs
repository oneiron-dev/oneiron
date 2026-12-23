//! A catalogue of intent, the jobs asked for over it, and what machines proved of their copies of
//! it. Nothing here discovers, fetches, runs or serves models.

pub mod catalogue;
pub mod copy;
mod declaration;
pub mod forms;
pub mod job;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_copy;

pub use declaration::declaration;
pub use forms::{Entry, PlanRevision, forms};

use core_pack_api::base::fingerprint::Purpose;
use core_pack_api::base::register::Name;

pub const PACK: Name = Name::new("library");
pub const PUT: Name = Name::new("library.plan.put");
pub const READ: Name = Name::new("library.plan.read");
pub const BUDGET: Name = Name::new("library.budget_bytes");

pub const JOB_REQUEST: Name = Name::new("library.job.request");
pub const JOB_APPROVE: Name = Name::new("library.job.approve");
pub const JOB_RETURN: Name = Name::new("library.job.return");
pub const JOB_READ: Name = Name::new("library.job.read");

/// The GPU time, in milliseconds, that approved jobs may take in a day.
pub const GPU_MS_PER_DAY: Name = Name::new("library.job.gpu_ms_per_day");
/// The jobs that may be approved and not yet returned at one time.
pub const ACTIVE_JOBS: Name = Name::new("library.job.active");
/// The longest one job may run, in milliseconds.
pub const RUN_MS_PER_JOB: Name = Name::new("library.job.run_ms_per_job");
/// The facts that approved jobs may take in a day.
pub const FACTS_PER_DAY: Name = Name::new("library.job.facts_per_day");
/// The machines a GPU job may name: a list of their ids in lower-case hex.
pub const GPU_MACHINES: Name = Name::new("library.job.gpu_machines");

pub const HEAD: Name = Name::new("library.head");
pub const REVISION: Name = Name::new("library.revision");
pub const JOB: Name = Name::new("library.job");
const ROWS: Name = Name::new("library.rows");
const DIGEST: Purpose = Purpose::new("library.plan_digest");
const ENTRY_DIGEST: Purpose = Purpose::new("library.entry_digest");
const JOB_SNAPSHOT: Purpose = Purpose::new("library.job_snapshot");

pub const INVALID_PLAN: Name = Name::new("library.invalid_plan");
pub const OWNER_REQUIRED: Name = Name::new("library.owner_required");
pub const STALE_REVISION: Name = Name::new("library.stale_revision");
pub const UNREADABLE: Name = Name::new("library.unreadable");
pub const JOB_INVALID: Name = Name::new("library.job_invalid");
pub const JOB_OVER_LIMIT: Name = Name::new("library.job_over_limit");
pub const JOB_CONFLICT: Name = Name::new("library.job_conflict");
pub const JOB_HELD: Name = Name::new("library.job_held");
pub const JOB_UNKNOWN: Name = Name::new("library.job_unknown");

pub fn body() -> catalogue::Library {
    catalogue::Library(declaration())
}
