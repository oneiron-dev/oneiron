//! End-to-end Gate exercise of the `scope.model_routes` Vault Setting: authoring, canonical
//! readback via `model_routes::read`, signed sync, live grant revocation, mark-move boundary and
//! prospective withdrawal, default isolation, and clearing in a reopened vault.
//!
//! Exports [`route_call`] and [`read_route`] so downstream fixtures and contract tests can drive
//! the same Vault Setting requests and external canonical reads directly.

use core_base::fingerprint::{Id, Purpose};
use core_base::register::Name;
use core_decls::grant::{Holder, powers, roles};
use core_decls::setting::{SetBy, SlotValue, Value, ValueInForce};
use core_gate::call::HandedValue;
use core_gate::core_body::part_a::setting::{CLEAR, Change, MOVE_MARK, READ, SET, Slot};
use core_gate::core_body::part_b::{grant as grant_verbs, machine, people};
use core_gate::open::{FORMAT_STAMP, OpenArgs, OpenRequest, Start, StoreAt};
use core_gate::receive::exchange_until_quiet;
use core_gate::tables::{build_tables, core_decl};
use core_gate::words::SIGN_THIS_FIRST;
use core_gate::{CallAnswer, CallId, CallReq, Gate, Times};
use core_gate_read::model_routes::{self, Destination, Endpoint, KEY_MODEL_ROUTES};
use core_grant::fold::{Give, TakeBack};
use core_grant::{GrantId, GrantKind, GrantState, Reach};
use core_machine::pairing::ChallengeBoundPin;
use core_pack_api::ActInput;
use core_people::{PersonId, PersonKind, Presented};
use core_rows::scope::{Axis, Moment, Place, level};
use core_rows::store::View;
use core_scope::route::{Carry, Route};
use core_secret::{FileKey, KeyHandle, Keystore};
use core_setting::{KeyTable, MarkMove, SettingPlace, SlotStanding, Source, words};
use core_store::{FolderFiles, Relaxed, Snapshot, Store};
use core_vault::SignedAct;
use serde::{Serialize, de::DeserializeOwned};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;

const FIXTURE_PURPOSE: Purpose = Purpose::new("test.owner_sets_one_model_route_map");

/// Builds a Vault-place `CallReq` for `scope.model_routes`, preserving the supplied `call` and
/// `presented` proof: `Some(value)` constructs `setting.set`, `None` constructs `setting.clear`.
pub fn route_call(call: CallId, presented: Presented, value: Option<Value>) -> CallReq {
    let (verb, args) = match value {
        Some(value) => (
            SET,
            postcard::to_allocvec(&SlotValue {
                key: KEY_MODEL_ROUTES,
                place: SettingPlace::Vault,
                value,
            })
            .expect("SlotValue encodes"),
        ),
        None => (
            CLEAR,
            postcard::to_allocvec(&Slot {
                key: KEY_MODEL_ROUTES,
                place: SettingPlace::Vault,
            })
            .expect("Slot encodes"),
        ),
    };
    CallReq {
        call,
        verb,
        input: ActInput {
            args,
            ..ActInput::default()
        }
        .encode(),
        presented,
        for_whom: None,
        place: core_vault::log::log_place(),
    }
}

/// Reads an external model route selection via the canonical `core_gate_read::model_routes::read`
/// reader, returning `(route, revision)`.
pub fn read_route(
    view: &dyn View,
    keys: &KeyTable,
    name: &Name,
    target: Id,
    visible: &[Place],
) -> (Route, Option<Id>) {
    model_routes::read(view, keys, name, Destination::External(target), visible)
}

fn fixture_id(label: &str) -> Id {
    Id::of(FIXTURE_PURPOSE, &[label.as_bytes()])
}

fn at(ms: u64) -> Times {
    Times {
        authority: Moment(ms),
        recording: Moment(ms),
    }
}

fn vault_place() -> Place {
    core_vault::log::log_place()
}

fn call_id(label: &str) -> CallId {
    CallId::of(&[label.as_bytes()])
}

fn encode<T: Serialize>(value: &T) -> Vec<u8> {
    postcard::to_allocvec(value).expect("postcard encode")
}

fn decode<T: DeserializeOwned>(bytes: &[u8]) -> T {
    postcard::from_bytes(bytes).expect("postcard decode")
}

