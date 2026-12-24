//! The policy: a program kept as data, JavaScript as a block of the board is, run through `codemode.view` as the
//! board asks it (`packs/pack-context-board/src/body/view/sources.rs`, `program`): one block of code (inline for the
//! shipped policy or a dry run, or named by its kept record via `CodeSource::Record`), with no import, so it reads
//! nothing and calls nothing; it is handed its input as JSON text (`input`) and ends by `finish(text)`.
//!
//! Its input ([`Input`]): the knobs of the shipped policy (`storage.cool_after_days`, `storage.smallest_bytes`,
//! `storage.early_share`), the tiers' names readiest first (with the stand-in `warm` in place when `storage.tiers`
//! omits it), each place's size and fill, and the things of the page, each numbered, with its kind, bytes, age, time
//! since its last use, World, project, tier and places. Its output: a JSON list of `[number, tier]`, a tier named for
//! each thing it wants moved. A policy that fails, never ends, or answers what does not read so names nothing
//! ([`Failed`]).

use crate::outside::CODEMODE_VIEW;
use crate::tiers::{Tiers, spot_word};
use crate::words;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::body::ServedLink;
use core_pack_api::rows::scope::Axis;
use core_pack_api::tier_of::Asked;
use core_pack_api::{ActInput, CoreCalls, InnerCall};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// The handle the block is asked under.
pub const HANDLE: &str = "storage.policy";

/// Which program a policy run executes: inline JavaScript (the shipped policy, a dry-run policy handed to
/// `storage.preview`, or a kept record already read across places by the body) or a kept `memory.record` id read
/// directly by Code Mode (`CodeSource::Record`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PolicyProgram {
    Inline(String),
    Record(Id),
}

/// The knobs the Settings in force give the policy.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct Knobs {
    pub cool_after_days: i64,
    pub smallest_bytes: i64,
    pub early_share: i64,
}

/// What the program is handed, as JSON.
#[derive(Serialize)]
pub struct Input {
    #[serde(flatten)]
    pub knobs: Knobs,
    pub tiers: Vec<String>,
    pub spaces: Vec<SpaceIn>,
    pub things: Vec<ThingIn>,
}

#[derive(Serialize)]
pub struct SpaceIn {
    pub place: &'static str,
    pub size: u64,
    pub fill: u64,
}

#[derive(Serialize)]
pub struct ThingIn {
    /// Its number in the page.
    pub n: usize,
    pub kind: String,
    pub bytes: u64,
    pub age_ms: u64,
    pub unused_ms: u64,
    /// The ids of its World and its project (`None`: the whole of the World), as hex.
    pub world: String,
    pub project: Option<String>,
    /// The tier it is at (`None`: at none the Setting holds).
    pub tier: Option<String>,
    /// The places its copies are in.
    pub places: Vec<&'static str>,
    pub file: bool,
    pub made_from_rows: bool,
}

/// Why a policy named nothing: the word of its end.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Failed(pub Name);

impl Failed {
    pub fn refusal(&self) -> Refusal {
        Refusal::new(
            words::POLICY_FAILED,
            format!("the policy named nothing ({}): nothing moves", self.0),
        )
    }
}

/// The program's input for `page`, with the tiers in force (including the stand-in `warm` when omitted).
pub fn input(page: &Asked, tiers: &Tiers, knobs: Knobs) -> Input {
    let things = page.things.iter().enumerate().map(|(n, thing)| {
        let mut places: Vec<&'static str> =
            thing.kept.iter().map(|pair| spot_word(pair.spot)).collect();
        places.sort();
        places.dedup();
        ThingIn {
            n,
            kind: thing.kind.as_str().to_owned(),
            bytes: thing.bytes,
            age_ms: thing.age_ms,
            unused_ms: thing.unused_ms,
            world: thing.place.world.to_hex(),
            project: match thing.place.project {
                Axis::One(project) => Some(project.to_hex()),
                Axis::Whole => None,
            },
            tier: tiers.at(&thing.kept, thing.made_from_rows),
            places,
            file: thing.file,
            made_from_rows: thing.made_from_rows,
        }
    });
    let spaces = page.spaces.iter().map(|space| SpaceIn {
        place: spot_word(space.spot),
        size: space.size,
        fill: space.fill,
    });
    Input {
        knobs,
        tiers: tiers.order(),
        spaces: spaces.collect(),
        things: things.collect(),
    }
}

