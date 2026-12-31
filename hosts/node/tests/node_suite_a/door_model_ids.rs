//! A number changes neither the input judged by the Gate nor the ordinary answer.

use core_base::{Id, register::Name};
use core_gate::types::{CallId, SteadyClock};
use core_gate::{Gate, tables::core_decl};
use core_grant::Reach;
use core_pack_api::decls::grant::{Holder, powers};
use core_pack_api::{ContentHash, ImportAnswer, RunnerInstance, RunnerStart, RunnerStep};
use core_rows::memory::EntityId;
use core_rows::scope::{Moment, Place};
use core_rows::store::{Change, Stamp};
use core_store::{Store, WriteHandle};
use host_node::door::{ask, door_in};
use host_node::forms::Forms;
use proofs_host::linking_pack::{WALK, link, linking, node};
use proofs_host::program::log_in_a_home_of_its_own;
use proofs_host::{Build, Machine, Vault};
use proptest::prelude::*;
use serde_json::{Value, json};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::UnixListener;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

const CLAIM: Name = Name::new("memory.state_claim");
const READ: Name = Name::new("memory.read_row");

fn subject() -> Id {
    EntityId::of(&[b"memory.contact", b"garden"]).0
}

fn place() -> Place {
    Place::whole_world(EntityId::of(&[b"world"]).0)
}

fn claim(subject: impl Into<Value>) -> Value {
    json!({
        "kind":"memory.claim", "subject":subject.into(), "predicate":"garden.grows",
        "value":"en1", "holds":{"from":null,"until":null}, "source":"UserStated",
        "stake":"Ordinary", "level":0, "written_from":[], "origin":[]
    })
}

// Apply the parent's proposals, including both halves and the high water.
fn issue(store: &Store, writer: &mut WriteHandle, entity: Id) {
    let stamp = Stamp {
        who: entity,
        when: Moment(1),
        basis: entity,
        machine: entity,
    };
    let number = Gate::number_subject(&store.snapshot(), "en", entity, place()).unwrap();
    writer.apply(Change::from_batch(number, &stamp)).unwrap();
    let space = Gate::number_place(&store.snapshot(), place()).unwrap();
    writer.apply(Change::from_batch(space, &stamp)).unwrap();
    let view = store.snapshot();
    assert_eq!(Gate::model_id(&view, entity).as_deref(), Some("en1"));
    assert_eq!(Gate::resolve_model_id(&view, "en1"), Some(entity));
    assert_eq!(Gate::model_place(&view, place()).as_deref(), Some("sp1"));
}

fn bound(entity: Id) -> Forms {
    let (store, mut writer) = Store::open_in_memory();
    issue(&store, &mut writer, entity);
    Forms::of(&core_decl().unwrap(), &[], &[]).at_vault(Arc::new(store.snapshot()))
}

fn bytes(forms: &Forms, verb: &Name, args: &Value) -> Vec<u8> {
    forms.args(verb, &args.to_string(), None).unwrap().unwrap()
}

proptest! {
    #[test]
    fn issued_subject_is_the_whole_typed_input(origin: [u8; 16]) {
        let entity = EntityId::of(&[b"memory.contact", &origin]).0;
        let forms = bound(entity);
        let full = bytes(&forms, &CLAIM, &claim(entity.to_hex()));
        prop_assert_eq!(bytes(&forms, &CLAIM, &claim("en1")), full.clone());
        prop_assert_eq!(forms.rpc_request_bytes(&CLAIM, claim("en1")).unwrap().unwrap(), full);
    }
}

#[test]
fn references_are_local_and_refusals_name_only_what_the_caller_sent() {
    let here = bound(subject());
    let there = bound(place().world);
    let first = bytes(&here, &CLAIM, &claim("en1"));
    assert_ne!(first, bytes(&there, &CLAIM, &claim("en1")));
    assert_eq!(first, bytes(&there, &CLAIM, &claim(subject().to_hex())));
    for unknown in ["en9", "elsewhere:en1", "en1@elsewhere"] {
        let err = here
            .rpc_request_bytes(&CLAIM, claim(unknown))
            .unwrap()
            .unwrap_err();
        assert!(err.why.contains(unknown), "{err}");
    }
    let bad = json!({
        "holder": {"kind":"Person", "id":place().world}, "powers":[],
        "reach":"Vault", "kind":"Ordinary", "line_maxima":{"en1":"not a limit"}
    });
    let err = here
        .rpc_request_bytes(&Name::new("grant.give"), bad)
        .unwrap()
        .unwrap_err();
    assert!(err.why.contains("line_maxima.en1"), "{err}");
    assert!(!format!("{err:?}").contains(&subject().to_hex()));
}

