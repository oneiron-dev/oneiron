//! The core's port `checkin.notifier`: the core hands an open Check-in ask's notice to the pack
//! that fills it for the agents on the ask's rung, and is told whether the notice was sent.
//!
//! The port is [`PORT`], under Check-in's own name, with one operation inside the vault's machines,
//! [`SEND`]: it takes a [`Notice`] and answers a [`Delivery`]. The core offers it from its Check-in
//! notion ([`port_decl`]) and asks it when draining `checkin.notice` (`core_gate::tick::markers`);
//! it names no pack. A pack fills it with an entry that declares
//! `fills: checkin.notifier checkin.notifier.send`. The forms are declared once here, as `tier_of`
//! and `runner` are, so that the core and the pack that fills the port read one shape.

use crate::declaration::{PortDecl, PortOperation, Reach};
use core_base::fingerprint::Id;
use core_base::register::Name;
use serde::{Deserialize, Serialize};

/// The port, under Check-in's name.
pub const PORT: Name = Name::new("checkin.notifier");
/// Its one operation: a notice of an ask handed to the filler, delivery answered.
pub const SEND: Name = Name::new("checkin.notifier.send");
/// The form of what the core hands the port ([`Notice`]).
pub const NOTICE: Name = Name::new("checkin.notice");
/// The form of what the port answers ([`Delivery`]).
pub const DELIVERY: Name = Name::new("checkin.delivery");
/// Check-in's ask table and kind name, for wakes whose cause is an ask.
pub const ASK_KIND: Name = Name::new("checkin.ask");

/// One notice of an open Check-in ask, handed by the core to the port's filler for the agents on
/// the ask's rung (or every reached rung once held).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Notice {
    pub ask: Id,
    pub to: Vec<Id>,
    pub rung: u32,
    pub class: Name,
    pub effect: Id,
    pub held: bool,
}

/// Whether the port's filler sent the notice (`Sent` lets the notice marker clear; `NotSent` keeps
/// it for the next tick).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Delivery {
    Sent,
    NotSent,
}

/// The core's declaration of the port: offered by its Check-in notion.
pub fn port_decl() -> PortDecl {
    PortDecl::new(PORT, NOTICE, DELIVERY).with(PortOperation::new(
        SEND,
        Reach::Inside,
        NOTICE,
        DELIVERY,
    ))
}
