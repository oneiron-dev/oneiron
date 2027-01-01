use crate::kept::Desk;
use host_node::hook::ATTACHMENTS_DIR_VAR;
use proofs_host::program::{Home, fed, said, text};
use serde_json::json;
use std::fs;
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};

const PICTURE: &[u8] = b"\x89PNG\r\n\x1a\nthe heron at the weir, wings open";
const NOTES: &[u8] = b"the weir is low\nthe heron waits\n";

fn desk() -> Desk {
    Desk::in_home(Home::with(&["notes", "talk", "artifacts"]))
}

impl Desk {
    fn post_files(&self, words: &str, files: &[(&str, &str, &[u8])]) -> String {
        let mut turn = self.home.post(&self.room, words, json!([]));
        let parts = turn["parts"].as_array_mut().unwrap();
        if words.is_empty() {
            parts.clear();
        }
        for (name, kind, bytes) in files {
            let file = json!({"file":null,"name":name,"media_type":kind,"bytes":bytes,
                "fork_from":null,"made_from":null});
            let mut pin = self.home.owner("artifacts.upload", file);
            pin.as_object_mut().unwrap().remove("new_version");
            parts.push(json!({"file":pin}));
        }
        let posted = self.home.owner("talk.turn.post", turn);
        text(&posted["turn"]).to_owned()
    }
    fn fetch(&self, session: &str, cwd: &Path, set: Option<&Path>) -> String {
        let mut start = self.home.hook(&self.seat, &self.room, &["start"]);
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

fn path_of(shown: &str, name: &str, media_type: &str, bytes: usize) -> PathBuf {
    let head = format!("  [file] {name} ({media_type}, {bytes} bytes): ");
    let line = shown.lines().find_map(|line| line.strip_prefix(&head));
    let line = line.unwrap_or_else(|| panic!("no line for {name}: {shown}"));
    PathBuf::from(line)
}

#[test]
fn the_owners_picture_and_text_land_in_the_workspace_byte_for_byte_and_private() {
    let desk = desk();
    let image = "heron at the weir.png";
    let turn = desk.post_files(
        "Look at the heron.",
        &[
            (image, "image/png", PICTURE),
            ("notes.txt", "text/plain", NOTES),
            ("run.sh", "application/x-sh", b"echo hi\n"),
        ],
    );
    let workspace = tempfile::tempdir().unwrap();
    let cwd = workspace.path();
    let chosen = tempfile::tempdir().unwrap();
    let custom = chosen.path().join("chosen");
    let mut original = None;
    for (session, set) in [("s1", None), ("s2", None), ("s3", Some(custom.as_path()))] {
        let shown = desk.fetch(session, cwd, set);
        let base = set
            .map(Path::to_owned)
            .unwrap_or_else(|| cwd.join(".oneiron/attachments"));
        let at = base.join(&turn[..12]);
        let png = path_of(&shown, image, "image/png", PICTURE.len());
        let txt = path_of(&shown, "notes.txt", "text/plain", NOTES.len());
        assert_eq!(png, at.join("1-heron-at-the-weir.png"));
        assert_eq!(txt, at.join("1-notes.txt"));
        for (file, bytes) in [(&png, PICTURE), (&txt, NOTES)] {
            assert!(file.is_absolute());
            assert_eq!(fs::read(file).unwrap(), bytes);
            assert_eq!(mode(file), 0o600);
        }
        for dir in [&cwd.join(".oneiron"), &base, &at] {
            assert_eq!(mode(dir), 0o700, "{dir:?}");
        }
        let skipped =
            "  [file] run.sh (application/x-sh, 8 bytes): not fetched, a kind not fetched";
        assert!(shown.lines().any(|l| l == skipped), "{shown}");
        assert_eq!(fs::read_dir(&at).unwrap().count(), 2);
        let line = shown.find("  | Look at the heron.").unwrap();
        assert!(shown.find("  [file] heron at the weir.png").unwrap() > line);
        if set.is_none() {
            let inode = fs::metadata(&png).unwrap().ino();
            assert_eq!(*original.get_or_insert(inode), inode);
        }
    }
}

#[test]
fn a_picture_dropped_with_no_words_reaches_the_resident() {
    let desk = desk();
    let turn = desk.post_files("", &[("screenshot.png", "image/png", PICTURE)]);
    let workspace = tempfile::tempdir().unwrap();
    let shown = desk.fetch("s1", workspace.path(), None);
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
