//! A lead borrows the hook's fit. Only the hook advances its cursor; neither
//! reading current work nor rebuilding a step's Board is a delivery through it.
use core_pack_api::base::{
    fingerprint::{Id, Purpose, file_hash},
    hex,
};
use host_node::{
    door::{self, OwnKey},
    hook::{self, start_blocks, stream::StartReceipt},
};
use pack_talk::forms::{End, MessageSeen, OpenAsks, TurnRead, TurnSeen};
use serde_json::{Value, json};
use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

/// Why an input is not made when everything stands and only its bytes are too many.
pub const EXCEEDS: &str = "lead input exceeds live window";

/// Only a lost door read may be retried. A smaller request can remedy a window
/// overflow, but never a refusal or a change to the opening.
#[derive(Debug)]
pub enum InputError {
    Lost(&'static str, std::io::Error),
    Refused(String),
    Exceeds,
}

type Read<T> = Result<T, InputError>;

impl From<String> for InputError {
    fn from(why: String) -> Self {
        Self::Refused(why)
    }
}

impl From<&str> for InputError {
    fn from(why: &str) -> Self {
        Self::Refused(why.into())
    }
}

impl InputError {
    // Unlike a read of an existing opening, the hook start itself is not repeatable.
    fn at_start(self) -> String {
        match self {
            Self::Lost(verb, error) => format!("{verb}: {error}"),
            Self::Refused(why) => why,
            Self::Exceeds => EXCEEDS.into(),
        }
    }
}

#[cfg(test)]
impl PartialEq<&str> for InputError {
    fn eq(&self, other: &&str) -> bool {
        matches!(self, Self::Refused(why) if why == *other)
    }
}

pub struct Input<'a> {
    pub program: &'a Path,
    pub door: &'a Path,
    pub key: &'a Path,
    pub person: &'a str,
    pub place: &'a str,
    pub room: &'a str,
    pub session: &'a str,
    pub wake: &'a str,
    pub model: &'a str,
    pub system: &'a str,
    pub steps: &'a str,
    pub prior: Option<&'a Opening>,
    pub compact: bool,
    pub window: usize,
    pub reserve: usize,
    pub measure: fn(&str, &str) -> usize,
}

pub struct Opening {
    pub turn: String,
    pub fitted: String,
    context: String,
    proof: String,
    frame: Option<Frame>,
}

struct Frame {
    receipt: StartReceipt,
    record: String,
    cursor: Value,
    baseline: Option<String>,
}

fn digest(bytes: &[u8]) -> String {
    hex::encode(&file_hash(bytes))
}

impl Input<'_> {
    fn scope(&self) -> Value {
        json!({"person":self.person,"place":self.place,"room":self.room,
               "session":self.session,"table":null})
    }

    fn context(&self) -> String {
        digest(
            json!([
                self.scope(),
                self.model,
                self.system,
                self.key.as_os_str().as_encoded_bytes()
            ])
            .to_string()
            .as_bytes(),
        )
    }

    fn session_file(&self, dir: &str) -> PathBuf {
        self.key
            .join(dir)
            .join(hex::encode(self.session.as_bytes()))
    }

    fn cursor(&self) -> Result<Value, String> {
        let name = digest(self.scope().to_string().as_bytes());
        let bytes =
            fs::read(self.key.join("start-cursors").join(&name)).map_err(|e| e.to_string())?;
        let cursor: Value = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
        if cursor["scope"] != name || !cursor["delivered"].is_object() {
            return Err("wrong start cursor".into());
        }
        Ok(cursor)
    }

    fn record(&self, turn: &str) -> Result<Vec<u8>, String> {
        fs::read(self.key.join("start-receipts").join(format!("{turn}.json")))
            .map_err(|e| e.to_string())
    }

    fn start(&self, fresh: bool) -> Result<String, String> {
        let mut command = Command::new(self.program);
        command
            .env_clear()
            .env(door::DOOR_VAR, self.door)
            // The fit is proved against its receipt, which names full ids: a start shows them only
            // when asked.
            .env(hook::REPLY_VIEW_VAR, hook::FULL_VIEWS[0])
            .arg("--as")
            .arg(self.key)
            .args([
                "hook",
                "start",
                "--place",
                self.place,
                "--room",
                self.room,
                "--session",
                self.session,
                "--query",
                self.wake,
            ]);
        if fresh {
            command.args(["--cause", "compact"]);
        }
        let out = command.output().map_err(|e| format!("hook start: {e}"))?;
        if !out.status.success() {
            return Err("hook start failed".into());
        }
        String::from_utf8(out.stdout).map_err(|e| e.to_string())
    }
}

