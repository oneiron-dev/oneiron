//! `bench_replay <run.json> <fixture.json> <packs.jsonl>`: the Bench's client of a served vault.
//! It reads a run file of `oneiron-eval.contract.v1` and the fixture file that run names, writes
//! the fixture's sessions into an EMPTY vault with `memory.put_record`, asks each query of the run
//! with `recall.ask`, and writes the packs file: for each query one line of JSON with the rows the
//! vault served it (its context pack). It goes through the Owner's door (`ONEIRON_DOOR`) as any
//! client does. It has no verb of its own and judges nothing.
//!
//! `--queries-only` writes no session: the queries go to a vault an earlier replay filled.
//! `--fixed-timing` writes 0 for every time. A measured time differs from run to run. With it
//! fixed, the same answers make the same file, byte for byte.
//!
//! What the door has no word for is left in the fixture: a session's vector, its type number and
//! when it was learned, which the vault says itself. When it occurred is left there too: this
//! client does not send it. A query's vector is left with them, as it could meet no row's. So a
//! packs file holds what the vault finds by words, and the printed line counts the vectors left
//! out.
//!
//! Exit code 0: done, told in one line of JSON. 1: not done, the reason on the standard error.
//! 2: bad usage.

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

/// The `schemaVersion` of both files that this client reads.
const SCHEMA_VERSION: u32 = 3;

/// The kind a session is kept as.
const RECORD: Name = Name::new("memory.record");

/// The kinds of the rows every vault is made with: its first person and its root project.
const MADE_WITH: [Name; 2] = [Name::new("people.person"), Name::new("project.project")];

/// What the id of a run's world is made for.
const WORLD: Purpose = Purpose::new("host.bench_replay.world");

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

/// Replays the run at the door and writes its packs file, once every query is answered: the line
/// that tells what was done.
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
    let mut lines = String::new();
    for case in &replay.cases {
        let line = vault.ask(case, timing)?;
        lines += &serde_json::to_string(&line).expect("plain data");
        lines.push('\n');
    }
    fs::write(packs, lines).map_err(|e| format!("{}: {e}", packs.display()))?;
    Ok(json!({
        "run": replay.run,
        "sessions": if write { replay.sessions.len() } else { 0 },
        "queries": replay.cases.len(),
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

/// Names a field of the session that holds its words.
#[derive(Deserialize)]
struct Words {
    field: String,
}

impl Session {
    /// The record the vault keeps of it: its words as they were written, for the vault to index by
    /// its own rule (the file's `value` is the old index's cut of them), its other fields beside
    /// them, and its id as the origin the row's own id is made from.
    fn record(&self) -> Result<PutRecordInput, String> {
        let mut fields = self.fields.clone();
        let mut words = Vec::new();
        for Words { field } in &self.text {
            let missing = || format!("the session {:?} has no field {field:?}", self.id);
            words.push(fields.remove(field).ok_or_else(missing)?);
        }
        Ok(PutRecordInput {
            kind: RECORD,
            text: words.join("\n"),
            fields,
            source: Source::Imported,
            level: level::PRIVATE,
            written_from: Vec::new(),
            origin: self.id.clone().into_bytes(),
            occurred: None,
        })
    }
}

/// One query, and how much of an answer its reader takes.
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
        let case = |id: &String| {
            let found = fixture.cases.iter().find(|case| case.case_id == *id);
            found
                .cloned()
                .ok_or_else(|| format!("the fixture has no case {id:?}"))
        };
        let cases: Vec<Case> = run.case_ids.iter().map(case).collect::<Result<_, _>>()?;
        let sessions = fixture
            .records
            .iter()
            .map(Session::record)
            .collect::<Result<_, _>>()?;
        let of_sessions = fixture
            .records
            .iter()
            .filter(|s| s.embedding.is_some())
            .count();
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

/// A file of JSON as the type asked.
fn read<T: DeserializeOwned>(file: &Path) -> Result<T, String> {
    let bytes = fs::read(file).map_err(|e| format!("{}: {e}", file.display()))?;
    serde_json::from_slice(&bytes).map_err(|e| format!("{}: {e}", file.display()))
}

/// One line of the packs file: a query, and what the vault served it.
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

/// The vault at the Owner's door, and the world the run is written and asked in.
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

    /// Asks one query: its line of the packs file.
    fn ask(&self, case: &Case, timing: Timing) -> Result<PackLine, String> {
        let asked = AskArgs {
            question: case.query.clone(),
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
            query_id: case.case_id.clone(),
            mark: reply.mark,
            served: served.collect(),
            elapsed_ms: match timing {
                Timing::Measured => elapsed.as_micros() as f64 / 1000.0,
                Timing::Fixed => 0.0,
            },
            timing,
        })
    }

    /// One call that must be done: its output.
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
