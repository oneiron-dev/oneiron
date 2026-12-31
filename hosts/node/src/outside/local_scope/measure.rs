//! This node's own load, read where the kernel keeps it and put into the units the admission
//! check compares: stalled time in thousandths of one, memory in MiB. What the kernel does not
//! say stays unsaid: a part that cannot be read is no reading, never a guess.
//!
//! [`tells`] decides when the vault hears of a reading; the release of a unit never waits for
//! that, it takes a reading of its own.

use super::cards::{Programs, reading};
use core_base::fingerprint::{Id, Purpose};
use core_rows::scope::Moment;
use pack_gpu_jobs::fleet::snapshot::{Capacity, Card, Load};
use pack_gpu_jobs::forms::MachineText;
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::PathBuf;
use std::process::Command;

/// Where this node's load is read: the kernel's files below one folder. Its cards and its tools are asked of their own
/// programs.
#[derive(Clone, Debug)]
pub struct Node {
    root: PathBuf,
    pub(super) programs: Programs,
}

/// What the jobs this node holds have booked, by its own journal.
#[derive(Clone, Debug, Default)]
pub(super) struct Held {
    pub threads: u64,
    pub memory_mib: u64,
    pub disk_mib: u64,
    pub running: Vec<(Id, Option<Moment>)>,
    /// Each card a job has, by its id: the job, and until when at the latest.
    pub cards: BTreeMap<String, (Id, Moment)>,
    /// Total booked on each shared card. A held card with no share is booked whole.
    pub shared_mib: BTreeMap<String, u64>,
    /// The native inference worker has no per-card selector.
    pub cuda: bool,
}

impl Held {
    /// The probe gives the card's identity and capacity, not its duty cycle. Report the
    /// VRAM in use by the journal's leases and its share of that capacity.
    fn card_load(&self, card: &super::cards::Card) -> Card {
        const SLOT: Purpose = Purpose::new("host.local_scope.card");
        let device = card.offered(self.cards.get(&card.id));
        let total = device.memory_mib;
        let leased = match device.held_by {
            _ if self.cuda => total,
            None => 0,
            Some(_) => self.shared_mib.get(&card.id).copied().unwrap_or(total),
        };
        let used_mib = leased.min(total);
        Card {
            slot: Id::of(SLOT, &[card.id.as_bytes()]),
            kind: device.kind,
            vram: Capacity {
                total,
                free: total.saturating_sub(leased),
                leased,
                ceiling: total,
            },
            used_mib,
            use_pct: (u128::from(used_mib) * 100 / u128::from(total.max(1))) as u32,
        }
    }
}

impl Node {
    /// The `/proc` of the kernel this host runs on.
    pub fn proc() -> Self {
        Self::at("/proc")
    }

    /// Files of the same names and the same text below `root`.
    pub fn at(root: impl Into<PathBuf>) -> Self {
        Self {
            root: root.into(),
            programs: Programs::started_by(|name| Command::new(name)),
        }
    }

    /// The same node on a machine whose own programs, the tool of its cards and the tools a request may name, are
    /// started by `start`.
    pub fn with_programs(self, start: impl Fn(&str) -> Command + Send + Sync + 'static) -> Self {
        Self {
            programs: Programs::started_by(start),
            ..self
        }
    }

    /// The version of the kernel.
    pub(super) fn kernel(&self) -> MachineText {
        reading(self.text("sys/kernel/osrelease").as_deref())
    }

    /// One fresh reading. The free memory is what the kernel calls available, with no booking
    /// taken off it; the bookings stand beside it.
    pub(super) fn read(&self, threads: u32, held: &Held) -> Load {
        self.read_with_cards(threads, held, &self.programs.cards())
    }

    pub(super) fn read_with_cards(
        &self,
        threads: u32,
        held: &Held,
        cards: &[super::cards::Card],
    ) -> Load {
        let threads = u64::from(threads);
        let ram = self.ram_mib().map(|(total, free)| Capacity {
            total,
            free,
            leased: held.memory_mib,
            ceiling: total,
        });
        let unheld_mib = ram
            .as_ref()
            .map(|r| r.total.saturating_sub(r.free).saturating_sub(r.leased));
        let cards: Vec<_> = cards.iter().map(|card| held.card_load(card)).collect();
        let strengths: BTreeSet<_> = cards.iter().map(|card| card.kind.clone()).collect();
        Load {
            threads: Some(Capacity {
                total: threads,
                free: threads.saturating_sub(held.threads),
                leased: held.threads,
                ceiling: threads,
            }),
            ram,
            unheld_mib,
            load_milli: self.load_milli(),
            pressure: self.pressure_permille(),
            cards,
            running: held.running.clone(),
            strengths: strengths.into_iter().collect(),
        }
    }

