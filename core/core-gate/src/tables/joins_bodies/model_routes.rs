//! Gate-level joins for the `scope.model_routes` Vault Setting: default isolation, canonical
//! authoring and readback via `core_gate_read::model_routes::read`, both boundaries of the risky
//! class (ordinary non-Owner refused; explicit live Owner Grant naming `scope.model_routes` OR
//! Owner moving the mark to normal, with prospective withdrawal and existing signer handoff),
//! signed sync across paired Gates, and clearing in a reopened vault.

use super::*;
use crate::core_body::part_b::machine;
use crate::open::{OpenArgs, OpenRequest, Start, StoreAt};
use crate::receive::exchange_until_quiet;
use core_gate_read::model_routes::{self, Destination, Endpoint, KEY_MODEL_ROUTES};
use core_grant::GrantId;
use core_machine::pairing::ChallengeBoundPin;
use core_scope::route::{Carry, Route};
use core_setting::{DefaultRow, SlotStanding, Source};
use core_vault::SignedAct;

fn world_a() -> Place {
    Place::whole_world(id("model route world a"))
}

fn world_b() -> Place {
    Place::whole_world(id("model route world b"))
}

fn project_place() -> Place {
    Place {
        project: Axis::One(id("model route project")),
        ..world_a()
    }
}

fn route_alpha() -> Name {
    Name::new("model.route.alpha")
}

fn route_beta() -> Name {
    Name::new("model.route.beta")
}

fn endpoint_primary() -> Endpoint<'static> {
    Endpoint {
        provider: "provider-one",
        filler: "filler-one",
        codec: "codec-one",
        scheme: "https",
        host: "models.example.test",
        port: 443,
        base_path: "/v1",
        account: Some("acct-one"),
        custody: Some("custody-one"),
        server: Some(("srv-key-1", "srv-one", id("server-entry-1"))),
    }
}

fn endpoint_alternate() -> Endpoint<'static> {
    Endpoint {
        host: "other.example.test",
        ..endpoint_primary()
    }
}

fn target_primary(route: &Name) -> Id {
    model_routes::target(route, &endpoint_primary())
}

fn target_alternate(route: &Name) -> Id {
    model_routes::target(route, &endpoint_alternate())
}

fn empty_map() -> Value {
    Value::Map(BTreeMap::new())
}

fn author_map(
    base: &Value,
    route: &Name,
    target: Id,
    bounds: &[(Place, Option<u8>)],
    users: &[(Id, Name)],
) -> (Value, Vec<Id>) {
    model_routes::preview(base, route, target, bounds, users)
        .expect("canonical model_routes preview succeeds")
}

fn set_slot(value: Value) -> SlotValue {
    SlotValue {
        key: KEY_MODEL_ROUTES,
        place: SettingPlace::Vault,
        value,
    }
}

fn clear_slot() -> Slot {
    Slot {
        key: KEY_MODEL_ROUTES,
        place: SettingPlace::Vault,
    }
}

fn read_external(gate: &Gate, route: &Name, target: Id, visible: &[Place]) -> (Route, Option<Id>) {
    model_routes::read(
        &gate.store.snapshot(),
        &gate.tables.keys,
        route,
        Destination::External(target),
        visible,
    )
}

fn read_home(gate: &Gate, route: &Name, visible: &[Place]) -> (Route, Option<Id>) {
    model_routes::read(
        &gate.store.snapshot(),
        &gate.tables.keys,
        route,
        Destination::Home,
        visible,
    )
}

fn vault_row_version(gate: &Gate) -> Option<Id> {
    gate.store
        .snapshot()
        .get(&core_setting::value_row_key(
            &KEY_MODEL_ROUTES,
            &SettingPlace::Vault,
        ))
        .map(|row| row.version())
}

/// A non-Owner human with their own device keystore (not held by the Gate), exercising the real
/// `SIGN_THIS_FIRST` device handoff for signed Vault Setting acts.
struct DeviceMember {
    id: PersonId,
    device: Keystore,
    key: KeyHandle,
}

