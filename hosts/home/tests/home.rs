//! The program `oneiron` (the host's door, run 2, piece 2c): the packs it links are handed to the Gate at every
//! open, and a linked pack's verbs come into force with the Owner's `oneiron install <pack>` at the door. Each test
//! runs the real program as a second process. The arguments travel in the form's plain bytes (`--args-raw`), the
//! notes pack's own Rust forms in postcard, until the door reads them as text.

use core_pack_api::base::hex;
use core_pack_api::rows::memory::Source;
use pack_notes::forms::{CreateArgs, Created, FindArgs, NoteFound, Overrides};
use proofs_host::output_of;
use serde_json::Value;
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::process::{Child, Command, Output, Stdio};
use std::time::{Duration, Instant};

const PROGRAM: &str = env!("CARGO_BIN_EXE_oneiron");

/// Two folders in a temporary directory, and the door of the vault made there.
struct Folders {
    dir: tempfile::TempDir,
}

impl Folders {
    fn new() -> Folders {
        Folders { dir: tempfile::tempdir().expect("a temporary folder") }
    }
    fn data(&self) -> PathBuf {
        self.dir.path().join("vault")
    }
    fn keys(&self) -> PathBuf {
        self.dir.path().join("keys")
    }
    fn door(&self) -> PathBuf {
        self.keys().join("door")
    }
    fn make(&self) {
        let made = output_of(Command::new(PROGRAM).arg("make").arg(self.data()).arg(self.keys()).args(["--first-person", "Ann"]));
        assert!(made.status.success() && text(&made.stdout).starts_with("made vault "), "make: {} {}", text(&made.stdout), text(&made.stderr));
    }
    /// `oneiron run` on the made vault, once its door answers.
    fn run(&self) -> Child {
        let mut child = Command::new(PROGRAM).arg("run").arg(self.data()).arg(self.keys()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().expect("the host starts");
        let start = Instant::now();
        while UnixStream::connect(self.door()).is_err() {
            if let Some(ended) = child.try_wait().expect("the host's state") {
                let out = child.wait_with_output().expect("the host's output");
                panic!("the host ended before its door answered ({ended}): {} {}", text(&out.stdout), text(&out.stderr));
            }
            assert!(start.elapsed() < Duration::from_secs(30), "the door answers within 30 s");
            std::thread::sleep(Duration::from_millis(20));
        }
        child
    }
    /// The program as a client of this door.
    fn client(&self, args: &[&str]) -> Output {
        output_of(Command::new(PROGRAM).args(args).env("ONEIRON_DOOR", self.door()))
    }
    /// One call with the arguments in the form's plain bytes, at `place`.
    fn call<T: serde::Serialize>(&self, verb: &str, args: &T, place: &str) -> Output {
        let raw = hex::encode(&postcard::to_allocvec(args).expect("plain data"));
        self.client(&["call", verb, "--args-raw", &raw, "--place", place])
    }
    /// Stops the host through the door and waits for its end.
    fn stop(&self, mut host: Child) {
        let stopped = self.client(&["stop"]);
        assert!(stopped.status.success(), "stop is answered: {}", text(&stopped.stderr));
        let start = Instant::now();
        while host.try_wait().expect("the host's state").is_none() {
            assert!(start.elapsed() < Duration::from_secs(30), "the host ends within 30 s of the stop");
            std::thread::sleep(Duration::from_millis(20));
        }
        let out = host.wait_with_output().expect("the host's output");
        assert!(out.status.success() && text(&out.stdout).contains("closed at commit"), "the host ends well: {} {}", text(&out.stdout), text(&out.stderr));
    }
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

fn json(output: &Output) -> Value {
    serde_json::from_str(text(&output.stdout).trim()).unwrap_or_else(|e| panic!("the answer is JSON ({e}): {} {}", text(&output.stdout), text(&output.stderr)))
}

/// A done call's output, read as its form.
fn done<O: serde::de::DeserializeOwned>(output: &Output, what: &str) -> O {
    assert!(output.status.success(), "{what} is done: {} {}", text(&output.stdout), text(&output.stderr));
    let answer = json(output);
    assert_eq!(answer["answer"], "done", "{what}: {answer}");
    let raw = hex::decode_vec_any_case(answer["output_raw"].as_str().expect("the output in hex")).expect("hex");
    postcard::from_bytes(&raw).unwrap_or_else(|e| panic!("{what}'s output reads as its form ({e}): {answer}"))
}

fn a_place() -> String {
    let id = output_of(&mut Command::new(PROGRAM).arg("id"));
    assert!(id.status.success(), "id: {}", text(&id.stderr));
    text(&id.stdout).trim().to_string()
}

fn find(words: &str) -> FindArgs {
    FindArgs { words: words.into(), kind: None, count: None }
}

fn install_notes(f: &Folders) {
    let installed = f.client(&["install", "notes"]);
    assert!(installed.status.success(), "install notes: {} {}", text(&installed.stdout), text(&installed.stderr));
    assert_eq!(json(&installed)["answer"], "done", "the Owner's install is done: {}", text(&installed.stdout));
}

/// The door's `linked` lists the packs the program links; a linked pack's verb is no verb of the vault until the
/// Owner installs it with `oneiron install`, and then it answers; a pack the program does not link is not installed.
#[test]
fn a_linked_pack_answers_no_such_verb_until_the_owner_installs_it_at_the_door() {
    let f = Folders::new();
    f.make();
    let host = f.run();
    let place = a_place();
    let linked = host_node::door::ask(&f.door(), "linked", &serde_json::json!({})).expect("the door answers");
    let names: Vec<&str> = linked["result"]["packs"].as_array().expect("the linked packs").iter().filter_map(|p| p["name"].as_str()).collect();
    for pack in ["talk", "notes", "recall", "consolidate", "dreamer", "model", "wire_chat"] {
        assert!(names.contains(&pack), "{pack} is linked: {names:?}");
    }

    let before = f.call("notes.find", &find("heirloom"), &place);
    assert_eq!(before.status.code(), Some(1), "refused before the install: {}", text(&before.stdout));
    assert_eq!(json(&before)["data"]["word"], "gate.no_such_verb", "{}", text(&before.stdout));

    let stranger = f.client(&["install", "no_such_pack"]);
    assert_eq!(stranger.status.code(), Some(1));
    assert!(text(&stranger.stderr).contains("host.not_linked"), "{}", text(&stranger.stderr));

    install_notes(&f);
    let found: Vec<NoteFound> = done(&f.call("notes.find", &find("heirloom"), &place), "notes.find after the install");
    assert!(found.is_empty(), "an empty vault finds nothing: {found:?}");
    f.stop(host);
}

/// A note written at the door is found by a word of it; after `stop` and a new `run` on the same folders it is
/// found again, and the install holds without a second one.
#[test]
fn a_note_is_found_again_after_a_stop_and_a_start() {
    let f = Folders::new();
    f.make();
    let host = f.run();
    let place = a_place();
    install_notes(&f);
    let note = CreateArgs {
        kind: "observation".into(),
        title: "Garden".into(),
        text: "the heirloom tomatoes ripen in august".into(),
        tags: Vec::new(),
        about: Vec::new(),
        overrides: Overrides::default(),
        source: Source::UserStated,
        written_from: Vec::new(),
        origin: None,
    };
    let created: Created = done(&f.call("notes.create", &note, &place), "notes.create");
    let found: Vec<NoteFound> = done(&f.call("notes.find", &find("heirloom"), &place), "notes.find");
    assert_eq!(found.iter().map(|n| n.note.note).collect::<Vec<_>>(), vec![created.note], "found by a word of its body");
    f.stop(host);

    let host = f.run();
    let again: Vec<NoteFound> = done(&f.call("notes.find", &find("heirloom"), &place), "notes.find after a stop and a start");
    assert_eq!(again.iter().map(|n| n.note.note).collect::<Vec<_>>(), vec![created.note], "the same note, found again");
    f.stop(host);
}
