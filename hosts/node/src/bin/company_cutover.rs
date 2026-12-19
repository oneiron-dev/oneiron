//! Offline reconciliation of a quiescent, sanitized copy. The manifests are
//! independent ledger exports, not assertions made by the lead. Only the bytes
//! in the copy can be verified here; the host is never queried or started.

use anyhow::{Result, bail, ensure};
use core_base::hex;
use rustls::crypto::hash::Hash;
use rustls::crypto::ring::cipher_suite::TLS13_AES_128_GCM_SHA256;
use serde::de::{self, DeserializeOwned, IntoDeserializer};
use serde::{Deserialize, Deserializer};
use serde_json::value::RawValue;
use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::fs::{self, File, Metadata};
use std::io::Read;
use std::os::unix::fs::MetadataExt;
use std::path::{Component, Path, PathBuf};
use std::process::ExitCode;

#[derive(Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
struct Manifest {
    company: String,
    #[serde(deserialize_with = "records")]
    items: Vec<Item>,
    #[serde(deserialize_with = "records")]
    artifacts: Vec<Artifact>,
    #[serde(deserialize_with = "records")]
    jobs: Vec<Job>,
}

// Serde would also decode positional arrays as structs. Require named ledger
// fields, without first collapsing duplicate names into a JSON Value.
fn object<T: DeserializeOwned>(text: &str) -> Result<T> {
    ensure!(!text.starts_with('\u{feff}') && text.trim_start().starts_with('{'));
    Ok(serde_json::from_str(text)?)
}

fn records<'de, D: Deserializer<'de>, T: DeserializeOwned>(d: D) -> Result<Vec<T>, D::Error> {
    Vec::<&RawValue>::deserialize(d)?
        .into_iter()
        .map(|row| object(row.get()).map_err(de::Error::custom))
        .collect()
}

#[derive(Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
struct Item {
    turn: String,
    kind: String,
    key: String,
    sha256: String,
    #[serde(deserialize_with = "state")]
    state: State,
    // Missing is not evidence of a checked, empty receipt slot.
    #[serde(deserialize_with = "Deserialize::deserialize")]
    receipt: Option<String>,
}

#[derive(Deserialize, PartialEq)]
#[serde(rename_all = "lowercase")]
enum State {
    Pending,
    Settled,
}

fn state<'de, D: Deserializer<'de>>(d: D) -> Result<State, D::Error> {
    State::deserialize(String::deserialize(d)?.into_deserializer())
}

type Identity = (String, String, String);

impl Item {
    fn identity(&self) -> Identity {
        (self.turn.clone(), self.kind.clone(), self.key.clone())
    }

    fn check(&self, intent: &Intent, jobs: &BTreeMap<&str, &Job>) -> Result<()> {
        ensure!(self.sha256 == intent.sha256);
        match self.state {
            State::Settled => {
                let receipt = self.receipt.as_deref().filter(|text| nonblank(text));
                ensure!(receipt.is_some());
                // A named, settled job cannot disappear from both inventories
                // and leave only the request ledger's half of its receipt.
                if let Some(id) = intent.job.as_deref() {
                    ensure!(jobs.get(id).map(|job| job.receipt.as_str()) == receipt);
                }
            }
            State::Pending => {
                ensure!(self.receipt.is_none());
                ensure!(
                    intent
                        .job
                        .as_deref()
                        .is_none_or(|id| !jobs.contains_key(id))
                );
            }
        }
        Ok(())
    }
}

#[derive(Deserialize, PartialEq, Eq, PartialOrd, Ord)]
#[serde(deny_unknown_fields)]
struct Artifact {
    path: String,
    sha256: String,
}

// Exact nonnegative decimal measurement, avoiding floating-point rounding.
#[derive(PartialEq, Eq)]
struct Charge {
    digits: String,
    exp: i64,
}

impl<'de> Deserialize<'de> for Charge {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let raw = <&RawValue>::deserialize(d)?.get();
        parse_charge(raw).map_err(de::Error::custom)
    }
}

