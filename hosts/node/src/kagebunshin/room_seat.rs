//! The room seat, natively (retiring `nyx_seat_runner.py`): which posts a seat answers, the debounce/burst settler
//! (3.5 s quiet, 6.5 s once a burst began, 18 s cap from the first post; an owner's `/stop` bypasses it at once), the
//! streaming subscription bridge (`sub.open` frames as `hosts/node/src/program/subscribe.rs` reads them, with a
//! safety scan behind it), and idempotent delivery (the reply's call name is `sha256(room + thread + last)`, so a
//! retried delivery can never post twice).

use ring::digest;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

/// The settler's three windows, all Settings.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct DebounceConfig {
    /// Quiet after a single post before the seat answers.
    pub quiet_ms: u64,
    /// Quiet once a burst (a second post) began.
    pub burst_ms: u64,
    /// Never wait longer than this from the first post.
    pub cap_ms: u64,
}

impl Default for DebounceConfig {
    fn default() -> Self {
        Self {
            quiet_ms: 3_500,
            burst_ms: 6_500,
            cap_ms: 18_000,
        }
    }
}

/// Why the settler let a batch go.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fire {
    Quiet,
    BurstQuiet,
    Cap,
    Stop,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Settle {
    /// Nothing pending.
    Idle,
    /// Wait until this moment, unless another post comes.
    WaitUntil(u64),
    Fire(Fire),
}

/// Coalesces a burst of posts into one answer.
#[derive(Clone, Debug, Default)]
pub struct Settler {
    pub config: DebounceConfig,
    first_ms: Option<u64>,
    last_ms: u64,
    posts: u32,
    stop: bool,
}

impl Settler {
    pub fn new(config: DebounceConfig) -> Self {
        Self {
            config,
            ..Self::default()
        }
    }

    /// A post arrived at `at_ms`; `stop` when it is an owner's `/stop`.
    pub fn observe(&mut self, at_ms: u64, stop: bool) {
        self.first_ms.get_or_insert(at_ms);
        self.last_ms = self.last_ms.max(at_ms);
        self.posts += 1;
        self.stop |= stop;
    }

    pub fn posts(&self) -> u32 {
        self.posts
    }

    pub fn decide(&self, now_ms: u64) -> Settle {
        let Some(first) = self.first_ms else {
            return Settle::Idle;
        };
        if self.stop {
            return Settle::Fire(Fire::Stop);
        }
        let quiet = if self.posts > 1 {
            self.config.burst_ms
        } else {
            self.config.quiet_ms
        };
        let cap_at = first + self.config.cap_ms;
        let quiet_at = self.last_ms + quiet;
        if now_ms >= cap_at && cap_at <= quiet_at {
            return Settle::Fire(Fire::Cap);
        }
        if now_ms >= quiet_at {
            return Settle::Fire(if self.posts > 1 {
                Fire::BurstQuiet
            } else {
                Fire::Quiet
            });
        }
        if now_ms >= cap_at {
            return Settle::Fire(Fire::Cap);
        }
        Settle::WaitUntil(quiet_at.min(cap_at))
    }

    /// The batch went: start over.
    pub fn reset(&mut self) {
        *self = Self::new(self.config);
    }
}

/// Whether `text` by `author` is a `/stop` the seat obeys: the owner's alone.
pub fn is_stop(text: &str, author: &str, owner: &str) -> bool {
    !owner.is_empty() && author == owner && text.trim_start().starts_with("/stop")
}

/// The idempotent call name of a reply: `sha256(room + thread + last)` in hex.
pub fn reply_call_id(room: &str, thread: &str, last: &str) -> String {
    let mut ctx = digest::Context::new(&digest::SHA256);
    ctx.update(room.as_bytes());
    ctx.update(thread.as_bytes());
    ctx.update(last.as_bytes());
    ctx.finish()
        .as_ref()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// The host's own marks that are never answered (`hosts/node/src/hook.rs`, `clock/turn.rs`).
pub const NOT_ANSWERED_PREFIXES: [&str; 2] = ["[oneiron.exchange/1]", "[oneiron.opened]"];

/// One row of a room as the seat reads it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Post {
    pub turn: String,
    pub author: String,
    pub text: String,
    pub at_ms: u64,
    #[serde(default)]
    pub thread: Option<String>,
    #[serde(default)]
    pub addressed: Vec<String>,
    #[serde(default = "complete")]
    pub complete: bool,
}

