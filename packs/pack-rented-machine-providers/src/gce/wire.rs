//! The GCE wire: the requests the pack makes of Compute Engine's REST interface (`compute/v1`) and the reading of
//! its answers. Pure: values in, values out. The shapes are GCE's published reference for `instances.insert`,
//! `instances.get`, `instances.delete` and `instances.aggregatedList` (an insert and a delete answer an Operation;
//! an existing name answers 409 `alreadyExists`; a quota answers 403 `quotaExceeded`; `scheduling.terminationTime`
//! with `instanceTerminationAction: STOP` is the end GCE enforces itself). A request built here names no login: the
//! body adds the handle of the account's kept login, and the broker places the value.

use core_pack_api::decls::secret::{RequestClass, RequestShape, RequestTable};

/// The host every request of this wire goes to.
pub const HOST: &str = "compute.googleapis.com";

const API: &str = "/compute/v1/projects";

/// The table of request classes of this wire: one unambiguous row per request it shapes.
pub fn requests() -> RequestTable {
    let shape = |method: &str, path: &str, class: RequestClass| RequestShape { host: HOST.into(), method: method.into(), path: format!("{API}{path}"), class };
    RequestTable {
        shapes: vec![
            shape("GET", "/*/zones/*/instances/*", RequestClass::Read),
            shape("GET", "/*/aggregated/instances", RequestClass::Read),
            shape("POST", "/*/zones/*/instances", RequestClass::Pay),
            shape("DELETE", "/*/zones/*/instances/*", RequestClass::Write),
        ],
    }
}