fn parse_charge(raw: &str) -> Result<Charge> {
    let _: serde_json::Number = serde_json::from_str(raw)?;
    ensure!(!raw.starts_with('-'));
    let (mantissa, exp_part) = match raw.find(['e', 'E']) {
        Some(idx) => (&raw[..idx], raw[idx + 1..].parse::<i64>()?),
        None => (raw, 0),
    };
    let (int_part, frac_part) = mantissa.split_once('.').unwrap_or((mantissa, ""));
    let frac_len = i64::try_from(frac_part.len())?;
    let mut exp = exp_part
        .checked_sub(frac_len)
        .ok_or_else(|| anyhow::anyhow!("charge exponent"))?;
    let combined = format!("{int_part}{frac_part}");
    let trimmed = combined.trim_start_matches('0');
    if trimmed.is_empty() {
        return Ok(Charge {
            digits: "0".into(),
            exp: 0,
        });
    }
    let digits = trimmed.trim_end_matches('0');
    let trailing = i64::try_from(trimmed.len() - digits.len())?;
    exp = exp
        .checked_add(trailing)
        .ok_or_else(|| anyhow::anyhow!("charge exponent"))?;
    Ok(Charge {
        digits: digits.to_owned(),
        exp,
    })
}

#[derive(Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
struct Job {
    id: String,
    package: String,
    eval: String,
    bar: String,
    state: String,
    receipt: String,
    charge: Charge,
    outputs: Vec<String>,
}

fn nonblank(text: &str) -> bool {
    !text.trim().is_empty()
}

fn handle(text: &str) -> bool {
    !text.is_empty() && !text.chars().any(|c| c.is_whitespace() || c.is_control())
}

impl Job {
    fn check(&self) -> Result<()> {
        ensure!(handle(&self.id) && nonblank(&self.receipt));
        // The closed states of a task at the host's table (hosts/node/src/hook.rs).
        // Any other state, accepted or running included, is not terminal yet.
        ensure!(matches!(
            self.state.as_str(),
            "done" | "failed" | "cancelled"
        ));
        // These handles may refer to data retained only by the job host.
        // Their values must agree across exports, not name files in the copy.
        for digest in [&self.package, &self.eval, &self.bar]
            .into_iter()
            .chain(&self.outputs)
        {
            ensure!(hex::is_lower_hex(digest, Some(64)));
        }
        ensure!(self.outputs.windows(2).all(|w| w[0] < w[1]));
        Ok(())
    }
}

impl Manifest {
    fn read(path: &Path) -> Result<Self> {
        let mut export: Self = object(&fs::read_to_string(path)?)?;
        export.items.sort_by_key(Item::identity);
        export.artifacts.sort();
        export.jobs.sort_by(|a, b| a.id.cmp(&b.id));
        Ok(export)
    }

    fn verify(&self, other: &Self, mut copy: Snapshot) -> Result<Vec<String>> {
        ensure!(nonblank(&self.company) && self.company == other.company);
        ensure!(!self.artifacts.is_empty() && self.artifacts == copy.artifacts);
        ensure!(other.artifacts == copy.artifacts);
        let jobs = self.job_index()?;
        let after_jobs = other.job_index()?;
        let items = self.item_index()?;
        let after_items = other.item_index()?;
        let mut named = BTreeMap::new();
        for (identity, intent) in &copy.intents {
            let (turn, kind, key) = identity;
            let item = items.get(identity);
            // One host id cannot account for two distinct request bodies.
            let ambiguous = intent.job.as_ref().is_some_and(|id| {
                let first = named.entry(id).or_insert(&intent.sha256);
                *first != &intent.sha256
            });
            if ambiguous
                || item != after_items.get(identity)
                || item.is_none_or(|i| i.check(intent, &jobs).is_err())
            {
                copy.holds.push(format!("HOLD {turn} {kind} {key}"));
            }
        }
        let ids: BTreeSet<_> = jobs.keys().chain(after_jobs.keys()).copied().collect();
        for id in ids {
            ensure!(handle(id));
            let job = jobs.get(id);
            if job != after_jobs.get(id) || job.is_none_or(|j| j.check().is_err()) {
                copy.holds.push(format!("HOLD job {id}"));
            }
        }
        // Unknown rows cannot supply trustworthy handles for the report.
        ensure!(items.keys().all(|id| copy.intents.contains_key(id)));
        ensure!(after_items.keys().all(|id| copy.intents.contains_key(id)));
        Ok(copy.holds)
    }

