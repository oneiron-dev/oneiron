#[path = "../src/native/resident.rs"]
mod resident;

use core_gate::core_body::part_b::grant::Shown;
use core_gate::core_body::part_b::people;
use core_gate::core_body::part_b::vault::VaultSeen;
use core_gate::types::CallId;
use core_pack_api::ContentHash;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::hex;
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::{Give, GrantId, GrantKind, Holder, Reach, powers};
use core_pack_api::decls::people::{PersonId, PersonKind};
use core_pack_api::rows::scope::{Axis, Moment, Place};
use host_home as _;
use host_node::door::{self, OwnKey};
use pack_agent_definitions::forms::{
    AdmitArgs, Admitted, Bound, Definition, DefinitionSeen, MadeAs, MadeSeen, SaveArgs, Saved,
    SwitchArgs, Switched, VersionRef,
};
use pack_agent_definitions::{DEFAULT_SEAT, powers as adef_powers, verbs as adef_verbs, words};
use proofs_host::{Machine, output_of};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::BTreeSet;
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

const TEST_PURPOSE: Purpose = Purpose::new("host.tests.native_resident");
const NOTES_FIND: Name = Name::new("notes.find");
const NOTES_CREATE: Name = Name::new("notes.create");
const INSTRUCTIONS: &str = "Act only at P and T with approved tools.";

fn world(tag: &[u8]) -> Place {
    Place::whole_world(Id::of(TEST_PURPOSE, &[tag]))
}

fn facet_inside(parent: Place, tag: &[u8]) -> Place {
    Place {
        facet: Axis::One(Id::of(TEST_PURPOSE, &[tag])),
        ..parent
    }
}

#[derive(Deserialize)]
struct ShownGrants {
    grants: Vec<(GrantEntry, GrantState)>,
    #[serde(default)]
    ends: Vec<GrantEndEntry>,
}

#[derive(Deserialize)]
struct GrantEntry {
    id: GrantId,
    holder: Holder,
    role: Option<Name>,
    powers: BTreeSet<Name>,
    reach: Reach,
}

#[derive(Deserialize, PartialEq, Eq, Debug)]
enum GrantState {
    None,
    Standing,
    Ended,
}

#[derive(Deserialize)]
struct GrantEndEntry {
    grant: GrantId,
    cause: String,
    ended_at: Option<Moment>,
    ended_by: Option<PersonId>,
}

struct Lab {
    machine: Machine,
    host: Child,
    owner_door: PathBuf,
    seats_door: PathBuf,
    kit_file: PathBuf,
    vault_id: Id,
    vault_hex: String,
    machine_hex: String,
    owner_person: PersonId,
    p: Place,
    sub_p: Place,
    t: Place,
    q: Place,
}

impl Drop for Lab {
    fn drop(&mut self) {
        let _ = door::ask(&self.owner_door, "stop", &json!({}));
        let _ = self.host.kill();
        let _ = self.host.wait();
    }
}

struct ResidentFixture {
    definition: Id,
    version: u32,
    person: PersonId,
    key: OwnKey,
    reference: resident::Reference,
}

impl Lab {
    fn start() -> Self {
        let program = std::env::var_os("M1_PROGRAM")
            .map(PathBuf::from)
            .unwrap_or_else(|| env!("CARGO_BIN_EXE_oneiron").into());
        let machine = Machine::new();
        let kit_file = machine.folder().join("recovery.kit");
        let made = output_of(
            Command::new(&program)
                .arg("make")
                .arg(machine.data())
                .arg(machine.keys())
                .args(["--first-person", "Ann"])
                .arg("--recovery-kit")
                .arg(&kit_file),
        );
        assert!(made.status.success(), "{made:?}");

        let owner_door = door::door_in(&machine.keys());
        let seats_door = machine.folder().join("seats.door");
        let host = Command::new(&program)
            .arg("run")
            .arg(machine.data())
            .arg(machine.keys())
            .arg("--seats")
            .arg(&seats_door)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();

        let at = Instant::now();
        let mut lab = Lab {
            machine,
            host,
            owner_door,
            seats_door,
            kit_file,
            vault_id: Id::of(TEST_PURPOSE, &[b"placeholder"]),
            vault_hex: String::new(),
            machine_hex: String::new(),
            owner_person: PersonId(Id::of(TEST_PURPOSE, &[b"placeholder"])),
            p: world(b"P"),
            sub_p: facet_inside(world(b"P"), b"sub-facet"),
            t: world(b"T"),
            q: world(b"Q"),
        };
        while UnixStream::connect(&lab.owner_door).is_err()
            || UnixStream::connect(&lab.seats_door).is_err()
        {
            assert!(lab.host.try_wait().unwrap().is_none());
            assert!(at.elapsed() < Duration::from_secs(30));
            thread::sleep(Duration::from_millis(20));
        }
        for pack in ["agentdef", "notes"] {
            let installed = output_of(
                Command::new(&program)
                    .args(["install", pack])
                    .env(door::DOOR_VAR, &lab.owner_door),
            );
            assert!(installed.status.success(), "{pack}: {installed:?}");
        }
        let status = door::ask(&lab.owner_door, "status", &json!({})).unwrap();
        let vault_hex = status["result"]["vault"].as_str().unwrap().to_string();
        let vault_bytes = hex::decode_vec_any_case(&vault_hex).unwrap();
        lab.vault_id = Id::from_stored(&vault_bytes).unwrap();
        lab.vault_hex = vault_hex;
        lab.machine_hex = status["result"]["machine"].as_str().unwrap().to_string();
        lab.owner_person =
            serde_json::from_value(status["result"]["first_person"].clone()).unwrap();
        lab.seed_notes();
        lab
    }

