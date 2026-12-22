//! The kit's snapshot: a lead's files carried into private Notes under one manifest written last, and
//! rendered back from it. A stop leaves the previous manifest standing, a file and its page that both
//! changed are a conflict nobody overwrites, and no link inside a root is followed.
use proofs_host::kit::{Kit, Reply, cases, names_in, put, sha256};
use proofs_host::program::{Seat, text};
use serde_json::{Value, json};
use std::fs;
use std::os::unix::fs::symlink;
use std::path::PathBuf;

struct Desk {
    kit: Kit,
    lead: Seat,
    room: Value,
    charter: Value,
    roots: [PathBuf; 2],
    out: PathBuf,
}

impl Desk {
    fn new() -> Desk {
        let kit = Kit::new("snapshot", &["notes", "talk"]);
        kit.kinds(&["plan", "memory", "result", "decision"]);
        let lead = kit.member_seat("lead");
        let room = kit.room(&[&lead]);
        let charter = kit.private_note(&lead, "plan", "Charter", "Keep the ledger.", &["charter"]);
        let [out, roots @ ..] = ["out", "north", "south"].map(|name| kit.file(name));
        for folder in roots.iter().chain([&out]) {
            fs::create_dir(folder).unwrap();
        }
        Desk {
            kit,
            lead,
            room,
            charter,
            roots,
            out,
        }
    }

    fn frame(&self, phase: &str) -> Value {
        let settings = json!({"memory":{"index_bytes":120, "link_bytes":40, "page_bytes":80}});
        let input = json!({"seat":self.roots[0]});
        self.kit.frame(
            &self.lead,
            &self.room,
            phase,
            &self.charter,
            settings,
            input,
        )
    }

    fn told(&self, frame: &Value, answers: &[&str]) -> Reply {
        let op = if frame["phase"] == "read" {
            "handback"
        } else {
            "snapshot"
        };
        let profile = json!({"roots":self.roots, "out":self.out});
        self.kit.answered(&self.lead, op, &profile, frame, answers)
    }

    /// A snapshot that is done, and its manifest: the last pin it answers.
    fn taken(&self) -> (Reply, Value) {
        let reply = self.told(&self.frame("request"), &[]).because("done", "ok");
        let last = reply.refs.as_array().unwrap().last().unwrap()["note"].clone();
        (reply, serde_json::from_str(&self.words(&last)).unwrap())
    }

    fn words(&self, note: &Value) -> String {
        let view = self
            .kit
            .by(&self.lead, "notes.brief.view", json!({"note":note}));
        text(&view["text"]).to_owned()
    }

    fn notes(&self) -> usize {
        let all = json!({"kind":null, "tag":null, "about":null, "count":null});
        self.kit
            .by(&self.lead, "notes.list", all)
            .as_array()
            .unwrap()
            .len()
    }

    fn put(&self, root: usize, name: &str, words: &str) {
        fs::write(self.roots[root].join(name), words).unwrap();
    }

    /// What the manifest lists of one file, in `entries` or in `skipped`.
    fn listed(&self, manifest: &Value, field: &str, root: usize, name: &str) -> Value {
        let root = json!(self.roots[root]);
        let mut found = manifest[field].as_array().unwrap().iter();
        found
            .find(|each| each["root"] == root && each["name"] == name)
            .unwrap()
            .clone()
    }
}

