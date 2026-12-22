//! Changing a person's shown name keeps their identity (`PersonId`) and maps former spellings
//! back to that id through `people.read.aliases`, without creating a new person or deriving
//! authority from names, aliases, carried actors, or Grants.

use core_base::register::Name;
use core_checkin::{Author, Mode, ModeRow, ProofKind, Reply, Subject, Whom, classes, mode_row_id};
use core_decls::grant::{Give, GrantKind, Holder, Reach, powers, roles};
use core_gate::call::{HandedValue, invitee::accept_on_own_proof, read_held};
use core_gate::core_body::part_b::{checkin, grant, machine, people};
use core_gate::open::{OpenArgs, Start, StoreAt, vault_place};
use core_gate::receive::exchange_until_quiet;
use core_gate::tick::TickBudget;
use core_gate::{CallAnswer, CallId, CallReq, Gate, Ports, Receipt, Times};
use core_gate_read::judge::{self, ProvedActor};
use core_gate_read::types::ReadState;
use core_machine::acts::AgentNamed;
use core_machine::pairing::LinkAnswer;
use core_machine::{MachineClass, ResidenceLevel};
use core_pack_api::{Access, ActInput, PlaceFrom, Undo};
use core_people::acts::{KeyClass, PutOutHow};
use core_people::person::{NameMatch, find_in_view};
use core_people::{PersonId, PersonKind, Presented};
use core_rows::memory::{EntityBody, EntityId, TABLE_ENTITY, read_entity};
use core_rows::scope::Moment;
use core_rows::store::{RowKey, View};
use core_secret::{KeyHandle, Keystore};
use serde::{Deserialize, Serialize};

fn at(ms: u64) -> Times {
    Times {
        recording: Moment(ms),
        authority: Moment(ms),
    }
}

fn open(start: Start) -> Gate {
    Gate::open(OpenArgs {
        store: StoreAt::InMemory,
        keystore: Keystore::in_memory(),
        compiled: Vec::new(),
        bodies: Vec::new(),
        ports: Ports::default(),
        start,
        first_person: "Orla".into(),
        times: at(1_000),
    })
    .unwrap()
}

struct Member {
    id: PersonId,
    keys: Keystore,
    key: KeyHandle,
}

enum Caller<'a> {
    Owner,
    OneMachine,
    Member(&'a Member),
    Key(&'a Keystore, &'a KeyHandle),
    Machine,
}

fn call(
    gate: &mut Gate,
    caller: Caller<'_>,
    verb: Name,
    args: &impl Serialize,
    for_whom: Option<Holder>,
    ms: u64,
) -> CallAnswer {
    let call = CallId::of(&[verb.as_str().as_bytes(), &ms.to_le_bytes()]);
    let place = vault_place();
    let from = gate.tables.verbs.get(&verb).unwrap().decl.place;
    let input = ActInput {
        place: (from == PlaceFrom::Input).then_some(place),
        args: postcard::to_allocvec(args).unwrap(),
        ..ActInput::default()
    }
    .encode();
    let presented = match caller {
        Caller::Owner => gate.present_signing_key(call, at(ms)).unwrap(),
        Caller::OneMachine => Presented::OneMachine,
        Caller::Machine => gate.present_machine_key(call, at(ms)).unwrap(),
        Caller::Member(m) => {
            let message = gate.challenge_for(call, at(ms)).message();
            let purpose = core_people::proof::PURPOSE_CALLER_PROOF;
            Presented::Key {
                key: m.keys.public(&m.key).unwrap(),
                signature: m.keys.sign(&m.key, purpose, &message).unwrap(),
            }
        }
        Caller::Key(ks, kh) => {
            let message = gate.challenge_for(call, at(ms)).message();
            let purpose = core_people::proof::PURPOSE_CALLER_PROOF;
            Presented::Key {
                key: ks.public(kh).unwrap(),
                signature: ks.sign(kh, purpose, &message).unwrap(),
            }
        }
    };
    gate.call(
        CallReq {
            call,
            verb,
            input,
            presented,
            for_whom,
            place,
        },
        at(ms),
    )
}

fn done(answer: CallAnswer) -> (Vec<u8>, Receipt) {
    match answer {
        CallAnswer::Done { output, receipt } => (output, receipt),
        other => panic!("expected Done: {other:?}"),
    }
}

fn owner(gate: &mut Gate, verb: Name, args: &impl Serialize, ms: u64) -> Vec<u8> {
    done(call(gate, Caller::Owner, verb, args, None, ms)).0
}

fn allow_reversible_work(gate: &mut Gate, caller: Caller<'_>, ms: u64) {
    let about = Subject::Class(classes::REVERSIBLE_WORK);
    let author = Author::PolicyHolder(gate.first_person().unwrap());
    let mode = ModeRow {
        id: mode_row_id(&about, &Reach::Vault, &Whom::Everyone, &author),
        about,
        at: Reach::Vault,
        whom: Whom::Everyone,
        mode: Mode::NeverAsk,
        author,
    };
    done(call(
        gate,
        caller,
        checkin::WRITE_MODE_ROW,
        &checkin::ModeChange::Put(mode),
        None,
        ms,
    ));
}

/// The Owner's row for one person: their reversible work asks. With no row a person with no role is
/// asked nothing for it.
fn always_ask_for_reversible_work_of(gate: &mut Gate, person: PersonId, ms: u64) {
    let about = Subject::Class(classes::REVERSIBLE_WORK);
    let whom = Whom::Person(person);
    let author = Author::PolicyHolder(gate.first_person().unwrap());
    let mode = ModeRow {
        id: mode_row_id(&about, &Reach::Vault, &whom, &author),
        about,
        at: Reach::Vault,
        whom,
        mode: Mode::AlwaysAsk,
        author,
    };
    owner(
        gate,
        checkin::WRITE_MODE_ROW,
        &checkin::ModeChange::Put(mode),
        ms,
    );
}