pub fn open(i: &Input<'_>) -> Result<Opening, String> {
    let reader = Reader::new(i)?;
    let board = reader.board_active().map_err(InputError::at_start)?;
    // Refuse to start in somebody else's room, even if some Notes reads work.
    reader
        .read(
            "talk.read.room",
            json!({"room":i.room,"after":null,"rows":1,"limit":0}),
        )
        .map_err(InputError::at_start)?;
    let context = i.context();
    let prior = i.prior.filter(|p| !i.compact && p.context == context);
    let base = prior.and_then(|p| {
        p.frame.as_ref().filter(|f| {
            p.turn == f.receipt.turn
                && digest(p.fitted.as_bytes()) == f.receipt.blake3
                && f.current(i)
        })
    });
    let previous = reader.marked_turn().ok();
    let fitted = i.start(if board {
        base.is_none()
    } else {
        prior.is_none()
    })?;
    let turn = reader.marked_turn()?;
    if previous.as_ref() == Some(&turn) || fitted.starts_with(hook::GIVEN_AT_DOOR) {
        return Err("no fresh opening".into());
    }
    let frame = if board {
        Some(Frame::load(i, &turn, &fitted, base)?)
    } else {
        if fitted.is_empty() || i.record(&turn).is_ok() {
            return Err("unexpected legacy start".into());
        }
        None
    };
    let (proof, _) = reader
        .compose(&turn, &fitted, frame.as_ref())
        .map_err(InputError::at_start)?;
    Ok(Opening {
        turn,
        fitted,
        context,
        proof,
        frame,
    })
}

impl Opening {
    pub fn input(&self, i: &Input<'_>) -> Read<(String, String)> {
        let reader = Reader::new(i)?;
        if i.context() != self.context
            || reader.marked_turn()? != self.turn
            || reader.board_active()? != self.frame.is_some()
            || self
                .frame
                .as_ref()
                .is_some_and(|f| !f.current(i) || !f.baseline_held(i))
        {
            return Err("opening no longer current".into());
        }
        let (proof, data) = reader.compose(&self.turn, &self.fitted, self.frame.as_ref())?;
        if proof != self.proof {
            return Err("opening sources changed".into());
        }
        Ok((i.system.to_owned(), data))
    }
}

impl Frame {
    fn baseline_held(&self, i: &Input<'_>) -> bool {
        let Some(record) = &self.baseline else {
            return true;
        };
        !i.compact
            && i.prior
                .and_then(|p| p.frame.as_ref())
                .is_some_and(|f| &f.record == record)
    }

    fn current(&self, i: &Input<'_>) -> bool {
        let r = &self.receipt;
        i.record(&r.turn)
            .is_ok_and(|bytes| digest(&bytes) == self.record)
            && i.cursor().is_ok_and(|c| c == self.cursor)
            && fs::read_to_string(i.session_file("start-epochs")).is_ok_and(|s| s == r.epoch)
    }