    fn job_index(&self) -> Result<BTreeMap<&str, &Job>> {
        let index: BTreeMap<_, _> = self.jobs.iter().map(|j| (j.id.as_str(), j)).collect();
        ensure!(index.len() == self.jobs.len());
        Ok(index)
    }

    fn item_index(&self) -> Result<BTreeMap<Identity, &Item>> {
        let index: BTreeMap<_, _> = self.items.iter().map(|i| (i.identity(), i)).collect();
        ensure!(index.len() == self.items.len());
        Ok(index)
    }

    fn report(&self) {
        for item in &self.items {
            let disposition = match item.state {
                State::Pending => "pending: explicit lead reissue",
                State::Settled => "settled",
            };
            println!("{} {} {} {disposition}", item.turn, item.kind, item.key);
        }
        for job in &self.jobs {
            println!("job {} {}", job.id, job.state);
        }
        println!("reconciled");
    }
}

fn sha256() -> &'static dyn Hash {
    TLS13_AES_128_GCM_SHA256
        .tls13()
        .expect("TLS 1.3 suite")
        .common
        .hash_provider
}

// A release can be much larger than the request files.
fn file_digest(path: &Path) -> Result<String> {
    let mut hash = sha256().start();
    let mut file = File::open(path)?;
    let mut buffer = [0; 65536];
    loop {
        let n = file.read(&mut buffer)?;
        if n == 0 {
            return Ok(hex::encode(hash.finish().as_ref()));
        }
        hash.update(&buffer[..n]);
    }
}

// Inspect every component, including those of the operator's three arguments.
// This is for a stationary copy, not a concurrent or writable source tree.
fn checked(path: &Path) -> Result<Metadata> {
    let mut at = PathBuf::new();
    for component in path.components() {
        ensure!(component != Component::ParentDir);
        at.push(component);
        ensure!(!fs::symlink_metadata(&at)?.is_symlink());
    }
    Ok(fs::symlink_metadata(at)?)
}

fn regular(meta: &Metadata) -> bool {
    meta.is_file() && meta.nlink() == 1
}

fn file_id(meta: &Metadata) -> (u64, u64) {
    (meta.dev(), meta.ino())
}

#[derive(PartialEq)]
struct Intent {
    sha256: String,
    job: Option<String>,
}

// Only an explicit JOBS string id can be checked against the host inventory.
// A queue-order entry, non-string field, or answer file is not a job.
fn job_id(kind: &str, item: &RawValue) -> Option<String> {
    if kind != "JOBS" || !item.get().starts_with('{') {
        return None;
    }
    let fields: BTreeMap<String, &RawValue> = serde_json::from_str(item.get()).ok()?;
    let id: String = serde_json::from_str(fields.get("id")?.get()).ok()?;
    handle(&id).then_some(id)
}

#[derive(Default)]
struct Snapshot {
    artifacts: Vec<Artifact>,
    intents: BTreeMap<Identity, Intent>,
    holds: Vec<String>,
}

impl Snapshot {
    fn read(root: &Path, exports: &[(u64, u64)]) -> Result<Self> {
        ensure!(checked(root)?.is_dir());
        let mut copy = Self::default();
        copy.walk(root, root, exports)?;
        copy.artifacts.sort();
        Ok(copy)
    }

    fn walk(&mut self, root: &Path, dir: &Path, exports: &[(u64, u64)]) -> Result<()> {
        let mut entries: Vec<PathBuf> = Vec::new();
        for entry in fs::read_dir(dir)? {
            entries.push(entry?.path());
        }
        entries.sort();
        for path in entries {
            let relative = path
                .strip_prefix(root)?
                .to_str()
                .ok_or_else(|| anyhow::anyhow!("path"))?;
            ensure!(!relative.contains('\\') && !relative.chars().any(char::is_control));
            let meta = fs::symlink_metadata(&path)?;
            if meta.is_dir() {
                if let Some((turn, kind, _)) = request(relative) {
                    self.holds.push(format!("HOLD {turn} {kind}"));
                } else {
                    self.walk(root, &path, exports)?;
                }
            } else if exports.contains(&file_id(&meta)) {
                // The operator's exports aren't old company artifacts, and
                // cannot inventory themselves or double as request files.
                ensure!(request(relative).is_none());
            } else {
                ensure!(regular(&meta));
                self.capture(&path, relative)?;
            }
        }
        Ok(())
    }

