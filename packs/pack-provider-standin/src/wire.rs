//! The requests to the stand-in and the reading of its answers, as pure functions. This build holds the table of requests.

use core_pack_api::decls::secret::{RequestClass, RequestShape, RequestTable};

pub const HOST: &str = "compute.example.invalid";

/// Every request that may leave, by its host, method and path. What is not here does not leave.
pub fn requests() -> RequestTable {
    let shape = |host: &str, method: &str, path: &str, class| RequestShape {
        host: host.into(),
        method: method.into(),
        path: path.into(),
        class,
    };
    let shapes = vec![
        shape(HOST, "GET", "/v1/quote", RequestClass::Read),
        shape(HOST, "GET", "/v1/meter", RequestClass::Read),
        shape(HOST, "GET", "/v1/boxes", RequestClass::Read),
        shape(HOST, "GET", "/v1/boxes/*", RequestClass::Read),
        shape(HOST, "GET", "/v1/boxes/*/exec/*", RequestClass::Read),
        shape(HOST, "GET", "/v1/ends/*", RequestClass::Read),
        shape(HOST, "POST", "/v1/boxes", RequestClass::Pay),
        shape(HOST, "POST", "/v1/boxes/*/stop", RequestClass::Write),
        shape(HOST, "POST", "/v1/boxes/*/exec", RequestClass::Write),
        shape(HOST, "DELETE", "/v1/boxes/*", RequestClass::Destructive),
        shape(HOST, "DELETE", "/v1/volumes/*", RequestClass::Destructive),
    ];
    RequestTable { shapes }
}