    fn load(i: &Input<'_>, turn: &str, fitted: &str, base: Option<&Frame>) -> Result<Self, String> {
        let bytes = i.record(turn)?;
        let r: StartReceipt = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
        let cursor = i.cursor()?;
        let chain = match base {
            None => r.frame == "keyframe" && r.base.is_none() && r.sequence == 1,
            Some(old) => {
                r.frame == "delta"
                    && old.receipt.epoch == r.epoch
                    && r.base == Some(old.receipt.sequence)
                    && old.receipt.sequence.checked_add(1) == Some(r.sequence)
            }
        };
        if !chain
            || r.turn != turn
            || r.session.as_deref() != Some(i.session)
            || r.scope != i.scope()
            || cursor["epoch"] != r.epoch
            || cursor["sequence"] != r.sequence
            || hex::decode::<32>(&r.epoch).is_none()
            || fs::read_to_string(i.session_file("start-epochs")).map_err(|e| e.to_string())?
                != r.epoch
            || r.bytes != fitted.len()
            || r.bytes > r.byte_limit
            || r.blake3 != digest(fitted.as_bytes())
            || r.model_calls != 0
            || (!fitted.is_empty() && !fitted.ends_with('\n'))
            || r.cuts["bytes"]
                .as_u64()
                .is_none_or(|n| n < r.recovery.len() as u64)
            || (fitted.is_empty() && (!r.state.is_empty() || !r.recall.is_empty()))
        {
            return Err("unproved hook fit or baseline".into());
        }
        // The only cursor edits allowed are complete fitted state units. In
        // particular, a cut edit cannot replace even a previously seen version.
        let mut expected = base
            .and_then(|b| b.cursor["delivered"].as_object())
            .cloned()
            .unwrap_or_default();
        for key in &r.state {
            let (kind, id) = key.split_once(':').ok_or("invalid state key")?;
            if r.recovery.contains(key) || kind == "board" {
                return Err("invalid delivery".into());
            }
            match kind {
                "removed" => {
                    let (group, item) = id.split_once(':').ok_or("invalid removal")?;
                    let line = format!("- removed {group} {item}");
                    if expected.remove(id).is_none() || !fitted.lines().any(|s| s == line) {
                        return Err("unproved removal".into());
                    }
                }
                "plan" | "decision" | "result" | "project" | "handover" | "ask" | "outside" => {
                    let rev = &cursor["delivered"][key];
                    if rev.as_str().and_then(hex::decode::<32>).is_none() || !fitted.contains(id) {
                        return Err("missing fitted state".into());
                    }
                    expected.insert(key.clone(), rev.clone());
                }
                _ => {}
            }
        }
        if Value::Object(expected) != cursor["delivered"] {
            return Err("cursor and fit disagree".into());
        }
        Ok(Self {
            receipt: r,
            record: digest(&bytes),
            cursor,
            baseline: base.map(|old| old.record.clone()),
        })
    }

    fn references(&self, refs: &BTreeSet<&str>, fitted: &str) -> Result<(), String> {
        let r = &self.receipt;
        let mut expected = BTreeSet::new();
        for key in &r.state {
            let (kind, id) = key.split_once(':').ok_or("invalid state key")?;
            let what = match kind {
                "plan" | "decision" | "result" | "handover" | "project" | "charter" => "note",
                "answer" | "outside" => "turn",
                "word" => "word",
                _ => continue,
            };
            expected.insert(format!("{what} {id}"));
        }
        for hit in &r.recall {
            let tag = format!("{} {}", hit.kind, hit.id);
            if r.rank != "ranked"
                || u64::from(hit.score_milli) <= r.bar
                || !matches!(hit.kind.as_str(), "note" | "turn")
                || !fitted.lines().any(|l| l.starts_with(&format!("- {tag}")))
                || !expected.insert(tag)
            {
                return Err("invalid recall".into());
            }
        }
        for &tag in refs {
            if !expected.remove(tag)
                && !(tag.starts_with("report ") && r.state.iter().any(|k| k == "reports:owed"))
                && !(tag.starts_with("turn ") && r.state.iter().any(|k| k == "notice:unkept"))
            {
                return Err("unexpected opening reference".into());
            }
        }
        if !expected.is_empty() {
            return Err("unposted reference".into());
        }
        Ok(())
    }
}

