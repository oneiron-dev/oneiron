//! `host-job-unit-qualify`: the opt-in qualification of the job unit on an authorised disposable
//! Linux host. README.md beside this crate says the prerequisites, the invocation, the evidence
//! and the cleanup.
//!
//! It launches the pinned fixture entry (no arguments, no inputs, CPU only) under a fresh key
//! through [`Linux`] while two throwaway engine processes of its own run, stops those two and
//! nothing else, keeps no timer on the job, then reopens the journal, collects the end from the
//! host and reopens once more to count the ends. Exit 0 with one JSON object on stdout only for a
//! complete conforming observation; 1 for an observed mismatch; 2 for usage, a missing opt-in,
//! prerequisites, tooling or an incomplete observation. A failure leaves stdout empty and says
//! why on stderr.

use core_pack_api::base::{Id, Purpose, hex};
use core_pack_api::{ContentHash, rows::scope::Moment};
use host_job_unit::{Bounds, Cause, End, Error, JobControl, Linux, Plan, Request};
use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::{ErrorKind, Read};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitCode, Stdio};
use std::str::FromStr;
use std::thread::sleep;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const KEY: Purpose = Purpose::new("host.job.unit.qualify");
const FLAGS: [&str; 11] = [
    "--journal",
    "--mirror",
    "--entry",
    "--pin",
    "--scratch",
    "--account",
    "--maximum-ms",
    "--grace-ms",
    "--memory-bytes",
    "--tasks",
    "--disk-bytes",
];
const POLL: Duration = Duration::from_millis(50);
/// How long past the deadline an end may take to be observed before the run is incomplete.
const SETTLE_MS: u64 = 10_000;

enum Failure {
    /// Exit 1: the host was observed doing something else than the bound says.
    Mismatch(String),
    /// Exit 2: usage, opt-in, prerequisites, tooling or an incomplete observation.
    Setup(String),
}

/// What the run saw besides the end.
struct Facts {
    engines_gone: bool,
    tree_empty: bool,
    ends: u64,
    cutoff_ms: Option<u64>,
}

fn main() -> ExitCode {
    let args: Result<Vec<String>, _> = std::env::args_os()
        .skip(1)
        .map(|a| a.into_string())
        .collect();
    let outcome = args
        .map_err(|_| Failure::Setup(usage()))
        .and_then(|args| qualify(&args));
    match outcome {
        Ok(line) => {
            print!("{line}");
            ExitCode::SUCCESS
        }
        Err(Failure::Mismatch(why)) => {
            eprintln!("host-job-unit-qualify: mismatch: {why}");
            ExitCode::from(1)
        }
        Err(Failure::Setup(why)) => {
            eprintln!("host-job-unit-qualify: {why}");
            ExitCode::from(2)
        }
    }
}

fn usage() -> String {
    let flags = FLAGS.map(|flag| format!("{flag} V")).join(" ");
    format!("usage: host-job-unit-qualify qualify --disposable {flags}")
}

fn setup(what: &str, error: Error) -> Failure {
    Failure::Setup(format!("{what}: {error:?}"))
}

fn qualify(args: &[String]) -> Result<String, Failure> {
    let (journal, mut request) = parse(args).map_err(Failure::Setup)?;
    prerequisites()?;
    request.key = fresh_key()?;
    let control = JobControl::open(&journal).map_err(|e| setup("journal", e))?;
    control
        .plan(&request, now()?)
        .map_err(|e| setup("plan", e))?;
    let mut engines = [engine(&request)?, engine(&request)?];
    let launched = control.launch(&request, now()?, &Linux::new());
    let engines_gone = stop(&mut engines);
    let plan = launched.map_err(|e| setup("launch", e))?;
    drop(control);
    let end = wait_end(&journal, &plan)?;
    let reopened = JobControl::open(&journal).and_then(|control| control.end(plan.request.key));
    let reopened = reopened.map_err(|e| setup("reopen", e))?;
    let facts = Facts {
        engines_gone,
        tree_empty: tree_empty(&plan)?,
        ends: u64::from(reopened.as_ref() == Some(&end)),
        cutoff_ms: cutoff_mark(&journal, &plan),
    };
    conform(&plan, &end, &facts)?;
    Ok(json(&plan, &end, &facts))
}