    fn seed_notes(&self) {
        self.owner_json(
            "notes.kind.register",
            json!({
                "kind": "plan",
                "name": "Plan",
                "level": "vault",
                "extraction": "allowed",
                "retention": "durable",
                "archive_after_days": null
            }),
            self.p,
        );
        self.create_note(self.p, "P note", "marker_p visible at P");
        self.create_note(self.t, "T note", "marker_t visible at T");
        self.create_note(self.q, "Q secret", "marker_q forbidden secret");
    }

    fn create_note(&self, place: Place, title: &str, text: &str) {
        self.owner_json(
            "notes.create",
            json!({
                "kind": "plan",
                "title": title,
                "text": text,
                "tags": [],
                "about": [],
                "source": "UserStated",
                "written_from": [],
                "origin": null,
                "overrides": {
                    "extraction": null,
                    "level": null,
                    "retention": null,
                    "archive_after_days": null
                }
            }),
            place,
        );
    }

    fn owner_raw_reply<A: Serialize>(&self, verb: &str, args: &A, place: Place) -> Value {
        let bytes = postcard::to_allocvec(args).unwrap();
        let params = json!({
            "verb": verb,
            "args_raw": hex::encode(&bytes),
            "place": place,
        });
        door::ask(&self.owner_door, "call", &params).unwrap()
    }

    fn owner_json_reply(&self, verb: &str, args: Value, place: Place) -> Value {
        let params = json!({"verb": verb, "args": args, "place": place});
        door::ask(&self.owner_door, "call", &params).unwrap()
    }

    fn owner_json(&self, verb: &str, args: Value, place: Place) -> Value {
        let reply =
            self.confirm_if_held(json!({"verb": verb, "args": args, "place": place}), place);
        assert_eq!(reply["result"]["answer"], "done", "{verb}: {reply}");
        reply["result"]["output"].clone()
    }

    fn owner_raw<A: Serialize, O: for<'de> Deserialize<'de>>(
        &self,
        verb: &str,
        args: &A,
        place: Place,
    ) -> O {
        let bytes = postcard::to_allocvec(args).unwrap();
        let reply = self.confirm_if_held(
            json!({"verb": verb, "args_raw": hex::encode(&bytes), "place": place}),
            place,
        );
        assert_eq!(reply["result"]["answer"], "done", "{verb}: {reply}");
        decode_output(&reply)
    }

    fn confirm_if_held(&self, mut params: Value, place: Place) -> Value {
        let call_name = door::fresh_name();
        params["call"] = Value::String(call_name);
        let mut reply = door::ask(&self.owner_door, "call", &params).unwrap();
        if reply["result"]["answer"] == "held" {
            let asks = self.owner_json_reply("checkin.open_asks", Value::Null, place);
            let ask = asks["result"]["output"].as_array().unwrap().last().unwrap();
            let ans = self.owner_json_reply(
                "checkin.answer",
                json!({
                    "ask": ask["ask"],
                    "effect": ask["effect"],
                    "reply": "ApproveOnce",
                    "proof": "ConfirmByHand"
                }),
                place,
            );
            assert_eq!(ans["result"]["answer"], "done", "confirm: {ans}");
            let start = Instant::now();
            while reply["result"]["answer"] == "held" {
                assert!(start.elapsed() < Duration::from_secs(10));
                thread::sleep(Duration::from_millis(20));
                reply = door::ask(&self.owner_door, "call", &params).unwrap();
            }
        }
        reply
    }

    fn seat_call(&self, key: &OwnKey, verb: &str, args: Value, place: Place) -> Value {
        let params = json!({"verb": verb, "args": args, "place": place});
        let (reply, signed) = door::call_as(&self.seats_door, key, &params.to_string()).unwrap();
        assert_eq!(signed, 0, "{verb} unexpectedly signed acts");
        reply
    }

    fn grants_shown(&self) -> ShownGrants {
        let out = self.owner_json("grant.show", Value::Null, self.p);
        serde_json::from_value(out).unwrap()
    }

    fn standing_grants_of(&self, person: PersonId) -> Vec<GrantEntry> {
        let holder = Holder::person(person);
        self.grants_shown()
            .grants
            .into_iter()
            .filter(|(g, s)| g.holder == holder && *s == GrantState::Standing)
            .map(|(g, _)| g)
            .collect()
    }

