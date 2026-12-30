//! The board and the start at the door, as a harness without a hook gets them from `oneiron mcp --start-at-door`.
use proofs_host::mcp::page;
use proofs_host::program::{Home, task, with};
use proofs_host::seats::id;
use serde_json::{Value, json};

/// The board comes whole with `initialize` and as changes in the next reply, the start once more in that first reply.
#[test]
fn mcp_task_board() {
    let home = Home::with(&["tasks", "board"]);
    home.never_ask();
    let seat = home.seat("reader");
    home.member(&seat);
    let args = with(&task("Inspect the sails"), json!({"open_to_take": true}));
    let task = home.by(&seat, "tasks.create", args)["task"].clone();

    home.owner("tasks.take", json!({ "task": task }));

    let mut mcp = home.mcp(&seat, &["--start-at-door"]);
    let init = mcp.result("initialize", json!({}));
    let shown = init["board"]["keyframe"].as_str().unwrap();
    assert!(
        shown.contains("Inspect the sails")
            && init["instructions"]
                .as_str()
                .unwrap()
                .contains("Inspect the sails")
    );

    let done =
        json!({"task": task, "attempt": null, "result": "checked", "behind": null, "judged": null});
    home.owner("tasks.finish", done);
    let small = json!({"args": "vault.crypto_policy"});
    let first = mcp.call("setting_read", small.clone())["structuredContent"].take();
    assert_eq!(first["board"]["run"], init["board"]["run"]);
    assert_eq!(first["board"]["keyframe"], "");
    let change = json!({"key": format!("tasks:{}", task.as_str().unwrap()), "line": "Done"});
    assert_eq!(first["board"]["changes"], json!([change]));
    assert!(first["start_at_the_door"].is_string());
    let second = mcp.call("setting_read", small)["structuredContent"].take();
    assert_eq!(
        (&second["board"], &second["start_at_the_door"]),
        (&Value::Null, &Value::Null)
    );
}

#[test]
fn mcp_board_shows_turns_that_address_the_seat() {
    for with_tasks in [true, false] {
        let home = if with_tasks {
            Home::with(&["tasks", "talk", "board"])
        } else {
            Home::with(&["talk", "board"])
        };
        home.never_ask();
        let seat = home.seat("reader");
        home.member(&seat);
        if with_tasks {
            let args = with(&task("Check the compass"), json!({"open_to_take": true}));
            home.by(&seat, "tasks.create", args);
        }
        let shared = home.room_at(&home.place, &[&seat]);
        let apart = with(&home.place, json!({"relationship": {"One": id("private")}}));
        let private = home.room_at(&apart, &[]);
        home.tells(&shared, &seat, "Please inspect the rudder");
        let to_owner = json!([{"Person": home.first_person()}]);
        let secret = home.post_at(&apart, &private.id, "Secret helm note", to_owner);
        home.owner_at(&apart, "talk.turn.post", secret);

        let mut mcp = home.mcp(&seat, &["--start-at-door"]);
        let init = mcp.result("initialize", json!({}));
        for text in [&init["board"]["keyframe"], &init["instructions"]] {
            let text = text.as_str().unwrap_or_else(|| {
                let last = home.said_lines("door.call:").pop();
                panic!("missing board text: with_tasks={with_tasks}, {last:?}");
            });
            if with_tasks {
                assert!(text.contains("Check the compass"), "{text}");
            }
            assert!(text.contains("Please inspect the rudder"), "{text}");
            assert!(!text.contains("Secret helm note"), "{text}");
        }

        let update = "Urgent sail update";
        home.tells(&shared, &seat, update);
        let reply = mcp.call("setting_read", json!({"args": "vault.crypto_policy"}));
        let board = reply["structuredContent"]
            .get("board")
            .expect("board update");
        let shows_update = |text: &Value| text.as_str().is_some_and(|s| s.contains(update));
        assert!(
            shows_update(&board["keyframe"])
                || board["delta"]["lines"]
                    .as_array()
                    .is_some_and(|lines| lines.iter().any(|line| shows_update(&line["line"]))),
            "{board}"
        );
    }
}

