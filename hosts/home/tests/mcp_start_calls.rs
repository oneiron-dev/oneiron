//! Fresh-vault end-to-end tests for MCP bare verb-input arguments (`tools/call`)
//! matching the exact call lines printed by `hook start` and `start_map`.

use core_gate::core_body::part_b::people;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::decls::grant::{Holder, Reach, roles};
use core_pack_api::decls::people::PersonKind;
use core_pack_api::rows::scope::Place;
use core_pack_api::{Declaration, FormWalker, WorkTry};
use host_home as _;
use host_node::door::{self, OwnKey};
use host_node::forms::{Forms, WalkForms};
use host_node::hook;
use pack_model_wire::Wire;
use proofs_host::{Build, Machine, Vault};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::io::Write;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

const SURFACE_KEYS: [&str; 3] = ["args", "place", "call"];

struct Stop<'a>(&'a Path);
impl Drop for Stop<'_> {
    fn drop(&mut self) {
        let _ = door::ask(self.0, "stop", &json!({}));
    }
}

struct Seat {
    machine: Machine,
    place: Place,
    table_place: Option<Place>,
    folder: PathBuf,
    socket: PathBuf,
    room: Value,
    person: Id,
}

impl Seat {
    fn owner_at(&self, place: Place, verb: &str, args: Value) -> Value {
        let params = json!({"verb": verb, "args": args, "place": place});
        let reply = door::ask(&self.socket, "call", &params).unwrap();
        assert_eq!(reply["result"]["answer"], "done", "{verb}: {reply}");
        reply["result"]["output"].clone()
    }

    fn owner(&self, verb: &str, args: Value) -> Value {
        self.owner_at(self.place, verb, args)
    }

    fn call_at(&self, place: Place, verb: &str, args: Value) -> Value {
        let key = OwnKey::open(&self.folder).unwrap();
        let params = json!({"verb": verb, "args": args, "place": place});
        let (reply, _) = door::call_as(&self.socket, &key, &params.to_string()).unwrap();
        assert_eq!(reply["result"]["answer"], "done", "{verb}: {reply}");
        reply["result"]["output"].clone()
    }

    fn call(&self, verb: &str, args: Value) -> Value {
        self.call_at(self.place, verb, args)
    }

    fn create_note(&self, args: Value) -> String {
        self.machine.later(1);
        self.call("notes.create", args)["note"]
            .as_str()
            .unwrap()
            .to_string()
    }

    fn program(&self) -> Command {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_oneiron"));
        cmd.env(door::DOOR_VAR, &self.socket)
            .env(hook::AS_VAR, &self.folder)
            .env(hook::PLACE_VAR, json!(self.place).to_string())
            .env(hook::ROOM_VAR, self.room.as_str().unwrap())
            .env_remove(hook::SESSION_VAR);
        match self.table_place {
            Some(table) => {
                cmd.env(hook::TABLE_VAR, json!(table).to_string());
            }
            None => {
                cmd.env_remove(hook::TABLE_VAR);
            }
        }
        cmd
    }

    fn hook(&self, args: &[&str], input: Value) -> String {
        let mut child = self
            .program()
            .arg("hook")
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        if !input.is_null() {
            writeln!(child.stdin.take().unwrap(), "{input}").unwrap();
        }
        let result = child.wait_with_output().unwrap();
        assert!(
            result.status.success(),
            "{args:?}: {}",
            String::from_utf8_lossy(&result.stderr)
        );
        String::from_utf8(result.stdout).unwrap()
    }
}

fn note_args(kind: &str, title: &str, text: &str, tags: &[&str]) -> Value {
    json!({
        "kind": kind,
        "title": title,
        "text": text,
        "tags": tags,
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
    })
}

