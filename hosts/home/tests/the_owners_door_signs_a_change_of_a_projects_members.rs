//! The Owner's door signs a change of a standing Project's seats (members added, members removed,
//! and/or lead named) in one closed form, and the caller hands the signed revision to
//! `project.revise` through the Gate (row `the-owners-door-signs-a-change-of-a-projects-members`).

use core_gate::core_body::part_a::project::Revised;
use core_pack_api::base::hex;
use core_pack_api::rows::scope::Place;
use core_people::PersonId;
use core_project::moves::project_of_card;
use core_project::{CardId, ProjectId, Seats, SignedRevision};
use host_node::door::{self, NOT_THE_OWNERS_SIDE};
use proofs_host::program::{Home, output, read, shown, wait_for, word};
use serde_json::{Value, json};
use std::collections::BTreeSet;

fn frame_result(home: &Home, params: Value) -> Value {
    let mut reply = home.ask("project_frame", params);
    assert!(reply["result"].is_object(), "{}", shown(&reply));
    reply["result"].take()
}

fn result_keys(result: &Value) -> BTreeSet<String> {
    result
        .as_object()
        .expect("JSON object")
        .keys()
        .cloned()
        .collect()
}

fn keys(names: &[&str]) -> BTreeSet<String> {
    names.iter().map(|s| (*s).to_string()).collect()
}

fn decode_revised(frame: &Value) -> SignedRevision {
    let raw_hex = frame["args_raw"].as_str().expect("args_raw hex string");
    let bytes = hex::decode_vec(raw_hex).expect("valid hex args_raw");
    match postcard::from_bytes::<Revised>(&bytes).expect("decodes Revised") {
        Revised::Signed(signed) => signed,
        Revised::Unsigned(_) => panic!("expected signed revision in rooted vault"),
    }
}

fn revise_with_frame(home: &Home, frame: &Value) -> Value {
    let params = json!({
        "verb": "project.revise",
        "place": frame["place"],
        "args_raw": frame["args_raw"],
        "call": door::fresh_name(),
    });
    let mut answer = home.ask("call", params.clone());
    if answer["result"]["answer"] == "held" {
        home.confirm_the_open_ask();
        answer = wait_for("project.revise", || {
            Some(home.ask("call", params.clone()))
                .filter(|reply| reply["result"]["answer"] != "held")
        });
    }
    answer
}

fn read_seats(home: &Home, place: &Value, project: &Value) -> Seats {
    read(&home.owner_at(place, "project.read_seats", project.clone()))
}

fn sorted_people(ids: &[PersonId]) -> Vec<PersonId> {
    let mut out = ids.to_vec();
    out.sort();
    out
}

