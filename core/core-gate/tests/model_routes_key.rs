//! `scope.model_routes` is declared once in `scope_part`, validated by `core_decl()`,
//! Vault-only with empty `Value::Map` default and strictest, `CompareRule::NotComparable`,
//! and `SetBy::Risky`, gated exclusively through Setting's risky-key authority path.

use core_base::fingerprint::{Id, Purpose};
use core_base::register::Name;
use core_decls::grant::{Holder, powers, roles};
use core_decls::setting::{
    CompareRule, KeyDecl, PlaceKind, Restore, SetBy, SlotValue, Sync, Value, ValueInForce,
    ValueType,
};
use core_gate::call::HandedValue;
use core_gate::core_body::part_a::setting::{CLEAR, MOVE_MARK, READ, SET, Slot};
use core_gate::core_body::part_b::people;
use core_gate::open::{OpenArgs, Start, StoreAt};
use core_gate::tables::{build_tables, core_decl, keys, notion_parts, owner_open};
use core_gate::words::SIGN_THIS_FIRST;
use core_gate::{CallAnswer, CallId, CallReq, Gate, Times};
use core_grant::fold::Give;
use core_grant::{GrantKind, Reach};
use core_pack::CORE;
use core_pack_api::ActInput;
use core_people::{PersonId, PersonKind, Presented};
use core_rows::scope::{Moment, Place};
use core_secret::{KeyHandle, Keystore};
use core_setting::{
    Caller, KeyDeclRules, MarkMove, MayChange, OwnerGrant, ReadAt, SettingPlace, mark_in_force,
    may_change, set, value_in_force, words,
};
use core_store::Store;
use core_vault::SignedAct;
use serde::{Serialize, de::DeserializeOwned};
use std::collections::BTreeMap;

const KEY: Name = Name::new("scope.model_routes");
const TEST_PURPOSE: Purpose = Purpose::new("test.scope.model_routes_key");

fn test_id(label: &[u8]) -> Id {
    Id::of(TEST_PURPOSE, &[label])
}

fn vault_place() -> Place {
    core_vault::log::log_place()
}

fn at(ms: u64) -> Times {
    Times {
        authority: Moment(ms),
        recording: Moment(ms),
    }
}

fn encode<T: Serialize>(value: &T) -> Vec<u8> {
    postcard::to_allocvec(value).expect("postcard encode")
}

fn decode<T: DeserializeOwned>(bytes: &[u8]) -> T {
    postcard::from_bytes(bytes).expect("postcard decode")
}

fn call_of(label: &str) -> CallId {
    CallId::of(&[label.as_bytes()])
}

fn request(label: &str, verb: Name, args: &[u8], place: Place) -> CallReq {
    CallReq {
        call: call_of(label),
        verb,
        input: ActInput {
            args: args.to_vec(),
            ..Default::default()
        }
        .encode(),
        presented: Presented::OneMachine,
        for_whom: None,
        place,
    }
}

fn done(answer: CallAnswer) -> Vec<u8> {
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

fn owner_call(
    gate: &mut Gate,
    label: &str,
    verb: Name,
    args: &[u8],
    place: Place,
    ms: u64,
) -> CallAnswer {
    let mut req = request(label, verb, args, place);
    req.presented = gate.present_signing_key(req.call, at(ms)).unwrap();
    gate.call(req, at(ms))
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
        let signature = self.device.sign(&self.key, purpose, &message).unwrap();
        Presented::Key {
            key: self.device.public(&self.key).unwrap(),
            signature,
        }
    }

    fn call(
        &self,
        gate: &mut Gate,
        label: &str,
        verb: Name,
        args: &[u8],
        place: Place,
        ms: u64,
    ) -> CallAnswer {
        let mut req = request(label, verb, args, place);
        req.presented = self.prove(gate, req.call, ms);
        gate.call(req, at(ms))
    }

    fn call_signing(
        &self,
        gate: &mut Gate,
        label: &str,
        verb: Name,
        args: &[u8],
        place: Place,
        ms: u64,
    ) -> CallAnswer {
        let first = self.call(gate, label, verb.clone(), args, place.clone(), ms);
        assert_eq!(refused_word(first), SIGN_THIS_FIRST);
        let call = call_of(label);
        let proof = self.prove(gate, call, ms);
        let frames = gate.acts_to_sign(call, &proof, at(ms));
        assert!(!frames.is_empty(), "expected frames to sign");
        let signed = frames
            .into_iter()
            .map(|body| SignedAct::sign(body, &self.device, &self.key).unwrap())
            .collect();
        gate.hand_signed_acts(call, signed);
        self.call(gate, label, verb, args, place, ms)
    }
}