    fn capture(&mut self, path: &Path, relative: &str) -> Result<()> {
        let sha256 = if let Some((turn, kind, field)) = request(relative) {
            ensure!(handle(turn));
            let bytes = fs::read(path)?;
            self.capture_request(turn, kind, field, &bytes);
            hex::encode(sha256().hash(&bytes).as_ref())
        } else {
            file_digest(path)?
        };
        self.artifacts.push(Artifact {
            path: relative.to_owned(),
            sha256,
        });
        Ok(())
    }

    fn capture_request(&mut self, turn: &str, kind: &str, field: &str, bytes: &[u8]) {
        let Ok(items) = split_items(bytes, field) else {
            self.holds.push(format!("HOLD {turn} {kind}"));
            return;
        };
        for (pos, item) in items.into_iter().enumerate() {
            let Ok(canon) = canonical_bytes(item) else {
                self.holds.push(format!("HOLD {turn} {kind} item {pos}"));
                continue;
            };
            let digest = hex::encode(sha256().hash(canon.as_bytes()).as_ref());
            let id = (turn.to_owned(), kind.to_owned(), digest[..24].to_owned());
            let intent = Intent {
                sha256: digest,
                job: job_id(kind, item),
            };
            // Inside one file, items with the same key count once, the first one.
            if let Some(old) = self.intents.get(&id) {
                if *old != intent {
                    self.holds.push(format!("HOLD {turn} {kind} item {pos}"));
                }
            } else {
                self.intents.insert(id, intent);
            }
        }
    }
}

fn request(path: &str) -> Option<(&str, &str, &str)> {
    let (turn, file) = path.strip_prefix("turns/")?.split_once('/')?;
    if turn.is_empty() || turn.starts_with('.') {
        return None;
    }
    let kind = file.strip_suffix(".json")?;
    let field = match kind {
        "FETCH" => "fetch",
        "JOBS" => "jobs",
        "QUEUE-ORDER" => "items",
        "PUBLISH" => "publish",
        "PICTURES" => "pictures",
        "SCRATCH-DELETE" => "delete",
        _ => return None,
    };
    Some((turn, kind, field))
}

// RawValue checks the syntax of the *whole* document (including discarded
// members), but leaves numbers and escaped surrogates for the item pass. A
// byte key lets an unpaired surrogate in an object key reach that pass too.
#[derive(Deserialize, Eq, PartialEq, Ord, PartialOrd)]
struct EnvelopeKey<'a>(#[serde(borrow)] Cow<'a, [u8]>);

fn split_items<'a>(bytes: &'a [u8], field: &str) -> Result<Vec<&'a RawValue>> {
    let text = std::str::from_utf8(bytes)?;
    let root: &RawValue = serde_json::from_str(text)?;
    if root.get().starts_with('[') {
        return Ok(serde_json::from_str(root.get())?);
    }
    ensure!(root.get().starts_with('{'));
    let fields: BTreeMap<EnvelopeKey<'_>, &RawValue> = serde_json::from_str(root.get())?;
    let key = EnvelopeKey(Cow::Borrowed(field.as_bytes()));
    match fields.get(&key) {
        Some(list) => Ok(serde_json::from_str(list.get())?),
        None => Ok(vec![root]),
    }
}

// Compact JSON with keys sorted at every depth. Read one level at a time:
// BTreeMap keeps the last value for each decoded key, so only that value
// needs to be representable. Use a work stack rather than a nesting cutoff.
enum Part<'a> {
    Value(&'a RawValue),
    Key(String),
    Mark(char),
}

