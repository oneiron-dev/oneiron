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

#[test]
fn a_put_out_seated_member_is_unseated_by_a_frame_and_revise_seats_the_rest() {
    let home = Home::with(&[]);
    let owner: PersonId = read(home.first_person());
    let root = frame_result(&home, json!({}));
    let root_id: ProjectId = read(&root["project"]);
    let alice = home.seat("alice");
    let departed = home.seat("departed");
    let bob = home.seat("bob");
    let alice_id: PersonId = read(&alice.id);
    let departed_id: PersonId = read(&departed.id);

    let child_place = home.start_project("orchard");
    let child_id_val = child_place["project"]["One"].clone();
    let child_id: ProjectId = read(&child_id_val);
    let expected_place: Place = read(&child_place);

    // Seat Alice and Departed on the standing project, then put Departed out of the vault.
    let seed = frame_result(
        &home,
        json!({"project": child_id_val, "add_members": [alice.id, departed.id]}),
    );
    output(revise_with_frame(&home, &seed));
    let before = read_seats(&home, &child_place, &child_id_val);
    assert_eq!(before.members, sorted_people(&[alice_id, departed_id]));

    home.owner(
        "people.put_out",
        json!({"person": departed.id, "how": "Remove"}),
    );

    // The after-change check still refuses a frame that leaves the put-out member seated.
    let still_seated = home.ask(
        "project_frame",
        json!({"project": child_id_val, "add_members": [bob.id]}),
    );
    assert!(still_seated.get("result").is_none(), "{still_seated}");
    assert_eq!(word(&still_seated), "project.not_in_vault");

    // Framing the removal of the put-out seated member succeeds without writing, and signs only
    // the requested removal.
    let unseat = frame_result(
        &home,
        json!({"project": child_id_val, "remove_members": [departed.id]}),
    );
    assert_eq!(
        result_keys(&unseat),
        keys(&["project", "place", "args_raw"])
    );
    assert_eq!(unseat["project"], child_id_val);
    assert_eq!(unseat["place"], child_place);
    let signed = decode_revised(&unseat);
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

    // `project.revise` accepts the signed unseating and leaves only the remaining seats.
    output(revise_with_frame(&home, &unseat));
    let after = read_seats(&home, &child_place, &child_id_val);
    assert_eq!(after.members, vec![alice_id]);
    assert_eq!(after.board, vec![owner]);
    assert_eq!(after.lead, None);
    assert_eq!(after.parents, vec![root_id]);

    // Once unseated, naming the put-out person in `remove_members` again is refused (F2).
    let repeat_remove = home.ask(
        "project_frame",
        json!({"project": child_id_val, "remove_members": [departed.id]}),
    );
    assert!(repeat_remove.get("result").is_none(), "{repeat_remove}");
    assert_eq!(word(&repeat_remove), "project.not_in_vault");
}

#[test]
fn after_a_put_out_member_is_unseated_the_project_changes_again() {
    let home = Home::with(&[]);
    let owner: PersonId = read(home.first_person());
    let alice = home.seat("alice");
    let bob = home.seat("bob");
    let carol = home.seat("carol");
    let departed = home.seat("departed");
    let alice_id: PersonId = read(&alice.id);
    let bob_id: PersonId = read(&bob.id);
    let carol_id: PersonId = read(&carol.id);

    let child_place = home.start_project("orchard");
    let child_id = child_place["project"]["One"].clone();

    let seed = frame_result(
        &home,
        json!({"project": child_id, "add_members": [alice.id, departed.id]}),
    );
    output(revise_with_frame(&home, &seed));
    home.owner(
        "people.put_out",
        json!({"person": departed.id, "how": "Remove"}),
    );

    // Unseat the put-out member.
    let unseat = frame_result(
        &home,
        json!({"project": child_id, "remove_members": [departed.id]}),
    );
    output(revise_with_frame(&home, &unseat));

    // Add a new member on the unwedged project.
    let add_bob = frame_result(&home, json!({"project": child_id, "add_members": [bob.id]}));
    output(revise_with_frame(&home, &add_bob));
    let after_add = read_seats(&home, &child_place, &child_id);
    assert_eq!(after_add.members, sorted_people(&[alice_id, bob_id]));
    assert_eq!(after_add.lead, None);

    // Name the project's lead on the unwedged project.
    let set_lead = frame_result(&home, json!({"project": child_id, "lead": carol.id}));
    output(revise_with_frame(&home, &set_lead));
    let after_lead = read_seats(&home, &child_place, &child_id);
    assert_eq!(after_lead.members, sorted_people(&[alice_id, bob_id]));
    assert_eq!(after_lead.lead, Some(carol_id));
    assert_eq!(after_lead.board, vec![owner]);
}

