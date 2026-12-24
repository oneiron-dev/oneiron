//! What the attempts of this machine use while they run: for each, the memory of its own unit's cgroup and, of the
//! cards its processes are on, the memory they hold, the power and the temperature. The sampler keeps the maxima
//! between two reports of the machine; the next one carries them (`pack_gpu_jobs::fleet::measured::Reported`). A
//! measure that could not be read is `None`, never zero, and a look that read nothing is no sample.
//!
//! It is handed the keys the machine's own scope says it runs, and finds each attempt by its key alone: no name
//! that a submitter chose reaches a path or a query here.

use core_base::fingerprint::Id;
use core_rows::scope::Moment;
use pack_gpu_jobs::fleet::measured::{Peaks, Sampled};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::Read as _;
use std::num::NonZeroU32;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant};

/// Where the kernel keeps the unified cgroup tree.
const CGROUPS: &str = "/sys/fs/cgroup";
/// The slice every attempt's own slice lies in, by the manager's rule for names (`host_job_unit`: `oneiron-job-<key>`).
const JOBS: &str = "oneiron.slice/oneiron-job.slice";
/// The tool that comes with the cards' driver. A machine without it has no measure of a card.
pub(super) const CARD_TOOL: &str = "nvidia-smi";

/// The first-answer wait for one query to the GPU card tool (`machine.card_tool_wait_ms`), in force
/// on `gate`'s machine: default 4,000 ms; `0` or `Absent` means no deadline (`None`).
pub fn card_tool_wait_in_force(gate: &core_gate::Gate) -> Option<Duration> {
    match gate.machine_setting_in_force(&core_machine::KEY_CARD_TOOL_WAIT_MS) {
        Some(value) => card_tool_wait_from_value(&value),
        None => Some(Duration::from_millis(
            core_machine::CARD_TOOL_WAIT_DEFAULT_MS as u64,
        )),
    }
}

/// Decodes a `machine.card_tool_wait_ms` Setting value into an optional deadline (`None` = no deadline).
pub fn card_tool_wait_from_value(value: &core_pack_api::decls::setting::Value) -> Option<Duration> {
    match value {
        core_pack_api::decls::setting::Value::Absent => None,
        core_pack_api::decls::setting::Value::Int(ms) if *ms <= 0 => None,
        core_pack_api::decls::setting::Value::Int(ms) => Some(Duration::from_millis(*ms as u64)),
        _ => Some(Duration::from_millis(
            core_machine::CARD_TOOL_WAIT_DEFAULT_MS as u64,
        )),
    }
}

/// One card at one look.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Card {
    pub power_mw: Option<u64>,
    pub temperature_c: Option<u64>,
}

/// One process on one card.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OnCard {
    pub card: String,
    pub pid: u32,
    pub memory_mib: Option<u64>,
}

/// What the cards' tool said at one look.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Cards {
    pub cards: BTreeMap<String, Card>,
    pub processes: Vec<OnCard>,
}

impl Cards {
    /// Reads the tool's two tables, one line each with no head and no units: `card, watts, degrees`, and `card, pid,
    /// MiB`. A field that is no number (`[N/A]`) was not read; a line that names no card or no process is left out.
    pub fn of(cards: &str, processes: &str) -> Cards {
        let fields = |line: &str| -> Option<[String; 3]> {
            let fields: Vec<String> = line
                .split(',')
                .map(|part| part.trim().to_string())
                .collect();
            fields.try_into().ok()
        };
        let card = |line: &str| {
            let [card, watts, degrees] = fields(line)?;
            let watts = watts.parse::<f64>().ok().filter(|watts| *watts >= 0.0);
            let seen = Card {
                power_mw: watts.map(|watts| (watts * 1_000.0).ceil() as u64),
                temperature_c: degrees.parse().ok(),
            };
            Some((card, seen))
        };
        let process = |line: &str| {
            let [card, pid, memory] = fields(line)?;
            let (pid, memory_mib) = (pid.parse().ok()?, memory.parse().ok());
            Some(OnCard {
                card,
                pid,
                memory_mib,
            })
        };
        Cards {
            cards: cards.lines().filter_map(card).collect(),
            processes: processes.lines().filter_map(process).collect(),
        }
    }