/// Put the numbers in this temporary vault while it is closed. No scheduling,
/// extra host, or production verb that gives out bindings is needed.
fn numbered_machine() -> Machine {
    let machine = Machine::new();
    machine.open().close_durably().unwrap();
    machine.at(1100);
    let mut keys = core_secret::Keystore::open(&machine.keys()).unwrap();
    let (_, key) = keys.file_key_for_folder(&machine.data()).unwrap();
    let (store, mut writer) =
        Store::open(&machine.data(), key, core_gate::open::FORMAT_STAMP).unwrap();
    issue(&store, &mut writer, subject());
    machine
}

fn call(door: &Path, params: Value) -> Value {
    let answer = ask(door, "call", &params).unwrap();
    assert_eq!(answer["result"]["answer"], "done", "{answer}");
    answer["result"].clone()
}

fn through_door(door: &Path, proved: Vec<Value>) -> (Value, Value, Value) {
    let put = json!({"kind":"memory.contact", "origin":b"garden", "label":"the garden",
        "fields":{}, "level":0, "written_from":[]});
    call(
        door,
        json!({"verb":"memory.put_entity", "args":put, "place":place()}),
    );
    let short = json!({"verb":CLAIM, "args":claim("en1"), "place":"sp1", "call":"en1"});
    let written = call(door, short);
    let full =
        json!({"verb":CLAIM, "args":claim(subject().to_hex()), "place":place(), "call":"en1"});
    let repeated = call(door, full.clone());
    let mut marked_write = full;
    marked_write["id_view"] = json!("model");
    let mut same = call(door, marked_write);
    assert_eq!(
        same.as_object_mut().unwrap().remove("model_output"),
        Some(written["output"].clone())
    );
    assert_eq!(same.to_string(), written.to_string());
    assert_eq!(written, repeated, "same call, canonical frame and receipt");
    assert_eq!(written["receipt"]["place"], json!(place()));
    assert_eq!(written["receipt"]["call"], json!(CallId::of(&[b"en1"])));
    let key = &written["output"];
    let read = json!({"verb":READ, "args":key, "place":"sp1", "call":"see"});
    let plain = call(door, read.clone());
    assert!(plain.get("model_output").is_none());
    assert_eq!(
        plain["output"]["row"]["body"]["subject"],
        subject().to_hex()
    );
    let mut marked = read;
    marked["id_view"] = json!("model");
    let mut shown = call(door, marked);
    let model = shown
        .as_object_mut()
        .unwrap()
        .remove("model_output")
        .unwrap();
    assert_eq!(model["row"]["body"]["subject"], "en1");
    assert_eq!(model["row"]["body"]["value"], "en1");
    assert_eq!(model["row"]["place"], "sp1");
    // Unlike the write, neither plain read left a receipt, so each was handed the call's first.
    // What each was handed is checked after serving.
    assert_eq!(shown["receipt"]["id"], plain["receipt"]["id"]);
    assert_eq!(shown["output_raw"], plain["output_raw"]);
    assert_eq!(shown["output"], plain["output"]);

    let batch = ask(door, "calls", &json!({"calls":proved})).unwrap();
    let answers = &batch["result"]["answers"];
    for i in 0..2 {
        let result = &answers[i]["result"];
        assert_eq!(result["answer"], "done", "{batch}");
        assert_eq!(result.get("model_output").is_some(), i == 1);
    }
    let query = json!({"ticket":subject(), "lead":place().world, "existing_only":true});
    let detached =
        |at: Value| ask(door, "detached_facts", &json!({"place":at, "args":query})).unwrap();
    let whole = detached(json!(place()));
    assert!(whole.get("result").is_some(), "{whole}");
    assert_eq!(detached(json!("sp1"))["result"], whole["result"]);
    for at in ["sp9", "laptop:sp1"] {
        assert!(
            detached(json!(at))["error"]["message"]
                .as_str()
                .unwrap()
                .contains(at)
        );
    }
    let bad = json!({"verb":CLAIM,"args":claim("laptop:en1"),"id_view":"model"});
    let refused = ask(door, "call", &bad).unwrap();
    assert_eq!(refused["error"]["data"]["word"], "host.door_frame");
    assert!(
        refused["error"]["message"]
            .as_str()
            .unwrap()
            .contains("laptop:en1")
    );
    assert!(refused.get("result").is_none());
    let oracle = ask(door, "resolve_model_id", &json!({"id":"en1"})).unwrap();
    assert_eq!(oracle["error"]["code"], -32601);
    (key.clone(), plain, shown)
}