    fn text(&self, name: &str) -> Option<String> {
        fs::read_to_string(self.root.join(name)).ok()
    }

    /// The longest of the three stalled shares over five minutes; none when one is missing.
    fn pressure_permille(&self) -> Option<u32> {
        let shares = ["cpu", "memory", "io"]
            .map(|part| stalled_permille(&self.text(&format!("pressure/{part}"))?));
        shares
            .into_iter()
            .collect::<Option<Vec<u32>>>()?
            .into_iter()
            .max()
    }

    /// Total and available memory, both of one read of `meminfo`.
    fn ram_mib(&self) -> Option<(u64, u64)> {
        let text = self.text("meminfo")?;
        let mib = |field: &str| {
            let line = text.lines().find_map(|line| line.strip_prefix(field))?;
            let mut words = line.split_ascii_whitespace();
            let kib: u64 = words.next()?.parse().ok()?;
            (words.next() == Some("kB")).then_some(kib / 1024)
        };
        Some((mib("MemTotal:")?, mib("MemAvailable:")?))
    }

    /// The load average of the last minute, times a thousand.
    fn load_milli(&self) -> Option<u32> {
        let text = self.text("loadavg")?;
        let (whole, fraction) = decimal(text.split_ascii_whitespace().next()?)?;
        let milli = format!("{fraction:0<3}").get(..3)?.parse::<u32>().ok()?;
        whole.checked_mul(1_000)?.checked_add(milli)
    }
}

/// Snapshot before the compile journal's own leases. A paid slot names a quote,
/// not permission to buy it. Generation is the provider's unit/boot generation.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Supply {
    Home,
    Prepaid,
    Paid(Id),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Footprint {
    /// Includes the jobserver's implicit token, not just its pipe tokens.
    pub tokens: u32,
    pub ram: u64,
    pub disk: u64,
}

impl Footprint {
    pub(crate) fn reserve(&mut self, other: Self) {
        self.tokens = self.tokens.saturating_add(other.tokens);
        self.ram = self.ram.saturating_add(other.ram);
        self.disk = self.disk.saturating_add(other.disk);
    }
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct CapacityReport {
    pub measured: Moment,
    pub peer: Id,
    pub slot: Id,
    pub generation: u64,
    pub supply: Supply,
    pub quota: Footprint,
    pub reserved: Footprint,
    pub load_milli: Option<u32>,
    pub memory_pressure_permille: Option<u32>,
    pub capabilities: Vec<String>,
    pub warm: Option<Id>,
}

impl Node {
    pub fn compile_capacity(
        &self,
        path: &std::path::Path,
        peer: Id,
        slot: Id,
        generation: u64,
        warm: Option<Id>,
    ) -> Option<CapacityReport> {
        use core_gate::types::Clock;
        let measured = crate::outside::SystemClock.now().authority;
        let tokens = std::thread::available_parallelism().ok()?.get() as u32;
        let stats = rustix::fs::statvfs(path).ok()?;
        let disk = (stats.f_bavail as u64).saturating_mul(stats.f_frsize as u64);
        let ram = self.available_ram()?;
        Some(CapacityReport {
            measured,
            peer,
            slot,
            generation,
            supply: Supply::Home,
            quota: Footprint { tokens, ram, disk },
            reserved: Footprint::default(),
            load_milli: self.load_milli(),
            memory_pressure_permille: self
                .text("pressure/memory")
                .as_deref()
                .and_then(stalled_permille),
            capabilities: vec![std::env::consts::ARCH.into(), std::env::consts::OS.into()],
            warm,
        })
    }

    #[cfg(not(target_os = "macos"))]
    fn available_ram(&self) -> Option<u64> {
        let available = self.ram_mib()?.1.checked_mul(1 << 20)?;
        // The kernel may publish host meminfo inside a smaller cgroup.
        let group = self.text("self/cgroup").unwrap_or_default();
        let relative = group.lines().find_map(|l| l.strip_prefix("0::/"));
        let mut free = available;
        if let Some(path) = relative {
            for dir in std::path::Path::new(path).ancestors() {
                let root = std::path::Path::new("/sys/fs/cgroup").join(dir);
                if let Some(limit) = fs::read_to_string(root.join("memory.max"))
                    .ok()
                    .and_then(|s| s.trim().parse::<u64>().ok())
                {
                    let used = fs::read_to_string(root.join("memory.current"))
                        .ok()?
                        .trim()
                        .parse()
                        .ok()?;
                    let stat = fs::read_to_string(root.join("memory.stat")).ok();
                    free = free.min(cgroup_available_ram(limit, used, stat.as_deref()));
                }
            }
        }
        Some(free)
    }

