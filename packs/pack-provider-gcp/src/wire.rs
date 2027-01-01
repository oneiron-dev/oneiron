//! The requests to Google Cloud and the reading of its answers, as pure functions. This build holds the table of requests.

use core_pack_api::decls::secret::{RequestClass, RequestShape, RequestTable};

pub const COMPUTE: &str = "compute.googleapis.com";
pub const BILLING: &str = "cloudbilling.googleapis.com";
pub const PUBSUB: &str = "pubsub.googleapis.com";

/// Every request that may leave, by its host, method and path. What is not here does not leave.
pub fn requests() -> RequestTable {
    let shape = |host: &str, method: &str, path: &str, class| RequestShape {
        host: host.into(),
        method: method.into(),
        path: path.into(),
        class,
    };
    let shapes = vec![
        shape(
            COMPUTE,
            "GET",
            "/compute/v1/projects/*/zones/*/instances/*",
            RequestClass::Read,
        ),
        shape(
            COMPUTE,
            "GET",
            "/compute/v1/projects/*/aggregated/instances",
            RequestClass::Read,
        ),
        shape(
            COMPUTE,
            "GET",
            "/compute/v1/projects/*/aggregated/operations",
            RequestClass::Read,
        ),
        shape(
            COMPUTE,
            "GET",
            "/compute/v1/projects/*/aggregated/disks",
            RequestClass::Read,
        ),
        shape(
            COMPUTE,
            "POST",
            "/compute/v1/projects/*/zones/*/instances",
            RequestClass::Pay,
        ),
        shape(
            COMPUTE,
            "POST",
            "/compute/v1/projects/*/zones/*/instances/*/stop",
            RequestClass::Write,
        ),
        shape(
            COMPUTE,
            "DELETE",
            "/compute/v1/projects/*/zones/*/instances/*",
            RequestClass::Destructive,
        ),
        shape(
            COMPUTE,
            "DELETE",
            "/compute/v1/projects/*/zones/*/disks/*",
            RequestClass::Destructive,
        ),
        shape(
            BILLING,
            "GET",
            "/v1/projects/*/billingInfo",
            RequestClass::Read,
        ),
        shape(
            PUBSUB,
            "POST",
            "/v1/projects/*/subscriptions/oneiron-readout:pull",
            RequestClass::Write,
        ),
        shape(
            PUBSUB,
            "POST",
            "/v1/projects/*/subscriptions/oneiron-readout:acknowledge",
            RequestClass::Write,
        ),
        shape(
            PUBSUB,
            "POST",
            "/v1/projects/*/subscriptions/oneiron-stop:pull",
            RequestClass::Write,
        ),
        shape(
            PUBSUB,
            "POST",
            "/v1/projects/*/subscriptions/oneiron-stop:acknowledge",
            RequestClass::Write,
        ),
    ];
    RequestTable { shapes }
}