fn invite_with(
    gate: &mut Gate,
    inviter: Caller<'_>,
    label: &str,
    kind: PersonKind,
    ms: u64,
) -> Member {
    let args = people::InviteArgs {
        label: label.into(),
        kind,
        lasts: 86_400_000,
        by_link: true,
        asks_account: false,
    };
    let (out, _) = done(call(gate, inviter, people::INVITE, &args, None, ms));
    let handed: HandedValue = postcard::from_bytes(&out).unwrap();
    let invited: people::Invited = postcard::from_bytes(&handed.answer).unwrap();
    let mut keys = Keystore::in_memory();
    let key = keys.generate();
    let answer = accept_on_own_proof(
        gate,
        &keys,
        &key,
        invited.invitation,
        handed.value.as_slice().try_into().unwrap(),
        label,
        vault_place(),
        at(ms + 1),
    )
    .unwrap();
    done(answer);
    let id = invited.person;
    assert_eq!(gate.folded.people.kind(&id), Some(kind));
    Member { id, keys, key }
}

fn invite(gate: &mut Gate, label: &str, kind: PersonKind, ms: u64) -> Member {
    let member = invite_with(gate, Caller::Owner, label, kind, ms);
    assert!(
        gate.folded
            .grant
            .standing_of(&Holder::person(member.id))
            .is_empty()
    );
    member
}

fn name_agent_here(gate: &mut Gate, agent: PersonId, ms: u64) {
    let named = AgentNamed {
        agent,
        machine: gate.folded.machine.first_machine().unwrap(),
        moved_from: None,
    };
    owner(gate, machine::NAME_AGENT, &named, ms);
}

fn pair(a: &mut Gate, b: &mut Gate) {
    let link = machine::ShowLinkArgs {
        reach: Reach::Vault,
        answer: Some(LinkAnswer {
            owner: a.first_person().unwrap(),
            class: MachineClass::Yours,
        }),
        temporary: None,
    };
    let pin = postcard::from_bytes(&owner(a, machine::SHOW_LINK, &link, 2_000)).unwrap();
    let reply = b.answer_pairing(&pin, at(2_001)).unwrap();
    let machine = postcard::from_bytes(&owner(a, machine::REDEEM, &reply, 2_002)).unwrap();
    let residence = machine::ResidenceArgs {
        machine,
        level: ResidenceLevel::FullCopy,
    };
    owner(a, machine::SET_RESIDENCE, &residence, 2_003);
    sync(a, b, 2_100);
}

fn sync(a: &mut Gate, b: &mut Gate, ms: u64) {
    let exchanged = exchange_until_quiet(a, b, at(ms), 8);
    assert!(exchanged.quiet);
    assert_eq!(a.folded.order(), b.folded.order());
}

fn read_as(gate: &mut Gate, caller: Caller<'_>, ms: u64) -> (Vec<u8>, people::WhoIsIn) {
    let (out, _) = done(call(gate, caller, people::READ, &(), None, ms));
    let who: people::WhoIsIn = postcard::from_bytes(&out).unwrap();
    (out, who)
}

fn erase(gate: &mut Gate, person: PersonId, ms: u64) {
    let key = RowKey::by_id(TABLE_ENTITY, person.0);
    assert!(gate.store.snapshot().get(&key).is_some());
    let answer = call(
        gate,
        Caller::Owner,
        Name::new("memory.erase"),
        &key,
        None,
        ms,
    );
    let CallAnswer::Held { held, .. } = answer else {
        panic!("expected erase to wait for confirmation: {answer:?}");
    };
    let (row, _) = read_held(&gate.store.snapshot(), &held).unwrap();
    let yes = checkin::AnswerArgs {
        ask: row.ask,
        effect: row.effect,
        reply: Reply::ApproveOnce,
        proof: ProofKind::HolderKey,
    };
    owner(gate, checkin::ANSWER, &yes, ms + 1);
    gate.tick(at(ms + 2), TickBudget::default());
    assert!(gate.store.snapshot().get(&key).is_none());
}

fn label_of<'a>(who: &'a people::WhoIsIn, person: PersonId) -> &'a str {
    who.labels
        .iter()
        .find(|(id, _)| *id == person)
        .map(|(_, label)| label.as_str())
        .expect("person label present")
}

fn read_state_of(gate: &Gate, ms: u64) -> ReadState {
    ReadState {
        snapshot: gate.store.snapshot(),
        folded: gate.folded.clone(),
        tables: gate.tables.clone(),
        verbs: gate.verbs.clone(),
        machine: gate.machine,
        copy: gate.copy.clone(),
        times: at(ms),
    }
}

#[derive(Debug, PartialEq, Eq, Deserialize)]
struct LegacyWhoIsInPrefix {
    people: Vec<(PersonId, PersonKind)>,
    labels: Vec<(PersonId, String)>,
    brought_by: Vec<(PersonId, PersonId)>,
    faces: Vec<(PersonId, u32)>,
}

#[derive(Debug, PartialEq, Eq, Deserialize)]
struct MinimalWhoIsInPrefix {
    people: Vec<(PersonId, PersonKind)>,
}