/// The rest of a long reply that carries the board is given while its reader may still read that board, and no longer.
#[test]
fn a_cursor_of_a_board_ends_with_the_right_to_read_it() {
    let home = Home::with(&["tasks", "board"]);
    home.never_ask();
    let seat = home.seat("reader");
    home.member(&seat);
    let args = with(&task("Inspect the sails"), json!({"open_to_take": true}));
    let task = home.by(&seat, "tasks.create", args)["task"].take();
    home.owner("tasks.take", json!({ "task": task }));
    let mut mcp = home.mcp(&seat, &["--start-at-door", "--reply-budget", "600"]);
    mcp.result("initialize", json!({}));
    let done =
        json!({"task": task, "attempt": null, "result": "checked", "behind": null, "judged": null});
    home.owner("tasks.finish", done);
    let first = mcp.call("setting_read", json!({"args": "vault.crypto_policy"}));
    let cursor = json!({"cursor": page(&first).0.unwrap()});
    assert_eq!(mcp.call("reply_more", cursor.clone())["isError"], false);
    home.owner(
        "people.remove_key",
        json!({"person": seat.id, "key": seat.key().public()}),
    );
    let refused = mcp.call("reply_more", cursor);
    assert_eq!(refused["isError"], true);
    let why = page(&refused).1;
    assert!(why.contains("board no longer readable"), "{why}");
}

