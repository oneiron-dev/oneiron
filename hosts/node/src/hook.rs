//! `hook start` and `hook end`: a turn of an agent that stays in its own harness starts with what the vault recalls
//! for it and ends kept in the vault. For Claude Code they are two hooks (`UserPromptSubmit` or `SessionStart`, and
//! `Stop`); a company's loop runs the same two commands around each turn. Both speak at the door as the person whose
//! key `--as <folder>` names (else as the door's own holder), and neither asks a model.
//!
//! - `[--as <folder>] hook start [--query <words>] [--place <json>] [--room <id>] [--count <n>]`: the turn's words,
//!   from `--query` or the standard input (plain text, or a hook's JSON with `prompt`), are looked up: the notes
//!   `notes.find` gives for them, and the kept turns of the room whose text holds them, the best `count` (3) of each,
//!   each with where it is from; then the person's open asks (`checkin.open_asks`), each with its identifier and
//!   its effect, which `checkin.answer` takes. No word is left out for its length. The lines are printed. With a
//!   room, the start also opens the turn there: one message of an incomplete turn of the person (`talk.turn.post`)
//!   that names what was recalled and what was asked, so the vault holds that the turn began with its recall.
//!   A start is three requests at the door, however much the vault holds: the key's proofs for its calls, the
//!   recall (the door's `calls`: the search, the room, the asks), and the post. Only a room of more turns than
//!   one page of `talk.read.room` adds one call for each further page.
//! - `[--as <folder>] hook end [--place <json>] [--room <id>]`: the turn from the standard input (plain text, or
//!   Claude Code's `Stop` JSON, whose `transcript_path` gives what was asked and what was said) is kept as a turn of
//!   the person in the room (`talk.turn.post`): it goes on with the turn the person's last start opened and
//!   completes it, with one line `wrote: <kind> <note>, ...` for each note the person wrote since that start; with
//!   no open turn it is a turn of its own, after the room's head. What was asked stands in a turn once: an end that
//!   goes on with a turn whose start wrote the same asks carries only what was done and said.
//!
//! The place and the room may also come from `ONEIRON_PLACE` and `ONEIRON_ROOM`, the key folder from `ONEIRON_AS`.
//! A hook never blocks its harness: what cannot reach the door, or is refused, is one line on the standard error and
//! exit 0; only a command line that does not read exits 1 (never 2, which a harness reads as "block").

use crate::door::{self, OwnKey};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::io::Read;
use std::path::PathBuf;
use std::process::ExitCode;

/// The variables a harness may set in place of the flags.
pub const PLACE_VAR: &str = "ONEIRON_PLACE";
pub const ROOM_VAR: &str = "ONEIRON_ROOM";
pub const AS_VAR: &str = "ONEIRON_AS";

/// The first words of the message a start opens the turn with. An end goes on with the person's newest turn that
/// begins so and is not complete; a start recalls neither that message nor a turn that is still open.
pub const OPENED: &str = "turn started with the vault's recall";
/// The line of an end that names the notes the person wrote since the turn's start.
pub const WROTE: &str = "wrote: ";

/// How many of the turn's words are looked up.
const WORDS: usize = 16;

const SMALL_WORDS: &[&str] = &[
    "a", "i", "am", "an", "as", "at", "be", "by", "do", "go", "he", "if", "in", "is", "it", "me", "my", "no", "of", "on", "or", "so", "to", "up", "us", "we",
    "the", "and", "for", "are", "but", "not", "you", "all", "any", "can", "had", "her", "was", "one", "our", "out", "has", "his", "how", "its",
    "may", "new", "now", "old", "see", "two", "way", "who", "did", "get", "let", "say", "she", "too", "use", "that", "this", "with", "from",
    "what", "when", "where", "which", "will", "would", "there", "their", "them", "then", "than", "they", "have", "been", "were", "into", "your",
    "about", "some", "just", "like", "does", "done", "said", "asked", "should", "could", "also", "only", "here", "these", "those", "please",
];

struct Hook {
    door: PathBuf,
    key: Option<OwnKey>,
    place: Option<String>,
    room: Option<String>,
}