/// MUST PROVE: Owner renames an invited agent, then that agent uses its own existing key to choose
/// another name. The first change shows up, the last label replaces it on the same id, the same
/// roster remains, and both former names map back to that id in `people.read.aliases`.
#[test]
fn owner_then_agent_rename_keeps_id_and_maps_former_names() {
    let mut a = open(Start::OwnersKey);
    let owner_id = a.first_person().unwrap();
    let agent = invite(&mut a, "Pip", PersonKind::Agent, 1_100);
    let reader = invite(&mut a, "Vera", PersonKind::Human, 1_200);
    name_agent_here(&mut a, agent.id, 1_300);

    let give_read = Give::new(
        Holder::person(reader.id),
        None,
        [powers::READ].into(),
        Reach::Vault,
        GrantKind::Ordinary,
    );
    owner(&mut a, grant::GIVE, &give_read, 1_400);
    allow_reversible_work(&mut a, Caller::Owner, 1_500);

    // Verify declaration shape and form walking for `people.rename`.
    let decl = &a.tables.verbs.get(&people::RENAME).unwrap().decl;
    assert_eq!(decl.input, Name::new("people.rename_args"));
    assert_eq!(decl.output, Name::new("people.nothing"));
    assert_eq!(
        decl.access,
        Access::Write {
            class: classes::REVERSIBLE_WORK,
            undo: Undo::ByVerb {
                verb: people::RENAME
            },
        }
    );
    assert!(decl.losses.is_empty());
    assert!(
        decl.effects
            .iter()
            .all(|e| core_checkin::GuardedEffect::of_name(e).is_none())
    );

    // Verify postcard field order (PersonId then String) and JSON field names ({person, label}).
    let wire_args = people::RenameArgs {
        person: agent.id,
        label: "Scout".into(),
    };
    let manual_postcard = postcard::to_allocvec(&(agent.id, "Scout".to_string())).unwrap();
    assert_eq!(postcard::to_allocvec(&wire_args).unwrap(), manual_postcard);
    let json_args = serde_json::to_value(&wire_args).unwrap();
    assert_eq!(json_args["person"], serde_json::to_value(agent.id).unwrap());
    assert_eq!(json_args["label"], serde_json::json!("Scout"));

    let mut b = open(Start::Joining);
    pair(&mut a, &mut b);

    let (_, initial) = read_as(&mut a, Caller::Member(&reader), 2_150);
    assert!(initial.aliases.is_empty());
    assert_eq!(label_of(&initial, agent.id), "Pip");
    let roster_before = initial.people.clone();
    let keys_before = a.folded.people.keys_of(&agent.id);
    let grants_before: Vec<_> = a
        .folded
        .grant
        .standing_of(&Holder::person(agent.id))
        .into_iter()
        .cloned()
        .collect();
    let version_before = a
        .store
        .snapshot()
        .get(&RowKey::by_id(TABLE_ENTITY, agent.id.0))
        .unwrap()
        .version();

    // Step 1: Owner renames the invited agent from "Pip" to "Scout".
    let (out1, receipt1) = done(call(
        &mut a,
        Caller::Owner,
        people::RENAME,
        &people::RenameArgs {
            person: agent.id,
            label: "Scout".into(),
        },
        None,
        2_200,
    ));
    assert!(out1.is_empty());
    assert_eq!(receipt1.actor, Holder::person(owner_id));
    assert_eq!(receipt1.for_whom, Holder::person(owner_id));
    assert!(!receipt1.under.is_empty(), "Owner path cites Owner Grant");
    assert!(receipt1.acts.is_empty());

    let (_, after_owner) = read_as(&mut a, Caller::Member(&reader), 2_201);
    assert_eq!(after_owner.people, roster_before);
    assert_eq!(label_of(&after_owner, agent.id), "Scout");
    assert_eq!(after_owner.aliases, vec![(agent.id, "Pip".to_string())]);
    assert_eq!(after_owner.find_name("Scout"), NameMatch::One(agent.id));
    assert_eq!(after_owner.find_name("Pip"), NameMatch::One(agent.id));
    let version_after_owner = a
        .store
        .snapshot()
        .get(&RowKey::by_id(TABLE_ENTITY, agent.id.0))
        .unwrap()
        .version();
    assert_ne!(version_after_owner, version_before);

    sync(&mut a, &mut b, 2_210);
    let (_, b_after_owner) = read_as(&mut b, Caller::Member(&reader), 2_211);
    assert_eq!(b_after_owner, after_owner);

    // Step 2: The agent uses its own existing key (with zero Grants) to choose "Vanguard".
    let (out2, receipt2) = done(call(
        &mut a,
        Caller::Member(&agent),
        people::RENAME,
        &people::RenameArgs {
            person: agent.id,
            label: "Vanguard".into(),
        },
        None,
        2_300,
    ));
    assert!(out2.is_empty());
    assert_eq!(receipt2.actor, Holder::person(agent.id));
    assert_eq!(receipt2.for_whom, Holder::person(agent.id));
    assert!(
        receipt2.under.is_empty(),
        "self-rename stands on Basis::Itself"
    );
    assert!(receipt2.acts.is_empty());

    let (raw_final, final_who) = read_as(&mut a, Caller::Member(&reader), 2_301);
    assert_eq!(final_who.people, roster_before);
    assert_eq!(label_of(&final_who, agent.id), "Vanguard");
    assert_eq!(label_of(&final_who, owner_id), "Orla");
    assert_eq!(
        final_who
            .labels
            .iter()
            .filter(|(id, _)| *id == agent.id)
            .count(),
        1,
        "labels holds current spelling only"
    );
    assert_eq!(
        final_who.aliases,
        vec![
            (agent.id, "Pip".to_string()),
            (agent.id, "Scout".to_string()),
        ]
    );
    assert_eq!(final_who.find_name("Vanguard"), NameMatch::One(agent.id));
    assert_eq!(final_who.find_name("Scout"), NameMatch::One(agent.id));
    assert_eq!(final_who.find_name("Pip"), NameMatch::One(agent.id));
    assert_eq!(
        find_in_view(&a.store.snapshot(), &a.folded.people, "Pip"),
        NameMatch::One(agent.id)
    );
    assert_eq!(
        find_in_view(&a.store.snapshot(), &a.folded.people, "Scout"),
        NameMatch::One(agent.id)
    );
    assert_eq!(a.folded.people.keys_of(&agent.id), keys_before);
    let grants_after: Vec<_> = a
        .folded
        .grant
        .standing_of(&Holder::person(agent.id))
        .into_iter()
        .cloned()
        .collect();
    assert_eq!(grants_after, grants_before);

    // Check exact entity fields on the stored `people.person` row.
    let (row_final, body_final) = read_entity(&a.store.snapshot(), &EntityId(agent.id.0)).unwrap();
    assert_ne!(row_final.version(), version_after_owner);
    assert_eq!(body_final.label, "Vanguard");
    assert_eq!(
        body_final.fields.get("alias.0").map(String::as_str),
        Some("Pip")
    );
    assert_eq!(
        body_final.fields.get("alias.1").map(String::as_str),
        Some("Scout")
    );
    assert_eq!(body_final.fields.get("alias.2"), None);

    // Replicates to paired copy identically.
    sync(&mut a, &mut b, 2_310);
    let (_, b_final) = read_as(&mut b, Caller::Member(&reader), 2_311);
    assert_eq!(b_final, final_who);

    // Verify `people.read` prefix preservation (postcard) and JSON pairs + default-empty old JSON.
    let prefix4: LegacyWhoIsInPrefix = postcard::from_bytes(&raw_final).unwrap();
    assert_eq!(prefix4.people, final_who.people);
    assert_eq!(prefix4.labels, final_who.labels);
    assert_eq!(prefix4.brought_by, final_who.brought_by);
    assert_eq!(prefix4.faces, final_who.faces);
    let prefix1: MinimalWhoIsInPrefix = postcard::from_bytes(&raw_final).unwrap();
    assert_eq!(prefix1.people, final_who.people);

    let json_val = serde_json::to_value(&final_who).unwrap();
    assert_eq!(
        json_val["aliases"],
        serde_json::json!([[agent.id.0.to_hex(), "Pip"], [agent.id.0.to_hex(), "Scout"],])
    );
    let mut old_json = json_val.as_object().unwrap().clone();
    old_json.remove("aliases");
    let decoded_old: people::WhoIsIn =
        serde_json::from_value(serde_json::Value::Object(old_json)).unwrap();
    assert!(decoded_old.aliases.is_empty());
    assert_eq!(decoded_old.people, final_who.people);
    assert_eq!(decoded_old.labels, final_who.labels);
}

