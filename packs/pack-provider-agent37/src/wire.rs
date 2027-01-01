//! The requests to Agent37 and the reading of its answers, as pure functions. This build holds the table of requests.

use core_pack_api::decls::secret::{RequestClass, RequestShape, RequestTable};

pub const API: &str = "api.agent37.com";
pub const SANDBOX: &str = "sandbox.agent37.app";

/// Every request that may leave, by its host, method and path. What is not here does not leave.
pub fn requests() -> RequestTable {
    let shape = |host: &str, method: &str, path: &str, class| RequestShape {
        host: host.into(),
        method: method.into(),
        path: path.into(),
        class,
    };
    let shapes = vec![
        shape(API, "GET", "/v1/billing", RequestClass::Read),
        shape(API, "GET", "/v1/usage", RequestClass::Read),
        shape(API, "GET", "/v1/instances", RequestClass::Read),
        shape(API, "GET", "/v1/instances/*", RequestClass::Read),
        shape(API, "POST", "/v1/instances", RequestClass::Pay),
        shape(API, "DELETE", "/v1/instances/*", RequestClass::Destructive),
    ];
    RequestTable { shapes }
}