fn complete() -> bool {
    true
}

/// Who the seat is and what it answers.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SeatView {
    pub me: String,
    pub owner: String,
    pub handles: Vec<String>,
    /// A direct room: every post of the owner is for the seat.
    pub direct: bool,
    pub horizon_ms: u64,
    /// Threads the seat speaks in: the owner's posts there are for it.
    pub my_threads: Vec<String>,
}

/// The posts the seat owes an answer: complete, not its own, not answered, not older than the horizon, not a host
/// mark, and for it (a direct room's owner post, an explicit address, or the owner in one of its threads).
pub fn pending<'a>(rows: &'a [Post], view: &SeatView, answered: &[String]) -> Vec<&'a Post> {
    rows.iter()
        .filter(|p| p.complete && p.author != view.me && p.at_ms >= view.horizon_ms)
        .filter(|p| !answered.contains(&p.turn) && !p.text.trim().is_empty())
        .filter(|p| !NOT_ANSWERED_PREFIXES.iter().any(|m| p.text.starts_with(m)))
        .filter(|p| {
            let lower = p.text.to_lowercase();
            let named = p.addressed.contains(&view.me)
                || view
                    .handles
                    .iter()
                    .any(|h| lower.contains(&format!("@{}", h.to_lowercase())));
            let owners = p.author == view.owner;
            let in_mine = p.thread.as_ref().is_some_and(|t| view.my_threads.contains(t));
            named || (owners && (view.direct || in_mine))
        })
        .collect()
}

/// Post `reply` to `last` in `room` (in `thread` when there is one) exactly once: skipped when the room already
/// shows it, and named `sha256(room + thread + last)` so the vault keeps one post however often it is retried.
/// `Ok(false)` when it was already there.
pub fn deliver(
    door: &dyn crate::kagebunshin::door::KagebunshinDoor,
    room: &str,
    thread: Option<&str>,
    last: &str,
    reply: &str,
    shown: &[String],
) -> crate::kagebunshin::door::DoorResult<bool> {
    if already_delivered(shown, reply) {
        return Ok(false);
    }
    let call = reply_call_id(room, thread.unwrap_or(""), last);
    let mut placing = json!({"answers": last});
    if let Some(thread) = thread {
        placing["head"] = json!(thread);
    }
    door.call(
        "talk.turn.post",
        &json!({"room": room, "text": reply, "placing": placing}),
        None,
        Some(&call),
    )?;
    Ok(true)
}

impl Post {
    /// A room row as the door shows it, read leniently (the fields the Python runner read).
    pub fn from_row(v: &Value) -> Option<Self> {
        let text = v["text"].as_str().or(v.pointer("/body/text").and_then(Value::as_str))?;
        let turn = v["turn"].as_str().or(v["id"].as_str())?;
        let author = v["author"]
            .as_str()
            .or(v["by"].as_str())
            .or(v.pointer("/stamp/who").and_then(Value::as_str))
            .unwrap_or("");
        Some(Self {
            turn: turn.into(),
            author: author.into(),
            text: text.into(),
            at_ms: v["at_ms"].as_u64().or(v["at"].as_u64()).unwrap_or(0),
            thread: v["thread"].as_str().map(str::to_owned),
            addressed: v["addressed"]
                .as_array()
                .map(|a| a.iter().filter_map(Value::as_str).map(str::to_owned).collect())
                .unwrap_or_default(),
            complete: v["complete"].as_bool().unwrap_or(v["state"].as_str().is_none_or(|s| s == "Complete")),
        })
    }
}

/// The room seat's Settings.
#[derive(Clone, Debug)]
pub struct RoomSeatConfig {
    pub rooms: Vec<String>,
    pub view: SeatView,
    pub tuple: crate::kagebunshin::ModelHarnessTuple,
    pub debounce: DebounceConfig,
    /// How often a running turn looks for the owner's `/stop` (1 s).
    pub stop_poll: std::time::Duration,
    pub page_rows: u32,
    pub cancel_grace: std::time::Duration,
    pub state_path: std::path::PathBuf,
    pub workdir: std::path::PathBuf,
    pub fork_env: Vec<(String, String)>,
}

/// What the seat keeps: the turns it answered (never answered twice, never looped on) and each lane's native thread.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SeatState {
    #[serde(default)]
    pub answered: Vec<String>,
    #[serde(default)]
    pub native: std::collections::BTreeMap<String, String>,
}