fn invite_member(gate: &mut Gate, label: &str, ms: u64) -> Member {
    let args = people::InviteArgs {
        kind: PersonKind::Human,
        label: label.into(),
        lasts: 86_400_000,
        by_link: true,
        asks_account: false,
    };
    let link = done(owner_call(
        gate,
        "invite-member",
        Name::new("people.invite"),
        &encode(&args),
        core_vault::log::log_place(),
        ms,
    ));
    let link: HandedValue = decode(&link);
    let invited: people::Invited = decode(&link.answer);
    let secret = link.value.try_into().unwrap();
    let mut device = Keystore::in_memory();
    let key = device.generate();
    let join_call = call_of("join-member");
    let joined = at(ms + 100);
    let message = core_people::invitee::invitee_message(
        &gate.challenge_for(join_call, joined),
        &invited.invitation,
    );
    let purpose = core_people::invitee::PURPOSE_INVITEE_PROOF;
    let presented = Presented::Key {
        key: device.public(&key).unwrap(),
        signature: device.sign(&key, purpose, &message).unwrap(),
    };
    let accept_req = |signed| {
        let with = people::AcceptWith::Key {
            class: core_people::acts::KeyClass::Device,
            signed,
        };
        let args = people::AcceptArgs {
            invitation: invited.invitation,
            secret,
            with,
        };
        CallReq {
            presented: presented.clone(),
            ..request(
                "join-member",
                people::ACCEPT_INVITE,
                &encode(&args),
                core_vault::log::log_place(),
            )
        }
    };
    let body = gate
        .prepare_invitee_accept(&accept_req(None), joined)
        .unwrap();
    let signed = SignedAct::sign(body, &device, &key).unwrap();
    done(gate.call(accept_req(Some(signed)), joined));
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
    done(owner_call(
        gate,
        label,
        Name::new("grant.give"),
        &encode(&give),
        core_vault::log::log_place(),
        ms,
    ));
}

fn sample_routes(scope_key: &str, route: &str) -> Value {
    let mut map = BTreeMap::new();
    map.insert(scope_key.to_string(), Value::Text(route.to_string()));
    Value::Map(map)
}