/// `hook <event> ...`, with the key folder `--as` named before it (or `ONEIRON_AS`).
pub fn main(as_folder: Option<&str>, event: &str, rest: &[&str]) -> ExitCode {
    let (mut query, mut place, mut room, mut count) = (None, std::env::var(PLACE_VAR).ok(), std::env::var(ROOM_VAR).ok(), 3usize);
    for pair in rest.chunks(2) {
        match pair {
            ["--query", words] => query = Some(words.to_string()),
            ["--place", at] => place = Some(at.to_string()),
            ["--room", id] => room = Some(id.to_string()),
            ["--count", n] => match n.parse() {
                Ok(n) => count = n,
                Err(_) => return usage(),
            },
            _ => return usage(),
        }
    }
    let place = place.filter(|p| !p.trim().is_empty());
    let room = room.map(|r| r.trim().trim_matches('"').to_string()).filter(|r| !r.is_empty());
    if let Some(p) = &place
        && serde_json::from_str::<&serde_json::value::RawValue>(p).is_err()
    {
        return said("the place is no JSON (it is what `id` prints)");
    }
    let Some(at) = door::found_door() else { return said(&format!("no door: set {} to the door's socket", door::DOOR_VAR)) };
    let folder = as_folder.map(str::to_string).or_else(|| std::env::var(AS_VAR).ok().filter(|f| !f.is_empty()));
    let key = match folder.map(|f| OwnKey::open(std::path::Path::new(&f))) {
        None => None,
        Some(Ok(key)) => Some(key),
        Some(Err(e)) => return said(&e),
    };
    let hook = Hook { door: at, key, place, room };
    match event {
        "start" => {
            let words = match query {
                Some(words) => words,
                None => words_of_input(&stdin()),
            };
            hook.start(&words, count)
        }
        "end" => hook.end(&stdin()),
        _ => usage(),
    }
}

fn usage() -> ExitCode {
    eprintln!("usage: [--as <folder>] hook start [--query <words>] [--place <json>] [--room <id>] [--count <n>] | [--as <folder>] hook end [--place <json>] [--room <id>] < turn");
    ExitCode::from(1)
}

/// One line on the standard error, and exit 0: a hook never blocks its harness.
fn said(line: &str) -> ExitCode {
    eprintln!("oneiron hook: {}", line.replace('\n', " "));
    ExitCode::SUCCESS
}

fn stdin() -> String {
    let mut text = String::new();
    let _ = std::io::stdin().read_to_string(&mut text);
    text
}

/// The words of a start's input: a hook's JSON gives its `prompt` (or `query`); a JSON with neither (a
/// `SessionStart`) gives none; anything else is the words.
fn words_of_input(text: &str) -> String {
    match serde_json::from_str::<Value>(text.trim()) {
        Ok(Value::Object(o)) => ["prompt", "query", "words"].iter().find_map(|k| o.get(*k).and_then(Value::as_str)).unwrap_or("").to_string(),
        _ => text.to_string(),
    }
}

/// The distinct words of a text, in their order, lowercased. No word is left out for its length: two characters are
/// a word in Japanese.
fn all_words(text: &str) -> Vec<String> {
    let mut seen = Vec::new();
    for word in text.split(|c: char| !c.is_alphanumeric()).map(str::to_lowercase) {
        if !word.is_empty() && !seen.contains(&word) {
            seen.push(word);
        }
    }
    seen
}

/// The words of the turn that are looked up: those that are no small word of English; when the turn has no other
/// word, all of its words, so that every turn that is not empty is looked up.
fn words_of(text: &str) -> Vec<String> {
    let all = all_words(text);
    let carrying: Vec<String> = all.iter().filter(|w| !SMALL_WORDS.contains(&w.as_str())).cloned().collect();
    if carrying.is_empty() { all } else { carrying }
}

/// How many of `words` the text holds: a word as one of the text's words, and a word that is not ASCII (Japanese is
/// written without spaces) anywhere in the text.
fn held_of(words: &[String], text: &str) -> usize {
    let (lower, held) = (text.to_lowercase(), all_words(text));
    words.iter().filter(|w| if w.is_ascii() { held.contains(w) } else { lower.contains(w.as_str()) }).count()
}

fn one_line(text: &str, most: usize) -> String {
    let flat: String = text.split_whitespace().collect::<Vec<_>>().join(" ");
    match flat.char_indices().nth(most) {
        Some((cut, _)) => format!("{}...", &flat[..cut]),
        None => flat,
    }
}

fn text_of(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Null => "-".into(),
        other => other.to_string(),
    }
}

