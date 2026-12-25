//! `room.threads` at the door the app stands at, the WebSocket's on loopback: a room's threads, each with its state, its
//! last message, its counts and the project it became, and how many of them are not quiet.

use host_node::door::OwnKey;
use host_node::door::ws_client::Wire;
use host_node::door::ws_client::sub::Event;
use pack_room_participation::thread_liveness::LIVENESS_FOLD_CEILING;
use proofs_host::program::{Home, PATIENCE, Seat, output, task, with};
use proofs_host::projects::Projects;
use proofs_host::sessions::Room;
use proofs_host::threads::{passed, reply};
use serde_json::{Value, json};
use std::net::TcpStream;

const PACKS: &[&str] = &["talk", "tasks", "dispatch", "room"];

/// The app of one person on one connection, with this room open in it.
struct App {
    wire: Wire<TcpStream>,
    key: OwnKey,
    room: Room,
}

impl App {
    fn of(home: &Home, who: &Seat, room: &Room) -> App {
        App {
            wire: home.connect_ws(who, &home.ws_door(), Some("https://app.example")),
            key: who.key(),
            room: room.clone(),
        }
    }

    fn asked(&self, after: &Value) -> Vec<u8> {
        let args = json!({"room": self.room.id, "after": after, "rows": null});
        let read = json!({"verb": "room.threads", "place": self.room.place, "args": args});
        read.to_string().into_bytes()
    }

    /// The page after this one's end, or the first.
    fn page(&mut self, after: &Value) -> Value {
        let asked = self.asked(after);
        let line = self.wire.call(&self.key, 1, &asked);
        output(serde_json::from_slice(&line.expect("the door answers")).expect("its JSON"))
    }

    fn threads(&mut self) -> Value {
        self.page(&Value::Null)
    }

    /// The first page, told again whenever it changes ([`App::told`]).
    fn subscribes(&mut self) {
        let asked = self.asked(&Value::Null);
        let opened = self.wire.open_sub(&self.key, 1, &asked);
        opened.expect("the subscription is asked for");
    }

    fn told(&mut self) -> Value {
        match self.wire.next_timeout(PATIENCE) {
            Ok(Some(Event::Sub(told))) => output(told.json().expect("its JSON")),
            other => panic!("the threads, told: {other:?}"),
        }
    }
}

/// The answer that holds these threads and no more, so many of the room's not quiet.
fn all(threads: &[&Value], not_quiet: u64) -> Value {
    json!({"threads": threads, "not_quiet": not_quiet, "next": null, "tasks_unreadable": 0})
}

#[test]
fn a_room_of_three_threads_lists_them_active_waiting_and_quiet_with_its_project_and_right_counts() {
    let home = Projects::with(PACKS);
    let (lead, mia) = (home.stand_in("lead"), home.person("mia"));
    let room = home.room_at(&home.place, &[&mia]);
    let begins = |words| home.says_in(&room, None, words).turn;
    let [roof, walls, garden] = ["The roof?", "The walls?", "The garden?"].map(begins);
    let told = |root: &Value, replies: &[&str]| {
        let said = replies
            .iter()
            .map(|words| home.says_in(&room, Some(root), words).at);
        said.last().expect("a reply")
    };
    // A task made from the thread that hangs on this turn.
    let gives = |line, root: &Value, to: &Value| {
        let of = json!({"origin": root, "assignee": to});
        home.owner("tasks.create", with(&task(line), of))["task"].take()
    };

    // The garden became a project: the work that goes on there does not keep its thread here.
    let garden_at = told(
        &garden,
        &["Beds first.", "Then a path.", "It is a project."],
    );
    gives("Dig the beds", &garden, &Value::Null);
    let project = home.starts("the garden", "beds and a path", &lead, &[&home.root()]);
    let born = json!({"room": project.room, "origin": garden});
    home.owner_at(&project.place, "talk.room.link_origin", born);
    // Of the walls' two tasks one waits for the roof's, and mia has the other.
    let walls_at = told(&walls, &["Lime.", "Two coats."]);
    let roof_at = told(&roof, &["Slate."]);
    let slates = gives("Lay the slates", &roof, &Value::Null);
    let limes = gives("Lime the walls", &walls, &Value::Null);
    home.owner("tasks.take", json!({"task": limes}));
    home.owner("tasks.wait", json!({"task": limes, "on": [slates]}));
    gives("Choose the lime", &walls, &mia.id);

    let active = json!({
        "root": roof, "place": null, "state": "Active", "last_message_at": roof_at,
        "replies": 1, "open_tasks": 1, "waits": 0, "project": null,
    });
    let waiting = json!({
        "root": walls, "place": null, "state": "Waiting", "last_message_at": walls_at,
        "replies": 2, "open_tasks": 2, "waits": 2, "project": null,
    });
    let quiet = json!({
        "root": garden, "place": null, "state": "Quiet", "last_message_at": garden_at,
        "replies": 3, "open_tasks": 0, "waits": 0, "project": project.id,
    });
    let mut app = App::of(&home, &home.device, &room);
    assert_eq!(app.threads(), all(&[&active, &waiting, &quiet], 2));

    // By pages: as many threads as the Setting lets one hold, and the count is the whole room's on each.
    home.set("room.threads.page_max", json!({"Int": 2}));
    let first = app.threads();
    assert_eq!(first["threads"], json!([active, waiting]));
    assert_eq!(first["not_quiet"], 2);
    assert_eq!(app.page(&first["next"]), all(&[&quiet], 2));
}