#[test]
fn a_put_out_person_never_seated_is_still_refused_in_remove() {
    let home = Home::with(&[]);
    let alice = home.seat("alice");
    let seated_departed = home.seat("seated-departed");
    let never_seated = home.seat("never-seated");

    let child_place = home.start_project("orchard");
    let child_id = child_place["project"]["One"].clone();

    let seed = frame_result(
        &home,
        json!({"project": child_id, "add_members": [alice.id, seated_departed.id]}),
    );
    output(revise_with_frame(&home, &seed));
    let before = read_seats(&home, &child_place, &child_id);

    home.owner(
        "people.put_out",
        json!({"person": seated_departed.id, "how": "Remove"}),
    );
    home.owner(
        "people.put_out",
        json!({"person": never_seated.id, "how": "Remove"}),
    );

    let stranger = PersonId::of(&[b"never-admitted-stranger"]);
    for req in [
        json!({"project": child_id, "remove_members": [never_seated.id]}),
        json!({"project": child_id, "remove_members": [stranger]}),
        json!({"project": child_id, "remove_members": [seated_departed.id, never_seated.id]}),
        json!({"project": child_id, "remove_members": [seated_departed.id, stranger]}),
        json!({"project": child_id, "remove_members": [seated_departed.id], "add_members": [never_seated.id]}),
        json!({"project": child_id, "remove_members": [seated_departed.id], "lead": never_seated.id}),
    ] {
        let reply = home.ask("project_frame", req.clone());
        assert!(reply.get("result").is_none(), "{req}: {reply}");
        assert_eq!(word(&reply), "project.not_in_vault", "{req}: {reply}");
    }

    assert_eq!(read_seats(&home, &child_place, &child_id), before);
}

