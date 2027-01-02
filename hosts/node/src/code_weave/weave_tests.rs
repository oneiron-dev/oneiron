//! The weave over a real Store and real stock Git. Each test is its own vault and its own temporary folder.

mod overlap_wake;
mod read_stack;
mod roundtrip;
mod weave;

use core_base::fingerprint::{Id, Purpose};
use core_rows::scope::{Moment, Place};
use core_store::Store;

use super::weave::{Act, ActorClass, CodeWeave, Provenance};

pub(super) fn id(text: &str) -> Id {
    Id::of(Purpose::new("code.weave.test"), &[text.as_bytes()])
}

pub(super) fn vault() -> CodeWeave {
    let (store, write) = Store::open_in_memory();
    CodeWeave::open(
        store,
        write,
        Place::whole_world(id("world")),
        id("machine"),
        id("repository"),
    )
    .unwrap()
}

/// An agent's act at second `at`.
pub(super) fn agent(name: &str, intent: &str, at: u64) -> Act {
    let by = Provenance {
        actor: name.into(),
        class: ActorClass::Agent,
        model: Some("opus-5.6".into()),
        effort: Some("high".into()),
        intent: intent.into(),
        session_id: format!("session-of-{name}"),
    };
    Act {
        by,
        at: Moment(at * 1_000),
    }
}

/// A person's act at second `at`.
pub(super) fn person(name: &str, intent: &str, at: u64) -> Act {
    let by = Provenance {
        actor: name.into(),
        class: ActorClass::Human,
        model: None,
        effort: None,
        intent: intent.into(),
        session_id: "terminal".into(),
    };
    Act {
        by,
        at: Moment(at * 1_000),
    }
}