/// The journal and the request of the command line: every flag once, nothing else.
fn parse(args: &[String]) -> Result<(PathBuf, Request), String> {
    let Some((verb, rest)) = args.split_first().filter(|(verb, _)| *verb == "qualify") else {
        return Err(usage());
    };
    let mut values = BTreeMap::new();
    let mut disposable = false;
    let mut rest = rest.iter();
    while let Some(flag) = rest.next() {
        if flag == "--disposable" && !disposable {
            disposable = true;
            continue;
        }
        let known = FLAGS.contains(&flag.as_str());
        let value = rest.next().filter(|_| known).ok_or_else(usage)?;
        if values.insert(flag.as_str(), value.as_str()).is_some() {
            return Err(usage());
        }
    }
    if !disposable {
        return Err(format!(
            "{verb}: refused without --disposable, the opt-in of an authorised disposable host"
        ));
    }
    if values.len() != FLAGS.len() {
        return Err(usage());
    }
    request_of(&values).ok_or_else(usage)
}

fn request_of(values: &BTreeMap<&str, &str>) -> Option<(PathBuf, Request)> {
    let get = |flag: &str| values.get(flag).copied();
    let bounds = Bounds {
        memory_bytes: decimal(get("--memory-bytes")?)?,
        tasks: decimal(get("--tasks")?)?,
        disk_bytes: decimal(get("--disk-bytes")?)?,
        device: None,
        maximum_ms: decimal(get("--maximum-ms")?)?,
        grace_ms: decimal(get("--grace-ms")?)?,
    };
    let request = Request {
        key: Id::of(KEY, &[]),
        mirror: PathBuf::from(get("--mirror")?),
        entry: PathBuf::from(get("--entry")?),
        pin: hex::decode::<32>(get("--pin")?).map(ContentHash)?,
        args: Vec::new(),
        inputs: Vec::new(),
        scratch: PathBuf::from(get("--scratch")?),
        outputs: Vec::new(),
        account: get("--account")?.to_string(),
        bounds,
    };
    Some((PathBuf::from(get("--journal")?), request))
}

/// A decimal unsigned number: digits alone.
fn decimal<T: FromStr>(text: &str) -> Option<T> {
    let digits = !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit());
    digits.then(|| text.parse().ok()).flatten()
}

fn prerequisites() -> Result<(), Failure> {
    if !cfg!(target_os = "linux") {
        return Err(Failure::Setup("prerequisite: a Linux host".to_string()));
    }
    for tool in [
        "systemd-run",
        "systemctl",
        "busctl",
        "getent",
        "stat",
        "sleep",
    ] {
        let mut probe = Command::new(tool);
        probe
            .arg("--version")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        if !probe.status().is_ok_and(|status| status.success()) {
            return Err(Failure::Setup(format!("prerequisite missing: {tool}")));
        }
    }
    if !Path::new("/sys/fs/cgroup/cgroup.controllers").is_file() {
        return Err(Failure::Setup(
            "prerequisite missing: the unified cgroup hierarchy".into(),
        ));
    }
    Ok(())
}

/// A key no run had before: 32 bytes of the kernel's random numbers.
fn fresh_key() -> Result<Id, Failure> {
    let mut bytes = [0u8; 32];
    let read = File::open("/dev/urandom").and_then(|mut random| random.read_exact(&mut bytes));
    read.map_err(|e| Failure::Setup(format!("fresh key: {e}")))?;
    Ok(Id::of(KEY, &[&bytes]))
}

fn now_ms() -> Result<u64, Failure> {
    let since = SystemTime::now().duration_since(UNIX_EPOCH);
    let ms = since
        .ok()
        .and_then(|since| u64::try_from(since.as_millis()).ok());
    ms.ok_or_else(|| Failure::Setup("the clock is before 1970".to_string()))
}

fn now() -> Result<Moment, Failure> {
    now_ms().map(Moment)
}

/// A throwaway engine process: it outlives the job unless it is stopped.
fn engine(request: &Request) -> Result<Child, Failure> {
    let seconds = request.bounds.maximum_ms / 1000 + 60;
    let mut command = Command::new("sleep");
    command
        .arg(seconds.to_string())
        .stdin(Stdio::null())
        .stdout(Stdio::null());
    command
        .spawn()
        .map_err(|e| Failure::Setup(format!("engine fixture: {e}")))
}

/// Stops both engine fixtures and nothing else; true when both are gone.
fn stop(engines: &mut [Child; 2]) -> bool {
    engines.iter_mut().fold(true, |all, engine| {
        let pid = engine.id();
        let killed = engine.kill().is_ok() && engine.wait().is_ok();
        killed && !Path::new(&format!("/proc/{pid}")).exists() && all
    })
}

