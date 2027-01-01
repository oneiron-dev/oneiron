use proofs_host::seats::clock::Carrying;
use serde_json::{Value, json};

pub(super) const HANDLERS: [&str; 3] = ["fetch", "queue-order", "picture"];

pub(super) fn authorized_requests(lane: &Carrying) -> [Value; 2] {
    ["alpha", "beta"].map(|label| {
        let ticket = lane
            .home
            .ticket(&lane.team, label, 1_000, |_, job| job["wait"] = json!("No"));
        lane.home.authorized(&lane.team, &ticket);
        ticket["target"]["request"].clone()
    })
}