/// Exercise the served vault, not a stand-in door: initialize silently omits a
/// refused board. A seat is a named Agent. No check-in or disclosure override.
#[test]
fn a_four_project_agent_gets_the_shared_board_on_mcp_reconnect() {
    use core_pack_api::base::fingerprint::{Id, Purpose};
    use core_pack_api::rows::memory::TABLE_ENTITY;
    use core_pack_api::rows::store::RowKey;
    use proofs_host::program::{Seat, output, read};

    let home = Home::with(&["tasks", "board"]);
    let caller = home.seat("traveller");
    let resident = home.seat("resident");
    let local = home.seat("local");
    let member = home.person("local person");
    let shared = home.start_project("shared");
    let others = ["east", "west", "south"].map(|name| home.start_project(name));
    let outside = home.start_project("outside");
    home.member_at(&caller, &shared);
    for place in &others {
        home.member_at(&caller, place);
    }
    home.member_at(&local, &shared);
    home.member_at(&member, &shared);
    home.owner(
        "grant.give_role",
        json!({"holder": resident.holder(), "role": "member", "reach": "Vault"}),
    );
    // project_frame signs a birth with a real room. Do not make a second one.
    let room_at = |place: &Value| -> Id {
        let rooms = home.owner_at(place, "scope.read_rooms", Value::Null);
        let room = rooms
            .as_array()
            .unwrap()
            .iter()
            .find(|r| r["place"] == *place)
            .unwrap();
        read(&room["room"])
    };
    let room = room_at(&shared);
    let join = |seat: &Seat| {
        home.owner_at(
            &shared,
            "scope.add_to_room",
            json!({"room": room, "who": seat.id, "history": "Full", "role": null}),
        );
    };
    join(&caller);
    let own_task = |seat: &Seat, place: &Value, line: &str| -> RowKey {
        let made = output(home.call_as(seat, place, "tasks.create", task(line)));
        RowKey::by_id(TABLE_ENTITY, read(&made["task"]))
    };
    let pin = |row: &RowKey, reason: &str| {
        home.owner_at(
            &shared,
            "board.room_pin.put",
            json!({"room": room, "row": row, "reason": reason}),
        );
    };
    let shown = own_task(&caller, &shared, "mend the gate");
    let second = own_task(&resident, &shared, "mend the fence");
    pin(&shown, "sharedpin");

    // Connect before the narrower members arrive. Other rooms already exist.
    {
        let mut first = home.mcp_at(&caller, &shared, &[]);
        let init = first.result("initialize", json!({}));
        assert!(
            init["board"]["keyframe"]
                .as_str()
                .unwrap()
                .contains("sharedpin")
        );
    }
    join(&resident);
    join(&local);
    join(&member);

    // The caller can read these three projects; the whole room cannot. The
    // resident can even read the fifth project and a different world.
    let mut hidden = Vec::new();
    let mut ids = vec![
        read::<Id>(&home.place["world"]),
        read(&home.room(&[&resident])),
    ];
    for place in &others {
        let row = own_task(&caller, place, "unsharedtask");
        output(home.call_as(
            &caller,
            place,
            "board.pin.put",
            json!({
                "row": row, "reason": "personalcanary"
            }),
        ));
        pin(&row, "unsharedpin");
        hidden.push(row);
    }
    let fold = json!({"Fold": {"section": "tasks", "note": null, "keep": []}});
    output(home.call_as(
        &caller,
        &others[0],
        "board.layout.set",
        json!({"edits": [fold]}),
    ));
    for place in [&outside, &home.place] {
        let row = own_task(&resident, place, "foreigncanary");
        pin(&row, "foreignpin");
        hidden.push(row);
    }
    for place in others.iter().chain([&outside]) {
        ids.push(room_at(place));
        ids.push(read(&place["project"]["One"]));
    }
    let handle = |row: &RowKey| {
        let purpose = Purpose::new("board.row.handle");
        Id::of(purpose, &[row.table.as_str().as_bytes(), &row.key]).short()
    };
    let clean = |value: &Value| {
        let text = value.to_string();
        for word in [
            "scope.audience_wider",
            "personalcanary",
            "unsharedtask",
            "unsharedpin",
            "foreigncanary",
            "foreignpin",
        ] {
            assert!(!text.contains(word), "{word}: {text}");
        }
        for id in &ids {
            assert!(!text.contains(&id.short()), "{id}: {text}");
            assert!(
                !text.contains(&json!(id.to_stored().to_vec()).to_string()),
                "{id}: {text}"
            );
        }
        for row in &hidden {
            assert!(!text.contains(&handle(row)), "{row:?}: {text}");
            let id = Id::from_stored(&row.key).unwrap();
            assert!(!text.contains(&id.short()), "{row:?}: {text}");
            assert!(
                !text.contains(&json!(row.key).to_string()),
                "{row:?}: {text}"
            );
        }
    };
    for (seat, mine, words) in [
        (&caller, &shown, "mend the gate"),
        (&resident, &second, "mend the fence"),
    ] {
        let mut mcp = home.mcp_at(seat, &shared, &[]);
        let init = mcp.result("initialize", json!({}));
        clean(&init);
        let board = &init["board"];
        assert!(board["frame"].is_string(), "no kept board: {init}");
        let text = board["keyframe"].as_str().expect("initial keyframe");
        assert!(text.contains("sharedpin") && text.contains(words), "{text}");
        assert!(init["instructions"].as_str().unwrap().contains(text));

        // Ask for a new step and inspect both complete answers, including view
        // sources and counts (the initialize projection only carries text).
        let args = json!({"view": "whole", "args": {
            "run": board["run"], "step": board["frame"], "part": "State", "turn": null,
            "message": null, "budget_tokens": null, "base": null, "filler": "tasks",
            "view": {"select": "Turn"}
        }});
        for (tool, keeps) in [("board_frame_build", true), ("board_frame_peek", false)] {
            let reply = mcp.call(tool, args.clone());
            clean(&reply);
            assert_eq!(reply["isError"], false, "{reply}");
            let result = &reply["structuredContent"];
            assert_eq!(result["answer"], "done", "{result}");
            let frame = &result["output"];
            if keeps {
                assert!(frame["frame"].is_string());
                assert_ne!(frame["frame"], board["frame"]);
            } else {
                assert!(frame["frame"].is_null());
            }
            assert_eq!(frame["none"], false);
            let sections = frame["sections"].as_array().expect("sections");
            assert_eq!(sections.len(), 3, "{frame}");
            for (key, row) in [
                ("pins", Some(&shown)),
                ("tasks", Some(mine)),
                ("worlds", None),
            ] {
                let section = sections.iter().find(|s| s["key"] == key).expect(key);
                assert_eq!(section["total"], 1, "{section}");
                assert_eq!(section["lines"].as_array().unwrap().len(), 1, "{section}");
                if let Some(expected) = row {
                    assert_eq!(section["lines"][0]["row"], json!(expected));
                    assert!(
                        frame["state_text"]
                            .as_str()
                            .unwrap()
                            .contains(&handle(expected))
                    );
                } else {
                    let world: Id = read(&shared["world"]);
                    assert_eq!(
                        section["lines"][0]["text"],
                        format!("{} sights=1", world.short())
                    );
                }
            }
        }
    }
}