/// Another agent cannot rename its peer (even with an explicit `people.rename` or Admin Grant),
/// machines/carried actors/non-owner-grade keys cannot rename another person, and neither current
/// labels nor former aliases ever grant authority.
#[test]
fn rename_authority_boundaries_and_no_alias_authorization() {
    let mut gate = open(Start::OwnersKey);
    let owner_id = gate.first_person().unwrap();
    let agent_a = invite(&mut gate, "Pip", PersonKind::Agent, 1_100);
    let agent_b = invite(&mut gate, "Echo", PersonKind::Agent, 1_200);
    name_agent_here(&mut gate, agent_a.id, 1_300);
    name_agent_here(&mut gate, agent_b.id, 1_310);
    allow_reversible_work(&mut gate, Caller::Owner, 1_400);

    // Agent A cannot rename its peer Agent B, directly or with `for_whom`.
    let attack = people::RenameArgs {
        person: agent_b.id,
        label: "Hijacked".into(),
    };
    for (ms, target) in [(1_500, None), (1_510, Some(Holder::person(agent_b.id)))] {
        let ans = call(
            &mut gate,
            Caller::Member(&agent_a),
            people::RENAME,
            &attack,
            target,
            ms,
        );
        let CallAnswer::Refused { refusal, .. } = ans else {
            panic!("expected refusal for peer rename: {ans:?}");
        };
        assert_eq!(refusal.word, core_grant::words::MISSING_POWER);
    }

    // Even an explicit Grant naming `people.rename` and an Admin role do not confer Owner rename.
    let give_rename = Give::new(
        Holder::person(agent_a.id),
        None,
        [people::RENAME].into(),
        Reach::Vault,
        GrantKind::Ordinary,
    );
    owner(&mut gate, grant::GIVE, &give_rename, 1_520);
    let give_admin = Give::new(
        Holder::person(agent_a.id),
        Some(roles::ADMIN),
        Default::default(),
        Reach::Vault,
        GrantKind::Ordinary,
    );
    owner(&mut gate, grant::GIVE, &give_admin, 1_530);
    let ans = call(
        &mut gate,
        Caller::Member(&agent_a),
        people::RENAME,
        &attack,
        None,
        1_540,
    );
    let CallAnswer::Refused { refusal, .. } = ans else {
        panic!("expected refusal even with explicit people.rename/Admin Grant: {ans:?}");
    };
    assert_eq!(refusal.word, core_grant::words::MISSING_POWER);

    // Machine caller cannot rename anyone.
    let ans = call(
        &mut gate,
        Caller::Machine,
        people::RENAME,
        &attack,
        None,
        1_550,
    );
    let CallAnswer::Refused { refusal, .. } = ans else {
        panic!("expected refusal for machine caller: {ans:?}");
    };
    assert_eq!(refusal.word, core_grant::words::MISSING_POWER);

    // Owner calling with mismatched `for_whom` is refused.
    let ans = call(
        &mut gate,
        Caller::Owner,
        people::RENAME,
        &attack,
        Some(Holder::person(agent_b.id)),
        1_560,
    );
    let CallAnswer::Refused { refusal, .. } = ans else {
        panic!("expected refusal for mismatched for_whom: {ans:?}");
    };
    assert_eq!(refusal.word, core_grant::words::MISSING_POWER);

    // Owner proved with a non-owner-grade proof (the recovery root authority key alone,
    // without the kit anchor, yields `owner_grade: false`) cannot rename another person,
    // but can still change their own name via direct self standing.
    let mut dev_ks = Keystore::in_memory();
    let dev_kh = dev_ks.generate();
    let dev_pk = dev_ks.public(&dev_kh).unwrap();
    let anchor_kh = dev_ks.generate();
    let anchor_pk = dev_ks.public(&anchor_kh).unwrap();
    let msg = core_people::acts::possession_message(
        gate.folded.vault.vault(),
        owner_id,
        dev_pk,
        KeyClass::RecoveryRoot,
    );
    let sig = dev_ks
        .sign(&dev_kh, core_people::acts::PURPOSE_KEY_POSSESSION, &msg)
        .unwrap();
    let root_args = people::RecoveryRootArgs {
        person: owner_id,
        root: dev_pk,
        anchor: anchor_pk,
        possession: Some(sig),
    };
    let CallAnswer::Held { held, .. } = call(
        &mut gate,
        Caller::Owner,
        people::SET_RECOVERY_ROOT,
        &root_args,
        None,
        1_570,
    ) else {
        panic!("expected set_recovery_root to wait for confirmation");
    };
    let (row, _) = read_held(&gate.store.snapshot(), &held).unwrap();
    let yes = checkin::AnswerArgs {
        ask: row.ask,
        effect: row.effect,
        reply: Reply::ApproveOnce,
        proof: ProofKind::HolderKey,
    };
    owner(&mut gate, checkin::ANSWER, &yes, 1_571);
    gate.tick(at(1_572), TickBudget::default());

    let ans = call(
        &mut gate,
        Caller::Key(&dev_ks, &dev_kh),
        people::RENAME,
        &attack,
        None,
        1_580,
    );
    let CallAnswer::Refused { refusal, .. } = ans else {
        panic!("expected refusal for non-owner-grade Owner key renaming peer: {ans:?}");
    };
    assert_eq!(refusal.word, core_grant::words::MISSING_POWER);

    done(call(
        &mut gate,
        Caller::Key(&dev_ks, &dev_kh),
        people::RENAME,
        &people::RenameArgs {
            person: owner_id,
            label: "Orla Prime".into(),
        },
        None,
        1_590,
    ));
    let (_, who) = read_as(&mut gate, Caller::Owner, 1_595);
    assert_eq!(label_of(&who, owner_id), "Orla Prime");
    assert_eq!(who.aliases, vec![(owner_id, "Orla".to_string())]);

    // No alias-based or label-based authorization: Agent A takes Owner's former alias ("Orla")
    // and then Owner's current label ("Orla Prime") and still cannot rename Agent B.
    for (ms, spoof_name) in [(1_600, "Orla"), (1_620, "Orla Prime")] {
        done(call(
            &mut gate,
            Caller::Member(&agent_a),
            people::RENAME,
            &people::RenameArgs {
                person: agent_a.id,
                label: spoof_name.into(),
            },
            None,
            ms,
        ));
        let ans = call(
            &mut gate,
            Caller::Member(&agent_a),
            people::RENAME,
            &attack,
            None,
            ms + 5,
        );
        let CallAnswer::Refused { refusal, .. } = ans else {
            panic!("spoofing name {spoof_name:?} must not grant authority: {ans:?}");
        };
        assert_eq!(refusal.word, core_grant::words::MISSING_POWER);
    }

    // Ambiguous names across labels and aliases resolve to multiple candidates, never a forced choice.
    let (_, who) = read_as(&mut gate, Caller::Owner, 1_650);
    let mut owner_and_a = vec![owner_id, agent_a.id];
    owner_and_a.sort();
    assert_eq!(who.find_name("Orla"), NameMatch::Many(owner_and_a.clone()));
    assert_eq!(who.find_name("Orla Prime"), NameMatch::Many(owner_and_a));
    assert_eq!(label_of(&who, agent_b.id), "Echo");

    // Agent B takes Agent A's former alias "Pip"; lookup reports both candidates, and Agent B still
    // gains no authority over Agent A.
    done(call(
        &mut gate,
        Caller::Member(&agent_b),
        people::RENAME,
        &people::RenameArgs {
            person: agent_b.id,
            label: "Pip".into(),
        },
        None,
        1_660,
    ));
    let ans = call(
        &mut gate,
        Caller::Member(&agent_b),
        people::RENAME,
        &people::RenameArgs {
            person: agent_a.id,
            label: "NotYours".into(),
        },
        None,
        1_670,
    );
    assert!(matches!(
        ans,
        CallAnswer::Refused { refusal, .. } if refusal.word == core_grant::words::MISSING_POWER
    ));
    let (_, who) = read_as(&mut gate, Caller::Owner, 1_680);
    let mut a_and_b = vec![agent_a.id, agent_b.id];
    a_and_b.sort();
    assert_eq!(who.find_name("Pip"), NameMatch::Many(a_and_b));

    // Carried actor (nested pack call inside an Owner's call) is refused by judge at call time.
    let read_state = read_state_of(&gate, 1_700);
    let verb = gate.tables.verbs.get(&people::RENAME).unwrap().decl.clone();
    let carried = ProvedActor::Carried {
        outer: CallId::of(&[b"outer-pack-call"]),
        first: Holder::person(owner_id),
        chain: vec![Holder::person(owner_id)],
        owner_grade: true,
        sign_in_alone: false,
    };
    let input = core_pack_api::InputRead {
        place: vault_place(),
        audience: Default::default(),
        money: None,
        args: postcard::to_allocvec(&attack).unwrap(),
        recipients: Vec::new(),
    };
    let err = judge::judge_power_of_call(&read_state, &verb, &carried, None, &input).unwrap_err();
    assert_eq!(err.word, core_grant::words::MISSING_POWER);

    // Non-canonical trailing bytes in RenameArgs are refused as INPUT_UNREADABLE.
    let mut trailing = postcard::to_allocvec(&people::RenameArgs {
        person: owner_id,
        label: "Orla Two".into(),
    })
    .unwrap();
    trailing.push(0x7f);
    let bad_input = core_pack_api::InputRead {
        place: vault_place(),
        audience: Default::default(),
        money: None,
        args: trailing,
        recipients: Vec::new(),
    };
    let owner_actor = ProvedActor::Person(core_people::Proved {
        person: owner_id,
        kind: core_people::ProofKind::Key {
            key: gate.keystore.public(&gate.signing_key.unwrap()).unwrap(),
            class: KeyClass::Device,
        },
        strength: core_people::Strength::Key,
        owner_grade: true,
    });
    let err =
        judge::judge_power_of_call(&read_state, &verb, &owner_actor, None, &bad_input).unwrap_err();
    assert_eq!(err.word, judge::words::INPUT_UNREADABLE);
}

