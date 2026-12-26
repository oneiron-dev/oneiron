//! A lead orders a detached job for itself, under its own key: one request and one authorization a ticket however
//! often it asks and whatever was lost on the way, and nothing at all for an order that is not the approved one.
#[path = "../src/native/lead_orders.rs"]
mod lead_orders;

use host_home::linked::linked;
use lead_orders::{Status, submit};
use proofs_host::program::{Seat, read, with};
use proofs_host::seats::{Company, at_a_door, id, passed_on, raw};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

struct Desk {
    company: Company,
    state: PathBuf,
}

impl Desk {
    /// A company whose lead may choose one offer for hard builds.
    fn new() -> Desk {
        let c = Company::open(linked);
        c.ample();
        let provider = json!({"name": "cedar", "filler": "wire_chat", "locality": "ThirdParty", "host": "cedar.invalid", "base_path": "/v1",
            "login": {"login": id("login"), "account": id("account")}, "codecs": {"Generate": "openai.chat"}, "requests_a_minute": 0,
            "cache": pack_model_routing::forms::CacheWindows::default(), "prepaid": false, "sends_output_cap": false, "max_output_tokens": 0});
        c.owner("model.provider.put", provider);
        let model = json!({"id": "fam/cedar-1", "kinds": ["Generate"], "takes_images": false, "takes_audio": false, "context_tokens": 32768, "max_output_tokens": 4096,
            "prices": pack_model_routing::forms::Prices::default(), "descriptions": ["cedar", "", "", ""], "scores": [], "retires_at": null, "abilities": []});
        c.owner("model.model.put", model);
        let offer = json!({"name": "cedar", "model": "fam/cedar-1", "provider": "cedar", "wire_model": "cedar", "kinds": ["Generate"], "paid": "Plan"});
        c.owner("model.offer.put", offer);
        c.set(
            "model.roles",
            json!({"Map": {"build.hard": {"List": [{"Text": "cedar"}]}}}),
        );
        let state = c.file("orders");
        std::fs::create_dir(&state).unwrap();
        Desk { company: c, state }
    }

    /// The approved order of one more task of the lead's.
    fn work(&self, label: &str) -> Value {
        let ticket = self
            .company
            .ticket(&self.company.team, label, 8_000, |pin, _| {
                pin["args"].as_array_mut().unwrap().truncate(3);
            });
        let mut work = json!({"role": "build", "need": "source", "prompt": format!("make {label}"), "effort": null, "offer": null, "product": "Result"});
        for field in [
            "ticket",
            "target",
            "assignment",
            "difficulty",
            "entry",
            "inputs",
            "order",
            "deadline",
            "unit",
        ] {
            work[field] = ticket[field].clone();
        }
        work["ticket"] = json!(id(&format!("{label}, ordered")));
        work["target"]["request"] = work["ticket"].clone();
        work["order"]["output_to"] = Value::Null;
        work
    }

    fn submit(&self, by: &Seat, work: &Value) -> Status {
        submit(&self.company.seats, &by.key(), &self.state, &read(work))
    }

    /// The ticket as it was frozen before it was authorized.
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
    let wrong = json!({"at": [["/effort", "huge"], ["/entry", "../worker"], ["/inputs", []], ["/need", "make oak chest"], ["/role", "review"], ["/offer", "other"],
        ["/order/output_to", next["ticket"]], ["/order/limits/machines", []], ["/order/wait", "Open"], ["/target/carrier", lead.id], ["/target/room", next["ticket"]]]});
    for change in wrong["at"].as_array().unwrap() {
        let mut work = next.clone();
        *work.pointer_mut(change[0].as_str().unwrap()).unwrap() = change[1].clone();
        assert_eq!(desk.submit(lead, &work), Status::Rejected, "{change}");
    }

    // The Owner wants to be asked first: the order waits for him.
    c.always_ask(lead);
    assert_eq!(desk.submit(lead, &next), Status::Held);
    assert_eq!(desk.submit(lead, &next), Status::Held);
}
