//! The Kagebunshin supervisor: many Beings × many forks on one host, absorbing `seatattach_cli_adapter.py`,
//! `nyx_seatattach_worker.py` (and the Rust port in `patches/seatattach-driver`) with nothing left in Python.
//!
//! - **Lanes.** Each fork holds a fenced claim on its [`LaneKey`] (`claim` → epoch, `renew`, `settle`): two forks of
//!   the same Being in the same room hold two lanes; a holder whose epoch was overtaken can neither renew nor settle,
//!   so its result is never posted over a newer claim's.
//! - **Seat attach.** Attach (through a missing Grant), take the carried run, start queued spawns early (up to
//!   `max_forks` side by side), `seatattach.alive` every heartbeat while a run is carried, ack once, post
//!   `seatattach.result` with `wood_clone.report` / `shadow_clone.summary` / `wood_clone.failure`, retire runs the
//!   vault stops listing, back off on an unreachable door, a held call or a missing Grant.
//! - **Forks of the vault.** What the seat says of the try it hands out (`fork_spec`: archetype, model, harness,
//!   effort) is what the turn runs as; a run started before the seat carries it is looked up in `dispatch.forks.list`.
//!   A Shadow Clone that is done while the seat still carries the attempt it belongs to settles its own lane, so that
//!   the attempt reads its takeaway and goes on.
//! - **Stops of the vault.** An `alive` that answers a `stop_rev` above 0 ends the run's process group at once. The
//!   seat hands a cancelled try out no more, so a run it let go of is asked after until its end is known.
//! - **Scheduled occurrences.** The wake of a job's firing (`run.work`) that the seat carries is no spawn and has no
//!   prompt: its recipe runs on a thread of its own through the Door alone ([`super::dreamer_recipe`]), with the same
//!   lane, heartbeat, ack, result and stop as any fork. No harness is started for it and no model of this host is
//!   asked.
//! - **Turns** run each on their own thread and driver; their events stream back into a per-run buffer that is kept
//!   on disk as it grows (`stream.partial`). The run id names the turn's process group: [`Supervisor::cancel_run`] is
//!   `/stop` (`SIGTERM` → grace → `SIGKILL`).
//! - **Wood Clones** keep their dormancy record (park, fold, W1/W2/W3 on the next reply); **Shadow Clones** run inside
//!   their attempt on any tuple, park on a durable wait when rate-limited, return deliverable + takeaway and poof.
//! - **State** is written atomically; after a crash the groups of the runs that were running are ended (checked by
//!   their run mark first, against pid reuse), their runs queued again, and their lanes released with the fence kept.

use super::door::{DoorError, DoorResult, KagebunshinDoor, actor_of};
use super::dormancy::WoodClone;
use super::dreamer_recipe;
use super::drivers::{DriverFactory, TurnEvent, TurnObserver, TurnOutcome, TurnRequest, WORD_NO_HARNESS, WORD_STOPPED};
use super::drivers::raw_api::ShadowSettle;
use super::persist;
use super::process::{GroupHandle, RunTable, group_gone, signal_group};
use super::{
    ClockAnchorKind, DormancyPolicy, Effort, ForkArchetype, HarnessKind, LaneKey, ModelHarnessTuple, attempt_id,
};
use core_base::Id;
use forms_dispatch::{ForkAnchor, ForkSpec, ForksListed, HarnessWant, LaneClaimArgs, LaneClaimed, LaneSettleArgs, this_vault};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashMap};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

pub const RUN_MARK: &str = "KAGEBUNSHIN_RUN";
pub const MAX_ATTEMPTS: u32 = 3;
pub const MISSES_TO_RETIRE: u32 = 3;
pub const MAX_REPORT_BYTES: usize = 256 * 1024;
pub const MAX_INSTRUCTIONS_BYTES: usize = 16 * 1024;
pub const SETTLED_KEPT: usize = 200;
pub const WORD_PROMPT_UNREADABLE: &str = "wood_clone.prompt_unreadable";
pub const WORD_DEFINITION_UNREADABLE: &str = "wood_clone.definition_unreadable";
pub const WORD_INTERRUPTED: &str = "wood_clone.interrupted";
pub const WORD_NOT_A_SPAWN: &str = "wood_clone.not_a_spawn";
pub const WORD_FENCED_OUT: &str = "kagebunshin.fenced_out";
pub const STREAM_TAKEAWAY: &str = "shadow_clone.takeaway";
/// How long the claim stands under which a finished Shadow Clone settles its lane.
const SETTLE_TTL_MS: u64 = 60_000;
pub const UNREACHABLE_BACKOFF: [u64; 6] = [1, 2, 5, 10, 20, 30];
pub const NO_GRANT_BACKOFF: [u64; 4] = [10, 20, 40, 60];

pub fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}

/// Row keys arrive at the door as JSON byte arrays; runs are keyed by their hex.
pub fn run_id_of(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Array(a) if a.iter().all(Value::is_number) => {
            a.iter().filter_map(Value::as_u64).map(|b| format!("{b:02x}")).collect()
        }
        Value::Null => String::new(),
        other => other.to_string(),
    }
}

/// Every Setting of the supervisor. Nothing is read from a default home or vault: a unit that names no key, door or
/// state folder is refused at start (the Rust port left them empty and failed late).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SupervisorConfig {
    pub resident: String,
    pub vault: String,
    pub attach_harness: String,
    pub state_dir: PathBuf,
    pub max_forks: usize,
    pub heartbeat: Duration,
    pub idle_poll: Duration,
    pub busy_poll: Duration,
    pub inbox_every: Duration,
    pub refused_backoff: Duration,
    pub cancel_grace: Duration,
    pub claim_lease: Duration,
    pub default_tuple: ModelHarnessTuple,
    pub dormancy: DormancyPolicy,
    /// Environment every fork's harness gets, set explicitly (door, key, binaries), never only inherited.
    pub fork_env: Vec<(String, String)>,
    /// Where the recipe of a scheduled occurrence works, one pass for each place. A wake of the vault's clock stands
    /// at the vault's own place, and what a recipe tends stands in the worlds: the unit names them. None named: the
    /// recipe works at the place of its wake alone.
    #[serde(default)]
    pub recipe_places: Vec<Value>,
    /// How long one step of a recipe may stay held (its send to a model has not ended, or it waits for an approval)
    /// before its occurrence gives it up.
    #[serde(default = "recipe_step_wait")]
    pub recipe_step_wait: Duration,
}

fn recipe_step_wait() -> Duration {
    dreamer_recipe::STEP_WAIT
}

impl SupervisorConfig {
    pub fn new(resident: &str, vault: &str, state_dir: &Path) -> Self {
        Self {
            resident: resident.into(),
            vault: vault.into(),
            attach_harness: format!("{}-kagebunshin", resident.to_lowercase()),
            state_dir: state_dir.into(),
            max_forks: 4,
            heartbeat: Duration::from_secs(30),
            idle_poll: Duration::from_millis(1500),
            busy_poll: Duration::from_secs(1),
            inbox_every: Duration::from_secs(3),
            refused_backoff: Duration::from_secs(10),
            cancel_grace: Duration::from_secs(8),
            claim_lease: Duration::from_secs(300),
            default_tuple: ModelHarnessTuple::new("muse-ember-1.1", HarnessKind::RawApiCpa, Effort::Max),
            dormancy: DormancyPolicy::default(),
            fork_env: Vec::new(),
            recipe_places: Vec::new(),
            recipe_step_wait: recipe_step_wait(),
        }
    }

    /// The Settings a systemd unit gives (`retire::unit`); every required one must be there.
    pub fn from_env(get: impl Fn(&str) -> Option<String>) -> Result<Self, String> {
        let need = |k: &str| get(k).filter(|v| !v.is_empty()).ok_or_else(|| format!("{k} is not set"));
        let resident = get("KAGEBUNSHIN_RESIDENT").unwrap_or_else(|| "Nyx".into());
        let mut cfg = Self::new(&resident, &need("ONEIRON_VAULT_NAME")?, Path::new(&need("KAGEBUNSHIN_STATE")?));
        let secs = |k: &str, d: Duration| get(k).and_then(|v| v.parse::<f64>().ok()).map_or(d, Duration::from_secs_f64);
        cfg.max_forks = get("KAGEBUNSHIN_MAX_FORKS").and_then(|v| v.parse().ok()).unwrap_or(cfg.max_forks);
        cfg.heartbeat = secs("KAGEBUNSHIN_HEARTBEAT_S", cfg.heartbeat);
        cfg.idle_poll = secs("KAGEBUNSHIN_IDLE_POLL_S", cfg.idle_poll);
        cfg.busy_poll = secs("KAGEBUNSHIN_BUSY_POLL_S", cfg.busy_poll);
        cfg.inbox_every = secs("KAGEBUNSHIN_INBOX_EVERY_S", cfg.inbox_every);
        cfg.refused_backoff = secs("KAGEBUNSHIN_REFUSED_BACKOFF_S", cfg.refused_backoff);
        cfg.recipe_step_wait = secs("KAGEBUNSHIN_RECIPE_STEP_WAIT_S", cfg.recipe_step_wait);
        if let Some(h) = get("KAGEBUNSHIN_ATTACH_HARNESS") {
            cfg.attach_harness = h;
        }
        if let Some(model) = get("KAGEBUNSHIN_DEFAULT_MODEL") {
            let effort = get("KAGEBUNSHIN_DEFAULT_EFFORT").and_then(|e| Effort::parse(&e)).unwrap_or(Effort::Max);
            cfg.default_tuple = ModelHarnessTuple::for_model(&model, effort)
                .ok_or_else(|| format!("no harness serves {model}"))?;
        }
        if let Some(places) = get("KAGEBUNSHIN_RECIPE_PLACES").filter(|v| !v.is_empty()) {
            cfg.recipe_places = serde_json::from_str::<Vec<Value>>(&places)
                .ok()
                .filter(|places| places.iter().all(Value::is_object))
                .ok_or("KAGEBUNSHIN_RECIPE_PLACES is not a JSON list of places")?;
        }
        let door = need("ONEIRON_DOOR")?;
        let key = need("ONEIRON_AS")?;
        cfg.fork_env = vec![("ONEIRON_DOOR".into(), door), ("ONEIRON_AS".into(), key)];
        for k in ["ONEIRON_BIN", "HOME", "PATH", "CLAUDE_CONFIG_DIR"] {
            if let Some(v) = get(k) {
                cfg.fork_env.push((k.into(), v));
            }
        }
        Ok(cfg)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ForkStatus {
    Queued,
    Running,
    Finished,
    Posted,
    Retired,
    /// On a durable wait (a rate limit, a child, a person): retried at `parked_until_ms`.
    Parked,
}

impl ForkStatus {
    pub fn unsettled(self) -> bool {
        matches!(self, Self::Queued | Self::Running | Self::Finished | Self::Parked)
    }
}

/// One fork as the supervisor keeps it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ForkRecord {
    pub run: String,
    pub lane: LaneKey,
    pub archetype: ForkArchetype,
    pub tuple: ModelHarnessTuple,
    pub status: ForkStatus,
    #[serde(default)]
    pub epoch: u64,
    #[serde(default)]
    pub attempts: u32,
    #[serde(default)]
    pub acked: bool,
    #[serde(default)]
    pub posts: u32,
    #[serde(default)]
    pub wake: Value,
    #[serde(default)]
    pub prompt: Value,
    /// A brief given inline (a Shadow Clone spawned in-process) instead of a prompt row.
    #[serde(default)]
    pub brief: Option<String>,
    #[serde(default)]
    pub place: Value,
    #[serde(default)]
    pub at: i64,
    #[serde(default)]
    pub word: Option<String>,
    #[serde(default)]
    pub native_ref: Option<String>,
    #[serde(default)]
    pub group: Option<(u32, i32)>,
    #[serde(default)]
    pub parked_until_ms: Option<u64>,
    #[serde(default)]
    pub wood: Option<WoodClone>,
    /// What the vault says of the fork this run is: its archetype, and what it would like to run on.
    #[serde(default)]
    pub fork_spec: Option<ForkSpec>,
    /// How many attempts stand above this one (a Shadow Clone of a Shadow Clone is at 2).
    #[serde(default)]
    pub depth: u32,
    /// Above 0 once the vault stopped the run.
    #[serde(default)]
    pub stop_rev: u64,
    /// Its lane in the vault was settled, or refuses to be.
    #[serde(default)]
    pub lane_settled: bool,
    /// Set for a scheduled occurrence: the work of the job's firing its wake stands on. A recipe runs it
    /// ([`dreamer_recipe`]), never a harness.
    #[serde(default)]
    pub firing: Option<Value>,
}

/// One lane's fenced claim.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LaneClaim {
    pub lane: LaneKey,
    pub holder: Option<String>,
    pub epoch: u64,
    pub expires_ms: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ClaimError {
    /// Another live holder has the lane.
    Busy { holder: String, epoch: u64 },
    /// The holder's epoch was overtaken by a newer claim.
    Stale { current: u64 },
    /// The holder's lease ran out (a lapsed lease stays lapsed).
    Lapsed,
}

/// What the supervisor keeps on disk.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct SupervisorState {
    #[serde(default)]
    pub cursor: u64,
    #[serde(default)]
    pub forks: BTreeMap<String, ForkRecord>,
    #[serde(default)]
    pub order: Vec<String>,
    #[serde(default)]
    pub lanes: BTreeMap<String, LaneClaim>,
}

impl SupervisorState {
    fn lane_id(lane: &LaneKey) -> String {
        lane.fork_lane_id().to_hex()
    }

    /// Claim `lane` for `run`: a fresh epoch, one above every earlier claim of the lane.
    pub fn claim(&mut self, lane: &LaneKey, run: &str, now_ms: u64, lease_ms: u64) -> Result<u64, ClaimError> {
        let entry = self.lanes.entry(Self::lane_id(lane)).or_insert_with(|| LaneClaim {
            lane: lane.clone(),
            holder: None,
            epoch: 0,
            expires_ms: 0,
        });
        if let Some(holder) = &entry.holder
            && holder != run
            && entry.expires_ms > now_ms
        {
            return Err(ClaimError::Busy {
                holder: holder.clone(),
                epoch: entry.epoch,
            });
        }
        entry.epoch += 1;
        entry.holder = Some(run.into());
        entry.expires_ms = now_ms + lease_ms;
        Ok(entry.epoch)
    }

