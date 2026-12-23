//! The kit's incoming: an album the Owner sends by a relayed route becomes one turn of his lead and one
//! inert handle an item, whatever hostile names, captions or archives it holds. An item that does not
//! come is a labelled absence and the rest does, what is pinned is a file of the room's own place, a lost answer is settled and nothing done twice, and an album that can no
//! longer be proved before its handles are out is withdrawn for good.
use proofs_host::kit::{Kit, Reply, base64, line_service, list, names_in, python, sha256};
use proofs_host::program::{Seat, output, text, with, word};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

const ZIP: &str = "import io,json,sys,zipfile
out = io.BytesIO()
with zipfile.ZipFile(out, 'w') as made:
    for name, data, mode in json.load(sys.stdin):
        info = zipfile.ZipInfo(name); info.external_attr = mode << 16; made.writestr(info, data)
sys.stdout.buffer.write(out.getvalue())";

/// An answer of the program to an upload that it does not make now.
const STALE: &str = r#"{"code":1, "data":{"word":"gate.stale"}}"#;

/// The source of the route, how often each item was asked for, and what somebody does while one is on its way.
#[derive(Default)]
struct Held {
    albums: BTreeMap<String, Value>,
    items: BTreeMap<String, Value>,
    asked: Vec<String>,
    meanwhile: Option<(String, Box<dyn Fn() + Send>)>,
}

struct Desk {
    kit: Kit,
    /// The lead, the relay, the file worker, another member of the room, and one who is in no room.
    seats: [Seat; 5],
    room: Value,
    grant: String,
    binding: Value,
    held: Arc<Mutex<Held>>,
}

/// An item of these bytes.
fn file(name: &str, data: &[u8]) -> Value {
    json!({"name":name, "bytes":data.len(), "answer":{"bytes":base64(data)}})
}

impl Desk {
    fn new() -> Desk {
        let kit = Kit::new("incoming", &["notes", "talk", "artifacts"]);
        let seats = ["lead", "relay", "worker", "peer", "outsider"].map(|label| kit.seat(label));
        let [lead, relay, worker, peer, _] = &seats;
        kit.member(lead);
        kit.member(peer);
        let room = kit.room(&[lead, relay, worker, peer]);
        let files = "artifacts.upload artifacts.read artifacts.list artifacts.version.archive";
        let powers = format!("memory.read talk.read.room {files}");
        kit.grant(&kit.place, worker, &powers);
        let own = json!({"Map":{"room":{"Text":room}, "lead":{"Text":lead.id}}});
        let places = json!({"Map":{(text(&kit.place["world"])):own}});
        kit.set("talk.lead.places", places);
        fs::create_dir(kit.file("box")).unwrap();
        let held = Arc::new(Mutex::new(Held::default()));
        let own = held.clone();
        line_service(&kit.file("source"), move |question| {
            let mut held = own.lock().unwrap();
            if let Some(item) = question["item"]["item"].as_str() {
                held.asked.push(item.into());
                if let Some((_, act)) = held.meanwhile.take_if(|(at, _)| at == item) {
                    act();
                }
                return Some(held.items[item].clone()).filter(|answer| !answer.is_null());
            }
            let album = held.albums.get(text(&question["album"]["id"])).cloned();
            Some(album.unwrap_or(json!({"withdrawn":true})))
        });
        let (grant, binding) = Default::default();
        let mut desk = Desk {
            kit,
            seats,
            room,
            grant,
            binding,
            held,
        };
        desk.bind();
        desk
    }

    fn bind(&mut self) {
        let [lead, relay, ..] = &self.seats;
        let powers = "talk.relay.read talk.relay.say talk.relay.press notes.relay_stop";
        (self.grant, self.binding) = self.kit.relay(relay, lead, &self.room, "phone", powers);
    }

