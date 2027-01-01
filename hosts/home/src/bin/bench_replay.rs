//! `bench_replay <run.json> <fixture.json> <packs.jsonl>` loads a `oneiron-eval.contract.v1`
//! fixture through the Owner's door (`ONEIRON_DOOR`) into an empty vault. Each line holds the rows
//! served by `recall.ask` for one query in run order. The bench judges them separately.
//!
//! `--queries-only` reuses an earlier load. `--fixed-timing` records zero elapsed
//! time so identical answers produce identical files.
//!
//! Replay indexes the original words. It leaves occurrence times and both session
//! and query vectors in the fixture, counts the omitted vectors, and lets the vault
//! assign type numbers and learning times.
//!
//! Exit codes are 0 on success (JSON summary), 1 on failure (reason on stderr),
//! and 2 for bad usage.

use core_gate::core_body::part_a::memory::{PUT_RECORD, PutRecordInput};
use core_pack_api::base::Id;
use core_pack_api::base::fingerprint::Purpose;
use core_pack_api::base::register::Name;
use core_pack_api::rows::memory::Source;
use core_pack_api::rows::scope::{Place, level};
use core_pack_api::rows::store::RowKey;
use host_node::door;
use pack_recall_ranking::forms::{AskArgs, Clock, Mark, Reply, TimeWindow};
use pack_recall_ranking::verbs::ASK;
use serde::de::{DeserializeOwned, IgnoredAny};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Instant;

const USAGE: &str = "usage: ONEIRON_DOOR=<keys>/door bench_replay <run.json> <fixture.json> \
    <packs.jsonl> [--queries-only] [--fixed-timing]";

const SCHEMA_VERSION: u32 = 3;
const RECORD: Name = Name::new("memory.record");
const WORLD: Purpose = Purpose::new("host.bench_replay.world");
/// A fresh vault already contains its first person and root project.
const MADE_WITH: [Name; 2] = [Name::new("people.person"), Name::new("project.project")];

fn main() -> ExitCode {
    let (mut files, mut write, mut timing) = (Vec::new(), true, Timing::Measured);
    for arg in std::env::args_os().skip(1) {
        match arg.to_str() {
            Some("--queries-only") => write = false,
            Some("--fixed-timing") => timing = Timing::Fixed,
            Some(flag) if flag.starts_with("--") => return bad_usage(),
            _ => files.push(PathBuf::from(arg)),
        }
    }
    let (Some(door), [run, fixture, packs]) = (door::found_door(), files.as_slice()) else {
        return bad_usage();
    };
    match replay(door, run, fixture, packs, write, timing) {
        Ok(done) => {
            println!("{done}");
            ExitCode::SUCCESS
        }
        Err(why) => {
            eprintln!("bench_replay: {why}");
            ExitCode::from(1)
        }
    }
}

fn bad_usage() -> ExitCode {
    eprintln!("{USAGE}");
    ExitCode::from(2)
}

fn replay(
    door: PathBuf,
    run: &Path,
    fixture: &Path,
    packs: &Path,
    write: bool,
    timing: Timing,
) -> Result<Value, String> {
    let replay = Replay::read(run, fixture)?;
    let vault = Vault::at(door, &replay.run)?;
    if write {
        vault.write(&replay.sessions)?;
    }
    // A failed query must leave any existing packs file intact.
    let queries = replay.cases.len();
    let mut lines = Vec::new();
    for case in replay.cases {
        let line = vault.ask(case, timing)?;
        serde_json::to_writer(&mut lines, &line).expect("plain data");
        lines.push(b'\n');
    }
    fs::write(packs, lines).map_err(|e| format!("{}: {e}", packs.display()))?;
    Ok(json!({
        "run": replay.run,
        "sessions": if write { replay.sessions.len() } else { 0 },
        "queries": queries,
        "vectors_left_out": replay.vectors,
    }))
}

/// The run file, as far as a client needs it: its arms, competitors and report are the judge's.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RunFile {
    schema_version: u32,
    run_id: String,
    dataset: Dataset,
    /// The cases asked, in this order.
    case_ids: Vec<String>,
}

/// Where a run's sessions and cases come from. Another kind than a fixture is refused as unknown.
#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
enum Dataset {
    Fixture {
        #[serde(rename = "fixtureId")]
        fixture_id: String,
    },
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct FixtureFile {
    schema_version: u32,
    fixture_id: String,
    records: Vec<Session>,
    cases: Vec<Case>,
}

#[derive(Deserialize)]
struct Session {
    id: String,
    fields: BTreeMap<String, String>,
    text: Vec<Words>,
    embedding: Option<IgnoredAny>,
}

#[derive(Deserialize)]
struct Words {
    field: String,
}

impl Session {
    // The fixture's `value` holds the old index's tokens. Reindex the original fields in order.
    fn into_record(mut self) -> Result<PutRecordInput, String> {
        let mut words = Vec::with_capacity(self.text.len());
        for Words { field } in &self.text {
            let missing = || format!("the session {:?} has no field {field:?}", self.id);
            words.push(self.fields.remove(field).ok_or_else(missing)?);
        }
        Ok(PutRecordInput {
            kind: RECORD,
            text: words.join("\n"),
            fields: self.fields,
            source: Source::Imported,
            level: level::PRIVATE,
            written_from: Vec::new(),
            origin: self.id.into_bytes(),
            occurred: None,
        })
    }
}

#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Case {
    case_id: String,
    query: String,
    limit: u32,
    token_budget: u64,
    query_embedding: Option<IgnoredAny>,
}

