//! What a key folder keeps of a session's starts at a place. Compact changes the session generation;
//! only a complete delivery on stdout acknowledges conduct or the personal note in that generation.

use super::stream::Answers;
use super::{CHARTER_TAG, DOOR_SESSION, GOES_ON, Hook};
use core_base::{fingerprint::file_hash, hex};
use serde_json::{Value, json};
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

const POLICY: &str = "notes.start.charter";
pub(super) const CONDUCT: &str = "notes.start.conduct";

pub(super) fn compact_event(input: &str) -> bool {
    serde_json::from_str::<Value>(input)
        .is_ok_and(|v| v["hook_event_name"] == "SessionStart" && v["source"] == "compact")
}

/// Whether the JSON of a start says that its session goes on in a new process: by an adapter's field, or as Claude Code
/// says that it resumes one.
pub(super) fn goes_on_event(input: &str) -> bool {
    serde_json::from_str::<Value>(input).is_ok_and(|v| {
        v[GOES_ON] == true || (v["hook_event_name"] == "SessionStart" && v["source"] == "resume")
    })
}

fn replace(path: &Path, value: &str) -> io::Result<()> {
    let dir = path.parent().unwrap();
    fs::create_dir_all(dir)?;
    let staged = dir.join(format!(".{}.part", std::process::id()));
    let mut file = fs::File::create_new(&staged)?;
    let result = file
        .write_all(value.as_bytes())
        .and_then(|()| fs::rename(&staged, path));
    if result.is_err() {
        let _ = fs::remove_file(staged);
    }
    result
}

pub(super) struct Epoch {
    folder: PathBuf,
    session: String,
    generation: String,
}

/// The initial epoch needs no file. Never key an acknowledgement on a shortened or
/// synthesized session name. A failure to establish the epoch means show the full page.
pub(super) fn epoch(folder: Option<&Path>, id: Option<&str>, compact: bool) -> Option<Epoch> {
    let folder = folder.filter(|p| p.is_dir())?;
    let id = id.filter(|s| !s.is_empty() && !s.starts_with(DOOR_SESSION))?;
    // The hex name must fit a single 255-byte component, without truncation.
    if id.len() > 127 || super::one_line(id, 200) != id {
        return None;
    }
    let session = hex::encode(id.as_bytes());
    let path = folder.join("start-epochs").join(&session);
    let generation = if compact {
        let mut bytes = [0; 32];
        getrandom::getrandom(&mut bytes).ok()?;
        let fresh = hex::encode(&bytes);
        replace(&path, &fresh).ok()?;
        fresh
    } else {
        match fs::read_to_string(path) {
            Ok(value) if hex::decode::<32>(&value).is_some() => value,
            Err(e) if e.kind() == io::ErrorKind::NotFound => String::new(),
            _ => return None,
        }
    };
    Some(Epoch {
        folder: folder.to_owned(),
        session,
        generation,
    })
}

pub(super) struct Stamp {
    path: PathBuf,
    value: String,
}

impl Stamp {
    /// Whether this same value is noted already.
    pub(super) fn noted(&self) -> bool {
        fs::read_to_string(&self.path).is_ok_and(|v| v == self.value)
    }

    fn acknowledge(self) {
        // A failed cache write only costs another full delivery; still open the turn.
        let _ = replace(&self.path, &self.value);
    }

    /// Takes away whatever value is noted there.
    pub(super) fn forget(&self) {
        let _ = fs::remove_file(&self.path);
    }
}

impl Epoch {
    /// Notes that this generation of the session had its first start at this place and room, where no Board keeps a
    /// cursor of its starts: the one start that shows the Code Mode guide.
    pub(super) fn first_start(&self, hook: &Hook) -> Stamp {
        Stamp {
            path: self.path("start-guides", hook, &Value::Null),
            value: json!([self.generation]).to_string(),
        }
    }

    /// Notes that this generation of the session was given the charter `note` of `writer` whole, at this version,
    /// at this place and room.
    pub(super) fn charter(&self, hook: &Hook, writer: &Value, note: &Value) -> Stamp {
        Stamp {
            path: self.path("start-charters", hook, writer),
            value: json!([self.generation, note["note"], note["version"]]).to_string(),
        }
    }

    /// Keep only a fingerprint, never the words or the list of a former authority.
    pub(super) fn conduct(&self, hook: &Hook, reader: &Value, revision: &str) -> Stamp {
        Stamp {
            path: self.path("start-conduct", hook, reader),
            value: json!([self.generation, revision]).to_string(),
        }
    }

    fn path(&self, kept: &str, hook: &Hook, writer: &Value) -> PathBuf {
        let place = hook
            .place
            .as_deref()
            .and_then(|p| serde_json::from_str::<Value>(p).ok());
        let scope = json!([self.session, writer, place, hook.room]);
        let name = hex::encode(&file_hash(scope.to_string().as_bytes()));
        self.folder.join(kept).join(name)
    }
}

/// The Settings that say when a start shows its standing texts whole.
pub(super) fn policy_calls() -> [(&'static str, &'static str, String); 2] {
    [CONDUCT, POLICY].map(|key| (key, "setting.read", json!(key).to_string()))
}

pub(super) fn policy<'a>(answers: &'a Answers<'_>) -> Option<&'a str> {
    let read = answers.get(POLICY)?.as_ref().ok()?;
    read.pointer("/output/value/Text")?.as_str()
}

pub(super) fn has_tag(note: &Value, tag: &str) -> bool {
    note["tags"]
        .as_array()
        .is_some_and(|tags| tags.iter().any(|t| t == tag))
}

pub(super) fn tagged(note: &Value) -> bool {
    has_tag(note, CHARTER_TAG)
}

thread_local! {
    // The frame can refit after a late read. Wait for its final layout *and*
    // the stdout flush; a hook's exit code alone does not prove delivery.
    static PENDING: std::cell::RefCell<Option<Stamp>> = const { std::cell::RefCell::new(None) };
}

pub(super) fn frame_conduct(stamp: Option<Stamp>) {
    PENDING.set(stamp);
}

pub(super) fn emit(lines: &[String], pending: impl IntoIterator<Item = Stamp>) -> io::Result<()> {
    let mut out = io::stdout().lock();
    for line in lines {
        writeln!(out, "{line}")?;
    }
    out.flush()?;
    let conduct = PENDING
        .take()
        .filter(|_| super::start_blocks::conduct_shown());
    for stamp in pending.into_iter().chain(conduct) {
        stamp.acknowledge();
    }
    Ok(())
}