/// The messages of the post that opened `turn`: up to the first that ends one, before anything said since.
fn opening_post(turn: &TurnSeen) -> &[MessageSeen] {
    let ends = turn.messages.iter().position(|m| m.row.end.is_some());
    &turn.messages[..ends.map_or(turn.messages.len(), |at| at + 1)]
}

struct Reader<'a> {
    i: &'a Input<'a>,
    key: OwnKey,
    place: Value,
}

impl<'a> Reader<'a> {
    fn new(i: &'a Input<'a>) -> Result<Self, String> {
        let place: Value = serde_json::from_str(i.place).map_err(|e| e.to_string())?;
        if place.is_null()
            || [i.person, i.room, i.session, i.model, i.wake]
                .iter()
                .any(|s| s.trim().is_empty())
            || i.session.split_whitespace().collect::<Vec<_>>().join(" ") != i.session
            || i.session.starts_with(hook::DOOR_SESSION)
        {
            return Err("missing or ambiguous lead context".into());
        }
        Ok(Self {
            i,
            key: OwnKey::open(i.key)?,
            place,
        })
    }

    fn read(&self, verb: &'static str, args: Value) -> Read<Value> {
        let params = json!({"verb":verb,"args":args,"place":self.place});
        let (mut reply, _) = door::call_as(self.i.door, &self.key, &params.to_string())
            .map_err(|error| InputError::Lost(verb, error))?;
        let r = &mut reply["result"];
        if r["answer"] != "done" || r["receipt"]["actor"]["id"] != self.i.person {
            return Err(format!("{verb} not answered for lead").into());
        }
        Ok(r["output"].take())
    }

    fn board_active(&self) -> Read<bool> {
        let catalogue = self.read("pack.list_catalogue", Value::Null)?;
        Ok(catalogue["packs"]
            .as_array()
            .ok_or("no catalogue")?
            .iter()
            .any(|p| p["name"] == "board" && p["state"] == "Active"))
    }

    // The same mark used by hook end disambiguates repeated sessions and
    // identical queries. It only locates the turn; prove it at the door below.
    fn marked_turn(&self) -> Result<String, String> {
        let text =
            fs::read_to_string(self.i.session_file(hook::OPEN_TURNS)).map_err(|e| e.to_string())?;
        if text.lines().next() != Some(self.i.session)
            || !text
                .lines()
                .any(|s| s.strip_prefix("room ") == Some(self.i.room))
            || !text.lines().any(|s| s == format!("place {}", self.place))
        {
            return Err("wrong open mark".into());
        }
        text.lines()
            .skip(1)
            .find_map(|s| s.strip_prefix("turn "))
            .and_then(|s| serde_json::from_value::<Id>(json!(s)).ok())
            .map(|id| id.to_hex())
            .ok_or_else(|| "no bound turn".into())
    }

    fn turn(&self, id: &str) -> Read<TurnSeen> {
        let read = self.read("talk.read.turn", json!({"room":self.i.room,"turn":id}))?;
        let seen: TurnRead = serde_json::from_value(read).map_err(|e| e.to_string())?;
        seen.turn
            .filter(|t| {
                t.turn.to_hex() == id
                    && t.row.room.to_hex() == self.i.room
                    && t.messages.iter().all(|m| m.text.is_some())
            })
            .ok_or_else(|| "turn no longer readable".into())
    }

    fn header(&self, turn: &TurnSeen) -> Result<String, String> {
        let text: String = opening_post(turn)
            .iter()
            .filter_map(|m| m.text.as_deref())
            .collect();
        let (head, wake) = text.split_once("\nasked: ").ok_or("no opening question")?;
        let mut lines = head.lines();
        let header = lines
            .next()
            .and_then(|s| s.strip_prefix(hook::OPENED))
            .and_then(|s| s.strip_prefix(": "))
            .ok_or("not an opening")?;
        if turn.end != End::Incomplete
            || turn.row.author.to_hex() != self.i.person
            || lines.next().and_then(|s| s.strip_prefix(hook::SESSION)) != Some(self.i.session)
            || wake != self.i.wake
        {
            return Err("wrong or closed opening".into());
        }
        Ok(header.to_owned())
    }