    fn held(&mut self, lane: &LaneKey, run: &str, epoch: u64) -> Result<&mut LaneClaim, ClaimError> {
        let entry = self
            .lanes
            .get_mut(&Self::lane_id(lane))
            .ok_or(ClaimError::Stale { current: 0 })?;
        if entry.epoch != epoch || entry.holder.as_deref() != Some(run) {
            return Err(ClaimError::Stale { current: entry.epoch });
        }
        Ok(entry)
    }

    /// Renew the holder's lease; a stale or lapsed holder renews nothing.
    pub fn renew(&mut self, lane: &LaneKey, run: &str, epoch: u64, now_ms: u64, lease_ms: u64) -> Result<(), ClaimError> {
        let entry = self.held(lane, run, epoch)?;
        if entry.expires_ms <= now_ms {
            return Err(ClaimError::Lapsed);
        }
        entry.expires_ms = now_ms + lease_ms;
        Ok(())
    }

    /// Settle the holder's claim (its result may be posted); the epoch stays, so the old holder stays fenced.
    pub fn settle(&mut self, lane: &LaneKey, run: &str, epoch: u64) -> Result<(), ClaimError> {
        let entry = self.held(lane, run, epoch)?;
        entry.holder = None;
        entry.expires_ms = 0;
        Ok(())
    }

    fn register(&mut self, record: ForkRecord) {
        self.order.retain(|k| k != &record.run);
        self.order.push(record.run.clone());
        self.forks.insert(record.run.clone(), record);
    }

    fn unsettled(&self) -> Vec<String> {
        self.order
            .iter()
            .filter(|k| self.forks.get(*k).is_some_and(|r| r.status.unsettled()))
            .cloned()
            .collect()
    }

    fn prune(&mut self) {
        let settled: Vec<String> = self
            .order
            .iter()
            .filter(|k| self.forks.get(*k).is_some_and(|r| !r.status.unsettled()))
            .cloned()
            .collect();
        if settled.len() > SETTLED_KEPT {
            for k in &settled[..settled.len() - SETTLED_KEPT] {
                self.forks.remove(k);
            }
            self.order.retain(|k| self.forks.contains_key(k));
        }
    }
}

struct Turn {
    handle: JoinHandle<TurnOutcome>,
    events: Receiver<TurnEvent>,
    stream: String,
    flushed: usize,
}

/// A turn's watcher on its own thread: events go back to the supervisor.
struct Forward {
    send: mpsc::Sender<TurnEvent>,
    cancel: super::process::CancelToken,
    runs: RunTable,
    run: String,
}

impl TurnObserver for Forward {
    fn event(&mut self, event: TurnEvent) {
        if let TurnEvent::Started { pid, pgid } = event {
            self.runs.set_group(&self.run, GroupHandle { pid, pgid });
        }
        let _ = self.send.send(event);
    }
    fn cancelled(&self) -> bool {
        self.cancel.load(std::sync::atomic::Ordering::Acquire)
    }
}

pub struct Supervisor<D: KagebunshinDoor + 'static> {
    pub cfg: SupervisorConfig,
    pub door: Arc<D>,
    factory: Arc<DriverFactory>,
    pub state: SupervisorState,
    state_path: PathBuf,
    runs: RunTable,
    turns: HashMap<String, Turn>,
    agent: Option<String>,
    attached: bool,
    attach_call: Option<String>,
    no_grant: u32,
    last_alive: HashMap<String, Instant>,
    misses: HashMap<String, u32>,
    post_after: HashMap<String, Instant>,
    last_inbox: Option<Instant>,
    carried: Option<String>,
    /// What the supervisor said, newest last (kept short): its log lines.
    pub said: Vec<String>,
}