fn done_output(answer: CallAnswer) -> Vec<u8> {
    match answer {
        CallAnswer::Done { output, .. } => output,
        other => panic!("expected Done, got {other:?}"),
    }
}

fn refused_word(answer: CallAnswer) -> Name {
    match answer {
        CallAnswer::Refused { refusal, .. } => refusal.word,
        other => panic!("expected Refused, got {other:?}"),
    }
}

fn act_input(args: Vec<u8>) -> Vec<u8> {
    ActInput {
        args,
        ..ActInput::default()
    }
    .encode()
}

fn world_a() -> Place {
    Place::whole_world(fixture_id("world-a"))
}

fn world_b() -> Place {
    Place::whole_world(fixture_id("world-b"))
}

fn project_a() -> Place {
    Place {
        project: Axis::One(fixture_id("project-a")),
        ..world_a()
    }
}

fn route_alpha() -> Name {
    Name::new("model.route.alpha")
}

fn route_clone() -> Name {
    Name::new("model.clone.alpha")
}

fn route_train() -> Name {
    Name::new("model.train.alpha")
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
        server: Some(("srv-key-1", "srv-one", fixture_id("server-entry-1"))),
    }
}

fn endpoint_other_host() -> Endpoint<'static> {
    Endpoint {
        host: "other.example.test",
        ..endpoint_primary()
    }
}

fn empty_map() -> Value {
    Value::Map(BTreeMap::new())
}

fn empty_route(name: &Name) -> Route {
    Route {
        name: name.clone(),
        carries: Vec::new(),
    }
}

fn author_route(
    current: &Value,
    route: &Name,
    target: Id,
    bounds: &[(Place, Option<u8>)],
    users: &[(Id, Name)],
) -> (Value, Vec<Id>) {
    model_routes::preview(current, route, target, bounds, users)
        .expect("canonical model_routes preview succeeds")
}

/// On-disk isolated vault fixture supporting live snapshot reads and `Gate::open_existing` reopens.
struct VaultFixture {
    _dir: tempfile::TempDir,
    vault: PathBuf,
    keys: PathBuf,
    file_key: Arc<FileKey>,
}

impl VaultFixture {
    fn new() -> Self {
        let dir = tempfile::tempdir().expect("tempdir");
        let vault = dir.path().join("vault");
        let keys = dir.path().join("keys");
        let mut keystore = Keystore::open(&keys).expect("keystore opens");
        let (_, file_key) = keystore
            .file_key_for_folder(&vault)
            .expect("file key for vault folder");
        drop(keystore);
        Self {
            _dir: dir,
            vault,
            keys,
            file_key: Arc::new(file_key),
        }
    }

    fn open(&self, start: Start, ms: u64) -> Gate {
        let keystore = Keystore::open(&self.keys).expect("keystore opens");
        OpenArgs::new(StoreAt::Folder(self.vault.clone()), keystore, at(ms))
            .start(start)
            .first_person("Owner")
            .open()
            .expect("gate opens")
    }

    fn reopen_existing(&self, ms: u64) -> Gate {
        let keystore = Keystore::open(&self.keys).expect("keystore opens");
        let args = OpenArgs::new(StoreAt::Folder(self.vault.clone()), keystore, at(ms));
        Gate::open_existing(OpenRequest::from(args)).expect("rooted vault reopens")
    }

    fn snapshot(&self) -> Snapshot {
        let reader = Relaxed {
            second_reader: true,
            ..Default::default()
        };
        Store::open_on_relaxed(
            Arc::new(FolderFiles::new(&self.vault)),
            self.file_key.clone(),
            FORMAT_STAMP,
            reader,
        )
        .expect("snapshot store opens")
        .0
        .snapshot()
    }

    fn key_table(&self) -> KeyTable {
        let snapshot = self.snapshot();
        let core = core_decl().expect("core_decl validates");
        build_tables(&core, &[], &snapshot)
            .expect("core tables build")
            .keys
    }

    fn read_external(&self, route: &Name, target: Id, visible: &[Place]) -> (Route, Option<Id>) {
        let snapshot = self.snapshot();
        let keys = self.key_table();
        read_route(&snapshot, &keys, route, target, visible)
    }

    fn vault_row_version(&self) -> Option<Id> {
        self.snapshot()
            .get(&core_setting::value_row_key(
                &KEY_MODEL_ROUTES,
                &SettingPlace::Vault,
            ))
            .map(|row| row.version())
    }
}

