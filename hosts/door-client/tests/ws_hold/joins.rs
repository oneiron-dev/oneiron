use core_base::fingerprint::{Id, Purpose};
use core_machine::{
    MachineId,
    pairing::{ChallengeBoundPin, PairingLinkId},
};
use core_people::InvitationId;
use core_people::acts::{KIND_INVITEE_ACCEPTED, KeyClass};
use core_people::invitee::{InvitationTerms, InviteeAccepted, InviterAdmission, secret_commitment};
use core_people::{PersonId, PersonKind};
use core_secret::Keystore;
use core_vault::checkpoint::{PairingPin, QuorumPolicy};
use core_vault::{ActBody, VaultId};
use host_door_client::{
    OwnKey,
    invite::{
        INVITE_ADDRESS_MISSING, INVITE_LINE_PREFIX, INVITE_LINE_UNREADABLE, InviteLine,
        join_by_invite_line,
    },
    machine::{
        MACHINE_ADDRESS_MISSING, MACHINE_JOIN_WAITING, MACHINE_LINE_PREFIX,
        MACHINE_LINE_UNREADABLE, MachineDoorTarget, MachineJoinRedeemResult, MachineLine,
        decode_machine_redeem, parse_machine_door_address, resolve_machine_door_target,
    },
};
use proptest::prelude::*;
use serde_json::json;

fn sample_line(address: Option<&str>, vault: Option<VaultId>) -> InviteLine {
    InviteLine::new(
        address.map(str::to_owned),
        vault,
        Id::of(Purpose::new("test.machine"), &[b"m1"]),
        InvitationId::of(&[b"inv-1"]),
        [0x5a; 32],
    )
}

fn sample_offer() -> ChallengeBoundPin {
    let root_key = OwnKey::in_memory().public();
    let vault = VaultId(Id::of(Purpose::new("test.vault"), &[b"v1"]));
    let pin = PairingPin {
        vault,
        checkpoint: Some(core_vault::checkpoint::CheckpointId::of(&[b"cp1"])),
        quorum: QuorumPolicy::owner_roots([root_key]),
    };
    ChallengeBoundPin {
        link: PairingLinkId(Id::of(Purpose::new("test.link"), &[b"link-1"])),
        challenge: [0x5au8; 32],
        pin,
        shown_on: MachineId(Id::of(Purpose::new("test.machine"), &[b"m1"])),
    }
}

fn check_line(text: &str, prefix: &str, debug: &str, secret: &[u8; 32]) {
    assert!(text.starts_with(prefix));
    assert!(
        text.bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
    );
    assert!(debug.contains("[hidden]"));
    assert!(!debug.contains(&core_base::hex::encode(secret)));
}

proptest! {
    #[test]
    fn invite_and_machine_lines_round_trip_without_exposing_secrets(
        secret in any::<[u8; 32]>(),
        vault in any::<bool>(),
        host in prop::option::of("[a-z0-9]{1,12}[.][a-z]{1,5}:[0-9]{1,5}"),
    ) {
        let mut offer = sample_offer();
        offer.challenge = secret;
        let invite = InviteLine::new(
            host.clone(), vault.then_some(offer.pin.vault), offer.shown_on.0,
            InvitationId::of(&[b"inv-1"]), secret,
        );
        let machine = MachineLine::new(host.clone(), offer);
        let a = invite.encode();
        let b = machine.encode();
        check_line(&a, INVITE_LINE_PREFIX, &format!("{invite:?}"), &secret);
        let debug = format!("{machine:?}");
        check_line(&b, MACHINE_LINE_PREFIX, &debug, &secret);
        if let Some(address) = host {
            prop_assert!(debug.contains("has_address: true"));
            prop_assert!(!debug.contains(&address));
        }
        prop_assert_eq!(InviteLine::parse(&format!("  {a}\n")).unwrap(), invite);
        prop_assert_eq!(MachineLine::parse(&format!("  {b}\n")).unwrap(), machine);
        prop_assert!(InviteLine::parse(&b).is_err() && MachineLine::parse(&a).is_err());
    }
}