#[test]
fn canonical_before_judgment_and_only_the_marked_view_gets_a_second_rendering() {
    let machine = numbered_machine();
    let mut host = machine.open();
    let forms = host.forms().clone();
    let now = machine.opening().clock.now();
    let mut proved = Vec::new();
    let verb = Name::new("memory.read_document_at");
    assert!(host.gate().recall_read(&verb));
    for name in ["first", "second"] {
        let id = CallId::of(&[name.as_bytes()]);
        host.challenge(id);
        let proof = host.gate().present_signing_key(id, now).unwrap();
        let core_people::Presented::Key { key, signature } = proof else {
            panic!()
        };
        let mut params = json!({
            "verb":verb, "place":"sp1", "call":name, "as":{"key":key,"signature":signature},
            "args":{"document":{"entity":"en1", "fork":null}, "at":null}
        });
        if name == "second" {
            params["id_view"] = json!("model");
        }
        proved.push(params);
    }
    let socket = door_in(&machine.keys());
    let listener = UnixListener::bind(&socket).unwrap();
    std::fs::set_permissions(&socket, std::fs::Permissions::from_mode(0o600)).unwrap();
    let client = std::thread::spawn({
        let door = socket.clone();
        move || {
            let result = std::panic::catch_unwind(|| through_door(&door, proved));
            ask(&door, "stop", &json!({})).unwrap();
            result.unwrap()
        }
    });
    host.serve_listeners(&socket, None, vec![listener]).unwrap();
    let (key, plain, shown) = client.join().unwrap();
    let snapshot = host.gate().store_snapshot();
    for result in [&plain, &shown] {
        let handed: core_gate::Receipt = serde_json::from_value(result["receipt"].clone()).unwrap();
        assert_eq!(result["receipt"], json!(handed), "every id in full");
        assert_eq!(
            (handed.call, &handed.verb, handed.place),
            (CallId::of(&[b"see"]), &READ, place())
        );
        let kept = core_gate::commit::read_receipt(&snapshot, &handed.id);
        assert_eq!(kept, None, "a plain read leaves no receipt");
    }
    let raw = core_base::hex::decode_vec_any_case(plain["output_raw"].as_str().unwrap()).unwrap();
    assert_eq!(forms.output(&READ, &raw).unwrap(), plain["output"]);
    program_reads_and_reuses_short_id(forms, key, raw);
}

fn program_reads_and_reuses_short_id(forms: Forms, key: Value, raw: Vec<u8>) {
    let code = format!(
        r#"
        const row = await __callVerb("memory.read_row", {key}, "model");
        const claim = {};
        claim.subject = row.row.body.subject;
        await __callVerb("memory.state_claim", claim);
        finish(claim);
    "#,
        claim("en1")
    );
    let expected = bytes(&forms, &CLAIM, &claim(subject().to_hex()));
    let row_key = bytes(&forms, &READ, &key);
    let mut runner = host_node::program::fenced_runner_with_forms(Arc::new(forms.clone())).unwrap();
    let caller = [1; 32];
    let start = RunnerStart::new(
        ContentHash::of(code.as_bytes()),
        vec![],
        core_pack_api::runner::FENCE_JS_IN_PROGRAM,
        vec![READ, CLAIM],
    );
    let first = runner.start(
        caller,
        RunnerInstance::new([2; 32]),
        &start,
        code.as_bytes(),
    );
    let answer = ImportAnswer::Answered { output: raw };
    let second = runner.resume(caller, &first.resume_with(answer).unwrap());
    let RunnerStep::Import {
        ref import,
        ref args,
        ..
    } = second
    else {
        panic!("program did not call again: {second:?}");
    };
    assert_eq!(import, &CLAIM);
    assert_eq!(args, &expected);
    let answer = ImportAnswer::Answered { output: row_key };
    let last = runner.resume(caller, &second.resume_with(answer).unwrap());
    let RunnerStep::Done { output } = last else {
        panic!("{last:?}")
    };
    let returned: Value = serde_json::from_slice(&output).unwrap();
    assert_eq!(returned["subject"], "en1");
    assert_eq!(bytes(&forms, &CLAIM, &returned), expected);
}