/// Old rows without aliases, same name twice, rename back, face change and put-out/return keep
/// history and unrooted bindings, aliases sort by (PersonId, exact string), and erasure keeps no
/// detached alias.
#[test]
fn rename_history_rewrites_old_rows_and_erasure() {
    let mut gate = open(Start::OwnersKey);
    let member = invite(&mut gate, "Mika", PersonKind::Human, 1_100);
    let second = invite(&mut gate, "Zeta", PersonKind::Agent, 1_200);
    name_agent_here(&mut gate, second.id, 1_250);
    allow_reversible_work(&mut gate, Caller::Owner, 1_300);

    // Old row without alias.* fields reads with empty aliases.
    let (_, body_initial) = read_entity(&gate.store.snapshot(), &EntityId(member.id.0)).unwrap();
    assert!(!body_initial.fields.keys().any(|k| k.starts_with("alias.")));
    let (_, who) = read_as(&mut gate, Caller::Owner, 1_350);
    assert!(who.aliases.is_empty());

    // Same name twice before any alias leaves aliases empty.
    done(call(
        &mut gate,
        Caller::Member(&member),
        people::RENAME,
        &people::RenameArgs {
            person: member.id,
            label: "Mika".into(),
        },
        None,
        1_400,
    ));
    let (_, who) = read_as(&mut gate, Caller::Owner, 1_405);
    assert_eq!(label_of(&who, member.id), "Mika");
    assert!(who.aliases.is_empty());

    // Set face, then rename: face is kept and alias is recorded.
    done(call(
        &mut gate,
        Caller::Member(&member),
        people::SET_OWN_FACE,
        &people::SetOwnFaceArgs { face: Some(7) },
        None,
        1_410,
    ));
    done(call(
        &mut gate,
        Caller::Member(&member),
        people::RENAME,
        &people::RenameArgs {
            person: member.id,
            label: "Nori".into(),
        },
        None,
        1_420,
    ));
    // Same name twice after a rename does not duplicate the current spelling.
    done(call(
        &mut gate,
        Caller::Member(&member),
        people::RENAME,
        &people::RenameArgs {
            person: member.id,
            label: "Nori".into(),
        },
        None,
        1_430,
    ));
    done(call(
        &mut gate,
        Caller::Member(&member),
        people::RENAME,
        &people::RenameArgs {
            person: member.id,
            label: "Taro".into(),
        },
        None,
        1_440,
    ));

    // Rename back to "Mika": removes "Mika" from aliases, adds "Taro", compacts to alias.0, alias.1.
    done(call(
        &mut gate,
        Caller::Member(&member),
        people::RENAME,
        &people::RenameArgs {
            person: member.id,
            label: "Mika".into(),
        },
        None,
        1_450,
    ));
    let (_, body) = read_entity(&gate.store.snapshot(), &EntityId(member.id.0)).unwrap();
    assert_eq!(body.label, "Mika");
    assert_eq!(body.fields.get("face").map(String::as_str), Some("7"));
    assert_eq!(body.fields.get("alias.0").map(String::as_str), Some("Nori"));
    assert_eq!(body.fields.get("alias.1").map(String::as_str), Some("Taro"));
    assert_eq!(body.fields.get("alias.2"), None);

    // Changing face again keeps alias history untouched.
    done(call(
        &mut gate,
        Caller::Member(&member),
        people::SET_OWN_FACE,
        &people::SetOwnFaceArgs { face: Some(42) },
        None,
        1_460,
    ));
    let (_, who) = read_as(&mut gate, Caller::Owner, 1_465);
    assert_eq!(who.faces, vec![(member.id, 42)]);
    assert_eq!(
        who.aliases,
        vec![
            (member.id, "Nori".to_string()),
            (member.id, "Taro".to_string()),
        ]
    );

    // Rename second person out of alphabetical order ("Zeta" -> "Alpha" -> "Mid") and check
    // `people.read.aliases` ordering is strictly by (PersonId, exact string).
    done(call(
        &mut gate,
        Caller::Member(&second),
        people::RENAME,
        &people::RenameArgs {
            person: second.id,
            label: "Alpha".into(),
        },
        None,
        1_470,
    ));
    done(call(
        &mut gate,
        Caller::Member(&second),
        people::RENAME,
        &people::RenameArgs {
            person: second.id,
            label: "Mid".into(),
        },
        None,
        1_480,
    ));
    let (_, who) = read_as(&mut gate, Caller::Owner, 1_485);
    let mut expected_aliases = vec![
        (member.id, "Nori".to_string()),
        (member.id, "Taro".to_string()),
        (second.id, "Alpha".to_string()),
        (second.id, "Zeta".to_string()),
    ];
    expected_aliases.sort();
    assert_eq!(who.aliases, expected_aliases);

    // Put out removes member from `people.read` and refuses renames while out; let back in
    // restores current label, face, and full alias history on the same id.
    owner(
        &mut gate,
        people::PUT_OUT,
        &people::PutOutArgs {
            person: member.id,
            how: PutOutHow::Remove,
        },
        1_500,
    );
    let (_, while_out) = read_as(&mut gate, Caller::Owner, 1_505);
    assert!(!while_out.people.iter().any(|(id, _)| *id == member.id));
    assert!(!while_out.aliases.iter().any(|(id, _)| *id == member.id));
    let self_out = call(
        &mut gate,
        Caller::Member(&member),
        people::RENAME,
        &people::RenameArgs {
            person: member.id,
            label: "OutSelf".into(),
        },
        None,
        1_510,
    );
    assert!(matches!(self_out, CallAnswer::Refused { .. }));
    let owner_out = call(
        &mut gate,
        Caller::Owner,
        people::RENAME,
        &people::RenameArgs {
            person: member.id,
            label: "OutByOwner".into(),
        },
        None,
        1_520,
    );
    assert!(matches!(
        owner_out,
        CallAnswer::Refused { refusal, .. } if refusal.word == core_people::words::PERSON_NOT_IN
    ));

    owner(
        &mut gate,
        people::LET_BACK_IN,
        &people::LetBackInArgs {
            person: member.id,
            role: roles::MEMBER,
        },
        1_530,
    );
    let (_, returned) = read_as(&mut gate, Caller::Owner, 1_535);
    assert_eq!(label_of(&returned, member.id), "Mika");
    assert_eq!(returned.faces, vec![(member.id, 42)]);
    assert_eq!(returned.aliases, expected_aliases);

    // Erasure deletes the person entity and leaves no detached alias row anywhere in TABLE_ENTITY.
    erase(&mut gate, member.id, 1_600);
    let (_, after_erase) = read_as(&mut gate, Caller::Owner, 1_610);
    assert!(!after_erase.aliases.iter().any(|(id, _)| *id == member.id));
    assert_eq!(
        after_erase.aliases,
        vec![
            (second.id, "Alpha".to_string()),
            (second.id, "Zeta".to_string()),
        ]
    );
    let snap = gate.store.snapshot();
    for (_, row) in snap.scan(&TABLE_ENTITY, b"") {
        let Some(entity) = row.read::<EntityBody>() else {
            continue;
        };
        assert_ne!(entity.label, "Mika");
        for val in entity.fields.values() {
            assert_ne!(val, "Nori");
            assert_ne!(val, "Taro");
        }
    }

    // Unrooted vault (Start::NoRootYet): rename and put-out/let-back-in preserve the invitee's
    // key binding on the person entity row.
    let mut local = open(Start::NoRootYet);
    assert!(!local.folded.rooted);
    allow_reversible_work(&mut local, Caller::OneMachine, 1_100);
    let guest = invite_with(
        &mut local,
        Caller::OneMachine,
        "Lark",
        PersonKind::Agent,
        1_200,
    );
    done(call(
        &mut local,
        Caller::OneMachine,
        people::RENAME,
        &people::RenameArgs {
            person: guest.id,
            label: "Wren".into(),
        },
        None,
        1_300,
    ));
    done(call(
        &mut local,
        Caller::Member(&guest),
        people::RENAME,
        &people::RenameArgs {
            person: guest.id,
            label: "Finch".into(),
        },
        None,
        1_310,
    ));
    done(call(
        &mut local,
        Caller::OneMachine,
        people::PUT_OUT,
        &people::PutOutArgs {
            person: guest.id,
            how: PutOutHow::Remove,
        },
        None,
        1_320,
    ));
    done(call(
        &mut local,
        Caller::OneMachine,
        people::LET_BACK_IN,
        &people::LetBackInArgs {
            person: guest.id,
            role: roles::MEMBER,
        },
        None,
        1_330,
    ));
    // Re-authenticated with the same existing key after return!
    done(call(
        &mut local,
        Caller::Member(&guest),
        people::RENAME,
        &people::RenameArgs {
            person: guest.id,
            label: "Robin".into(),
        },
        None,
        1_340,
    ));
    let (_, local_who) = read_as(&mut local, Caller::OneMachine, 1_350);
    assert_eq!(label_of(&local_who, guest.id), "Robin");
    assert_eq!(
        local_who.aliases,
        vec![
            (guest.id, "Finch".to_string()),
            (guest.id, "Lark".to_string()),
            (guest.id, "Wren".to_string()),
        ]
    );
}

