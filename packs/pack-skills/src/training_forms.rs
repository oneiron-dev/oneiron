//! What the pack `train` answers of its runs and their tests, spelt again from its published forms (a pack compiles
//! against `core-pack-api` and no other pack): `train.form.runs` and `train.form.run_seen`. The bytes are read by
//! position, so what stands before a field that is read here is spelt too, in its place and no further than its bytes
//! go: a small form as a tuple, a word that carries nothing as its [`Number`]. A test of this crate reads that pack's
//! own bytes with them and writes them back.

use core_pack_api::SettingsInForce;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::Holder;
use core_pack_api::decls::setting::{SeatSlotPrevious, SettingPlace};
use core_pack_api::rows::scope::{Moment, Place};
use core_pack_api::rows::store::{BlobHash, RowKey};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// `train.list`: takes nothing, answers [`Runs`].
pub const LIST: Name = Name::new("train.list");
/// `train.read`: takes a run's id, answers [`RunSeen`].
pub const READ: Name = Name::new("train.read");

/// The fingerprint a test keeps a held-out case under: its row, and the version of the row that was read.
pub fn occurrence(source: &RowKey, version: Id) -> Id {
    const PURPOSE: Purpose = Purpose::new("train.occurrence");
    let source = postcard::to_allocvec(source).expect("a row's key encodes");
    Id::of(PURPOSE, &[&source, &version.to_stored()])
}

/// The place of a word in its list, where no word of the list carries a value.
type Number = u32;
/// A part of a run's set: its hash, its rows and its sources.
type Part = (BlobHash, u32, u32);
/// A file: its name, its length and its hash.
type File = (String, u64, BlobHash);
/// A checkpoint: its model and its files.
type Checkpoint = (String, Vec<File>);
/// The probes of a run: the harness, its settings, and each probe with the hash of its input.
type Probes = (String, Vec<u8>, Vec<(String, BlobHash)>);
/// The files a program writes, each by its kind.
type Writes = Vec<(Number, String)>;
/// A measure by name.
type Measure = (String, f64);
/// The last bind of a result: where the seat's slot stands, the role and the offer, what stood there, and the slot's
/// heads: those before the bind, those with it in place, and those once it was over.
type Binding = (
    SettingPlace,
    [String; 2],
    SeatSlotPrevious,
    Vec<Id>,
    [Option<Vec<Id>>; 2],
);
/// What the take heard the run ran on, as its machine read it: the card it was given (its id on the machine, its name
/// and the version of its driver; `None`: none), the kernel's version, and each tool asked for with its version. A
/// text is `None` where the machine could not read it.
type RanOn = (
    Option<(String, Option<String>, Option<String>)>,
    Option<String>,
    Vec<(String, Option<String>)>,
);

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Runs {
    pub runs: Vec<(Id, RunState)>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum RunState {
    Prepared,
    Ordered(Id),
    SentOut(Id),
    Returned,
    CustodyFailed(Name),
    Taken,
    Testing(Id),
    Scored(bool),
    Overlap,
    Binding,
    Bound,
    Unbound,
    Cancelled,
    Discarded,
    SentUnconfirmed(Id),
    GivenUp(Name),
    Dispatching(Id, Option<Id>),
    KeptUnproved,
    Discarding,
    Ticketed([Id; 3]),
    TestFailed(Name),
}

/// A run with its receipt, and every test of its result.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RunSeen {
    pub run: Id,
    seat: (Number, String),
    started_by: Id,
    made_at: Moment,
    parts: [Part; 2],
    others_joined: Vec<String>,
    runs_on: RunsOn,
    base: Option<Checkpoint>,
    /// The content hash, in hex, of the version of a skill the run followed.
    pub recipe: String,
    spec: Option<Id>,
    state: RunState,
    checkpoint: Option<Id>,
    replaced: Option<Vec<String>>,
    sets: Vec<Id>,
    probes: Option<Probes>,
    writes: Writes,
    score: Option<Score>,
    pub receipt: Option<Receipt>,
    files: Vec<File>,
    plan: Option<Plan>,
    pub evidence: Option<Evidence>,
    pub tests: Vec<Test>,
    binding: Option<Binding>,
    ran_on: Option<RanOn>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
enum RunsOn {
    NotYet,
    Here,
    Outside(Name),
}

/// The checkpoint, the held-out part and its cases; the measures of the result and of what it would replace; the probes
/// and those that matched; whether it passed; the harness.
type Score = (Id, BlobHash, u64, [Vec<Measure>; 2], [u32; 2], bool, String);

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Receipt {
    prepared: [Holder; 2],
    act: Id,
    place: Place,
    held_out_permille: u16,
    parts: [Part; 2],
    /// The contents that stand in the training part and in the held-out part.
    pub exact_overlaps: u64,
    left_out: Vec<(Name, u64)>,
    /// The launch, then the take.
    steps: [Step; 2],
}

/// What a step told: its Settings, the base, the recipe; the program, the order and the result.
type Step = (
    Option<SettingsInForce>,
    Option<Checkpoint>,
    Option<String>,
    [Option<Id>; 3],
);

/// The skill and the program, each a version with its hash, the file the command starts, and the plan of the start.
type Plan = ((Id, String), (Id, String), File, StartPlan);

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct StartPlan {
    argv: Vec<String>,
    settings: Vec<u8>,
    /// `None`: from scratch.
    base: Option<Checkpoint>,
    layout: ([u32; 2], [String; 2], Option<String>),
    resources: Resources,
    placement: Vec<String>,
    destination: Destination,
    evaluation: Probes,
    writes: Writes,
}

/// Threads, memory, disk; each device by kind, count, memory, features and sharing; the tools; the whole machine.
type Resources = (
    u32,
    [u64; 2],
    Vec<(Name, u32, u64, Vec<String>, Number)>,
    Vec<(String, String)>,
    bool,
);

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
enum Destination {
    Here,
    Ticket([Id; 2]),
    Outside(Name),
}

/// What the compute told of the run.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Evidence {
    controls: Option<Controls>,
    /// Every attempt at the run's order, a failed one too.
    pub attempts: Vec<Attempt>,
    succeeded: Option<u16>,
    measures: Vec<Measure>,
    probes: Vec<(String, [u64; 2], f64)>,
    phases: Option<(Vec<(Boundary, Mixture)>, Vec<Phase>)>,
    left_out: u64,
}