#[test]
fn talk_post_resolves_typed_person_short_id_and_ignores_prose_at_mention() {
    use core_rows::conversation::TurnBody;
    use core_rows::store::View;
    use pack_room_participation::wake_rule::{
        NewTurn, UnnamedWake, WakeCause, WakeableRoom, whom_a_turn_wakes,
    };
    use pack_talk::kept_forms::{TurnKept, turn_row_key};
    use pack_talk::turn_plan::PlanRefused;
    use proofs_host::program::read;
    use std::collections::BTreeSet;

    let talk = pack_talk::declaration();
    let build = Build::default()
        .with_pack(talk.clone(), pack_talk::body())
        .opening_with(|opening| opening.forms.push(pack_talk::forms));
    let mut vault = Vault::open(build);
    // Admit Nyx before the first tick numbers the older rows of the vault.
    let nyx = vault.let_in_agent("Nyx", Some(place())).person;
    vault.install(&talk);
    vault.never_ask_for_reversible_work();
    let room = vault.make_room(place(), &[nyx]);
    let view = vault.host().gate().store_snapshot();
    assert_eq!(Gate::resolve_model_id(&view, "pr1"), Some(nyx.0));

    let socket = door_in(&vault.machine.keys());
    let listener = UnixListener::bind(&socket).unwrap();
    std::fs::set_permissions(&socket, std::fs::Permissions::from_mode(0o600)).unwrap();
    let door = socket.clone();
    let client = std::thread::spawn(move || {
        let post = |head: &Value, addressed: Value, text: &str| {
            json!({"verb":"talk.turn.post", "place":place(), "args":{
                "placing":{"room":room, "head":head, "addressed":addressed},
                "parts":[{"text":text}], "end":"Complete"
            }})
        };
        let result = std::panic::catch_unwind(|| {
            let typed = post(&Value::Null, json!([{"Person":"pr1"}]), "Hello");
            let sent = call(&door, typed);
            let head = &sent["output"]["turn"];
            let handle = post(head, json!([{"Handle":"pr1"}]), "By name");
            let refused = ask(&door, "call", &handle).unwrap();
            let plain = call(&door, post(head, json!([]), "@Nyx, is pr1 your id?"));
            (sent, refused, plain)
        });
        ask(&door, "stop", &json!({})).unwrap();
        result.unwrap()
    });
    let host = vault.host();
    host.serve_listeners(&socket, None, vec![listener]).unwrap();
    let (typed, handle, plain) = client.join().unwrap();
    let nobody = PlanRefused::HandleNamesNobody("pr1".into());
    let error = &handle["error"]["data"];
    assert_eq!(error["word"], nobody.word().as_str(), "{handle}");
    assert_eq!(error["why"], nobody.reason());

    // Run the room's wake rule on the stamped names. Nyx is its only agent.
    let view = host.gate().store_snapshot();
    let around = WakeableRoom {
        wakeable: &BTreeSet::from([nyx.0]),
        watchers: &BTreeSet::new(),
        unnamed_wake: UnnamedWake::Nobody,
        host: None,
        writers_companion: None,
    };
    let recorded = |post: &Value| {
        let key = turn_row_key(room, read(&post["output"]["turn"]));
        let body: TurnBody = view.get(&key).unwrap().read_in_form().unwrap();
        let kept: TurnKept = core_rows::form::decode(&body.kept).unwrap();
        let turn = NewTurn {
            speaker: &body.author,
            speaker_is_human: true,
            named_agents: &kept.addressed_to,
            answers_turn_of: None,
            task_holders: &BTreeSet::new(),
            explicitly_addressed: !kept.addressed_to.is_empty(),
            thread_participants: &BTreeSet::new(),
        };
        let wakes = whom_a_turn_wakes(&turn, &around).unwrap();
        (kept.addressed_to, wakes)
    };
    let (addressed_to, wakes) = recorded(&typed);
    assert_eq!(addressed_to, [nyx.0]);
    assert_eq!(wakes.get(&nyx.0), Some(&WakeCause::Named));
    let (addressed_to, wakes) = recorded(&plain);
    assert!(addressed_to.is_empty());
    assert!(wakes.is_empty());
}