#[test]
fn a_frame_adds_a_member_to_a_standing_child_project_and_revise_seats_them() {
    let home = Home::with(&[]);
    let owner: PersonId = read(home.first_person());
    let root = frame_result(&home, json!({}));
    let root_id: ProjectId = read(&root["project"]);
    let alice = home.seat("alice");
    let bob = home.seat("bob");
    let alice_id: PersonId = read(&alice.id);
    let bob_id: PersonId = read(&bob.id);

    let child_place = home.start_project("orchard");
    let child_id_val = child_place["project"]["One"].clone();
    let child_id: ProjectId = read(&child_id_val);
    let expected_place: Place = read(&child_place);

    let before = read_seats(&home, &child_place, &child_id_val);
    assert_eq!(before.members, Vec::<PersonId>::new());
    assert_eq!(before.board, vec![owner]);
    assert_eq!(before.lead, None);
    assert_eq!(before.parents, vec![root_id]);

    // Frame adding Alice: closed output shape, exact signed change, no store writes yet.
    let add_alice = frame_result(
        &home,
        json!({"project": child_id_val, "add_members": [alice.id]}),
    );
    assert_eq!(
        result_keys(&add_alice),
        keys(&["project", "place", "args_raw"])
    );
    assert_eq!(add_alice["project"], child_id_val);
    assert_eq!(add_alice["place"], child_place);
    let signed = decode_revised(&add_alice);
    assert_eq!(signed.signer, owner);
    assert_eq!(signed.body.project, child_id);
    assert_eq!(signed.body.place, expected_place);
    assert_eq!(signed.body.seats.members, vec![alice_id]);
    assert_eq!(signed.body.seats.board, vec![owner]);
    assert_eq!(signed.body.seats.lead, None);
    assert_eq!(signed.body.seats.parents, vec![root_id]);
    assert_eq!(
        read_seats(&home, &child_place, &child_id_val),
        before,
        "project_frame must write nothing"
    );

    // Draw a second frame from the same head before applying the first.
    let stale_add_bob = frame_result(
        &home,
        json!({"project": child_id_val, "add_members": [bob.id]}),
    );

    // Check-in still holds a non-Owner's `project.revise` (`MEMBER_ADD`) for the Owner's yes, and
    // even after the Owner confirms that ask, submitting the Owner's signed revision as another
    // proved actor is refused with `gate.signer_not_actor`.
    home.member_at(&alice, &child_place);
    let forged_params = json!({
        "verb": "project.revise",
        "place": add_alice["place"],
        "args_raw": add_alice["args_raw"],
        "call": door::fresh_name(),
    });
    let held = home.tell_as(&alice, forged_params.clone());
    assert_eq!(held["result"]["answer"], "held", "{}", shown(&held));
    home.confirm_the_open_ask();
    let forged_actor = wait_for("forged project.revise", || {
        Some(home.tell_as(&alice, forged_params.clone()))
            .filter(|reply| reply["result"]["answer"] != "held")
    });
    assert_eq!(word(&forged_actor), "gate.signer_not_actor");

    // The Owner submits the signed frame to `project.revise` through the Gate.
    output(revise_with_frame(&home, &add_alice));

    let after_alice = read_seats(&home, &child_place, &child_id_val);
    assert_eq!(after_alice.members, vec![alice_id]);
    assert_eq!(after_alice.board, vec![owner]);
    assert_eq!(after_alice.lead, None);
    assert_eq!(after_alice.parents, vec![root_id]);

    // A frame drawn from the older head is refused by `project.revise` with `project.not_on_head`.
    let stale_reply = revise_with_frame(&home, &stale_add_bob);
    assert_eq!(word(&stale_reply), "project.not_on_head");
    assert_eq!(read_seats(&home, &child_place, &child_id_val), after_alice);

    // Asking for a fresh frame from the new head succeeds and seats Bob beside Alice.
    let fresh_add_bob = frame_result(
        &home,
        json!({"project": child_id_val, "add_members": [bob.id]}),
    );
    output(revise_with_frame(&home, &fresh_add_bob));
    let after_bob = read_seats(&home, &child_place, &child_id_val);
    assert_eq!(after_bob.members, sorted_people(&[alice_id, bob_id]));
    assert_eq!(after_bob.board, vec![owner]);
    assert_eq!(after_bob.lead, None);
}