#[test]
fn damaged_lines_get_a_specific_refusal_without_echoing_input() {
    let offer = sample_offer();
    for (address, vault) in [
        (None, Some(offer.pin.vault)),
        (Some("127.0.0.1:45123"), Some(offer.pin.vault)),
        (Some("vault.example.org:9000"), None),
    ] {
        let invite = sample_line(address, vault);
        let machine = MachineLine::new(address.map(str::to_owned), offer.clone());
        assert_eq!(InviteLine::parse(&invite.encode()).unwrap(), invite);
        assert_eq!(MachineLine::parse(&machine.encode()).unwrap(), machine);
        for (prefix, valid) in [
            (INVITE_LINE_PREFIX, invite.encode()),
            (MACHINE_LINE_PREFIX, machine.encode()),
        ] {
            let tail = &valid[..valid.len() - 1];
            let suffix = if valid.ends_with('0') { '1' } else { '0' };
            for bad in [
                String::new(),
                "not-a-machine-line".into(),
                "not-an-invite-line".into(),
                prefix.into(),
                format!("{prefix}zzzz"),
                valid[..valid.len() - 2].into(),
                format!("{tail}{suffix}"),
                format!("{valid}00"),
                format!("{} {}", &valid[..24], &valid[24..]),
                valid.to_uppercase(),
            ] {
                let invite = InviteLine::parse(&bad).unwrap_err();
                let machine = MachineLine::parse(&bad).unwrap_err();
                assert_eq!(invite.word(), INVITE_LINE_UNREADABLE);
                assert_eq!(machine.word(), MACHINE_LINE_UNREADABLE);
                assert!(!machine.is_transport());
                if !bad.is_empty() {
                    assert!(!invite.to_string().contains(&bad));
                    assert!(!machine.to_string().contains(&bad));
                }
            }
        }
    }
}

#[test]
fn bare_addresses_are_sealed_and_invalid_targets_never_create_a_key() {
    const LOCAL: &str = "127.0.0.1:9000";
    const SEALED: &str = "wss://example.com:443/door";
    const PLAIN: &str = "ws://127.0.0.1:9000/custom";
    let machine = MachineLine::new(Some("unix:/tmp/door.sock".into()), sample_offer());
    for (raw, connect, uri, sealed) in [
        (LOCAL, LOCAL, "wss://127.0.0.1:9000/door", true),
        (SEALED, "example.com:443", SEALED, true),
        (PLAIN, LOCAL, PLAIN, false),
    ] {
        let expected = MachineDoorTarget::Tcp {
            connect: connect.into(),
            uri: uri.into(),
            sealed,
        };
        assert_eq!(parse_machine_door_address(raw).unwrap(), expected);
        assert_eq!(
            resolve_machine_door_target(&machine, Some(raw)).unwrap(),
            expected
        );
    }
    for raw in [None, Some("   ")] {
        assert_eq!(
            resolve_machine_door_target(&machine, raw).unwrap(),
            MachineDoorTarget::Unix {
                path: "/tmp/door.sock".into(),
                uri: "ws://localhost/door".into(),
            }
        );
    }
    let dir = tempfile::tempdir().unwrap();
    let keys = dir.path().join("keys");
    let invite = sample_line(None, None).encode();
    for address in [
        "   ",
        "https://example.com:443/door",
        "unix:",
        "ws:///door",
        "wss://",
        "bad host",
    ] {
        let (a, b) = if address.trim().is_empty() {
            (INVITE_ADDRESS_MISSING, MACHINE_ADDRESS_MISSING)
        } else {
            (INVITE_LINE_UNREADABLE, MACHINE_LINE_UNREADABLE)
        };
        assert_eq!(parse_machine_door_address(address).unwrap_err().word(), b);
        assert_eq!(
            join_by_invite_line(&invite, &keys, Some(address))
                .unwrap_err()
                .word(),
            a
        );
        assert!(!keys.exists());
    }
}

