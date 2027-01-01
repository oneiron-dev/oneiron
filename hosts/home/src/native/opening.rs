//! Open one native turn. Authority, the winning reason, the brief and the choice of
//! extracts come from the caller; neither a model nor a closing hook runs here.
use core_pack_api::base::{fingerprint::file_hash, hex};
use host_node::hook::stream::StartReceipt;
use host_node::{
    door::{self, OwnKey},
    hook,
};
use pack_talk::forms::{End, RoomPage, TurnRead, TurnSeen};
use serde_json::{Value, json};
use std::path::Path;
use std::process::Command;

/// Additional forms of the existing two-string edit call in a program opening.
pub(super) const PROGRAM_EDITS: &str = r#"
For a batch or deletion, find the builder's edit call with `await help("program.builder")`.
Await that call with `{before:"", after:JSON.stringify(change)}`.
Use {op:"delete_file",path:"..."} for an assigned tracked file or {op:"edit_batch",changes:[...]}
for 1 to 32 changes in one commit. Entries are {op:"edit",before:"...",after:"..."} (optional path),
{op:"create_file",path:"...",content:"..."} or {op:"delete_file",path:"..."}.
Creation and deletion require explicit permission."#;

pub struct Input<'a> {
    pub program: &'a Path,
    pub door: &'a Path,
    pub key: &'a Path,
    pub builder: &'a str,
    pub place: &'a str,
    pub room: &'a str,
    pub table: &'a str,
    pub session: &'a str,
    pub instructions: &'a str,
    pub contract: &'a str,
    pub entries: &'a str,
    pub notice: Option<&'a str>,
    pub reason: &'a str,
    pub brief: &'a str,
    /// One extract per file supplied by the host, in opening order.
    pub extracts: &'a [&'a str],
    pub window: usize,
    pub reserve: usize,
    pub measure: fn(&str, &str) -> usize,
}

pub struct First {
    pub turn: String,
    pub system: String,
    pub data: String,
}

pub fn open(i: &Input<'_>) -> Result<First, String> {
    let seat = Seat::new(i)?;
    if seat.binding()?.is_some() {
        return Err("session already used in this room".into());
    }
    let start = start(i)?;
    // A hook can print the entire recall and exit zero even when its post failed.
    let turn = seat
        .binding()?
        .ok_or("no new opening for the builder's session")?;
    let system = format!("{}\n{}", i.instructions, i.contract);
    let mut data = match seat.receipt(&turn)? {
        Some(receipt) => seat.framed(&start, &turn, &receipt)?,
        None => seat.recall(&start)?,
    };
    let fields = [i.entries]
        .into_iter()
        .chain(i.notice)
        .chain([i.reason, i.brief])
        .chain(i.extracts.iter().copied());
    for field in fields {
        data.push('\n');
        data.push_str(field);
    }
    let used = (i.measure)(&system, &data);
    if used.checked_add(i.reserve).is_none_or(|n| n > i.window) {
        return Err("opening and reserved output exceed the live window".into());
    }
    Ok(First { turn, system, data })
}

fn start(i: &Input<'_>) -> Result<String, String> {
    // The starter's choice of the earlier work a start shows survives the cleared
    // environment, and only as a word the hook knows: an unknown word never widens.
    let handoff = hook::Handoff::named(std::env::var(hook::HANDOFF_VAR).ok().as_deref());
    let output = Command::new(i.program)
        .env_clear()
        .env(door::DOOR_VAR, i.door)
        // Read here before a model reads it: the recall's heading and the reads its lines name
        // are found by full ids, which a start shows only when asked.
        .env(hook::REPLY_VIEW_VAR, hook::FULL_VIEWS[0])
        .envs(handoff.map(|choice| (hook::HANDOFF_VAR, choice.word())))
        .arg("--as")
        .arg(i.key)
        .args([
            "hook",
            "start",
            "--place",
            i.place,
            "--room",
            i.room,
            "--table",
            i.table,
            "--session",
            i.session,
            "--query",
            i.reason,
        ])
        .output()
        .map_err(|e| format!("hook start: {e}"))?;
    if !output.status.success() {
        return Err("hook start failed".into());
    }
    String::from_utf8(output.stdout).map_err(|_| "unreadable hook start".into())
}

struct Seat<'a> {
    i: &'a Input<'a>,
    key: OwnKey,
    place: Value,
    table: Value,
}

