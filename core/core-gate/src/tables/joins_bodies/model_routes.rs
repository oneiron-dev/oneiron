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

/// Default isolation, canonical authoring, and strict readback through `model_routes::read`.
#[test]
fn model_routes_default_isolation_and_authoring_through_gate() {
    let mut b = open_with(Vec::new(), Vec::new());
    let alpha = route_alpha();
    let beta = route_beta();
    let target_a = target_primary(&alpha);
    let visible = [world_a(), world_b()];

    let initial: ValueInForce = done_as(b.call(
        b.owner,
        "read initial",
        READ,
        &KEY_MODEL_ROUTES,
        vault(),
        2_000,
    ));
    assert_eq!(initial.value, empty_map());
    assert_eq!(initial.source, Source::Default);
    assert_eq!(initial.standing, SlotStanding::Settled);
    assert_eq!(initial.mark, Some(SetBy::Risky));

    assert_eq!(
        read_external(&b.gate, &alpha, target_a, &visible),
        (
            Route {
                name: alpha.clone(),
                carries: Vec::new(),
            },
            None,
        ),
        "unset Vault Setting carries nothing externally"
    );
    assert_eq!(
        read_home(&b.gate, &alpha, &visible),
        (
            Route {
                name: alpha.clone(),
                carries: vec![
                    Carry {
                        bound: world_a(),
                        floor: level::SEALED,
                    },
                    Carry {
                        bound: world_b(),
                        floor: level::SEALED,
                    },
                ],
            },
            None,
        ),
        "Home route derives whole-world SEALED for visible worlds only"
    );

    // A non-empty DefaultRow still never grants external carries: only a settled Vault row counts.
    let person_a = id("person alpha");
    let person_b = id("person beta");
    let (authored, shared) = author_map(
        &empty_map(),
        &alpha,
        target_a,
        &[(world_b(), Some(level::PUBLIC)), (project_place(), None)],
        &[(person_a, alpha.clone()), (person_b, beta.clone())],
    );
    assert_eq!(shared, vec![person_a], "preview reports shared route users");
    let default_row = DefaultRow {
        key: KEY_MODEL_ROUTES,
        value: authored.clone(),
    };
    let draft = Draft::of(
        core_setting::default_row_key(&KEY_MODEL_ROUTES),
        core_setting::KIND_DEFAULT,
        core_setting::store_place(&SettingPlace::Vault),
        &default_row,
    );
    commit_rows(&mut b.gate, Batch::new().put(draft), at(2_050));
    assert_eq!(
        read_external(&b.gate, &alpha, target_a, &visible),
        (
            Route {
                name: alpha.clone(),
                carries: Vec::new(),
            },
            None,
        ),
        "accepted default row never yields external carries"
    );

    // Non-Map value and non-Vault place are refused at the normal Setting checks.
    let bad_type = SlotValue {
        key: KEY_MODEL_ROUTES,
        place: SettingPlace::Vault,
        value: Value::Bool(true),
    };
    assert_eq!(
        word(b.call(b.owner, "bad type", SET, &bad_type, vault(), 2_060)),
        core_setting::words::WRONG_TYPE
    );
    let bad_place = SlotValue {
        key: KEY_MODEL_ROUTES,
        place: SettingPlace::Machine(b.gate.machine),
        value: authored.clone(),
    };
    assert_eq!(
        word(b.call(b.owner, "bad place", SET, &bad_place, vault(), 2_070)),
        core_setting::words::PLACE_NOT_ADMITTED
    );

    // Owner authors the Vault row through the real Gate.
    let change: Change = done_as(b.call(
        b.owner,
        "owner sets routes",
        SET,
        &set_slot(authored.clone()),
        vault(),
        2_100,
    ));
    assert!(change.signed, "Vault key writes as a signed act");
    let rev1 = vault_row_version(&b.gate).expect("Vault row exists");
    let mut expected_carries = vec![
        Carry {
            bound: world_b(),
            floor: level::PUBLIC,
        },
        Carry {
            bound: project_place(),
            floor: level::PRIVATE,
        },
    ];
    expected_carries.sort_by_key(|carry| carry.bound);
    assert_eq!(
        read_external(&b.gate, &alpha, target_a, &visible),
        (
            Route {
                name: alpha.clone(),
                carries: expected_carries,
            },
            Some(rev1),
        )
    );
    assert_eq!(
        read_external(&b.gate, &alpha, target_alternate(&alpha), &visible),
        (
            Route {
                name: alpha.clone(),
                carries: Vec::new(),
            },
            None,
        ),
        "different target under the same route name carries nothing"
    );

    // Whole-place replacement updates carries and advances the Vault row revision.
    let (updated, _) = author_map(
        &authored,
        &alpha,
        target_a,
        &[(world_a(), Some(level::SEALED))],
        &[],
    );
    done(b.call(
        b.owner,
        "owner replaces route bounds",
        SET,
        &set_slot(updated),
        vault(),
        2_200,
    ));
    let rev2 = vault_row_version(&b.gate).expect("updated Vault row exists");
    assert_ne!(rev2, rev1);
    assert_eq!(
        read_external(&b.gate, &alpha, target_a, &visible),
        (
            Route {
                name: alpha.clone(),
                carries: vec![Carry {
                    bound: world_a(),
                    floor: level::SEALED,
                }],
            },
            Some(rev2),
        )
    );

    // A type-correct Map with malformed entries yields no external carries on strict read.
    let mut malformed = BTreeMap::new();
    malformed.insert("not.a.route".to_string(), Value::Text("bad".to_string()));
    done(b.call(
        b.owner,
        "owner stores malformed map",
        SET,
        &set_slot(Value::Map(malformed)),
        vault(),
        2_300,
    ));
    assert_eq!(
        read_external(&b.gate, &alpha, target_a, &visible),
        (
            Route {
                name: alpha,
                carries: Vec::new(),
            },
            None,
        ),
        "malformed map carries nothing externally"
    );
}