/// The end, collected from the host by a journal reopened after both engines are gone.
fn wait_end(journal: &Path, plan: &Plan) -> Result<End, Failure> {
    let control = JobControl::open(journal).map_err(|e| setup("reopen", e))?;
    let give_up = plan.deadline.0.saturating_add(SETTLE_MS);
    loop {
        match control.collect(plan.request.key, &Linux::new()) {
            Ok(Some(end)) => return Ok(end),
            Err(Error::Late) => {
                return Err(Failure::Mismatch(
                    "the unit was empty only after its deadline".into(),
                ));
            }
            Ok(None) | Err(Error::Unknown) if now_ms()? <= give_up => sleep(POLL),
            Ok(None) | Err(Error::Unknown) => {
                return Err(Failure::Setup(
                    "incomplete observation: no end by the deadline".into(),
                ));
            }
            Err(error) => return Err(setup("collect", error)),
        }
    }
}

/// Whether the slice of the unit holds no process, read from the kernel apart from `collect`.
fn tree_empty(plan: &Plan) -> Result<bool, Failure> {
    let slice = format!("{}.slice", plan.unit);
    let mut show = Command::new("systemctl");
    show.args(["show", &slice, "--property=ControlGroup", "--value"])
        .stdin(Stdio::null());
    let out = show
        .output()
        .map_err(|e| Failure::Setup(format!("systemctl show: {e}")))?;
    let group = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if !out.status.success() {
        return Err(Failure::Setup(
            "systemctl show of the slice failed".to_string(),
        ));
    }
    if group.is_empty() {
        return Ok(true);
    }
    match fs::read_to_string(format!("/sys/fs/cgroup{group}/cgroup.events")) {
        Ok(events) => Ok(events.lines().any(|line| line == "populated 0")),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(true),
        Err(e) => Err(Failure::Setup(format!("cgroup.events of {group}: {e}"))),
    }
}

/// The moment the host's cutoff fired, as its script noted it in the journal.
fn cutoff_mark(journal: &Path, plan: &Plan) -> Option<u64> {
    let text = fs::read_to_string(journal.join(format!("{}.cutoff", plan.unit))).ok()?;
    text.lines().next()?.trim().parse().ok()
}

fn conform(plan: &Plan, end: &End, facts: &Facts) -> Result<(), Failure> {
    let (start, term, deadline) = (plan.start.0, plan.term.0, plan.deadline.0);
    let fired = facts
        .cutoff_ms
        .is_some_and(|ms| (start..=term).contains(&ms));
    let checks = [
        (
            end.cause == Cause::Cutoff,
            "the cause of the end is not the cutoff",
        ),
        (
            end.start == plan.start,
            "the end's start is not the launch moment",
        ),
        (
            fired,
            "the cutoff did not fire between the start and the term",
        ),
        (
            (term..=deadline).contains(&end.empty.0),
            "the unit was not empty by its bound",
        ),
        (facts.engines_gone, "an engine fixture was still there"),
        (facts.tree_empty, "the unit's tree was not empty"),
        (facts.ends == 1, "not exactly one end after the reopen"),
    ];
    match checks.into_iter().find(|(held, _)| !held) {
        Some((_, why)) => Err(Failure::Mismatch(why.to_string())),
        None => Ok(()),
    }
}

/// The one JSON object of a conforming run, with its line feed.
fn json(plan: &Plan, end: &End, facts: &Facts) -> String {
    let quoted = |text: String| format!("\"{text}\"");
    let fields = [
        ("key", quoted(end.key.to_hex())),
        ("release", quoted(end.release.to_hex())),
        ("unit", quoted(end.unit.clone())),
        ("start_ms", plan.start.0.to_string()),
        ("term_ms", plan.term.0.to_string()),
        ("deadline_ms", plan.deadline.0.to_string()),
        ("empty_ms", end.empty.0.to_string()),
        ("ends_after_reopen", facts.ends.to_string()),
        ("cause", quoted("cutoff".to_string())),
        ("both_engines_gone", facts.engines_gone.to_string()),
        ("tree_empty", facts.tree_empty.to_string()),
    ];
    let body: Vec<String> = fields
        .iter()
        .map(|(name, value)| format!("\"{name}\":{value}"))
        .collect();
    format!("{{{}}}\n", body.join(","))
}