#[test]
fn a_frame_removes_a_member_and_names_a_childs_lead() {
    let home = Home::with(&[]);
    let owner: PersonId = read(home.first_person());
    let root = frame_result(&home, json!({}));
    let root_id: ProjectId = read(&root["project"]);

    let alice = home.seat("alice");
    let bob = home.seat("bob");
    let carol = home.seat("carol");
    let alice_id: PersonId = read(&alice.id);
    let bob_id: PersonId = read(&bob.id);
    let carol_id: PersonId = read(&carol.id);

    let orchard_place = home.start_project("orchard");
    let orchard_id = orchard_place["project"]["One"].clone();
    let meadow_place = home.start_project("meadow");
    let meadow_id = meadow_place["project"]["One"].clone();

    // Seed orchard with Alice and Bob as members.
    let seed = frame_result(
        &home,
        json!({"project": orchard_id, "add_members": [alice.id, bob.id]}),
    );
    output(revise_with_frame(&home, &seed));
    let seeded = read_seats(&home, &orchard_place, &orchard_id);
    assert_eq!(seeded.members, sorted_people(&[alice_id, bob_id]));
    assert_eq!(seeded.lead, None);

    // Remove Alice and name Carol as the child's lead in one closed frame.
    let change = frame_result(
        &home,
        json!({
            "project": orchard_id,
            "remove_members": [alice.id],
            "lead": carol.id,
        }),
    );
    assert_eq!(change["project"], orchard_id);
    assert_eq!(change["place"], orchard_place);
    let signed = decode_revised(&change);
    assert_eq!(signed.body.seats.members, vec![bob_id]);
    assert_eq!(signed.body.seats.lead, Some(carol_id));
    assert_eq!(signed.body.seats.board, vec![owner]);
    assert_eq!(signed.body.seats.parents, vec![root_id]);

    output(revise_with_frame(&home, &change));
    let after = read_seats(&home, &orchard_place, &orchard_id);
    assert_eq!(after.members, vec![bob_id]);
    assert_eq!(after.lead, Some(carol_id));
    assert_eq!(after.board, vec![owner]);
    assert_eq!(after.parents, vec![root_id]);

    // Add, remove, and rename the lead together in one frame.
    let combined = frame_result(
        &home,
        json!({
            "project": orchard_id,
            "add_members": [alice.id],
            "remove_members": [bob.id],
            "lead": alice.id,
        }),
    );
    output(revise_with_frame(&home, &combined));
    let final_seats = read_seats(&home, &orchard_place, &orchard_id);
    assert_eq!(final_seats.members, vec![alice_id]);
    assert_eq!(final_seats.lead, Some(alice_id));
    assert_eq!(final_seats.board, vec![owner]);

    // Bystander project and root project stay untouched (L1).
    let meadow = read_seats(&home, &meadow_place, &meadow_id);
    assert_eq!(meadow.members, Vec::<PersonId>::new());
    assert_eq!(meadow.lead, None);
    assert_eq!(meadow.board, vec![owner]);
    assert_eq!(
        home.owner("project.read_root_lead", Value::Null),
        Value::Null
    );
}

#[test]
fn a_new_member_and_the_projects_home_room_as_found() {
    let home = Home::with(&["talk"]);
    home.never_ask();
    let alice = home.seat("alice");
    let alice_id: PersonId = read(&alice.id);

    let child_place = home.start_project("orchard");
    let child_id = child_place["project"]["One"].clone();
    let home_room =
        home.owner_at(&child_place, "project.draft_revision", child_id.clone())["home_room"].take();

    // Seat Alice on the child Project via project_frame + project.revise (no Grant, no room add).
    let add_alice = frame_result(
        &home,
        json!({"project": child_id, "add_members": [alice.id]}),
    );
    output(revise_with_frame(&home, &add_alice));
    assert_eq!(
        read_seats(&home, &child_place, &child_id).members,
        vec![alice_id]
    );

    // Owner posts a turn in the Project's home room.
    let owner_post = home.post_at(
        &child_place,
        &home_room,
        "welcome to the orchard",
        json!([]),
    );
    let owner_turn = home.owner_at(&child_place, "talk.turn.post", owner_post)["turn"].take();

    let read_args = json!({"room": home_room, "after": null, "rows": 10});
    let alice_post = home.post_at(
        &child_place,
        &home_room,
        "hello from a seated member",
        json!([]),
    );

    // 1. A Project seat alone gives neither read nor post power (`grant.missing_power`).
    let read_no_grant = home.call_as(&alice, &child_place, "talk.read.room", read_args.clone());
    assert_eq!(word(&read_no_grant), "grant.missing_power");
    let post_no_grant = home.call_as(&alice, &child_place, "talk.turn.post", alice_post.clone());
    assert_eq!(word(&post_no_grant), "grant.missing_power");

    // 2. Even with a `member` Grant at the Project's place (giving `talk.read.room`,
    //    `talk.turn.post`, and `memory.read`), a Project seat alone does NOT put Alice on the home
    //    room's Scope roster (`scope.room`): `talk.read.room` returns an empty page (kept turns are
    //    filtered by `core_memory::kept_readers::roster_admits` against Scope's room roster, not
    //    `core_project::roster`) and `talk.turn.post` is refused with `talk.not_in_room`.
    home.member_at(&alice, &child_place);
    let page_without_room_roster =
        output(home.call_as(&alice, &child_place, "talk.read.room", read_args.clone()));
    assert_eq!(
        page_without_room_roster["turns"]
            .as_array()
            .expect("turns array")
            .len(),
        0,
        "{page_without_room_roster}"
    );
    let post_without_room_roster =
        home.call_as(&alice, &child_place, "talk.turn.post", alice_post.clone());
    assert_eq!(word(&post_without_room_roster), "talk.not_in_room");

    // 3. Once explicitly added to the home room's Scope roster (`scope.add_to_room`), Alice both
    //    reads the Owner's turn and posts in the home room.
    home.owner_at(
        &child_place,
        "scope.add_to_room",
        json!({"room": home_room, "who": alice.id, "history": "Full", "role": null}),
    );
    let page_after_join =
        output(home.call_as(&alice, &child_place, "talk.read.room", read_args.clone()));
    let turns_after_join = page_after_join["turns"].as_array().expect("turns");
    assert_eq!(turns_after_join.len(), 1, "{page_after_join}");
    assert_eq!(turns_after_join[0]["turn"], owner_turn);

    let alice_posted = output(home.call_as(&alice, &child_place, "talk.turn.post", alice_post));
    assert!(alice_posted["turn"].is_string(), "{alice_posted}");
    let after_post = output(home.call_as(&alice, &child_place, "talk.read.room", read_args));
    assert_eq!(after_post["turns"].as_array().expect("turns").len(), 2);
}

