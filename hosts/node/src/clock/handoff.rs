//! One handoff per open item, under the foreground clock's vault/world lock.
//! Only consumer evidence can move a published intent out of unknown.
mod answer;
mod credentials;
mod intent;
mod job;
mod peer;
mod projection;
mod wire;

pub use wire::{
    Acceptance, Binding, Fault, ItemKey, Outcome, Reply, Request, Status, source_revision,
};

use super::{ClockResult, Profile, Store, Wake, stopping};
use crate::vault_ids::whole_id;
use core_base::Id;
use core_rows::scope::Moment;
use intent::{Destination, Intent};
use projection::Candidate;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Receiver {
    pub person: Id,
    pub socket: PathBuf,
}

pub(super) fn validate(p: &Profile, raw: Option<&serde_json::Value>) -> ClockResult<()> {
    if let Some(v) = raw {
        super::valid(*v == serde_json::json!(p.receivers))?;
    }
    peer::validate(p)
}

// The guard and its stop watcher have both finished at this point, even
// when the harness failed. A failed turn can still have committed requests.
pub(super) fn after_turn(p: &Profile, store: &Store, control: &super::Control) -> ClockResult<()> {
    job::reconcile_reports(p, store);
    if let Some(wake) = p.continuing(control) {
        sweep(p, store, &wake)?;
    }
    Ok(())
}

fn destination(p: &Profile, c: &Candidate) -> Result<Destination, Fault> {
    if c.binding.key.kind == "job" {
        let ticket = c
            .text
            .strip_prefix("ticket:")
            .and_then(whole_id)
            .ok_or(Fault::Mismatch)?;
        return Ok(Destination::Ticket(ticket));
    }
    p.receivers
        .iter()
        .find(|r| r.person == c.binding.handler)
        .cloned()
        .map(Destination::Person)
        .ok_or(Fault::NoReceiver)
}

fn deliver(p: &Profile, store: &Store, c: Candidate, stop: &str) -> ClockResult<()> {
    let dest = match destination(p, &c) {
        Ok(d) => d,
        Err(f) => {
            eprintln!("clock.handoff: {f:?}");
            return Ok(());
        }
    };
    let Some(cut) = c.source(p) else {
        return Ok(());
    };
    let mut intent = Intent::new(c.binding.clone(), dest);
    intent.save(store)?;
    let result = match &intent.destination {
        Destination::Ticket(t) => {
            let ticket = *t;
            if let Some(order) = job::lookup(p, &c.binding, ticket) {
                intent.placed(Ok(order));
                Ok(())
            } else {
                projection::current(p, &c, &cut, stop)
                    .map(|()| intent.placed(job::place(p, &c.binding, ticket)))
            }
        }
        Destination::Person(r) => peer::connect(p, r).and_then(|s| {
            projection::current(p, &c, &cut, stop)?;
            intent.observe(peer::exchange(
                s,
                Request::Accept {
                    binding: c.binding,
                    text: c.text,
                },
            ));
            Ok(())
        }),
    };
    if let Err(f) = result {
        eprintln!("clock.handoff: {f:?}");
        intent.unsent(store)?;
    } else {
        intent.save(store)?;
    }
    Ok(())
}

pub(super) fn sweep(p: &Profile, store: &Store, wake: &Wake) -> ClockResult<()> {
    job::reconcile_reports(p, store);
    let Some(control) = wake.live() else {
        return Ok(());
    };
    let Some(open) = projection::open(p) else {
        return Ok(());
    };
    // A read proves the carrier still has its own authority. Resolve all old
    // bindings before considering even a valid replacement route.
    let Some(home) = open["receipt"]["machine"].as_str().and_then(whole_id) else {
        return Ok(());
    };
    let keys = intent::recover(p, store, home, &control.stop_revision)?;
    let Some(items) = projection::routed(p, &open) else {
        return Ok(());
    };
    for c in items {
        if stopping() {
            break;
        }
        if !keys.contains(&c.binding.key) {
            deliver(p, store, c, &control.stop_revision)?;
        }
    }
    Ok(())
}

#[cfg(test)]
impl Binding {
    fn example(kind: &str) -> Self {
        use proofs_host::seats::id;
        Binding {
            key: ItemKey {
                vault: id("vault"),
                place: core_rows::scope::Place::whole_world(id("world")),
                room: id("room"),
                kind: kind.into(),
                item: id("request"),
            },
            asker: id("lead"),
            source: [6; 32],
            messages: vec![],
            lead: id("lead"),
            carrier: id("carrier"),
            handler: id("handler"),
            rule: id("route"),
        }
    }

    fn profile(&self, dir: &std::path::Path) -> Profile {
        serde_json::from_value(serde_json::json!({
            "vault": self.key.vault, "place": self.key.place, "room": self.key.room,
            "lead": self.lead, "carrier": self.carrier, "seats": dir.join("door"),
            "carrier_key": dir.join("carrier-key"), "new": dir.join("new"),
            "lead_key": dir.join("lead-key"),
        }))
        .unwrap()
    }
}
