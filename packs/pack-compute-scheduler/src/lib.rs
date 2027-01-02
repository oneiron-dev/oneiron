//! The compute pack (`compute`): where a piece of work runs, and what it is paid from.
//!
//! The one decision it hides: how one order becomes one owned machine or one exact offer of one provider. An owned
//! machine is an order of the pack `gpu`; a rented one is a fill of the port `compute.rent`, which this pack offers
//! and a provider's pack fills. The money is the core's: a bucket here names a line, and no row here holds a balance.
//!
//! Where to look: [`declaration`] is everything the core carries the pack by; [`forms`] the forms of its verbs;
//! [`spec`], [`ledger`], [`offer`], [`rank`], [`plan`], [`permit`], [`meter`] and [`leak`] the pure rules; [`body`] the entries.
//! The names are the crate `forms-compute`'s ([`names`]).

/// A form made of others: these fields as they stand in each of them, and after the `;` the rest as it is written.
macro_rules! made {
    ($form:ident: $($from:expr => $($same:ident)+),+; $($rest:tt)*) => {
        $form { $($($same: Clone::clone(&$from.$same),)+)+ $($rest)* }
    };
}

pub mod body;
pub mod declaration;
pub mod forms;
pub mod leak;
pub mod ledger;
pub mod meter;
pub mod offer;
pub mod permit;
pub mod plan;
pub mod rank;
pub mod spec;

#[cfg(test)]
mod tests;

use core_pack_api::base::register::Name;
use core_pack_api::{FormWalker, Version};

pub use declaration::declaration;
pub use forms_compute::names;

/// The pack's own name: every name it declares sits under it.
pub const PACK: Name = names::PACK_COMPUTE;

pub const VERSION: Version = Version::new(0, 1, 0);

/// What the Owner does himself before the scheduler can use an account, beside its own verbs: a draft names them, and
/// this pack asks for none of them.
pub mod owner_acts {
    use core_pack_api::base::register::Name;
    pub const SECRET_PUT: Name = Name::new("secret.put");
    pub const LINE_OPEN: Name = Name::new("line.open");
    pub const SETTING_SET: Name = Name::new("setting.set");
}

/// The job that attends to one attempt an owned machine may take, at the attempt's own place.
pub const ORDER_HOME: Name = Name::new("compute.order.home");

/// The compiled body a host adds beside [`declaration`].
pub fn body() -> body::ComputeBody {
    body::ComputeBody::new()
}

/// Walks every form the declaration names, once each.
pub fn forms<W: FormWalker>(w: &mut W) {
    forms::walk(w)
}

/// The verbs of the pack `gpu` by which work reaches an owned machine: spelled from that pack's published names.
pub mod gpu {
    use core_pack_api::base::register::Name;
    pub const PACK: Name = Name::new("gpu");
    /// Which machine an order would take now.
    pub const MACHINE_PICK: Name = Name::new("gpu.machine.pick");
    pub const ORDER_PLACE: Name = Name::new("gpu.order.place");
    /// For a workload that opens a network: it asks the Owner first.
    pub const ORDER_PLACE_OPEN: Name = Name::new("gpu.order.place_open");
    pub const ORDER_CANCEL: Name = Name::new("gpu.order.cancel");
    pub const ORDER_READ: Name = Name::new("gpu.order.read");
    /// What a workload was pinned as.
    pub const WORKLOAD_READ: Name = Name::new("gpu.workload.read");
    /// Its words: no order of this id is here, and the workload opens a network.
    pub const NO_SUCH_ORDER: Name = Name::new("gpu.no_such_order");
    pub const NEEDS_PLACE_OPEN: Name = Name::new("gpu.needs_place_open");
    pub const ALL: [Name; 6] = [
        MACHINE_PICK,
        ORDER_PLACE,
        ORDER_PLACE_OPEN,
        ORDER_CANCEL,
        ORDER_READ,
        WORKLOAD_READ,
    ];
}

/// The fingerprint purposes of this pack's own ids. Those of an offer, an effect, a create and a call are the
/// helpers' of `forms-compute`.
pub mod purposes {
    use core_pack_api::base::fingerprint::Purpose;
    /// An order: its place, who placed it and the caller's key.
    pub const ORDER: Purpose = Purpose::new("compute.order.v1");
    /// A lease: its create's key.
    pub const LEASE: Purpose = Purpose::new("compute.lease.v1");
    /// What the labels at the providers are made from: the world the accounts stand in.
    pub const SCOPE: Purpose = Purpose::new("compute.scope.v1");
    /// The end of one thing at a provider: asked again, it is the same end.
    pub const END: Purpose = Purpose::new("compute.end.v1");
    /// A command: its lease and the caller's own id of it.
    pub const EXEC: Purpose = Purpose::new("compute.exec.v1");
    /// What one create comes to by one reading: the reading, its effect and the postings for it.
    pub const INVOICE: Purpose = Purpose::new("compute.invoice.v1");
    pub const ALL: [Purpose; 6] = [ORDER, LEASE, SCOPE, END, EXEC, INVOICE];
}