    /// Asks the tool that `tool` starts, each question within `limit` (`None`: no deadline).
    fn asked_of(tool: impl Fn() -> Command, limit: impl Into<Option<Duration>>) -> Option<Cards> {
        let limit = limit.into();
        let ask = |query: &str| {
            let mut tool = tool();
            tool.args([query, "--format=csv,noheader,nounits"]);
            answer_within(tool, limit)
        };
        let cards = ask("--query-gpu=uuid,power.draw,temperature.gpu")?;
        let processes = ask("--query-compute-apps=gpu_uuid,pid,used_gpu_memory")?;
        Some(Cards::of(&cards, &processes))
    }

    /// What the processes `pids` hold of the cards, and those cards' power and heat. A sum with a part nobody read
    /// is not read. The power of a card that others are on too is nobody's share, so it is not read either.
    fn used_by(&self, pids: &BTreeSet<u32>) -> Peaks {
        let (own, others): (Vec<_>, Vec<_>) =
            self.processes.iter().partition(|on| pids.contains(&on.pid));
        let on: BTreeSet<&str> = own.iter().map(|on| on.card.as_str()).collect();
        if on.is_empty() {
            return Peaks::default();
        }
        let shared = others.iter().any(|other| on.contains(other.card.as_str()));
        let cards: Option<Vec<&Card>> = on.iter().map(|card| self.cards.get(*card)).collect();
        let cards = cards.unwrap_or_default();
        let read = |of: fn(&Card) -> Option<u64>| -> Option<Vec<u64>> {
            let read: Option<Vec<u64>> = cards.iter().map(|card| of(card)).collect();
            read.filter(|read| !read.is_empty())
        };
        Peaks {
            ram_mib: None,
            vram_mib: own.iter().map(|on| on.memory_mib).sum(),
            power_mw: read(|card| card.power_mw)
                .filter(|_| !shared)
                .map(|all| all.iter().sum()),
            temperature_c: read(|card| card.temperature_c).and_then(|all| all.into_iter().max()),
        }
    }

    /// Whether a card that one of `pids` is on has another process on it too: `None` when none of `pids` is on a
    /// card at this look.
    pub fn shared_by(&self, pids: &BTreeSet<u32>) -> Option<bool> {
        let (own, others): (Vec<_>, Vec<_>) =
            self.processes.iter().partition(|on| pids.contains(&on.pid));
        let on: BTreeSet<&str> = own.iter().map(|on| on.card.as_str()).collect();
        if on.is_empty() {
            return None;
        }
        Some(others.iter().any(|other| on.contains(other.card.as_str())))
    }
}

/// Whether an attempt holds its card alone, as one look sees it: the processes of the attempt's unit, and what the
/// cards' tool says is on each card. A training run's record keeps it (`local_scope/training.rs`): a time counts only
/// on a card held alone.
#[derive(Clone)]
pub struct CardWatch {
    processes: Arc<dyn Fn(Id) -> BTreeSet<u32> + Send + Sync>,
    cards: Arc<dyn Fn() -> Option<Cards> + Send + Sync>,
}

impl CardWatch {
    /// This machine's: the processes in the attempt's slice of its cgroup tree, and its cards' tool, each question
    /// within the default wait of `machine.card_tool_wait_ms`.
    pub fn of_this_machine() -> CardWatch {
        let wait = Duration::from_millis(core_machine::CARD_TOOL_WAIT_DEFAULT_MS as u64);
        CardWatch::reading(
            |key| processes_under(&attempt_slice(Path::new(CGROUPS), &key)),
            move || Cards::asked_of(|| Command::new(CARD_TOOL), wait),
        )
    }

    /// Another answer about an attempt's processes and about the cards: a laboratory's stand-in for the tree and the
    /// tool.
    pub fn reading(
        processes: impl Fn(Id) -> BTreeSet<u32> + Send + Sync + 'static,
        cards: impl Fn() -> Option<Cards> + Send + Sync + 'static,
    ) -> CardWatch {
        CardWatch {
            processes: Arc::new(processes),
            cards: Arc::new(cards),
        }
    }

    /// `Some(true)`: the attempt `key` is on a card and no other process is on a card it is on; `Some(false)`: another
    /// process is; `None`: the attempt has no process, is on no card, or the tool did not answer. Nothing else is
    /// read as alone.
    pub fn alone(&self, key: Id) -> Option<bool> {
        let pids = (self.processes)(key);
        if pids.is_empty() {
            return None;
        }
        let shared = (self.cards)()?.shared_by(&pids)?;
        Some(!shared)
    }
}