#[test]
fn talk_post_typed_handle_succeeds_and_refuses_cleanly_in_room_with_scoped_seat() {
    use core_gate::core_body::part_b::people::{RENAME, RenameArgs};
    use core_pack_api::{READ_ROSTER, ScopeRoster, ScopeRosterQuery};
    use core_rows::conversation::TurnBody;
    use core_rows::scope::{Axis, Window};
    use core_rows::store::View;
    use pack_talk::kept_forms::{TurnKept, turn_row_key};
    use pack_talk::turn_plan::PlanRefused;
    use proofs_host::program::read;

    let talk = pack_talk::declaration();
    let build = Build::default()
        .with_pack(talk.clone(), pack_talk::body())
        .opening_with(|opening| opening.forms.push(pack_talk::forms));
    let mut vault = Vault::open(build);

    let nyx = vault.let_in_agent("Nyx", Some(place()));
    let mate = vault.let_in("Mara", Some(place()));
    let departed = vault.let_in("Former", Some(place()));
    let outsider = vault.let_in("Outsider", Some(place()));

    vault.install(&talk);
    vault.never_ask_for_reversible_work();

    // Rename Nyx -> NyxPrime (keeps "Nyx" as alias) and Former -> ExMember (keeps "Former" as alias).
    for (person, label) in [(nyx.person, "NyxPrime"), (departed.person, "ExMember")] {
        let ans = vault.owner_answer(
            RENAME,
            &RenameArgs {
                person,
                label: label.into(),
            },
            core_vault::log::log_place(),
        );
        vault.done_or_confirmed(ans, &RENAME);
    }

    let room = vault.make_room(place(), &[nyx.person, mate.person, departed.person]);
    let other_place = Place {
        relationship: Axis::One(EntityId::of(&[b"other room"]).0),
        ..place()
    };
    let other_room = vault.make_room(other_place, &[outsider.person]);
    vault.remove_person(departed.person);

    let socket = door_in(&vault.machine.keys());
    let listener = UnixListener::bind(&socket).unwrap();
    std::fs::set_permissions(&socket, std::fs::Permissions::from_mode(0o600)).unwrap();
    let door = socket.clone();
    let client = std::thread::spawn(move || {
        let post = |head: &Value, addressed: Value, text: &str| {
            json!({"verb":"talk.turn.post", "place":place(), "args":{
                "placing":{"room":room, "head":head, "addressed":addressed},
                "parts":[{"text":text}], "end":"Complete"
            }})
        };
        let result = std::panic::catch_unwind(|| {
            let by_label = call(
                &door,
                post(&Value::Null, json!([{"Handle":"NyxPrime"}]), "By label"),
            );
            let head = &by_label["output"]["turn"];
            let by_alias = call(&door, post(head, json!([{"Handle":"Nyx"}]), "By alias"));
            let head = &by_alias["output"]["turn"];
            let outsider_refused = ask(
                &door,
                "call",
                &post(head, json!([{"Handle":"Outsider"}]), "Outsider"),
            )
            .unwrap();
            let unknown_refused = ask(
                &door,
                "call",
                &post(head, json!([{"Handle":"Ghost"}]), "Unknown"),
            )
            .unwrap();
            let put_out_label_refused = ask(
                &door,
                "call",
                &post(head, json!([{"Handle":"ExMember"}]), "Put out label"),
            )
            .unwrap();
            let put_out_alias_refused = ask(
                &door,
                "call",
                &post(head, json!([{"Handle":"Former"}]), "Put out alias"),
            )
            .unwrap();
            (
                by_label,
                by_alias,
                outsider_refused,
                unknown_refused,
                put_out_label_refused,
                put_out_alias_refused,
            )
        });
        ask(&door, "stop", &json!({})).unwrap();
        result.unwrap()
    });
    {
        let host = vault.host();
        host.serve_listeners(&socket, None, vec![listener]).unwrap();
    }
    let (
        by_label,
        by_alias,
        outsider_refused,
        unknown_refused,
        put_out_label_refused,
        put_out_alias_refused,
    ) = client.join().unwrap();

    // Valid label and renamed alias succeed without scope.audience_wider and stamp addressed_to.
    let view = vault.host().gate().store_snapshot();
    for sent in [&by_label, &by_alias] {
        let key = turn_row_key(room, read(&sent["output"]["turn"]));
        let body: TurnBody = view.get(&key).unwrap().read_in_form().unwrap();
        let kept: TurnKept = core_rows::form::decode(&body.kept).unwrap();
        assert_eq!(kept.addressed_to, [nyx.person.0]);
    }

    // Outsider, unknown, and put-out handles refuse with talk.not_in_room, never scope.audience_wider.
    for (handle, resp) in [
        ("Outsider", &outsider_refused),
        ("Ghost", &unknown_refused),
        ("ExMember", &put_out_label_refused),
        ("Former", &put_out_alias_refused),
    ] {
        let nobody = PlanRefused::HandleNamesNobody(handle.into());
        let error = &resp["error"]["data"];
        assert_eq!(error["word"], "talk.not_in_room", "{resp}");
        assert_eq!(error["word"], nobody.word().as_str(), "{resp}");
        assert_eq!(error["why"], nobody.reason(), "{resp}");
    }

    // Scoped agent reading its own room sees mates' labels/aliases, sees None/no aliases for the
    // put-out member, and cannot read labels of non-roster people.
    let owner_id = vault.owner_person();
    let own_roster: Option<ScopeRoster> = vault.done_by(
        Some(nyx.key),
        READ_ROSTER,
        &ScopeRosterQuery {
            of: room,
            within: Window::ALWAYS,
            labels: true,
        },
        place(),
    );
    let own_roster = own_roster.expect("scoped agent sees its own room roster");
    assert_eq!(
        own_roster.member(&nyx.person.0).unwrap().label.as_deref(),
        Some("NyxPrime")
    );
    assert!(
        own_roster
            .aliases
            .contains(&(nyx.person.0, "Nyx".to_string()))
    );
    assert_eq!(
        own_roster.member(&mate.person.0).unwrap().label.as_deref(),
        Some("Mara")
    );
    assert!(own_roster.member(&owner_id.0).unwrap().label.is_some());
    let departed_member = own_roster
        .member(&departed.person.0)
        .expect("put-out member remains in room history");
    assert!(!departed_member.in_now);
    assert_eq!(departed_member.label, None);
    assert_eq!(own_roster.aliases_of(&departed.person.0).count(), 0);
    assert!(own_roster.member(&outsider.person.0).is_none());
    assert_eq!(own_roster.aliases_of(&outsider.person.0).count(), 0);

    let other_roster: Option<ScopeRoster> = vault.done_by(
        Some(nyx.key),
        READ_ROSTER,
        &ScopeRosterQuery {
            of: other_room,
            within: Window::ALWAYS,
            labels: true,
        },
        other_place,
    );
    assert_eq!(
        other_roster, None,
        "scoped agent cannot read labels of a room it is not in"
    );
}

