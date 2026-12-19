//! The RunPod pack (`rented.runpod`): a finite public-check filler of `gpu-jobs`' port `gpu.rent`.
//!
//! It rents one pod at RunPod for one key of gpu-jobs, under the policy the issuer writes in
//! `rented.runpod.policy`: the campaign ceiling, the highest listed rate taken, the shortest and
//! the longest run, and the issuer's own facts of what is committed and outstanding. No bound on
//! price, run length or spend is compiled in: every call reads them again. Only a scanned public
//! package with a public model designation runs; no volume, no restart, no ingress, and no model
//! runs here.
//!
//! Where to look: [`wire`] holds the three requests, the reading of RunPod's answers and the money
//! math; [`body`] the entries; [`forms`] the lease row, the statement and the walk of every form;
//! [`declaration`] what the core carries the pack by.

pub mod body;
pub mod declaration;
pub mod forms;
pub mod wire;

use core_pack_api::FormWalker;
use core_pack_api::base::register::Name;

pub use declaration::declaration;

/// The pack's own name: every name it declares sits under it.
pub const PACK: Name = Name::new("rented.runpod");

/// The compiled body a host adds beside [`declaration`].
pub fn body() -> body::RunpodBody {
    body::RunpodBody::new()
}

/// Walks the forms of the pack's verbs and of the port it offers, once each.
pub fn forms<W: FormWalker>(w: &mut W) {
    forms::walk(w)
}

/// Its verbs. The four entries of `gpu.rent` and the outcome are called by the core alone.
pub mod verbs {
    use core_pack_api::base::register::Name;
    /// Fills `gpu.rent.quote`: the terms of the first eligible candidate of RunPod's catalogue.
    pub const QUOTE: Name = Name::new("rented.runpod.quote");
    /// Fills `gpu.rent.up`: books a lease and asks RunPod for its pod, or finds the pod of the key.
    pub const UP: Name = Name::new("rented.runpod.up");
    /// Fills `gpu.rent.down`: ends the pod; gone only once RunPod no longer lists it.
    pub const DOWN: Name = Name::new("rented.runpod.down");
    /// Fills `gpu.rent.look_up`: what became of the pod of a key.
    pub const LOOK_UP: Name = Name::new("rented.runpod.look_up");
    /// Where the core tells the outcome of a create or an end.
    pub const OUTCOME: Name = Name::new("rented.runpod.outcome");
    /// The independent terminating guard: a job of the pack's own, armed for each open lease.
    pub const GUARD: Name = Name::new("rented.runpod.guard");
    /// The statement of one lease: `opening`, `booked`, `measured` and `priced`.
    pub const STATEMENT: Name = Name::new("rented.runpod.statement");
}

/// Its kinds of row: the lease (kept when its pod is gone) and the recorded quote asks.
pub mod kinds {
    use core_pack_api::base::register::Name;
    pub const LEASE: Name = Name::new("rented.runpod.lease");
    pub const QUOTE_LOG: Name = Name::new("rented.runpod.quote_log");
}

/// Its Setting keys.
pub mod keys {
    use core_pack_api::base::register::Name;
    /// How many leases of this filler may be open at once.
    pub const MAX_OPEN: Name = Name::new("rented.runpod.max_open");
    /// How many leases this filler may ever make, closed ones included.
    pub const MAX_NEW: Name = Name::new("rented.runpod.max_new");
    /// The issuer's policy: a map of the keys the body reads on each call.
    pub const POLICY: Name = Name::new("rented.runpod.policy");
}

/// The port to RunPod, and its three operations.
pub mod ports {
    use core_pack_api::base::register::Name;
    pub const PROVIDER: Name = Name::new("rented.runpod.provider");
    /// The one GET: RunPod's snapshot of the account (a read outside).
    pub const SNAPSHOT: Name = Name::new("rented.runpod.provider.snapshot");
    /// The paid POST that makes a pod (an effect outside, looked up by its key).
    pub const CREATE: Name = Name::new("rented.runpod.provider.create");
    /// The DELETE that ends a pod (an effect outside, looked up by its key).
    pub const END: Name = Name::new("rented.runpod.provider.end");
}

/// The effects its verbs declare.
pub mod effects {
    use core_pack_api::base::register::Name;
    /// A pod at RunPod: its create and its end.
    pub const POD: Name = Name::new("rented.runpod.pod");
    /// The lease rows.
    pub const LEASE_ROWS: Name = Name::new("rented.runpod.lease_rows");
}