#[test]
fn a_machine_redeem_distinguishes_success_waiting_refusal_and_lost_answers() {
    use MachineJoinRedeemResult::{Done, Waiting};
    let offer = sample_offer();
    let machine = MachineId(Id::of(Purpose::new("test.machine"), &[b"m2"]));
    let (vault, admitted_on, link) = (offer.pin.vault, offer.shown_on, offer.link);
    let decode = |reply: &serde_json::Value| decode_machine_redeem(reply.to_string().as_bytes());
    let done = json!({"result":{
        "answer":"done", "machine":machine,"vault":vault,"admitted_on":admitted_on,
        "already_paired":false
    }});
    let waiting = json!({"result":{
        "answer":"waiting", "machine":machine, "vault":vault, "admitted_on":admitted_on,
        "word":MACHINE_JOIN_WAITING, "why":"needs owner press", "link":link
    }});
    assert_eq!(
        decode(&done),
        Ok(Done {
            machine,
            vault,
            admitted_on,
            peer_door: None,
            already_paired: false
        })
    );
    assert_eq!(
        decode(&waiting),
        Ok(Waiting {
            machine,
            vault,
            admitted_on,
            link,
            word: MACHINE_JOIN_WAITING.into(),
            why: "needs owner press".into()
        })
    );
    for (reply, kind) in [(done, "redeem"), (waiting, "waiting")] {
        for (name, field) in [
            ("machine", "machine id"),
            ("vault", "vault id"),
            ("admitted_on", "admitted_on"),
        ] {
            let mut bad = reply.clone();
            bad["result"].as_object_mut().unwrap().remove(name);
            let err = decode(&bad).unwrap_err();
            assert!(err.is_transport());
            assert_eq!(err.why(), format!("{kind} reply missing {field}"));
        }
    }
    let no_link = json!({"result":{"answer":"waiting"}});
    assert_eq!(
        decode(&no_link).unwrap_err().why(),
        "waiting reply missing link id"
    );
    let refused = json!({"error":{"data":{
        "word":"machine.link_used","why":"iroh machine join refused"
    }}});
    let err = decode(&refused).unwrap_err();
    assert_eq!(err.word(), "machine.link_used");
    assert_eq!(err.why(), "iroh machine join refused");
    assert!(!err.is_transport());
}

#[test]
fn sign_invitee_act_refuses_wrong_kind_seq_or_invitation() {
    let dir = tempfile::tempdir().unwrap();
    let (key, created) = OwnKey::open_or_make(dir.path()).unwrap();
    assert!(created);
    let (_, created_again) = OwnKey::open_or_make(dir.path()).unwrap();
    assert!(!created_again);

    let vault = Some(VaultId(Id::of(Purpose::new("test.vault"), &[b"v"])));
    let line = sample_line(Some("127.0.0.1:9000"), vault);
    let mut inviter_ks = Keystore::in_memory();
    let inviter_h = inviter_ks.generate();
    let inviter_pub = inviter_ks.public(&inviter_h).unwrap();
    let terms = InvitationTerms {
        vault,
        invitation: line.invitation(),
        person: PersonId::of(&[b"bob"]),
        kind: PersonKind::Human,
        inviter: PersonId::of(&[b"ann"]),
        machine: line.machine(),
        ends_at: Default::default(),
        secret: secret_commitment(&line.invitation(), line.secret()),
        invitee_key: None,
    };
    let sig = inviter_ks
        .sign(
            &inviter_h,
            core_people::invitee::PURPOSE_INVITER_ADMISSION,
            &terms.message(),
        )
        .unwrap();
    let accepted = InviteeAccepted {
        admission: InviterAdmission {
            terms,
            key: inviter_pub,
            signature: sig,
        },
        secret: *line.secret(),
        key: key.public(),
        class: KeyClass::Device,
    };
    let good = ActBody {
        vault,
        kind: KIND_INVITEE_ACCEPTED,
        payload: postcard::to_allocvec(&accepted).unwrap(),
        signer: key.public(),
        seq: 1,
        parents: Vec::new(),
        at: Default::default(),
        actor: None,
    };
    assert!(key.sign_invitee_act(good.clone(), &line).is_ok());

    let mut wrong_secret = accepted;
    wrong_secret.secret[0] ^= 0xff;
    let invalid = |act| assert!(key.sign_invitee_act(act, &line).is_err());
    invalid(ActBody {
        seq: 2,
        ..good.clone()
    });
    invalid(ActBody {
        vault: None,
        ..good.clone()
    });
    invalid(ActBody {
        signer: inviter_pub,
        ..good.clone()
    });
    invalid(ActBody {
        payload: postcard::to_allocvec(&wrong_secret).unwrap(),
        ..good.clone()
    });
    invalid(ActBody {
        kind: core_base::register::Name::new("grant.act.give"),
        ..good.clone()
    });
    let other = InviteLine::new(
        None,
        vault,
        line.machine(),
        InvitationId::of(&[b"other"]),
        *line.secret(),
    );
    assert!(key.sign_invitee_act(good, &other).is_err());
}