fn with_fresh_vault(with_board: bool, with_table: bool, test: impl FnOnce(&Seat)) {
    let place = Place::whole_world(Id::of(Purpose::new("mcp.start.calls"), &[b"harbor"]));
    let table_place = with_table
        .then(|| Place::whole_world(Id::of(Purpose::new("mcp.start.calls"), &[b"table"])));

    let make_build = || {
        let mut b = Build::default()
            .with_pack(pack_notes::declaration(), pack_notes::body())
            .with_pack(pack_talk::declaration(), pack_talk::body())
            .with_pack(pack_tasks::declaration(), pack_tasks::body());
        if with_board {
            b = b.with_pack(
                pack_context_board::declaration(),
                pack_context_board::body(),
            );
        }
        b
    };

    let mut v = Vault::open(make_build());
    v.install(&pack_notes::declaration());
    v.install(&pack_talk::declaration());
    v.install(&pack_tasks::declaration());
    if with_board {
        v.install(&pack_context_board::declaration());
    }
    v.never_ask_for_reversible_work();

    let invite = people::InviteArgs {
        kind: PersonKind::Human,
        label: "Writer".into(),
        lasts: 86_400_000,
        by_link: false,
        asks_account: false,
    };
    let invited: people::Invited = v.owner(people::INVITE, &invite, place);
    let person = invited.person;
    let accept = people::InvitationArgs {
        invitation: invited.invitation,
    };
    proofs_host::done(
        v.owner_answer(people::ACCEPT, &accept, place),
        &people::ACCEPT,
    );
    v.give(
        Holder::person(person),
        Some(roles::MEMBER),
        &[],
        Reach::At(place),
    );
    if let Some(table) = table_place {
        v.give(
            Holder::person(person),
            Some(roles::MEMBER),
            &[],
            Reach::At(table),
        );
    }

    let folder = v.machine.folder().join("seat");
    let vault = v.host().gate().open_report().unwrap().vault;
    let enrol = OwnKey::make(&folder).unwrap().enrol_args(vault, person);
    let answer = v.owner_answer(people::ENROL_KEY, &enrol, place);
    v.done_or_confirmed(answer, &people::ENROL_KEY);
    v.close();

    let socket = v.machine.folder().join("door");
    let mut seat = Seat {
        machine: v.machine,
        place,
        table_place,
        folder,
        socket,
        room: Value::Null,
        person: person.into(),
    };

    thread::scope(|s| {
        let server = s.spawn(|| {
            let mut opening = seat.machine.opening();
            let b = make_build();
            opening.compiled = b.compiled;
            opening.bodies = b.bodies;
            opening.forms = if with_board {
                vec![
                    pack_notes::forms,
                    pack_talk::forms,
                    pack_tasks::forms,
                    pack_context_board::forms,
                ]
            } else {
                vec![pack_notes::forms, pack_talk::forms, pack_tasks::forms]
            };
            proofs_host::open(opening).serve(&seat.socket).unwrap();
        });
        let at = Instant::now();
        while UnixStream::connect(&seat.socket).is_err() {
            assert!(!server.is_finished() && at.elapsed() < Duration::from_secs(20));
            thread::yield_now();
        }
        let _stop = Stop(&seat.socket);

        for (kind, name, level) in [
            ("plan", "Plan", "vault"),
            ("memory", "Memory", "writer_only"),
        ] {
            seat.owner(
                "notes.kind.register",
                json!({
                    "kind": kind,
                    "name": name,
                    "level": level,
                    "extraction": "allowed",
                    "retention": "durable",
                    "archive_after_days": null
                }),
            );
        }
        seat.room = seat.owner("scope.make_room", Value::Null);
        seat.owner(
            "scope.add_to_room",
            json!({"room": seat.room, "who": person, "history": "Full", "role": null}),
        );
        test(&seat);
    });
}

fn budget_tell_forms(forms: &mut Forms) {
    pack_budget_presets::forms(forms);
    forms.form::<WorkTry>(pack_budget_presets::forms::names::TELL_ARGS);
}