/// The slice of the attempt `key` in the cgroup tree `cgroups`.
fn attempt_slice(cgroups: &Path, key: &Id) -> PathBuf {
    cgroups
        .join(JOBS)
        .join(format!("oneiron-job-{}.slice", key.to_hex()))
}

/// The samples of this machine's running attempts since its last report.
pub struct Sampler {
    cgroups: PathBuf,
    cards: Box<dyn Fn() -> Option<Cards> + Send>,
    looked_at: Option<Moment>,
    held: BTreeMap<Id, Sampled>,
}

impl Sampler {
    /// The sampler of this machine, whose Gate is `gate`: its cgroup tree and the tool of its cards.
    pub fn of_this_machine_for(gate: &core_gate::Gate) -> Sampler {
        Sampler::asking(CGROUPS, || Command::new(CARD_TOOL), gate)
    }

    /// A sampler of another tree and another tool. It asks each question within the
    /// `machine.card_tool_wait_ms` that is in force on `gate`'s machine as the sampler is made.
    pub fn asking(
        cgroups: impl Into<PathBuf>,
        tool: impl Fn() -> Command + Send + 'static,
        gate: &core_gate::Gate,
    ) -> Sampler {
        let wait = card_tool_wait_in_force(gate);
        Sampler::reading(cgroups, move || Cards::asked_of(&tool, wait))
    }

    /// A sampler of another tree and another answer about the cards.
    pub fn reading(
        cgroups: impl Into<PathBuf>,
        cards: impl Fn() -> Option<Cards> + Send + 'static,
    ) -> Sampler {
        Sampler {
            cgroups: cgroups.into(),
            cards: Box::new(cards),
            looked_at: None,
            held: BTreeMap::new(),
        }
    }

    /// Looks once at each attempt of `running` when `period_ms` has passed since the look before: the Setting
    /// `gpu.sample.period_ms` as it is in force on this machine. Answers whether it looked.
    pub fn look(&mut self, at: Moment, period_ms: u64, running: &[Id]) -> bool {
        let next = self.looked_at.map(|last| last.0.saturating_add(period_ms));
        if next.is_some_and(|next| at.0 < next) {
            return false;
        }
        self.looked_at = Some(at);
        let cards = if running.is_empty() {
            None
        } else {
            (self.cards)()
        };
        for key in running {
            let slice = attempt_slice(&self.cgroups, key);
            let on_cards = cards
                .as_ref()
                .map(|cards| cards.used_by(&processes_under(&slice)));
            let peaks = Peaks {
                ram_mib: memory_mib(&slice),
                ..on_cards.unwrap_or_default()
            };
            if peaks != Peaks::default() {
                self.hold(Sampled {
                    key: *key,
                    peaks,
                    samples: NonZeroU32::MIN,
                    first: at,
                    last: at,
                });
            }
        }
        true
    }

    fn hold(&mut self, more: Sampled) {
        let both = |held: &Sampled| Sampled {
            key: held.key,
            peaks: held.peaks.or_higher(more.peaks),
            samples: held.samples.saturating_add(more.samples.get()),
            first: held.first.min(more.first),
            last: held.last.max(more.last),
        };
        let held = self.held.get(&more.key).map_or(more, both);
        self.held.insert(held.key, held);
    }

    /// Everything sampled since the last take, for the machine's next report.
    pub fn take(&mut self) -> Vec<Sampled> {
        std::mem::take(&mut self.held).into_values().collect()
    }

    /// What a report that was refused had carried: the next one tells it again, with what was sampled since.
    pub fn give_back(&mut self, untold: Vec<Sampled>) {
        untold.into_iter().for_each(|sampled| self.hold(sampled));
    }
}

/// The most memory the unit held so far, in MiB, and on a kernel that does not keep that, what it holds now.
fn memory_mib(slice: &Path) -> Option<u64> {
    let bytes = |file: &str| -> Option<u64> {
        let text = fs::read_to_string(slice.join(file)).ok()?;
        text.trim().parse().ok()
    };
    let held = bytes("memory.peak").or_else(|| bytes("memory.current"))?;
    Some(held.div_ceil(1 << 20))
}