/// A call of a start that is told with others: its name and, for a hook with a key of its own, the key's proof for
/// it (at the Owner's side of the door there is none, and the door lends this machine's key).
struct Told {
    name: String,
    proof: Option<Value>,
}

/// A call's result (`answer`, `output`, `receipt`), or the refusal in the door's words.
fn result_of(verb: &str, answer: &Value) -> Result<Value, String> {
    match answer.get("result") {
        Some(result) => Ok(result.clone()),
        None => Err(format!("{verb}: {}", answer.pointer("/error/message").and_then(Value::as_str).unwrap_or("the door gave no answer"))),
    }
}

fn read_room_args(room: &str, after: &Value) -> String {
    format!("{{\"room\":{},\"after\":{after},\"rows\":null}}", json!(room))
}

impl Hook {
    /// The params of one call; with `told`, under its name and with its proof.
    fn params(&self, verb: &str, args: &str, told: Option<&Told>) -> String {
        let place = self.place.as_deref().map(|p| format!(",\"place\":{p}")).unwrap_or_default();
        let told = told.map(|t| format!(",\"call\":{}{}", json!(t.name), t.proof.as_ref().map(|p| format!(",\"as\":{p}")).unwrap_or_default())).unwrap_or_default();
        format!("{{\"verb\":{}{place}{told},\"args\":{args}}}", json!(verb))
    }

    /// One call at the door, as the hook's person: the call's result, or the refusal in the door's words.
    fn call(&self, verb: &str, args: &str) -> Result<Value, String> {
        let request = self.params(verb, args, None);
        let answer = match &self.key {
            None => door::ask_raw(&self.door, "call", &request),
            Some(key) => door::call_as(&self.door, key, &request).map(|(answer, _)| answer),
        }
        .map_err(|e| format!("{verb}: {e}"))?;
        result_of(verb, &answer)
    }

    /// The names of `n` calls to come and the key's proof for each: ONE request at the door for all of them (none
    /// for a hook with no key of its own).
    fn told(&self, n: usize) -> Result<Vec<Told>, String> {
        let names: Vec<String> = (0..n).map(|_| door::fresh_name()).collect();
        let proofs: Vec<Option<Value>> = match &self.key {
            None => vec![None; n],
            Some(key) => door::proofs_as(&self.door, key, &names).map_err(|e| e.to_string())?.into_iter().map(Some).collect(),
        };
        Ok(names.into_iter().zip(proofs).map(|(name, proof)| Told { name, proof }).collect())
    }

    /// What the door answered a call told with its proof, as [`Hook::call`] gives it. A call the Gate wants an act
    /// of the key signed for first is told again under its name the long way ([`door::call_as`]).
    fn answered(&self, verb: &str, args: &str, told: &Told, answer: Value) -> Result<Value, String> {
        let answer = match &self.key {
            Some(key) if answer.pointer("/error/data/word").and_then(Value::as_str) == Some(door::SIGN_THIS_FIRST) => {
                let again = self.params(verb, args, Some(&Told { name: told.name.clone(), proof: None }));
                door::call_as(&self.door, key, &again).map(|(answer, _)| answer).map_err(|e| format!("{verb}: {e}"))?
            }
            _ => answer,
        };
        result_of(verb, &answer)
    }

    /// The turns of the room, oldest first, as `talk.read.room` gives them page by page up to its newest (the
    /// last page is the one with no `next_after`), this machine's head, and the person the read was answered to.
    /// `first` is the room's first page when it was read already. A page that would start again where the one before
    /// it started is an error that says where the read stopped, never a whole room.
    fn room_turns(&self, room: &str, mut first: Option<Value>) -> Result<(Vec<Value>, Value, Value), String> {
        let (mut turns, mut after) = (Vec::new(), Value::Null);
        loop {
            let page = match first.take() {
                Some(page) => page,
                None => self.call("talk.read.room", &read_room_args(room, &after))?,
            };
            let person = page.pointer("/receipt/actor/id").cloned().unwrap_or(Value::Null);
            let page = page.get("output").cloned().unwrap_or(Value::Null);
            turns.extend(page["turns"].as_array().cloned().unwrap_or_default());
            match &page["next_after"] {
                Value::Null => return Ok((turns, page["head"].clone(), person)),
                next if *next == after => {
                    return Err(format!("talk.read.room gave the page after {after} again, after {} turns: the turns after it are not read", turns.len()));
                }
                next => after = next.clone(),
            }
        }
    }