/// Write-time GA-2 recheck rejects a held `people.rename` if the caller is put out before the
/// write lands, while allowing a held rename whose caller still stands.
#[test]
fn rename_write_time_recheck_refuses_ended_standing() {
    let mut gate = open(Start::OwnersKey);
    let gone = invite(&mut gate, "Drift", PersonKind::Agent, 1_100);
    let kept = invite(&mut gate, "Stay", PersonKind::Agent, 1_200);
    name_agent_here(&mut gate, gone.id, 1_300);
    name_agent_here(&mut gate, kept.id, 1_310);

    // Under the Owner's always-ask row a Grant-less agent's rename is held for Check-in.
    always_ask_for_reversible_work_of(&mut gate, gone.id, 1_320);
    always_ask_for_reversible_work_of(&mut gate, kept.id, 1_330);
    let CallAnswer::Held {
        held: gone_held, ..
    } = call(
        &mut gate,
        Caller::Member(&gone),
        people::RENAME,
        &people::RenameArgs {
            person: gone.id,
            label: "ShouldNotLand".into(),
        },
        None,
        1_400,
    )
    else {
        panic!("expected rename under an always-ask row to hold");
    };
    let CallAnswer::Held {
        held: kept_held, ..
    } = call(
        &mut gate,
        Caller::Member(&kept),
        people::RENAME,
        &people::RenameArgs {
            person: kept.id,
            label: "Landed".into(),
        },
        None,
        1_410,
    )
    else {
        panic!("expected second rename under an always-ask row to hold");
    };

    // Put `gone` out before approving both asks.
    owner(
        &mut gate,
        people::PUT_OUT,
        &people::PutOutArgs {
            person: gone.id,
            how: PutOutHow::Remove,
        },
        1_500,
    );
    for (ms, held) in [(1_510, gone_held), (1_520, kept_held)] {
        let (row, _) = read_held(&gate.store.snapshot(), &held).unwrap();
        let yes = checkin::AnswerArgs {
            ask: row.ask,
            effect: row.effect,
            reply: Reply::ApproveOnce,
            proof: ProofKind::HolderKey,
        };
        owner(&mut gate, checkin::ANSWER, &yes, ms);
    }
    gate.tick(at(1_530), TickBudget::default());

    // `kept` landed cleanly, while `gone` was refused at write-time recheck and kept its old name.
    let (_, who) = read_as(&mut gate, Caller::Owner, 1_540);
    assert_eq!(label_of(&who, kept.id), "Landed");
    assert_eq!(who.aliases, vec![(kept.id, "Stay".to_string())]);
    let gone_row = core_people::person::read_person(&gate.store.snapshot(), &gone.id).unwrap();
    assert_eq!(gone_row.label, "Drift");
    assert!(core_people::person::read_aliases(&gate.store.snapshot(), &gone.id).is_empty());

    // Direct GA-2 tamper checks: `judge_again` rejects forged Basis::Grant, Basis::Itself for
    // another person, and Carried actors even if a synthetic `Judged` reaches write time.
    let give_rename = Give::new(
        Holder::person(kept.id),
        None,
        [people::RENAME].into(),
        Reach::Vault,
        GrantKind::Ordinary,
    );
    owner(&mut gate, grant::GIVE, &give_rename, 1_550);
    let kept_grant = gate
        .folded
        .grant
        .standing_of(&Holder::person(kept.id))
        .into_iter()
        .next()
        .unwrap()
        .id;
    let rs = read_state_of(&gate, 1_560);
    let verb = gate.tables.verbs.get(&people::RENAME).unwrap().decl.clone();
    let kept_actor = ProvedActor::Person(core_people::Proved {
        person: kept.id,
        kind: core_people::ProofKind::Key {
            key: kept.keys.public(&kept.key).unwrap(),
            class: KeyClass::Device,
        },
        strength: core_people::Strength::Key,
        owner_grade: false,
    });
    let self_input = core_pack_api::InputRead {
        place: vault_place(),
        audience: Default::default(),
        money: None,
        args: postcard::to_allocvec(&people::RenameArgs {
            person: kept.id,
            label: "StillSelf".into(),
        })
        .unwrap(),
        recipients: Vec::new(),
    };
    let self_power =
        judge::judge_power_of_call(&rs, &verb, &kept_actor, None, &self_input).unwrap();
    let self_audience =
        judge::audience_and_route(&rs, &verb, &self_input, &self_power.role_table, None, &[])
            .unwrap();
    let base_judged = judge::Judged {
        call: CallId::of(&[b"tamper-check"]),
        verb: verb.clone(),
        owner: core_pack::CORE,
        actor: kept_actor.clone(),
        for_whom: Holder::person(kept.id),
        input: self_input,
        power: self_power,
        settings: Default::default(),
        readers: Vec::new(),
        audience: self_audience,
        wait: judge::Waits::Go(core_checkin::GoBasis::Read),
        money: judge::Money::None,
        times: at(1_560),
        seq: rs.snapshot.seq(),
    };
    judge::judge_again(&rs, &base_judged).expect("valid direct-self Judged passes GA-2");

    // Tamper 1: swap target person in args while keeping Basis::Itself -> POWER_ENDED.
    let mut wrong_target = base_judged.clone();
    wrong_target.input.args = postcard::to_allocvec(&people::RenameArgs {
        person: gate.first_person().unwrap(),
        label: "SpoofOwner".into(),
    })
    .unwrap();
    assert_eq!(
        judge::judge_again(&rs, &wrong_target).unwrap_err().word,
        core_gate_read::words::POWER_ENDED
    );

    // Tamper 2: forge Basis::Grant using kept's explicit `people.rename` Grant -> POWER_ENDED.
    let mut forged_grant = wrong_target.clone();
    forged_grant.power.allowed.under = vec![core_grant::Under {
        holder: Holder::person(kept.id),
        basis: core_grant::Basis::Grant(kept_grant),
    }];
    assert_eq!(
        judge::judge_again(&rs, &forged_grant).unwrap_err().word,
        core_gate_read::words::POWER_ENDED
    );

    // Tamper 3: swap actor to Carried -> POWER_ENDED.
    let mut carried_judged = base_judged;
    carried_judged.actor = ProvedActor::Carried {
        outer: CallId::of(&[b"outer"]),
        first: Holder::person(kept.id),
        chain: vec![Holder::person(kept.id)],
        owner_grade: true,
        sign_in_alone: false,
    };
    assert_eq!(
        judge::judge_again(&rs, &carried_judged).unwrap_err().word,
        core_gate_read::words::POWER_ENDED
    );
}