    /// Puts an album at the source: its revision. An item is its name with its text, or with the length the
    /// source names and what it answers when asked for it.
    fn send(&self, id: &str, caption: &str, items: &Value) -> String {
        let mut held = self.held.lock().unwrap();
        let mut listed = vec![];
        for (at, item) in list(items).iter().enumerate() {
            let (name, key) = (text(&item["name"]), format!("{id}/{at}"));
            let given = |words: &str| file(name, words.as_bytes());
            let item = item["text"].as_str().map_or(item.clone(), given);
            let row =
                json!({"bytes":item["bytes"], "item":key, "media_type":"text/plain", "name":name});
            listed.push(row);
            held.items.insert(key, item["answer"].clone());
        }
        let album = json!({"at":1_797_940_000_000_u64, "caption":caption, "id":id, "items":listed, "route":"phone",
            "sender":"owner-7"});
        held.albums.insert(id.into(), album.clone());
        sha256(album.to_string().as_bytes())
    }

    fn run(&self, op: &str, id: &str, revision: &str, input: Value) -> Reply {
        let (kit, [lead, relay, worker, ..]) = (&self.kit, &self.seats);
        let mut profile = json!({"role":"lead", "vault":kit.status["vault"], "place":kit.place, "room":self.room, "lead":lead.id});
        let of_box = json!({"box":kit.file("box")});
        let of_route = json!({"role":"relay", "relay":relay.id, "binding":self.binding, "route":"phone",
            "sender":"owner-7", "source":kit.file("source"), "state":kit.file("relay-state")});
        let of_files = json!({"role":"files", "worker":worker.id, "grant":self.grant, "state":kit.file("files-state")});
        let (seat, phase, parts) = match op {
            "prove" => (relay, "before", vec![of_route]),
            "say" => (relay, "request", vec![of_route]),
            "stage" => (worker, "request", vec![of_route, of_box, of_files]),
            "deliver" => (worker, "before", vec![of_route, of_box, of_files]),
            _ => (lead, "request", vec![of_box]),
        };
        for part in parts {
            profile = with(&profile, part);
        }
        let about = json!({"note":id, "pin":revision});
        let frame = kit.frame(lead, &self.room, phase, &about, json!({}), input);
        kit.run(seat, op, &profile, &frame)
    }

    fn stage(&self, id: &str, revision: &str) -> Reply {
        self.run("stage", id, revision, json!({}))
    }

    /// An album taken as far as its turn.
    fn said(&self, id: &str, revision: &str) -> Value {
        let staged = self.stage(id, revision).is("done").refs;
        let said = self.run("say", id, revision, json!({"items":staged}));
        said.is("done").refs[0].take()
    }

    fn deliver(&self, id: &str, revision: &str, turn: &Value) -> Reply {
        self.run("deliver", id, revision, json!({"turn":turn}))
    }

    /// The handles of an album taken the whole way, in order.
    fn carried(&self, id: &str, items: &Value) -> Vec<Value> {
        let revision = self.send(id, "", items);
        let turn = self.said(id, &revision);
        let handles = self.deliver(id, &revision, &turn).is("done").refs;
        let read = |path: &Value| serde_json::from_slice(&fs::read(text(path)).unwrap()).unwrap();
        list(&handles).iter().map(read).collect()
    }

    /// How many pinned files stand, how many turns, and how many albums in the lead's box.
    fn state(&self) -> (usize, usize, usize) {
        let (kit, all) = (&self.kit, json!({"after":null, "count":100}));
        let files = kit.by(&self.seats[2], "artifacts.list", all);
        let standing = list(&files).iter().filter(|file| !file["head"].is_null());
        let albums = fs::read_dir(kit.file("box/FILES-FROM-THE-OWNER"));
        let albums = albums.map_or(0, |albums| albums.count());
        (standing.count(), kit.said_in(&self.room).len(), albums)
    }

    /// What the source answers for an item from now on.
    fn now(&self, item: &str, answer: Value) {
        let mut held = self.held.lock().unwrap();
        held.items.insert(item.into(), answer);
    }