#[test]
fn kit_piece() {
    let desk = Desk::new();
    let files = [
        ("MEMORY.md", "[maps](maps-hub.md)\r\n", "index"),
        ("maps-hub.md", "[tides](tide.md)\n", "hub"),
        ("tide.md", "north \u{2693}\n", "spoke"),
        ("STATE.md", "The north desk is open.\n", "state"),
        ("CHARTER.md", "Do not replace my charter.", "rules"),
    ];
    for (name, words, _) in files {
        desk.put(0, name, words);
    }
    desk.put(1, "tide.md", "south");
    fs::write(desk.kit.file("outside.md"), "Outside every root.").unwrap();
    symlink(desk.kit.file("outside.md"), desk.roots[0].join("linked.md")).unwrap();
    desk.put(0, "large.md", &"x".repeat(81));

    // The launch, the frame and the host's answer are checked before anything is written.
    let frame = desk.frame("request");
    let before = desk.notes();
    for [pointer, value, reason] in
        cases(json!([["/source", "x", "need the charter's note and pin"],
        ["/input", {"seat":desk.out}, "the seat is not an approved root"]]))
    {
        let reply = desk.told(&put(&frame, text(&pointer), value), &[]);
        assert_eq!(reply.because("refused", text(&reason)).gos, 0);
    }
    desk.told(&frame, &["null"])
        .because("refused", "charter revision changed");
    // Stopped after its first page, that page stands without a manifest, and the resume takes it up.
    let pin = frame["revision"].to_string();
    desk.told(&frame, &[&pin, "stop"])
        .because("refused", "stopped");
    assert_eq!(desk.notes(), before + 1);
    let (kept, first) = desk.taken();
    assert_eq!(
        (&first["generation"], desk.notes()),
        (&json!(1), before + files.len() + 2)
    );
    for (name, words, role) in files {
        let entry = desk.listed(&first, "entries", 0, name);
        assert_eq!(
            (text(&entry["role"]), text(&entry["digest"])),
            (role, &*sha256(words.as_bytes()))
        );
    }
    assert_eq!(
        desk.listed(&first, "skipped", 0, "linked.md")["reason"],
        "symlink"
    );
    assert_eq!(
        desk.listed(&first, "skipped", 0, "large.md")["reason"],
        "over byte limit"
    );
    let (again, _) = desk.taken();
    assert_eq!((again.refs, again.gos), (kept.refs.clone(), 0));
    let peer = desk.kit.member_seat("peer");
    let view = json!({"note":kept.refs[0]["note"]});
    let view = desk
        .kit
        .call_as(&peer, &desk.kit.place, "notes.brief.view", view);
    assert_ne!(view["result"]["answer"], "done", "{view}");

    // A snapshot stopped before its manifest leaves the last one standing; handback renders that, whole or
    // not at all, and never over what is there.
    desk.put(0, "STATE.md", "Second edition.");
    desk.told(&frame, &[&pin, "stop"])
        .because("refused", "stopped");
    let back = desk.frame("read");
    desk.told(&back, &[&pin, &pin, "stop"])
        .because("refused", "stopped");
    assert!(names_in(&desk.out).is_empty());
    desk.told(&back, &[]).because("done", "ok");
    for (name, words, _) in files {
        assert_eq!(
            fs::read_to_string(desk.out.join("0").join(name)).unwrap(),
            words
        );
    }
    assert_eq!(names_in(&desk.out.join("1")), ["tide.md"]);
    assert_eq!(desk.told(&back, &[]).is("refused").gos, 0);
}

#[test]
fn promoted_state_preserves_vault_edit_and_detects_conflict() {
    let desk = Desk::new();
    desk.put(0, "STATE.md", "State A");
    desk.put(1, "STATE.md", "Earlier desk");
    let earlier = desk.roots[1].join("STATE.md");
    let file = fs::File::options().write(true).open(&earlier).unwrap();
    file.set_modified(std::time::UNIX_EPOCH).unwrap();
    let older = desk.listed(&desk.taken().1, "entries", 1, "STATE.md");
    assert_eq!(older["kind"], "observation");
    let edited = desk
        .kit
        .replace(&desk.lead, &older["note"], "Edited in the vault");
    // Edited on both sides it is a conflict: nothing is written and both copies stay.
    let conflict = |note: &Value, pin: &Value| {
        desk.put(1, "STATE.md", "Edited on disk");
        let reply = desk
            .told(&desk.frame("request"), &[])
            .because("refused", "conflict");
        assert_eq!(
            (reply.gos, &reply.refs[0]["note"], &reply.refs[0]["pin"]),
            (0, note, pin)
        );
        assert_eq!(desk.words(note), "Edited in the vault");
        assert_eq!(fs::read_to_string(&earlier).unwrap(), "Edited on disk");
    };
    fs::remove_file(desk.roots[0].join("STATE.md")).unwrap();
    conflict(&older["note"], &edited["pin"]);
    // Its bytes restored, it becomes the desk's plan with the words the vault holds.
    desk.put(1, "STATE.md", "Earlier desk");
    let promoted = desk.listed(&desk.taken().1, "entries", 1, "STATE.md");
    assert!(promoted["kind"] == "plan" && promoted["note"] != older["note"]);
    assert_eq!(desk.words(&promoted["note"]), "Edited in the vault");
    conflict(&promoted["note"], &promoted["pin"]);
}
