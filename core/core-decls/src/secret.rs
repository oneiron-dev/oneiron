//! Secret's declared forms: a pack's table of request classes (the pack contract's handle D10).
//!
//! Owner: Secret (`core-secret`). Data only. Sorting a request by the table, admitting a use of a kept value and
//! placing it in a request are the broker's rules, and stay in `core-secret`. No key bytes are named here.

use serde::{Deserialize, Serialize};

/// The class of an outside request: the accepted page's five (ARCH-0069 `#door-reads-action`:
/// "maps (host, method, path pattern) to read, write, destructive, send or pay").
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum RequestClass {
    Read,
    Write,
    Destructive,
    Send,
    Pay,
}

/// One row of a pack's table of request classes (handle D10): a shape of outside request and its
/// class. A path pattern is segments split by `/`; `*` matches one segment, a last `**` matches the
/// rest (none or more); every other segment matches itself.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RequestShape {
    pub host: String,
    pub method: String,
    pub path: String,
    pub class: RequestClass,
}

/// A pack's table of request classes, as data (step 2, 5.2, D10). The Gate hands it down.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct RequestTable {
    pub shapes: Vec<RequestShape>,
}

/// Where a kept value may be sent: a host, with or without its subdomains ("A paid connector binds its exact host,
/// not its subdomains ... Other handles keep the subdomain match", ARCH-0069 `#door-reads-model`). The value only:
/// whether a request's host goes there is the broker's rule (`core-secret`).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Destination {
    pub host: String,
    pub subdomains: bool,
}