impl<D: KagebunshinDoor + 'static> Supervisor<D> {
    /// Open the supervisor on its state folder, recovering from a crash: the temporaries a torn write left are swept,
    /// the groups of the runs that were running are ended (when they still carry the run's mark), their runs are
    /// queued again, and their lane claims released with the fence epoch kept.
    pub fn open(cfg: SupervisorConfig, door: Arc<D>, factory: Arc<DriverFactory>) -> io::Result<Self> {
        persist::private_dir(&cfg.state_dir)?;
        persist::private_dir(&cfg.state_dir.join("forks"))?;
        let state_path = cfg.state_dir.join("kagebunshin-state.json");
        persist::sweep_temporaries(&state_path)?;
        let mut state: SupervisorState = match persist::load_json(&state_path) {
            Ok(found) => found.unwrap_or_default(),
            Err(e) if e.kind() == io::ErrorKind::InvalidData => {
                // Never silently reset: keep the unreadable file beside the fresh one.
                std::fs::rename(&state_path, state_path.with_extension("unreadable"))?;
                SupervisorState::default()
            }
            Err(e) => return Err(e),
        };
        let cut: Vec<String> = state
            .forks
            .values()
            .filter(|r| r.status == ForkStatus::Running)
            .map(|r| r.run.clone())
            .collect();
        for run in &cut {
            let record = state.forks.get_mut(run).expect("listed");
            if let Some((_, pgid)) = record.group.take()
                && carries_mark(pgid, run)
            {
                let _ = signal_group(pgid, libc::SIGTERM);
                let began = Instant::now();
                while !group_gone(pgid) && began.elapsed() < cfg.cancel_grace {
                    thread::sleep(Duration::from_millis(10));
                }
                while signal_group(pgid, libc::SIGKILL).unwrap_or(false) && began.elapsed() < cfg.cancel_grace * 2 {
                    thread::sleep(Duration::from_millis(10));
                }
            }
            record.status = ForkStatus::Queued;
            let (lane, epoch) = (record.lane.clone(), record.epoch);
            let _ = state.settle(&lane, run, epoch);
        }
        let mut sup = Self {
            cfg,
            door,
            factory,
            state,
            state_path,
            runs: RunTable::default(),
            turns: HashMap::new(),
            agent: None,
            attached: false,
            attach_call: None,
            no_grant: 0,
            last_alive: HashMap::new(),
            misses: HashMap::new(),
            post_after: HashMap::new(),
            last_inbox: None,
            carried: None,
            said: Vec::new(),
        };
        for run in &cut {
            sup.log(&format!("run {}: cut by a restart, queued again", short(run)));
        }
        sup.save();
        Ok(sup)
    }

    fn log(&mut self, text: &str) {
        eprintln!("[{}-kagebunshin] {text}", self.cfg.resident.to_lowercase());
        self.said.push(text.into());
        if self.said.len() > 200 {
            self.said.remove(0);
        }
    }

    fn save(&mut self) {
        self.state.prune();
        if let Err(e) = persist::save_json(&self.state_path, &self.state) {
            eprintln!("kagebunshin: the state was not saved: {e}");
        }
    }

    pub fn fork_dir(&self, run: &str) -> PathBuf {
        self.cfg.state_dir.join("forks").join(run)
    }

    pub fn record(&self, run: &str) -> Option<&ForkRecord> {
        self.state.forks.get(run)
    }

    pub fn running(&self) -> Vec<String> {
        self.turns.keys().cloned().collect()
    }

    fn agent(&self) -> String {
        self.agent.clone().unwrap_or_default()
    }

    // --- the vault side -----------------------------------------------------------------------------------------

    fn attach(&mut self) -> DoorResult<()> {
        if self.agent.is_none() {
            match self.door.call("scope.read_rooms", &Value::Null, None, None) {
                Ok(a) => self.agent = actor_of(&a),
                Err(DoorError::Refusal { actor: Some(a), .. }) => self.agent = Some(a),
                Err(e) => return Err(e),
            }
        }
        let call = self
            .attach_call
            .get_or_insert_with(|| format!("kagebunshin-attach-{:x}", now_ms()))
            .clone();
        let args = json!({"agent": self.agent(), "harness": self.cfg.attach_harness});
        match self.door.call("seatattach.attach", &args, None, Some(&call)) {
            Ok(_) => {
                let text = format!("attached on {} as {}", self.cfg.vault, short(&self.agent()));
                self.log(&text);
            }
            Err(DoorError::Refusal { ref word, .. }) if word == "seatattach.try_carried" => {
                self.log("still attached (a run is carried)");
            }
            Err(e) => {
                self.attach_call = None;
                return Err(e);
            }
        }
        self.attach_call = None;
        self.attached = true;
        self.no_grant = 0;
        Ok(())
    }

    fn take(&self, cursor: u64) -> DoorResult<Value> {
        self.door
            .output("seatattach.wakes.take", &json!({"agent": self.agent(), "cursor": cursor}), None, None)
    }

    fn read_inbox(&self) -> DoorResult<Vec<Value>> {
        let mut wakes = vec![];
        let mut cursor = json!([]);
        loop {
            let page = self.door.output(
                "dispatch.inbox",
                &json!({"agent": self.agent(), "cursor": cursor, "size": 100}),
                None,
                None,
            )?;
            let got = page["wakes"].as_array().cloned().unwrap_or_default();
            if got.is_empty() {
                return Ok(wakes);
            }
            wakes.extend(got);
            cursor = page.get("cursor").cloned().unwrap_or(json!([]));
        }
    }

    fn lane_of(&self, run: &str, archetype: ForkArchetype, place: &Value) -> LaneKey {
        // The anchor's place is the lane; the run is the slot: every fork of the Being has a lane of its own.
        LaneKey::room(&self.cfg.vault, &self.agent(), &place.to_string())
            .fork(archetype.anchor_kind(), Some(run))
    }

    fn register_spawn(&mut self, run: &str, wake: &Value) {
        let archetype = wake["clone"]
            .as_str()
            .and_then(ForkArchetype::parse)
            .unwrap_or(ForkArchetype::WoodClone);
        let place = wake.get("place").cloned().unwrap_or(Value::Null);
        let record = ForkRecord {
            run: run.into(),
            lane: self.lane_of(run, archetype, &place),
            archetype,
            tuple: self.cfg.default_tuple.clone(),
            status: ForkStatus::Queued,
            epoch: 0,
            attempts: 0,
            acked: false,
            posts: 0,
            wake: wake.get("wake").cloned().unwrap_or(Value::Null),
            prompt: wake.get("from").cloned().unwrap_or(Value::Null),
            brief: None,
            place,
            at: wake["at"].as_i64().unwrap_or(0),
            word: None,
            native_ref: None,
            group: None,
            parked_until_ms: None,
            wood: None,
            fork_spec: None,
            depth: 0,
            stop_rev: 0,
            lane_settled: false,
            firing: None,
        };
        self.state.register(record);
        self.log(&format!("run {}: a {} is asked for", short(run), archetype.wire()));
    }

    /// A scheduled occurrence the seat carries: the wake of a job's firing, which hands on its recipe's row.
    fn register_occurrence(&mut self, run: &str, wake: &Value) {
        let archetype = ForkArchetype::OccurrenceFork;
        let place = wake.get("place").cloned().unwrap_or(Value::Null);
        let record = ForkRecord {
            run: run.into(),
            lane: self.lane_of(run, archetype, &place),
            archetype,
            tuple: self.cfg.default_tuple.clone(),
            status: ForkStatus::Queued,
            epoch: 0,
            attempts: 0,
            acked: false,
            posts: 0,
            wake: wake.get("wake").cloned().unwrap_or(Value::Null),
            prompt: wake.get("from").cloned().unwrap_or(Value::Null),
            brief: None,
            place,
            at: wake["at"].as_i64().unwrap_or(0),
            word: None,
            native_ref: None,
            group: None,
            parked_until_ms: None,
            wood: None,
            fork_spec: None,
            depth: 0,
            stop_rev: 0,
            lane_settled: false,
            firing: Some(wake["cause"]["row"].clone()),
        };
        self.state.register(record);
        self.log(&format!("run {}: a scheduled occurrence is carried", short(run)));
    }

    fn refresh_inbox(&mut self, carried: Option<&str>) -> DoorResult<()> {
        self.last_inbox = Some(Instant::now());
        let wakes = self.read_inbox()?;
        let key = |w: &Value| -> (i64, String) { (w["at"].as_i64().unwrap_or(0), run_id_of(&w["wake"])) };
        let mut spawns: BTreeMap<String, Value> = BTreeMap::new();
        // The firings of a job, by their work: the seat carries one as a try of its own, the oldest first.
        let mut occurrences: BTreeMap<String, Value> = BTreeMap::new();
        for w in &wakes {
            let kind = w.pointer("/cause/kind").and_then(Value::as_str);
            let table = w.pointer("/cause/row/table").and_then(Value::as_str);
            let run = || run_id_of(&w["cause"]["row"]["key"]);
            match (kind, table) {
                (Some("dispatch.spawn"), Some("dispatch.child")) => spawns.insert(run(), w.clone()),
                (Some("run.work"), Some("run.work")) => occurrences.insert(run(), w.clone()),
                _ => None,
            };
        }
        if let Some(c) = carried {
            let known = self.state.forks.get(c);
            if known.is_none_or(|r| r.status == ForkStatus::Retired) {
                match (spawns.get(c).cloned(), occurrences.get(c).cloned()) {
                    (Some(w), _) => self.register_spawn(c, &w),
                    (None, Some(w)) => self.register_occurrence(c, &w),
                    (None, None) => self.carried_without_spawn(c, &wakes)?,
                }
            }
            if let Some(floor) = spawns.get(c).map(|w| key(w)) {
                // Spawns that came after the carried one start early, in their order.
                let mut later: Vec<((i64, String), String, Value)> = spawns
                    .iter()
                    .map(|(run, w)| (key(w), run.clone(), w.clone()))
                    .filter(|(k, _, _)| *k > floor)
                    .collect();
                later.sort_by(|a, b| a.0.cmp(&b.0));
                for (_, run, wake) in later {
                    if !self.state.forks.contains_key(&run) {
                        self.register_spawn(&run, &wake);
                    }
                }
            }
        }
        for run in self.state.unsettled() {
            let listed = spawns.contains_key(&run) || Some(run.as_str()) == carried;
            let misses = if listed { 0 } else { self.misses.get(&run).copied().unwrap_or(0) + 1 };
            self.misses.insert(run.clone(), misses);
            if misses >= MISSES_TO_RETIRE {
                self.log(&format!("run {}: the vault lists it no more: dropped", short(&run)));
                self.runs.cancel(&run, self.cfg.cancel_grace);
                if let Some(r) = self.state.forks.get_mut(&run) {
                    r.status = ForkStatus::Retired;
                }
            }
        }
        self.save();
        Ok(())
    }

    fn carried_without_spawn(&mut self, run: &str, wakes: &[Value]) -> DoorResult<()> {
        let misses = self.misses.get(run).copied().unwrap_or(0) + 1;
        self.misses.insert(run.into(), misses);
        if misses < MISSES_TO_RETIRE {
            return Ok(());
        }
        let carried: Vec<String> = self.take(0)?["wakes"]
            .as_array()
            .map(|a| a.iter().map(run_id_of).collect())
            .unwrap_or_default();
        let mut kinds: Vec<String> = wakes
            .iter()
            .filter(|w| carried.contains(&run_id_of(&w["wake"])))
            .filter_map(|w| w.pointer("/cause/kind").and_then(Value::as_str).map(str::to_owned))
            .collect();
        kinds.sort();
        kinds.dedup();
        if kinds.is_empty() {
            kinds.push("not shown".into());
        }
        self.register_spawn(run, &json!({}));
        if let Some(r) = self.state.forks.get_mut(run) {
            r.acked = true;
        }
        let text = format!(
            "This harness carries a spawn or a scheduled occurrence alone; the run's wakes are: {}.",
            kinds.join(", ")
        );
        self.finish_text(run, Some(WORD_NOT_A_SPAWN), &text);
        Ok(())
    }

    fn read_prompt(&self, r: &ForkRecord) -> DoorResult<(String, String)> {
        if let Some(brief) = &r.brief {
            return Ok(("inline brief".into(), brief.clone()));
        }
        let empty = || DoorError::Refusal {
            verb: "the prompt".into(),
            word: "wood_clone.prompt_empty".into(),
            why: "the prompt has no text".into(),
            actor: None,
        };
        // The brief of a Shadow Clone spawned from inside a turn is a record (`DoorShadowSpawner`).
        if r.prompt["table"].as_str() == Some(core_rows::memory::TABLE_RECORD.as_str()) {
            let shown = self.door.output("memory.read_row", &r.prompt, Some(&r.place), None)?;
            let text = shown.pointer("/row/body/text").and_then(Value::as_str).unwrap_or("");
            let brief = Some(text.to_owned()).filter(|t| !t.trim().is_empty()).ok_or_else(empty)?;
            return Ok(("a brief from the attempt above".into(), brief));
        }
        if r.prompt["table"].as_str() != Some("memory.entity") {
            return Err(DoorError::Refusal {
                verb: "the prompt".into(),
                word: "wood_clone.prompt_table".into(),
                why: "a prompt in neither memory.entity nor memory.record has no reader here".into(),
                actor: None,
            });
        }
        let entity = run_id_of(&r.prompt["key"]);
        let doc = self.door.output(
            "memory.read_document_at",
            &json!({"document": {"entity": entity}}),
            Some(&r.place),
            None,
        )?;
        let text = doc["text"].as_str().unwrap_or("").to_owned();
        if text.trim().is_empty() {
            return Err(empty());
        }
        let title = self
            .door
            .output("memory.read_row", &r.prompt, Some(&r.place), None)
            .ok()
            .and_then(|shown| shown.pointer("/row/body/label").and_then(Value::as_str).map(str::to_owned))
            .unwrap_or_else(|| "untitled".into());
        Ok((title, text))
    }

    /// The launch of a run: its definition's models, explicit harness, effort, clone kind, instructions.
    fn read_launch(&self, run: &str) -> DoorResult<Value> {
        let resolved = self.door.output("agentdef.resolve", &json!({"Run": {"child": run}}), None, None)?;
        let r = resolved.get("resolved").unwrap_or(&resolved);
        let fields = r.get("fields").cloned().unwrap_or(Value::Null);
        let leaf = r["chain"].as_array().and_then(|a| a.last()).cloned().unwrap_or(Value::Null);
        let models: Vec<String> = fields["models"]
            .as_array()
            .map(|a| a.iter().filter_map(Value::as_str).map(|m| m.rsplit('/').next().unwrap_or(m).to_owned()).collect())
            .unwrap_or_default();
        Ok(json!({
            "definition": format!("{} v{}", fields["name"].as_str().unwrap_or("?"), leaf["version"]),
            "kind": r["kind"].as_str().unwrap_or("solo"),
            "seat": fields["seat"], "models": models, "harness": fields["harness"], "effort": fields["effort"],
            "clone": fields.get("clone_kind").or(fields.get("clone")),
            "instructions": fields["instructions"],
        }))
    }

    /// The tuple a launch names: its first model, on its explicit harness (the seat `loop` is the Oneiron-native
    /// harness, not a refusal), else the model's harness by prefix.
    pub fn tuple_of(&self, launch: &Value) -> Option<ModelHarnessTuple> {
        let model = launch["models"][0].as_str().unwrap_or(&self.cfg.default_tuple.model).to_owned();
        let effort = launch["effort"].as_str().and_then(Effort::parse).unwrap_or(self.cfg.default_tuple.effort);
        let harness = launch["harness"]
            .as_str()
            .and_then(HarnessKind::parse)
            .or_else(|| (launch["seat"].as_str() == Some("loop")).then_some(HarnessKind::OneironNative))
            .or_else(|| HarnessKind::for_model(&model))?;
        Some(ModelHarnessTuple::new(&model, harness, effort))
    }

    /// What the seat says of the try it carries, kept with its run.
    fn keep_spec(&mut self, run: &str, page: &Value) {
        let said = match serde_json::from_value::<Option<ForkSpec>>(page["fork_spec"].clone()) {
            Ok(Some(spec)) => spec,
            Ok(None) => return,
            Err(e) => {
                self.log(&format!("run {}: its fork spec does not read ({e}); its definition alone says what it runs on", short(run)));
                return;
            }
        };
        if let Some(r) = self.state.forks.get_mut(run)
            && r.fork_spec.as_ref() != Some(&said)
        {
            r.fork_spec = Some(said);
            self.save();
        }
    }

    /// The spec of a run the seat does not carry yet, as the dispatcher lists it. A child of another being, and one
    /// whose start said no spec, has none.
    fn listed_spec(&self, run: &str) -> DoorResult<Option<ForkSpec>> {
        let args = json!({"principal": self.agent(), "include_ended": false});
        let listed = match self.door.output("dispatch.forks.list", &args, None, None) {
            Ok(listed) => listed,
            Err(e @ DoorError::Unreachable(_)) => return Err(e),
            Err(_) => return Ok(None),
        };
        let listed = serde_json::from_value::<ForksListed>(listed)
            .map_err(|e| DoorError::Unreachable(format!("dispatch.forks.list does not read: {e}")))?;
        Ok(listed.forks.into_iter().find(|f| f.child.is_some_and(|c| c.to_hex() == run)).map(|f| f.spec))
    }

    /// A scheduled occurrence starts: no prompt, no definition and no harness. Its recipe runs on a thread of its own
    /// through the Door alone, on the occurrence's own lane, here and in the vault.
    fn start_occurrence(&mut self, run: &str, r: ForkRecord) {
        let ids = (read_id(&self.agent()), read_id(run), read_id(&run_id_of(&r.wake)));
        let (Some(agent), Some(work), Some(wake)) = ids else {
            let text = "The occurrence names no agent, work and wake that read as ids: nothing was done.";
            self.finish_text(run, Some(dreamer_recipe::WORD_RECIPE_UNREADABLE), text);
            return;
        };
        let said = r.fork_spec.clone().filter(|spec| spec.anchor == ForkAnchor::Occurrence { wake_id: wake });
        let spec = said.unwrap_or_else(|| ForkSpec::occurrence(wake, HarnessWant::default()));
        let epoch = match self.state.claim(&r.lane, run, now_ms(), self.cfg.claim_lease.as_millis() as u64) {
            Ok(epoch) => epoch,
            Err(e) => {
                self.log(&format!("run {}: its lane is held ({e:?}); waits", short(run)));
                return;
            }
        };
        let _ = persist::private_dir(&self.fork_dir(run));
        let attempts = r.attempts + 1;
        let occurrence = dreamer_recipe::Occurrence {
            run: run.into(),
            recipe: r.prompt.clone(),
            place: r.place.clone(),
            work_places: self.cfg.recipe_places.clone(),
            lane: LaneClaimArgs {
                lane: spec.lane(this_vault(), agent, work),
                run_id: work,
                home_term: 0,
                fork_incarnation: attempts.into(),
                ttl_ms: self.cfg.claim_lease.as_millis() as u64,
                spec: Some(spec.clone()),
            },
            step_wait: self.cfg.recipe_step_wait,
        };
        let cancel = self.runs.register(run);
        let door = Arc::clone(&self.door);
        // A recipe streams nothing: its report is its outcome.
        let (_, events) = mpsc::channel();
        let handle = thread::spawn(move || dreamer_recipe::run(&*door, &occurrence, &cancel));
        self.turns.insert(
            run.into(),
            Turn {
                handle,
                events,
                stream: String::new(),
                flushed: 0,
            },
        );
        if let Some(st) = self.state.forks.get_mut(run) {
            st.attempts = attempts;
            st.status = ForkStatus::Running;
            st.fork_spec = Some(spec);
            st.epoch = epoch;
        }
        self.save();
        self.log(&format!("run {}: its recipe started, try {attempts}, epoch {epoch}", short(run)));
    }

    fn start_fork(&mut self, run: &str) -> DoorResult<()> {
        let mut r = self.state.forks.get(run).cloned().expect("registered");
        if r.stop_rev > 0 {
            self.finish_text(run, Some(WORD_STOPPED), "Stopped.");
            return Ok(());
        }
        if r.attempts >= MAX_ATTEMPTS {
            let text = format!("Cut off by restarts of the supervisor {} times; not tried again.", r.attempts);
            self.finish_text(run, Some(WORD_INTERRUPTED), &text);
            return Ok(());
        }
        if r.firing.is_some() {
            self.start_occurrence(run, r);
            return Ok(());
        }
        if r.fork_spec.is_none() && r.brief.is_none() && self.carried.as_deref() != Some(run) {
            r.fork_spec = self.listed_spec(run)?;
        }
        let (title, brief) = match self.read_prompt(&r) {
            Ok(t) => t,
            Err(e @ DoorError::Refusal { .. }) => {
                self.finish_text(run, Some(WORD_PROMPT_UNREADABLE), &format!("The prompt cannot be read: {e}"));
                return Ok(());
            }
            Err(e) => return Err(e),
        };
        let mut launch = if r.brief.is_some() {
            json!({"definition": "inline", "models": [r.tuple.model], "harness": r.tuple.harness.wire(),
                "effort": r.tuple.effort.wire()})
        } else {
            match self.read_launch(run) {
                Ok(l) => l,
                Err(e @ DoorError::Refusal { .. }) => {
                    let text = format!("The definition of this run cannot be read: {e}");
                    self.finish_text(run, Some(WORD_DEFINITION_UNREADABLE), &text);
                    return Ok(());
                }
                Err(e) => return Err(e),
            }
        };
        if let Some(spec) = &r.fork_spec {
            if let Err(named) = honor(&mut launch, &spec.want) {
                let text = format!("Its fork asks for the harness {named}; no harness of that name is here.");
                self.finish_text(run, Some(WORD_NO_HARNESS), &text);
                return Ok(());
            }
            r.archetype = ForkArchetype::of_spec(spec);
            launch["clone"] = json!(r.archetype.wire());
            r.depth = match &spec.anchor {
                ForkAnchor::Attempt { attempt, .. } if r.archetype == ForkArchetype::ShadowClone => {
                    self.state.forks.values().find(|p| attempt_id(&p.run) == *attempt).map_or(1, |p| p.depth + 1)
                }
                _ => 0,
            };
        }
        let Some(tuple) = self.tuple_of(&launch) else {
            let text = format!("{} names {}; no harness here serves it.", launch["definition"], launch["models"][0]);
            self.finish_text(run, Some(WORD_NO_HARNESS), &text);
            return Ok(());
        };
        let archetype = launch["clone"].as_str().and_then(ForkArchetype::parse).unwrap_or(r.archetype);
        let lane = self.lane_of(run, archetype, &r.place);
        let epoch = match self.state.claim(&lane, run, now_ms(), self.cfg.claim_lease.as_millis() as u64) {
            Ok(epoch) => epoch,
            Err(e) => {
                self.log(&format!("run {}: its lane is held ({e:?}); waits", short(run)));
                return Ok(());
            }
        };
        let folder = persist::private_dir(&self.fork_dir(run)).map_err(|e| DoorError::Unreachable(e.to_string()))?;
        let work = persist::private_dir(&folder.join("work")).map_err(|e| DoorError::Unreachable(e.to_string()))?;
        let _ = persist::save_json(&folder.join("launch.json"), &launch);
        let attempts = r.attempts + 1;
        let again = if attempts > 1 {
            format!("\nThis is try {attempts} of this run: an earlier try was cut off. Look first at what it left, and do not do a step twice.\n")
        } else {
            String::new()
        };
        let instructions = launch["instructions"].as_str().unwrap_or("").trim();
        let told = if instructions.len() > MAX_INSTRUCTIONS_BYTES {
            format!("Its instructions are {} bytes and stand in the definition (agentdef.get).", instructions.len())
        } else {
            instructions.to_owned()
        };
        let read_only = if archetype.read_only() {
            "You are READ-ONLY: research and report; change nothing. Your summary folds back into your parent's attempt.\n"
        } else {
            ""
        };
        let prompt = format!(
            "[{kind} of {resident}, run {run}, vault {vault}]\nYou are a {kind}: a fork of {resident} for exactly one task, the brief below. Your FINAL TEXT is your report: it goes back into the vault as this run's result. Make it complete by itself: what you did, what you found, exact paths, ids and numbers, what you checked, and what is not done.\n{read_only}- Your working folder is {work}.\n- Secrets and keys: never open, print or pass one on.\n- Do not call any seatattach.* verb. Finish inside this turn.\n{again}[your definition: {definition}]\n{told}\n\n[the brief: {title}]\n{brief}",
            kind = archetype.wire(),
            resident = self.cfg.resident,
            vault = self.cfg.vault,
            work = work.display(),
            definition = launch["definition"].as_str().unwrap_or("?"),
        );
        let _ = persist::write_atomic(&folder.join("prompt.md"), prompt.as_bytes());
        let Some(mut driver) = (self.factory)(tuple.harness) else {
            self.finish_text(run, Some(WORD_NO_HARNESS), &format!("no {} driver on this host", tuple.harness));
            return Ok(());
        };
        let mut env = self.cfg.fork_env.clone();
        env.extend([
            (RUN_MARK.into(), run.into()),
            ("ONEIRON_WOOD_CLONE_RUN".into(), run.into()),
            ("ONEIRON_PLACE".into(), r.place.to_string()),
            ("ONEIRON_CLONE_KIND".into(), archetype.wire().into()),
        ]);
        let cancel = self.runs.register(run);
        let wood = (archetype == ForkArchetype::WoodClone).then(|| {
            let mut w = r.wood.clone().unwrap_or_else(|| WoodClone::open(now_ms(), tuple.clone(), driver.kind().wire()));
            w.busy(now_ms());
            w
        });
        let req = TurnRequest {
            run_id: run.into(),
            archetype,
            tuple: tuple.clone(),
            prompt,
            workdir: work,
            native_ref: r.native_ref.clone(),
            env,
            depth: r.depth,
            cancel: cancel.clone(),
        };
        let (send, events) = mpsc::channel();
        let mut forward = Forward {
            send,
            cancel,
            runs: self.runs.clone(),
            run: run.into(),
        };
        let handle = thread::spawn(move || super::drivers::run_turn(driver.as_mut(), &req, &mut forward));
        self.turns.insert(
            run.into(),
            Turn {
                handle,
                events,
                stream: String::new(),
                flushed: 0,
            },
        );
        if let Some(st) = self.state.forks.get_mut(run) {
            st.attempts = attempts;
            st.status = ForkStatus::Running;
            st.archetype = archetype;
            st.fork_spec = r.fork_spec;
            st.depth = r.depth;
            st.tuple = tuple.clone();
            st.lane = lane;
            st.epoch = epoch;
            st.wood = wood;
        }
        self.save();
        self.log(&format!("run {}: {} started on {} / {}, try {attempts}, epoch {epoch}", short(run), archetype.wire(), tuple.model, tuple.harness));
        Ok(())
    }

    fn start_queued(&mut self, carried: Option<&str>) -> DoorResult<()> {
        let now = now_ms();
        for r in self.state.forks.values_mut() {
            if r.status == ForkStatus::Parked && r.parked_until_ms.is_some_and(|t| t <= now) {
                r.status = ForkStatus::Queued;
                r.parked_until_ms = None;
            }
        }
        let mut queued: Vec<(bool, i64, String)> = self
            .state
            .forks
            .values()
            .filter(|r| r.status == ForkStatus::Queued)
            .map(|r| (Some(r.run.as_str()) != carried, r.at, r.run.clone()))
            .collect();
        queued.sort();
        let slots = self.cfg.max_forks.saturating_sub(self.turns.len());
        for (_, _, run) in queued.into_iter().take(slots) {
            self.start_fork(&run)?;
        }
        Ok(())
    }

    /// Hand each running turn's events to its record and stream buffer; settle the turns that ended.
    pub fn reap(&mut self) {
        let runs: Vec<String> = self.turns.keys().cloned().collect();
        for run in runs {
            let dir = self.fork_dir(&run);
            let turn = self.turns.get_mut(&run).expect("listed");
            let mut group = None;
            let mut native = None;
            while let Ok(e) = turn.events.try_recv() {
                match e {
                    TurnEvent::Text { text } => turn.stream.push_str(&text),
                    TurnEvent::Started { pid, pgid } => group = Some((pid, pgid)),
                    TurnEvent::NativeRef { native_ref } => native = Some(native_ref),
                    _ => {}
                }
            }
            if turn.stream.len() > turn.flushed {
                turn.flushed = turn.stream.len();
                let _ = persist::write_atomic(&dir.join("stream.partial"), turn.stream.as_bytes());
            }
            let finished = turn.handle.is_finished();
            if let Some(r) = self.state.forks.get_mut(&run) {
                if group.is_some() {
                    r.group = group;
                }
                if native.is_some() {
                    r.native_ref = native;
                }
            }
            if group.is_some() {
                self.save();
            }
            // Renew the claim of a turn still running: a lapsed or overtaken lane stops it.
            if !finished
                && let Some(r) = self.state.forks.get(&run).cloned()
                && self
                    .state
                    .renew(&r.lane, &run, r.epoch, now_ms(), self.cfg.claim_lease.as_millis() as u64)
                    .is_err()
            {
                self.log(&format!("run {}: its lane claim was overtaken: stopped", short(&run)));
                self.runs.cancel(&run, self.cfg.cancel_grace);
            }
            if finished {
                let turn = self.turns.remove(&run).expect("listed");
                let outcome = turn.handle.join().unwrap_or_else(|_| TurnOutcome::failed(super::drivers::WORD_TURN_FAILED, "the turn thread panicked"));
                self.runs.forget(&run);
                self.finish(&run, outcome);
            }
        }
    }

    /// A turn's outcome, settled: only the holder of the lane's current epoch may settle it.
    fn finish(&mut self, run: &str, outcome: TurnOutcome) {
        let Some(r) = self.state.forks.get(run).cloned() else { return };
        if let Err(e) = self.state.settle(&r.lane, run, r.epoch) {
            self.log(&format!("run {}: fenced out ({e:?}); its result is not posted", short(run)));
            if let Some(st) = self.state.forks.get_mut(run) {
                st.status = ForkStatus::Retired;
                st.word = Some(WORD_FENCED_OUT.into());
                st.group = None;
            }
            self.save();
            return;
        }
        if outcome.is_rate_limited() && r.archetype == ForkArchetype::ShadowClone {
            // A Shadow Clone waits its limit out on a durable wait, instead of failing its parent's attempt.
            if let Some(st) = self.state.forks.get_mut(run) {
                st.status = ForkStatus::Parked;
                st.parked_until_ms = Some(now_ms() + self.cfg.refused_backoff.as_millis() as u64);
                st.group = None;
            }
            self.save();
            return;
        }
        let (word, text, native) = match outcome {
            // A recipe's report is the vault's own answers: no model of this host served it.
            TurnOutcome::Report { text, native_ref, .. } if r.firing.is_some() => (None, text, native_ref),
            TurnOutcome::Report { text, served_model, native_ref, .. } => {
                (None, format!("{text}\n\n[served by {served_model} through {}]", r.tuple.harness), native_ref)
            }
            TurnOutcome::Failed { word, why } => (Some(word), why, None),
            TurnOutcome::Cancelled => (Some(WORD_STOPPED.to_owned()), "Stopped.".to_owned(), None),
        };
        if let Some(st) = self.state.forks.get_mut(run) {
            st.group = None;
            if native.is_some() {
                st.native_ref = native.clone();
            }
            if let Some(w) = st.wood.as_mut() {
                w.settled(now_ms(), native, r.epoch);
            }
        }
        self.finish_text(run, word.as_deref(), &text);
    }

    fn finish_text(&mut self, run: &str, word: Option<&str>, text: &str) {
        if let Ok(folder) = persist::private_dir(&self.fork_dir(run)) {
            let _ = persist::write_atomic(&folder.join("report.md"), format!("{text}\n").as_bytes());
        }
        if let Some(r) = self.state.forks.get_mut(run) {
            r.status = ForkStatus::Finished;
            r.word = word.map(str::to_owned);
        }
        self.save();
        let said = word.map_or_else(|| "report ready".to_owned(), |w| format!("failed, {w}"));
        self.log(&format!("run {}: {said} ({} chars)", short(run), text.len()));
    }

    /// One `seatattach.alive` for `run`: whether the vault has stopped it just now, and whether its result has landed.
    /// A stop ends the run's process group before this returns. A cancelled try has an end too: that is the vault's
    /// own, and no result of this run.
    fn beat(&mut self, run: &str) -> DoorResult<(bool, bool)> {
        let alive = self
            .door
            .output("seatattach.alive", &json!({"agent": self.agent(), "run": run}), None, None)?;
        self.last_alive.insert(run.into(), Instant::now());
        let stop_rev = alive["stop_rev"].as_u64().unwrap_or(0);
        let landed = stop_rev == 0 && alive["result"].as_bool().unwrap_or(false);
        Ok((stop_rev > 0 && self.stopped_by_the_vault(run, stop_rev), landed))
    }

    /// Stop `run` because the vault did; `false` when that is done already.
    fn stopped_by_the_vault(&mut self, run: &str, stop_rev: u64) -> bool {
        let Some(r) = self.state.forks.get_mut(run).filter(|r| r.stop_rev == 0) else { return false };
        r.stop_rev = stop_rev;
        let waits = matches!(r.status, ForkStatus::Queued | ForkStatus::Parked);
        self.save();
        self.log(&format!("run {}: stopped in the vault", short(run)));
        if !self.cancel_run(run) && waits {
            self.finish_text(run, Some(WORD_STOPPED), "Stopped.");
        }
        true
    }

    /// The runs the seat handed out and hands out no more, while they are not settled here. A cancel looks so from
    /// outside: the try has its end, and `alive` says that it was stopped until the dispatcher has heard it. After
    /// that there is no such try, and nothing the run still does can land: it is stopped the same way.
    fn watch_let_go(&mut self, carried: Option<&str>) -> DoorResult<()> {
        let let_go: Vec<String> = self.last_alive.keys().filter(|run| Some(run.as_str()) != carried).cloned().collect();
        for run in let_go {
            let Some(r) = self.state.forks.get(&run).filter(|r| r.status.unsettled()) else {
                self.last_alive.remove(&run);
                continue;
            };
            let stopped = r.stop_rev > 0;
            if stopped && r.status == ForkStatus::Finished {
                // The stop's own settlement. The vault has its end already: a first result it is not, and a try the
                // dispatcher has heard takes none.
                if self.post_after.get(&run).is_some_and(|t| Instant::now() < *t) {
                    continue;
                }
                match self.post(&run) {
                    Err(DoorError::Refusal { .. }) => self.posted(&run, "the vault ended this try itself"),
                    done => done?,
                }
                continue;
            }
            if stopped || self.last_alive.get(&run).is_some_and(|t| t.elapsed() < self.cfg.heartbeat) {
                continue;
            }
            let result_waited = r.firing.is_some() && r.status == ForkStatus::Finished && self.post_after.contains_key(&run);
            match self.beat(&run) {
                Ok((_, true)) => self.posted(&run, "after an approval"),
                Err(DoorError::Refusal { word, .. }) if word == "seatattach.not_this_try" => {
                    // A scheduled occurrence is closed where its result lands, and the seat keeps no end of it for
                    // `alive` to tell. One whose result waited for an approval looks let go once the yes is given:
                    // the result is asked again under its one name, and the vault's own answer says that it landed.
                    if result_waited {
                        match self.post(&run) {
                            Ok(()) if self.state.forks.get(&run).is_some_and(|r| r.status == ForkStatus::Posted) => continue,
                            // Held still: asked after again a heartbeat on.
                            Ok(()) => {
                                self.last_alive.insert(run.clone(), Instant::now());
                                continue;
                            }
                            // The vault refuses the result itself: the try was ended another way.
                            Err(DoorError::Refusal { .. }) => {}
                            Err(e) => return Err(e),
                        }
                    }
                    self.stopped_by_the_vault(&run, 1);
                }
                beat => {
                    beat?;
                }
            }
        }
        Ok(())
    }

    /// A Shadow Clone that is done before the seat carries it cannot post its result yet: the seat carries one try at
    /// a time, and that may be the very attempt that waits for this clone. Its lane is settled instead, with its
    /// takeaway, which ends the fork for whoever lists it. The result is posted when the seat hands the try out.
    fn settle_lanes(&mut self, carried: Option<&str>) -> DoorResult<()> {
        let done: Vec<ForkRecord> = self
            .state
            .forks
            .values()
            .filter(|r| r.status == ForkStatus::Finished && !r.lane_settled && Some(r.run.as_str()) != carried)
            .filter(|r| r.archetype == ForkArchetype::ShadowClone)
            .cloned()
            .collect();
        for r in done {
            let ids = (read_id(&self.agent()), read_id(&r.run));
            let (Some(spec), (Some(agent), Some(child))) = (&r.fork_spec, ids) else { continue };
            let claim = LaneClaimArgs {
                lane: spec.lane(this_vault(), agent, child),
                run_id: child,
                home_term: 0,
                fork_incarnation: r.attempts.into(),
                ttl_ms: SETTLE_TTL_MS,
                spec: None,
            };
            let report = std::fs::read_to_string(self.fork_dir(&r.run).join("report.md")).unwrap_or_default();
            let takeaway = match &r.word {
                None => takeaway_of(report.trim()),
                Some(word) => format!("It failed ({word}): {}", report.trim()),
            };
            let settled = match self.door.output("dispatch.lane.claim", &json!(claim), Some(&r.place), None) {
                Ok(claimed) => match serde_json::from_value(claimed) {
                    Ok(LaneClaimed::Claimed(fence)) => {
                        let args = LaneSettleArgs { fence, ended: true, native_thread_ref: None, takeaway: Some(takeaway) };
                        self.door.output("dispatch.lane.settle", &json!(args), Some(&r.place), None)
                    }
                    // Somebody else drives it: asked again on the next pass.
                    Ok(LaneClaimed::Queued { .. }) => continue,
                    Err(e) => Err(DoorError::Held(format!("the claim does not read ({e}); it"))),
                },
                Err(e) => Err(e),
            };
            let how = match settled {
                Ok(_) => "its lane is settled".to_owned(),
                Err(e @ DoorError::Unreachable(_)) => return Err(e),
                Err(e) => format!("its lane is not settled: {e}"),
            };
            if let Some(st) = self.state.forks.get_mut(&r.run) {
                st.lane_settled = true;
            }
            self.save();
            self.log(&format!("run {}: {how}", short(&r.run)));
        }
        Ok(())
    }

    fn serve_carried(&mut self, run: &str, wakes: &[String]) -> DoorResult<()> {
        let Some(r) = self.state.forks.get(run).cloned() else { return Ok(()) };
        let due = self.last_alive.get(run).is_none_or(|t| t.elapsed() >= self.cfg.heartbeat);
        if due {
            let (stopped, landed) = self.beat(run)?;
            if stopped {
                return Ok(());
            }
            if landed {
                self.posted(run, "after an approval");
                return Ok(());
            }
        }
        if !r.acked && matches!(r.status, ForkStatus::Running | ForkStatus::Finished) {
            if let Some(st) = self.state.forks.get_mut(run) {
                st.acked = true;
            }
            self.save();
            let mut all: Vec<Value> = wakes.iter().map(|w| json!(w)).collect();
            if !r.wake.is_null() && !all.contains(&r.wake) {
                all.push(r.wake.clone());
            }
            let call = format!("kagebunshin-ack-{}", head(run, 32));
            self.door.output(
                "seatattach.wakes.ack",
                &json!({"agent": self.agent(), "run": run, "wakes": all}),
                None,
                Some(&call),
            )?;
        }
        let r = self.state.forks.get(run).cloned().expect("kept");
        if r.status == ForkStatus::Finished && self.post_after.get(run).is_none_or(|t| Instant::now() >= *t) {
            self.post(run)?;
        }
        Ok(())
    }

    fn post(&mut self, run: &str) -> DoorResult<()> {
        let r = self.state.forks.get(run).cloned().expect("kept");
        let report_path = self.fork_dir(run).join("report.md");
        let mut report = std::fs::read(&report_path).unwrap_or_default();
        while report.last() == Some(&b'\n') {
            report.pop();
        }
        if report.len() > MAX_REPORT_BYTES {
            let note = format!("\n\n[cut here: {} bytes in all; the whole report is {} on the host]", report.len(), report_path.display());
            report.truncate(MAX_REPORT_BYTES);
            report.extend(note.as_bytes());
        }
        let end = match &r.word {
            Some(w) => json!({"Failed": {"word": w}}),
            None => json!("Ended"),
        };
        let label = r.archetype.stream_label(r.word.is_some());
        let mut streams = vec![json!({"label": label, "bytes": report, "used_a_secret": false})];
        if r.word.is_none() && r.archetype == ForkArchetype::ShadowClone {
            // What the dispatcher keeps of a settled clone for its parent: the stream of this name, before any other.
            let takeaway = takeaway_of(&String::from_utf8_lossy(&report));
            streams.push(json!({"label": STREAM_TAKEAWAY, "bytes": takeaway.as_bytes(), "used_a_secret": false}));
        }
        let args = json!({"agent": self.agent(), "run": run, "end": end, "streams": streams});
        let call = format!("kagebunshin-result-{}-{}", head(run, 32), r.posts);
        match self.door.output("seatattach.result", &args, None, Some(&call)) {
            Ok(answer) => {
                self.posted(run, &format!("end {end}, {} bytes, first {}", report.len(), answer["first"]));
                Ok(())
            }
            Err(DoorError::Held(_)) => {
                self.post_after.insert(run.into(), Instant::now() + self.cfg.refused_backoff);
                Ok(())
            }
            Err(e @ DoorError::Refusal { .. }) => {
                if let Some(st) = self.state.forks.get_mut(run) {
                    st.posts += 1;
                }
                self.post_after.insert(run.into(), Instant::now() + self.cfg.refused_backoff);
                self.save();
                Err(e)
            }
            Err(e) => Err(e),
        }
    }

    fn posted(&mut self, run: &str, how: &str) {
        let poof = self.state.forks.get(run).is_some_and(|r| r.archetype.poofs_on_settle());
        if let Some(r) = self.state.forks.get_mut(run) {
            r.status = ForkStatus::Posted;
        }
        self.last_alive.remove(run);
        if poof {
            // Settled: an attempt-scoped fork poofs, its working folder with it (its report stays).
            let _ = std::fs::remove_dir_all(self.fork_dir(run).join("work"));
        }
        self.save();
        self.log(&format!("run {}: result posted ({how})", short(run)));
    }

    /// One pass: reap, attach, take, refresh the inbox, start queued forks, serve the carried run, park idle Wood
    /// Clones.
    pub fn tick(&mut self) -> DoorResult<()> {
        self.reap();
        if !self.attached {
            self.attach()?;
        }
        let page = self.take(self.state.cursor)?;
        let carried = Some(run_id_of(&page["run"])).filter(|c| !c.is_empty());
        let wakes: Vec<String> = page["wakes"].as_array().map(|a| a.iter().map(run_id_of).collect()).unwrap_or_default();
        if carried != self.carried {
            if let Some(c) = &carried {
                let text = format!("run {}: carried, {} wake(s)", short(c), wakes.len());
                self.log(&text);
            }
            // A try the seat lets go of is asked after at once: it may have been stopped.
            if let Some(before) = self.carried.take()
                && let Some(beat) = self.last_alive.get_mut(&before)
                && let Some(due) = beat.checked_sub(self.cfg.heartbeat)
            {
                *beat = due;
            }
            self.carried = carried.clone();
        }
        self.watch_let_go(carried.as_deref())?;
        if let Some(c) = page["cursor"].as_u64()
            && c != self.state.cursor
        {
            self.state.cursor = c;
            self.save();
        }
        let new = carried
            .as_ref()
            .is_some_and(|c| self.state.forks.get(c).is_none_or(|r| r.status == ForkStatus::Retired));
        let inbox_due = self.last_inbox.is_none_or(|t| t.elapsed() >= self.cfg.inbox_every);
        if new || ((carried.is_some() || !self.state.unsettled().is_empty()) && inbox_due) {
            self.refresh_inbox(carried.as_deref())?;
        }
        if let Some(c) = &carried {
            self.keep_spec(c, &page);
        }
        self.start_queued(carried.as_deref())?;
        self.settle_lanes(carried.as_deref())?;
        if let Some(c) = carried {
            self.serve_carried(&c, &wakes)?;
        }
        self.park_idle(now_ms());
        Ok(())
    }

    /// Park the Wood Clones whose idle outran their harness's budget (the record keeps the native thread).
    pub fn park_idle(&mut self, now_ms: u64) -> usize {
        let policy = self.cfg.dormancy;
        let mut parked = 0;
        for r in self.state.forks.values_mut() {
            if let Some(w) = r.wood.as_mut()
                && w.park_if_idle(now_ms, &policy, false, false)
            {
                parked += 1;
            }
        }
        if parked > 0 {
            self.save();
        }
        parked
    }

    /// The wait after one tick, and the failures in a row (the Python `pause_after`).
    pub fn pause_after(&mut self, failures: usize) -> (Duration, usize) {
        match self.tick() {
            Ok(()) => {
                let busy = self.carried.is_some() || !self.state.unsettled().is_empty();
                (if busy { self.cfg.busy_poll } else { self.cfg.idle_poll }, 0)
            }
            Err(DoorError::Unreachable(e)) => {
                let wait = Duration::from_secs(UNREACHABLE_BACKOFF[failures.min(5)]);
                self.log(&format!("the vault does not answer ({e}); again in {wait:?}"));
                self.attached = false;
                self.carried = None;
                (wait, failures + 1)
            }
            Err(DoorError::Held(verb)) => {
                self.log(&format!("{verb} waits for an approval in the vault"));
                (self.cfg.refused_backoff, 0)
            }
            Err(e @ DoorError::Refusal { .. }) => {
                let word = e.word().unwrap_or("").to_owned();
                if word == "grant.missing_power" && !self.attached {
                    let wait = Duration::from_secs(NO_GRANT_BACKOFF[(self.no_grant as usize).min(3)]);
                    self.no_grant += 1;
                    return (wait, 0);
                }
                self.log(&format!("refused: {e}"));
                if word == "seatattach.not_attached" {
                    self.attached = false;
                }
                if word == "seatattach.not_this_try" {
                    return (self.cfg.busy_poll, 0);
                }
                (self.cfg.refused_backoff, 0)
            }
        }
    }

    /// Serve until `stop` is set; then end every running turn's group and save.
    pub fn serve(&mut self, stop: &std::sync::atomic::AtomicBool) {
        let mut failures = 0;
        while !stop.load(std::sync::atomic::Ordering::SeqCst) {
            let (wait, f) = self.pause_after(failures);
            failures = f;
            let until = Instant::now() + wait;
            while Instant::now() < until && !stop.load(std::sync::atomic::Ordering::SeqCst) {
                thread::sleep(Duration::from_millis(50));
            }
        }
        self.close();
    }

    /// End every running turn (its whole group) and wait for their threads.
    pub fn close(&mut self) {
        for run in self.runs.runs() {
            self.runs.cancel(&run, self.cfg.cancel_grace);
        }
        let deadline = Instant::now() + self.cfg.cancel_grace + Duration::from_secs(2);
        while !self.turns.is_empty() && Instant::now() < deadline {
            self.reap();
            thread::sleep(Duration::from_millis(10));
        }
        self.save();
        self.log("stopped");
    }

    /// `/stop` for one run, mid-turn: its process group gets `SIGTERM`, then `SIGKILL` after the grace; the turn ends
    /// `Cancelled` and its result is the stop. `false` when the run is not running here.
    pub fn cancel_run(&mut self, run: &str) -> bool {
        if !self.turns.contains_key(run) {
            return false;
        }
        self.log(&format!("run {}: /stop", short(run)));
        self.runs.cancel(run, self.cfg.cancel_grace)
    }

    /// The process group of a running run.
    pub fn group_of(&self, run: &str) -> Option<GroupHandle> {
        self.runs.group_of(run)
    }

    /// Queue a fork given inline (no prompt row): a Shadow Clone inside `attempt`, or any archetype, on any tuple.
    pub fn queue_inline(&mut self, run: &str, archetype: ForkArchetype, tuple: ModelHarnessTuple, brief: &str, place: Value) {
        let lane = self.lane_of(run, archetype, &place);
        self.state.register(ForkRecord {
            run: run.into(),
            lane,
            archetype,
            tuple,
            status: ForkStatus::Queued,
            epoch: 0,
            attempts: 0,
            acked: true,
            posts: 0,
            wake: Value::Null,
            prompt: Value::Null,
            brief: Some(brief.into()),
            place,
            at: now_ms() as i64,
            word: None,
            native_ref: None,
            group: None,
            parked_until_ms: None,
            wood: None,
            fork_spec: None,
            depth: 0,
            stop_rev: 0,
            lane_settled: false,
            firing: None,
        });
        self.save();
    }

    /// Run a Shadow Clone inside `attempt` to its settle, here and now: its own lane (the attempt, its slot), any
    /// tuple, a durable park when rate-limited (`Ok(None)`: retried by the next tick), and on settle the deliverable
    /// and the takeaway delta, after which the clone poofs.
    pub fn run_shadow(
        &mut self,
        attempt: &str,
        child: &str,
        tuple: ModelHarnessTuple,
        brief: &str,
    ) -> io::Result<Option<ShadowSettle>> {
        let place = json!({"attempt": attempt});
        if self.state.forks.get(child).is_none_or(|r| r.status == ForkStatus::Retired) {
            self.queue_inline(child, ForkArchetype::ShadowClone, tuple, brief, place);
        }
        if self.state.forks.get(child).is_some_and(|r| r.status == ForkStatus::Queued) {
            self.start_fork(child).map_err(|e| io::Error::other(e.to_string()))?;
        }
        while self.turns.contains_key(child) {
            self.reap();
            thread::sleep(Duration::from_millis(10));
        }
        let Some(r) = self.state.forks.get(child).cloned() else {
            return Ok(None);
        };
        match r.status {
            ForkStatus::Parked | ForkStatus::Queued => Ok(None),
            ForkStatus::Finished if r.word.is_none() => {
                let report = std::fs::read_to_string(self.fork_dir(child).join("report.md")).unwrap_or_default();
                let report = report.trim().to_owned();
                let takeaway = takeaway_of(&report);
                self.posted(child, "settled into its attempt");
                Ok(Some(ShadowSettle {
                    child: child.into(),
                    deliverable: report,
                    takeaway,
                }))
            }
            _ => Err(io::Error::other(format!(
                "shadow clone {child} ended {:?}: {}",
                r.word,
                std::fs::read_to_string(self.fork_dir(child).join("report.md")).unwrap_or_default().trim()
            ))),
        }
    }
}

