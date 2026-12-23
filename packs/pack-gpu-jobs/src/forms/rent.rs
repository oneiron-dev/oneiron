//! The port `gpu.rent`: its forms (postcard; the crate `forms-gpu`'s) for what a provider's pack is asked and answers
//! and for the two operations this pack fills itself (the word on a create, a sweep's report); the label a box carries;
//! and this pack's rows of a box no row knows and of the claim on an attempt that may rent.

use super::all_in;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::rows::scope::Moment;
use core_pack_api::rows::store::{RowKey, View};
pub use forms_gpu::{
    RentDown, RentLookUp, RentQuoteAsk, RentReport, RentState, RentTerms, RentUp, ReportedBox,
    UpTold,
};
use serde::{Deserialize, Serialize};

/// The alphabet of a key's label: base32, lower case.
const LABEL_LETTERS: &[u8; 32] = b"abcdefghijklmnopqrstuvwxyz234567";

/// The label a box carries of its key (`RentUp.key`): the key's 32 bytes in base32 (`a` to `z`, then `2` to `7`; no
/// padding), 52 characters, so that it fits a provider's label of 63. The label is the port's: a filler writes
/// exactly this text on every box it makes and hands exactly it back in a report.
pub fn key_label(key: Id) -> String {
    let bits: Vec<usize> = key
        .as_bytes()
        .iter()
        .flat_map(|byte| (0..8).rev().map(move |bit| usize::from(byte >> bit & 1)))
        .collect();
    bits.chunks(5)
        .map(|five| {
            LABEL_LETTERS[five.iter().fold(0, |index, bit| index << 1 | bit) << (5 - five.len())]
                as char
        })
        .collect()
}

/// Whether a text has the form `key_label` makes: 52 characters of its alphabet, the last of which holds the key's
/// last bit and four zero bits (`a` or `q`). A label of another form proves nothing about any box.
pub fn is_key_label(text: &str) -> bool {
    text.len() == 52
        && text.bytes().all(|byte| LABEL_LETTERS.contains(&byte))
        && text.ends_with(['a', 'q'])
}

/// The state of a box a sweep showed that no row of the vault knows.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum UnknownBoxState {
    /// A sweep showed it. Nothing was asked of its provider.
    Shown,
    /// The Owner let it go; the provider has not said that it is gone. Only read, from a row written before the
    /// state held its moment: a let-go writes `LettingGoSince`.
    LettingGo,
    /// The provider said it is gone, or a whole report no longer shows it.
    Gone,
    /// The Owner let it go, first at `since`, and the provider has not said that it is gone. `still_shown`: a report
    /// showed the box after the last request to take it down, so that request did not take, and the Owner's verb
    /// asks again.
    LettingGoSince { since: Moment, still_shown: bool },
}

/// A `gpu.unknown_box` row: ids, the provider's name of the box and its status. No content.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct UnknownBoxRow {
    pub provider: Name,
    pub account: Id,
    pub resource: String,
    pub key_label: String,
    pub status: String,
    /// The moment of the report that first showed it.
    pub since: Moment,
    pub state: UnknownBoxState,
}

/// One unknown box as `gpu.unknown_box.list` gives it; `unknown` is the id `gpu.unknown_box.let_go` takes.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct UnknownBoxSeen {
    pub unknown: Id,
    pub row: UnknownBoxRow,
}

// ---- The claim on one attempt of an order that may rent ----

/// The facts a claim stands on, each as the rows gave it when the claim was written: ids and the versions of the
/// rows. Any of them changed is another decision, and is taken again before money is asked for.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClaimFacts {
    /// The lead's ticket, its dispatch and when its job is over (`all_in::Ask::limit`); the line that pays.
    pub ticket: Id,
    pub dispatch: Id,
    pub deadline: Moment,
    pub line: Id,
    /// The pinned workload.
    pub pin: Id,
    /// The versions of the rows of the order, of its open marker, of the lead's authority and of the workload.
    pub order: Id,
    pub open: Id,
    pub authority: Id,
    pub workload: Id,
    /// The homes that could run the order and were only busy, each with a digest of what it offers. What a pass
    /// measures again (free memory, who holds a device, when it was seen) is no part of the digest.
    pub homes: Vec<(Id, [u8; 32])>,
}

/// The reservation at the line's issuer that a box is paid from.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RentLease {
    pub line: Id,
    pub generation: u64,
    pub hold: Id,
    pub take: u32,
    /// The id of the paid effect: made of the attempt, the round and the operation, never the attempt's own key.
    pub effect: Id,
    pub amount: u64,
    pub payer: Id,
}

/// A box that was paid for, as the claim that paid for it keeps it. Nothing here is written again but `stopped`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rental {
    pub box_id: Id,
    /// The key of the attempt the box is for.
    pub attempt: Id,
    pub lease: RentLease,
    /// The offer exactly as it was authorised: the asset, the tariff and the absolute end.
    pub offer: all_in::Offer,
    /// The Grants it was authorised under, and each limit it was admitted under at the version read.
    pub under: Vec<Id>,
    pub restrictions: Vec<(RowKey, Id)>,
    /// The order was stopped before the box ran anything: a create that has not left does not leave.
    pub stopped: bool,
}

/// Who has one attempt of an order.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ClaimState {
    /// Nobody: every home that could run it has been busy since `ClaimRow::busy_since`.
    Waiting,
    /// Nobody: a box may be rented. Nothing is paid, and a home that is free first takes the attempt.
    Proposed,
    /// Nobody: the reservation for a box did not fit a limit of this account. No other account is tried.
    CapReached {
        provider: Name,
        account: Id,
        at: Moment,
    },
    /// A home machine.
    Home { machine: Id },
    /// A box.
    Rented(Box<Rental>),
}

/// A `gpu.claim` row, keyed by the order's id, `/`, then the attempt's number. The home branch and the rent write
/// the same row, each expecting it as it read it, so one of them has the attempt; a create is bound to it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClaimRow {
    pub facts: ClaimFacts,
    pub busy_since: Moment,
    /// Which try at a reservation this is: a draw that was refused or given back is never paid under its old id.
    pub round: u32,
    pub state: ClaimState,
}

/// What a claim nobody has leaves at its key when it goes: the last round the attempt came to. What a round reserved
/// is found at the issuer by its number alone, so all of it can still go back, and the next claim on the attempt
/// starts under a round that was never used.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClaimOver {
    pub last_round: u32,
}

impl ClaimRow {
    pub fn key(order: Id, n: u16) -> RowKey {
        crate::body::numbered(crate::kinds::CLAIM, order, n)
    }

    /// The last round attempt `n` came to, by the claim on it or by what a gone one left; 0 before its first.
    pub fn last_round(view: &dyn View, order: Id, n: u16) -> u32 {
        let Some(row) = view.get(&ClaimRow::key(order, n)) else {
            return 0;
        };
        match row.read_in_form::<ClaimRow>() {
            Ok(claim) => claim.round,
            Err(_) => row
                .read_in_form::<ClaimOver>()
                .map_or(0, |over| over.last_round),
        }
    }
}
