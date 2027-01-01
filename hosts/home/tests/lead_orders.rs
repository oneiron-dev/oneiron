//! A lead orders a detached job for itself, under its own key: one request and one authorization a ticket however
//! often it asks and whatever was lost on the way, and nothing at all for an order that is not the approved one.
#[path = "../src/native/lead_orders.rs"]
mod lead_orders;

use host_home::linked::linked;
use lead_orders::{Status, submit};
use proofs_host::program::{Seat, read, tagged, with};
use proofs_host::seats::{Company, at_a_door, id, passed_on, raw};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

struct Desk {
    company: Company,
    state: PathBuf,
}

impl Desk {
    fn new() -> Desk {
        let c = Company::open(linked);
        c.ample();
        c.offers("cedar", "Plan", true);
        c.set("model.roles", tagged(&json!({"build.hard":["cedar"]})));
        let state = c.file("orders");
        std::fs::create_dir(&state).unwrap();
        Desk { company: c, state }
    }

    fn work(&self, label: &str) -> Value {
        let c = &self.company;
        let args = json!({"need":"source","prompt":format!("make {label}"),"effort":null});
        let mut work = c.dispatch(&c.team, label, "Result", args);
        work["ticket"] = json!(id(&format!("{label}, ordered")));
        work["target"]["request"] = work["ticket"].clone();
        work["order"]["output_to"] = Value::Null;
        work
    }

    fn submit(&self, by: &Seat, work: &Value) -> Status {
        submit(&self.company.seats, &by.key(), &self.state, &read(work))
    }

    fn frozen(&self, work: &Value) -> Value {
        let kept = self
            .state
            .join(format!("{}.json", work["ticket"].as_str().unwrap()));
        let kept: Value = serde_json::from_slice(&std::fs::read(kept).unwrap()).unwrap();
        kept["phase"]["TicketFrozen"]["ticket"].clone()
    }
}

#[test]
fn a_refused_observation_does_not_undo_an_applied_authorization() {
    let desk = Desk::new();
    let c = &desk.company;
    let lead = &c.team.lead;
    let submit_refusing = |work: &Value, refused: &str| {
        let dispatch: host_node::detached::Dispatch = read(work);
        let mut applied = false;
        let mut intercepted = false;
        let answer = |request: &Value| {
            let verb = &request["params"]["verb"];
            if verb == refused {
                intercepted = true;
                return Some(json!({"error": {"data": {"word": "grant.missing_power"}}}));
            }
            let reply = passed_on(&c.seats, request);
            if verb == "gpu.order.authorize" && reply["result"]["receipt"]["end"] == "Applied" {
                applied = reply["result"]["output_raw"] == raw(&dispatch.ticket);
            }
            Some(reply)
        };
        let status = at_a_door(c.machine.folder(), answer, |door| {
            submit(door, &lead.key(), &desk.state, &dispatch)
        });
        assert!(intercepted, "did not reach {refused}");
        (status, applied)
    };

    let work = desk.work("cedar desk");
    let (status, applied) = submit_refusing(&work, "gpu.order.for_ticket");
    assert!(applied);
    let note = read(&desk.frozen(&work)["target"]["request"]);
    assert_eq!(status, Status::Accepted(note));
    let denied = submit_refusing(&desk.work("oak desk"), "gpu.order.authorize");
    assert_eq!(denied, (Status::Rejected, false));
}