#[test]
fn a_frame_from_another_side_or_for_one_put_out_is_refused() {
    let home = Home::with(&[]);
    let owner = home.first_person().clone();
    let root = frame_result(&home, json!({}));
    let alice = home.seat("alice");
    let departed = home.seat("departed");

    let child_place = home.start_project("orchard");
    let child_id = child_place["project"]["One"].clone();
    let before = read_seats(&home, &child_place, &child_id);

    // Put `departed` out of the vault.
    home.owner(
        "people.put_out",
        json!({"person": departed.id, "how": "Remove"}),
    );

    // Another side of the door (`Side::Seats`) is refused with `NOT_THE_OWNERS_SIDE` (L2).
    let from_seats = door::ask(
        &home.seats,
        "project_frame",
        &json!({"project": child_id, "add_members": [alice.id]}),
    )
    .expect("seats door answers");
    assert!(from_seats.get("result").is_none(), "{from_seats}");
    assert_eq!(word(&from_seats), NOT_THE_OWNERS_SIDE);

    // A person put out of the vault (or never admitted) is refused by word, nothing signed.
    for req in [
        json!({"project": child_id, "add_members": [departed.id]}),
        json!({"project": child_id, "lead": departed.id}),
        json!({"project": child_id, "remove_members": [departed.id]}),
        json!({"project": child_id, "add_members": [PersonId::of(&[b"stranger"])]}),
    ] {
        let reply = home.ask("project_frame", req.clone());
        assert!(reply.get("result").is_none(), "{req}: {reply}");
        assert_eq!(word(&reply), "project.not_in_vault", "{req}: {reply}");
    }

    // A Project not in force (unknown id or proposed-only card) is refused by word, unsigned.
    let unknown_project = ProjectId::of(&[b"no-such-project"]);
    let reply_unknown = home.ask(
        "project_frame",
        json!({"project": unknown_project, "add_members": [alice.id]}),
    );
    assert!(reply_unknown.get("result").is_none(), "{reply_unknown}");
    assert_eq!(word(&reply_unknown), "project.unknown_project");

    let unstarted_card = json!({
        "name": "unstarted",
        "goal": null,
        "lead": null,
        "board": [owner],
        "members": [],
        "parents": [root["project"]],
        "world": root["place"]["world"],
        "slice": {"places": null, "powers": null},
    });
    let card_val = home.owner_at(
        &Value::Null,
        "project.propose",
        json!({"card": unstarted_card, "shown_to": owner}),
    );
    let unstarted_id = project_of_card(read::<CardId>(&card_val));
    let reply_unstarted = home.ask(
        "project_frame",
        json!({"project": unstarted_id, "add_members": [alice.id]}),
    );
    assert!(reply_unstarted.get("result").is_none(), "{reply_unstarted}");
    assert_eq!(word(&reply_unstarted), "project.unknown_project");

    // A change that names nobody (or makes no change) is refused by word, nothing signed.
    for req in [
        json!({"project": child_id}),
        json!({"project": child_id, "add_members": [], "remove_members": []}),
        json!({"project": child_id, "remove_members": [alice.id]}),
    ] {
        let reply = home.ask("project_frame", req.clone());
        assert!(reply.get("result").is_none(), "{req}: {reply}");
        assert_eq!(word(&reply), "project.no_change", "{req}: {reply}");
    }

    // Contradictory add+remove of the same person is refused by word, nothing signed.
    let overlap = home.ask(
        "project_frame",
        json!({"project": child_id, "add_members": [alice.id], "remove_members": [alice.id]}),
    );
    assert!(overlap.get("result").is_none(), "{overlap}");
    assert_eq!(word(&overlap), "project.malformed");

    // Unasked fields (board) and arbitrary bytes are refused, nothing signed (L1, L3).
    for req in [
        json!({"project": child_id, "board": [alice.id]}),
        json!({"project": child_id, "add_members": [alice.id], "board": [alice.id]}),
        json!({"bytes": "deadbeef"}),
        json!({"project": child_id, "bytes": "deadbeef"}),
    ] {
        let reply = home.ask("project_frame", req.clone());
        assert!(reply.get("result").is_none(), "{req}: {reply}");
        assert!(reply.get("error").is_some(), "{req}: {reply}");
    }

    assert_eq!(read_seats(&home, &child_place, &child_id), before);
}