/// The fingerprint purposes of its ids.
pub mod purposes {
    use core_pack_api::base::fingerprint::Purpose;
    /// A lease's id: the account and gpu-jobs' key.
    pub const LEASE: Purpose = Purpose::new("rented.runpod.lease");
    /// The id of a journalled request: its act and its number.
    pub const REQUEST: Purpose = Purpose::new("rented.runpod.request");
    pub const ALL: [Purpose; 2] = [LEASE, REQUEST];
}

/// Its words: what its entries refuse with, and what they tell gpu-jobs.
pub mod words {
    use core_pack_api::base::register::Name;
    /// An ask, an answer of RunPod or a row does not read as its form.
    pub const UNREADABLE: Name = Name::new("rented.runpod.unreadable");
    pub const NO_SUCH_ENTRY: Name = Name::new("rented.runpod.no_such_entry");
    /// The policy names no `owner_cents`, the campaign ceiling.
    pub const NO_CAP: Name = Name::new("rented.runpod.no_cap");
    /// A key of the policy holds a value of the wrong type, or a needed one lacks.
    pub const BAD_POLICY: Name = Name::new("rented.runpod.bad_policy");
    /// The policy holds a field this filler never sends: a volume, a restart, an ingress, any
    /// other.
    pub const FORBIDDEN_FIELD: Name = Name::new("rented.runpod.forbidden_field");
    /// A field reads as a secret.
    pub const SECRET_FIELD: Name = Name::new("rented.runpod.secret_field");
    /// No package, or a package or a model not designated public.
    pub const NOT_PUBLIC: Name = Name::new("rented.runpod.not_public");
    /// The policy does not ask for a reproducible run that streams its required bytes home.
    pub const NOT_REPRODUCIBLE: Name = Name::new("rented.runpod.not_reproducible");
    /// The issuer's grant is over (`grant_until`).
    pub const GRANT_ENDED: Name = Name::new("rented.runpod.grant_ended");
    /// The order's device claim is not one device with count 1.
    pub const BAD_DEVICES: Name = Name::new("rented.runpod.bad_devices");
    /// RunPod's snapshot is past its `expires`, or names none.
    pub const STALE: Name = Name::new("rented.runpod.stale");
    /// RunPod's snapshot does not guarantee that it ends a pod at its `stopAt`.
    pub const NO_END: Name = Name::new("rented.runpod.no_end");
    /// RunPod's snapshot verifies no balance.
    pub const NO_BALANCE: Name = Name::new("rented.runpod.no_balance");
    /// RunPod lists what is asked at 0: unpriced.
    pub const UNPRICED: Name = Name::new("rented.runpod.unpriced");
    /// No listing of RunPod's catalogue is eligible.
    pub const NO_CANDIDATE: Name = Name::new("rented.runpod.no_candidate");
    /// The run is outside `run_min_ms`..`run_max_ms`, or the end has passed.
    pub const RUN_OUT_OF_BOUNDS: Name = Name::new("rented.runpod.run_out_of_bounds");
    /// The booking is above the headroom.
    pub const NO_HEADROOM: Name = Name::new("rented.runpod.no_headroom");
    /// `max_open` leases of this filler are open.
    pub const TOO_MANY_OPEN: Name = Name::new("rented.runpod.too_many_open");
    /// `max_new` leases were made by this filler.
    pub const TOO_MANY_NEW: Name = Name::new("rented.runpod.too_many_new");
    /// The start carries no terms of a quote for its class and region.
    pub const TERMS_NOT_HANDED: Name = Name::new("rented.runpod.terms_not_handed");
    /// No lease of that key is booked here.
    pub const NO_SUCH_LEASE: Name = Name::new("rented.runpod.no_such_lease");
    /// Nobody can say whether a create made a pod: told to gpu-jobs as not confirmed.
    pub const CREATE_NOT_CONFIRMED: Name = Name::new("rented.runpod.create_not_confirmed");
    /// A job's verb called by anyone but the pack's own firing.
    pub const JOB_ONLY: Name = Name::new("rented.runpod.job_only");
    pub const ALL: [Name; 23] = [
        UNREADABLE,
        NO_SUCH_ENTRY,
        NO_CAP,
        BAD_POLICY,
        FORBIDDEN_FIELD,
        SECRET_FIELD,
        NOT_PUBLIC,
        NOT_REPRODUCIBLE,
        GRANT_ENDED,
        BAD_DEVICES,
        STALE,
        NO_END,
        NO_BALANCE,
        UNPRICED,
        NO_CANDIDATE,
        RUN_OUT_OF_BOUNDS,
        NO_HEADROOM,
        TOO_MANY_OPEN,
        TOO_MANY_NEW,
        TERMS_NOT_HANDED,
        NO_SUCH_LEASE,
        CREATE_NOT_CONFIRMED,
        JOB_ONLY,
    ];
}