const ANSWERED_KEPT: usize = 500;

/// The room seat's serving loop (retiring `nyx_seat_runner.py`): scan the rooms, settle each burst, answer it on the
/// seat's tuple in the room's (or thread's) lane, watch for `/stop` while the turn runs, and deliver exactly once.
pub struct RoomSeat<D: crate::kagebunshin::door::KagebunshinDoor> {
    pub cfg: RoomSeatConfig,
    pub door: std::sync::Arc<D>,
    factory: std::sync::Arc<crate::kagebunshin::drivers::DriverFactory>,
    pub state: SeatState,
    settlers: std::collections::BTreeMap<String, Settler>,
    held: std::collections::BTreeMap<String, Vec<Post>>,
}

impl<D: crate::kagebunshin::door::KagebunshinDoor> RoomSeat<D> {
    pub fn open(
        cfg: RoomSeatConfig,
        door: std::sync::Arc<D>,
        factory: std::sync::Arc<crate::kagebunshin::drivers::DriverFactory>,
    ) -> std::io::Result<Self> {
        let state = crate::kagebunshin::persist::load_json(&cfg.state_path)?.unwrap_or_default();
        Ok(Self {
            cfg,
            door,
            factory,
            state,
            settlers: Default::default(),
            held: Default::default(),
        })
    }

    fn save(&mut self) {
        let over = self.state.answered.len().saturating_sub(ANSWERED_KEPT);
        self.state.answered.drain(..over);
        let _ = crate::kagebunshin::persist::save_json(&self.cfg.state_path, &self.state);
    }

    pub fn read_room(&self, room: &str, rows: u32) -> crate::kagebunshin::door::DoorResult<Vec<Post>> {
        let out = self.door.output(
            "talk.read.room",
            &json!({"room": room, "after": null, "rows": rows, "order": "NewestFirst"}),
            None,
            None,
        )?;
        let rows = out["rows"].as_array().or(out.as_array()).cloned().unwrap_or_default();
        Ok(rows.iter().filter_map(Post::from_row).collect())
    }

    /// Read every room; each post the seat owes goes to its room's settler once.
    pub fn scan(&mut self) -> crate::kagebunshin::door::DoorResult<()> {
        for room in self.cfg.rooms.clone() {
            let rows = self.read_room(&room, self.cfg.page_rows)?;
            let owed: Vec<Post> = pending(&rows, &self.cfg.view, &self.state.answered).into_iter().cloned().collect();
            let held = self.held.entry(room.clone()).or_default();
            let settler = self
                .settlers
                .entry(room.clone())
                .or_insert_with(|| Settler::new(self.cfg.debounce));
            for post in owed {
                if held.iter().any(|p| p.turn == post.turn) {
                    continue;
                }
                settler.observe(post.at_ms, is_stop(&post.text, &post.author, &self.cfg.view.owner));
                held.push(post);
            }
        }
        Ok(())
    }

    /// The rooms whose burst is settled at `now_ms`, and why.
    pub fn due(&self, now_ms: u64) -> Vec<(String, Fire)> {
        self.settlers
            .iter()
            .filter_map(|(room, s)| match s.decide(now_ms) {
                Settle::Fire(why) => Some((room.clone(), why)),
                _ => None,
            })
            .collect()
    }

