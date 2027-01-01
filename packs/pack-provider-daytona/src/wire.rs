//! The requests to Daytona and the reading of its answers, as pure functions. This build holds the table of requests.

use core_pack_api::decls::secret::{RequestClass, RequestShape, RequestTable};

pub const API: &str = "app.daytona.io";
pub const PROXY: &str = "proxy.app.daytona.io";
pub const ANALYTICS: &str = "analytics.app.daytona.io";

/// Every request that may leave, by its host, method and path. What is not here does not leave.
pub fn requests() -> RequestTable {
    let shape = |host: &str, method: &str, path: &str, class| RequestShape {
        host: host.into(),
        method: method.into(),
        path: path.into(),
        class,
    };
    let shapes = vec![
        shape(API, "GET", "/api/api-keys/current", RequestClass::Read),
        shape(API, "GET", "/api/organizations/*/usage", RequestClass::Read),
        shape(API, "GET", "/api/sandbox", RequestClass::Read),
        shape(API, "GET", "/api/sandbox/*", RequestClass::Read),
        shape(API, "POST", "/api/sandbox", RequestClass::Pay),
        shape(API, "POST", "/api/sandbox/*/stop", RequestClass::Write),
        shape(API, "DELETE", "/api/sandbox/*", RequestClass::Destructive),
        shape(
            ANALYTICS,
            "GET",
            "/organization/*/usage/sandbox",
            RequestClass::Read,
        ),
        shape(
            PROXY,
            "POST",
            "/toolbox/*/process/session",
            RequestClass::Write,
        ),
        shape(
            PROXY,
            "POST",
            "/toolbox/*/process/session/*/exec",
            RequestClass::Write,
        ),
        shape(
            PROXY,
            "GET",
            "/toolbox/*/process/session/*/command/*",
            RequestClass::Read,
        ),
        shape(
            PROXY,
            "GET",
            "/toolbox/*/process/session/*/command/*/logs",
            RequestClass::Read,
        ),
    ];
    RequestTable { shapes }
}