    /// One post in the room: a turn after `head`, or further messages of the person's own open turn `continues`.
    /// With `told`, the post is one request at the door, under that name and proof.
    fn post(&self, room: &str, head: &Value, continues: &Value, text: &str, end: &str, told: Option<&Told>) -> Result<Value, String> {
        const POST: &str = "talk.turn.post";
        let args = format!(
            "{{\"placing\":{{\"room\":{},\"thread\":null,\"head\":{head},\"answers\":null,\"addressed\":[],\"once_for\":null,\"continues\":{continues},\"regenerates\":null,\"started_session\":null}},\"parts\":[{{\"text\":{},\"quote\":null}}],\"end\":{}}}",
            json!(room),
            json!(text),
            json!(end)
        );
        let posted = match told {
            None => self.call(POST, &args),
            Some(told) => door::ask_raw(&self.door, "call", &self.params(POST, &args, Some(told))).map_err(|e| format!("{POST}: {e}")).and_then(|answer| self.answered(POST, &args, told, answer)),
        };
        match posted {
            Ok(posted) if posted["answer"] == "done" => Ok(posted),
            Ok(posted) => Err(format!("talk.turn.post answered {}, not done", one_line(&posted.to_string(), 300))),
            Err(e) => Err(e),
        }
    }

    fn start(&self, asked: &str, count: usize) -> ExitCode {
        let words: Vec<String> = words_of(asked).into_iter().take(WORDS).collect();
        if !words.is_empty() && self.place.is_none() {
            return said(&format!("no place: give --place <json> or set {PLACE_VAR} (it is what `id` prints)"));
        }
        // The recall is ONE request at the door, whatever the vault holds: the notes' own search for all of the turn's
        // words (the vault's word index ranks them: a note that holds more of the words, or rarer ones, comes first),
        // the room's turns, and the person's open asks. Before it, one request gives the key's proofs for these calls
        // and for the post that opens the turn; that post is the third and last.
        let room = self.room.as_deref().filter(|_| !words.is_empty());
        let mut calls: Vec<(&str, String)> = Vec::new();
        if !words.is_empty() {
            calls.push(("notes.find", format!("{{\"words\":{},\"kind\":null,\"count\":{count}}}", json!(words.join(" ")))));
        }
        if let Some(room) = room {
            calls.push(("talk.read.room", read_room_args(room, &Value::Null)));
        }
        calls.push(("checkin.open_asks", "null".into()));
        let told = match self.told(calls.len() + usize::from(room.is_some())) {
            Ok(told) => told,
            Err(e) => return said(&e),
        };
        let params: Vec<String> = calls.iter().zip(&told).map(|((verb, args), told)| self.params(verb, args, Some(told))).collect();
        let answers = match door::ask_calls(&self.door, &params) {
            Ok(answers) => answers,
            Err(e) => return said(&e.to_string()),
        };
        let mut answered: BTreeMap<&str, Result<Value, String>> =
            calls.iter().zip(&told).zip(answers).map(|(((verb, args), told), answer)| (*verb, self.answered(verb, args, told, answer))).collect();
        let mut lines = Vec::new();
        let mut recalled = Vec::new();
        let mut person = Value::Null;
        let mut head = None;
        match answered.remove("notes.find") {
            None => {}
            Some(Err(e)) => return said(&e),
            Some(Ok(found)) => {
                person = found.pointer("/receipt/actor/id").cloned().unwrap_or(Value::Null);
                for hit in found["output"].as_array().into_iter().flatten().take(count) {
                    let (id, note) = (text_of(&hit["note"]["note"]), &hit["note"]);
                    recalled.push(format!("note {id}"));
                    lines.push(format!("- note {id}: \"{}\" (a note of kind {}, written by {})", one_line(&text_of(&note["title"]), 200), text_of(&note["kind"]), text_of(&note["writer"])));
                }
            }
        }
        // The kept turns of the room: those whose text holds the most of the turn's words, the newest first.
        if let (Some(room), Some(first)) = (room, answered.remove("talk.read.room")) {
            match first.and_then(|first| self.room_turns(room, Some(first))) {
                Err(e) => eprintln!("oneiron hook: the room's turns are not read: {e}"),
                Ok((turns, at_head, _)) => {
                    head = Some(at_head);
                    let mut kept: Vec<(usize, Value, Value, String)> = turns
                        .into_iter()
                        .filter(|t| t["end"] != "Incomplete")
                        .filter_map(|t| {
                            let text: Vec<String> =
                                t["messages"].as_array().into_iter().flatten().filter_map(|m| m["text"].as_str()).filter(|m| !m.starts_with(OPENED)).map(str::to_string).collect();
                            let text = text.join(" ");
                            let n = held_of(&words, &text);
                            (n > 0).then(|| (n, t["row"]["at"].clone(), t, text))
                        })
                        .collect();
                    kept.sort_by(|a, b| b.0.cmp(&a.0).then(b.1.as_u64().cmp(&a.1.as_u64())));
                    for (_, at, t, text) in kept.into_iter().take(count) {
                        recalled.push(format!("turn {}", text_of(&t["turn"])));
                        lines.push(format!("- turn {} in room {room}, kept by {} at {}: {}", text_of(&t["turn"]), text_of(&t["row"]["author"]), text_of(&at), one_line(&text, 400)));
                    }
                }
            }
        }
        // The person's open asks, each as the vault gives it.
        match answered.remove("checkin.open_asks").unwrap_or_else(|| Err("checkin.open_asks: not asked".into())) {
            Ok(asks) => {
                for ask in asks["output"].as_array().into_iter().flatten() {
                    lines.push(format!(
                        "- open ask {} ({}), asked by {}, on rung {}; checkin.answer takes it with the effect {}",
                        text_of(&ask["ask"]),
                        text_of(&ask["class"]),
                        text_of(&ask["asker"]),
                        text_of(&ask["rung"]),
                        text_of(&ask["effect"])
                    ));
                }
            }
            Err(e) => eprintln!("oneiron hook: the open asks are not read: {e}"),
        }
        if !lines.is_empty() {
            let who = if person.is_null() { String::new() } else { format!(" for {}", text_of(&person)) };
            println!("the vault recalls{who} ({} lines):", lines.len());
            for line in &lines {
                println!("{line}");
            }
        }
        // The turn is opened in the room: what was recalled for it (ids, no text) and what was asked.
        if let (Some(room), Some(head)) = (room, head) {
            let of = if recalled.is_empty() { String::new() } else { format!(" ({})", recalled.join(", ")) };
            let text = format!("{OPENED}: {} lines{of}\n{ASKED}{}", lines.len(), one_line(asked, 2000));
            if let Err(e) = self.post(room, &head, &Value::Null, &text, "Incomplete", told.last()) {
                eprintln!("oneiron hook: the turn is not opened in the room: {e}");
            }
        }
        ExitCode::SUCCESS
    }