    /// Answer `room`'s settled batch; the reply delivered, if any. Every post of the batch is marked answered, also
    /// when the turn failed: the seat never loops on a post.
    pub fn answer(&mut self, room: &str, why: Fire) -> crate::kagebunshin::door::DoorResult<Option<String>> {
        use crate::kagebunshin::drivers::{TurnObserver, TurnOutcome, TurnRequest};
        let mut posts = self.held.remove(room).unwrap_or_default();
        if let Some(s) = self.settlers.get_mut(room) {
            s.reset();
        }
        posts.sort_by_key(|p| p.at_ms);
        let Some(last) = posts.last().cloned() else {
            return Ok(None);
        };
        let thread = posts.iter().find_map(|p| p.thread.clone());
        self.state.answered.extend(posts.iter().map(|p| p.turn.clone()));
        self.save();
        let shown = |seat: &Self| -> Vec<String> {
            seat.read_room(room, 12).map(|r| r.into_iter().map(|p| p.text).collect()).unwrap_or_default()
        };
        if why == Fire::Stop {
            // An owner's /stop with no turn running: acknowledged at once, nothing else is answered.
            let texts = shown(self);
            deliver(&*self.door, room, thread.as_deref(), &last.turn, "Stopped.", &texts)?;
            return Ok(Some("Stopped.".into()));
        }
        let lane = format!("{room}/{}", thread.as_deref().unwrap_or(""));
        let prompt = posts
            .iter()
            .map(|p| format!("[{} at {}] {}", p.author, p.at_ms, p.text))
            .collect::<Vec<_>>()
            .join("\n\n");
        let cancel = crate::kagebunshin::process::cancel_token();
        let req = TurnRequest {
            run_id: reply_call_id(room, thread.as_deref().unwrap_or(""), &last.turn),
            archetype: crate::kagebunshin::ForkArchetype::WoodClone,
            tuple: self.cfg.tuple.clone(),
            prompt,
            workdir: self.cfg.workdir.clone(),
            native_ref: self.state.native.get(&lane).cloned(),
            env: self.cfg.fork_env.clone(),
            depth: 0,
            cancel: cancel.clone(),
        };
        let Some(mut driver) = (self.factory)(self.cfg.tuple.harness) else {
            return Ok(None);
        };
        struct Quiet(crate::kagebunshin::process::CancelToken);
        impl TurnObserver for Quiet {
            fn event(&mut self, _: crate::kagebunshin::drivers::TurnEvent) {}
            fn cancelled(&self) -> bool {
                self.0.load(std::sync::atomic::Ordering::Acquire)
            }
        }
        let token = cancel.clone();
        let turn = std::thread::spawn(move || {
            crate::kagebunshin::drivers::run_turn(driver.as_mut(), &req, &mut Quiet(token))
        });
        // While the turn runs: the owner's /stop, newer than the batch, ends it (its process group with it).
        while !turn.is_finished() {
            std::thread::sleep(self.cfg.stop_poll);
            let stop = self.read_room(room, 12).is_ok_and(|rows| {
                rows.iter().any(|p| {
                    p.at_ms > last.at_ms
                        && is_stop(&p.text, &p.author, &self.cfg.view.owner)
                        && !self.state.answered.contains(&p.turn)
                })
            });
            if stop {
                cancel.store(true, std::sync::atomic::Ordering::Release);
            }
        }
        let outcome = turn.join().unwrap_or(TurnOutcome::Cancelled);
        let reply = match outcome {
            TurnOutcome::Report { text, native_ref, .. } => {
                if let Some(native) = native_ref {
                    self.state.native.insert(lane, native);
                }
                text
            }
            TurnOutcome::Cancelled => {
                // The /stop that ended the turn is answered by the stop itself.
                if let Ok(rows) = self.read_room(room, 12) {
                    let stops = rows
                        .iter()
                        .filter(|p| p.at_ms > last.at_ms && is_stop(&p.text, &p.author, &self.cfg.view.owner))
                        .map(|p| p.turn.clone());
                    self.state.answered.extend(stops);
                }
                "Stopped.".into()
            }
            TurnOutcome::Failed { word, .. } => format!("The seat could not answer this time ({word})."),
        };
        self.save();
        let texts = shown(self);
        deliver(&*self.door, room, thread.as_deref(), &last.turn, &reply, &texts)?;
        Ok(Some(reply))
    }

    /// One pass at `now_ms`: scan, then answer every settled room. Whether anything was answered.
    pub fn pass(&mut self, now_ms: u64) -> crate::kagebunshin::door::DoorResult<bool> {
        self.scan()?;
        let due = self.due(now_ms);
        for (room, why) in &due {
            self.answer(room, *why)?;
        }
        Ok(!due.is_empty())
    }
}

/// Whether a reply is already in the room (a retried delivery after a lost answer): the seat never posts twice.
pub fn already_delivered(texts: &[String], reply: &str) -> bool {
    let head: String = reply.chars().take(80).collect();
    !head.is_empty() && texts.iter().any(|t| t.contains(&head))
}

/// The subscription lines a room seat opens at `subscribe`: the rooms it is in, then each room's newest rows.
pub fn sub_open_frames(rooms: &[String], place: &Value) -> Vec<String> {
    let mut frames = vec![
        json!({"type": "sub.open", "id": 1,
            "payload": {"verb": "scope.read_rooms", "args": null, "place": place}})
        .to_string(),
    ];
    for (n, room) in rooms.iter().enumerate() {
        frames.push(
            json!({"type": "sub.open", "id": n + 2,
                "payload": {"verb": "talk.read.room", "args": {"room": room, "limit": 0, "rows": 3},
                    "place": place}})
            .to_string(),
        );
    }
    frames
}