/// Successive immutable snapshots published to an already walked set of forms.
#[test]
fn a_pair_arriving_after_binding_is_read_by_key() {
    use core_rows::store::{Row, RowKey, View};
    use std::sync::RwLock;

    struct Current(RwLock<core_store::Snapshot>);
    impl View for Current {
        fn seq(&self) -> u64 {
            self.0.read().unwrap().seq()
        }
        fn get(&self, key: &RowKey) -> Option<Row> {
            self.0.read().unwrap().get(key)
        }
        fn scan(&self, _: &Name, _: &[u8]) -> Vec<(Vec<u8>, Row)> {
            panic!("model lookups must not scan")
        }
    }

    let (store, mut writer) = Store::open_in_memory();
    let current = Arc::new(Current(RwLock::new(store.snapshot())));
    let forms = Forms::of(&core_decl().unwrap(), &[], &[]).at_vault(current.clone());
    let rpc = forms.clone();
    let short = claim("en1");
    assert!(
        rpc.rpc_request_bytes(&CLAIM, short.clone())
            .unwrap()
            .is_err()
    );
    issue(&store, &mut writer, subject());
    *current.0.write().unwrap() = store.snapshot();
    let whole = bytes(&forms, &CLAIM, &claim(subject().to_hex()));
    assert_eq!(
        rpc.rpc_request_bytes(&CLAIM, short).unwrap().unwrap(),
        whole
    );
}