/// Runs `program` on `input` through `codemode.view`, and reads what it named: the tier it names for each thing, by
/// the thing's number. A number the page does not hold is passed over; a thing named twice keeps the first.
pub fn run(
    core: &dyn CoreCalls,
    program: &PolicyProgram,
    input: &Input,
    count: usize,
) -> Result<BTreeMap<usize, String>, Failed> {
    let unreadable = || Failed(words::POLICY_FAILED);
    let input = serde_json::to_vec(input).map_err(|_| unreadable())?;
    let output = ran(core, program, input)?;
    let named: Vec<(usize, String)> = serde_json::from_slice(&output).map_err(|_| unreadable())?;
    let mut tiers = BTreeMap::new();
    for (n, tier) in named.into_iter().filter(|(n, _)| *n < count) {
        tiers.entry(n).or_insert(tier);
    }
    Ok(tiers)
}

/// The program's output, as Code Mode tells how its run ended.
fn ran(core: &dyn CoreCalls, program: &PolicyProgram, input: Vec<u8>) -> Result<Vec<u8>, Failed> {
    let (code, source) = match program {
        PolicyProgram::Inline(code) => (code.clone(), CodeSource::Vault),
        PolicyProgram::Record(record) => (String::new(), CodeSource::Record { record: *record }),
    };
    let block = Code {
        handle: HANDLE.to_owned(),
        code,
        input,
        imports: Vec::new(),
        source,
        language: Language::JavaScript,
    };
    let asked = CodeAsked {
        sources: vec![CodeAskedSource::Code(block)],
    };
    let frame = ActInput {
        args: postcard::to_allocvec(&asked).map_err(|_| Failed(words::POLICY_FAILED))?,
        ..ActInput::default()
    };
    let output = match core.call_verb(&CODEMODE_VIEW, &frame.encode()) {
        InnerCall::Done(output) => output,
        InnerCall::Refused(refusal) => return Err(Failed(refusal.word)),
        InnerCall::Held(_) | InnerCall::DoneNotAtHand(_) => {
            return Err(Failed(words::POLICY_FAILED));
        }
    };
    let viewed: CodeViewed =
        postcard::from_bytes(&output).map_err(|_| Failed(words::POLICY_FAILED))?;
    let answer = viewed
        .sources
        .into_iter()
        .next()
        .ok_or(Failed(words::POLICY_FAILED))?;
    match answer.state {
        CodeState::Ran {
            state: RunState::Finished,
            output,
        } => Ok(output),
        CodeState::Ran {
            state: RunState::Failed { word },
            ..
        } => Err(Failed(word)),
        CodeState::Refused(refusal) => Err(Failed(refusal.word)),
        CodeState::Rows
        | CodeState::Ran {
            state:
                RunState::Running
                | RunState::Cancelled
                | RunState::AwaitingReview
                | RunState::EndedOnHeld { .. }
                | RunState::Expired,
            ..
        } => Err(Failed(words::POLICY_FAILED)),
    }
}

// ---------------------------------------------------------------------------------------------
// The forms of `codemode.view`, spelled again from its published names, as the board spells them
// ---------------------------------------------------------------------------------------------

#[derive(Serialize)]
struct CodeAsked {
    sources: Vec<CodeAskedSource>,
}

#[derive(Serialize)]
enum CodeAskedSource {
    #[allow(dead_code, reason = "the policy is a block of code, never a question")]
    Question,
    Code(Code),
}

#[derive(Serialize)]
struct Code {
    handle: String,
    code: String,
    input: Vec<u8>,
    imports: Vec<Name>,
    source: CodeSource,
    language: Language,
}

#[derive(Serialize)]
enum CodeSource {
    Vault,
    #[allow(dead_code, reason = "a policy is never code from outside")]
    Outside {
        origin: String,
    },
    Record {
        record: Id,
    },
}

#[derive(Serialize)]
enum Language {
    #[allow(dead_code, reason = "a policy is JavaScript")]
    Python,
    JavaScript,
}

#[derive(Deserialize)]
struct CodeViewed {
    sources: Vec<CodeAnswer>,
}

#[derive(Deserialize)]
struct CodeAnswer {
    #[serde(rename = "handle")]
    _handle: String,
    state: CodeState,
    #[serde(rename = "links")]
    _links: Vec<ServedLink>,
}

#[derive(Deserialize)]
enum CodeState {
    Rows,
    Ran { state: RunState, output: Vec<u8> },
    Refused(Refusal),
}

#[derive(Deserialize)]
enum RunState {
    Running,
    Finished,
    Failed {
        word: Name,
    },
    Cancelled,
    AwaitingReview,
    EndedOnHeld {
        #[serde(rename = "held")]
        _held: Option<Id>,
    },
    Expired,
}