    fn save_definition(&self, fields: Definition, place: Place) -> Saved {
        let args = SaveArgs {
            definition: None,
            after: None,
            fields,
        };
        self.owner_raw(adef_verbs::SAVE.as_str(), &args, place)
    }

    fn admit_once(&self, definition: Id, version: u32, place: Place) -> Result<Admitted, String> {
        let args = AdmitArgs {
            definition,
            version,
        };
        let admitted: Admitted = self.owner_raw(adef_verbs::ADMIT.as_str(), &args, place);
        check_not_stopped(&admitted)?;
        Ok(admitted)
    }

    fn take_back_and_prove_end(&self, person: PersonId, expected_grant: GrantId) {
        self.owner_json("grant.take_back", json!({"grant": expected_grant}), self.p);
        let shown = self.grants_shown();
        let holder = Holder::person(person);
        assert!(
            shown
                .grants
                .iter()
                .all(|(g, s)| g.holder != holder || *s != GrantState::Standing),
            "no grant may remain standing after taking back the broad admission give"
        );
        assert!(
            shown
                .grants
                .iter()
                .any(|(g, s)| g.id == expected_grant && *s == GrantState::Ended),
            "broad admission give must appear ended in grant.show"
        );
        let end = shown
            .ends
            .iter()
            .find(|e| e.grant == expected_grant)
            .expect("grant.show must record end details for the taken-back admission give");
        assert_eq!(end.cause, "TakenBack");
        assert!(end.ended_at.is_some(), "ended_at must be recorded");
        assert_eq!(
            end.ended_by,
            Some(self.owner_person),
            "ended_by must prove the Owner ended it"
        );
    }

    fn narrow_admission_give(
        &self,
        person: PersonId,
        bound: &BTreeSet<Name>,
        grants: &[(Reach, BTreeSet<Name>)],
    ) -> Result<(), String> {
        let standing = self.standing_grants_of(person);
        let [broad] = standing.as_slice() else {
            return Err(format!(
                "expected 1 broad admission grant, got {}",
                standing.len()
            ));
        };
        if broad.reach != Reach::Vault || broad.role.is_some() || &broad.powers != bound {
            return Err("admission grant did not match expected vault-wide shape".into());
        }
        // Always take back the wide give and prove its end before checking or reissuing.
        self.take_back_and_prove_end(person, broad.id);

        for (reach, subset) in grants {
            if *reach == Reach::Vault {
                return Err("narrowing refuses vault-wide reach".into());
            }
            if subset.is_empty() || !subset.is_subset(bound) {
                return Err("narrowing refuses powers outside the admitted bound".into());
            }
        }
        for (reach, subset) in grants {
            let give = Give::new(
                Holder::person(person),
                None,
                subset.clone(),
                *reach,
                GrantKind::Ordinary,
            );
            let _: () = self.owner_raw("grant.give", &give, self.p);
        }
        Ok(())
    }

    fn name_machine_for(&self, person: PersonId) {
        self.owner_json(
            "machine.name_agent",
            json!({
                "agent": person,
                "machine": self.machine_hex,
                "moved_from": null
            }),
            self.p,
        );
    }

    fn enrol_sole_key(&self, folder_name: &str, person: PersonId) -> OwnKey {
        let folder = self.machine.folder().join(folder_name);
        let key = OwnKey::make(&folder).unwrap();
        let vault_opt = serde_json::from_value(Value::String(self.vault_hex.clone())).unwrap();
        let args = key.enrol_args(Some(vault_opt), person);
        let _: () = self.owner_raw("people.enrol_key", &args, self.p);
        OwnKey::open(&folder).unwrap()
    }

    fn provision_resident(
        &self,
        tag: &str,
        fields: Definition,
        place: Place,
        grants: &[(Reach, BTreeSet<Name>)],
    ) -> ResidentFixture {
        let max_powers: BTreeSet<Name> = fields.bound.verbs.iter().cloned().collect();
        let saved = self.save_definition(fields, place);
        let admitted = self
            .admit_once(saved.made.definition, saved.made.version, place)
            .unwrap();
        let person = PersonId(admitted.agent);
        self.narrow_admission_give(person, &max_powers, grants)
            .unwrap();
        self.name_machine_for(person);
        let key = self.enrol_sole_key(tag, person);
        let reference = resident::Reference {
            vault: self.vault_id,
            place,
            person,
            definition: saved.made.definition,
            version: saved.made.version,
            digest: admitted.digest,
            max_powers,
        };
        ResidentFixture {
            definition: saved.made.definition,
            version: saved.made.version,
            person,
            key,
            reference,
        }
    }
}

fn check_not_stopped(admitted: &Admitted) -> Result<(), String> {
    if let Some(word) = &admitted.definition_stopped {
        return Err(format!("admission returned definition_stopped: {word}"));
    }
    Ok(())
}