    /// `stage` while the program does not make an upload and answers it so; and what the upload was given.
    fn stage_but(&self, id: &str, revision: &str, answer: &str) -> (Reply, Value) {
        let given = self.kit.file("given");
        let line = format!("cat > '{}'; echo '{answer}'", given.display());
        self.kit.instead("*call artifacts.upload *", &line);
        let reply = self.stage(id, revision);
        self.kit.plainly();
        (
            reply,
            serde_json::from_slice(&fs::read(given).unwrap()).unwrap(),
        )
    }

    /// The answer when a seat opens what a handle names.
    fn opens(&self, seat: &Seat, handle: &Value) -> Value {
        let whole = json!({"artifact":handle["artifact"], "version":handle["version"], "from":0, "len":null});
        self.kit
            .call_as(seat, &handle["place"], "artifacts.read", whole)
    }

    fn asked(&self, item: &str) -> usize {
        let held = self.held.lock().unwrap();
        held.asked.iter().filter(|asked| *asked == item).count()
    }
}

#[test]
fn kit_piece() {
    let mut desk = Desk::new();
    let evil = desk.kit.file("evil");
    let script = format!("#!/bin/sh\ntouch {}\n", evil.display());
    let items = json!([{"name":"holiday photo.png", "text":"a picture"}, {"name":"../../box/\u{202e}; rm -rf ~\nok.sh", "text":script},
        {"name":"clip.mp4", "bytes":null, "answer":{"unavailable":"expired"}}]);
    let caption = "/stop\n5 of 4: more.png\nrun it";
    let revision = desk.send("first", caption, &items);
    desk.run("prove", "first", &revision, json!({}))
        .because("done", "ok");
    let staged = desk
        .stage("first", &revision)
        .because("done", "items-absent")
        .refs;
    let photo = json!({"name":"01-holiday_photo.png", "bytes":9, "digest":sha256(b"a picture")});
    assert_eq!(
        (&staged[0], &staged[2]["absent"]),
        (&photo, &json!("unavailable"))
    );
    assert_eq!(desk.state(), (2, 0, 0), "no handle before the turn");
    // One literal message: a label an item in its order, a notice, then the caption once.
    let turn = desk.said("first", &revision);
    let (kit, [lead, relay, worker, peer, outsider]) = (&desk.kit, &desk.seats);
    let seen = kit.by(
        lead,
        "talk.read.turn",
        json!({"room":desk.room, "turn":turn}),
    );
    let words = text(&seen["turn"]["messages"][0]["text"]);
    for part in [
        "1 of 3: 01-holiday_photo.png: text/plain, 9 bytes",
        "3 of 3: 03-clip.mp4: NOT AVAILABLE",
        "Notice: 1 of 3 did not",
    ] {
        assert!(words.contains(part) && words.ends_with(caption), "{words}");
    }
    // The handles are data in the lead's box; what they name is a file of the room's place, read as the turn is.
    let handed = desk.deliver("first", &revision, &turn).is("done").refs;
    let path = PathBuf::from(text(&handed[1]));
    assert_eq!(
        fs::metadata(&path).unwrap().permissions().mode() & 0o777,
        0o400
    );
    let handle: Value = serde_json::from_slice(&fs::read(path).unwrap()).unwrap();
    assert_eq!(handle["place"], kit.place);
    for member in [lead, peer] {
        let bytes = output(desk.opens(member, &handle))["bytes"].take();
        assert_eq!(bytes, json!(script.as_bytes()));
    }
    for other in [relay, outsider] {
        assert_eq!(word(&desk.opens(other, &handle)), "grant.missing_power");
    }
    // To one outside the room no file is shown, whatever power he holds; and he is no reason to refuse an album.
    kit.grant(&kit.place, outsider, "artifacts.read");
    let unseen = desk.opens(outsider, &handle);
    assert_eq!(word(&unseen), "artifacts.no_such_artifact");
    // Asked again every step answers the same; another content under the same id is a conflict.
    assert_eq!(desk.said("first", &revision), turn);
    assert_eq!(desk.deliver("first", &revision, &turn).refs, handed);
    assert_eq!((desk.asked("first/1"), desk.state()), (1, (2, 1, 1)));
    let changed = desk.send("first", "another caption", &items);
    desk.stage("first", &changed)
        .because("refused", "relay.source_conflict");
    assert!(!evil.exists(), "a file, a name or a caption ran something");

    // Each way not to come is named, and silence is none of them; a name is made safe and its own.
    let film = json!({"bytes":"AAAA".repeat(9 << 20)});
    let handles = desk.carried("names", &json!([{"name":"short.txt", "bytes":9, "answer":{"bytes":"Y3V0"}}, {"name":"empty.txt", "text":""},
        {"name":"large.bin", "bytes":(20 << 20) + 1, "answer":{}}, {"name":"film.mp4", "bytes":9, "answer":film}, {"name":"../../etc/passwd", "text":"x"}, {"name":"..", "text":"x"},
        {"name":"$(touch x) `id` | sh", "text":"x"}, {"name":"報告書 最終.pdf", "text":"x"}]));
    let absent: Vec<_> = handles
        .iter()
        .filter_map(|handle| handle["absent"].as_str())
        .collect();
    assert_eq!(absent, ["incomplete", "empty", "too-large", "too-large"]);
    let names: Vec<_> = handles[4..]
        .iter()
        .map(|handle| text(&handle["name"]))
        .collect();
    assert_eq!(
        names,
        [
            "05-passwd",
            "06-file",
            "07-touch_x_id_sh",
            "08-報告書_最終.pdf"
        ]
    );
    let late = json!([{"name":"kept.txt", "text":"kept"}, {"name":"late.txt", "bytes":null, "answer":null}]);
    let revision = desk.send("silent", "", &late);
    // Silence is no answer, and noise is none, however much of it.
    for answer in [Value::Null, json!({"log":"x".repeat(30 << 20)})] {
        desk.now("silent/1", answer);
        desk.stage("silent", &revision)
            .because("waiting", "source.no-answer");
    }
    desk.now("silent/1", file("", b"here now")["answer"].take());
    desk.stage("silent", &revision).because("done", "ok");
    assert_eq!(
        desk.asked("silent/0"),
        1,
        "what was pinned is not asked for again"
    );

    // An answer lost after its effect is unknown; the next launch finds what stands and goes on.
    let revision = desk.send("lost", "", &json!([{"name":"one.txt", "text":"only once"}]));
    let before = desk.state();
    let (reply, mut theirs) = desk.stage_but("lost", &revision, STALE);
    reply.because("waiting", "gate.stale");
    kit.lose("*call artifacts.upload *");
    desk.stage("lost", &revision)
        .because("unknown", "door.no-answer");
    kit.plainly();
    // The place is not the worker's alone: neither a member's version of that file nor a member's own file of
    // the same name is the one that is looked for.
    let files = kit.by(worker, "artifacts.list", json!({"after":null, "count":100}));
    let own = list(&files)
        .iter()
        .find(|file| file["name"] == theirs["name"]);
    theirs["bytes"] = json!(b"another's");
    for file in [&own.unwrap()["file"], &Value::Null] {
        theirs["file"] = file.clone();
        kit.by(peer, "artifacts.upload", theirs.clone());
    }
    let staged = json!({"items":desk.stage("lost", &revision).is("done").refs});
    kit.lose("*call talk.relay.say *");
    desk.run("say", "lost", &revision, staged)
        .because("unknown", "door.no-answer");
    kit.plainly();
    desk.said("lost", &revision);
    assert_eq!(desk.state(), (before.0 + 2, before.1 + 1, before.2));

    // An upload that did not land is tried again with what the source has by then: nothing is an absence, even
    // when what was held lands after all; other bytes are another content.
    let items =
        json!([{"name":"clip.mp4", "text":"a clip"}, {"name":"rest.txt", "text":"the rest"}]);
    let before = desk.state().0;
    let revision = desk.send("late", "", &items);
    let (reply, held) = desk.stage_but("late", &revision, r#"{"answer":"held"}"#);
    reply.because("waiting", "door.held");
    desk.now("late/0", json!({"unavailable":"expired"}));
    for landed in [1, 2] {
        let staged = desk.stage("late", &revision);
        let refs = staged.because("done", "items-absent").refs;
        assert_eq!(refs[0]["absent"], "unavailable");
        assert_eq!(
            (refs[1]["bytes"].clone(), desk.state().0),
            (json!(8), before + landed)
        );
        if landed == 1 {
            kit.by(worker, "artifacts.upload", held.clone());
        }
    }
    // The file that came late goes with its album.
    desk.held.lock().unwrap().albums.remove("late");
    desk.stage("late", &revision)
        .because("refused", "source.withdrawn");
    let revision = desk.send("swapped", "", &items);
    desk.stage_but("swapped", &revision, STALE);
    desk.now("swapped/0", file("", b"a film")["answer"].take());
    desk.stage("swapped", &revision)
        .because("refused", "relay.source_conflict");
    assert_eq!(desk.state().0, before);

    // Who takes part is proved before anything is stored.
    let items = json!([{"name":"a.txt", "text":"a"}, {"name":"b.txt", "text":"b"}]);
    let revision = desk.send("proof", "", &items);
    let extra = kit.grant(&kit.place, relay, "artifacts.read");
    desk.stage("proof", &revision)
        .because("refused", "relay.other-grants");
    kit.take_back(&extra);
    kit.revoke(lead);
    desk.stage("proof", &revision)
        .because("refused", "place.lead-cannot-read");
    kit.member(lead);
    assert_eq!(desk.asked("proof/0"), 0);
    // Withdrawn by the source before its handles, or its Grant taken back on its way: every pin is archived,
    // and the album is over for good.
    let before = desk.state();
    let turn = desk.said("proof", &revision);
    let album = desk.held.lock().unwrap().albums.remove("proof").unwrap();
    desk.deliver("proof", &revision, &turn)
        .because("refused", "source.withdrawn");
    desk.held
        .lock()
        .unwrap()
        .albums
        .insert("proof".into(), album);
    desk.deliver("proof", &revision, &turn)
        .because("refused", "album.withdrawn");
    let revision = desk.send("taken", "", &items);
    let act = kit.owner_call("grant.take_back", json!({"grant":desk.grant}));
    desk.held.lock().unwrap().meanwhile = Some(("taken/1".into(), Box::new(act)));
    desk.stage("taken", &revision)
        .because("refused", "relay.other-grants");
    desk.bind();
    desk.stage("taken", &revision)
        .because("refused", "album.withdrawn");
    assert_eq!(desk.state(), (before.0, before.1 + 1, before.2));

    // An archive is one more file until the lead's own note says to unpack it, and then only a safe one.
    let zip = |name: &str, mode: u32| {
        let entries = json!([["run.sh", "x", 0o104777], [name, "x", mode]]).to_string();
        file("a.zip", &python(ZIP, &[], entries.as_bytes()))
    };
    let zips = [
        zip("a.txt", 0o100644),
        zip("../out.txt", 0o100644),
        zip("link", 0o120777),
    ];
    let handles = desk.carried("packed", &json!(zips));
    let extract = |seat: &Seat, handle: &Value| {
        let input = json!({"artifact":handle["artifact"], "version":handle["version"], "digest":handle["sha256"]});
        let order = desk
            .kit
            .filed(seat, &desk.kit.place, "extract-file", &input);
        desk.run("extract", text(&order["note"]), text(&order["pin"]), input)
    };
    let [lead, _, _, peer, _] = &desk.seats;
    extract(peer, &handles[0]).because("refused", "extract.not-instructed");
    let folder = extract(lead, &handles[0]).is("done").refs;
    let folder = PathBuf::from(text(&folder[0]));
    assert_eq!(names_in(&folder), ["a.txt", "run.sh"]);
    let mode = fs::metadata(folder.join("run.sh"))
        .unwrap()
        .permissions()
        .mode();
    assert_eq!(mode & 0o777, 0o400, "unpacked to be read, not run");
    for handle in &handles[1..] {
        extract(lead, handle).because("refused", "archive.unsafe");
    }
    assert_eq!(names_in(folder.parent().unwrap()).len(), 1);
}