#[test]
fn a_put_out_lead_leaves_when_replaced_in_the_same_frame() {
    let home = Home::with(&[]);
    let owner: PersonId = read(home.first_person());
    let alice = home.seat("alice");
    let bob = home.seat("bob");
    let lead_and_member = home.seat("lead-and-member");
    let lead_only = home.seat("lead-only");
    let root_departed = home.seat("root-departed");
    let alice_id: PersonId = read(&alice.id);
    let bob_id: PersonId = read(&bob.id);

    // Case 1: a put-out person seated as both `lead` and a member on a child project.
    let orchard_place = home.start_project("orchard");
    let orchard_id = orchard_place["project"]["One"].clone();
    let seed_orchard = frame_result(
        &home,
        json!({
            "project": orchard_id,
            "add_members": [alice.id, lead_and_member.id],
            "lead": lead_and_member.id,
        }),
    );
    output(revise_with_frame(&home, &seed_orchard));
    home.owner(
        "people.put_out",
        json!({"person": lead_and_member.id, "how": "Remove"}),
    );

    // Removing only from `members` or replacing only `lead` still leaves them seated and is
    // refused by the after-change check.
    for incomplete in [
        json!({"project": orchard_id, "remove_members": [lead_and_member.id]}),
        json!({"project": orchard_id, "lead": bob.id}),
    ] {
        let reply = home.ask("project_frame", incomplete.clone());
        assert!(reply.get("result").is_none(), "{incomplete}: {reply}");
        assert_eq!(
            word(&reply),
            "project.not_in_vault",
            "{incomplete}: {reply}"
        );
    }

    // Removing from `members` and naming a new in-vault `lead` in the same frame unseats them
    // completely, and `project.revise` applies it.
    let replace_both = frame_result(
        &home,
        json!({
            "project": orchard_id,
            "remove_members": [lead_and_member.id],
            "lead": bob.id,
        }),
    );
    output(revise_with_frame(&home, &replace_both));
    let orchard_after = read_seats(&home, &orchard_place, &orchard_id);
    assert_eq!(orchard_after.members, vec![alice_id]);
    assert_eq!(orchard_after.lead, Some(bob_id));
    assert_eq!(orchard_after.board, vec![owner]);

    // Case 2: a put-out person seated as `lead` alone (not in `members`) leaves when a new `lead`
    // is named; naming them in `remove_members` is refused because they are not in `members`.
    let meadow_place = home.start_project("meadow");
    let meadow_id = meadow_place["project"]["One"].clone();
    let seed_meadow = frame_result(
        &home,
        json!({
            "project": meadow_id,
            "add_members": [alice.id],
            "lead": lead_only.id,
        }),
    );
    output(revise_with_frame(&home, &seed_meadow));
    home.owner(
        "people.put_out",
        json!({"person": lead_only.id, "how": "Remove"}),
    );

    let bad_remove = home.ask(
        "project_frame",
        json!({"project": meadow_id, "remove_members": [lead_only.id], "lead": bob.id}),
    );
    assert!(bad_remove.get("result").is_none(), "{bad_remove}");
    assert_eq!(word(&bad_remove), "project.not_in_vault");

    let replace_lead = frame_result(&home, json!({"project": meadow_id, "lead": bob.id}));
    output(revise_with_frame(&home, &replace_lead));
    let meadow_after = read_seats(&home, &meadow_place, &meadow_id);
    assert_eq!(meadow_after.members, vec![alice_id]);
    assert_eq!(meadow_after.lead, Some(bob_id));

    // Case 3: the root `{"lead": PERSON}` form replaces a put-out root lead with no wedge.
    let seed_root_lead = frame_result(&home, json!({"lead": root_departed.id}));
    output(revise_with_frame(&home, &seed_root_lead));
    home.owner(
        "people.put_out",
        json!({"person": root_departed.id, "how": "Remove"}),
    );
    let replace_root_lead = frame_result(&home, json!({"lead": bob.id}));
    output(revise_with_frame(&home, &replace_root_lead));
    assert_eq!(home.owner("project.read_root_lead", Value::Null), bob.id);
}