/// One line the subscription says.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SubLine {
    Data { id: u64 },
    Quiet,
    Refused { word: String },
    End { word: String },
    Unreadable,
}

pub fn read_sub_line(line: &str) -> SubLine {
    let Ok(v) = serde_json::from_str::<Value>(line) else {
        return SubLine::Unreadable;
    };
    let word = || v["word"].as_str().unwrap_or("").to_owned();
    match v["type"].as_str() {
        Some("sub.data") => SubLine::Data {
            id: v["id"].as_u64().unwrap_or(0),
        },
        Some("quiet") => SubLine::Quiet,
        Some("refused") => SubLine::Refused { word: word() },
        Some("end") => SubLine::End { word: word() },
        _ => SubLine::Unreadable,
    }
}

/// When the seat scans its rooms although the subscription said nothing: every `safety_ms` (60 s), and at once
/// when the subscription ended.
pub fn safety_scan_due(last_scan_ms: u64, now_ms: u64, safety_ms: u64, subscription_live: bool) -> bool {
    !subscription_live || now_ms.saturating_sub(last_scan_ms) >= safety_ms
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_single_post_fires_after_three_and_a_half_seconds_of_quiet() {
        let mut s = Settler::new(DebounceConfig::default());
        assert_eq!(s.decide(0), Settle::Idle);
        s.observe(1_000, false);
        assert_eq!(s.decide(2_000), Settle::WaitUntil(4_500));
        assert_eq!(s.decide(4_499), Settle::WaitUntil(4_500));
        assert_eq!(s.decide(4_500), Settle::Fire(Fire::Quiet));
    }

    #[test]
    fn a_burst_waits_six_and_a_half_seconds_and_never_beyond_eighteen() {
        let mut s = Settler::new(DebounceConfig::default());
        s.observe(0, false);
        s.observe(3_000, false);
        assert_eq!(s.decide(4_000), Settle::WaitUntil(9_500));
        assert_eq!(s.decide(9_500), Settle::Fire(Fire::BurstQuiet));
        // A post every 5 s keeps the burst open, but the cap lets it go 18 s after the first.
        let mut s = Settler::new(DebounceConfig::default());
        for at in [0, 5_000, 10_000, 15_000] {
            s.observe(at, false);
        }
        assert_eq!(s.decide(17_999), Settle::WaitUntil(18_000));
        assert_eq!(s.decide(18_000), Settle::Fire(Fire::Cap));
        s.reset();
        assert_eq!(s.decide(18_000), Settle::Idle);
    }

    #[test]
    fn an_owner_stop_bypasses_the_settler_at_once_and_only_the_owner_stops() {
        let mut s = Settler::new(DebounceConfig::default());
        s.observe(0, false);
        assert!(is_stop("  /stop please", "owner", "owner"));
        assert!(!is_stop("/stop", "guest", "owner"));
        assert!(!is_stop("stop", "owner", "owner"));
        s.observe(100, is_stop("/stop", "owner", "owner"));
        assert_eq!(s.decide(100), Settle::Fire(Fire::Stop));
    }

    #[test]
    fn pending_posts_delivery_ids_and_subscription_frames() {
        let view = SeatView {
            me: "nyx".into(),
            owner: "lexi".into(),
            handles: vec!["nyx".into(), "nixi".into()],
            direct: false,
            horizon_ms: 100,
            my_threads: vec!["t1".into()],
        };
        let post = |turn: &str, author: &str, text: &str, thread: Option<&str>| Post {
            turn: turn.into(),
            author: author.into(),
            text: text.into(),
            at_ms: 200,
            thread: thread.map(str::to_owned),
            addressed: vec![],
            complete: true,
        };
        let rows = [
            post("a", "lexi", "hey @Nyx look", None),
            post("b", "lexi", "plain chatter", None),
            post("c", "lexi", "in my thread", Some("t1")),
            post("d", "nyx", "@nyx my own", None),
            post("e", "guest", "[oneiron.exchange/1] @nyx", None),
            post("f", "guest", "@nixi answered", None),
        ];
        let got: Vec<_> = pending(&rows, &view, &["f".into()]).iter().map(|p| p.turn.clone()).collect();
        assert_eq!(got, ["a", "c"]);
        let direct = SeatView { direct: true, ..view.clone() };
        assert_eq!(pending(&rows, &direct, &[]).len(), 4);
        let id = reply_call_id("room", "thread", "last");
        assert_eq!(id.len(), 64);
        assert_eq!(id, reply_call_id("room", "thread", "last"));
        assert_ne!(id, reply_call_id("room", "thread", "other"));
        // sha256("abc") is a known vector.
        assert_eq!(
            reply_call_id("a", "b", "c"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert!(already_delivered(&["the answer is 42".into()], "the answer is 42"));
        assert!(!already_delivered(&["other".into()], "the answer is 42"));
        let frames = sub_open_frames(&["r1".into()], &json!({"world": "w"}));
        assert_eq!(frames.len(), 2);
        let second: Value = serde_json::from_str(&frames[1]).unwrap();
        assert_eq!(second["type"], "sub.open");
        assert_eq!(second["payload"]["verb"], "talk.read.room");
        assert_eq!(second["payload"]["args"]["rows"], 3);
        assert_eq!(read_sub_line(r#"{"type":"sub.data","id":2,"payload":{}}"#), SubLine::Data { id: 2 });
        assert_eq!(read_sub_line(r#"{"type":"quiet"}"#), SubLine::Quiet);
        assert_eq!(read_sub_line(r#"{"type":"end","word":"w"}"#), SubLine::End { word: "w".into() });
        assert!(safety_scan_due(0, 60_000, 60_000, true));
        assert!(!safety_scan_due(0, 59_999, 60_000, true));
        assert!(safety_scan_due(59_000, 59_001, 60_000, false));
        // Delivery is idempotent: the same reply to the same turn carries the same call name, and a shown reply is
        // not posted again.
        let door = crate::kagebunshin::door::ScriptedDoor::new(|_, _| {
            crate::kagebunshin::door::ScriptedDoor::done(json!(null))
        });
        assert!(deliver(&door, "room", Some("t1"), "turn-9", "the reply", &[]).unwrap());
        assert!(deliver(&door, "room", Some("t1"), "turn-9", "the reply", &[]).unwrap());
        assert!(!deliver(&door, "room", Some("t1"), "turn-9", "the reply", &["the reply".into()]).unwrap());
        let calls = door.calls();
        assert_eq!(calls.len(), 2);
        assert_eq!(calls[0].2, calls[1].2);
        assert_eq!(calls[0].2.as_deref(), Some(reply_call_id("room", "t1", "turn-9").as_str()));
        assert_eq!(calls[0].1["placing"]["head"], "t1");
    }

    /// The whole room seat, natively: a single post settles after 3.5 s of quiet; an owner's `/stop` bypasses the
    /// settler; a burst is answered once after 6.5 s; a `/stop` mid-turn ends the running turn's process group; every
    /// reply is delivered once under its `sha256(room + thread + last)` name.
    #[test]
    fn the_room_seat_settles_bursts_bypasses_on_stop_and_stops_a_running_turn() {
        use crate::kagebunshin::door::ScriptedDoor;
        use crate::kagebunshin::drivers::claude_code::ClaudeCodeDriver;
        use crate::kagebunshin::drivers::claude_code::tests::script;
        use crate::kagebunshin::drivers::{DriverFactory, HarnessDriver};
        use crate::kagebunshin::{Effort, HarnessKind, ModelHarnessTuple};
        use std::sync::{Arc, Mutex};
        use std::time::Duration;

        let dir = tempfile::tempdir().unwrap();
        let bin = script(
            dir.path(),
            "claude",
            r#"p=$(cat); case "$p" in *slow*) sleep 30;; esac
echo '{"type":"result","is_error":false,"result":"seat reply","session_id":"room-sess","modelUsage":{"claude-opus-5-5":{}}}'"#,
        );
        let rows: Arc<Mutex<Vec<Value>>> = Arc::new(Mutex::new(Vec::new()));
        let posted: Arc<Mutex<Vec<(Value, Option<String>)>>> = Arc::new(Mutex::new(Vec::new()));
        let (r, p) = (Arc::clone(&rows), Arc::clone(&posted));
        let door = ScriptedDoor::new(move |verb, args| match verb {
            "talk.read.room" => ScriptedDoor::done(json!({"rows": r.lock().unwrap().clone()})),
            "talk.turn.post" => {
                p.lock().unwrap().push((args.clone(), None));
                ScriptedDoor::done(json!({}))
            }
            other => panic!("unexpected verb {other}"),
        });
        let factory: Arc<DriverFactory> = Arc::new(move |kind: HarnessKind| {
            (kind == HarnessKind::ClaudeCode).then(|| {
                let mut d = ClaudeCodeDriver::new(&bin);
                d.grace = Duration::from_millis(200);
                Box::new(d) as Box<dyn HarnessDriver>
            })
        });
        let cfg = RoomSeatConfig {
            rooms: vec!["room-1".into()],
            view: SeatView {
                me: "nyx".into(),
                owner: "lexi".into(),
                handles: vec!["nyx".into()],
                direct: true,
                horizon_ms: 0,
                my_threads: vec![],
            },
            tuple: ModelHarnessTuple::new("claude-opus-5-5", HarnessKind::ClaudeCode, Effort::High),
            debounce: DebounceConfig::default(),
            stop_poll: Duration::from_millis(50),
            page_rows: 30,
            cancel_grace: Duration::from_millis(200),
            state_path: dir.path().join("seat-state.json"),
            workdir: dir.path().to_path_buf(),
            fork_env: vec![],
        };
        let door = Arc::new(door);
        let mut seat = RoomSeat::open(cfg, Arc::clone(&door), factory).unwrap();
        let post = |turn: &str, text: &str, at: u64| json!({"turn": turn, "author": "lexi", "text": text, "at": at});
        // One post: quiet for 3.5 s, then one answer.
        rows.lock().unwrap().push(post("a", "how is the ledger?", 1_000));
        assert!(!seat.pass(2_000).unwrap());
        assert!(!seat.pass(4_499).unwrap());
        assert!(seat.pass(4_500).unwrap());
        assert_eq!(posted.lock().unwrap().len(), 1);
        assert_eq!(posted.lock().unwrap()[0].0["text"], "seat reply");
        assert_eq!(seat.state.native.get("room-1/").map(String::as_str), Some("room-sess"));
        assert!(!seat.pass(100_000).unwrap(), "an answered post is never answered again");
        // A post and the owner's /stop: the settler is bypassed at once, and the stop is acknowledged.
        rows.lock().unwrap().push(post("b", "start something", 10_000));
        rows.lock().unwrap().push(post("c", "/stop", 10_100));
        assert!(seat.pass(10_100).unwrap());
        assert_eq!(posted.lock().unwrap()[1].0["text"], "Stopped.");
        // A burst: two posts 3 s apart are answered once, 6.5 s after the last.
        rows.lock().unwrap().push(post("d", "first half", 20_000));
        assert!(!seat.pass(20_000).unwrap());
        rows.lock().unwrap().push(post("e", "second half", 23_000));
        assert!(!seat.pass(26_500).unwrap());
        assert!(seat.pass(29_500).unwrap());
        assert_eq!(posted.lock().unwrap().len(), 3);
        assert_eq!(posted.lock().unwrap()[2].0["placing"]["answers"], "e");
        // A /stop while the turn runs ends it (and its process group); the reply is the stop.
        rows.lock().unwrap().push(post("f", "a slow job please", 40_000));
        let r2 = Arc::clone(&rows);
        let stopper = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(400));
            r2.lock().unwrap().push(json!({"turn": "g", "author": "lexi", "text": "/stop", "at": 41_000}));
        });
        let began = std::time::Instant::now();
        assert!(seat.pass(44_000).unwrap());
        stopper.join().unwrap();
        assert!(began.elapsed() < Duration::from_secs(10), "the slow turn was stopped, not waited out");
        assert_eq!(posted.lock().unwrap()[3].0["text"], "Stopped.");
        assert!(seat.state.answered.contains(&"g".to_string()));
        assert!(!seat.pass(100_000).unwrap());
        // Every delivery was named by its turn: sha256(room + thread + last).
        let names: Vec<Option<String>> = door.calls().into_iter().filter(|c| c.0 == "talk.turn.post").map(|c| c.2).collect();
        assert_eq!(names[0].as_deref(), Some(reply_call_id("room-1", "", "a").as_str()));
        assert_eq!(names[2].as_deref(), Some(reply_call_id("room-1", "", "e").as_str()));
        let kept: SeatState = crate::kagebunshin::persist::load_json(&dir.path().join("seat-state.json")).unwrap().unwrap();
        assert!(kept.answered.contains(&"a".to_string()) && kept.answered.contains(&"f".to_string()));
    }
}