impl<'a> Seat<'a> {
    fn new(i: &'a Input<'a>) -> Result<Self, String> {
        let required = [
            i.builder,
            i.room,
            i.session,
            i.instructions,
            i.contract,
            i.entries,
            i.reason,
            i.brief,
        ];
        if required.iter().any(|s| s.trim().is_empty()) {
            return Err("missing opening context".into());
        }
        // The hook folds whitespace and bounds session names. Never open under an alias.
        if i.session.chars().count() > 200
            || i.session.split_whitespace().collect::<Vec<_>>().join(" ") != i.session
        {
            return Err("session would change at hook start".into());
        }
        let place = |s| {
            serde_json::from_str::<Value>(s)
                .ok()
                .filter(|v| !v.is_null())
                .ok_or("missing place or table")
        };
        Ok(Self {
            i,
            key: OwnKey::open(i.key)?,
            place: place(i.place)?,
            table: place(i.table)?,
        })
    }

    fn read(&self, place: &Value, verb: &str, args: Value) -> Result<Value, String> {
        let params = json!({"verb":verb,"args":args,"place":place});
        let (mut reply, _) = door::call_as(self.i.door, &self.key, &params.to_string())
            .map_err(|e| format!("{verb}: {e}"))?;
        let result = &mut reply["result"];
        if result["answer"] != "done" || result["receipt"]["actor"]["id"] != self.i.builder {
            return Err(format!("{verb} not answered for the builder"));
        }
        Ok(result["output"].take())
    }

    // A room has branches. Page the read, not just the head's chain. Check the end
    // on the last message (TurnSeen.end), not the immutable end on its first row.
    fn binding(&self) -> Result<Option<String>, String> {
        let mut found = None;
        let mut after = None;
        loop {
            let args = json!({"room":self.i.room,"order":"NewestFirst","after":after,"rows":null});
            let page: RoomPage =
                serde_json::from_value(self.read(&self.place, "talk.read.room", args)?)
                    .map_err(|_| "invalid room page")?;
            for turn in page.turns {
                if let Some(id) = self.opening(&turn)?
                    && found.replace(id).is_some()
                {
                    return Err("ambiguous opening".into());
                }
            }
            let Some(next) = page.next_after else {
                return Ok(found);
            };
            if after == Some(next) {
                return Err("room read did not advance".into());
            }
            after = Some(next);
        }
    }

    fn opening(&self, t: &TurnSeen) -> Result<Option<String>, String> {
        if t.row.author.to_hex() != self.i.builder || t.row.room.to_hex() != self.i.room {
            return Ok(None);
        }
        let text = whole(t)?;
        // Only the marker just below the opening header counts. The literal query
        // can itself contain lines that look like session markers.
        let mut lines = text.lines();
        let first = lines.next().unwrap_or_default();
        let session = lines.next().and_then(|s| s.strip_prefix(hook::SESSION));
        if !first
            .strip_prefix(hook::OPENED)
            .is_some_and(|s| s.starts_with(": "))
            || session != Some(self.i.session)
        {
            return Ok(None);
        }
        let asked = text.split_once("\nasked: ").map(|(_, q)| q);
        if t.end != End::Incomplete || asked != Some(self.i.reason) {
            return Err("session's turn is closed or has a different query".into());
        }
        Ok(Some(t.turn.to_hex()))
    }