fn decode_output<T: for<'de> Deserialize<'de>>(reply: &Value) -> T {
    let hex_str = reply["result"]["output_raw"].as_str().unwrap();
    let bytes = hex::decode_vec_any_case(hex_str).unwrap();
    postcard::from_bytes(&bytes).unwrap()
}

fn full_powers() -> BTreeSet<Name> {
    [
        powers::READ,
        adef_powers::SEAT_OF,
        adef_powers::READ,
        NOTES_FIND,
        NOTES_CREATE,
    ]
    .into_iter()
    .collect()
}

fn t_powers() -> BTreeSet<Name> {
    [powers::READ, NOTES_FIND].into_iter().collect()
}

fn resident_definition(name: &str) -> Definition {
    Definition {
        name: name.into(),
        description: "resident proved by native harness".into(),
        instructions: INSTRUCTIONS.into(),
        skills: Vec::new(),
        connectors: Vec::new(),
        models: vec!["model-b".into(), "model-a".into()],
        voice: None,
        persona_hole: None,
        seat: Some(DEFAULT_SEAT),
        bound: Bound {
            verbs: full_powers().into_iter().collect(),
            places: Vec::new(),
            propose_only: false,
        },
        dials: Vec::new(),
    }
}

fn default_grants(lab: &Lab) -> Vec<(Reach, BTreeSet<Name>)> {
    vec![
        (Reach::At(lab.p), full_powers()),
        (Reach::At(lab.t), t_powers()),
    ]
}

fn verify_reads_and_q_denial(lab: &Lab, b: &ResidentFixture) {
    let find = |words: &str| json!({"words": words, "kind": null, "count": null});

    let p_hits = lab.seat_call(&b.key, "notes.find", find("marker_p"), lab.p);
    assert_eq!(p_hits["result"]["answer"], "done", "{p_hits}");
    assert_eq!(p_hits["result"]["output"].as_array().unwrap().len(), 1);

    let p_no_q = lab.seat_call(&b.key, "notes.find", find("marker_q"), lab.p);
    assert_eq!(p_no_q["result"]["answer"], "done", "{p_no_q}");
    assert!(p_no_q["result"]["output"].as_array().unwrap().is_empty());

    let t_hits = lab.seat_call(&b.key, "notes.find", find("marker_t"), lab.t);
    assert_eq!(t_hits["result"]["answer"], "done", "{t_hits}");
    assert_eq!(t_hits["result"]["output"].as_array().unwrap().len(), 1);

    // T only holds {memory.read, notes.find}: notes.create at T must be refused.
    let t_write = lab.seat_call(
        &b.key,
        "notes.create",
        json!({
            "kind": "plan",
            "title": "blocked",
            "text": "no create at T",
            "tags": [],
            "about": [],
            "source": "Generated",
            "written_from": [],
            "origin": null,
            "overrides": {
                "extraction": null,
                "level": null,
                "retention": null,
                "archive_after_days": null
            }
        }),
        lab.t,
    );
    assert!(
        t_write.get("error").is_some(),
        "T create should be denied: {t_write}"
    );

    // Q denial across reads: people.read_own, notes.find, agentdef.seat_of, grant.show, vault.read.
    for (verb, args) in [
        ("people.read_own", Value::Null),
        ("notes.find", find("marker_q")),
        ("agentdef.seat_of", json!({"agent": b.person.0})),
        ("grant.show", Value::Null),
        ("vault.read", Value::Null),
    ] {
        let denied = lab.seat_call(&b.key, verb, args, lab.q);
        assert!(
            denied.get("error").is_some(),
            "{verb} at Q must be denied: {denied}"
        );
    }
}

fn verify_foreign_person_denied(lab: &Lab, b: &ResidentFixture) {
    // Invite a foreign agent with the EXACT SAME display label as the made resident.
    let invite = people::InviteArgs {
        kind: PersonKind::Agent,
        label: "Cedar resident".into(),
        lasts: 86_400_000,
        by_link: false,
        asks_account: false,
    };
    let invited: people::Invited = lab.owner_raw(people::INVITE.as_str(), &invite, lab.p);
    let foreign = invited.person;
    let accept = people::InvitationArgs {
        invitation: invited.invitation,
    };
    let _: PersonId = lab.owner_raw(people::ACCEPT.as_str(), &accept, lab.p);
    for (reach, subset) in default_grants(lab) {
        let give = Give::new(
            Holder::person(foreign),
            None,
            subset,
            reach,
            GrantKind::Ordinary,
        );
        let _: () = lab.owner_raw("grant.give", &give, lab.p);
    }
    lab.name_machine_for(foreign);
    let foreign_key = lab.enrol_sole_key("foreign-agent", foreign);

    // Foreign key against B's reference: denied.
    assert!(resident::prove(&lab.seats_door, &foreign_key, &b.reference).is_err());

    // Foreign key even if reference points at the invited person with same label: denied.
    let forged = resident::Reference {
        person: foreign,
        ..b.reference.clone()
    };
    assert!(resident::prove(&lab.seats_door, &foreign_key, &forged).is_err());

    // Unenrolled stranger key: denied.
    let stranger = OwnKey::make(&lab.machine.folder().join("stranger")).unwrap();
    assert!(resident::prove(&lab.seats_door, &stranger, &b.reference).is_err());

    // Owner's own key: denied.
    let owner_key = lab.enrol_sole_key("owner-seat", lab.owner_person);
    assert!(resident::prove(&lab.seats_door, &owner_key, &b.reference).is_err());

    // Another made resident with the exact same display name: denied against B's reference.
    let other = lab.provision_resident(
        "other-made-resident",
        resident_definition("Cedar resident"),
        lab.p,
        &default_grants(lab),
    );
    assert!(resident::prove(&lab.seats_door, &other.key, &b.reference).is_err());
    assert!(resident::prove(&lab.seats_door, &b.key, &other.reference).is_err());
}

