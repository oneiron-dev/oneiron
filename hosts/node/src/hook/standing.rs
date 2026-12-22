//! A charter belongs to the writer, not to the room's history. The list gives us a
//! version before we decide to read any text. Compact changes the session generation;
//! only a complete start on stdout can acknowledge a version in that generation.

use super::{
    CHARTER_SHOWN, CHARTER_TAG, DIRECTION_SHOWN, DOOR_SESSION, Hook, Part, Unread, document_slice,
    result_of, text_of, utc_text, view,
};
use core_base::{fingerprint::file_hash, hex};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

const POLICY: &str = "notes.start.charter";
const READ: &str = "memory.read_document_at";
const WINDOW: usize = 4;

pub(super) fn compact_event(input: &str) -> bool {
    serde_json::from_str::<Value>(input)
        .is_ok_and(|v| v["hook_event_name"] == "SessionStart" && v["source"] == "compact")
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

fn list(count: Option<usize>) -> String {
    json!({"kind": null, "tag": CHARTER_TAG, "about": null, "count": count}).to_string()
}

pub(super) fn calls() -> [(&'static str, &'static str, String); 2] {
    [
        (CHARTER_TAG, "notes.list", list(Some(WINDOW))),
        (POLICY, "setting.read", json!(POLICY).to_string()),
    ]
}

pub(super) fn tagged(note: &Value) -> bool {
    note["tags"]
        .as_array()
        .is_some_and(|tags| tags.iter().any(|t| t == CHARTER_TAG))
}

/// Keep the common indexed read small. Only if other writers fill the window
/// do we need the entire authorized list, in the same newest-first order.
fn newest(hook: &Hook, listed: &Value, writer: &Value) -> Option<Value> {
    let own = |n: &&Value| n["writer"] == *writer && tagged(n);
    let window = listed["output"].as_array()?;
    if let Some(note) = window.iter().find(own) {
        return Some(note.clone());
    }
    if window.len() < WINDOW {
        return None;
    }
    let all = hook.call("notes.list", &list(None)).ok()?;
    all["output"].as_array()?.iter().find(own).cloned()
}

enum Delivery {
    Reference,
    Whole(Option<Stamp>),
}

pub(super) struct Charter {
    note: Value,
    delivery: Delivery,
}

pub(super) fn select(
    hook: &Hook,
    answers: &BTreeMap<&str, Result<Value, String>>,
    epoch: Option<Epoch>,
    recalled: &mut Vec<String>,
) -> Option<Charter> {
    let listed = answers.get(CHARTER_TAG)?.as_ref().ok()?;
    let writer = listed
        .pointer("/receipt/actor/id")
        .filter(|v| !v.is_null())?;
    let policy = answers
        .get(POLICY)
        .and_then(|a| a.as_ref().ok())
        .and_then(|a| a.pointer("/output/value/Text"))
        .and_then(Value::as_str);
    let path = epoch
        .as_ref()
        .map(|e| e.path("start-charters", hook, writer));
    if let (Some("title"), Some(path)) = (policy, &path) {
        let _ = fs::remove_file(path);
    }
    let note = newest(hook, listed, writer)?;
    recalled.push(format!("note {}", text_of(&note["note"])));
    let stamp = path.zip(epoch).map(|(path, e)| Stamp {
        path,
        value: json!([e.generation, note["note"], note["version"]]).to_string(),
    });
    let delivery = delivery(policy, stamp, &note);
    Some(Charter { note, delivery })
}

fn delivery(policy: Option<&str>, stamp: Option<Stamp>, note: &Value) -> Delivery {
    if note["version"].is_null() {
        return Delivery::Whole(None);
    }
    if policy == Some("title") {
        return Delivery::Reference;
    }
    let Some(stamp) = stamp else {
        return Delivery::Whole(None);
    };
    if policy == Some("first") && stamp.noted() {
        return Delivery::Reference;
    }
    // An interrupted full delivery must retry even after a policy change.
    let _ = fs::remove_file(&stamp.path);
    Delivery::Whole(Some(stamp))
}

impl Charter {
    pub(super) fn first_slice(&self) -> Option<String> {
        match self.delivery {
            Delivery::Reference => None,
            Delivery::Whole(_) => Some(document_slice(
                &self.note["note"],
                &self.note["version"],
                0,
                DIRECTION_SHOWN as u64,
            )),
        }
    }

    pub(super) fn render(
        self,
        hook: &Hook,
        answer: Option<Result<Value, String>>,
        unread: &mut Vec<Unread>,
        lines: &mut Vec<String>,
        parts: &mut Vec<Part>,
    ) -> Option<Stamp> {
        let note = self.note;
        let id = &note["note"];
        let start = lines.len();
        let (args, pending) = match self.delivery {
            Delivery::Reference => {
                let args = read_args(id, &note["version"]);
                lines.push(reference(&note, &args)?);
                (args, None)
            }
            Delivery::Whole(stamp) => {
                let result = answer?.and_then(|a| result_of(READ, &a));
                let read = match result {
                    Ok(ref a) => &a["output"],
                    Err(e) => {
                        unread.push(Unread::of("the charter's text", &e));
                        return None;
                    }
                };
                let (text, stopped) = hook.charter_whole(id, read, unread);
                whole(lines, &note, read, &text, stopped);
                let pending = stamp.filter(|_| {
                    read["version"] == note["version"] && complete(read, &text, stopped)
                });
                (read_args(id, &read["version"]), pending)
            }
        };
        let name = view::line(format!("the charter, note {}", view::thing(text_of(id))));
        parts.push(Part::of(
            &lines[start],
            lines.len() - start,
            name,
            READ,
            &args,
            None,
        ));
        pending
    }
}

fn read_args(id: &Value, version: &Value) -> String {
    json!({"document": {"entity":id, "fork":null}, "at":version}).to_string()
}

fn reference(note: &Value, args: &str) -> Option<String> {
    let edited = utc_text(note["edited"].as_u64()? / 1000);
    let title = note["title"]
        .to_string()
        .replace('\u{85}', "\\u0085")
        .replace('\u{2028}', "\\u2028")
        .replace('\u{2029}', "\\u2029");
    Some(view::line(format!(
        "- the charter at this place{}, {title}, edited {edited}: {}",
        view::stands(text_of(&note["note"])),
        view::call(format!("{READ} {args}"))
    )))
}

fn complete(read: &Value, text: &str, stopped: Option<u64>) -> bool {
    let Some(chars) = read["chars"].as_u64() else {
        return false;
    };
    let expected_stop = (chars > CHARTER_SHOWN).then_some(CHARTER_SHOWN);
    stopped == expected_stop && text.chars().count() as u64 == chars.min(CHARTER_SHOWN)
}

fn whole(lines: &mut Vec<String>, note: &Value, read: &Value, text: &str, stopped: Option<u64>) {
    let more = stopped
        .filter(|at| *at < CHARTER_SHOWN)
        .map(|at| format!("; more of it from character {at}, which {READ} reads"))
        .unwrap_or_default();
    lines.push(view::line(format!(
        "- the charter at this place, note {} at its version {}, written by {} ({} lines{more}):",
        view::thing(text_of(&note["note"])),
        view::thing(text_of(&read["pin"])),
        view::person(text_of(&note["writer"])),
        text.lines().count()
    )));
    lines.extend(text.lines().map(|line| format!("  | {line}")));
    if let Some(at) = stopped.filter(|at| *at >= CHARTER_SHOWN) {
        let rest = json!({
            "document": { "entity": note["note"], "fork": null },
            "at": read["version"], "offset": at
        });
        lines.push(view::line(format!(
            "- the charter is shown to its first {at} of {} characters, the cap a start shows; \
             the rest, from character {at}: {}",
            text_of(&read["chars"]),
            view::call(format!("{READ} {rest}"))
        )));
    }
}

pub(super) fn emit(lines: &[String], pending: impl IntoIterator<Item = Stamp>) -> io::Result<()> {
    let mut out = io::stdout().lock();
    for line in lines {
        writeln!(out, "{line}")?;
    }
    out.flush()?;
    for stamp in pending {
        // A failed cache write only costs another full delivery; still open the turn.
        let _ = replace(&stamp.path, &stamp.value);
    }
    Ok(())
}
