//! The kit's pages: one read of the rooms a person may see, each with what stands there, and private links
//! to a fixed version of a deliverable. A room, a note or a file the reader may not see is not named, not
//! counted and moves nothing; and a link serves its own version until its access is taken back.
use proofs_host::kit::{Kit, Reply, artifact, cases, list, put};
use proofs_host::program::{Seat, note, text, with};
use serde_json::{Value, json};

/// Who reads: the Owner at his door, or a seat.
type Reader<'a> = Option<&'a Seat>;
/// A place inside the home's world, and the Owner's room there.
type Lane = (Value, Value);

struct Desk {
    kit: Kit,
    focus: Value,
}

impl Desk {
    fn told(&self, reader: Reader, op: &str, frame: &Value, answers: &[&str]) -> Reply {
        let kit = &self.kit;
        let owner = Seat {
            id: kit.first_person().clone(),
            folder: "".into(),
        };
        let seat = reader.unwrap_or(&owner);
        let mut command = kit.command(seat, op, &Value::Null);
        if reader.is_none() {
            command.env("ONEIRON_DOOR", &kit.door);
        }
        let (frame, release) = (
            put(frame, "/lead", seat.id.clone()),
            frame["revision"].to_string(),
        );
        kit.heard(command, &frame, |ask| {
            format!("{}\n", answers.get(ask).unwrap_or(&&*release))
        })
    }

    fn run(&self, reader: Reader, op: &str, frame: &Value) -> Reply {
        self.told(reader, op, frame, &[])
    }

    fn frame(&self, note: &Value, pin: &Value, input: Value) -> Value {
        let nobody = Seat {
            id: Value::Null,
            folder: "".into(),
        };
        let (about, settings) = (
            json!({"note":note, "pin":pin}),
            json!({"desk":{"stale_hours":24}}),
        );
        self.kit
            .frame(&nobody, &self.focus, "read", &about, settings, input)
    }

    /// A place of one relationship with a room of these seats in it.
    fn lane(&self, about: &Seat, seats: &[&Seat]) -> Lane {
        let place = with(&self.kit.place, json!({"relationship":{"One":about.id}}));
        let room = self.kit.owner_at(&place, "scope.make_room", Value::Null);
        for seat in seats {
            let add = json!({"room":room, "who":seat.id, "history":"Full", "role":null});
            self.kit.owner_at(&place, "scope.add_to_room", add);
        }
        (place, room)
    }

    fn says(&self, seat: &Seat, (place, room): &Lane, words: &str, addressed: Value, end: &str) {
        let turn = json!({"placing":{"room":room, "thread":null, "head":null, "answers":null, "addressed":addressed,
            "once_for":null, "continues":null, "regenerates":null, "started_session":null},
            "parts":[{"text":words, "quote":null}], "end":end});
        self.kit.by_at(seat, place, "talk.turn.post", turn);
    }

    /// The Owner's file: a new one, or the next version of one.
    fn upload(&self, place: &Value, file: &Value, bytes: &str) -> Value {
        let file = json!({"file":file, "name":"CANARY.txt", "media_type":"text/plain", "bytes":bytes.as_bytes(),
            "fork_from":null, "made_from":null});
        self.kit.owner_at(place, "artifacts.upload", file)
    }

    /// The frame a link to a file's first version is asked for in, and the one that reads by a link.
    fn link(&self, file: &Value) -> Value {
        let input = json!({"artifact":artifact(&file["file"]), "version":1, "hash":file["hash"]});
        self.frame(&file["file"], &json!(1), input)
    }

    fn range(&self, link: &Value, asked: &Value, from: u64) -> Value {
        put(asked, "/input", json!({"link":link, "from":from, "len":8}))
    }
}

fn lane<'a>(reply: &'a Reply, at: &Lane) -> &'a Value {
    let mut lanes = list(&reply.refs).iter();
    lanes
        .find(|lane| lane["room"] == at.1)
        .unwrap_or_else(|| panic!("no lane: {}", reply.refs))
}