fn verify_tightening_and_readmit_v2(lab: &Lab, b: &ResidentFixture) {
    let mut tightened_fields = resident_definition("Cedar resident");
    tightened_fields.bound.verbs.retain(|v| v != &NOTES_CREATE);
    let v2: Saved = lab.owner_raw(
        adef_verbs::SAVE.as_str(),
        &SaveArgs {
            definition: Some(b.definition),
            after: Some(b.version),
            fields: tightened_fields.clone(),
        },
        lab.p,
    );
    assert!(v2.tightened && v2.on && v2.made.version == 2);
    // Live check at use must reject stale v1 after tightening.
    assert!(resident::prove(&lab.seats_door, &b.key, &b.reference).is_err());

    // No automatic upgrade to v2 either.
    let v2_digest = ContentHash::of(&postcard::to_allocvec(&tightened_fields).unwrap());
    let upgraded = resident::Reference {
        version: 2,
        digest: v2_digest,
        ..b.reference.clone()
    };
    assert!(resident::prove(&lab.seats_door, &b.key, &upgraded).is_err());

    // Explicitly admitting v2 makes a new resident B2 that proves for v2, while stale B stays denied.
    let v2_powers: BTreeSet<Name> = tightened_fields.bound.verbs.iter().cloned().collect();
    let admitted = lab.admit_once(b.definition, 2, lab.p).unwrap();
    let b2_person = PersonId(admitted.agent);
    assert_ne!(b2_person, b.person);
    lab.narrow_admission_give(
        b2_person,
        &v2_powers,
        &[(Reach::At(lab.p), v2_powers.clone())],
    )
    .unwrap();
    lab.name_machine_for(b2_person);
    let b2_key = lab.enrol_sole_key("resident-b-v2", b2_person);
    let b2_ref = resident::Reference {
        vault: lab.vault_id,
        place: lab.p,
        person: b2_person,
        definition: b.definition,
        version: 2,
        digest: admitted.digest,
        max_powers: v2_powers,
    };
    assert!(resident::prove(&lab.seats_door, &b2_key, &b2_ref).is_ok());
    assert!(resident::prove(&lab.seats_door, &b.key, &b.reference).is_err());
    assert!(resident::prove(&lab.seats_door, &b.key, &b2_ref).is_err());
}

fn verify_switch_off_retire_put_out_and_key_removal(lab: &Lab) {
    let r = lab.provision_resident(
        "resident-lifecycle",
        resident_definition("Lifecycle resident"),
        lab.p,
        &default_grants(lab),
    );
    assert!(resident::prove(&lab.seats_door, &r.key, &r.reference).is_ok());

    let sw = SwitchArgs {
        definition: r.definition,
    };
    let _: Switched = lab.owner_raw(adef_verbs::SET_OFF.as_str(), &sw, lab.p);
    assert!(resident::prove(&lab.seats_door, &r.key, &r.reference).is_err());

    // Switching back on restores clearance on the next live check.
    let _: Switched = lab.owner_raw(adef_verbs::SET_ON.as_str(), &sw, lab.p);
    assert!(resident::prove(&lab.seats_door, &r.key, &r.reference).is_ok());

    // Retiring permanently revokes clearance.
    let _: Switched = lab.owner_raw(adef_verbs::RETIRE.as_str(), &sw, lab.p);
    assert!(resident::prove(&lab.seats_door, &r.key, &r.reference).is_err());

    // Removing the sole key immediately revokes clearance.
    let rk = lab.provision_resident(
        "resident-key-remove",
        resident_definition("Key removal resident"),
        lab.p,
        &default_grants(lab),
    );
    assert!(resident::prove(&lab.seats_door, &rk.key, &rk.reference).is_ok());
    let remove = people::RemoveKeyArgs {
        person: rk.person,
        key: rk.key.public(),
    };
    let _: () = lab.owner_raw(people::REMOVE_KEY.as_str(), &remove, lab.p);
    assert!(resident::prove(&lab.seats_door, &rk.key, &rk.reference).is_err());

    // Putting resident out immediately revokes clearance.
    let po = lab.provision_resident(
        "resident-put-out",
        resident_definition("Put out resident"),
        lab.p,
        &default_grants(lab),
    );
    assert!(resident::prove(&lab.seats_door, &po.key, &po.reference).is_ok());
    lab.owner_json(
        "people.put_out",
        json!({"person": po.person, "how": "Remove"}),
        lab.p,
    );
    assert!(resident::prove(&lab.seats_door, &po.key, &po.reference).is_err());
}