fn check_declaration_and_scope_part() -> KeyDecl {
    let core = core_decl().expect("core_decl() must validate");
    let matching: Vec<&KeyDecl> = core.keys.iter().filter(|k| k.name == KEY).collect();
    assert_eq!(
        matching.len(),
        1,
        "scope.model_routes must appear exactly once in core_decl()"
    );

    let parts = notion_parts(&[]);
    let scope = parts
        .iter()
        .find(|p| p.owner.as_str() == "scope")
        .expect("scope part must exist");
    let in_scope = scope.part.keys.iter().filter(|k| k.name == KEY).count();
    assert_eq!(
        in_scope, 1,
        "scope.model_routes must appear exactly once in scope_part"
    );
    let in_others: usize = parts
        .iter()
        .filter(|p| p.owner.as_str() != "scope")
        .map(|p| p.part.keys.iter().filter(|k| k.name == KEY).count())
        .sum();
    assert_eq!(
        in_others, 0,
        "no other notion part may declare scope.model_routes"
    );

    // No extra verb or owner_open authority path for model_routes.
    assert!(
        !core
            .verbs
            .iter()
            .any(|v| v.name.as_str().contains("model_routes")),
        "no verb may introduce an alternate authority path for model_routes"
    );
    assert!(
        !owner_open::CORE_OWNER_OPEN_VERBS
            .iter()
            .any(|v| v.contains("model_routes")),
        "no owner_open entry may exist for model_routes"
    );

    let decl = matching[0].clone();
    assert_eq!(decl.name, keys::MODEL_ROUTES);
    assert_eq!(decl.name, KEY);
    assert_eq!(decl.value_type, ValueType::Map);
    assert_eq!(decl.default, Value::Map(BTreeMap::new()));
    assert_eq!(decl.strictest, Value::Map(BTreeMap::new()));
    assert_eq!(decl.places, vec![PlaceKind::Vault]);
    assert_eq!(decl.rule, CompareRule::NotComparable);
    assert_eq!(decl.set_by, SetBy::Risky);
    assert_eq!(decl.restore, Restore::Live);
    assert_eq!(decl.sync, Sync::Vault);
    assert!(decl.on_change.is_empty());
    assert!(decl.refuses_work.is_none());
    assert!(decl.absent.is_none());
    assert!(decl.supplied_rule.is_none());
    assert!(decl.row_kinds.is_empty());
    decl.check().expect("KeyDecl must pass KeyDeclRules::check");

    for disallowed in [
        PlaceKind::Project,
        PlaceKind::Person,
        PlaceKind::Machine,
        PlaceKind::Item,
        PlaceKind::Row,
        PlaceKind::PersonAtRow,
    ] {
        assert!(
            !decl.admits(disallowed),
            "scope.model_routes must not admit {disallowed:?}"
        );
    }

    let (store, _writer) = Store::open_in_memory();
    let tables = build_tables(&core, &[], &store.snapshot()).expect("core tables build");
    assert_eq!(tables.keys.get(&KEY), Some(&decl));
    assert_eq!(tables.keys.owner_of(&KEY), Some(&CORE));
    let in_force = value_in_force(&store.snapshot(), &tables.keys, &KEY, &ReadAt::vault())
        .expect("default value reads at vault");
    assert_eq!(in_force.value, Value::Map(BTreeMap::new()));
    assert_eq!(
        mark_in_force(&store.snapshot(), &tables.keys, &KEY).unwrap(),
        SetBy::Risky
    );

    let routes = sample_routes("room-a", "model.route.fast");
    set(
        &store.snapshot(),
        &tables.keys,
        &KEY,
        SettingPlace::Vault,
        routes.clone(),
    )
    .expect("vault place is admitted");
    for place in [
        SettingPlace::Project(test_id(b"project")),
        SettingPlace::Person(test_id(b"person")),
        SettingPlace::Machine(test_id(b"machine")),
    ] {
        let err = set(&store.snapshot(), &tables.keys, &KEY, place, routes.clone()).unwrap_err();
        assert_eq!(err.word, words::PLACE_NOT_ADMITTED);
    }

    decl
}

fn check_may_change_while_risky(decl: &KeyDecl) {
    let mark = decl.set_by;
    assert_eq!(mark, SetBy::Risky);

    let owner = Caller {
        is_owner: true,
        owner_grants: &[],
    };
    assert_eq!(may_change(&KEY, mark, &owner), Ok(MayChange::Owner));

    let ordinary = Caller {
        is_owner: false,
        owner_grants: &[],
    };
    let refused = may_change(&KEY, mark, &ordinary).unwrap_err();
    assert_eq!(refused.word, words::RISKY_NEEDS_OWNER);
    assert!(refused.why.contains(KEY.as_str()));

    let empty_grant = [OwnerGrant {
        grant: test_id(b"empty-grant"),
        keys: vec![],
    }];
    let refused_empty = may_change(
        &KEY,
        mark,
        &Caller {
            is_owner: false,
            owner_grants: &empty_grant,
        },
    )
    .unwrap_err();
    assert_eq!(refused_empty.word, words::RISKY_NEEDS_OWNER);

    let other_key_grant = [OwnerGrant {
        grant: test_id(b"other-key-grant"),
        keys: vec![Name::new("scope.owner_open.read_rooms")],
    }];
    let refused_other = may_change(
        &KEY,
        mark,
        &Caller {
            is_owner: false,
            owner_grants: &other_key_grant,
        },
    )
    .unwrap_err();
    assert_eq!(refused_other.word, words::RISKY_NEEDS_OWNER);

    let naming_id = test_id(b"naming-grant");
    let naming_grant = [OwnerGrant {
        grant: naming_id,
        keys: vec![KEY],
    }];
    let permitted = may_change(
        &KEY,
        mark,
        &Caller {
            is_owner: false,
            owner_grants: &naming_grant,
        },
    );
    assert_eq!(permitted, Ok(MayChange::UnderOwnerGrant(naming_id)));
}

