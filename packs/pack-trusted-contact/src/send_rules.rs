//! The pure rules the closed send keeps, as values (PORT of old
//! `crates/oneiron/src/counterparty_contact/trusted_contact_notice.rs` and `crates/oneiron/src/outbound/retry_edge.rs`):
//! what a channel's delivery state makes of a notice, and when a send proved not delivered may be tried again. No
//! code of this crate sends; NOTES.md, "What the open send must do", says what the send needs before it is built.

use core_pack_api::rows::scope::Moment;
use serde::{Deserialize, Serialize};

/// The least wait before a notice proved not delivered is tried again: the 60 seconds of old `retry_edge.rs`.
pub const RETRY_AFTER_SECONDS: u64 = 60;

/// `channels`' delivery state as published (`channels.delivery`, variants 0 to 6 in this order; `Waiting` is
/// gone): a copy in another order reads a real `Failed` as `Delivered`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum DeliveryState {
    Sending,
    Delivered,
    Failed,
    Unknown,
    Cancelled,
    Held,
    Suppressed,
}

/// What a notice is once its send has a delivery state.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoticeState {
    Going,
    Sent,
    Uncertain,
    NotDelivered,
    Withdrawn,
}

/// "Sent" only from `Delivered`; a failure may be tried again; a send still under way is read again; an outcome no
/// one can tell rests `Uncertain` and is never sent again by itself; a suppressed or cancelled send is withdrawn for
/// good (old "notice_denied").
pub fn notice_state_of(delivery: DeliveryState) -> NoticeState {
    match delivery {
        DeliveryState::Delivered => NoticeState::Sent,
        DeliveryState::Failed => NoticeState::NotDelivered,
        DeliveryState::Suppressed | DeliveryState::Cancelled => NoticeState::Withdrawn,
        DeliveryState::Unknown => NoticeState::Uncertain,
        DeliveryState::Sending | DeliveryState::Held => NoticeState::Going,
    }
}

/// The moment a send proved not delivered at `failed_at` may be tried again: not before the later of the floor and
/// the channel's own retry edge, where it gives one (old FIX 11660).
pub fn retry_at(failed_at: Moment, channel_edge: Option<Moment>) -> Moment {
    let floor = Moment(failed_at.0.saturating_add(RETRY_AFTER_SECONDS * 1_000));
    channel_edge.map_or(floor, |edge| Moment(edge.0.max(floor.0)))
}