fn verify_impossible_narrowing_never_keeps_wide_give(lab: &Lab) {
    let fields = resident_definition("Narrow-fail resident");
    let bound: BTreeSet<Name> = fields.bound.verbs.iter().cloned().collect();
    let saved = lab.save_definition(fields, lab.p);
    let admitted = lab
        .admit_once(saved.made.definition, saved.made.version, lab.p)
        .unwrap();
    let person = PersonId(admitted.agent);

    let impossible = vec![(
        Reach::At(lab.p),
        [powers::READ, Name::new("notes.delete")]
            .into_iter()
            .collect(),
    )];
    let err = lab
        .narrow_admission_give(person, &bound, &impossible)
        .unwrap_err();
    assert!(err.contains("outside"), "{err}");
    assert!(
        lab.standing_grants_of(person).is_empty(),
        "failed narrowing must never keep the wide give"
    );
}

#[test]
fn native_resident() {
    // Reject definition_stopped on admission output.
    let stopped = Admitted {
        agent: Id::of(TEST_PURPOSE, &[b"stopped"]),
        from: VersionRef {
            definition: Id::of(TEST_PURPOSE, &[b"def"]),
            version: 1,
        },
        digest: ContentHash::of(b"stopped"),
        definition_stopped: Some(words::OFF),
    };
    assert!(check_not_stopped(&stopped).is_err());

    let lab = Lab::start();

    // Admitting an off definition is refused by the pack with agentdef.off.
    let off_saved = lab.save_definition(resident_definition("Off resident"), lab.p);
    let _: Switched = lab.owner_raw(
        adef_verbs::SET_OFF.as_str(),
        &SwitchArgs {
            definition: off_saved.made.definition,
        },
        lab.p,
    );
    let off_admit = lab.owner_raw_reply(
        adef_verbs::ADMIT.as_str(),
        &AdmitArgs {
            definition: off_saved.made.definition,
            version: 1,
        },
        lab.p,
    );
    assert_eq!(
        off_admit
            .pointer("/error/data/word")
            .and_then(Value::as_str),
        Some(words::OFF.as_str())
    );

    let b = lab.provision_resident(
        "resident-b",
        resident_definition("Cedar resident"),
        lab.p,
        &default_grants(&lab),
    );

    // Admit once: a second admit of the same version is refused.
    let second = lab.owner_raw_reply(
        adef_verbs::ADMIT.as_str(),
        &AdmitArgs {
            definition: b.definition,
            version: b.version,
        },
        lab.p,
    );
    assert_eq!(
        second.pointer("/error/data/word").and_then(Value::as_str),
        Some("pack.agent_admitted_already")
    );

    // Verify standing grants are strictly P/T power subsets with no role or vault reach.
    let standing = lab.standing_grants_of(b.person);
    assert_eq!(standing.len(), 2);
    assert!(standing.iter().all(|g| {
        g.role.is_none() && g.reach != Reach::Vault && g.powers.is_subset(&full_powers())
    }));

    // Prove B over B's proved reads at the seats' side of the door.
    let proved = resident::prove(&lab.seats_door, &b.key, &b.reference)
        .expect("made resident should prove cleanly");
    assert_eq!(proved.person, b.person);
    assert_eq!(proved.instructions, INSTRUCTIONS);
    assert_eq!(
        proved.models,
        vec!["model-b".to_string(), "model-a".to_string()]
    );

    verify_reads_and_q_denial(&lab, &b);
    verify_foreign_person_denied(&lab, &b);
    verify_tightening_and_readmit_v2(&lab, &b);
    verify_switch_off_retire_put_out_and_key_removal(&lab);
    verify_impossible_narrowing_never_keeps_wide_give(&lab);
}

type TamperFn = Box<dyn Fn(&Value, &mut Value) + Send + Sync>;

struct TamperProxy {
    path: PathBuf,
    stop: Arc<AtomicBool>,
    tamper: Arc<Mutex<Option<TamperFn>>>,
    sign_attempts: Arc<AtomicUsize>,
    status_calls: Arc<AtomicUsize>,
    thread: Option<JoinHandle<()>>,
}

