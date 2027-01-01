//! The requests to Modal and the reading of its answers, as pure functions. This build holds the table of requests.

use core_pack_api::decls::secret::{RequestClass, RequestShape, RequestTable};

/// Every request goes to the address the account's kept login is bound to: each workspace has its own.
pub fn requests() -> RequestTable {
    let shape = |method: &str, path: &str, class| RequestShape {
        host: RequestShape::BOUND_LOGIN_DESTINATION.into(),
        method: method.into(),
        path: path.into(),
        class,
    };
    let shapes = vec![
        shape("GET", "/v1/version", RequestClass::Read),
        shape("GET", "/v1/meter", RequestClass::Read),
        shape("GET", "/v1/tariff", RequestClass::Read),
        shape("GET", "/v1/sandboxes/*", RequestClass::Read),
        shape("GET", "/v1/sandboxes/*/exec/*", RequestClass::Read),
        shape("POST", "/v1/sandboxes", RequestClass::Pay),
        shape("POST", "/v1/sandboxes/*/exec", RequestClass::Write),
        shape("DELETE", "/v1/sandboxes/*", RequestClass::Destructive),
        shape("DELETE", "/v1/volumes/*", RequestClass::Destructive),
    ];
    RequestTable { shapes }
}