fn check_gate_authority_path() {
    let mut gate = OpenArgs::new(StoreAt::InMemory, Keystore::in_memory(), at(1_000))
        .start(Start::OwnersKey)
        .first_person("Alice")
        .open()
        .expect("rooted gate opens");
    let member = invite_member(&mut gate, "Bob", 2_000);
    give_grant(
        &mut gate,
        "give-ordinary-setting",
        &member,
        Some(roles::MEMBER),
        &[SET, CLEAR, MOVE_MARK, powers::READ],
        2_500,
    );

    let set_vault = SlotValue {
        key: KEY,
        place: SettingPlace::Vault,
        value: sample_routes("room-a", "model.route.alpha"),
    };
    let member_set = member.call(
        &mut gate,
        "member-set",
        SET,
        &encode(&set_vault),
        vault_place(),
        3_000,
    );
    assert_eq!(refused_word(member_set), words::RISKY_NEEDS_OWNER);

    let clear_vault = Slot {
        key: KEY,
        place: SettingPlace::Vault,
    };
    let member_clear = member.call(
        &mut gate,
        "member-clear",
        CLEAR,
        &encode(&clear_vault),
        vault_place(),
        3_100,
    );
    assert_eq!(refused_word(member_clear), words::RISKY_NEEDS_OWNER);

    let relax = MarkMove {
        key: KEY,
        to: SetBy::Normal,
    };
    let member_mark = member.call(
        &mut gate,
        "member-mark",
        MOVE_MARK,
        &encode(&relax),
        vault_place(),
        3_200,
    );
    assert_eq!(refused_word(member_mark), words::MARK_NEEDS_OWNER);

    let set_person = SlotValue {
        key: KEY,
        place: SettingPlace::Person(member.id.0),
        value: sample_routes("room-a", "model.route.alpha"),
    };
    let mut person_req = request("owner-set-person", SET, &encode(&set_person), vault_place());
    person_req.for_whom = Some(Holder::person(member.id));
    person_req.presented = gate
        .present_signing_key(person_req.call, at(3_300))
        .unwrap();
    assert_eq!(
        refused_word(gate.call(person_req, at(3_300))),
        words::PLACE_NOT_ADMITTED
    );

    done(owner_call(
        &mut gate,
        "owner-set-vault",
        SET,
        &encode(&set_vault),
        vault_place(),
        3_400,
    ));
    let read_out = done(owner_call(
        &mut gate,
        "owner-read-vault",
        READ,
        &encode(&KEY),
        vault_place(),
        3_500,
    ));
    let read: ValueInForce = decode(&read_out);
    assert_eq!(read.key, KEY);
    assert_eq!(read.value, set_vault.value);
    assert_eq!(read.mark, Some(SetBy::Risky));

    let names_key = core_grant::judge::setting_key_power(&KEY).expect("setting key power");
    give_grant(
        &mut gate,
        "give-naming-grant",
        &member,
        None,
        &[names_key],
        3_600,
    );
    let updated = SlotValue {
        key: KEY,
        place: SettingPlace::Vault,
        value: sample_routes("room-b", "model.route.beta"),
    };
    done(member.call_signing(
        &mut gate,
        "member-set-named",
        SET,
        &encode(&updated),
        vault_place(),
        3_700,
    ));
    let read_after = done(owner_call(
        &mut gate,
        "owner-read-after",
        READ,
        &encode(&KEY),
        vault_place(),
        3_800,
    ));
    let read: ValueInForce = decode(&read_after);
    assert_eq!(read.value, updated.value);
    assert_eq!(read.mark, Some(SetBy::Risky));
}

#[test]
fn model_routes_key() {
    let decl = check_declaration_and_scope_part();
    check_may_change_while_risky(&decl);
    check_gate_authority_path();
}