impl TamperProxy {
    fn start(upstream: PathBuf, path: PathBuf) -> Self {
        let listener = UnixListener::bind(&path).unwrap();
        let stop = Arc::new(AtomicBool::new(false));
        let tamper: Arc<Mutex<Option<TamperFn>>> = Arc::new(Mutex::new(None));
        let sign_attempts = Arc::new(AtomicUsize::new(0));
        let status_calls = Arc::new(AtomicUsize::new(0));
        let (stop_t, tamper_t, signs_t, status_t) = (
            stop.clone(),
            tamper.clone(),
            sign_attempts.clone(),
            status_calls.clone(),
        );
        let thread = thread::spawn(move || {
            for conn in listener.incoming() {
                if stop_t.load(Ordering::SeqCst) {
                    break;
                }
                let Ok(mut client) = conn else { continue };
                let mut line = String::new();
                if BufReader::new(client.try_clone().unwrap())
                    .read_line(&mut line)
                    .is_err()
                    || line.is_empty()
                {
                    continue;
                }
                let req: Value = serde_json::from_str(&line).unwrap_or(Value::Null);
                match req.get("method").and_then(Value::as_str) {
                    Some("acts_to_sign" | "hand_signed_acts") => {
                        signs_t.fetch_add(1, Ordering::SeqCst);
                    }
                    Some("status") => {
                        status_t.fetch_add(1, Ordering::SeqCst);
                    }
                    _ => {}
                }
                let Ok(mut up) = UnixStream::connect(&upstream) else {
                    continue;
                };
                if up.write_all(line.as_bytes()).is_err() || up.flush().is_err() {
                    continue;
                }
                let mut reply_line = String::new();
                if BufReader::new(up).read_line(&mut reply_line).is_err() || reply_line.is_empty() {
                    continue;
                }
                if let Ok(mut reply) = serde_json::from_str::<Value>(&reply_line) {
                    if let Some(f) = tamper_t.lock().unwrap().as_ref() {
                        f(&req, &mut reply);
                    }
                    let _ = writeln!(client, "{reply}");
                    let _ = client.flush();
                }
            }
        });
        Self {
            path,
            stop,
            tamper,
            sign_attempts,
            status_calls,
            thread: Some(thread),
        }
    }

    fn set_tamper<F: Fn(&Value, &mut Value) + Send + Sync + 'static>(&self, f: F) {
        *self.tamper.lock().unwrap() = Some(Box::new(f));
    }

    fn clear_tamper(&self) {
        *self.tamper.lock().unwrap() = None;
    }

    fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for TamperProxy {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        let _ = UnixStream::connect(&self.path);
        if let Some(handle) = self.thread.take() {
            let _ = handle.join();
        }
    }
}

fn call_verb(req: &Value) -> Option<&str> {
    (req.get("method").and_then(Value::as_str) == Some("call"))
        .then(|| req.pointer("/params/verb").and_then(Value::as_str))
        .flatten()
}

fn rewrite_raw<T: Serialize + for<'de> Deserialize<'de>>(
    reply: &mut Value,
    edit: impl FnOnce(&mut T),
) {
    let raw_hex = reply["result"]["output_raw"].as_str().unwrap();
    let bytes = hex::decode_vec_any_case(raw_hex).unwrap();
    let mut val: T = postcard::from_bytes(&bytes).unwrap();
    edit(&mut val);
    reply["result"]["output_raw"] =
        Value::String(hex::encode(&postcard::to_allocvec(&val).unwrap()));
}