impl DeviceMember {
    fn enrol(b: &mut Bench, label: &str, ms: u64) -> Self {
        let me = b.owner;
        let invite = people_verbs::InviteArgs {
            kind: PersonKind::Human,
            label: label.into(),
            lasts: 1_000_000,
            by_link: false,
            asks_account: false,
        };
        let invited: people_verbs::Invited = done_as(b.call(
            me,
            &format!("invite device {label}"),
            people_verbs::INVITE,
            &invite,
            vault(),
            ms,
        ));
        done(b.call(
            me,
            &format!("accept device {label}"),
            people_verbs::ACCEPT,
            &people_verbs::InvitationArgs {
                invitation: invited.invitation,
            },
            vault(),
            ms + 1,
        ));
        let mut device = Keystore::in_memory();
        let key = device.generate();
        let public = device.public(&key).expect("member device public key");
        let message = possession_message(
            b.gate.folded.vault.vault(),
            invited.person,
            public,
            KeyClass::Device,
        );
        let possession = device
            .sign(&key, PURPOSE_KEY_POSSESSION, &message)
            .expect("device signs possession");
        let enrol = people_verbs::EnrolKeyArgs {
            person: invited.person,
            key: public,
            class: KeyClass::Device,
            possession: Some(possession),
        };
        let held = match b.call(
            me,
            &format!("enrol device {label}"),
            people_verbs::ENROL_KEY,
            &enrol,
            vault(),
            ms + 2,
        ) {
            CallAnswer::Held { held, .. } => held,
            other => panic!("expected Held for key enrolment, got {other:?}"),
        };
        let confirmed =
            crate::walk::bench::confirm_held(&mut b.gate, &held, at(ms + 2), |gate, a, t| {
                let call = CallId::of(&[format!("confirm device key {label}").as_bytes()]);
                let message = gate.challenge_for(call, t).message();
                let presented = Presented::Key {
                    key: gate.keystore.public(&me).expect("owner key"),
                    signature: gate
                        .keystore
                        .sign(&me, core_people::proof::PURPOSE_CALLER_PROOF, &message)
                        .expect("owner signs"),
                };
                let input = ActInput {
                    args: postcard::to_allocvec(a).expect("confirm args encode"),
                    ..ActInput::default()
                }
                .encode();
                gate.call(
                    CallReq {
                        call,
                        verb: Name::new("checkin.answer"),
                        input,
                        presented,
                        for_whom: None,
                        place: vault(),
                    },
                    t,
                )
            });
        assert!(confirmed.refused.is_empty(), "{:?}", confirmed.refused);
        Self {
            id: invited.person,
            device,
            key,
        }
    }

    fn prove(&self, gate: &Gate, call: CallId, ms: u64) -> Presented {
        let message = gate.challenge_for(call, at(ms)).message();
        let public = self.device.public(&self.key).expect("member public key");
        let signature = self
            .device
            .sign(
                &self.key,
                core_people::proof::PURPOSE_CALLER_PROOF,
                &message,
            )
            .expect("member signs challenge");
        Presented::Key {
            key: public,
            signature,
        }
    }

    fn call<T: Serialize>(
        &self,
        gate: &mut Gate,
        label: &str,
        verb: Name,
        args: &T,
        ms: u64,
    ) -> CallAnswer {
        let call = CallId::of(&[label.as_bytes()]);
        let presented = self.prove(gate, call, ms);
        let bytes = postcard::to_allocvec(args).expect("setting args encode");
        gate.call(
            CallReq {
                call,
                verb,
                input: ActInput {
                    args: bytes,
                    ..ActInput::default()
                }
                .encode(),
                presented,
                for_whom: None,
                place: vault(),
            },
            at(ms),
        )
    }

    fn hand_signed(&self, gate: &Gate, label: &str, ms: u64) {
        let call = CallId::of(&[label.as_bytes()]);
        let proof = self.prove(gate, call, ms);
        let frames = gate.acts_to_sign(call, &proof, at(ms));
        assert!(!frames.is_empty(), "expected act frame to sign");
        let signed = frames
            .into_iter()
            .map(|body| SignedAct::sign(body, &self.device, &self.key).expect("member signs act"))
            .collect();
        gate.hand_signed_acts(call, signed);
    }

    fn call_signing<T: Serialize>(
        &self,
        gate: &mut Gate,
        label: &str,
        verb: Name,
        args: &T,
        ms: u64,
    ) -> CallAnswer {
        let first = self.call(gate, label, verb.clone(), args, ms);
        assert_eq!(
            word(first),
            crate::words::SIGN_THIS_FIRST,
            "non-owner signed vault write uses existing SIGN_THIS_FIRST handoff"
        );
        self.hand_signed(gate, label, ms);
        self.call(gate, label, verb, args, ms)
    }
}

fn open_folder_gate(folder: &std::path::Path, start: Start, ms: u64) -> Gate {
    let args = OpenArgs::new(
        StoreAt::Folder(folder.join("vault")),
        Keystore::open(&folder.join("keys")).expect("keystore opens"),
        at(ms),
    )
    .start(start)
    .first_person("Owner");
    Gate::open(args).expect("gate opens")
}

fn reopen_folder_gate(folder: &std::path::Path, ms: u64) -> Gate {
    let args = OpenArgs::new(
        StoreAt::Folder(folder.join("vault")),
        Keystore::open(&folder.join("keys")).expect("keystore opens"),
        at(ms),
    );
    Gate::open_existing(OpenRequest::from(args)).expect("rooted vault reopens")
}

fn owner_call<T: Serialize>(
    gate: &mut Gate,
    label: &str,
    verb: Name,
    args: &T,
    ms: u64,
) -> CallAnswer {
    let call = CallId::of(&[label.as_bytes()]);
    let presented = gate
        .present_signing_key(call, at(ms))
        .expect("owner signing key present");
    let bytes = postcard::to_allocvec(args).expect("args encode");
    gate.call(
        CallReq {
            call,
            verb,
            input: ActInput {
                args: bytes,
                ..ActInput::default()
            }
            .encode(),
            presented,
            for_whom: None,
            place: vault(),
        },
        at(ms),
    )
}

