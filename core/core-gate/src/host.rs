//! What only a host and the four entries share: the answer of a call, the ports of a host and its clock. They stood in
//! `types.rs` until the Gate was cut in three. The read side (`core-gate-read`) is handed its times and reaches no port, and it
//! never answers a host, so these stay in the crate of the entries.

use crate::types::{HeldId, Receipt, Times};
use core_base::register::{Name, Refusal};
use std::sync::Arc;

/// What a host gets back from `call`.
#[derive(Clone, Debug)]
pub enum CallAnswer {
    /// The act was applied; its output and its receipt.
    Done { output: Vec<u8>, receipt: Receipt },
    /// The act waits for an ask (the held act and its ask are rows).
    Held { held: HeldId, receipt: Receipt },
    /// The act was refused; the refusal's receipt, when one could be written.
    Refused { refusal: Refusal, receipt: Option<Receipt> },
}

/// The clock port: read again inside a commit to stamp its rows.
pub trait Clock {
    fn now(&self) -> Times;
}

/// The ports the core works without (DESIGN.md 4.3 item 14; step 2, 5.2 R14), each with a
/// working empty state.
#[derive(Default)]
pub struct Ports {
    pub clock: Option<Arc<dyn Clock + Send + Sync>>,
    /// The model that says sure or unsure (empty: unsure, so it asks).
    pub sure_model: Option<Arc<dyn core_checkin::port::DecisionModel + Send + Sync>>,
    /// The notifier (empty: a host lists the asks).
    pub notifier: Option<Arc<dyn core_checkin::port::Notifier + Send + Sync>>,
    /// The embedder (empty: no vectors).
    pub embedder: Option<Arc<dyn core_memory::index::Embedder + Send + Sync>>,
    /// The ports through which an effect leaves the vault's machines, by declared name (empty:
    /// a verb that needs one is reported as not available here).
    pub outside: std::collections::BTreeMap<Name, Arc<dyn crate::effect::OutsidePort + Send + Sync>>,
    /// The path between machines (empty: nothing travels; one driver in memory ships with the
    /// bare host).
    pub path: Option<Box<dyn core_replica::path::Port + Send>>,
}