    // A start the Board framed returns before the recall's heading. The host wrote its own receipt of that very
    // turn: with none, the start is the plain one and every check of it stands.
    fn receipt(&self, turn: &str) -> Result<Option<StartReceipt>, String> {
        let file = self
            .i
            .key
            .join("start-receipts")
            .join(format!("{turn}.json"));
        match std::fs::read(file) {
            Ok(bytes) => serde_json::from_slice(&bytes)
                .map(Some)
                .map_err(|_| "unreadable start receipt".into()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(_) => Err("start receipt unavailable".into()),
        }
    }

    // The frame is whole when the receipt is of this turn, session, scope and epoch, starts from nothing (a new
    // session has no frame to build on), and names the very bytes the hook wrote. A frame fitted to its bounds says
    // what it left out; one that ran out of time, or could not read a part, is no opening.
    fn framed(&self, start: &str, turn: &str, receipt: &StartReceipt) -> Result<String, String> {
        let scope = json!({
            "session": self.i.session,
            "place": self.i.place,
            "room": self.i.room,
            "table": self.i.table,
            "person": self.i.builder,
        });
        let session = hex::encode(self.i.session.as_bytes());
        let epoch = match std::fs::read_to_string(self.i.key.join("start-epochs").join(session)) {
            Ok(epoch) => epoch,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
            Err(_) => return Err("start epoch unavailable".into()),
        };
        if receipt.turn != turn
            || receipt.session.as_deref() != Some(self.i.session)
            || receipt.scope != scope
            || receipt.epoch != epoch
        {
            return Err("the start receipt is of another opening".into());
        }
        if receipt.frame != "keyframe" || receipt.base.is_some() {
            return Err("a first opening builds on no earlier frame".into());
        }
        if !matches!(receipt.outcome.as_str(), "complete" | "cut") {
            return Err(format!("incomplete framed start: {}", receipt.outcome));
        }
        if receipt.bytes != start.len()
            || receipt.blake3 != hex::encode(&file_hash(start.as_bytes()))
        {
            return Err("the start is not the bytes its receipt names".into());
        }
        Ok(start.to_owned())
    }

    fn check_recall(&self, start: &str) -> Result<(), String> {
        let heading = format!("the vault recalls for {} (", self.i.builder);
        let mut lines = start.lines();
        let count = lines
            .find_map(|l| l.strip_prefix(&heading))
            .and_then(|s| s.strip_suffix(" lines):"))
            .and_then(|n| n.parse::<usize>().ok())
            .ok_or("missing builder recall")?;
        let shown = lines
            .take_while(|l| !l.starts_with(hook::START_END))
            .count();
        if count == 0 || count != shown || start.lines().any(|l| l.starts_with(hook::PARTIAL)) {
            return Err("incomplete builder recall".into());
        }
        Ok(())
    }

    fn recall(&self, start: &str) -> Result<String, String> {
        self.check_recall(start)?;
        let map = self.start_map(start)?;
        let mut out = String::new();
        let mut lines = start.split_inclusive('\n').peekable();
        while let Some(line) = lines.next() {
            out.push_str(line);
            let head = line.trim_end_matches('\n');
            if let Some(read) = self.more(head)? {
                // Direction and charter heads can be followed by a multi-line preview.
                while let Some(body) = lines.next_if(|s| s.starts_with("  | ")) {
                    out.push_str(body);
                }
                out.push_str(&read);
                out.push('\n');
            }
        }
        out.push_str(&map);
        Ok(out)
    }

    // The pipe sees the entire start, even above the harness preview limit. Only
    // its map may be abbreviated. Follow the one read the heading names, never
    // dispatch arbitrary calls found in the recalled words.
    fn start_map(&self, start: &str) -> Result<String, String> {
        let start = match start.split_once('\n') {
            Some((line, rest)) if line.starts_with(hook::ENDED_WITHOUT_END) => rest,
            _ => start,
        };
        let Some(head) = start
            .lines()
            .next()
            .filter(|l| l.starts_with(hook::START_HEAD))
        else {
            return Ok(String::new());
        };
        let total = start.chars().count();
        if !start.ends_with(&format!("{}{total} characters in all\n", hook::START_END)) {
            return Err("incomplete long start".into());
        }
        let Some((_, call)) = head.split_once(hook::READ_AGAIN) else {
            return Ok(String::new());
        };
        let map = if call == format!("{} {{}}", hook::MAP_TOOL) {
            std::fs::read_to_string(self.i.key.join(hook::START_MAP))
                .map_err(|_| "start map unavailable")?
        } else {
            self.link(
                call.strip_prefix("memory.read_document_at ")
                    .ok_or("unknown map read")?,
            )?
        };
        let shape = |s: &str| {
            s.lines()
                .skip(1)
                .take_while(|l| l.starts_with(hook::START_PART))
                .map(|l| l.split_once(':').map(|p| p.0.to_owned()))
                .collect::<Vec<_>>()
        };
        if !map.starts_with(&format!("{}{total} characters", hook::START_HEAD))
            || shape(&map) != shape(start)
        {
            return Err("wrong start map".into());
        }
        Ok(map)
    }

    fn document(&self, place: &Value, args: Value) -> Result<String, String> {
        let read = self.read(place, "memory.read_document_at", args)?;
        if !read["next_offset"].is_null() {
            return Err("incomplete document".into());
        }
        read["text"]
            .as_str()
            .map(str::to_owned)
            .ok_or_else(|| "missing document".into())
    }

    fn link(&self, args: &str) -> Result<String, String> {
        self.document(
            &self.place,
            serde_json::from_str(args).map_err(|_| "invalid document read")?,
        )
    }

    fn more(&self, line: &str) -> Result<Option<String>, String> {
        if (line.starts_with(hook::PERSONAL_NOTE)
            || line.starts_with("- the charter is shown to ")
            || line.starts_with("- the handover is shown to "))
            && let Some((_, args)) = line.rsplit_once(": memory.read_document_at ")
        {
            return self.link(args).map(Some);
        }
        if let Some(note) = line.strip_prefix("- the direction at the table, note ")
            && let Some((head, rest)) = note.split_once("; more of it from character ")
        {
            let offset = rest
                .split(',')
                .next()
                .and_then(|n| n.parse().ok())
                .ok_or("invalid direction offset")?;
            let (id, pin) = head
                .split_once(" at its version ")
                .ok_or("missing direction version")?;
            return self.pinned(&self.table, id, pin, offset).map(Some);
        }
        if line.ends_with("...") {
            return self.preview(line);
        }
        Ok(None)
    }

    fn pinned(&self, place: &Value, id: &str, rest: &str, offset: u64) -> Result<String, String> {
        let pin = rest
            .split([',', ')'])
            .next()
            .expect("split has a first segment");
        self.document(
            place,
            json!({"document":{"entity":id,"fork":null},"at":pin,"offset":offset}),
        )
    }

    fn preview(&self, line: &str) -> Result<Option<String>, String> {
        if let Some(note) = line.strip_prefix("- note ")
            && let Some((_, pin)) = note.split_once("; your newest plan, at its version ")
        {
            let id = note.split_once(':').ok_or("missing plan id")?.0;
            return self.pinned(&self.place, id, pin, 0).map(Some);
        }
        if let Some(rest) = line.strip_prefix("- turn ") {
            let id = rest.split_once(" in room ").ok_or("missing turn id")?.0;
            let args = json!({"room":self.i.room,"turn":id});
            let read: TurnRead =
                serde_json::from_value(self.read(&self.place, "talk.read.turn", args)?)
                    .map_err(|_| "invalid turn read")?;
            let turn = read.turn.ok_or("missing recalled turn")?;
            // Like hook start's scored_text, omit earlier opening messages.
            let mut text = String::new();
            for message in turn.messages {
                let body = message.text.ok_or("recalled turn not visible in full")?;
                if !body.starts_with(hook::OPENED) {
                    text.push_str(&body);
                }
            }
            return Ok(Some(text));
        }
        if let Some(rest) = line.strip_prefix("- task ") {
            let id = rest.split_once(' ').ok_or("missing task id")?.0;
            let task = self.read(&self.table, "tasks.get", json!({"task":id}))?;
            return Ok(Some(
                task["line"].as_str().ok_or("missing task line")?.to_owned(),
            ));
        }
        Ok(None)
    }
}

fn whole(t: &TurnSeen) -> Result<String, String> {
    t.messages
        .iter()
        .map(|m| m.text.as_deref())
        .collect::<Option<String>>()
        .ok_or_else(|| "turn not visible in full".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::io::{BufRead, BufReader, Write};
    use std::os::unix::net::UnixListener;

    #[test]
    fn program_edits_show_the_payload_without_naming_a_verb() {
        assert!(!PROGRAM_EDITS.contains("program.builder."));
        assert!(PROGRAM_EDITS.contains(r#"{before:"", after:JSON.stringify(change)}"#));
        assert!(PROGRAM_EDITS.contains("delete_file"));
        assert!(PROGRAM_EDITS.contains("edit_batch"));
        assert!(PROGRAM_EDITS.contains("create_file"));
    }

    const START: &str = "the whole start the Board framed\n";

    /// A framed start is an opening only as its own receipt says it: every field that names another opening, an earlier
    /// frame, other bytes or a start that is not whole refuses it.
    #[test]
    fn a_framed_start_is_taken_on_its_own_receipt_alone() {
        let folder = std::env::temp_dir().join(format!("framed-start-{}", door::fresh_name()));
        OwnKey::make(&folder).unwrap();
        let input = Input {
            program: Path::new("/none"),
            door: Path::new("/none"),
            key: &folder,
            builder: "builder",
            place: "\"own\"",
            room: "room",
            table: "\"orders\"",
            session: "session-1",
            instructions: "instructions",
            contract: "contract",
            entries: "entries",
            notice: None,
            reason: "reason",
            brief: "brief",
            extracts: &[],
            window: 0,
            reserve: 0,
            measure: |system, data| system.len() + data.len(),
        };
        let seat = Seat::new(&input).unwrap();
        let framed = |receipt: &Value| {
            let receipt: StartReceipt = serde_json::from_value(receipt.clone()).unwrap();
            seat.framed(START, "turn-1", &receipt)
        };
        let scope = json!({
            "session": input.session, "place": input.place, "room": input.room, "table": input.table,
            "person": input.builder,
        });
        let own = json!({
            "turn": "turn-1", "session": input.session, "scope": scope, "epoch": "",
            "frame": "keyframe", "sequence": 1, "base": null, "bytes": START.len(),
            "blake3": hex::encode(&file_hash(START.as_bytes())), "bar": 0, "count": 1,
            "byte_limit": 4096, "sources": null, "deadline_ms": 10_000, "rank_ms": 1,
            "outcome": "complete", "rank": "ranked", "cuts": null, "model_calls": 0, "judge": "off",
            "rerank": "skipped", "recall": [], "state": [], "recovery": [],
        });
        let but = |field: &str, other: Value| {
            let mut receipt = own.clone();
            receipt[field] = other;
            receipt
        };
        assert_eq!(framed(&own).as_deref(), Ok(START));
        assert_eq!(framed(&but("outcome", json!("cut"))).as_deref(), Ok(START));
        let mut elsewhere = scope.clone();
        elsewhere["room"] = json!("another room");
        for (field, other) in [
            ("turn", json!("turn-2")),
            ("session", json!("session-2")),
            ("session", Value::Null),
            ("scope", elsewhere),
            ("epoch", json!("epoch-1")),
            ("frame", json!("delta")),
            ("base", json!(1)),
            ("bytes", json!(START.len() + 1)),
            ("blake3", json!(hex::encode(&file_hash(b"other words")))),
            ("outcome", json!("partial")),
            ("outcome", json!("deadline")),
        ] {
            let told = framed(&but(field, other.clone()));
            assert!(told.is_err(), "{field} {other}");
        }
        // The session's epoch is the one its folder names now.
        let epochs = folder.join("start-epochs");
        std::fs::create_dir_all(&epochs).unwrap();
        let epoch = epochs.join(hex::encode(input.session.as_bytes()));
        std::fs::write(epoch, "epoch-1").unwrap();
        assert!(framed(&own).is_err());
        assert!(framed(&but("epoch", json!("epoch-1"))).is_ok());
        std::fs::remove_dir_all(&folder).unwrap();
    }

    // A done read naming another actor must not be taken as the builder's own read.
    #[test]
    fn a_done_read_whose_receipt_names_another_actor_is_not_the_builders() {
        let dir = tempfile::tempdir().unwrap();
        let key_folder = dir.path().join("seat");
        let own = OwnKey::make(&key_folder).unwrap();
        let builder = "builder".to_string();
        let other = "someone-else".to_string();
        let door = dir.path().join("door.sock");
        let listener = UnixListener::bind(&door).unwrap();
        let challenge = json!({
            "vault": null,
            "machine": serde_json::to_value(own.public().id()).unwrap(),
            "nonce": Value::Array(vec![Value::from(0); 32]),
            "at": 0
        });
        drop(own);
        let good = builder.clone();
        let bad = other.clone();
        std::thread::spawn(move || {
            let mut calls = 0usize;
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { continue };
                let Ok(copy) = stream.try_clone() else {
                    continue;
                };
                let mut reader = BufReader::new(copy);
                let mut line = String::new();
                if reader.read_line(&mut line).unwrap_or(0) == 0 {
                    continue;
                }
                let request: Value = serde_json::from_str(&line).unwrap_or(Value::Null);
                let id = request["id"].clone();
                let reply = match request["method"].as_str() {
                    Some("challenge") => {
                        json!({"jsonrpc": "2.0", "id": id, "result": {"challenge": challenge.clone()}})
                    }
                    Some("call") => {
                        let actor = if calls == 0 { &good } else { &bad };
                        calls += 1;
                        json!({"jsonrpc": "2.0", "id": id, "result": {"answer": "done", "receipt": {"actor": {"id": actor}}, "output": {"ok": true}}})
                    }
                    _ => json!({"jsonrpc": "2.0", "id": 0, "result": null}),
                };
                let _ = writeln!(stream, "{reply}");
                let _ = stream.flush();
            }
        });
        let input = Input {
            program: Path::new("oneiron"),
            door: &door,
            key: &key_folder,
            builder: &builder,
            place: "{}",
            room: "room",
            table: "{}",
            session: "session",
            instructions: "instructions",
            contract: "contract",
            entries: "entries",
            notice: None,
            reason: "reason",
            brief: "brief",
            extracts: &[],
            window: 1_000_000,
            reserve: 0,
            measure: |system, data| system.len() + data.len(),
        };
        let seat = Seat {
            i: &input,
            key: OwnKey::open(&key_folder).unwrap(),
            place: json!({}),
            table: json!({}),
        };
        let place = json!({});
        assert_eq!(
            seat.read(&place, "talk.read.room", json!({})).unwrap(),
            json!({"ok": true}),
            "a done read for the builder is the builder's read"
        );
        let refused = seat.read(&place, "talk.read.room", json!({})).unwrap_err();
        assert!(
            refused.contains("not answered for the builder"),
            "{refused}"
        );
    }
}