#[test]
fn the_three_landed_frame_forms_answer_as_before() {
    let home = Home::with(&[]);
    let owner = home.first_person().clone();
    let owner_id: PersonId = read(&owner);
    let child_lead = home.seat("child-lead");
    let root_lead = home.seat("root-lead");
    let child_lead_id: PersonId = read(&child_lead.id);

    // Form 1: `{}` returns `{project, place}` with no `args_raw` and no key material.
    let root = frame_result(&home, json!({}));
    assert_eq!(result_keys(&root), keys(&["project", "place"]));
    assert_eq!(root["place"]["project"], json!("Whole"));

    // Form 2: `{"card": ID}` frames a child start and `project.start` creates its home room.
    let card = json!({
        "name": "atelier",
        "goal": null,
        "lead": child_lead.id,
        "board": [owner],
        "members": [owner, child_lead.id],
        "parents": [root["project"]],
        "world": root["place"]["world"],
        "slice": {"places": null, "powers": null},
    });
    let card_id = home.owner_at(
        &Value::Null,
        "project.propose",
        json!({"card": card, "shown_to": owner}),
    );
    let child = frame_result(&home, json!({"card": card_id}));
    assert_eq!(result_keys(&child), keys(&["project", "place", "args_raw"]));
    assert_eq!(child["place"]["project"], json!({"One": child["project"]}));
    let start_reply = home.ask(
        "call",
        json!({
            "verb": "project.start",
            "args_raw": child["args_raw"],
            "call": door::fresh_name(),
        }),
    );
    let started = output(start_reply);
    assert_eq!(started["project"], child["project"]);
    let child_seats = read_seats(&home, &child["place"], &child["project"]);
    assert_eq!(child_seats.lead, Some(child_lead_id));
    assert_eq!(child_seats.board, vec![owner_id]);
    assert_eq!(
        child_seats.members,
        sorted_people(&[owner_id, child_lead_id])
    );

    // Form 3: `{"lead": PERSON}` frames the root project's lead revision.
    let lead = frame_result(&home, json!({"lead": root_lead.id}));
    assert_eq!(result_keys(&lead), keys(&["project", "place", "args_raw"]));
    assert_eq!(lead["project"], root["project"]);
    assert_eq!(lead["place"], root["place"]);
    output(revise_with_frame(&home, &lead));
    assert_eq!(
        home.owner("project.read_root_lead", Value::Null),
        root_lead.id
    );
}