/// Lay what a fork asks to run on over its launch. A model asked for by itself runs on the harness that serves it, not
/// on the one the definition names for its own model. `Err`: a harness of that name is not known here.
fn honor(launch: &mut Value, want: &HarnessWant) -> Result<(), String> {
    if let Some(model) = &want.model {
        launch["models"] = json!([model.rsplit('/').next().unwrap_or(model)]);
        launch["harness"] = Value::Null;
    }
    if let Some(harness) = &want.harness {
        launch["harness"] = json!(HarnessKind::parse(harness).ok_or_else(|| harness.clone())?.wire());
    }
    if let Some(effort) = want.effort {
        launch["effort"] = json!(Effort::from(effort).wire());
    }
    Ok(())
}

fn read_id(text: &str) -> Option<Id> {
    serde_json::from_value(text.into()).ok()
}

/// The takeaway delta of a report: its `Takeaway:` line when it has one, else its first paragraph.
pub fn takeaway_of(report: &str) -> String {
    report
        .lines()
        .find_map(|l| l.trim().strip_prefix("Takeaway:").map(|t| t.trim().to_owned()))
        .unwrap_or_else(|| report.split("\n\n").next().unwrap_or("").trim().to_owned())
}

fn short(run: &str) -> &str {
    head(run, 16)
}