    #[cfg(target_os = "macos")]
    fn available_ram(&self) -> Option<u64> {
        let output = Command::new("/usr/bin/vm_stat").output().ok()?;
        let text = std::str::from_utf8(&output.stdout).ok()?;
        let pages = |key: &str| {
            text.lines()
                .find_map(|l| l.strip_prefix(key))?
                .trim()
                .trim_end_matches('.')
                .parse::<u64>()
                .ok()
        };
        let size = text
            .lines()
            .next()?
            .split("page size of ")
            .nth(1)?
            .split_whitespace()
            .next()?
            .parse()
            .ok()?;
        (pages("Pages free:")? + pages("Pages inactive:")?).checked_mul(size)
    }
}

#[cfg(any(test, not(target_os = "macos")))]
fn cgroup_available_ram(limit: u64, used: u64, stat: Option<&str>) -> u64 {
    let reclaimable = stat.and_then(|text| {
        let mut bytes = 0u64;
        for line in text.lines() {
            let mut fields = line.split_ascii_whitespace();
            if matches!(fields.next(), Some("inactive_file" | "slab_reclaimable")) {
                bytes = bytes.saturating_add(fields.next()?.parse().ok()?);
                if fields.next().is_some() {
                    return None;
                }
            }
        }
        Some(bytes)
    });
    limit.saturating_sub(used.saturating_sub(reclaimable.unwrap_or(0)))
}

/// The `some` line's five-minute share of one pressure file, in thousandths of one.
fn stalled_permille(text: &str) -> Option<u32> {
    let line = text.lines().find_map(|line| line.strip_prefix("some "))?;
    let share = line
        .split_ascii_whitespace()
        .find_map(|word| word.strip_prefix("avg300="))?;
    permille_up(share)
}

/// A percentage such as `16.73` in thousandths of one, rounded up; none above the whole.
fn permille_up(percent: &str) -> Option<u32> {
    let (whole, fraction) = decimal(percent)?;
    let mut digits = fraction.bytes().map(|digit| u32::from(digit - b'0'));
    let tenths = digits.next().unwrap_or(0);
    let finer = digits.any(|digit| digit != 0);
    let permille = whole
        .checked_mul(10)?
        .checked_add(tenths + u32::from(finer))?;
    (permille <= 1_000).then_some(permille)
}

/// The whole part and the decimals of an unsigned decimal number, nothing else.
fn decimal(text: &str) -> Option<(u32, &str)> {
    let (whole, fraction) = text.split_once('.').unwrap_or((text, ""));
    let plain = |part: &str| part.bytes().all(|byte| byte.is_ascii_digit());
    if whole.is_empty() || !plain(whole) || !plain(fraction) {
        return None;
    }
    Some((whole.parse().ok()?, fraction))
}

/// How long one report stands at least before a due observation asks for the next, so that a job
/// that is due and does not run here draws no stream of reports.
const GAP_MS: u64 = 10_000;
/// How often a copy reports that never runs the observation job itself.
const ALONE_EVERY_MS: u64 = 30_000;

/// One tick, as the reports see it.
#[derive(Clone, Copy, Debug)]
pub(super) struct Tick {
    pub now: Moment,
    /// Whether the pack's observation job runs in this tick; `None`: never on this copy.
    pub observed: Option<bool>,
    /// Whether a loop of the pack runs in this tick; it runs before the observation.
    pub loops: bool,
    /// Whether this tick's reading closes the machine.
    pub shut: bool,
    pub stale_after_ms: u64,
}

/// Whether the vault is told of this tick's reading, after the `last` one told (when it was, and
/// whether it closed the machine).
///
/// A reading that closes the machine is told at once: it stops new work before it is published.
/// An open one holds all work back until the observation job publishes it, and the loops of one
/// tick run before that job. So it is told only when that job runs in this same tick; and while
/// the loops share the job's ticks, as they do by default, only once the last one nears its end,
/// so that the loops always have a tick between two reports in which a published reading stands.
pub(super) fn tells(last: Option<(Moment, bool)>, tick: Tick) -> bool {
    let Some((at, was_shut)) = last else {
        return tick.shut || tick.observed.unwrap_or(true);
    };
    let age = tick.now.0.saturating_sub(at.0);
    if tick.shut && !was_shut {
        return true;
    }
    match tick.observed {
        None => age >= ALONE_EVERY_MS,
        Some(runs) => {
            let ending = age >= tick.stale_after_ms / 4 * 3;
            runs && age >= GAP_MS && (was_shut || !tick.loops || ending)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    #[test]
    fn p30_cgroup_available_ram_subtracts_reclaimable_page_cache() {
        use crate::outside::process::tests::capacity;
        use crate::pool::booking::{Compile, Decision, Policy, QUEUED, StartKind, place_compile};

        let available = |stat| cgroup_available_ram(4 << 30, (4 << 30) - 1, stat);
        let cache = available(Some("inactive_file 1073741824\nslab_reclaimable 536870912"));
        let anon = available(Some("anon 4294967295\ninactive_file 0\nslab_reclaimable 0"));
        assert_eq!(cache, (3 << 29) + 1);
        assert_eq!(anon, 1);
        assert_eq!(available(None), anon);
        assert_eq!(
            available(Some("inactive_file 100\nslab_reclaimable bad")),
            anon
        );
        assert_eq!(available(Some("inactive_file 4294967296")), 4 << 30);

        let mut job = Compile::local(StartKind::Pack, "cargo build", std::iter::empty()).unwrap();
        job.need.ram = 1 << 29;
        let admit = |ram| {
            let mut report = capacity(Supply::Home);
            report.quota.ram = ram;
            let decision = Decision {
                limits: Policy::default(),
                concurrency: report.quota.tokens,
                prefer: None,
            };
            place_compile(&job, decision, report.measured, vec![report], |_| false)
        };
        assert!(admit(cache).is_ok());
        assert_eq!(admit(anon).unwrap_err().word, QUEUED);
    }

    fn node(files: &[(&str, &str)]) -> (tempfile::TempDir, Node) {
        let dir = tempfile::tempdir().expect("a folder");
        fs::create_dir(dir.path().join("pressure")).expect("the pressure folder");
        for (name, text) in files {
            fs::write(dir.path().join(name), text).expect("a kernel file");
        }
        let node = Node::at(dir.path());
        (dir, node)
    }

    fn stalled(avg300: &str) -> String {
        format!(
            "some avg10=99.00 avg60=98.00 avg300={avg300} total=5\n\
             full avg10=97.00 avg60=96.00 avg300=95.00 total=4\n"
        )
    }

    #[test]
    fn local_scope_measure_read_populates_unheld_mib_cards_and_strengths() {
        use core_base::register::Name;
        use proofs_host::cards::{CARDS, two_cards};
        use proofs_host::seats::id;

        let mem = "MemTotal: 8388608 kB\nMemAvailable: 5242880 kB\n";
        let (dir, node) = node(&[("meminfo", mem)]);
        let node = node.with_programs(two_cards());
        let mut held = Held {
            memory_mib: 1024,
            cards: BTreeMap::from([(CARDS[1].into(), (id("running"), Moment(1000)))]),
            ..Held::default()
        };
        let load = node.read(8, &held);
        assert_eq!(load.unheld_mib, Some(2048));
        assert_eq!(load.strengths, [Name::new("gpu")]);
        let [free, busy] = load.cards.as_slice() else {
            panic!("both probed cards must be reported");
        };
        assert_ne!(free.slot, busy.slot);
        assert_eq!((free.vram.total, free.vram.free), (24_564, 24_564));
        assert_eq!((busy.vram.leased, busy.vram.free), (24_564, 0));
        assert_eq!((busy.used_mib, busy.use_pct), (24_564, 100));

        held.memory_mib = 4096;
        held.shared_mib.insert(CARDS[1].into(), 12_282);
        let shared = node.read(8, &held);
        assert_eq!(shared.unheld_mib, Some(0));
        let card = &shared.cards[1];
        assert_eq!(card.slot, busy.slot);
        assert_eq!((card.vram.free, card.use_pct), (12_282, 50));
        fs::remove_file(dir.path().join("meminfo")).unwrap();
        assert_eq!(node.read(8, &held).unheld_mib, None);
    }

    #[test]
    fn the_worst_share_counts_and_a_missing_one_is_no_reading() {
        let (cpu, memory, io) = (stalled("4.01"), stalled("0.00"), stalled("16.73"));
        let files = [
            ("pressure/cpu", cpu.as_str()),
            ("pressure/memory", memory.as_str()),
            ("pressure/io", io.as_str()),
            (
                "meminfo",
                "MemTotal:       131989244 kB\nMemFree:  1 kB\nMemAvailable:   116645408 kB\n",
            ),
            ("loadavg", "26.5 26.95 28.63 3/912 77\n"),
        ];
        let held = Held {
            threads: 3,
            memory_mib: 512,
            ..Held::default()
        };
        let (dir, node) = node(&files);
        let load = node.read(8, &held);
        assert_eq!(load.pressure, Some(168));
        assert_eq!(load.load_milli, Some(26_500));
        let ram = load.ram.expect("both memory lines");
        assert_eq!((ram.total, ram.free), (128_895, 113_911));
        assert_eq!((ram.leased, ram.ceiling), (512, 128_895));
        let threads = load.threads.expect("the threads");
        assert_eq!((threads.total, threads.free, threads.leased), (8, 5, 3));

        for lost in ["pressure/cpu", "pressure/memory", "pressure/io"] {
            let kept = fs::read(dir.path().join(lost)).expect("the file");
            fs::remove_file(dir.path().join(lost)).expect("the file");
            assert_eq!(node.read(8, &held).pressure, None, "{lost}");
            fs::write(dir.path().join(lost), kept).expect("the file");
        }
        let half = "MemTotal: 131989244 kB\n";
        fs::write(dir.path().join("meminfo"), half).expect("meminfo");
        assert!(node.read(8, &held).ram.is_none());
        let units = "MemTotal: 131989244 MB\nMemAvailable: 116645408 MB\n";
        fs::write(dir.path().join("meminfo"), units).expect("meminfo");
        assert!(
            node.read(8, &held).ram.is_none(),
            "another unit is no reading"
        );
    }

    #[test]
    fn what_is_no_share_is_no_reading() {
        for text in [
            "",
            ".5",
            "-1.00",
            "1e2",
            "100.01",
            "12,5",
            "4294967296",
            "1.2.3",
        ] {
            assert_eq!(permille_up(text), None, "{text}");
        }
        assert_eq!(stalled_permille("full avg300=1.00\n"), None);
        assert_eq!(stalled_permille("some avg10=1.00\n"), None);
    }

    proptest! {
        /// Never below the true share, less than one thousandth above it.
        #[test]
        fn a_share_is_rounded_up(hundredths in 0_u32..=10_000) {
            let text = format!("{}.{:02}", hundredths / 100, hundredths % 100);
            let permille = permille_up(&text).expect("a share of the whole");
            prop_assert!(permille * 10 >= hundredths && permille * 10 < hundredths + 10);
        }

        /// The pack's rule, in small: work passes a tick when the newest report is the published
        /// one and still fresh. With the loops on the observation's own ticks or between them, no
        /// two loop ticks in a row are held once a reading was published.
        #[test]
        fn reports_never_hold_two_loop_ticks_in_a_row(
            loop_s in prop_oneof![Just(5_u64), Just(10), Just(15), Just(30)],
            shift_s in 0_u64..30,
            late in prop::collection::vec(0_u64..900, 240),
        ) {
            const STALE: u64 = 60_000;
            let (mut told, mut published): (Option<u64>, Option<u64>) = (None, None);
            let mut held = 0;
            for (second, late) in (0_u64..).zip(late) {
                let now = 1_000_000 + second * 1_000 + late;
                let observed = second % 30 == 0;
                let loops = second % loop_s == shift_s % loop_s;
                let tick = Tick {
                    now: Moment(now),
                    observed: Some(observed),
                    loops,
                    shut: false,
                    stale_after_ms: STALE,
                };
                if tells(told.map(|at| (Moment(at), false)), tick) {
                    told = Some(now);
                }
                if loops && published.is_some() {
                    let open = told == published && published.is_some_and(|at| now - at <= STALE);
                    held = if open { 0 } else { held + 1 };
                    prop_assert!(held < 2, "second {second}");
                }
                if observed {
                    published = told;
                }
            }
            prop_assert!(published.is_some());
        }
    }

    #[test]
    fn a_closing_reading_is_told_once_and_at_once() {
        let tick = |now, shut, observed| Tick {
            now: Moment(now),
            observed: Some(observed),
            loops: true,
            shut,
            stale_after_ms: 60_000,
        };
        assert!(tells(
            Some((Moment(5_000), false)),
            tick(5_001, true, false)
        ));
        assert!(!tells(
            Some((Moment(5_001), true)),
            tick(26_000, true, false)
        ));
        assert!(!tells(
            Some((Moment(5_001), true)),
            tick(26_000, false, false)
        ));
        assert!(tells(
            Some((Moment(5_001), true)),
            tick(26_000, false, true)
        ));
        assert!(!tells(None, tick(1, false, false)) && tells(None, tick(1, true, false)));
    }
}
