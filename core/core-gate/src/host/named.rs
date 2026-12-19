//! The Gate's side of a named send (`core_pack_api::outside::named`): the live job a port answers
//! [`crate::effect::OutsidePort::start_named`] with, and the trusted issuer a host may fill
//! ([`crate::host::Ports::named_issuer`]).
//!
//! Both are closed by default, and no path of this cut opens them: a port that does not fill
//! `start_named` starts nothing and refuses, and a host that fills no issuer authorizes nothing.
//! Nothing stands in for either: no implicit permit, no reader and no other sender.

use core_base::fingerprint::Id;
use core_base::register::{Name, Refusal};
use core_line::{Unit, UnitClass};
use core_pack_api::outside::named::{Quote, Reported, Transport};
use core_rows::scope::{Moment, Place};

/// One named send a port started ([`crate::effect::OutsidePort::start_named`]), drained without
/// waiting. The port keeps what arrived until it is drained.
pub trait Job: Send {
    /// What arrived since the last drain, in order: the head once, then the entity's chunks in the
    /// order they came, then ONE end, after which nothing comes. Empty: nothing new yet. It never
    /// waits for the far side.
    fn drain(&mut self) -> Vec<Event>;
}

/// A job shows its kind alone: nothing of what arrived or what was sent.
impl std::fmt::Debug for dyn Job {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("named::Job")
    }
}

/// One thing a named job tells, in the order it arrived.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    /// The far side's head: its status and its headers, as it sent them.
    Head {
        status: u16,
        headers: Vec<(String, String)>,
    },
    /// The next chunk of the answer's entity.
    Chunk(Vec<u8>),
    /// How the send ended.
    End(End),
}

/// How a named send ended.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum End {
    /// The far side's whole answer arrived.
    Answered,
    /// It failed before its first byte left: the far side has nothing of it.
    BeforeBytes { why: String },
    /// Bytes left and no whole answer came: nobody can tell whether the far side took it.
    Unknown,
}

/// The trusted issuer of named sends: a host's own callback ([`crate::host::Ports::named_issuer`]).
/// It names the read it needs; the Gate makes that read and verifies it, then hands the issuer the
/// signed history ([`Verified`]), the request and report ([`Facts`]) and the line and its uses
/// ([`IssuerFacts`]) separately. Only the issuer decides whether to authorize the send and what
/// to reserve. A body's quote ([`Facts::quote`]) is input to it, never a permit.
/// It can NOT send, read a row or reach a port: it is handed values and answers one.
pub trait Issuer {
    /// The read the issuer needs, by name.
    fn reads(&self) -> Name;
    /// What the issuer gives for one named send.
    fn issue(
        &self,
        read: &Verified,
        facts: &Facts,
        issuer: &IssuerFacts,
    ) -> Result<Issued, Refusal>;
}

/// An issuer, as a host's ports hold it, shows its kind alone: nothing of what it reads or holds.
impl std::fmt::Debug for dyn Issuer + Send + Sync {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("named::Issuer")
    }
}

/// The issuer's read ([`Issuer::reads`]), as the Gate made it and verified it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Verified {
    /// The read, as the issuer named it.
    pub read: Name,
    /// What it read.
    pub bytes: Vec<u8>,
}

/// What the Gate trusts of one named send: the act it is sent under, the endpoint by the key of
/// its map, its name there and its digest, the transport, the body's quote, and, once the answer
/// was read, the reader's [`Reported`] value unchanged.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Facts {
    pub sent_under: Id,
    pub key: Name,
    pub name: String,
    pub digest: Id,
    pub transport: Transport,
    pub quote: Quote,
    pub reported: Reported,
}

/// The provider and payer of a line, the unit it counts and its cap, if any.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    pub provider: String,
    pub payer: Id,
    pub class: UnitClass,
    pub unit: Name,
    pub cap: Option<u64>,
}

/// The proposed use and the uses already active. These facts do not authorize the send.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IssuerFacts {
    pub line: Line,
    pub place: Place,
    pub account: Option<String>,
    pub person: Option<Id>,
    pub tree: Option<Id>,
    pub project: Option<String>,
    pub purpose: Option<String>,
    pub ancestors: Vec<Id>,
    pub at: Moment,
    pub active_uses: Vec<ActiveUse>,
    pub amount: u64,
}

/// One active use with its own line, scope, time and amounts in that line's unit.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ActiveUse {
    pub key: Id,
    pub line: Line,
    pub place: Place,
    pub account: Option<String>,
    pub person: Option<Id>,
    pub tree: Option<Id>,
    pub project: Option<String>,
    pub purpose: Option<String>,
    pub ancestors: Vec<Id>,
    pub at: Moment,
    pub held: u64,
    pub spent: u64,
    pub occupies_slot: bool,
}

/// What a trusted issuer gives for one named send.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Issued {
    /// The scope the send is authorized at: the place whose line holds the amount.
    pub scope: Place,
    /// The amount to reserve, in `unit`.
    pub amount: u64,
    /// The line's unit the amount is in.
    pub unit: Unit,
    /// What the issuer read and decided by, kept with the send.
    pub evidence: Vec<u8>,
}