#[test]
fn a_subscription_to_the_threads_read_is_pushed_when_a_reply_lands_in_a_quiet_thread() {
    let home = Home::with(PACKS);
    let room = home.room_at(&home.place, &[]);
    let root = home.says_in(&room, None, "Is the gate painted?").turn;
    let before = home.says_in(&room, Some(&root), "On Friday.").at;
    // Its task was done and nobody has written since.
    let made = with(&task("Paint the gate"), json!({"origin": root}));
    let made = home.owner("tasks.create", made)["task"].take();
    home.owner("tasks.take", json!({"task": made}));
    let done = json!({
        "task": made, "attempt": null, "result": "Painted.", "behind": null, "judged": null,
    });
    passed(&home.owner_act(&home.place, "tasks.finish", done));
    let reads = |state: &str, at: u64, replies: u64| {
        json!({
            "root": root, "place": null, "state": state, "last_message_at": at,
            "replies": replies, "open_tasks": 0, "waits": 0, "project": null,
        })
    };

    let mut app = App::of(&home, &home.owner_key("device"), &room);
    app.subscribes();
    assert_eq!(app.told(), all(&[&reads("Quiet", before, 1)], 0));
    let after = home
        .says_in(&room, Some(&root), "It dripped on the path.")
        .at;
    assert_eq!(app.told(), all(&[&reads("Active", after, 2)], 1));
}

#[test]
fn somebody_outside_a_private_thread_sees_it_neither_in_the_list_nor_in_the_count() {
    let home = Home::with(PACKS);
    let seats = ["mia", "bob"].map(|name| home.person(name));
    let [mia, bob] = &seats;
    let room = home.room_at(&home.place, &[mia, bob]);
    let root = home.says_in(&room, None, "Where does the key hang?").turn;
    home.says_in(&room, Some(&root), "By the door.");
    let apart = home.private_thread(&room, &[mia]);
    // The same Grants for both, at the thread's own place too: bob is outside by its roster alone.
    for seat in &seats {
        home.member(seat);
        home.member_at(seat, &apart);
    }
    let [mut mias, mut bobs] = [mia, bob].map(|who| App::of(&home, who, &room));
    let open = bobs.threads();
    assert_eq!(open["threads"].as_array().map(Vec::len), Some(1), "{open}");
    assert_eq!(open["not_quiet"], 1);
    assert_eq!(mias.threads(), open);

    let word = reply(&room, &root, "It hangs in the shed now.");
    let said = home.call_as(mia, &apart, "talk.turn.post", word);
    let at = said["result"]["receipt"]["at"].clone();
    output(said);
    let hers = json!({
        "root": root, "place": apart, "state": "Active", "last_message_at": at,
        "replies": 1, "open_tasks": 0, "waits": 0, "project": null,
    });
    assert_eq!(mias.threads(), all(&[&hers, &open["threads"][0]], 2));
    assert_eq!(bobs.threads(), open);
}

#[test]
fn a_room_past_the_folds_ceiling_is_answered_not_refused() {
    let (talk, others) = PACKS.split_at(1);
    let mut home = Home::with(talk);
    let room = home.room_at(&home.place, &[]);
    let root = home
        .says_in(&room, None, "Where does the long way lead?")
        .turn;
    let last = home.says_in(&room, Some(&root), "On.");
    home.replies_again(&root, &last.turn, LIVENESS_FOLD_CEILING - 1);
    // They come after the replies, and hear none of them.
    others.iter().for_each(|pack| home.install(pack));
    let made = with(&task("Walk the last mile"), json!({"origin": root}));
    home.owner("tasks.create", made);

    let long = json!({
        "root": root, "place": null, "state": "Active", "last_message_at": last.at,
        "replies": LIVENESS_FOLD_CEILING, "open_tasks": 1, "waits": 0, "project": null,
    });
    let mut app = App::of(&home, &home.owner_key("device"), &room);
    assert_eq!(app.threads(), all(&[&long], 1));
}