#[test]
fn catalog_verbs_with_surface_key_input_fields() {
    let all_walks: Vec<WalkForms> = vec![
        pack_talk::forms,
        pack_notes::forms,
        pack_recall_ranking::forms,
        pack_memory_consolidation::forms,
        pack_dreamer::forms,
        pack_model_routing::forms,
        pack_model_wire::forms,
        pack_claim_extraction::forms,
        pack_agent_definitions::forms,
        pack_agent_loop::forms,
        pack_tasks::forms,
        pack_program::forms,
        pack_git_bridge::forms,
        pack_code_mode::forms,
        pack_code_workspace::forms,
        pack_context_board::forms,
        pack_lens::forms,
        pack_vault_views::forms,
        pack_artifacts::forms,
        pack_work_planning::forms,
        pack_model_library::forms,
        budget_tell_forms,
        pack_gpu_jobs::forms,
        pack_linux_scope::forms,
        pack_agent_dispatch::forms,
        pack_context_folding::forms,
        pack_keepsake::forms,
    ];
    let forms = Forms::walked(&all_walks);

    let mut verb_inputs: BTreeMap<String, String> = BTreeMap::new();

    // 1. All core verbs from a fresh vault via `pack.list_verbs`.
    with_fresh_vault(false, false, |seat| {
        let listed = seat.owner("pack.list_verbs", Value::Null);
        for v in listed.as_array().unwrap() {
            if let (Some(name), Some(input)) = (v["name"].as_str(), v["input"].as_str()) {
                verb_inputs.insert(name.to_owned(), input.to_owned());
            }
        }
    });

    // 2. All linked pack declarations in `host-home`.
    let declarations: Vec<Declaration> = vec![
        pack_talk::declaration(),
        pack_notes::declaration(),
        pack_recall_ranking::declaration(),
        pack_memory_consolidation::declaration(),
        pack_dreamer::declaration(),
        pack_model_routing::declaration(),
        pack_model_wire::declaration(Wire::Chat),
        pack_model_wire::declaration(Wire::Responses),
        pack_model_wire::declaration(Wire::Messages),
        pack_claim_extraction::declaration(),
        pack_agent_definitions::declaration(),
        pack_agent_loop::declaration_at_the_door(),
        pack_tasks::declaration(),
        pack_program::declaration(),
        pack_git_bridge::declaration(),
        pack_code_mode::declaration(),
        pack_code_history::declaration(),
        pack_code_workspace::declaration(),
        pack_context_board::declaration(),
        pack_lens::declaration(),
        pack_vault_views::declaration(),
        pack_artifacts::declaration(),
        pack_work_planning::declaration(),
        pack_model_library::declaration(),
        pack_budget_presets::declaration(),
        pack_gpu_jobs::declaration(),
        pack_linux_scope::declaration(),
        pack_agent_dispatch::declaration(),
        pack_context_folding::declaration(),
        pack_keepsake::declaration(),
    ];
    for decl in declarations {
        for v in decl.verbs {
            verb_inputs.insert(v.name.to_string(), v.input.to_string());
        }
    }

    let mut colliding: BTreeMap<String, Vec<&'static str>> = BTreeMap::new();
    for (verb, input) in &verb_inputs {
        let Some(form) = host_node::forms::form_name(input) else {
            continue;
        };
        let Some(schema) = forms.schema(&form) else {
            continue;
        };
        let Some(props) = schema.get("properties").and_then(Value::as_object) else {
            continue;
        };
        let hits: Vec<&'static str> = SURFACE_KEYS
            .into_iter()
            .filter(|key| props.contains_key(*key))
            .collect();
        if !hits.is_empty() {
            colliding.insert(verb.clone(), hits);
        }
    }

    for (verb, fields) in &colliding {
        eprintln!("SURFACE_KEY_COLLISION {verb}: {}", fields.join(", "));
    }
    assert!(
        colliding.contains_key("setting.set") && colliding.contains_key("setting.clear"),
        "expected setting.set and setting.clear among colliding verbs: {colliding:?}"
    );
}