/// Both risky-class boundaries: ordinary non-Owner refused, explicit live Owner Grant works with
/// existing `SIGN_THIS_FIRST` handoff and live revocation stops writes prospectively, and Owner
/// moving the mark to normal works until moved back to risky (ignoring unsigned planted marks).
#[test]
fn model_routes_risky_boundaries_live_grant_revocation_and_mark_move() {
    let mut b = open_with(Vec::new(), Vec::new());
    let me = b.owner;
    let member_dev = DeviceMember::enrol(&mut b, "Member", 2_000);
    let member = Holder::person(member_dev.id);
    b.give(
        "member ordinary setting powers",
        member,
        Some(roles::MEMBER),
        &[SET, CLEAR, MOVE_MARK, powers::READ],
        2_100,
    );

    let alpha = route_alpha();
    let target_a = target_primary(&alpha);
    let visible = [world_a()];
    let (v1, _) = author_map(&empty_map(), &alpha, target_a, &[(world_a(), None)], &[]);
    let (v2, _) = author_map(
        &empty_map(),
        &alpha,
        target_a,
        &[(world_a(), Some(level::PUBLIC))],
        &[],
    );
    let (v3, _) = author_map(
        &empty_map(),
        &alpha,
        target_a,
        &[(project_place(), Some(level::RESTRICTED))],
        &[],
    );

    let asks_before = b.asks();
    assert_eq!(
        word(member_dev.call(
            &mut b.gate,
            "ordinary set",
            SET,
            &set_slot(v1.clone()),
            2_200
        )),
        core_setting::words::RISKY_NEEDS_OWNER
    );
    assert_eq!(
        word(member_dev.call(&mut b.gate, "ordinary clear", CLEAR, &clear_slot(), 2_210)),
        core_setting::words::RISKY_NEEDS_OWNER
    );
    assert_eq!(
        word(member_dev.call(
            &mut b.gate,
            "ordinary move mark",
            MOVE_MARK,
            &MarkMove {
                key: KEY_MODEL_ROUTES,
                to: SetBy::Normal,
            },
            2_220,
        )),
        core_setting::words::MARK_NEEDS_OWNER
    );
    assert_eq!(b.asks(), asks_before, "refusals open no ask");

    // An unsigned planted MarkRow is ignored by the fold.
    let planted = MarkRow {
        key: KEY_MODEL_ROUTES,
        set_by: SetBy::Normal,
    };
    let draft = Draft::in_form(
        core_setting::mark_row_key(&KEY_MODEL_ROUTES),
        core_setting::KIND_MARK,
        core_setting::store_place(&SettingPlace::Vault),
        &planted,
    )
    .expect("mark row draft");
    commit_rows(&mut b.gate, Batch::new().put(draft), at(2_230));
    assert_eq!(
        word(member_dev.call(
            &mut b.gate,
            "ordinary set over planted mark",
            SET,
            &set_slot(v1.clone()),
            2_240,
        )),
        core_setting::words::RISKY_NEEDS_OWNER
    );

    // Boundary 1: explicit live Owner Grant naming `scope.model_routes`.
    let key_power =
        core_grant::judge::setting_key_power(&KEY_MODEL_ROUTES).expect("setting key power");
    b.give(
        "owner grants scope.model_routes",
        member,
        None,
        std::slice::from_ref(&key_power),
        2_300,
    );
    let grant_id = naming_grant_id(&b.gate, member, &key_power);

    let change: Change = done_as(member_dev.call_signing(
        &mut b.gate,
        "member sets under naming grant",
        SET,
        &set_slot(v1),
        2_310,
    ));
    assert!(change.signed);
    assert_eq!(b.asks(), asks_before);
    assert!(
        b.changes()
            .iter()
            .any(|row| row.key == KEY_MODEL_ROUTES && row.under == Some(grant_id.0)),
        "change list records the Owner Grant"
    );
    let rev_grant = vault_row_version(&b.gate).expect("grant write persisted");
    assert_eq!(
        read_external(&b.gate, &alpha, target_a, &visible),
        (
            Route {
                name: alpha.clone(),
                carries: vec![Carry {
                    bound: world_a(),
                    floor: level::PRIVATE,
                }],
            },
            Some(rev_grant),
        )
    );

    // Live grant revocation stops both an in-flight signed handoff and fresh calls prospectively.
    let inflight = "member inflight set";
    let first = member_dev.call(&mut b.gate, inflight, SET, &set_slot(v2.clone()), 2_320);
    assert_eq!(word(first), crate::words::SIGN_THIS_FIRST);
    member_dev.hand_signed(&b.gate, inflight, 2_320);
    done(b.call(
        me,
        "owner takes back naming grant",
        grant_verbs::TAKE_BACK,
        &TakeBack { grant: grant_id },
        vault(),
        2_325,
    ));
    let retry = member_dev.call(&mut b.gate, inflight, SET, &set_slot(v2.clone()), 2_330);
    assert_eq!(
        word(retry),
        core_setting::words::RISKY_NEEDS_OWNER,
        "revocation stops an already-signed in-flight request"
    );
    assert_eq!(
        word(member_dev.call(
            &mut b.gate,
            "member fresh set after revoke",
            SET,
            &set_slot(v2.clone()),
            2_340,
        )),
        core_setting::words::RISKY_NEEDS_OWNER
    );
    assert_eq!(
        read_external(&b.gate, &alpha, target_a, &visible).1,
        Some(rev_grant),
        "authorized write made while grant stood stays in force"
    );

    // Boundary 2: Owner moves mark to normal; ordinary member writes & clears; Owner moves back.
    let moved: SetBy = done_as(b.call(
        me,
        "owner moves mark to normal",
        MOVE_MARK,
        &MarkMove {
            key: KEY_MODEL_ROUTES,
            to: SetBy::Normal,
        },
        vault(),
        2_400,
    ));
    assert_eq!(moved, SetBy::Normal);
    assert_eq!(
        b.gate.folded.setting.mark(&KEY_MODEL_ROUTES),
        Some(SetBy::Normal)
    );

    let change: Change = done_as(member_dev.call_signing(
        &mut b.gate,
        "member sets while normal",
        SET,
        &set_slot(v3),
        2_410,
    ));
    assert!(change.signed);
    let rev_normal = vault_row_version(&b.gate).expect("normal write persisted");
    assert_eq!(
        read_external(&b.gate, &alpha, target_a, &visible),
        (
            Route {
                name: alpha.clone(),
                carries: vec![Carry {
                    bound: project_place(),
                    floor: level::RESTRICTED,
                }],
            },
            Some(rev_normal),
        )
    );

    let back: SetBy = done_as(b.call(
        me,
        "owner moves mark back to risky",
        MOVE_MARK,
        &MarkMove {
            key: KEY_MODEL_ROUTES,
            to: SetBy::Risky,
        },
        vault(),
        2_420,
    ));
    assert_eq!(back, SetBy::Risky);
    assert_eq!(
        b.gate.folded.setting.mark(&KEY_MODEL_ROUTES),
        Some(SetBy::Risky)
    );
    assert_eq!(
        word(member_dev.call(
            &mut b.gate,
            "member set after mark risky",
            SET,
            &set_slot(v2),
            2_430,
        )),
        core_setting::words::RISKY_NEEDS_OWNER
    );
    assert_eq!(
        word(member_dev.call(
            &mut b.gate,
            "member clear after mark risky",
            CLEAR,
            &clear_slot(),
            2_440,
        )),
        core_setting::words::RISKY_NEEDS_OWNER
    );
    assert_eq!(
        read_external(&b.gate, &alpha, target_a, &visible).1,
        Some(rev_normal),
        "write authored while normal remains in force after mark moves back to risky"
    );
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