fn canonical_bytes(item: &RawValue) -> Result<String> {
    let mut out = String::new();
    let mut stack = vec![Part::Value(item)];
    while let Some(part) = stack.pop() {
        match part {
            Part::Value(value) => expand(value.get(), &mut stack, &mut out)?,
            Part::Mark(mark) => out.push(mark),
            Part::Key(name) => {
                out.push_str(&serde_json::to_string(&name)?);
                out.push(':');
            }
        }
    }
    Ok(out)
}

fn expand<'a>(raw: &'a str, stack: &mut Vec<Part<'a>>, out: &mut String) -> Result<()> {
    match raw.as_bytes()[0] {
        b'{' => {
            let fields: BTreeMap<String, &RawValue> = serde_json::from_str(raw)?;
            out.push('{');
            stack.push(Part::Mark('}'));
            for (i, (name, value)) in fields.into_iter().enumerate().rev() {
                stack.push(Part::Value(value));
                stack.push(Part::Key(name));
                if i != 0 {
                    stack.push(Part::Mark(','));
                }
            }
        }
        b'[' => {
            let values: Vec<&RawValue> = serde_json::from_str(raw)?;
            out.push('[');
            stack.push(Part::Mark(']'));
            for (i, value) in values.into_iter().enumerate().rev() {
                stack.push(Part::Value(value));
                if i != 0 {
                    stack.push(Part::Mark(','));
                }
            }
        }
        b'"' => {
            let text: String = serde_json::from_str(raw)?;
            out.push_str(&serde_json::to_string(&text)?);
        }
        b'n' | b'f' | b't' => out.push_str(raw),
        _ if raw.contains(['.', 'e', 'E']) => write_float(raw.parse()?, out)?,
        // JSON integers have no leading zeroes and need no machine-sized parse.
        _ => out.push_str(if raw == "-0" { "0" } else { raw }),
    }
    Ok(())
}

fn write_float(n: f64, out: &mut String) -> Result<()> {
    ensure!(n.is_finite());
    // serde_json supplies shortest round-trip digits, including ties to even.
    // Python uses scientific notation one decade earlier below one, and a
    // signed exponent with at least two digits.
    let shortest = serde_json::to_string(&n.abs())?;
    if n.is_sign_negative() {
        out.push('-');
    }
    if let Some((mantissa, exponent)) = shortest.split_once('e') {
        write!(out, "{mantissa}e{:+03}", exponent.parse::<i32>()?)?;
    } else if let Some(digits) = shortest.strip_prefix("0.0000") {
        out.push_str(&digits[..1]);
        if digits.len() > 1 {
            out.push('.');
            out.push_str(&digits[1..]);
        }
        out.push_str("e-05");
    } else {
        out.push_str(&shortest);
    }
    Ok(())
}

enum Outcome {
    Reconciled(Manifest),
    Hold(Vec<String>),
}

fn reconcile() -> Result<Outcome> {
    let paths: Vec<_> = std::env::args_os().skip(1).map(PathBuf::from).collect();
    let [root, before, after] = paths.as_slice() else {
        bail!("arguments")
    };
    let first = checked(before)?;
    let second = checked(after)?;
    ensure!(regular(&first) && regular(&second));
    let exports = [file_id(&first), file_id(&second)];
    ensure!(exports[0] != exports[1]);
    let copy = Snapshot::read(root, &exports)?;
    if !copy.holds.is_empty() {
        return Ok(Outcome::Hold(copy.holds));
    }
    let export = Manifest::read(before)?;
    let holds = export.verify(&Manifest::read(after)?, copy)?;
    if holds.is_empty() {
        Ok(Outcome::Reconciled(export))
    } else {
        Ok(Outcome::Hold(holds))
    }
}

fn main() -> ExitCode {
    match reconcile() {
        Ok(Outcome::Reconciled(export)) => {
            export.report();
            ExitCode::SUCCESS
        }
        Ok(Outcome::Hold(lines)) => {
            for line in lines {
                println!("{line}");
            }
            println!("HOLD");
            ExitCode::FAILURE
        }
        Err(_) => {
            println!("HOLD");
            ExitCode::FAILURE
        }
    }
}