#[test]
fn lead_orders() {
    let desk = Desk::new();
    let c = &desk.company;
    let lead = &c.team.lead;
    let work = desk.work("cedar chest");
    let accepted = desk.submit(lead, &work);
    assert!(matches!(accepted, Status::Accepted(_)), "{accepted:?}");
    assert_eq!(
        desk.submit(lead, &work),
        accepted,
        "asked again, the same request"
    );
    let ticket = desk.frozen(&work);
    let order = c.placed(&c.team, &ticket);
    let placed = desk.submit(lead, &work);
    assert!(
        matches!(&placed, Status::Order(id, _) if json!(id) == order),
        "{placed:?}"
    );

    // Its state lost, the vault still knows the ticket; changed words are another order, and refused.
    let changed = with(&work, json!({"prompt": "make something else"}));
    assert_eq!(desk.submit(lead, &changed), Status::Rejected);
    std::fs::remove_dir_all(&desk.state).unwrap();
    assert_eq!(
        desk.submit(lead, &work),
        Status::Unknown,
        "no place to keep the order"
    );
    std::fs::create_dir(&desk.state).unwrap();
    assert!(matches!(desk.submit(lead, &work), Status::Order(..)));
    assert_eq!(desk.submit(lead, &changed), Status::Rejected);

    // Another's key, no door, and orders outside the form of an approved one.
    let next = desk.work("oak chest");
    assert_eq!(desk.submit(&c.rival.lead, &next), Status::Rejected);
    let nowhere = submit(
        Path::new("/nonexistent"),
        &lead.key(),
        &desk.state,
        &read(&next),
    );
    assert_eq!(nowhere, Status::Unknown);
    for (path, value) in [
        ("/effort", json!("huge")),
        ("/entry", json!("../worker")),
        ("/inputs", json!([])),
        ("/need", json!("make oak chest")),
        ("/role", json!("review")),
        ("/offer", json!("other")),
        ("/order/output_to", next["ticket"].clone()),
        ("/order/limits/machines", json!([])),
        ("/order/wait", json!("Open")),
        ("/target/carrier", lead.id.clone()),
        ("/target/room", next["ticket"].clone()),
    ] {
        let wrong = proofs_host::kit::put(&next, path, value);
        assert_eq!(desk.submit(lead, &wrong), Status::Rejected, "{path}");
    }
    // The Owner wants to be asked first: the order waits for him.
    c.always_ask(lead);
    assert_eq!(desk.submit(lead, &next), Status::Held);
    assert_eq!(desk.submit(lead, &next), Status::Held);
}

#[test]
fn only_a_complete_snapshot_for_this_lead_can_start_an_order() {
    let desk = Desk::new();
    let c = &desk.company;
    let lead = &c.team.lead;
    let dispatch = read(&desk.work("cedar shelf"));
    let submit_with = |change: &dyn Fn(&mut Value)| {
        let (mut changed, mut posted, mut authorized) = (false, false, false);
        let answer = |request: &Value| {
            let verb = &request["params"]["verb"];
            posted |= verb == "notes.create";
            authorized |= verb == "gpu.order.authorize";
            let mut reply = passed_on(&c.seats, request);
            if request["method"] == "detached_facts" && reply["result"]["status"] == "facts" {
                change(&mut reply["result"]);
                changed = true;
            }
            Some(reply)
        };
        let status = at_a_door(c.machine.folder(), answer, |door| {
            submit(door, &lead.key(), &desk.state, &dispatch)
        });
        assert!(changed, "the lead must consult the catalogue");
        (status, posted, authorized)
    };

    for field in [
        "person",
        "rule_revision",
        "roles_raw",
        "shown_raw",
        "offers_raw",
    ] {
        for shorten in [true, false] {
            let attempt = submit_with(&|facts| {
                let hex = facts[field].as_str().unwrap();
                facts[field] = if shorten {
                    json!(&hex[..hex.len() - 2])
                } else {
                    json!(format!("{hex}00"))
                };
            });
            assert_eq!(
                attempt,
                (Status::Unknown, false, false),
                "{field}, shorten={shorten}"
            );
        }
    }
    assert_eq!(
        submit_with(&|f| f["at"] = json!(-1)),
        (Status::Unknown, false, false)
    );
    assert_eq!(
        submit_with(&|f| f["person"] = c.rival.lead.id.clone()),
        (Status::Rejected, false, false)
    );
    let retry = submit_with(&|f| f["ticket"] = json!("future field"));
    assert!(
        matches!(retry, (Status::Accepted(_), true, true)),
        "{retry:?}"
    );
}