fn owner_call<T: Serialize>(
    gate: &mut Gate,
    label: &str,
    verb: Name,
    args: &T,
    ms: u64,
) -> CallAnswer {
    let call = call_id(label);
    let presented = gate
        .present_signing_key(call, at(ms))
        .expect("owner signing key present");
    gate.call(
        CallReq {
            call,
            verb,
            input: act_input(encode(args)),
            presented,
            for_whom: None,
            place: vault_place(),
        },
        at(ms),
    )
}

fn owner_route_call(gate: &mut Gate, label: &str, value: Option<Value>, ms: u64) -> CallAnswer {
    let call = call_id(label);
    let presented = gate
        .present_signing_key(call, at(ms))
        .expect("owner signing key present");
    gate.call(route_call(call, presented, value), at(ms))
}

fn owner_read_setting(gate: &mut Gate, label: &str, ms: u64) -> ValueInForce {
    decode(&done_output(owner_call(
        gate,
        label,
        READ,
        &KEY_MODEL_ROUTES,
        ms,
    )))
}

struct Member {
    id: PersonId,
    device: Keystore,
    key: KeyHandle,
}

impl Member {
    fn prove(&self, gate: &Gate, call: CallId, ms: u64) -> Presented {
        let message = gate.challenge_for(call, at(ms)).message();
        let purpose = core_people::proof::PURPOSE_CALLER_PROOF;
        let signature = self
            .device
            .sign(&self.key, purpose, &message)
            .expect("member signs challenge");
        Presented::Key {
            key: self.device.public(&self.key).expect("member public key"),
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
        let call = call_id(label);
        let presented = self.prove(gate, call, ms);
        gate.call(
            CallReq {
                call,
                verb,
                input: act_input(encode(args)),
                presented,
                for_whom: None,
                place: vault_place(),
            },
            at(ms),
        )
    }

    fn route_call_once(
        &self,
        gate: &mut Gate,
        label: &str,
        value: Option<Value>,
        ms: u64,
    ) -> CallAnswer {
        let call = call_id(label);
        let presented = self.prove(gate, call, ms);
        gate.call(route_call(call, presented, value), at(ms))
    }

    fn hand_signed_for(&self, gate: &Gate, label: &str, ms: u64) {
        let call = call_id(label);
        let proof = self.prove(gate, call, ms);
        let frames = gate.acts_to_sign(call, &proof, at(ms));
        assert!(!frames.is_empty(), "expected act frames to sign");
        let signed = frames
            .into_iter()
            .map(|body| SignedAct::sign(body, &self.device, &self.key).expect("member signs act"))
            .collect();
        gate.hand_signed_acts(call, signed);
    }

    fn route_call_signing(
        &self,
        gate: &mut Gate,
        label: &str,
        value: Option<Value>,
        ms: u64,
    ) -> CallAnswer {
        let first = self.route_call_once(gate, label, value.clone(), ms);
        assert_eq!(
            refused_word(first),
            SIGN_THIS_FIRST,
            "non-owner write must follow existing SIGN_THIS_FIRST handoff"
        );
        self.hand_signed_for(gate, label, ms);
        self.route_call_once(gate, label, value, ms)
    }
}

fn invite_member(gate: &mut Gate, label: &str, ms: u64) -> Member {
    let invite_args = people::InviteArgs {
        kind: PersonKind::Human,
        label: label.into(),
        lasts: 86_400_000,
        by_link: true,
        asks_account: false,
    };
    let out = done_output(owner_call(
        gate,
        &format!("invite-{label}"),
        people::INVITE,
        &invite_args,
        ms,
    ));
    let handed: HandedValue = decode(&out);
    let invited: people::Invited = decode(&handed.answer);
    let secret = handed.value.try_into().expect("invite secret length");

    let mut device = Keystore::in_memory();
    let key = device.generate();
    let join_label = format!("join-{label}");
    let join_call = call_id(&join_label);
    let joined_at = at(ms + 100);
    let message = core_people::invitee::invitee_message(
        &gate.challenge_for(join_call, joined_at),
        &invited.invitation,
    );
    let presented = Presented::Key {
        key: device.public(&key).expect("device public key"),
        signature: device
            .sign(&key, core_people::invitee::PURPOSE_INVITEE_PROOF, &message)
            .expect("invitee proof signs"),
    };
    let build_accept = |signed| {
        let args = people::AcceptArgs {
            invitation: invited.invitation,
            secret,
            with: people::AcceptWith::Key {
                class: core_people::acts::KeyClass::Device,
                signed,
            },
        };
        CallReq {
            call: join_call,
            verb: people::ACCEPT_INVITE,
            input: act_input(encode(&args)),
            presented: presented.clone(),
            for_whom: None,
            place: vault_place(),
        }
    };
    let body = gate
        .prepare_invitee_accept(&build_accept(None), joined_at)
        .expect("prepare invitee accept");
    let signed = SignedAct::sign(body, &device, &key).expect("sign invitee accept");
    done_output(gate.call(build_accept(Some(signed)), joined_at));
    Member {
        id: invited.person,
        device,
        key,
    }
}

fn give_grant(
    gate: &mut Gate,
    label: &str,
    member: &Member,
    role: Option<Name>,
    powers: &[Name],
    ms: u64,
) {
    let give = Give {
        holder: Holder::person(member.id),
        role,
        powers: powers.iter().cloned().collect(),
        reach: Reach::Vault,
        kind: GrantKind::Ordinary,
        line_maxima: BTreeMap::new(),
        widens: None,
    };
    done_output(owner_call(gate, label, grant_verbs::GIVE, &give, ms));
}

fn standing_grant_with_power(
    gate: &mut Gate,
    label: &str,
    member: &Member,
    power: &Name,
    ms: u64,
) -> GrantId {
    let shown: grant_verbs::Shown = decode(&done_output(owner_call(
        gate,
        label,
        grant_verbs::SHOW,
        &(),
        ms,
    )));
    let holder = Holder::person(member.id);
    shown
        .grants
        .into_iter()
        .find(|(grant, state)| {
            *state == GrantState::Standing && grant.holder == holder && grant.powers.contains(power)
        })
        .expect("standing grant naming power")
        .0
        .id
}

fn pair_peer(primary: &mut Gate, peer: &mut Gate, ms: u64) {
    let link = machine::ShowLinkArgs {
        reach: Reach::Vault,
        answer: None,
        temporary: None,
    };
    let offer: ChallengeBoundPin = decode(&done_output(owner_call(
        primary,
        "pair-show-link",
        machine::SHOW_LINK,
        &link,
        ms,
    )));
    let answer = peer
        .answer_pairing(&offer, at(ms + 10))
        .expect("peer answers pairing");
    done_output(owner_call(
        primary,
        "pair-redeem",
        machine::REDEEM,
        &answer,
        ms + 20,
    ));
    sync_quiet(primary, peer, ms + 50);
}

fn sync_quiet(primary: &mut Gate, peer: &mut Gate, ms: u64) {
    let done = exchange_until_quiet(primary, peer, at(ms), 8);
    assert!(done.quiet, "signed exchange did not settle");
    for (ra, rb) in &done.reports {
        assert!(ra.refused.is_empty(), "primary refusals: {:?}", ra.refused);
        assert!(rb.refused.is_empty(), "peer refusals: {:?}", rb.refused);
    }
}

fn verify_exported_helpers_contract() {
    let _: fn(CallId, Presented, Option<Value>) -> CallReq = route_call;
    let _: fn(&dyn View, &KeyTable, &Name, Id, &[Place]) -> (Route, Option<Id>) = read_route;

    let set_call = call_id("contract-set");
    let set_req = route_call(set_call, Presented::OneMachine, Some(empty_map()));
    assert_eq!(set_req.call, set_call);
    assert_eq!(set_req.verb, SET);
    assert_eq!(set_req.presented, Presented::OneMachine);
    assert_eq!(set_req.for_whom, None);
    assert_eq!(set_req.place, vault_place());
    let set_frame = decode::<ActInput>(&set_req.input);
    let slot_value: SlotValue = decode(&set_frame.args);
    assert_eq!(
        slot_value,
        SlotValue {
            key: KEY_MODEL_ROUTES,
            place: SettingPlace::Vault,
            value: empty_map(),
        }
    );

    let clear_call = call_id("contract-clear");
    let clear_req = route_call(clear_call, Presented::OneMachine, None);
    assert_eq!(clear_req.call, clear_call);
    assert_eq!(clear_req.verb, CLEAR);
    assert_eq!(clear_req.presented, Presented::OneMachine);
    assert_eq!(clear_req.for_whom, None);
    assert_eq!(clear_req.place, vault_place());
    let clear_frame = decode::<ActInput>(&clear_req.input);
    let slot: Slot = decode(&clear_frame.args);
    assert_eq!(
        slot,
        Slot {
            key: KEY_MODEL_ROUTES,
            place: SettingPlace::Vault,
        }
    );
}

fn check_default_isolation_and_authoring(
    primary_box: &VaultFixture,
    primary: &mut Gate,
    alpha: &Name,
    target_alpha: Id,
) -> (Value, Vec<Carry>, Id) {
    let visible = [world_a(), world_b()];
    let initial = owner_read_setting(primary, "read-initial", 1_100);
    assert_eq!(initial.key, KEY_MODEL_ROUTES);
    assert_eq!(initial.value, empty_map());
    assert_eq!(initial.source, Source::Default);
    assert_eq!(initial.standing, SlotStanding::Settled);
    assert_eq!(initial.mark, Some(SetBy::Risky));
    assert_eq!(
        primary_box.read_external(alpha, target_alpha, &visible),
        (empty_route(alpha), None),
        "default state carries nothing externally"
    );
    assert_eq!(
        model_routes::read(
            &primary_box.snapshot(),
            &primary_box.key_table(),
            alpha,
            Destination::Home,
            &visible,
        ),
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
        "Home route is isolated from scope.model_routes and carries visible worlds at SEALED"
    );

    // Author multi-route map: omitted floor defaults to PRIVATE, explicit PUBLIC and SEALED preserved.
    let person_one = fixture_id("person-one");
    let person_two = fixture_id("person-two");
    let clone_name = route_clone();
    let train_name = route_train();
    let target_clone = model_routes::target(&clone_name, &endpoint_primary());
    let target_train = model_routes::target(&train_name, &endpoint_primary());

    let (map_one, shared_one) = author_route(
        &empty_map(),
        alpha,
        target_alpha,
        &[(world_b(), Some(level::PUBLIC)), (project_a(), None)],
        &[
            (person_one, alpha.clone()),
            (person_two, clone_name.clone()),
        ],
    );
    assert_eq!(shared_one, vec![person_one]);
    let (map_two, _) = author_route(
        &map_one,
        &clone_name,
        target_clone,
        &[(world_a(), Some(level::SEALED))],
        &[],
    );
    let (map_all, _) = author_route(
        &map_two,
        &train_name,
        target_train,
        &[(world_b(), None)],
        &[],
    );

    // Non-Map value and non-Vault place are refused by normal Setting checks.
    let wrong_type = SlotValue {
        key: KEY_MODEL_ROUTES,
        place: SettingPlace::Vault,
        value: Value::Bool(true),
    };
    assert_eq!(
        refused_word(owner_call(primary, "wrong-type", SET, &wrong_type, 1_120)),
        words::WRONG_TYPE
    );
    let wrong_place = SlotValue {
        key: KEY_MODEL_ROUTES,
        place: SettingPlace::Machine(primary.machine()),
        value: map_all.clone(),
    };
    assert_eq!(
        refused_word(owner_call(primary, "wrong-place", SET, &wrong_place, 1_130)),
        words::PLACE_NOT_ADMITTED
    );

    // Author through real Gate via `route_call`.
    let change: Change = decode(&done_output(owner_route_call(
        primary,
        "owner-author-routes",
        Some(map_all.clone()),
        1_200,
    )));
    assert!(change.signed, "Vault Setting writes via signed act");
    let rev1 = primary_box
        .vault_row_version()
        .expect("Vault row version exists");
    let mut expected_alpha = vec![
        Carry {
            bound: world_b(),
            floor: level::PUBLIC,
        },
        Carry {
            bound: project_a(),
            floor: level::PRIVATE,
        },
    ];
    expected_alpha.sort_by_key(|carry| carry.bound);
    assert_eq!(
        primary_box.read_external(alpha, target_alpha, &visible),
        (
            Route {
                name: alpha.clone(),
                carries: expected_alpha.clone(),
            },
            Some(rev1),
        )
    );
    assert_eq!(
        primary_box.read_external(&clone_name, target_clone, &visible),
        (
            Route {
                name: clone_name,
                carries: vec![Carry {
                    bound: world_a(),
                    floor: level::SEALED,
                }],
            },
            Some(rev1),
        )
    );
    assert_eq!(
        primary_box.read_external(&train_name, target_train, &visible),
        (
            Route {
                name: train_name,
                carries: vec![Carry {
                    bound: world_b(),
                    floor: level::PRIVATE,
                }],
            },
            Some(rev1),
        )
    );
    assert_eq!(
        primary_box.read_external(
            alpha,
            model_routes::target(alpha, &endpoint_other_host()),
            &visible,
        ),
        (empty_route(alpha), None),
        "different host under the same route name carries nothing"
    );

    // Separate fresh vault stays isolated at empty default.
    let isolated_box = VaultFixture::new();
    let _isolated = isolated_box.open(Start::OwnersKey, 1_210);
    assert_eq!(
        isolated_box.read_external(alpha, target_alpha, &visible),
        (empty_route(alpha), None),
        "fresh isolated vault has no external carries"
    );

    // Malformed type-correct Map is rejected strictly on read; restoring valid map advances revision.
    let mut malformed = BTreeMap::new();
    malformed.insert(
        "not.a.route".to_string(),
        Value::Text("invalid".to_string()),
    );
    done_output(owner_route_call(
        primary,
        "owner-malformed-map",
        Some(Value::Map(malformed)),
        1_220,
    ));
    assert_eq!(
        primary_box.read_external(alpha, target_alpha, &visible),
        (empty_route(alpha), None),
        "malformed map carries nothing"
    );

    done_output(owner_route_call(
        primary,
        "owner-restore-valid",
        Some(map_all.clone()),
        1_230,
    ));
    let rev2 = primary_box
        .vault_row_version()
        .expect("restored Vault row version exists");
    assert_ne!(rev2, rev1);
    assert_eq!(
        primary_box.read_external(alpha, target_alpha, &visible),
        (
            Route {
                name: alpha.clone(),
                carries: expected_alpha.clone(),
            },
            Some(rev2),
        )
    );
    (map_all, expected_alpha, rev2)
}

fn check_risky_boundaries_and_sync(
    primary_box: &VaultFixture,
    primary: &mut Gate,
    peer_box: &VaultFixture,
    peer: &mut Gate,
    member: &Member,
    alpha: &Name,
    target_alpha: Id,
) -> (Route, Id) {
    let visible = [world_a(), world_b()];
    let (grant_map, _) = author_route(&empty_map(), alpha, target_alpha, &[(world_a(), None)], &[]);
    let (revoked_map, _) = author_route(
        &empty_map(),
        alpha,
        target_alpha,
        &[(world_b(), Some(level::PUBLIC))],
        &[],
    );
    let (normal_map, _) = author_route(
        &empty_map(),
        alpha,
        target_alpha,
        &[(project_a(), Some(level::RESTRICTED))],
        &[],
    );

    // Ordinary non-Owner refused for set, clear, and mark move.
    assert_eq!(
        refused_word(member.route_call_once(
            primary,
            "ordinary-member-set",
            Some(grant_map.clone()),
            2_100,
        )),
        words::RISKY_NEEDS_OWNER
    );
    assert_eq!(
        refused_word(member.route_call_once(primary, "ordinary-member-clear", None, 2_110)),
        words::RISKY_NEEDS_OWNER
    );
    assert_eq!(
        refused_word(member.call(
            primary,
            "ordinary-member-move-mark",
            MOVE_MARK,
            &MarkMove {
                key: KEY_MODEL_ROUTES,
                to: SetBy::Normal,
            },
            2_120,
        )),
        words::MARK_NEEDS_OWNER
    );

    // A Grant naming an unrelated key does not unlock `scope.model_routes`.
    let other_power = core_grant::judge::setting_key_power(&core_setting::KEY_UNDO_SEND_WINDOW_MS)
        .expect("other setting key power");
    give_grant(
        primary,
        "give-unrelated-key-grant",
        member,
        None,
        &[other_power],
        2_150,
    );
    assert_eq!(
        refused_word(member.route_call_once(
            primary,
            "member-set-wrong-grant",
            Some(grant_map.clone()),
            2_160,
        )),
        words::RISKY_NEEDS_OWNER
    );

    // Boundary 1: explicit live Owner Grant naming `scope.model_routes`, with existing SIGN_THIS_FIRST.
    let key_power =
        core_grant::judge::setting_key_power(&KEY_MODEL_ROUTES).expect("model_routes key power");
    give_grant(
        primary,
        "give-model-routes-grant",
        member,
        None,
        std::slice::from_ref(&key_power),
        2_200,
    );
    let grant_id = standing_grant_with_power(
        primary,
        "show-model-routes-grant",
        member,
        &key_power,
        2_210,
    );

    let grant_change: Change = decode(&done_output(member.route_call_signing(
        primary,
        "member-set-under-grant",
        Some(grant_map),
        2_220,
    )));
    assert!(grant_change.signed);
    let grant_route = Route {
        name: alpha.clone(),
        carries: vec![Carry {
            bound: world_a(),
            floor: level::PRIVATE,
        }],
    };
    let rev_grant = primary_box
        .vault_row_version()
        .expect("grant write persisted");
    assert_eq!(
        primary_box.read_external(alpha, target_alpha, &visible),
        (grant_route.clone(), Some(rev_grant))
    );
    sync_quiet(primary, peer, 2_250);
    let (peer_after_grant, peer_rev) = peer_box.read_external(alpha, target_alpha, &visible);
    assert_eq!(peer_after_grant, grant_route);
    assert!(peer_rev.is_some());

    // Live grant revocation: stops both an already-signed in-flight request and fresh writes.
    let inflight = "member-inflight-before-revoke";
    let first = member.route_call_once(primary, inflight, Some(revoked_map.clone()), 2_300);
    assert_eq!(refused_word(first), SIGN_THIS_FIRST);
    member.hand_signed_for(primary, inflight, 2_300);
    done_output(owner_call(
        primary,
        "owner-revoke-model-routes-grant",
        grant_verbs::TAKE_BACK,
        &TakeBack { grant: grant_id },
        2_310,
    ));
    assert_eq!(
        refused_word(member.route_call_once(primary, inflight, Some(revoked_map.clone()), 2_320)),
        words::RISKY_NEEDS_OWNER,
        "revocation stops queued signed handoff prospectively"
    );
    assert_eq!(
        refused_word(member.route_call_once(
            primary,
            "member-fresh-set-after-revoke",
            Some(revoked_map.clone()),
            2_330,
        )),
        words::RISKY_NEEDS_OWNER
    );
    assert_eq!(
        refused_word(member.route_call_once(primary, "member-clear-after-revoke", None, 2_340)),
        words::RISKY_NEEDS_OWNER
    );
    assert_eq!(
        primary_box.read_external(alpha, target_alpha, &visible),
        (grant_route.clone(), Some(rev_grant)),
        "prior write authored while grant stood remains in force"
    );
    sync_quiet(primary, peer, 2_350);
    assert_eq!(
        peer_box.read_external(alpha, target_alpha, &visible).0,
        grant_route
    );

    // Boundary 2: Owner moves mark to Normal -> ordinary non-Owner writes & clears -> Owner restores Risky.
    let to_normal: SetBy = decode(&done_output(owner_call(
        primary,
        "owner-mark-normal",
        MOVE_MARK,
        &MarkMove {
            key: KEY_MODEL_ROUTES,
            to: SetBy::Normal,
        },
        2_400,
    )));
    assert_eq!(to_normal, SetBy::Normal);
    assert_eq!(
        owner_read_setting(primary, "read-mark-normal", 2_405).mark,
        Some(SetBy::Normal)
    );

    let cleared_under_normal: Change = decode(&done_output(member.route_call_signing(
        primary,
        "member-clear-while-normal",
        None,
        2_410,
    )));
    assert!(cleared_under_normal.signed);
    assert_eq!(
        primary_box.read_external(alpha, target_alpha, &visible),
        (empty_route(alpha), None)
    );

    let set_under_normal: Change = decode(&done_output(member.route_call_signing(
        primary,
        "member-set-while-normal",
        Some(normal_map),
        2_420,
    )));
    assert!(set_under_normal.signed);
    let normal_route = Route {
        name: alpha.clone(),
        carries: vec![Carry {
            bound: project_a(),
            floor: level::RESTRICTED,
        }],
    };
    let rev_normal = primary_box
        .vault_row_version()
        .expect("normal write persisted");
    assert_eq!(
        primary_box.read_external(alpha, target_alpha, &visible),
        (normal_route.clone(), Some(rev_normal))
    );

    let to_risky: SetBy = decode(&done_output(owner_call(
        primary,
        "owner-mark-risky-again",
        MOVE_MARK,
        &MarkMove {
            key: KEY_MODEL_ROUTES,
            to: SetBy::Risky,
        },
        2_450,
    )));
    assert_eq!(to_risky, SetBy::Risky);
    assert_eq!(
        refused_word(member.route_call_once(
            primary,
            "member-set-after-mark-risky",
            Some(revoked_map),
            2_460,
        )),
        words::RISKY_NEEDS_OWNER
    );
    assert_eq!(
        refused_word(member.route_call_once(primary, "member-clear-after-mark-risky", None, 2_470)),
        words::RISKY_NEEDS_OWNER
    );

    sync_quiet(primary, peer, 2_500);
    let (peer_normal_route, peer_normal_rev) =
        peer_box.read_external(alpha, target_alpha, &visible);
    assert_eq!(peer_normal_route, normal_route);
    assert!(peer_normal_rev.is_some());

    (normal_route, rev_normal)
}

#[test]
fn owner_sets_one_model_route_map() {
    verify_exported_helpers_contract();

    let alpha = route_alpha();
    let target_alpha = model_routes::target(&alpha, &endpoint_primary());
    let visible = [world_a(), world_b()];

    let primary_box = VaultFixture::new();
    let peer_box = VaultFixture::new();
    let mut primary = primary_box.open(Start::OwnersKey, 1_000);
    let mut peer = peer_box.open(Start::Joining, 1_050);

    let (_authored_map, expected_carries, _rev) =
        check_default_isolation_and_authoring(&primary_box, &mut primary, &alpha, target_alpha);

    // Pair peer and verify signed sync of Owner-authored route map.
    pair_peer(&mut primary, &mut peer, 1_500);
    let (peer_route, peer_rev) = peer_box.read_external(&alpha, target_alpha, &visible);
    assert_eq!(
        peer_route,
        Route {
            name: alpha.clone(),
            carries: expected_carries,
        }
    );
    assert!(peer_rev.is_some(), "synced Vault row carries a revision");

    // Invite non-Owner Member with ordinary setting powers and exercise both risky-class boundaries.
    let member = invite_member(&mut primary, "Member", 1_800);
    give_grant(
        &mut primary,
        "give-member-ordinary-setting",
        &member,
        Some(roles::MEMBER),
        &[SET, CLEAR, MOVE_MARK, powers::READ],
        2_000,
    );
    let (persisted_route, persisted_rev) = check_risky_boundaries_and_sync(
        &primary_box,
        &mut primary,
        &peer_box,
        &mut peer,
        &member,
        &alpha,
        target_alpha,
    );

    // Reopen primary vault from disk: persisted route and risky boundary hold, then clear removes it.
    drop(primary);
    let mut reopened = primary_box.reopen_existing(3_000);
    assert_eq!(
        primary_box.read_external(&alpha, target_alpha, &visible),
        (persisted_route, Some(persisted_rev)),
        "reopened vault keeps settled route selection and revision"
    );
    assert_eq!(
        refused_word(member.route_call_once(&mut reopened, "member-clear-reopened", None, 3_050,)),
        words::RISKY_NEEDS_OWNER,
        "risky boundary holds across reopen"
    );

    let cleared: Change = decode(&done_output(owner_route_call(
        &mut reopened,
        "owner-clear-reopened",
        None,
        3_100,
    )));
    assert!(cleared.signed, "clear in reopened vault is a signed act");
    assert_eq!(
        primary_box.read_external(&alpha, target_alpha, &visible),
        (empty_route(&alpha), None),
        "clearing in reopened vault drops external carries and revision"
    );
    let after_clear = owner_read_setting(&mut reopened, "read-after-clear", 3_110);
    assert_eq!(after_clear.value, empty_map());
    assert_eq!(after_clear.source, Source::Default);
    assert_eq!(after_clear.standing, SlotStanding::Settled);
    assert_eq!(after_clear.mark, Some(SetBy::Risky));

    sync_quiet(&mut reopened, &mut peer, 3_200);
    assert_eq!(
        peer_box.read_external(&alpha, target_alpha, &visible),
        (empty_route(&alpha), None),
        "signed clear syncs to paired peer"
    );

    drop(reopened);
    let _reopened_twice = primary_box.reopen_existing(3_300);
    assert_eq!(
        primary_box.read_external(&alpha, target_alpha, &visible),
        (empty_route(&alpha), None),
        "cleared state persists across subsequent reopen"
    );
}