    fn board(&self, turn: &TurnSeen) -> Read<String> {
        let step = Id::of(
            Purpose::new("lead.step"),
            &[&turn.turn.to_stored(), self.i.steps.as_bytes()],
        );
        let source = pack_talk::kept_forms::turn_row_key(turn.row.room, turn.turn);
        let args = json!({"run":turn.turn,"step":step,"turn":source,"part":"State",
            "message":null,"budget_tokens":null,"base":null,"filler":null});
        let frame = self.read("board.frame.peek", args)?;
        if !frame["query_text"].is_null() {
            return Err("unexpected Board recall".into());
        }
        frame["state_text"]
            .as_str()
            .map(str::to_owned)
            .ok_or_else(|| "missing Board state".into())
    }

    fn work(&self, fitted: &str, frame: Option<&Frame>, data: &mut String) -> Read<()> {
        let open: OpenAsks = serde_json::from_value(self.read("talk.read.asks", Value::Null)?)
            .map_err(|e| e.to_string())?;
        for ask in open.asks.iter().filter(|a| a.room.to_hex() == self.i.room) {
            let id = ask.turn.to_hex();
            if frame.is_some_and(|f| {
                let key = format!("answer:{id}");
                f.receipt.recovery.contains(&key) || f.receipt.state.contains(&key)
            }) {
                continue;
            }
            // An addressed ask may itself be a fitted turn hit.
            if !fitted.contains(&id) {
                data.push_str(&format!("\nOpen ask {id} from {}:", ask.asker.to_hex()));
            }
            let words = ask.text.split_whitespace().collect::<Vec<_>>().join(" ");
            if !words.is_empty() && !fitted.contains(&words) && ask.text != self.i.wake {
                data.push('\n');
                data.push_str(&ask.text);
            }
        }
        Ok(())
    }

    fn note(&self, id: &str) -> Read<Value> {
        let n = self.read("notes.brief.view", json!({"note":id}))?;
        if n["note"]["note"] != id || !n["text"].is_string() {
            return Err("note no longer visible".into());
        }
        Ok(n)
    }

    // Only issue document reads bound by the vault's current note metadata.
    // A warm charter stays a reference, even when rechecking its pin.
    fn pinned(&self, note: &Value) -> Read<String> {
        let at = &note["note"]["version"];
        if at.is_null() {
            return Err("unpinned document".into());
        }
        let args = json!({"document":{"entity":note["note"]["note"],"fork":null},"at":at});
        let read = self.read("memory.read_document_at", args.clone())?;
        if read["version"] != *at || read["text"] != note["text"] {
            return Err("pinned text unavailable".into());
        }
        Ok(format!("memory.read_document_at {args}"))
    }

    fn report(&self, id: &str) -> Read<Value> {
        let mut after = Value::Null;
        loop {
            let page = self.read("gpu.report.page", json!({"after":after,"limit":64}))?;
            let items = page["items"].as_array().ok_or("no report page")?;
            if let Some(item) = items.iter().find(|r| r["report"] == id) {
                return Ok(item.clone());
            }
            if page["next"].is_null() || page["next"] == after {
                return Err("missing report".into());
            }
            after = page["next"].clone();
        }
    }

    // A read for an omitted unit is a pointer, not another opportunity to
    // deliver its body. Construct it from authorized rows, never from prose.
    fn recovery(&self, r: &StartReceipt, fitted: &str, data: &mut String) -> Read<()> {
        for key in &r.recovery {
            let (kind, id) = key.split_once(':').ok_or("bad recovery key")?;
            let call = match kind {
                "charter" | "handover" | "plan" | "project" | "decision" | "result" => {
                    self.pinned(&self.note(id)?)?
                }
                "answer" | "outside" | "word" => {
                    self.turn(id)?;
                    format!("talk.read.turn {}", json!({"room":self.i.room,"turn":id}))
                }
                "ask" => "checkin.open_asks null".into(),
                _ => continue,
            };
            if !fitted.contains(&call) {
                data.push_str(&format!("\nNot shown: {kind}; {call}"));
            }
        }
        Ok(())
    }