fn head(text: &str, n: usize) -> &str {
    let end = text.char_indices().nth(n).map_or(text.len(), |(i, _)| i);
    &text[..end]
}

/// Whether the leader of `pgid` still carries `run`'s mark (crash recovery only: a group recorded before a crash may
/// have been reused by another process since; a group this process owns needs no such look).
fn carries_mark(pgid: i32, run: &str) -> bool {
    let mark = format!("{RUN_MARK}={run}");
    std::fs::read(format!("/proc/{pgid}/environ"))
        .map(|env| env.split(|b| *b == 0).any(|kv| kv == mark.as_bytes()))
        .unwrap_or(false)
}

/// The lane key of a fork anchored at a parent attempt (a Shadow Clone), for callers outside the supervisor.
pub fn attempt_lane(vault: &str, principal: &str, attempt: &str, slot: &str) -> LaneKey {
    LaneKey::room(vault, principal, attempt).fork(ClockAnchorKind::Attempt, Some(slot))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::kagebunshin::door::ScriptedDoor;
    use crate::kagebunshin::drivers::claude_code::ClaudeCodeDriver;
    use crate::kagebunshin::drivers::claude_code::tests::script;
    use crate::kagebunshin::drivers::HarnessDriver;
    use crate::kagebunshin::drivers::raw_api::tests::{MockCpa, id, mock_cpa};
    use crate::kagebunshin::drivers::raw_api::{ApiFlavor, Endpoint, RawApiDriver};
    use core_base::register::Name;
    use core_rows::scope::Moment;
    use core_rows::store::RowKey;
    use forms_dispatch::{CareEffort, ClaimFence, ForkState, ForkSummary, LaneId, LaneSettled};
    use pack_seat_attach::forms::{Alive, WakesTaken};
    use std::os::unix::process::CommandExt;
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

    /// F18 in the supervisor: two forks of the same Being in the same room hold two lanes at once; a second holder of
    /// one lane is refused while it lives; an overtaken epoch can neither renew nor settle.
    #[test]
    fn f18_forks_of_one_being_in_one_room_hold_independent_fenced_lanes() {
        let mut s = SupervisorState::default();
        let room = "room-1";
        let thread_fork = LaneKey::room("v", "nyx", room).fork(ClockAnchorKind::Thread, Some("t-1"));
        let channel_fork = LaneKey::room("v", "nyx", room).fork(ClockAnchorKind::Room, Some("c-1"));
        let shadow = attempt_lane("v", "nyx", room, "shadow-1");
        let lease = 1_000;
        let e1 = s.claim(&thread_fork, "run-a", 0, lease).unwrap();
        let e2 = s.claim(&channel_fork, "run-b", 0, lease).unwrap();
        let e3 = s.claim(&shadow, "run-c", 0, lease).unwrap();
        assert_eq!((e1, e2, e3), (1, 1, 1), "three lanes, no busy between them");
        assert_eq!(s.lanes.len(), 3);
        assert_eq!(
            s.claim(&thread_fork, "run-z", 10, lease),
            Err(ClaimError::Busy { holder: "run-a".into(), epoch: 1 })
        );
        s.renew(&thread_fork, "run-a", 1, 500, lease).unwrap();
        // run-a goes silent; its lease lapses and run-z takes the lane at a newer epoch.
        let e = s.claim(&thread_fork, "run-z", 1_600, lease).unwrap();
        assert_eq!(e, 2);
        assert_eq!(s.renew(&thread_fork, "run-a", 1, 1_700, lease), Err(ClaimError::Stale { current: 2 }));
        assert_eq!(s.settle(&thread_fork, "run-a", 1), Err(ClaimError::Stale { current: 2 }));
        s.settle(&thread_fork, "run-z", 2).unwrap();
        assert_eq!(s.claim(&thread_fork, "run-y", 1_800, lease).unwrap(), 3, "the fence only rises");
        s.settle(&channel_fork, "run-b", 1).unwrap();
        assert_eq!(s.renew(&shadow, "run-c", 1, 2_000, lease), Err(ClaimError::Lapsed));
    }

    /// The seat-attach vault, scripted: one carried spawn whose definition names Claude Code.
    fn vault(results: Arc<Mutex<Vec<Value>>>) -> ScriptedDoor {
        vault_but(results, "run-1", |_, _| None)
    }

    /// The same vault with `run` carried, where `over` answers first what it answers at all.
    fn vault_but(
        results: Arc<Mutex<Vec<Value>>>,
        run: &str,
        over: impl Fn(&str, &Value) -> Option<DoorResult<Value>> + Send + Sync + 'static,
    ) -> ScriptedDoor {
        let run = run.to_owned();
        ScriptedDoor::new(move |verb, args| over(verb, args).unwrap_or_else(|| match verb {
            "scope.read_rooms" => Ok(json!({"answer": "done", "output": [],
                "receipt": {"actor": {"kind": "Person", "id": "agent-nyx"}}})),
            "seatattach.attach" => ScriptedDoor::done(json!({})),
            "seatattach.wakes.take" => ScriptedDoor::done(json!({"run": run, "wakes": ["w1"], "cursor": 1})),
            "dispatch.inbox" => {
                if args["cursor"] == json!([]) {
                    ScriptedDoor::done(json!({"wakes": [{"wake": "w1", "at": 5, "place": {"world": "w"},
                        "cause": {"kind": "dispatch.spawn", "row": {"table": "dispatch.child", "key": run}},
                        "from": {"table": "memory.entity", "key": "e-1"}}], "cursor": ["next"]}))
                } else {
                    ScriptedDoor::done(json!({"wakes": []}))
                }
            }
            "memory.read_document_at" => ScriptedDoor::done(json!({"text": "count the ledger rows"})),
            "memory.read_row" => ScriptedDoor::done(json!({"row": {"body": {"label": "Ledger"}}})),
            "agentdef.resolve" => ScriptedDoor::done(json!({"fields": {"name": "auditor",
                "models": ["anthropic/claude-opus-5-5"], "harness": "claude-code"},
                "chain": [{"definition": "d", "version": 3}], "kind": "solo"})),
            "seatattach.alive" => ScriptedDoor::done(json!({"result": false})),
            "seatattach.wakes.ack" => ScriptedDoor::done(json!({"marked": 1})),
            "seatattach.result" => {
                results.lock().unwrap().push(args.clone());
                ScriptedDoor::done(json!({"first": true}))
            }
            other => panic!("unexpected verb {other}"),
        }))
    }

    fn supervisor(dir: &Path, bin: String, results: Arc<Mutex<Vec<Value>>>) -> Supervisor<ScriptedDoor> {
        supervisor_at(dir, bin, None, vault(results))
    }

    /// A supervisor at `door` whose Claude Code is `bin` and whose raw API is `cpa`, where there is one.
    fn supervisor_at(dir: &Path, bin: String, cpa: Option<&MockCpa>, door: ScriptedDoor) -> Supervisor<ScriptedDoor> {
        let cpa = cpa.map(|cpa| Endpoint::parse(&cpa.url).unwrap());
        let mut cfg = SupervisorConfig::new("Nyx", "movein-test", &dir.join("state"));
        cfg.heartbeat = Duration::from_millis(100);
        cfg.cancel_grace = Duration::from_millis(300);
        cfg.inbox_every = Duration::from_millis(50);
        let factory: Arc<DriverFactory> = Arc::new(move |kind: HarnessKind| match kind {
            HarnessKind::ClaudeCode => {
                let mut d = ClaudeCodeDriver::new(&bin);
                d.tick = Duration::from_millis(20);
                d.grace = Duration::from_millis(300);
                Some(Box::new(d) as Box<dyn HarnessDriver>)
            }
            HarnessKind::RawApiCpa => {
                let d = RawApiDriver::new(kind, cpa.clone()?, ApiFlavor::OpenAiChat);
                Some(Box::new(d) as Box<dyn HarnessDriver>)
            }
            _ => None,
        });
        Supervisor::open(cfg, Arc::new(door), factory).unwrap()
    }

    fn tick_until(sup: &mut Supervisor<ScriptedDoor>, done: impl Fn(&Supervisor<ScriptedDoor>) -> bool) {
        let began = Instant::now();
        while !done(sup) {
            sup.tick().unwrap();
            assert!(began.elapsed() < Duration::from_secs(30), "timed out: {:?}", sup.said);
            thread::sleep(Duration::from_millis(20));
        }
    }

    /// A long Claude Code turn: its output streams into the run's buffer, `seatattach.alive` fires on every
    /// heartbeat while it runs, the wakes are acked once, and the result is posted as `wood_clone.report`.
    #[test]
    fn a_long_turn_streams_beats_alive_and_posts_its_report() {
        let dir = tempfile::tempdir().unwrap();
        let bin = script(
            dir.path(),
            "claude",
            r#"cat > /dev/null
echo '{"type":"system","subtype":"init","session_id":"sess-1"}'
echo '{"type":"assistant","message":{"content":[{"type":"text","text":"counting..."}]}}'
sleep 0.8
echo '{"type":"result","is_error":false,"result":"The ledger has 42 rows.","session_id":"sess-1","modelUsage":{"claude-opus-5-5":{}}}'"#,
        );
        let results = Arc::new(Mutex::new(Vec::new()));
        let mut sup = supervisor(dir.path(), bin, Arc::clone(&results));
        tick_until(&mut sup, |s| s.record("run-1").is_some_and(|r| r.status == ForkStatus::Running));
        let r = sup.record("run-1").unwrap().clone();
        assert_eq!(r.tuple.model, "claude-opus-5-5");
        assert_eq!(r.tuple.harness, HarnessKind::ClaudeCode);
        assert_eq!(r.lane.anchor_kind, ClockAnchorKind::Thread);
        assert_eq!(r.lane.slot.as_deref(), Some("run-1"));
        assert_eq!(r.epoch, 1);
        tick_until(&mut sup, |s| {
            std::fs::read_to_string(s.fork_dir("run-1").join("stream.partial")).is_ok_and(|t| t.contains("counting"))
        });
        tick_until(&mut sup, |s| s.record("run-1").is_some_and(|r| r.status == ForkStatus::Posted));
        assert!(sup.door.count("seatattach.alive") >= 3, "alive beats: {}", sup.door.count("seatattach.alive"));
        assert_eq!(sup.door.count("seatattach.wakes.ack"), 1);
        let posted = results.lock().unwrap().clone();
        assert_eq!(posted.len(), 1);
        assert_eq!(posted[0]["end"], "Ended");
        assert_eq!(posted[0]["streams"][0]["label"], "wood_clone.report");
        let bytes: Vec<u8> = serde_json::from_value(posted[0]["streams"][0]["bytes"].clone()).unwrap();
        assert!(String::from_utf8(bytes).unwrap().starts_with("The ledger has 42 rows."));
        let r = sup.record("run-1").unwrap();
        assert_eq!(r.native_ref.as_deref(), Some("sess-1"));
        assert!(r.wood.as_ref().is_some_and(|w| w.replies == 1));
        // The lane was settled: a new claim on it takes the next epoch.
        let lane = r.lane.clone();
        assert_eq!(sup.state.claim(&lane, "run-2", now_ms(), 1_000).unwrap(), 2);
        // The ack and result calls are named by run: a retry is the same call.
        let calls = sup.door.calls();
        assert!(calls.iter().any(|c| c.0 == "seatattach.result" && c.2.as_deref() == Some("kagebunshin-result-run-1-0")));
    }

    /// The vault of a Dreamer's seat, scripted: the seat carries the wake of a job's firing, which hands on the recipe
    /// `path`, until its result has landed. Answers the door, the run (the firing's work) and its wake.
    fn vault_of_an_occurrence(results: Arc<Mutex<Vec<Value>>>, path: &'static str) -> (ScriptedDoor, String, String) {
        vault_of_an_occurrence_but(results, path, |_, _| None)
    }

    /// The same vault, where `over` answers first what it answers at all.
    fn vault_of_an_occurrence_but(
        results: Arc<Mutex<Vec<Value>>>,
        path: &'static str,
        over: impl Fn(&str, &Value) -> Option<DoorResult<Value>> + Send + Sync + 'static,
    ) -> (ScriptedDoor, String, String) {
        let (agent, work, wake) = (id("the dreamer"), id("the firing's work"), id("the firing's wake"));
        let (run, wake_hex) = (work.to_hex(), wake.to_hex());
        let spec = ForkSpec::occurrence(wake, HarnessWant::default());
        let lane = spec.lane(this_vault(), agent, work);
        let fence = ClaimFence {
            home_term: 0,
            lane,
            generation: 1,
            run_id: work,
            fork_incarnation: 1,
            stop_rev: 0,
            queue_rev: 0,
            expires_at: Moment(1),
        };
        let landed = Arc::clone(&results);
        let source = json!({"key": {"table": "memory.entity", "key": [7]}, "version": "v"});
        let (carried, woken) = (run.clone(), wake_hex.clone());
        let door = vault_but(results, &run, move |verb, args| {
            if let Some(answer) = over(verb, args) {
                return Some(answer);
            }
            Some(match verb {
                "scope.read_rooms" => Ok(json!({"answer": "done", "output": [],
                    "receipt": {"actor": {"kind": "Person", "id": agent}}})),
                // The seat closes an occurrence with its result: it is carried no more.
                "seatattach.wakes.take" if !landed.lock().unwrap().is_empty() => {
                    ScriptedDoor::done(json!({"run": null, "wakes": [], "cursor": 1}))
                }
                "seatattach.wakes.take" => {
                    ScriptedDoor::done(json!({"run": carried, "wakes": [woken], "cursor": 1, "fork_spec": spec}))
                }
                "dispatch.inbox" if args["cursor"] == json!([]) => ScriptedDoor::done(json!({"wakes": [
                    {"wake": woken, "at": 5, "place": {"world": "the vault"}, "class": "FollowUp",
                     "cause": {"kind": "run.work", "row": {"table": "run.work", "key": carried}},
                     "from": {"table": "memory.entity", "key": "the recipe"}}], "cursor": ["next"]})),
                "memory.read_row" => ScriptedDoor::done(json!({"row": {"body": {
                    "kind": dreamer_recipe::RECIPE_KIND, "fields": {"path": path}}}})),
                "setting.read" if args == dreamer_recipe::REFUSED_PLACES => ScriptedDoor::done(json!({"value": {"List": []}})),
                "setting.read" => ScriptedDoor::done(json!({"value": {"Bool": true}})),
                "dispatch.lane.claim" => ScriptedDoor::done(json!(LaneClaimed::Claimed(fence.clone()))),
                "dispatch.lane.settle" => ScriptedDoor::done(json!({})),
                "extract.owed.page" => ScriptedDoor::done(json!({"spans": [{"source": source, "state": "Owed"}], "next": null})),
                "extract.candidates" => ScriptedDoor::done(json!({
                    "candidates": [{"source": source, "value": "rows on Sundays"}], "unread": [], "left_out": []})),
                "consolidate.settle" => ScriptedDoor::done(json!({"round": null, "items": [
                    {"candidate": 0, "outcome": {"NewClaim": {"claim": {"table": "memory.claim", "key": [9]}}}}]})),
                "extract.owed.done" => ScriptedDoor::done(json!({"changed": 1, "unchanged": 0})),
                "dreamer.pass" => ScriptedDoor::done(json!({"note": "the-note", "sources": 2})),
                _ => return None,
            })
        });
        (door, run, wake_hex)
    }

    /// Astra P1: the wake of a Dreamer job's firing is no spawn, and is not ended as one. The seat carries it, the
    /// supervisor runs its recipe through the Door alone (no prompt, no definition, no harness, no `recall.ask`),
    /// beats `alive`, acks once and posts the recipe's report.
    #[test]
    fn a_scheduled_occurrence_runs_its_recipe_through_the_door_and_posts_its_report() {
        let dir = tempfile::tempdir().unwrap();
        let results = Arc::new(Mutex::new(Vec::new()));
        let (door, run, wake) = vault_of_an_occurrence(Arc::clone(&results), dreamer_recipe::CONTINUOUS_FILE);
        let mut sup = supervisor_at(dir.path(), "no harness is asked".into(), None, door);
        sup.cfg.recipe_places = vec![json!({"world": "a world"})];
        tick_until(&mut sup, |s| s.record(&run).is_some_and(|r| r.status == ForkStatus::Posted));
        let r = sup.record(&run).unwrap().clone();
        assert_eq!((r.archetype, r.word.as_deref(), r.attempts, r.epoch), (ForkArchetype::OccurrenceFork, None, 1, 1));
        assert_eq!(r.firing, Some(json!({"table": "run.work", "key": run})));
        assert_eq!(r.lane.anchor_kind, ClockAnchorKind::Occurrence);
        assert!(r.fork_spec.is_some_and(|spec| spec.archetype == forms_dispatch::CloneArchetype::OccurrenceFork));

        let door = &sup.door;
        let recipe = [
            "memory.read_row", "dispatch.lane.claim", "extract.owed.page", "extract.candidates", "consolidate.settle",
            "extract.owed.done", "dreamer.pass", "dispatch.lane.settle",
        ];
        for verb in recipe {
            assert_eq!(door.count(verb), 1, "{verb}: {:?}", door.verbs());
        }
        // The switch of the wakes, and the places the Owner keeps the Dreamer out of.
        assert_eq!(door.count("setting.read"), 2, "{:?}", door.verbs());
        for verb in ["recall.ask", "agentdef.resolve", "memory.read_document_at", "dispatch.forks.list"] {
            assert_eq!(door.count(verb), 0, "{verb}");
        }
        assert!(door.count("seatattach.alive") >= 1);
        let calls = door.calls();
        let acks: Vec<_> = calls.iter().filter(|c| c.0 == "seatattach.wakes.ack").collect();
        assert_eq!(acks.len(), 1);
        assert_eq!((&acks[0].1["run"], &acks[0].1["wakes"]), (&json!(run), &json!([wake])));
        let claim: LaneClaimArgs = serde_json::from_value(calls.iter().find(|c| c.0 == "dispatch.lane.claim").unwrap().1.clone()).unwrap();
        assert!(matches!(claim.lane.lane, LaneId::Fork(_)));
        assert_eq!((claim.run_id.to_hex(), claim.fork_incarnation), (run.clone(), 1));

        let posted = results.lock().unwrap().clone();
        assert_eq!(posted.len(), 1);
        assert_eq!((&posted[0]["end"], &posted[0]["streams"][0]["label"]), (&json!("Ended"), &json!("wood_clone.report")));
        let bytes: Vec<u8> = serde_json::from_value(posted[0]["streams"][0]["bytes"].clone()).unwrap();
        let report = String::from_utf8(bytes).unwrap();
        assert!(report.starts_with("Takeaway: dreamer.continuous: 1 span(s) owed at 1 place(s), 1 marked done, 0 left owed;"), "{report}");
        assert!(report.contains("note the-note") && !report.contains("served by") && !report.contains(WORD_NOT_A_SPAWN), "{report}");
        assert_eq!(std::fs::read_to_string(sup.fork_dir(&run).join("report.md")).unwrap().trim_end(), report);
        // Its lane here was settled, and the seat carries nothing: the supervisor is idle again.
        assert!(sup.running().is_empty());
        sup.tick().unwrap();
        assert_eq!(results.lock().unwrap().len(), 1);
    }

    /// Where the Owner is asked before an agent's act, the result of an occurrence waits for his yes. The yes lets it
    /// land, and the seat closes the occurrence there, keeping no end of it: the seat hands the run out no more and
    /// `alive` knows no such try. That is no stop and no lost run. The supervisor asks the result again under its one
    /// name, and the vault's answer posts it.
    #[test]
    fn an_occurrence_whose_result_waited_for_an_approval_is_posted_when_the_seat_lets_it_go() {
        let dir = tempfile::tempdir().unwrap();
        let results = Arc::new(Mutex::new(Vec::new()));
        let waited = Arc::new(AtomicBool::new(false));
        let asked = Arc::clone(&waited);
        let no_such_try = || DoorError::Refusal {
            verb: "seatattach.alive".into(),
            word: "seatattach.not_this_try".into(),
            why: "the seat carries no such try".into(),
            actor: None,
        };
        let over = move |verb: &str, _: &Value| match verb {
            // The first asking is held; the yes is given at once, and the held result lands in the vault.
            "seatattach.result" if !asked.swap(true, Ordering::SeqCst) => Some(Err(DoorError::Held(verb.into()))),
            "seatattach.wakes.take" if asked.load(Ordering::SeqCst) => Some(ScriptedDoor::done(json!({"run": null, "wakes": [], "cursor": 1}))),
            "seatattach.alive" if asked.load(Ordering::SeqCst) => Some(Err(no_such_try())),
            _ => None,
        };
        let (door, run, _) = vault_of_an_occurrence_but(Arc::clone(&results), dreamer_recipe::CONTINUOUS_FILE, over);
        let mut sup = supervisor_at(dir.path(), "no harness is asked".into(), None, door);
        tick_until(&mut sup, |s| s.record(&run).is_some_and(|r| r.status == ForkStatus::Posted));
        let r = sup.record(&run).unwrap().clone();
        assert_eq!((r.word.as_deref(), r.stop_rev, r.posts), (None, 0, 0), "{:?}", sup.said);
        assert!(waited.load(Ordering::SeqCst));
        assert!(!sup.said.iter().any(|line| line.contains("stopped in the vault") || line.contains("dropped")), "{:?}", sup.said);
        // Asked twice under one name: the held asking, and the one the vault answered.
        let calls = sup.door.calls();
        let names: Vec<_> = calls.iter().filter(|c| c.0 == "seatattach.result").map(|c| c.2.clone()).collect();
        assert_eq!(names.len(), 2, "{names:?}");
        assert!(names[0].is_some() && names[0] == names[1], "{names:?}");
        assert_eq!(results.lock().unwrap().len(), 1);
        // And it stays so: the run is not listed, and nothing of it is dropped or asked again.
        for _ in 0..(MISSES_TO_RETIRE + 2) {
            thread::sleep(sup.cfg.inbox_every);
            sup.tick().unwrap();
        }
        assert_eq!(sup.record(&run).map(|r| r.status), Some(ForkStatus::Posted));
        assert_eq!(sup.door.count("seatattach.result"), 2);
    }

    /// A wake that hands on a recipe off the list ends as a failure of its own word: the occurrence is acked and
    /// answered so that the seat moves on, and no step of any recipe was called.
    #[test]
    fn an_occurrence_of_a_recipe_off_the_list_fails_closed_and_is_still_answered() {
        let dir = tempfile::tempdir().unwrap();
        let results = Arc::new(Mutex::new(Vec::new()));
        let (door, run, _) = vault_of_an_occurrence(Arc::clone(&results), "recipes/night.md");
        let mut sup = supervisor_at(dir.path(), "no harness is asked".into(), None, door);
        tick_until(&mut sup, |s| s.record(&run).is_some_and(|r| r.status == ForkStatus::Posted));
        assert_eq!(sup.record(&run).unwrap().word.as_deref(), Some(dreamer_recipe::WORD_UNKNOWN_RECIPE));
        let posted = results.lock().unwrap().clone();
        assert_eq!(posted[0]["end"], json!({"Failed": {"word": dreamer_recipe::WORD_UNKNOWN_RECIPE}}));
        assert_eq!(posted[0]["streams"][0]["label"], "wood_clone.failure");
        assert_eq!(sup.door.count("seatattach.wakes.ack"), 1);
        for verb in ["setting.read", "dispatch.lane.claim", "extract.owed.page", "consolidate.settle", "dreamer.pass", "recall.ask"] {
            assert_eq!(sup.door.count(verb), 0, "{verb}");
        }
    }

    /// `/stop` mid-turn by run id: the turn's whole process group ends (a grandchild that ignores SIGTERM included),
    /// and the result posted is the stop, as `wood_clone.failure`.
    #[test]
    fn a_stop_mid_turn_kills_the_exact_process_group_and_posts_the_stop() {
        let dir = tempfile::tempdir().unwrap();
        let bin = script(
            dir.path(),
            "claude",
            r#"cat > /dev/null
sh -c 'trap "" TERM; exec sleep 60' &
echo '{"type":"system","subtype":"init","session_id":"sess-2"}'
sleep 60"#,
        );
        let results = Arc::new(Mutex::new(Vec::new()));
        let mut sup = supervisor(dir.path(), bin, Arc::clone(&results));
        tick_until(&mut sup, |s| s.group_of("run-1").is_some());
        let group = sup.group_of("run-1").unwrap();
        assert!(!group_gone(group.pgid));
        assert!(!sup.cancel_run("run-unknown"));
        let began = Instant::now();
        assert!(sup.cancel_run("run-1"));
        assert!(group_gone(group.pgid), "the run's whole group is gone");
        tick_until(&mut sup, |s| s.record("run-1").is_some_and(|r| r.status == ForkStatus::Posted));
        assert!(began.elapsed() < Duration::from_secs(10));
        let posted = results.lock().unwrap().clone();
        assert_eq!(posted[0]["end"]["Failed"]["word"], WORD_STOPPED);
        assert_eq!(posted[0]["streams"][0]["label"], "wood_clone.failure");
    }

    /// A stop in the vault, mid-turn, as each of the three ways it shows: `alive` says it while the try is still handed
    /// out, or after the seat let it go, or the dispatcher has heard the end already and there is no such try. Each ends
    /// the run's whole process group and settles the run as stopped, once.
    #[test]
    fn a_stop_rev_on_alive_kills_the_process_group_and_settles_the_stop() {
        for (handed_out, heard) in [(true, false), (false, false), (false, true)] {
            let dir = tempfile::tempdir().unwrap();
            let bin = script(
                dir.path(),
                "claude",
                r#"cat > /dev/null
sh -c 'trap "" TERM; exec sleep 60' &
echo '{"type":"system","subtype":"init","session_id":"sess-3"}'
sleep 60"#,
            );
            let results = Arc::new(Mutex::new(Vec::new()));
            let stop = Arc::new(AtomicU64::new(0));
            let (run, rev) = (id("the run"), Arc::clone(&stop));
            let no_such_try = |verb: &str| DoorError::Refusal {
                verb: verb.into(),
                word: "seatattach.not_this_try".into(),
                why: "the attachment carries no such try".into(),
                actor: None,
            };
            let door = vault_but(Arc::clone(&results), &run.to_hex(), move |verb, _| {
                let stop_rev = rev.load(Ordering::SeqCst);
                match verb {
                    "seatattach.wakes.take" => {
                        let carried = stop_rev == 0 || handed_out;
                        let taken = WakesTaken { run: carried.then_some(run), wakes: vec![], cursor: 1, fork_spec: None };
                        Some(ScriptedDoor::done(json!(taken)))
                    }
                    "seatattach.alive" | "seatattach.result" if heard && stop_rev > 0 => Some(Err(no_such_try(verb))),
                    "seatattach.alive" => {
                        // A cancelled try has an end, so `result` is true as well.
                        Some(ScriptedDoor::done(json!(Alive { run, result: stop_rev > 0, wrap_at: None, stop_rev })))
                    }
                    _ => None,
                }
            });
            let run = run.to_hex();
            let mut sup = supervisor_at(dir.path(), bin, None, door);
            tick_until(&mut sup, |s| s.group_of(&run).is_some() && s.door.count("seatattach.alive") > 0);
            let group = sup.group_of(&run).unwrap();
            assert!(!group_gone(group.pgid));
            assert_eq!(sup.record(&run).unwrap().status, ForkStatus::Running);
            stop.store(1, Ordering::SeqCst);
            let began = Instant::now();
            tick_until(&mut sup, |s| s.record(&run).unwrap().stop_rev > 0);
            assert!(group_gone(group.pgid), "the whole group is gone when the pass that heard the stop returns");
            tick_until(&mut sup, |s| s.record(&run).unwrap().status == ForkStatus::Posted);
            assert!(began.elapsed() < Duration::from_secs(10), "a stop is heard at the next heartbeat");
            let r = sup.record(&run).unwrap();
            assert_eq!((r.word.as_deref(), r.stop_rev), (Some(WORD_STOPPED), 1));
            for _ in 0..5 {
                sup.tick().unwrap();
            }
            assert!(sup.running().is_empty(), "a stopped run is not started again");
            let posted = results.lock().unwrap().clone();
            assert_eq!(posted.len(), usize::from(!heard));
            for post in posted {
                assert_eq!(post["end"]["Failed"]["word"], WORD_STOPPED);
                assert_eq!(post["streams"][0]["label"], "wood_clone.failure");
            }
        }
    }

    fn ember(effort: CareEffort) -> HarnessWant {
        HarnessWant {
            model: Some("muse-ember-1.1".into()),
            harness: Some("raw-api-cpa".into()),
            effort: Some(effort),
        }
    }

    fn says(text: &str) -> String {
        json!({"model": "muse-ember-1.1", "choices": [{"message": {"content": text}, "finish_reason": "stop"}]}).to_string()
    }

    /// The spec the seat hands out with a try decides what the turn runs on: the definition names Claude Code, the
    /// fork asks for another model, harness and effort, and the request that reaches the model is the fork's.
    #[test]
    fn the_fork_spec_of_a_taken_try_routes_its_turn() {
        let dir = tempfile::tempdir().unwrap();
        let results = Arc::new(Mutex::new(Vec::new()));
        let cpa = mock_cpa(vec![(200, "application/json", says("42 rows.\n\nTakeaway: the ledger is whole."))]);
        let run = id("the run");
        let spec = ForkSpec::shadow_clone(id("an attempt"), None, ember(CareEffort::XHigh));
        let said = spec.clone();
        let door = vault_but(Arc::clone(&results), &run.to_hex(), move |verb, _| {
            let taken = || WakesTaken { run: Some(run), wakes: vec![], cursor: 1, fork_spec: Some(said.clone()) };
            (verb == "seatattach.wakes.take").then(|| ScriptedDoor::done(json!(taken())))
        });
        let run = run.to_hex();
        let mut sup = supervisor_at(dir.path(), "/bin/false".into(), Some(&cpa), door);
        tick_until(&mut sup, |s| s.record(&run).is_some_and(|r| r.status == ForkStatus::Posted));
        let r = sup.record(&run).unwrap();
        assert_eq!(r.tuple, ModelHarnessTuple::new("muse-ember-1.1", HarnessKind::RawApiCpa, Effort::XHigh));
        assert_eq!((r.archetype, r.lane.anchor_kind), (ForkArchetype::ShadowClone, ClockAnchorKind::Attempt));
        assert_eq!((r.fork_spec.as_ref(), r.depth), (Some(&spec), 1));
        let bodies = cpa.bodies.lock().unwrap().clone();
        assert_eq!((&bodies[0]["model"], &bodies[0]["reasoning_effort"]), (&json!("muse-ember-1.1"), &json!("xhigh")));
        assert!(bodies[0]["messages"][0]["content"].as_str().unwrap().starts_with("[shadow_clone of Nyx"));
        // The dispatcher keeps the stream of this name as the clone's takeaway.
        let posted = results.lock().unwrap().clone();
        let streams = posted[0]["streams"].as_array().unwrap();
        assert_eq!((&streams[0]["label"], &streams[1]["label"]), (&json!("shadow_clone.summary"), &json!("shadow_clone.takeaway")));
        assert_eq!(streams[1]["bytes"], json!(b"the ledger is whole."));
    }

    /// What a fork asks for stands over its definition field by field; a harness nobody here knows is refused, not
    /// replaced.
    #[test]
    fn a_want_stands_over_the_launch_field_by_field() {
        let launch = json!({"models": ["claude-opus-5-5"], "harness": "claude-code", "effort": "high"});
        let of = |model: Option<&str>, harness: Option<&str>, effort| {
            let want = HarnessWant { model: model.map(Into::into), harness: harness.map(Into::into), effort };
            let mut launch = launch.clone();
            honor(&mut launch, &want).map(|()| (launch["models"][0].clone(), launch["harness"].clone(), launch["effort"].clone()))
        };
        assert_eq!(of(None, None, None).unwrap(), (json!("claude-opus-5-5"), json!("claude-code"), json!("high")));
        assert_eq!(of(None, None, Some(CareEffort::Max)).unwrap().2, json!("max"));
        let by_model = of(Some("meta/muse-ember-1.1"), None, None).unwrap();
        assert_eq!(by_model, (json!("muse-ember-1.1"), Value::Null, json!("high")), "its own harness by the model");
        assert_eq!(of(None, Some("codex"), None).unwrap().1, json!("codex"));
        assert_eq!(of(None, Some("a stranger"), None), Err("a stranger".into()));
    }

    /// A Shadow Clone spawned from inside a turn, while the seat carries the attempt that waits for it: it starts
    /// early on what the dispatcher lists for it, reads its brief from a record, and settles its own lane with its
    /// takeaway, as no result of it can land before that attempt ends.
    #[test]
    fn a_shadow_clone_settles_its_lane_while_the_seat_carries_its_attempt() {
        let dir = tempfile::tempdir().unwrap();
        let bin = script(dir.path(), "claude", "cat > /dev/null\nsleep 60");
        let cpa = mock_cpa(vec![(200, "application/json", says("Counted.\n\nTakeaway: 42 rows"))]);
        let (being, parent, child) = (id("being"), id("parent"), id("child"));
        let spec = ForkSpec::shadow_clone(parent, None, ember(CareEffort::Max));
        let lane = spec.lane(this_vault(), being, child);
        assert_eq!(lane.lane, LaneId::Child(child));
        let brief = RowKey::by_id(core_rows::memory::TABLE_RECORD, id("brief"));
        let settled = Arc::new(Mutex::new(Vec::<LaneSettleArgs>::new()));
        let kept = Arc::clone(&settled);
        let door = vault_but(Arc::default(), &parent.to_hex(), move |verb, args| {
            let done = |v: Value| Some(ScriptedDoor::done(v));
            match verb {
                "scope.read_rooms" => {
                    Some(Ok(json!({"answer": "done", "receipt": {"actor": {"kind": "Person", "id": being}}})))
                }
                "dispatch.inbox" if args["cursor"] == json!([]) => {
                    let wake = |wake: &str, at: u64, run: Id, from: Value| {
                        json!({"wake": wake, "at": at, "place": {"world": "w"}, "from": from, "cause": {
                            "kind": "dispatch.spawn", "row": RowKey::by_id(Name::new("dispatch.child"), run)}})
                    };
                    let first = wake("w1", 5, parent, json!({"table": "memory.entity", "key": "e-1"}));
                    done(json!({"wakes": [first, wake("w2", 6, child, json!(brief))], "cursor": ["next"]}))
                }
                "memory.read_row" if args["table"] == "memory.record" => {
                    assert_eq!(*args, json!(brief));
                    done(json!({"row": {"body": {"text": "count the rows"}}}))
                }
                "dispatch.forks.list" => {
                    serde_json::from_value::<forms_dispatch::ForksListArgs>(args.clone()).unwrap();
                    let fork = ForkSummary {
                        fork: spec.key(this_vault(), being),
                        lane: lane.clone(),
                        child: Some(child),
                        parent: None,
                        spec: spec.clone(),
                        state: ForkState::Waking,
                        generation: 0,
                        stop_rev: 0,
                        queue_rev: 0,
                        native_thread_ref: None,
                        takeaway: None,
                        deliverable: None,
                        at: Moment(6),
                    };
                    done(json!(ForksListed { forks: vec![fork], total: 1, line: None }))
                }
                "dispatch.lane.claim" => {
                    let asked: LaneClaimArgs = serde_json::from_value(args.clone()).unwrap();
                    assert_eq!((&asked.lane, asked.run_id, &asked.spec), (&lane, child, &None));
                    done(json!(LaneClaimed::Claimed(ClaimFence {
                        home_term: 0,
                        lane: lane.clone(),
                        generation: 1,
                        run_id: child,
                        fork_incarnation: asked.fork_incarnation,
                        stop_rev: 0,
                        queue_rev: 0,
                        expires_at: Moment(99),
                    })))
                }
                "dispatch.lane.settle" => {
                    kept.lock().unwrap().push(serde_json::from_value(args.clone()).unwrap());
                    done(json!(LaneSettled { generation: 1, queue_rev: 0, claim_due: false, state: ForkState::Ended }))
                }
                "seatattach.result" => panic!("no result lands for a run the seat does not carry"),
                _ => None,
            }
        });
        let mut sup = supervisor_at(dir.path(), bin, Some(&cpa), door);
        let (parent, child) = (parent.to_hex(), child.to_hex());
        tick_until(&mut sup, |s| s.record(&child).is_some_and(|r| r.lane_settled));
        for _ in 0..3 {
            sup.tick().unwrap();
        }
        assert_eq!(sup.record(&parent).unwrap().status, ForkStatus::Running, "its attempt works on");
        let r = sup.record(&child).unwrap();
        assert_eq!((r.status, r.depth), (ForkStatus::Finished, 1), "its result waits for the seat");
        assert_eq!(r.tuple.model, "muse-ember-1.1");
        let sent = cpa.bodies.lock().unwrap()[0]["messages"][0]["content"].as_str().unwrap().to_owned();
        assert!(sent.ends_with("count the rows"), "{sent}");
        let settled = settled.lock().unwrap().clone();
        assert_eq!(settled.len(), 1, "once");
        assert_eq!((settled[0].ended, settled[0].takeaway.as_deref()), (true, Some("42 rows")));
        sup.close();
    }

    /// After a crash: a torn state temporary is swept, the group of the run that was running is ended (it still
    /// carries the run's mark), the run is queued again with its attempt counted, and its lane is released with the
    /// fence epoch kept, so the next claim is a newer epoch.
    #[test]
    fn state_recovers_atomically_after_a_simulated_crash() {
        let dir = tempfile::tempdir().unwrap();
        let state_dir = dir.path().join("state");
        persist::private_dir(&state_dir).unwrap();
        let mut orphan = std::process::Command::new("sleep")
            .arg("60")
            .env(RUN_MARK, "run-1")
            .process_group(0)
            .spawn()
            .unwrap();
        let pgid = orphan.id() as i32;
        let lane = LaneKey::room("movein-test", "agent-nyx", "{}").fork(ClockAnchorKind::Thread, Some("run-1"));
        let mut state = SupervisorState::default();
        let epoch = state.claim(&lane, "run-1", now_ms(), 60_000).unwrap();
        state.register(ForkRecord {
            run: "run-1".into(),
            lane: lane.clone(),
            archetype: ForkArchetype::WoodClone,
            tuple: ModelHarnessTuple::new("claude-opus-5-5", HarnessKind::ClaudeCode, Effort::High),
            status: ForkStatus::Running,
            epoch,
            attempts: 1,
            acked: true,
            posts: 0,
            wake: json!("w1"),
            prompt: Value::Null,
            brief: None,
            place: json!({}),
            at: 1,
            word: None,
            native_ref: Some("sess-0".into()),
            group: Some((orphan.id(), pgid)),
            parked_until_ms: None,
            wood: None,
            fork_spec: None,
            depth: 0,
            stop_rev: 0,
            lane_settled: false,
            firing: None,
        });
        let path = state_dir.join("kagebunshin-state.json");
        persist::save_json(&path, &state).unwrap();
        std::fs::write(state_dir.join(".kagebunshin-state.json.tmp.99.0"), b"{\"cursor\": 7, \"forks\": {").unwrap();
        let results = Arc::new(Mutex::new(Vec::new()));
        let sup = supervisor(dir.path(), "/bin/false".into(), results);
        let r = sup.record("run-1").unwrap();
        assert_eq!(r.status, ForkStatus::Queued);
        assert_eq!(r.attempts, 1);
        assert_eq!(r.native_ref.as_deref(), Some("sess-0"), "the native thread survives for a warm retry");
        let _ = orphan.wait();
        assert!(group_gone(pgid), "the crashed run's group was ended");
        assert!(!std::fs::read_dir(&state_dir).unwrap().any(|e| e.unwrap().file_name().to_string_lossy().contains(".tmp.")));
        let claim = sup.state.lanes.values().next().unwrap();
        assert_eq!((claim.holder.clone(), claim.epoch), (None, 1));
        let mut state = sup.state.clone();
        assert_eq!(state.claim(&lane, "run-1", now_ms(), 1_000).unwrap(), 2);
        // A crash mid-save of this state leaves the last whole one.
        let reread: SupervisorState = persist::load_json(&path).unwrap().unwrap();
        assert_eq!(reread.forks["run-1"].status, ForkStatus::Queued);
    }

    /// A Shadow Clone inside its attempt, on its own tuple: deliverable and takeaway, then it poofs.
    #[test]
    fn a_shadow_clone_runs_in_its_attempt_returns_a_takeaway_and_poofs() {
        let dir = tempfile::tempdir().unwrap();
        let bin = script(
            dir.path(),
            "claude",
            r#"cat > /dev/null
printf '%s\n' '{"type":"result","is_error":false,"result":"Found the bug in parse().\n\nTakeaway: parse() drops the last byte.","modelUsage":{"claude-opus-5-5":{}}}'"#,
        );
        let results = Arc::new(Mutex::new(Vec::new()));
        let mut sup = supervisor(dir.path(), bin, results);
        let tuple = ModelHarnessTuple::new("claude-opus-5-5", HarnessKind::ClaudeCode, Effort::High);
        let settle = sup.run_shadow("attempt-7", "shadow-1", tuple, "find the bug").unwrap().unwrap();
        assert_eq!(settle.takeaway, "parse() drops the last byte.");
        assert!(settle.deliverable.starts_with("Found the bug"));
        let r = sup.record("shadow-1").unwrap();
        assert_eq!(r.status, ForkStatus::Posted);
        assert_eq!(r.lane.anchor_kind, ClockAnchorKind::Attempt);
        assert!(!sup.fork_dir("shadow-1").join("work").exists(), "poofed: its working folder is gone");
        assert!(r.archetype.read_only());
        let prompt = std::fs::read_to_string(sup.fork_dir("shadow-1").join("prompt.md")).unwrap();
        assert!(prompt.contains("READ-ONLY") && prompt.contains("find the bug"));
    }

    #[test]
    fn a_rate_limited_shadow_clone_parks_on_a_durable_wait() {
        let dir = tempfile::tempdir().unwrap();
        let bin = script(dir.path(), "claude", r#"cat > /dev/null; echo '{"is_error":true,"result":"429 overloaded"}'; exit 1"#);
        let results = Arc::new(Mutex::new(Vec::new()));
        let mut sup = supervisor(dir.path(), bin, results);
        let tuple = ModelHarnessTuple::new("claude-opus-5-5", HarnessKind::ClaudeCode, Effort::High);
        assert_eq!(sup.run_shadow("attempt-8", "shadow-2", tuple, "b").unwrap(), None);
        let r = sup.record("shadow-2").unwrap();
        assert_eq!(r.status, ForkStatus::Parked);
        assert!(r.parked_until_ms.is_some_and(|t| t > now_ms()));
    }

    #[test]
    fn config_from_env_requires_the_vault_door_key_and_state() {
        let env = |pairs: &'static [(&'static str, &'static str)]| {
            move |k: &str| pairs.iter().find(|(n, _)| *n == k).map(|(_, v)| (*v).to_owned())
        };
        assert!(SupervisorConfig::from_env(env(&[])).is_err());
        let cfg = SupervisorConfig::from_env(env(&[
            ("ONEIRON_VAULT_NAME", "movein"),
            ("KAGEBUNSHIN_STATE", "/tmp/k"),
            ("ONEIRON_DOOR", "/run/door"),
            ("ONEIRON_AS", "/keys/nyx"),
            ("KAGEBUNSHIN_HEARTBEAT_S", "5"),
            ("KAGEBUNSHIN_DEFAULT_MODEL", "muse-ember-1.1"),
        ]))
        .unwrap();
        assert_eq!(cfg.heartbeat, Duration::from_secs(5));
        assert_eq!(cfg.default_tuple.harness, HarnessKind::RawApiCpa);
        assert_eq!(cfg.default_tuple.effort, Effort::Max);
        assert!(cfg.fork_env.contains(&("ONEIRON_AS".into(), "/keys/nyx".into())));
    }
}
