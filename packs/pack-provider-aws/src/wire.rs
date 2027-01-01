//! The requests to AWS and the reading of its answers, as pure functions. This build holds the table of requests.

use core_pack_api::decls::secret::{RequestClass, RequestShape, RequestTable};

pub const BUDGETS: &str = "budgets.amazonaws.com";

/// The regions whose hosts stand in the table. A request to any other does not leave.
pub const REGIONS: [&str; 4] = ["us-east-1", "us-west-2", "eu-central-1", "ap-northeast-1"];

/// The host of a region that is asked and that makes.
pub fn ec2(region: &str) -> String {
    format!("ec2.{region}.amazonaws.com")
}

/// The same service at its second host: only what stops or deletes is sent there, so no row of the table holds two
/// classes.
pub fn ec2_end(region: &str) -> String {
    format!("ec2.{region}.api.aws")
}

pub fn scheduler(region: &str) -> String {
    format!("scheduler.{region}.amazonaws.com")
}

/// Every request that may leave, by its host, method and path. What is not here does not leave.
pub fn requests() -> RequestTable {
    let shape = |host: &str, method: &str, path: &str, class| RequestShape {
        host: host.into(),
        method: method.into(),
        path: path.into(),
        class,
    };
    let mut shapes = vec![shape(BUDGETS, "POST", "/", RequestClass::Read)];
    for region in REGIONS {
        let (ec2, end, scheduler) = (ec2(region), ec2_end(region), scheduler(region));
        shapes.extend([
            shape(&ec2, "GET", "/", RequestClass::Read),
            shape(&ec2, "POST", "/", RequestClass::Pay),
            shape(&end, "POST", "/", RequestClass::Destructive),
            shape(&scheduler, "GET", "/schedules/*", RequestClass::Read),
            shape(&scheduler, "POST", "/schedules/*", RequestClass::Write),
            shape(
                &scheduler,
                "DELETE",
                "/schedules/*",
                RequestClass::Destructive,
            ),
        ]);
    }
    RequestTable { shapes }
}
