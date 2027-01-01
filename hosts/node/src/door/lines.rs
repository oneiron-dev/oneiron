use super::{
    INVITE_LINE_PREFIX, INVITE_LINE_UNREADABLE, InviteLine, MACHINE_LINE_PREFIX,
    MACHINE_LINE_UNREADABLE, MachineLine,
};
use core_base::fingerprint::{Id, Purpose};
use core_machine::{
    MachineId,
    pairing::{ChallengeBoundPin, PairingLinkId},
};
use core_people::InvitationId;
use core_vault::{
    VaultId,
    checkpoint::{CheckpointId, PairingPin, QuorumPolicy},
};
use proptest::prelude::*;

// Version, no address, three IDs, challenge, no checkpoint, quorum, integrity tag.
const MIN_MACHINE_BYTES: usize = 1 + 1 + 3 * 34 + 32 + 1 + 2 + 4;

fn change_digit(text: &str, prefix: &str, at: usize) -> String {
    assert!(text.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-'));
    let body = text.strip_prefix(prefix).unwrap();
    assert!(
        body.bytes()
            .all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f'))
    );
    let mut changed = text.as_bytes().to_vec();
    let digit = &mut changed[prefix.len() + at % body.len()];
    *digit = if *digit == b'a' { b'b' } else { b'a' };
    String::from_utf8(changed).unwrap()
}

proptest! {
    #[test]
    fn a_chat_line_round_trips_but_a_changed_digit_is_refused(
        address in prop::option::of("[a-z0-9.-]{1,32}:[1-9][0-9]{0,4}"),
        rooted in any::<bool>(), checkpoint in any::<bool>(),
        seeds in any::<[[u8; 8]; 5]>(), challenge in any::<[u8; 32]>(),
        secret in any::<[u8; 32]>(), flip in any::<usize>(),
    ) {
        let vault = VaultId(Id::of(Purpose::new("prop.vault"), &[&seeds[0]]));
        let machine = Id::of(Purpose::new("prop.machine"), &[&seeds[1]]);
        let invitation = InvitationId::of(&[&seeds[2]]);
        let line = InviteLine::new(address.clone(), rooted.then_some(vault), machine, invitation, secret);
        let text = line.encode();
        prop_assert_eq!(InviteLine::parse(&text).unwrap(), line);
        let bad = change_digit(&text, INVITE_LINE_PREFIX, flip);
        let error = InviteLine::parse(&bad).unwrap_err();
        prop_assert_eq!(error.word(), INVITE_LINE_UNREADABLE);

        let offer = ChallengeBoundPin {
            link: PairingLinkId(Id::of(Purpose::new("prop.link"), &[&seeds[3]])),
            challenge,
            pin: PairingPin {
                vault,
                checkpoint: checkpoint.then(|| CheckpointId::of(&[&seeds[4]])),
                quorum: QuorumPolicy::owner_roots(std::iter::empty()),
            },
            shown_on: MachineId(machine),
        };
        let line = MachineLine::new(address, offer);
        let text = line.encode();
        prop_assert_eq!(MachineLine::parse(&text).unwrap(), line);
        prop_assert!(text.len() >= MACHINE_LINE_PREFIX.len() + 2 * MIN_MACHINE_BYTES);
        let bad = change_digit(&text, MACHINE_LINE_PREFIX, flip);
        let error = MachineLine::parse(&bad).unwrap_err();
        prop_assert_eq!(error.word(), MACHINE_LINE_UNREADABLE);
    }

    #[test]
    fn unreadable_lines_report_the_contract_word(
        text in any::<String>(),
        short in prop::collection::vec(any::<u8>(), 0..MIN_MACHINE_BYTES),
        mut version in prop::collection::vec(any::<u8>(), 1..=201),
    ) {
        use core_base::hex::encode;
        if version[0] == 1 {
            version[0] = 2;
        }
        let refuse = |input: &str| {
            assert_eq!(MachineLine::parse(input).unwrap_err().word(), MACHINE_LINE_UNREADABLE);
            assert_eq!(InviteLine::parse(input).unwrap_err().word(), INVITE_LINE_UNREADABLE);
        };
        let starts_line = |prefix: &str| text.trim_start().starts_with(prefix);
        if starts_line(MACHINE_LINE_PREFIX) || starts_line(INVITE_LINE_PREFIX) {
            refuse(&format!("!{text}"));
        } else {
            refuse(&text);
        }
        refuse(&format!("{MACHINE_LINE_PREFIX}{}", encode(&short)));
        for prefix in [MACHINE_LINE_PREFIX, INVITE_LINE_PREFIX] {
            refuse(&format!("{prefix}{}", encode(&version)));
            let body = text.trim_end();
            let valid = body.len().is_multiple_of(2) &&
                body.bytes().all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f'));
            let suffix = if valid { "g" } else { "" };
            refuse(&format!("{prefix}{text}{suffix}"));
        }
    }
}