    // Re-read precisely the named sources. Keep fingerprints between steps,
    // not copies of their bodies or earlier turns' histories. No search here.
    fn compose(&self, id: &str, fitted: &str, frame: Option<&Frame>) -> Read<(String, String)> {
        let i = self.i;
        let turn = self.turn(id)?;
        let header = self.header(&turn)?;
        let mut refs = BTreeSet::new();
        if let Some((_, names)) = header.split_once(" (") {
            refs.extend(
                names
                    .strip_suffix(')')
                    .ok_or("bad opening references")?
                    .split(", ")
                    .filter(|tag| !tag.starts_with(hook::WORDS_OWED)),
            );
        }
        if let Some(f) = frame {
            f.references(&refs, fitted)?;
            // The fit is of the plan the hook was given: the board gives it again for the
            // same moment while all it was made from stands, and its bytes are the limit used.
            let limited = match &f.receipt.view {
                Some(used) => {
                    let plan = json!(start_blocks::asked(used.opened));
                    let plan = self.read("board.frame.peek", plan)?;
                    used.stands(&plan) && used.values.byte_limit() == f.receipt.byte_limit
                }
                None => {
                    let limit = self.read("setting.read", json!("board.start.bytes"))?;
                    limit["value"]["Int"] == f.receipt.byte_limit
                }
            };
            let floor = self.read("setting.read", json!("board.recall.push_floor"))?;
            if !limited || floor["value"]["Int"] != f.receipt.bar {
                return Err("start policy changed".into());
            }
        }
        // The lead's own words go on in this turn: only what opened it has to stay as it was.
        let opened = json!([turn.turn, turn.row, opening_post(&turn)]);
        let mut proof = vec![
            digest(fitted.as_bytes()),
            digest(opened.to_string().as_bytes()),
        ];
        for tag in refs {
            let (kind, id) = tag.split_once(' ').ok_or("bad reference")?;
            if frame.is_some() && !fitted.contains(id) {
                return Err("reference not fitted".into());
            }
            let source = match kind {
                "turn" | "word" => json!(self.turn(id)?),
                "note" => {
                    let note = self.note(id)?;
                    if frame.is_some_and(|f| f.receipt.state.contains(&format!("charter:{id}"))) {
                        let call = self.pinned(&note)?;
                        let pin = note["note"]["pin"].as_str().unwrap_or("-");
                        let full =
                            format!("- the charter at this place, note {id} at its version {pin},");
                        if !fitted.contains(&full) && !fitted.contains(&call) {
                            return Err("charter version changed".into());
                        }
                    }
                    note
                }
                "report" => self.report(id)?,
                _ => return Err("unknown opening reference".into()),
            };
            proof.push(digest(source.to_string().as_bytes()));
        }
        let mut data = fitted.to_owned();
        if !fitted.contains(i.wake) {
            data.push_str("\nWake: ");
            data.push_str(i.wake);
        }
        self.work(fitted, frame, &mut data)?;
        if let Some(f) = frame {
            self.recovery(&f.receipt, fitted, &mut data)?;
        }
        if !i.steps.is_empty() {
            data.push('\n');
            data.push_str(i.steps);
        }
        if frame.is_some() {
            let state = self.board(&turn)?;
            if !state.is_empty() {
                data.push('\n');
                data.push_str(&state);
            }
        }
        if (i.measure)(i.system, &data)
            .checked_add(i.reserve)
            .is_none_or(|n| n > i.window)
        {
            return Err(InputError::Exceeds);
        }
        Ok((proof.concat(), data))
    }
}
