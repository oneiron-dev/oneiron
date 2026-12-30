//! The files the Owner drops into a turn reach the resident whose start shows that turn: one line for each under the
//! turn's words, with the absolute path of the file the start wrote, byte for byte the file the vault keeps, private
//! to the user (row hook-start-fetches-turn-files).
use host_node::hook::ATTACHMENTS_DIR_VAR;
use proofs_host::program::{Home, Seat, fed, said, text};
use serde_json::{Value, json};
use std::fs;
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};

const PICTURE: &[u8] = b"\x89PNG\r\n\x1a\nthe heron at the weir, wings open";
const NOTES: &[u8] = b"the weir is low\nthe heron waits\n";

struct Desk {
    home: Home,
    resident: Seat,
    room: Value,
}

impl Desk {
    fn new() -> Desk {
        let home = Home::with(&["notes", "talk", "artifacts"]);
        home.never_ask();
        let resident = home.seat("resident");
        home.member(&resident);
        let room = home.room(&[&resident]);
        Desk {
            home,
            resident,
            room,
        }
    }

    /// The Owner keeps a file in the vault: the pin a part of a turn names it by.
    fn upload(&self, name: &str, media_type: &str, bytes: &[u8]) -> Value {
        let file = json!({"file": null, "name": name, "media_type": media_type, "bytes": bytes,
            "fork_from": null, "made_from": null});
        let mut pin = self.home.owner("artifacts.upload", file);
        pin.as_object_mut().unwrap().remove("new_version");
        pin
    }

    /// The Owner says `words` in the room and drops the files `pins` after them: the turn's id.
    fn says_with_files(&self, words: &str, pins: &[Value]) -> String {
        let mut turn = self.home.post(&self.room, words, json!([]));
        let parts = turn["parts"].as_array_mut().unwrap();
        parts.extend(pins.iter().map(|pin| json!({"file": pin})));
        let posted = self.home.owner("talk.turn.post", turn);
        text(&posted["turn"]).to_owned()
    }

    /// The Owner drops the files `pins` into the room and says nothing: the turn's id.
    fn drops_files(&self, pins: &[Value]) -> String {
        let mut turn = self.home.post(&self.room, "", json!([]));
        turn["parts"] = json!(
            pins.iter()
                .map(|pin| json!({"file": pin}))
                .collect::<Vec<_>>()
        );
        let posted = self.home.owner("talk.turn.post", turn);
        text(&posted["turn"]).to_owned()
    }

    /// The resident's start with its harness's working directory `cwd`: what it printed.
    fn start(&self, session: &str, cwd: &Path, set: Option<&Path>) -> String {
        let mut start = self.home.hook(&self.resident, &self.room, &["start"]);
        start.current_dir(cwd);
        if let Some(set) = set {
            start.env(ATTACHMENTS_DIR_VAR, set);
        }
        let event = json!({"session_id": session, "prompt": "the heron", "cwd": cwd});
        let ran = fed(&mut start, event.to_string().as_bytes());
        assert!(ran.stderr.is_empty(), "{ran:?}");
        said(ran)
    }
}

fn mode(path: &Path) -> u32 {
    fs::metadata(path).unwrap().permissions().mode() & 0o777
}

/// The path a `[file]` line of `name` names.
fn path_of(shown: &str, name: &str, media_type: &str, bytes: usize) -> PathBuf {
    let head = format!("  [file] {name} ({media_type}, {bytes} bytes): ");
    let line = shown.lines().find_map(|line| line.strip_prefix(&head));
    let line = line.unwrap_or_else(|| panic!("no line for {name}: {shown}"));
    PathBuf::from(line)
}

#[test]
fn the_owners_picture_and_text_land_in_the_workspace_byte_for_byte_and_private() {
    let desk = Desk::new();
    let picture = desk.upload("heron at the weir.png", "image/png", PICTURE);
    let notes = desk.upload("notes.txt", "text/plain", NOTES);
    let program = desk.upload("run.sh", "application/x-sh", b"echo hi\n");
    let turn = desk.says_with_files("Look at the heron.", &[picture, notes, program]);
    let workspace = tempfile::tempdir().unwrap();

    let shown = desk.start("s1", workspace.path(), None);
    assert!(shown.contains("  | Look at the heron."), "{shown}");
    let at = workspace
        .path()
        .join(".oneiron/attachments")
        .join(&turn[..12]);
    let png = path_of(&shown, "heron at the weir.png", "image/png", PICTURE.len());
    let txt = path_of(&shown, "notes.txt", "text/plain", NOTES.len());
    assert_eq!(png, at.join("1-heron-at-the-weir.png"));
    assert_eq!(txt, at.join("1-notes.txt"));
    assert!(png.is_absolute() && txt.is_absolute());
    assert_eq!(fs::read(&png).unwrap(), PICTURE);
    assert_eq!(fs::read(&txt).unwrap(), NOTES);
    for file in [&png, &txt] {
        assert_eq!(mode(file), 0o600, "{file:?}");
    }
    for dir in [
        workspace.path().join(".oneiron"),
        workspace.path().join(".oneiron/attachments"),
        at.clone(),
    ] {
        assert_eq!(mode(&dir), 0o700, "{dir:?}");
    }
    // A kind an agent does not open as it is: named, not fetched.
    let not_fetched =
        "  [file] run.sh (application/x-sh, 8 bytes): not fetched, a kind not fetched";
    assert!(shown.lines().any(|line| line == not_fetched), "{shown}");
    assert_eq!(fs::read_dir(&at).unwrap().count(), 2);
    // The lines stand under the turn's words, after them.
    let words_at = shown.find("  | Look at the heron.").unwrap();
    assert!(shown.find("  [file] heron at the weir.png").unwrap() > words_at);

    // The next start finds them there and fetches them not again: the same file stands at the same path.
    let written = fs::metadata(&png).unwrap().ino();
    let again = desk.start("s2", workspace.path(), None);
    assert_eq!(
        path_of(&again, "heron at the weir.png", "image/png", PICTURE.len()),
        png
    );
    assert_eq!(fs::metadata(&png).unwrap().ino(), written);
    // With the directory set, a start writes them there instead.
    let elsewhere = tempfile::tempdir().unwrap();
    let chosen = elsewhere.path().join("chosen");
    let moved = desk.start("s3", workspace.path(), Some(&chosen));
    let moved = path_of(&moved, "heron at the weir.png", "image/png", PICTURE.len());
    assert_eq!(
        moved,
        chosen.join(&turn[..12]).join("1-heron-at-the-weir.png")
    );
    assert_eq!(fs::read(&moved).unwrap(), PICTURE);
    assert_eq!(mode(&moved), 0o600);
}

/// A screenshot dropped with no words is still the Owner's words to the resident: its start shows the turn and the
/// file under it, fetched.
#[test]
fn a_picture_dropped_with_no_words_reaches_the_resident() {
    let desk = Desk::new();
    let picture = desk.upload("screenshot.png", "image/png", PICTURE);
    let turn = desk.drops_files(&[picture]);
    let workspace = tempfile::tempdir().unwrap();
    let shown = desk.start("s1", workspace.path(), None);
    let png = path_of(&shown, "screenshot.png", "image/png", PICTURE.len());
    assert_eq!(
        png,
        workspace
            .path()
            .join(".oneiron/attachments")
            .join(&turn[..12])
            .join("0-screenshot.png")
    );
    assert_eq!(fs::read(&png).unwrap(), PICTURE);
}