#[test]
fn rejects_forged_and_tampered_door_proofs() {
    let lab = Lab::start();
    let b = lab.provision_resident(
        "resident-proxy",
        resident_definition("Proxy resident"),
        lab.p,
        &default_grants(&lab),
    );
    let proxy = TamperProxy::start(
        lab.seats_door.clone(),
        lab.machine.folder().join("tamper.door"),
    );

    // Baseline untampered proxy proves cleanly using only proved reads (no unproved status RPC).
    assert!(resident::prove(proxy.path(), &b.key, &b.reference).is_ok());
    assert_eq!(
        proxy.status_calls.load(Ordering::SeqCst),
        0,
        "resident::prove must rely on proved reads, not unproved status RPC"
    );

    let other_id = Id::of(TEST_PURPOSE, &[b"forged-id"]);
    let stale_call = CallId::of(&[b"stale-call-name"]);
    let owner_holder = Holder::person(lab.owner_person);
    let place_t = lab.t;

    let cases: Vec<(&str, TamperFn)> = vec![
        (
            "vault.read wrong vault",
            Box::new(move |req, reply| {
                if call_verb(req) == Some("vault.read") {
                    rewrite_raw::<VaultSeen>(reply, |v| {
                        v.vault = Some(serde_json::from_value(json!(other_id.to_hex())).unwrap());
                    });
                }
            }),
        ),
        (
            "vault.read rooted=false",
            Box::new(|req, reply| {
                if call_verb(req) == Some("vault.read") {
                    rewrite_raw::<VaultSeen>(reply, |v| v.rooted = false);
                }
            }),
        ),
        (
            "receipt proved by sign-in machine word",
            Box::new(|req, reply| {
                if call_verb(req) == Some("people.read_own") {
                    reply["result"]["receipt"]["proved"] = json!("proved by the machine's word");
                }
            }),
        ),
        (
            "receipt proved by kit",
            Box::new(|req, reply| {
                if call_verb(req) == Some("people.read_own") {
                    reply["result"]["receipt"]["proved"] = json!("proved by their kit");
                }
            }),
        ),
        (
            "receipt missing proved",
            Box::new(|req, reply| {
                if call_verb(req) == Some("people.read_own") {
                    reply["result"]["receipt"]["proved"] = Value::Null;
                }
            }),
        ),
        (
            "replayed stale receipt call id",
            Box::new(move |req, reply| {
                if call_verb(req) == Some("people.read_own") {
                    reply["result"]["receipt"]["call"] = serde_json::to_value(stale_call).unwrap();
                }
            }),
        ),
        (
            "receipt end != Applied",
            Box::new(|req, reply| {
                if call_verb(req) == Some("people.read_own") {
                    reply["result"]["receipt"]["end"] = json!("Refused");
                }
            }),
        ),
        (
            "receipt changed non-empty",
            Box::new(|req, reply| {
                if call_verb(req) == Some("people.read_own") {
                    reply["result"]["receipt"]["changed"] =
                        json!([{"table": "notes.note", "key": [1, 2, 3]}]);
                }
            }),
        ),
        (
            "receipt outer nested call",
            Box::new(move |req, reply| {
                if call_verb(req) == Some("people.read_own") {
                    reply["result"]["receipt"]["outer"] = serde_json::to_value(stale_call).unwrap();
                }
            }),
        ),
        (
            "receipt machine mismatch across reads",
            Box::new(move |req, reply| {
                if call_verb(req) == Some("people.read_own") {
                    reply["result"]["receipt"]["machine"] = serde_json::to_value(other_id).unwrap();
                }
            }),
        ),
        (
            "receipt under empty",
            Box::new(|req, reply| {
                if call_verb(req) == Some("people.read_own") {
                    reply["result"]["receipt"]["under"] = json!([]);
                }
            }),
        ),
        (
            "receipt under unknown grant id",
            Box::new(move |req, reply| {
                if call_verb(req) == Some("agentdef.seat_of") {
                    reply["result"]["receipt"]["under"] =
                        json!([serde_json::to_value(other_id).unwrap()]);
                }
            }),
        ),
        (
            "receipt for_whom spoofed to owner",
            Box::new(move |req, reply| {
                if call_verb(req) == Some("people.read_own") {
                    reply["result"]["receipt"]["for_whom"] =
                        serde_json::to_value(owner_holder).unwrap();
                }
            }),
        ),
        (
            "receipt place spoofed to T",
            Box::new(move |req, reply| {
                if call_verb(req) == Some("people.read_own") {
                    reply["result"]["receipt"]["place"] = serde_json::to_value(place_t).unwrap();
                }
            }),
        ),
        (
            "call answer held instead of done",
            Box::new(|req, reply| {
                if call_verb(req) == Some("agentdef.get") {
                    reply["result"]["answer"] = json!("held");
                }
            }),
        ),
        (
            "agentdef.get version_id tampered",
            Box::new(move |req, reply| {
                if call_verb(req) == Some("agentdef.get") {
                    rewrite_raw::<DefinitionSeen>(reply, |seen| seen.version_id = other_id);
                }
            }),
        ),
        (
            "agentdef.made_from made_as tampered to Run",
            Box::new(|req, reply| {
                if call_verb(req) == Some("agentdef.made_from") {
                    rewrite_raw::<Vec<MadeSeen>>(reply, |entries| {
                        for m in entries {
                            m.made_as = MadeAs::Run;
                        }
                    });
                }
            }),
        ),
        (
            "grant.show raw has vault reach even if JSON output looks clean",
            Box::new(|req, reply| {
                if call_verb(req) == Some("grant.show") {
                    rewrite_raw::<Shown>(reply, |shown| {
                        for (g, _) in &mut shown.grants {
                            g.reach = Reach::Vault;
                        }
                    });
                }
            }),
        ),
        (
            "trailing bytes appended to output_raw",
            Box::new(|req, reply| {
                if call_verb(req) == Some("people.read_own") {
                    let s = reply["result"]["output_raw"].as_str().unwrap().to_string();
                    reply["result"]["output_raw"] = Value::String(format!("{s}00"));
                }
            }),
        ),
        (
            "hostile gate.sign_this_first never triggers signing",
            Box::new(|req, reply| {
                if call_verb(req) == Some("people.read_own") {
                    *reply = json!({
                        "jsonrpc": "2.0",
                        "id": 1,
                        "error": {
                            "code": 1,
                            "message": "sign this first",
                            "data": {"word": "gate.sign_this_first"}
                        }
                    });
                }
            }),
        ),
    ];

    for (name, tamper) in cases {
        proxy.set_tamper(tamper);
        let res = resident::prove(proxy.path(), &b.key, &b.reference);
        assert!(res.is_err(), "tampered case must be rejected: {name}");
    }
    assert_eq!(
        proxy.sign_attempts.load(Ordering::SeqCst),
        0,
        "proved reads must never attempt to sign acts"
    );

    proxy.clear_tamper();
    assert!(resident::prove(proxy.path(), &b.key, &b.reference).is_ok());
}
