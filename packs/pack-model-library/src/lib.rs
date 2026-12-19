//! A catalogue of intent. Nothing here discovers, fetches or serves models.

pub mod catalogue;
mod declaration;
pub mod forms;
#[cfg(test)]
mod tests;

pub use declaration::declaration;
pub use forms::{Entry, PlanRevision, forms};

use core_pack_api::base::fingerprint::Purpose;
use core_pack_api::base::register::Name;

pub const PACK: Name = Name::new("library");
pub const PUT: Name = Name::new("library.plan.put");
pub const READ: Name = Name::new("library.plan.read");
pub const BUDGET: Name = Name::new("library.budget_bytes");

pub const HEAD: Name = Name::new("library.head");
pub const REVISION: Name = Name::new("library.revision");
const ROWS: Name = Name::new("library.rows");
const DIGEST: Purpose = Purpose::new("library.plan_digest");

pub const INVALID_PLAN: Name = Name::new("library.invalid_plan");
pub const OWNER_REQUIRED: Name = Name::new("library.owner_required");
pub const STALE_REVISION: Name = Name::new("library.stale_revision");
pub const UNREADABLE: Name = Name::new("library.unreadable");

pub fn body() -> catalogue::Library {
    catalogue::Library(declaration())
}
