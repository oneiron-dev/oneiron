// PORTED FROM crates/oneiron/src/campaign/send_hygiene.rs lines 310-527, 560-572 @ fc850abbb26
//! The sender that stays with the person (CRM-I6): which sender one membership's channel uses, decided over the
//! membership's value. The replacement head, its receipt and the owners' notice on a rotation are the spine's writes.
//!
//! A sender is chosen once, at the first touch on a channel (the caller proposes it); after that the stored sender
//! wins, also over a healthier one: another From address on every touch is the problem a sender's health exists to
//! avoid. A dead stored sender stops the member's sends until a human rules (`crm.sender.rotate_on_dead`, off by
//! default: another address would write to the person as a stranger); with it on, the channel moves to the
//! proposed sender and the change stays visible.

use core_pack_api::base::Id;

use crate::member_fold::{MemberChannel, MemberValue, normalize_token};

/// What one binding of a channel's sender decides.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SenderBinding {
    /// First touch on the channel: this value, with the channel and the proposed sender, replaces the head.
    Bound { sender_ref: Id, value: MemberValue },
    /// The stored sender is live and stays. Nothing is written.
    Reused { sender_ref: Id },
    /// The stored sender is dead and the owner's Setting is off, or the proposal is that same sender. Nothing is
    /// written; the member's sends stop.
    RestartRequired { previous_sender_ref: Id, proposed_sender_ref: Id },
    /// The stored sender is dead and the owner's Setting is on: this value replaces the head, its basis kept.
    Rotated { previous_sender_ref: Id, sender_ref: Id, value: MemberValue },
}

/// The binding of `channel`'s sender in the membership `value`. `existing_sender_live` says whether a stored
/// sender still sends; `basis_evidence` is the basis a first touch stores. `Err` when the channel normalizes to
/// nothing.
pub fn bind_sticky_sender(
    value: &MemberValue,
    channel: &str,
    proposed_sender_ref: Id,
    existing_sender_live: bool,
    rotate_on_dead: bool,
    basis_evidence: Id,
) -> Result<SenderBinding, &'static str> {
    let channel = normalize_token(channel);
    if channel.is_empty() {
        return Err("send hygiene channel must not be empty");
    }
    let bound = value.channels.iter().find(|row| row.channel == channel).map(|row| row.sender_ref);
    let Some(previous_sender_ref) = bound else {
        let mut value = value.clone();
        value.channels.push(MemberChannel { channel, basis_evidence, sender_ref: proposed_sender_ref });
        return Ok(SenderBinding::Bound { sender_ref: proposed_sender_ref, value });
    };
    if existing_sender_live {
        return Ok(SenderBinding::Reused { sender_ref: previous_sender_ref });
    }
    if previous_sender_ref == proposed_sender_ref || !rotate_on_dead {
        return Ok(SenderBinding::RestartRequired { previous_sender_ref, proposed_sender_ref });
    }
    let mut value = value.clone();
    for row in value.channels.iter_mut().filter(|row| row.channel == channel) {
        row.sender_ref = proposed_sender_ref;
    }
    Ok(SenderBinding::Rotated { previous_sender_ref, sender_ref: proposed_sender_ref, value })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::member_fold::MemberState;
    use core_pack_api::base::Purpose;
    use proptest::prelude::*;

    const TEST: Purpose = Purpose::new("crm.test");

    fn id(n: u8) -> Id {
        Id::of(TEST, &[&[n]])
    }

    fn member() -> MemberValue {
        MemberValue {
            campaign: id(1),
            state: MemberState::Enrolled,
            channels: vec![MemberChannel { channel: "email".into(), basis_evidence: id(2), sender_ref: id(3) }],
            derivation: None,
        }
    }

    #[test]
    fn a_first_touch_binds_and_a_live_sender_stays_over_a_healthier_one() {
        let Ok(SenderBinding::Bound { sender_ref, value }) = bind_sticky_sender(&member(), " Slack ", id(4), true, false, id(5)) else {
            panic!("a new channel binds");
        };
        assert_eq!(sender_ref, id(4));
        assert_eq!(value.channels[1], MemberChannel { channel: "slack".into(), basis_evidence: id(5), sender_ref: id(4) });
        assert_eq!(bind_sticky_sender(&member(), "email", id(4), true, true, id(5)), Ok(SenderBinding::Reused { sender_ref: id(3) }));
        assert!(bind_sticky_sender(&member(), "  ", id(4), true, true, id(5)).is_err());
    }

    #[test]
    fn a_dead_sender_stops_the_sends_unless_the_owner_lets_it_rotate() {
        let stop = SenderBinding::RestartRequired { previous_sender_ref: id(3), proposed_sender_ref: id(4) };
        assert_eq!(bind_sticky_sender(&member(), "email", id(4), false, false, id(5)), Ok(stop));
        assert!(matches!(bind_sticky_sender(&member(), "email", id(3), false, true, id(5)), Ok(SenderBinding::RestartRequired { .. })));
        let Ok(SenderBinding::Rotated { value, .. }) = bind_sticky_sender(&member(), "email", id(4), false, true, id(5)) else {
            panic!("the owner's Setting rotates a dead sender");
        };
        assert_eq!(value.channels, vec![MemberChannel { channel: "email".into(), basis_evidence: id(2), sender_ref: id(4) }], "the basis stays");
    }

    proptest! {
        #[test]
        fn a_live_stored_sender_is_never_replaced(proposed in 0u8..8, rotate in any::<bool>()) {
            prop_assert_eq!(bind_sticky_sender(&member(), "email", id(proposed), true, rotate, id(9)), Ok(SenderBinding::Reused { sender_ref: id(3) }));
        }
    }
}