    /// The notes the person wrote at the place since `at`, oldest first, as the line an end adds: `wrote: <kind>
    /// <note>, ...`; nothing when there is none (or the notes are not read).
    fn wrote_since(&self, person: &Value, at: &Value) -> String {
        let Ok(listed) = self.call("notes.list", "{\"kind\":null,\"tag\":null,\"about\":null,\"count\":null}") else { return String::new() };
        let mut wrote: Vec<(u64, String)> = listed["output"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|n| &n["writer"] == person && n["written"].as_u64() >= at.as_u64())
            .map(|n| (n["written"].as_u64().unwrap_or(0), format!("{} {}", text_of(&n["kind"]), text_of(&n["note"]))))
            .collect();
        wrote.sort();
        match wrote.is_empty() {
            true => String::new(),
            false => format!("\n{WROTE}{}", wrote.into_iter().map(|(_, n)| n).collect::<Vec<_>>().join(", ")),
        }
    }

    fn end(&self, input: &str) -> ExitCode {
        let Some(room) = &self.room else { return said(&format!("no room: give --room <id> or set {ROOM_VAR}")) };
        if self.place.is_none() {
            return said(&format!("no place: give --place <json> or set {PLACE_VAR} (it is what `id` prints)"));
        }
        let handed = Handed::of(input);
        let text = handed.whole();
        if text.trim().is_empty() {
            return said("the turn is empty: nothing kept");
        }
        let (turns, head, person) = match self.room_turns(room, None) {
            Ok(read) => read,
            Err(e) => return said(&e),
        };
        // The turn the person's last start opened, when it is still open: the end goes on with it and completes it.
        let open = turns.iter().rev().find(|t| t["end"] == "Incomplete" && t["row"]["author"] == person && t["messages"][0]["text"].as_str().is_some_and(|m| m.starts_with(OPENED)));
        let mut posted = Err(String::new());
        if let Some(open) = open {
            let going_on = handed.going_on(open["messages"][0]["text"].as_str().unwrap_or(""));
            posted = self.post(room, &head, &open["turn"], &format!("{going_on}{}", self.wrote_since(&person, &open["row"]["at"])), "Complete", None);
            if let Err(e) = &posted {
                eprintln!("oneiron hook: the open turn is not gone on with, the turn is kept as one of its own: {e}");
            }
        }
        match posted.or_else(|_| self.post(room, &head, &Value::Null, &text, "Complete", None)) {
            Ok(posted) => {
                println!("kept turn {} in room {room}", text_of(&posted["output"]["turn"]));
                ExitCode::SUCCESS
            }
            Err(e) => said(&e),
        }
    }
}