/// The refusal says nothing of what it withholds.
#[track_caller]
fn withheld(reply: Reply) {
    assert!(!format!("{} {}", reply.reason, reply.refs).contains("CANARY"));
    reply.is("refused");
}

#[test]
fn kit_piece() {
    let kit = Kit::new(
        "pages",
        &["notes", "talk", "tasks", "artifacts", "views", "gpu"],
    );
    let seats = ["ben", "busy", "waiting", "blocked", "CANARY-peer"];
    let [ben, busy, waiting, blocked, hidden] = seats.map(|label| kit.member_seat(label));
    let mut desk = Desk {
        kit,
        focus: Value::Null,
    };
    let focus = desk.lane(&ben, &[&ben]);
    desk.focus = focus.1.clone();
    let [at_busy, at_waiting, at_blocked] =
        [&busy, &waiting, &blocked].map(|peer| desk.lane(peer, &[&ben, peer]));
    let secret = desk.lane(&hidden, &[&hidden]);
    let kit = &desk.kit;
    desk.says(&busy, &at_busy, "compiling", json!([]), "Incomplete");
    desk.says(
        &waiting,
        &at_waiting,
        "need a signoff",
        json!([{"Person":kit.first_person()}]),
        "Complete",
    );
    desk.says(&hidden, &secret, "CANARY words", json!([]), "Complete");
    let [task, on] = ["ship", "upstream"].map(|line| kit.task_at(&blocked, &at_blocked.0, line));
    kit.by_at(&blocked, &at_blocked.0, "tasks.take", json!({"task":task}));
    let report = json!({"task":task, "text":"blocked on upstream", "blocked_on":[on]});
    kit.by_at(&blocked, &at_blocked.0, "tasks.report", report);
    let source = kit.note(
        "observation",
        "Status Source",
        "desk status source note",
        &["status"],
    );
    let overrides = json!({"overrides":{"level":"writer_only", "extraction":null, "retention":null, "archive_after_days":null}});
    let private = with(
        &note("diary", "Owner Private Strategy", "CANARY plan", &[]),
        overrides,
    );
    let private = kit.owner("notes.create", private);
    let paused = "updated_at: 9999999999999\nlabel: paused\nline: paused pending vendor key";
    let paused = kit.owner_at(
        &focus.0,
        "notes.create",
        note("observation", "Focus", paused, &["override"]),
    );
    let rooms = json!([at_waiting.1, secret.1, focus.1, at_blocked.1, at_busy.1]);
    let input = json!({"rooms":rooms, "override":{"note":paused["note"], "pin":paused["pin"]}, "pages":["Owner Private Strategy"]});
    let frame = desk.frame(&source["note"], &source["pin"], input);

    // Nothing is read without the release, for another vault, or from a source at another pin.
    for answer in ["stop", "\"wrong-pin\"", "{not-json"] {
        assert_eq!(
            desk.told(None, "status", &frame, &[answer])
                .is("refused")
                .gos,
            1
        );
    }
    for [pointer, value] in cases(
        json!([["/phase", "write"], ["/vault", kit.status["machine"]], ["/revision", private["pin"]],
        ["/settings", {"desk":{"stale_hours":-1}}]]),
    ) {
        desk.run(None, "status", &put(&frame, text(&pointer), value))
            .is("refused");
    }
    // The Owner sees every room, a blocked one first, each with what stands there by the vault's clock.
    let seen = desk.run(None, "status", &frame).is("done");
    assert_eq!(
        (list(&seen.refs).len(), &seen.refs[0]["room"]),
        (5, &at_blocked.1)
    );
    for (at, status) in [
        (&at_busy, "busy"),
        (&at_waiting, "waiting"),
        (&at_blocked, "blocked"),
        (&focus, "idle"),
    ] {
        assert_eq!(lane(&seen, at)["status"], status);
    }
    let own = lane(&seen, &focus);
    assert_eq!(
        (&own["label"], &own["override_line"]),
        (&json!("paused"), &json!("paused pending vendor key"))
    );
    assert!(own["override_stamp_ms"].as_u64().unwrap() < 9_999_999_999_999);
    let page = |reply: &Reply| {
        let pages = &lane(reply, &focus)["read"]["directory"]["pages"];
        list(pages)
            .iter()
            .find(|page| page["name"] == "Owner Private Strategy")
            .unwrap()["label"]
            .clone()
    };
    assert_eq!(page(&seen), "present");
    let old = desk.run(
        None,
        "status",
        &put(&frame, "/settings/desk/stale_hours", json!(0)),
    );
    assert_eq!(lane(&old, &at_busy)["status"], "stale");
    // Ben is not told of the room, the peer or the note he may not see, nor by the order of the rest.
    let his = desk.run(Some(&ben), "status", &frame).is("done");
    let told = his.refs.to_string();
    assert!(
        !told.contains("CANARY")
            && !told.contains(text(&secret.1))
            && !told.contains(text(&hidden.id))
    );
    let order = |reply: &Reply| -> Vec<_> {
        list(&reply.refs)
            .iter()
            .map(|lane| lane["room"].clone())
            .collect()
    };
    let others: Vec<_> = order(&seen)
        .into_iter()
        .filter(|room| *room != secret.1)
        .collect();
    assert_eq!((order(&his), page(&his)), (others, json!("absent")));
    withheld(desk.run(
        Some(&ben),
        "status",
        &put(&frame, "/room", secret.1.clone()),
    ));

    // A link names one version of one file and nothing of its content, and serves it over a later draft.
    let file = desk.upload(&kit.place, &Value::Null, "CANARY_ORIGINAL_V1");
    let asked = desk.link(&file);
    withheld(desk.run(
        None,
        "link",
        &put(&asked, "/input/hash", json!("00".repeat(32))),
    ));
    withheld(desk.told(None, "link", &asked, &["1.0"]));
    let link = desk.run(None, "link", &asked).is("done").refs;
    assert!(!link.to_string().contains("CANARY"));
    let link = &link[0]["link"];
    desk.upload(&kit.place, &file["file"], "CANARY_EDITED_V2");
    let edited = put(&asked, "/revision", json!(2));
    let range = desk
        .run(None, "range", &desk.range(link, &edited, 7))
        .is("done");
    assert_eq!(
        (&range.refs[0]["bytes"], &range.refs[0]["version"]),
        (&json!(b"ORIGINAL"), &json!(1))
    );
    withheld(desk.run(None, "range", &desk.range(link, &asked, 9999)));
    withheld(desk.run(
        None,
        "range",
        &desk.range(&json!("oneiron://private/deliverable/not!"), &asked, 0),
    ));
    // Neither a link nor its bytes for who may not read the file; archived, or its pointer taken back, for
    // nobody any more.
    let outsider = kit.seat("outsider");
    kit.grant(&focus.0, &outsider, "artifacts.read");
    withheld(desk.run(
        Some(&outsider),
        "link",
        &desk.link(&desk.upload(&secret.0, &Value::Null, "CANARY_SECRET")),
    ));
    withheld(desk.run(Some(&outsider), "range", &desk.range(link, &edited, 0)));
    kit.owner(
        "artifacts.version.archive",
        json!({"file":file["file"], "version":1}),
    );
    withheld(desk.run(None, "range", &desk.range(link, &edited, 0)));
    let shown = desk.upload(&kit.place, &Value::Null, "CANARY_PUBLISHED");
    let artifact = artifact(&shown["file"]);
    let publish =
        json!({"artifact":artifact, "version":1, "pointer":"Published", "tier":"Private"});
    kit.owner("artifacts.publish", publish);
    let asked = desk.link(&shown);
    let link = desk.run(None, "link", &asked).is("done").refs[0]["link"].take();
    desk.run(None, "range", &desk.range(&link, &asked, 0))
        .is("done");
    kit.owner(
        "artifacts.unpublish",
        json!({"artifact":artifact, "pointer":"Published"}),
    );
    withheld(desk.run(None, "range", &desk.range(&link, &asked, 0)));
}