/// What is replayed, read and checked before the door is asked anything.
struct Replay {
    run: String,
    sessions: Vec<PutRecordInput>,
    cases: Vec<Case>,
    vectors: usize,
}

impl Replay {
    fn read(run: &Path, fixture: &Path) -> Result<Replay, String> {
        let run: RunFile = read(run)?;
        let fixture: FixtureFile = read(fixture)?;
        if [run.schema_version, fixture.schema_version] != [SCHEMA_VERSION; 2] {
            return Err(format!(
                "both files must be of schemaVersion {SCHEMA_VERSION}"
            ));
        }
        let Dataset::Fixture { fixture_id } = run.dataset;
        if fixture_id != fixture.fixture_id {
            let other = fixture.fixture_id;
            return Err(format!(
                "the run names the fixture {fixture_id:?}, not {other:?}"
            ));
        }
        // A duplicate fixture ID selects its first entry. Runs can repeat a query.
        let mut by_id = BTreeMap::new();
        for case in &fixture.cases {
            by_id.entry(case.case_id.as_str()).or_insert(case);
        }
        let mut cases = Vec::with_capacity(run.case_ids.len());
        for id in run.case_ids {
            let Some(&case) = by_id.get(id.as_str()) else {
                return Err(format!("the fixture has no case {id:?}"));
            };
            cases.push(case.clone());
        }
        let of_sessions = fixture
            .records
            .iter()
            .filter(|s| s.embedding.is_some())
            .count();
        let sessions = fixture
            .records
            .into_iter()
            .map(Session::into_record)
            .collect::<Result<_, _>>()?;
        let of_queries = cases
            .iter()
            .filter(|case| case.query_embedding.is_some())
            .count();
        Ok(Replay {
            run: run.run_id,
            sessions,
            cases,
            vectors: of_sessions + of_queries,
        })
    }
}

fn read<T: DeserializeOwned>(file: &Path) -> Result<T, String> {
    let bytes = fs::read(file).map_err(|e| format!("{}: {e}", file.display()))?;
    serde_json::from_slice(&bytes).map_err(|e| format!("{}: {e}", file.display()))
}

#[derive(Serialize)]
struct PackLine {
    query_id: String,
    mark: Mark,
    served: Vec<ServedRow>,
    elapsed_ms: f64,
    timing: Timing,
}

/// A served row as the door gives it, without its score, which moves with the vault's clock.
#[derive(Serialize)]
struct ServedRow {
    key: RowKey,
    version: Id,
    text: String,
}

/// What a line's `elapsed_ms` is, told on the line: a fixed time never passes for a measured one.
#[derive(Clone, Copy, Serialize)]
#[serde(rename_all = "lowercase")]
enum Timing {
    /// From the question sent to its answer read, by this machine's steady clock.
    Measured,
    /// Always 0.
    Fixed,
}

struct Vault {
    door: PathBuf,
    place: Place,
}

impl Vault {
    /// The world is made from the run's id, so a later replay asks from where the first one wrote.
    /// The door is heard once here, which keeps the client's first beat out of every query's time.
    fn at(door: PathBuf, run: &str) -> Result<Vault, String> {
        door::ask(&door, "status", &json!({})).map_err(|e| format!("host.door: {e}"))?;
        let place = Place::whole_world(Id::of(WORLD, &[run.as_bytes()]));
        Ok(Vault { door, place })
    }

    /// Writes the sessions into a vault that holds no row but those it was made with. Any other
    /// would be served among the run's, and a run has no place in a vault somebody uses.
    fn write(&self, sessions: &[PutRecordInput]) -> Result<(), String> {
        let every_row = AskArgs {
            window: Some(TimeWindow {
                clock: Clock::Learned,
                ..TimeWindow::default()
            }),
            rows: Some(0),
            reader_tokens: Some(0),
            ..AskArgs::default()
        };
        let held: Reply = self.call(&ASK, &every_row)?;
        let other = held.rows.iter().any(|row| !MADE_WITH.contains(&row.kind));
        if other || !held.cut.is_empty() {
            return Err("the vault at the door is not empty: a run needs a new one".into());
        }
        for session in sessions {
            let _: RowKey = self.call(&PUT_RECORD, session)?;
        }
        Ok(())
    }

    fn ask(&self, case: Case, timing: Timing) -> Result<PackLine, String> {
        let asked = AskArgs {
            question: case.query,
            rows: Some(case.limit),
            reader_tokens: Some(case.token_budget),
            ..AskArgs::default()
        };
        let start = Instant::now();
        let reply: Reply = self.call(&ASK, &asked)?;
        let elapsed = start.elapsed();
        let served = reply.rows.into_iter().map(|row| ServedRow {
            key: row.key,
            version: row.version,
            text: row.text,
        });
        Ok(PackLine {
            query_id: case.case_id,
            mark: reply.mark,
            served: served.collect(),
            elapsed_ms: match timing {
                Timing::Measured => elapsed.as_micros() as f64 / 1000.0,
                Timing::Fixed => 0.0,
            },
            timing,
        })
    }

    fn call<O: DeserializeOwned>(&self, verb: &Name, args: &impl Serialize) -> Result<O, String> {
        let params = json!({"verb": verb, "place": self.place, "args": args});
        let mut answer =
            door::ask(&self.door, "call", &params).map_err(|e| format!("host.door: {e}"))?;
        if answer["result"]["answer"] != "done" {
            let refused = answer.pointer("/error/message").and_then(Value::as_str);
            return Err(format!(
                "{verb}: {}",
                refused.unwrap_or("held for an approval")
            ));
        }
        serde_json::from_value(answer["result"]["output"].take())
            .map_err(|e| format!("{verb}: its answer does not read: {e}"))
    }
}