/// The first words of what an end keeps of what was asked, and of what was done and said.
const ASKED: &str = "asked: ";
const DONE: &str = "done and said: ";

/// What an end is handed: what was asked and what was said, when the input names them; else the turn as it is.
struct Handed {
    asked: Option<String>,
    said: Option<String>,
    plain: String,
}

impl Handed {
    /// Claude Code's `Stop` JSON gives what was last asked and what was said after it (from its transcript, or its
    /// `last_assistant_message`); a JSON with `asked` and `said` (or `prompt` and `response`) gives those; plain text
    /// of a company's loop, `asked: ...` then a line `done and said: ...`, gives those; anything else is the turn as
    /// it is.
    fn of(input: &str) -> Handed {
        let plain = input.trim().to_string();
        let Ok(Value::Object(o)) = serde_json::from_str::<Value>(input.trim()) else {
            let parts = plain.strip_prefix(ASKED.trim_end()).and_then(|rest| rest.split_once(&format!("\n{}", DONE.trim_end())));
            return match parts {
                Some((asked, said)) => Handed { asked: Some(asked.trim().to_string()), said: Some(said.trim().to_string()), plain },
                None => Handed { asked: None, said: None, plain },
            };
        };
        let field = |keys: &[&str]| keys.iter().find_map(|k| o.get(*k).and_then(Value::as_str)).map(str::to_string);
        let (mut asked, mut said) = (field(&["asked", "prompt"]), field(&["said", "response", "last_assistant_message"]));
        if let Some(path) = field(&["transcript_path"])
            && let Ok(log) = std::fs::read_to_string(&path)
        {
            let (a, s) = last_exchange(&log);
            asked = asked.or(a);
            if s.is_some() {
                said = s;
            }
        }
        Handed { asked, said, plain }
    }

    /// The turn's text, as a turn of its own keeps it.
    fn whole(&self) -> String {
        match (&self.asked, &self.said) {
            (None, None) => self.plain.clone(),
            (asked, said) => format!("{ASKED}{}\n{DONE}{}", asked.as_deref().unwrap_or_default(), said.as_deref().unwrap_or_default()),
        }
    }

    /// The text an end adds to the turn a start opened with `opened`: what was done and said alone when that start
    /// wrote the same asks (they stand in the turn once), else the whole turn.
    fn going_on(&self, opened: &str) -> String {
        match &self.asked {
            Some(asked) if one_line(opened, usize::MAX).contains(&format!("{ASKED}{}", one_line(asked, 2000))) => format!("{DONE}{}", self.said.as_deref().unwrap_or_default()),
            _ => self.whole(),
        }
    }
}

#[cfg(test)]
fn turn_of(input: &str) -> String {
    Handed::of(input).whole()
}