/// Every process in the unit's cgroup or in one below it: a cgroup lists only its own.
fn processes_under(cgroup: &Path) -> BTreeSet<u32> {
    let listed = fs::read_to_string(cgroup.join("cgroup.procs")).unwrap_or_default();
    let mut pids: BTreeSet<u32> = listed.lines().filter_map(|pid| pid.parse().ok()).collect();
    for below in fs::read_dir(cgroup).into_iter().flatten().flatten() {
        if below.file_type().is_ok_and(|kind| kind.is_dir()) {
            pids.extend(processes_under(&below.path()));
        }
    }
    pids
}

/// What `program` prints, when it ends well and closes its output within `limit` (`None`: no deadline).
/// Nothing past `limit` is waited for here: a thread of its own reads the output, and stays behind alone
/// when another process still holds it open.
pub(super) fn answer_within(
    mut program: Command,
    limit: impl Into<Option<Duration>>,
) -> Option<String> {
    let limit = limit.into();
    let until = limit.map(|d| Instant::now() + d);
    let program = program.stdin(Stdio::null()).stderr(Stdio::null());
    let mut child = program.stdout(Stdio::piped()).spawn().ok()?;
    let mut printed = child.stdout.take()?;
    let (tell, told) = mpsc::channel();
    // A thread that does not start drops `tell`: that is no answer either, and no panic.
    let _ = std::thread::Builder::new().spawn(move || {
        let mut text = String::new();
        let read = printed.read_to_string(&mut text).ok().map(|_| text);
        tell.send(read)
    });
    match until {
        Some(until) => {
            if !ends_well_by(child, until) {
                return None;
            }
            let left = until.saturating_duration_since(Instant::now());
            told.recv_timeout(left).ok().flatten()
        }
        None => {
            if !child.wait().is_ok_and(|status| status.success()) {
                return None;
            }
            told.recv().ok().flatten()
        }
    }
}