/// A steady clock one microsecond on at each reading, so that no span of the step profile reads as nothing.
struct Counting(AtomicU64);

impl SteadyClock for Counting {
    fn micros(&self) -> u64 {
        self.0.fetch_add(1, Ordering::Relaxed)
    }
}

/// Three reads that may run beside each other, asked in one `calls` line while the step profile is on: the run log has a
/// record of each of the Owner's two, and of each what its reads were made of, a walk of the graph. The one between
/// them, of a person who is not the Owner, leaves none.
#[test]
fn each_recorded_read_of_a_calls_line_has_a_step_record_of_its_own() {
    let name = "each_recorded_read_of_a_calls_line_has_a_step_record_of_its_own";
    let log = log_in_a_home_of_its_own(module_path!(), name, |_| three_walks_in_a_line());
    let Some(log) = log else { return };
    let steps = format!("host.steps: {WALK} whole=");
    let steps = log.lines().filter(|line| line.starts_with(&steps));
    assert_eq!(steps.count(), 2, "{log}");
    let reads = format!("host.reads: {WALK} ");
    let reads = log.lines().filter(|line| line.starts_with(&reads));
    let walked = reads.filter_map(|line| line.split_once(" walk="));
    let walked: Vec<&str> = walked.map(|(_, us)| us).collect();
    assert_eq!(walked.len(), 2, "{log}");
    assert!(!walked.contains(&"0"), "{log}");
}

/// Serves a vault of two linked nodes with the profile on from its open, and asks its door for three walks in one line:
/// two of the Owner's, and between them one of Ben's, who may read there.
fn three_walks_in_a_line() {
    let (links, body) = linking();
    let build = Build::default().with_pack(links.clone(), body);
    let mut vault = Vault::open(build.opening_with(|opening| {
        opening.ports.steady = Some(Arc::new(Counting(AtomicU64::new(0))));
        opening.ports.observe_steps();
    }));
    vault.install(&links);
    let [heron, mill] =
        ["heron", "mill"].map(|name| node(&mut vault, name, &format!("the {name}"), place()));
    link(&mut vault, &heron, &mill, place());
    let from = EntityId(Id::from_stored(&heron.key).unwrap());
    let from = core_base::hex::encode(&postcard::to_allocvec(&from).unwrap());
    let ben = vault.let_in("Ben", None);
    let may = [powers::READ, WALK];
    vault.give(Holder::person(ben.person), None, &may, Reach::At(place()));
    let now = vault.machine.opening().clock.now();
    let calls = ["first", "Ben's", "second"].map(|name| {
        let id = CallId::of(&[name.as_bytes()]);
        let proof = if name == "Ben's" {
            Some(vault.proof_of(id, &ben.key))
        } else {
            vault.host().challenge(id);
            vault.host().gate().present_signing_key(id, now)
        };
        let Some(core_people::Presented::Key { key, signature }) = proof else {
            panic!("a key proves each of them")
        };
        json!({
            "verb":WALK, "place":place(), "call":name, "as":{"key":key, "signature":signature},
            "args_raw":from
        })
    });
    let door = door_in(&vault.machine.keys());
    let listener = UnixListener::bind(&door).unwrap();
    std::fs::set_permissions(&door, std::fs::Permissions::from_mode(0o600)).unwrap();
    let client = std::thread::spawn({
        let door = door.clone();
        move || {
            let answered = ask(&door, "calls", &json!({"calls":calls}));
            ask(&door, "stop", &json!({})).unwrap();
            answered.unwrap()
        }
    });
    let host = vault.host();
    host.serve_listeners(&door, None, vec![listener]).unwrap();
    let line = client.join().unwrap();
    for at in 0..3 {
        let answer = &line["result"]["answers"][at]["result"]["answer"];
        assert_eq!(answer, "done", "{line}");
    }
}