/// In a Claude Code transcript (JSON lines), the last prompt a person typed and the assistant's text after it.
fn last_exchange(log: &str) -> (Option<String>, Option<String>) {
    let (mut asked, mut said): (Option<String>, Vec<String>) = (None, Vec::new());
    for line in log.lines() {
        let Ok(entry) = serde_json::from_str::<Value>(line) else { continue };
        let content = &entry["message"]["content"];
        match entry["type"].as_str() {
            Some("user") => {
                let typed = match content {
                    Value::String(s) => Some(s.clone()),
                    Value::Array(parts) => {
                        let texts: Vec<&str> = parts.iter().filter(|p| p["type"] == "text").filter_map(|p| p["text"].as_str()).collect();
                        (!texts.is_empty() && !parts.iter().any(|p| p["type"] == "tool_result")).then(|| texts.join("\n"))
                    }
                    _ => None,
                };
                if let Some(typed) = typed {
                    asked = Some(typed);
                    said.clear();
                }
            }
            Some("assistant") => {
                for part in content.as_array().into_iter().flatten() {
                    if part["type"] == "text"
                        && let Some(t) = part["text"].as_str()
                    {
                        said.push(t.to_string());
                    }
                }
            }
            _ => {}
        }
    }
    (asked, (!said.is_empty()).then(|| said.join("\n")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_start_looks_up_the_words_that_carry_the_turn() {
        assert_eq!(words_of("Where do the grafted WALNUTS go, and the quince?"), vec!["grafted", "walnuts", "quince"]);
        assert_eq!(words_of_input("{\"prompt\":\"walnut grafting\",\"session_id\":\"s\"}"), "walnut grafting");
        assert_eq!(words_of_input("{\"hook_event_name\":\"SessionStart\"}"), "");
        assert_eq!(words_of_input("walnut grafting"), "walnut grafting");
    }

    #[test]
    fn no_word_is_left_out_for_its_length_and_no_turn_for_its_small_words() {
        assert_eq!(words_of("漢字 の 印刷"), vec!["漢字", "の", "印刷"]);
        assert_eq!(words_of("the CI of it"), vec!["ci"]);
        assert_eq!(words_of("who is it?"), vec!["who", "is", "it"]);
        assert_eq!(words_of(" ?! "), Vec::<String>::new());
        let words = vec!["漢字".to_string(), "walnut".to_string()];
        assert_eq!(held_of(&words, "漢字の印刷はwalnutsの後"), 1);
        assert_eq!(held_of(&words, "The Walnut, 漢字"), 2);
    }

    #[test]
    fn an_end_keeps_what_was_asked_and_what_was_said() {
        assert_eq!(turn_of("  the walnuts go north  "), "the walnuts go north");
        assert_eq!(turn_of("{\"asked\":\"where\",\"said\":\"north\"}"), "asked: where\ndone and said: north");
        let dir = tempfile::tempdir().unwrap();
        let log = dir.path().join("t.jsonl");
        let lines = [
            json!({"type": "user", "message": {"content": "first"}}),
            json!({"type": "assistant", "message": {"content": [{"type": "text", "text": "old"}]}}),
            json!({"type": "user", "message": {"content": [{"type": "text", "text": "where do the walnuts go"}]}}),
            json!({"type": "assistant", "message": {"content": [{"type": "tool_use", "name": "Read"}]}}),
            json!({"type": "user", "message": {"content": [{"type": "tool_result", "content": "x"}]}}),
            json!({"type": "assistant", "message": {"content": [{"type": "text", "text": "north, by the quince hedge"}]}}),
        ];
        std::fs::write(&log, lines.iter().map(Value::to_string).collect::<Vec<_>>().join("\n")).unwrap();
        let stop = json!({"session_id": "s", "transcript_path": log, "hook_event_name": "Stop"}).to_string();
        assert_eq!(turn_of(&stop), "asked: where do the walnuts go\ndone and said: north, by the quince hedge");
    }

    #[test]
    fn an_end_that_goes_on_with_its_start_carries_the_asks_no_second_time() {
        let opened = format!("{OPENED}: 0 lines\nasked: read page 3 say which kanji were missed");
        let json = Handed::of("{\"asked\":\"read page 3\\nsay which kanji were missed\",\"said\":\"41 lines kept\"}");
        assert_eq!(json.going_on(&opened), "done and said: 41 lines kept");
        let line = Handed::of("asked: read page 3\nsay which kanji were missed\ndone and said: 41 lines kept\n");
        assert_eq!((line.whole(), line.going_on(&opened)), ("asked: read page 3\nsay which kanji were missed\ndone and said: 41 lines kept".to_string(), "done and said: 41 lines kept".to_string()));
        let other = Handed::of("{\"asked\":\"read page 4\",\"said\":\"done\"}");
        assert_eq!(other.going_on(&opened), "asked: read page 4\ndone and said: done");
        assert_eq!(Handed::of("the walnuts go north").going_on(&opened), "the walnuts go north");
    }
}