/// Whether `child` ends well by `until`. One that does not is killed and handed to a thread of its own that waits for
/// its end: a process that sleeps inside a hung driver ends only when the driver lets it go, killed or not.
fn ends_well_by(mut child: Child, until: Instant) -> bool {
    loop {
        let left = until.saturating_duration_since(Instant::now());
        match child.try_wait() {
            Ok(Some(status)) => return status.success(),
            Ok(None) if !left.is_zero() => std::thread::sleep(left.min(Duration::from_millis(20))),
            _ => {
                let _ = child.kill();
                let _ = std::thread::Builder::new().spawn(move || child.wait());
                return false;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TWO_CARDS: &str = "card-a, 250.5, 61\ncard-b, [N/A], 70\n";

    fn used(processes: &str, pids: &[u32]) -> Peaks {
        Cards::of(TWO_CARDS, processes).used_by(&pids.iter().copied().collect())
    }

    /// What is told of a card is told only when it was read and is the attempt's own.
    #[test]
    fn a_measure_nobody_read_is_none_and_never_zero() {
        let alone = used("card-a, 7, 4000\ncard-a, 8, 96\n", &[7, 8]);
        let whole = Peaks {
            ram_mib: None,
            vram_mib: Some(4_096),
            power_mw: Some(250_500),
            temperature_c: Some(61),
        };
        assert_eq!(alone, whole);
        let shared = used("card-a, 7, 4000\ncard-a, 9, 10\n", &[7]);
        let without_power = Peaks {
            vram_mib: Some(4_000),
            power_mw: None,
            ..whole
        };
        assert_eq!(shared, without_power, "a shared card's power is no one's");
        let unread = used("card-a, 7, [N/A]\ncard-b, 7, 10\n", &[7]);
        let heat_alone = Peaks {
            temperature_c: Some(70),
            ..Peaks::default()
        };
        assert_eq!(unread, heat_alone, "a sum with an unread part is not read");
        assert_eq!(used("card-a, 9, 10\n", &[7]), Peaks::default());
        assert_eq!(used("card-c, 7, 10\n", &[7]).temperature_c, None);
        assert_eq!(used("no table at all", &[7]), Peaks::default());
    }

    /// A program that is not here, that fails and that hangs each give no answer, the last within its limit.
    #[cfg(unix)]
    #[test]
    fn a_tool_that_fails_or_hangs_gives_no_answer() {
        let shell = |script: &str| {
            let mut shell = Command::new("sh");
            shell.args(["-c", script]);
            shell
        };
        let limit = Duration::from_secs(20);
        let told = answer_within(shell("echo told"), limit);
        assert_eq!(told.as_deref(), Some("told\n"));
        assert_eq!(answer_within(shell("echo told; exit 3"), limit), None);
        assert_eq!(
            answer_within(Command::new("no-such-tool-here"), limit),
            None
        );
        let hung = answer_within(shell("exec sleep 600"), Duration::from_millis(50));
        assert_eq!(hung, None);
        assert_eq!(
            answer_within(shell("echo told"), None).as_deref(),
            Some("told\n")
        );
        assert_eq!(
            card_tool_wait_from_value(&core_pack_api::decls::setting::Value::Int(12_000)),
            Some(Duration::from_secs(12))
        );
        assert_eq!(
            card_tool_wait_from_value(&core_pack_api::decls::setting::Value::Int(0)),
            None
        );
        assert_eq!(
            card_tool_wait_from_value(&core_pack_api::decls::setting::Value::Absent),
            None
        );
    }

    /// A tool that runs `script`, which finds the question in `$0`.
    #[cfg(unix)]
    fn tool(script: String) -> impl Fn() -> Command {
        move || {
            let mut shell = Command::new("sh");
            shell.args(["-c", &script]);
            shell
        }
    }

    /// The tool is asked for both of its tables, and what it says within the limit is read.
    #[cfg(unix)]
    #[test]
    fn a_tool_that_answers_in_time_is_read() {
        let (cards, processes) = ("card-a, 250.5, 61", "card-a, 7, 4000");
        let answers = tool(format!(
            "case $0 in --query-gpu=*) echo '{cards}';; *) echo '{processes}';; esac"
        ));
        let told = Cards::asked_of(answers, Duration::from_secs(20));
        assert_eq!(told, Some(Cards::of(cards, processes)));
    }

    /// The Owner's `machine.card_tool_wait_ms` is what a real tool is asked within: slower than the
    /// wait in force it is no answer, the same tool is read once the wait is raised past it, and 0
    /// waits with no deadline.
    #[cfg(unix)]
    #[test]
    fn a_slow_tool_is_waited_for_as_long_as_the_setting_in_force_says() {
        use core_pack_api::decls::setting::{SettingPlace, Value};
        let mut vault = proofs_host::Vault::open(proofs_host::Build::default());
        let machine = SettingPlace::Machine(vault.host().gate().machine());
        let slow = proofs_host::cards::card_tool(Duration::from_millis(500), 7, 4_000);
        let told = Cards::of("card-a, 250.5, 61", "card-a, 7, 4000");
        for (set, wait, read) in [
            (50, Some(Duration::from_millis(50)), None),
            (20_000, Some(Duration::from_secs(20)), Some(&told)),
            (0, None, Some(&told)),
        ] {
            let key = core_machine::KEY_CARD_TOOL_WAIT_MS;
            vault.put_setting_at(key, machine, Value::Int(set));
            let in_force = card_tool_wait_in_force(vault.host().gate());
            assert_eq!(in_force, wait);
            assert_eq!(Cards::asked_of(&slow, in_force).as_ref(), read, "{set} ms");
        }
    }

    /// A child of the tool that holds its output open keeps nobody waiting: not when the tool hangs with it, and not
    /// when the tool ended well and left it behind.
    #[cfg(unix)]
    #[test]
    fn a_child_of_the_tool_that_holds_its_output_is_not_waited_for() {
        for then in ["wait", "echo told"] {
            let holder = tempfile::NamedTempFile::new().unwrap();
            let pid = holder.path().display();
            let holds = tool(format!("sleep 600 & echo $! >'{pid}'; {then}"));
            let (tell, told) = mpsc::channel();
            std::thread::spawn(move || {
                tell.send(Cards::asked_of(holds, Duration::from_millis(50)))
            });
            let answer = told.recv_timeout(Duration::from_secs(1));
            let _ = tool(format!("kill $(cat '{pid}')"))().status();
            assert_eq!(answer, Ok(None), "the tool goes on to `{then}`");
        }
    }
}