#[test]
fn owners_door_frames_and_starts_nested_subproject_under_existing_child() {
    let home = Home::with(&[]);
    let owner = home.first_person().clone();
    let owner_id: PersonId = read(&owner);
    let root = frame_result(&home, json!({}));

    let parent_place = home.start_project("division");
    let parent_id = parent_place["project"]["One"].clone();
    let parent_project_id: ProjectId = read(&parent_id);

    let sub_lead = home.seat("sub-lead");
    let sub_lead_id: PersonId = read(&sub_lead.id);

    let rooms_before = home
        .owner_at(&root["place"], "scope.read_rooms", Value::Null)
        .as_array()
        .expect("rooms list")
        .len();

    // Propose a nested subproject whose parent is the standing child `division`.
    let sub_card = json!({
        "name": "squad",
        "goal": null,
        "lead": sub_lead.id,
        "board": [owner],
        "members": [owner, sub_lead.id],
        "parents": [parent_id],
        "world": root["place"]["world"],
        "slice": {"places": null, "powers": null},
    });
    let sub_card_id = home.owner_at(
        &Value::Null,
        "project.propose",
        json!({"card": sub_card, "shown_to": owner}),
    );

    // Seats-side `project_frame` stays strictly refused for nested subproject cards too.
    let from_seats = door::ask(&home.seats, "project_frame", &json!({"card": sub_card_id}))
        .expect("seats door answers");
    assert!(from_seats.get("result").is_none(), "{from_seats}");
    assert_eq!(word(&from_seats), NOT_THE_OWNERS_SIDE);

    // Owner door frames and signs the nested subproject birth revision without writing.
    let sub_frame = frame_result(&home, json!({"card": sub_card_id}));
    assert_eq!(
        result_keys(&sub_frame),
        keys(&["project", "place", "args_raw"])
    );
    assert_eq!(
        sub_frame["place"]["project"],
        json!({"One": sub_frame["project"]})
    );
    assert_eq!(sub_frame["place"]["world"], root["place"]["world"]);
    assert_eq!(
        home.owner_at(&root["place"], "scope.read_rooms", Value::Null)
            .as_array()
            .expect("rooms list")
            .len(),
        rooms_before,
        "project_frame must write nothing"
    );

    // Submit signed `args_raw` to `project.start`.
    let started = output(home.ask(
        "call",
        json!({
            "verb": "project.start",
            "args_raw": sub_frame["args_raw"],
            "call": door::fresh_name(),
        }),
    ));
    assert_eq!(started["project"], sub_frame["project"]);
    let sub_home_room = started["home_room"].clone();
    assert!(sub_home_room.is_string(), "{started}");

    let sub_seats = read_seats(&home, &sub_frame["place"], &sub_frame["project"]);
    assert_eq!(sub_seats.lead, Some(sub_lead_id));
    assert_eq!(sub_seats.board, vec![owner_id]);
    assert_eq!(sub_seats.members, sorted_people(&[owner_id, sub_lead_id]));
    assert_eq!(sub_seats.parents, vec![parent_project_id]);

    let rooms_after = home.owner_at(&root["place"], "scope.read_rooms", Value::Null);
    let rooms_after_list = rooms_after.as_array().expect("rooms list");
    assert_eq!(rooms_after_list.len(), rooms_before + 1, "{rooms_after}");
    assert!(
        rooms_after_list
            .iter()
            .any(|r| r["room"] == sub_home_room && r["place"] == sub_frame["place"]),
        "{rooms_after}"
    );

    // Link the real Scope home room to the nested subproject.
    let linked = home.owner_at(
        &sub_frame["place"],
        "scope.link_room_project",
        json!({"room": sub_home_room, "project": sub_frame["project"]}),
    );
    assert_eq!(linked["room"], sub_home_room);
    assert_eq!(linked["project"], sub_frame["project"]);

    // Parent chain of the nested subproject walks sub -> parent -> root.
    let chain = home.owner_at(
        &sub_frame["place"],
        "project.read_parent_chain",
        sub_frame["project"].clone(),
    );
    assert_eq!(
        chain["ancestors"],
        json!([
            [0, sub_frame["place"]],
            [1, parent_place],
            [2, root["place"]],
        ]),
        "{chain}"
    );

    // Direct children of `division` include `squad`.
    let children = home.owner_at(&parent_place, "project.read_children", parent_id.clone());
    let children_list = children.as_array().expect("children list");
    assert_eq!(children_list.len(), 1, "{children}");
    assert_eq!(children_list[0]["project"], sub_frame["project"]);
    assert_eq!(children_list[0]["name"], json!("squad"));
    assert_eq!(children_list[0]["lead"], sub_lead.id);
    assert_eq!(children_list[0]["home_room"], sub_home_room);

    // Re-framing and re-starting the confirmed nested card is idempotent.
    let reframed = frame_result(&home, json!({"card": sub_card_id}));
    assert_eq!(reframed["project"], sub_frame["project"]);
    assert_eq!(reframed["place"], sub_frame["place"]);
    let repeated = output(home.ask(
        "call",
        json!({
            "verb": "project.start",
            "args_raw": reframed["args_raw"],
            "call": door::fresh_name(),
        }),
    ));
    assert_eq!(repeated, started);
    assert_eq!(
        home.owner_at(&root["place"], "scope.read_rooms", Value::Null)
            .as_array()
            .expect("rooms list")
            .len(),
        rooms_before + 1
    );
}