/// Threads, memory, disk, the whole machine; the devices; the cutoff; the network; the causes of another try; the stop.
type Controls = (
    u32,
    [u64; 2],
    bool,
    Vec<(Name, u32, u64)>,
    Option<u64>,
    Name,
    Vec<Name>,
    Option<(Name, Moment)>,
);
/// The step and the tokens.
type Boundary = [u64; 2];
type Mixture = ([u8; 32], BTreeMap<String, f64>);
/// From, to, the mixture, the checkpoint it restarted from, and how it ended.
type Phase = (
    [Boundary; 2],
    Mixture,
    Option<(u64, [u8; 32], String)>,
    Number,
);

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Attempt {
    n: u16,
    machine: Id,
    devices: Vec<String>,
    box_and_hold: [Option<Id>; 2],
    started_at: Moment,
    /// `None`: no end is known.
    pub end: Option<End>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct End {
    cause: Name,
    exit: Option<i32>,
    /// What the attempt cost: the time its machine was taken.
    pub occupied_ms: u64,
    checkpoint: Option<BlobHash>,
}

/// One paired test of a run's result against the version it would replace.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Test {
    pub key: Id,
    pub campaign: Id,
    /// The result: the digest of its checkpoint.
    pub candidate: Id,
    export_and_reference: [File; 2],
    incumbent: Id,
    incumbent_file: File,
    pub plan: TestPlan,
    pub at: Moment,
    pub outcome: Outcome,
    log: Vec<Id>,
}

/// All that decides the outcome of a test beside the two versions.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TestPlan {
    evaluation: Probes,
    /// The metric, the margin (`None`: the noise) and the tolerance.
    criterion: (Number, Option<u32>, u32),
    no_and_yes: [(u32, BlobHash); 2],
    reading: [u32; 4],
    parts: [BlobHash; 2],
    /// Each held-out case: its place, its occurrence and its family.
    cases: Vec<(u32, [Id; 2])>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Outcome {
    Pending,
    Failed(Failure),
    Scored(Scored),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Failure {
    PinMismatch(Number),
    InsufficientMemory(Number, [u64; 4], Vec<(String, [u64; 2])>),
    Other(Name),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Scored {
    /// How many of the cases an earlier test had scored. `None`: a fresh confirmation.
    standing: Option<u32>,
    probes: Vec<ProbeDelta>,
    /// The result, then the incumbent: the version, the cases it answered rightly, and its five numbers.
    versions: [(Id, u32, [f64; 5]); 2],
    paired: ([u32; 4], [f64; 2]),
    winner: Number,
    /// The answer of each version on each case.
    pub outputs: Vec<Output>,
    evidence: Vec<(Number, u64, BlobHash, Id)>,
}

/// The probe; the same prompt; the ids both wrote; each position's two argmaxes and two differences; the same answer; a
/// match.
type ProbeDelta = (
    String,
    bool,
    [Vec<u32>; 2],
    Vec<([u32; 2], [f64; 2])>,
    [bool; 2],
);

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Output {
    pub version: Id,
    at: u32,
    pub occurrence: Id,
    right: bool,
    margin: f64,
    /// The record of Memory's that holds the answer.
    pub output: Id,
}
