//! The pure rules the closed send keeps, as values (PORT of old
//! `crates/oneiron/src/counterparty_contact/trusted_contact_notice.rs` and `crates/oneiron/src/outbound/retry_edge.rs`):
//! a channel's delivery state as it is published, and when a send proved not delivered may be tried again. No code of
//! this crate sends; NOTES.md, "What the open send must do", says what the send needs before it is built.

use core_pack_api::rows::scope::Moment;
/// The state of a delivery, as `channels` publishes it (`channels.delivery`).
pub use forms_channels::DeliveryState;

/// The least wait before a notice proved not delivered is tried again: the 60 seconds of old `retry_edge.rs`.
pub const RETRY_AFTER_SECONDS: u64 = 60;

/// The moment a send proved not delivered at `failed_at` may be tried again: not before the later of the floor and
/// the channel's own retry edge, where it gives one (old FIX 11660).
pub fn retry_at(failed_at: Moment, channel_edge: Option<Moment>) -> Moment {
    let floor = Moment(failed_at.0.saturating_add(RETRY_AFTER_SECONDS * 1_000));
    channel_edge.map_or(floor, |edge| Moment(edge.0.max(floor.0)))
}