fn pair_and_sync(primary: &mut Gate, peer: &mut Gate, ms: u64) {
    let link = machine::ShowLinkArgs {
        reach: Reach::Vault,
        answer: None,
        temporary: None,
    };
    let offer: ChallengeBoundPin = done_as(owner_call(
        primary,
        "pair show link",
        machine::SHOW_LINK,
        &link,
        ms,
    ));
    let answer = peer
        .answer_pairing(&offer, at(ms + 1))
        .expect("peer answers pairing");
    done(owner_call(
        primary,
        "pair redeem",
        machine::REDEEM,
        &answer,
        ms + 2,
    ));
    sync_quiet(primary, peer, ms + 10);
}

fn sync_quiet(primary: &mut Gate, peer: &mut Gate, ms: u64) {
    let done = exchange_until_quiet(primary, peer, at(ms), 8);
    assert!(done.quiet, "exchange must settle cleanly");
    for (ra, rb) in &done.reports {
        assert!(ra.refused.is_empty(), "primary refusals: {:?}", ra.refused);
        assert!(rb.refused.is_empty(), "peer refusals: {:?}", rb.refused);
    }
}

fn naming_grant_id(gate: &Gate, holder: Holder, power: &Name) -> GrantId {
    gate.folded
        .grant
        .standing_of(&holder)
        .into_iter()
        .find(|grant| grant.powers.contains(power))
        .expect("standing grant naming scope.model_routes")
        .id
}

/// Signed sync across paired Gates and clearing in a reopened vault.
#[test]
fn model_routes_signed_sync_and_clear_in_reopened_vault() {
    let primary_dir = tempfile::tempdir().expect("primary dir");
    let peer_dir = tempfile::tempdir().expect("peer dir");
    let mut primary = open_folder_gate(primary_dir.path(), Start::OwnersKey, 1_000);
    let mut peer = open_folder_gate(peer_dir.path(), Start::Joining, 1_050);
    pair_and_sync(&mut primary, &mut peer, 1_100);

    let alpha = route_alpha();
    let target_a = target_primary(&alpha);
    let visible = [world_a()];
    let (authored, _) = author_map(
        &empty_map(),
        &alpha,
        target_a,
        &[(world_a(), Some(level::PRIVATE))],
        &[],
    );

    let change: Change = done_as(owner_call(
        &mut primary,
        "owner sets route before sync",
        SET,
        &set_slot(authored),
        1_200,
    ));
    assert!(change.signed);
    sync_quiet(&mut primary, &mut peer, 1_250);
    assert_eq!(primary.folded.setting, peer.folded.setting);

    let expected = Route {
        name: alpha.clone(),
        carries: vec![Carry {
            bound: world_a(),
            floor: level::PRIVATE,
        }],
    };
    let (primary_route, primary_rev) = read_external(&primary, &alpha, target_a, &visible);
    let (peer_route, peer_rev) = read_external(&peer, &alpha, target_a, &visible);
    assert_eq!(primary_route, expected);
    assert_eq!(peer_route, expected);
    assert!(primary_rev.is_some() && peer_rev.is_some());

    // Reopen primary from disk: authored route persists, then clear removes carries locally & on peer.
    drop(primary);
    let mut reopened = reopen_folder_gate(primary_dir.path(), 1_300);
    assert_eq!(
        read_external(&reopened, &alpha, target_a, &visible),
        (expected, primary_rev),
        "reopened vault preserves settled route map and revision"
    );

    let cleared: Change = done_as(owner_call(
        &mut reopened,
        "owner clears in reopened vault",
        CLEAR,
        &clear_slot(),
        1_350,
    ));
    assert!(cleared.signed);
    assert_eq!(
        read_external(&reopened, &alpha, target_a, &visible),
        (
            Route {
                name: alpha.clone(),
                carries: Vec::new(),
            },
            None,
        )
    );
    let after_clear: ValueInForce = done_as(owner_call(
        &mut reopened,
        "read after clear",
        READ,
        &KEY_MODEL_ROUTES,
        1_360,
    ));
    assert_eq!(after_clear.value, empty_map());
    assert_eq!(after_clear.source, Source::Default);
    assert_eq!(after_clear.mark, Some(SetBy::Risky));

    sync_quiet(&mut reopened, &mut peer, 1_400);
    assert_eq!(reopened.folded.setting, peer.folded.setting);
    assert_eq!(
        read_external(&peer, &alpha, target_a, &visible),
        (
            Route {
                name: alpha.clone(),
                carries: Vec::new(),
            },
            None,
        ),
        "signed clear syncs to peer"
    );

    drop(reopened);
    let reopened_again = reopen_folder_gate(primary_dir.path(), 1_500);
    assert_eq!(
        read_external(&reopened_again, &alpha, target_a, &visible),
        (
            Route {
                name: alpha,
                carries: Vec::new(),
            },
            None,
        ),
        "cleared state persists across reopen"
    );
}
