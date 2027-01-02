//! The native recipe runner: what a scheduled occurrence of the Dreamer does, with no harness and no model of this
//! host's.
//!
//! A job of the pack `dreamer` fires and leaves the Dreamer a wake that stands on the firing's work and hands on the
//! recipe's row. The seat carries that wake as a try ([`super::supervisor`]), and this module is what the try does.
//!
//! - **The Door alone.** Every step is one call of the vault's Door under the Dreamer's own key, so the Gate judges
//!   each as the Dreamer's act, under the Dreamer's Grant. The words of a row go to a model only inside the verb that
//!   owns them (`extract.candidates`, `dreamer.pass`), behind that verb's own fence: what is above public stays on the
//!   vault's machine or the verb refuses. Nothing here reads a row's words: the runner hands on keys, versions and
//!   what a verb answered, and its report holds counts, ids and refusal words. No step is `recall.ask`.
//! - **A closed list.** The recipe is read from the row the wake hands on and must be a file of this list
//!   ([`Recipe::of_path`]); any other row, kind or path ends the occurrence and runs nothing.
//! - **The switches.** `dreamer.wakes.on` is read first, and for the suggestions `dreamer.suggest.on`: off, the
//!   occurrence ends at once and writes nothing.
//! - **A fenced lane.** The occurrence is a fork of the Dreamer in the vault (`ForkSpec::occurrence` on its wake). The
//!   runner claims that fork's lane before the first step, renews the claim while it works and settles it, ended, with
//!   a takeaway of counts. A claim that was overtaken stops the runner before its next step.
//! - **A stop** is looked for before every step ([`CancelToken`]).
//! - **A step that waits.** A verb whose model is reached by a send is answered *held* until that send ends, and so is
//!   one that waits for an approval. The runner asks again under the same call name, so the vault runs the step once,
//!   and gives it up after [`Occurrence::step_wait`]: the occurrence fails, nothing of that place is marked, and what
//!   was owed is owed to the next one.
//! - **An answer that is kept nowhere.** `extract.candidates` carries words, and the vault keeps no answer of it. Where
//!   it waits (its model is reached by a send, or the Owner is asked first), the vault ends it by itself and hands its
//!   answer to no caller at the Door: asked again under its name it is done and says nothing, and a new asking would
//!   be a new reading by the model. So it is asked once. An asking that waits, or an answer that does not read as that
//!   verb's, is never taken for a reading: the plan for that place ends with [`WORD_ANSWER_NOT_AT_HAND`], and nothing
//!   of it is marked. The runner settles spans only where extraction's model answers inside the call: a model on the
//!   vault's machine.
//!
//! - **The places kept out.** `dreamer.refused_places` is read at each place before anything else is asked there, by the
//!   rule of the pass's own fence (`pack-dreamer`, `fence.rs`): an entry is the hex of a world's or a project's id, or
//!   its first eight characters or more. A place it names is passed by: nothing is listed, sent, settled or marked
//!   there. Where a wider place holds one that it names, the spans that stand there are taken out before
//!   `extract.candidates` and stay owed. A list that is not read or does not read, and a span whose place is not read
//!   while the list names any, are never taken for "nothing is kept out".
//!
//! The continuous recipe, for each place it works at: `extract.owed.page` (the best of what is owed a reading) →
//! `extract.candidates` (many spans in one call) → `consolidate.settle` → `extract.owed.done` for the spans whose
//! settlement answered (a span that was not read, whose candidate was left out or held, stays owed) → `dreamer.pass`
//! over the rows that were read and the claims they came to, which writes the `dreamer.note`. Of the turns that were
//! read the pass is handed the imported ones alone: it reads those by their session's owner and refuses a call that
//! names a live turn, whole, so a live one is settled and marked and never handed on. A refusal of the pass is
//! an answer and is reported; a refusal of an earlier step ends the plan for that place, and nothing of it is marked.

use super::door::{DoorError, KagebunshinDoor};
use super::drivers::TurnOutcome;
use super::process::CancelToken;
use core_rows::conversation::TurnBody;
use core_rows::scope::{Axis, Place};
use forms_dispatch::{ClaimFence, LaneClaimArgs, LaneClaimed, LaneRenewArgs, LaneRenewed, LaneSettleArgs};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

/// The kind of the row a wake of the Dreamer hands on, and the field of it that names the recipe's file.
pub const RECIPE_KIND: &str = "dreamer.recipe";
pub const RECIPE_PATH: &str = "path";
pub const CONTINUOUS_FILE: &str = "recipes/continuous.md";
pub const SUGGEST_FILE: &str = "recipes/suggest.md";
pub const WAKES_ON: &str = "dreamer.wakes.on";
pub const SUGGEST_ON: &str = "dreamer.suggest.on";
/// The worlds and projects the Owner keeps the Dreamer out of: `pack_dreamer::keys::REFUSED_PLACES`.
pub const REFUSED_PLACES: &str = "dreamer.refused_places";
/// The fewest and the most hex characters an entry of that list has: of an id's beginning, and of a whole id.
const ENTRY_LENGTH: std::ops::RangeInclusive<usize> = 8..=66;
/// The pass's own word for a place it is kept out of, and for a list that does not read.
pub const WORD_PLACE_REFUSED: &str = "dreamer.place_refused";

/// How many owed spans one occurrence reads at one place at the most; the rest stays owed to the next.
pub const SPANS_A_PLACE: u32 = 32;
/// How long one step may stay held as the seat ships: the time of a long reading by a model on the vault's machine.
pub const STEP_WAIT: Duration = Duration::from_secs(600);
/// How often a held step is asked again.
const HELD_ASKS_EVERY: Duration = Duration::from_millis(250);

pub const WORD_RECIPE_UNREADABLE: &str = "dreamer_recipe.recipe_unreadable";
pub const WORD_UNKNOWN_RECIPE: &str = "dreamer_recipe.unknown_recipe";
pub const WORD_SWITCH_UNREADABLE: &str = "dreamer_recipe.switch_unreadable";
pub const WORD_LANE_NOT_HELD: &str = "dreamer_recipe.lane_not_held";
pub const WORD_STEP_REFUSED: &str = "dreamer_recipe.step_refused";
pub const WORD_STEP_HELD: &str = "dreamer_recipe.step_held";
pub const WORD_DOOR_UNREACHABLE: &str = "dreamer_recipe.door_unreachable";
pub const WORD_ANSWER_NOT_AT_HAND: &str = "dreamer_recipe.answer_not_at_hand";

/// The recipes this runner runs: the two a job of the pack wakes the Dreamer for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Recipe {
    Continuous,
    Suggest,
}

impl Recipe {
    /// The recipe a file's path names. `None` for every other path: nothing outside this list runs.
    pub fn of_path(path: &str) -> Option<Self> {
        match path {
            CONTINUOUS_FILE => Some(Self::Continuous),
            SUGGEST_FILE => Some(Self::Suggest),
            _ => None,
        }
    }

    /// The job that wakes the Dreamer for it.
    pub fn job(self) -> &'static str {
        match self {
            Self::Continuous => "dreamer.continuous",
            Self::Suggest => "dreamer.suggest",
        }
    }
}

/// One scheduled occurrence, as its try hands it to the runner.
#[derive(Clone, Debug)]
pub struct Occurrence {
    pub run: String,
    /// The recipe's row, as the wake hands it on (`from`).
    pub recipe: Value,
    /// Where the wake stands: the place of the seat's own calls.
    pub place: Value,
    /// Where the recipe works, one pass for each; none named: at the wake's own place.
    pub work_places: Vec<Value>,
    /// The claim of the lane of the occurrence's fork in the vault.
    pub lane: LaneClaimArgs,
    /// How long one step may stay held (its send to a model has not ended, or it waits for an approval) before the
    /// occurrence gives it up.
    pub step_wait: Duration,
}

/// Why the runner stops before its recipe is through.
enum Stop {
    Cancelled,
    Failed { word: &'static str, why: String },
}

type Step<T> = Result<T, Stop>;

/// A vault's refusal of one step: its word, and why.
type Refused = (String, String);

/// What one occurrence came to, in counts and ids alone.
#[derive(Default)]
struct Tally {
    places: usize,
    /// The places among them that `dreamer.refused_places` names: nothing was asked there.
    kept_out: usize,
    /// The owed spans met at the other places that stand where the Dreamer is kept out: none of them was read.
    kept_out_spans: usize,
    owed: usize,
    unread: BTreeMap<String, usize>,
    left_out: usize,
    outcomes: BTreeMap<String, usize>,
    kept_owed: usize,
    marked: u64,
    notes: Vec<String>,
    /// The steps the vault refused, each with its word. The pass's refusal is an answer, and is not among them.
    refused: Vec<String>,
    lines: Vec<String>,
}

struct Runner<'a> {
    door: &'a dyn KagebunshinDoor,
    occ: &'a Occurrence,
    cancel: &'a CancelToken,
    fence: Option<ClaimFence>,
    renewed: Instant,
    /// The steps asked so far: each has a call name of its own, the same however often it is asked again.
    steps: u32,
}

/// Run the occurrence to its end. The outcome is the try's: a report of what was done, a failure with its word, or
/// the stop.
pub fn run(door: &dyn KagebunshinDoor, occ: &Occurrence, cancel: &CancelToken) -> TurnOutcome {
    let mut runner = Runner {
        door,
        occ,
        cancel,
        fence: None,
        renewed: Instant::now(),
        steps: 0,
    };
    let done = runner.whole();
    let (said, outcome) = match done {
        Ok(text) => (takeaway_line(&text), report(text)),
        Err(Stop::Cancelled) => ("Stopped.".to_owned(), TurnOutcome::Cancelled),
        Err(Stop::Failed { word, why }) => (format!("It failed ({word})."), TurnOutcome::failed(word, why)),
    };
    runner.settle(&said);
    outcome
}

fn report(text: String) -> TurnOutcome {
    TurnOutcome::Report {
        text,
        served_model: "the vault's own verbs".into(),
        native_ref: None,
        usage: Value::Null,
    }
}

fn takeaway_line(report: &str) -> String {
    let first = report.lines().next().unwrap_or("");
    first.strip_prefix("Takeaway:").unwrap_or(first).trim().to_owned()
}

/// The one variant an externally tagged value names: `"Owed"`, or the key of `{"Held": {..}}`.
fn tag(value: &Value) -> Option<&str> {
    match value {
        Value::String(s) => Some(s),
        Value::Object(o) if o.len() == 1 => o.keys().next().map(String::as_str),
        _ => None,
    }
}

fn list(value: &Value) -> &[Value] {
    value.as_array().map_or(&[], Vec::as_slice)
}

/// Whether `found` is an answer of `extract.candidates`: its three lists, each there. Nothing is not "no candidate, and
/// every span read".
fn reads_as_candidates(found: &Value) -> bool {
    ["candidates", "unread", "left_out"].iter().all(|list| found[*list].is_array())
}

/// The Owner's list of refused places as it is in force at one place.
struct RefusedPlaces(Vec<String>);

impl RefusedPlaces {
    /// The list as `setting.read` answers it. `None`: no list, or an entry of it is no id of a place.
    fn read(answer: &Value) -> Option<Self> {
        let entry = |value: &Value| {
            let text = value["Text"].as_str()?.trim().to_ascii_lowercase();
            (ENTRY_LENGTH.contains(&text.len()) && text.bytes().all(|byte| byte.is_ascii_hexdigit())).then_some(text)
        };
        answer["value"]["List"].as_array()?.iter().map(entry).collect::<Option<_>>().map(Self)
    }

    fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Whether the list names the world or the project of `place`: by the id's full hex, by its short text (without
    /// the rule's byte), or by the beginning of either.
    fn names(&self, place: &Place) -> bool {
        let project = match place.project {
            Axis::One(project) => Some(project),
            Axis::Whole => None,
        };
        std::iter::once(place.world).chain(project).any(|id| {
            let full = id.to_hex();
            self.0.iter().any(|entry| full.starts_with(entry) || full[2..].starts_with(entry))
        })
    }
}

/// A place as the Door writes it. `None`: the vault's own (`null`), or what names no place.
fn place_of(value: &Value) -> Option<Place> {
    serde_json::from_value(value.clone()).ok()
}

/// Where the row that `memory.read_row` showed stands, when it is a turn that was imported: the mark its importer kept
/// on it. Nothing of its words is taken.
fn imported_turn(shown: &Value) -> Option<Place> {
    let stored: Vec<u8> = serde_json::from_value(shown.pointer("/row/body")?.clone()).ok()?;
    let turn: TurnBody = core_rows::form::decode(&stored).ok()?;
    let kept: Value = serde_json::from_slice(&turn.kept).ok()?;
    (kept["imported"] == true).then(|| place_of(&shown["row"]["place"])).flatten()
}

/// The pass reads an imported turn together with its messages, which are shown at the turn's own place and not at one
/// around it: a turn that stands further in than the run is passed over where it stands.
fn stands_further_in(turn: &Place, run: Option<&Place>) -> bool {
    match run {
        Some(run) => turn != run && turn.is_inside(run),
        None => *turn != Place::whole_world(turn.world),
    }
}

/// Adds each of `more` that is not among `rows`.
fn add(rows: &mut Vec<Value>, more: impl IntoIterator<Item = Value>) {
    for row in more {
        if !rows.contains(&row) {
            rows.push(row);
        }
    }
}

impl Runner<'_> {
    fn whole(&mut self) -> Step<String> {
        let recipe = self.recipe()?;
        if !self.switch(WAKES_ON)? {
            return Ok(format!("Takeaway: {}: the wakes are switched off ({WAKES_ON}); nothing was read.", recipe.job()));
        }
        match recipe {
            Recipe::Suggest => {
                if !self.switch(SUGGEST_ON)? {
                    return Ok(format!("Takeaway: {}: suggestions are switched off ({SUGGEST_ON}); nothing was read.", recipe.job()));
                }
                self.claim()?;
                // Which need recurs, and which pack answers it, is a judgement no verb of the vault makes yet.
                Ok(format!(
                    "Takeaway: {}: no step of this recipe is a verb of the vault's yet; no catalogue was read and no suggestion was written.",
                    recipe.job()
                ))
            }
            Recipe::Continuous => {
                self.claim()?;
                let tally = self.continuous()?;
                let text = tally.text(recipe);
                if tally.refused.is_empty() {
                    Ok(text)
                } else {
                    Err(Stop::Failed { word: WORD_STEP_REFUSED, why: text })
                }
            }
        }
    }

    /// One step: a call of the Door under a name of its own, after a look for a stop and a renewal of the lane's claim
    /// where one is due. While the vault answers that the step is held, it is asked again under the same name, with
    /// the same look and renewal before each ask. `Err` inside: the vault refused the step.
    fn ask(&mut self, verb: &str, args: &Value, place: &Value) -> Step<Result<Value, Refused>> {
        let name = self.step_name();
        let began = Instant::now();
        loop {
            if self.cancel.load(Ordering::Acquire) {
                return Err(Stop::Cancelled);
            }
            self.renew()?;
            match self.door.output(verb, args, Some(place), Some(&name)) {
                Err(DoorError::Held(_)) if began.elapsed() < self.occ.step_wait => std::thread::sleep(HELD_ASKS_EVERY.min(self.occ.step_wait)),
                Err(DoorError::Held(_)) => {
                    let waited = self.occ.step_wait.as_secs();
                    return Err(Stop::Failed {
                        word: WORD_STEP_HELD,
                        why: format!("{verb} is still held after {waited} s: its send has not ended, or it waits for an approval in the vault. The occurrence waits no longer."),
                    });
                }
                answered => return self.answered(verb, answered),
            }
        }
    }

    /// What the Door shows of one row, asked once, after a look for a stop and a renewal that is due. `None`: it is not
    /// shown, whatever the reason.
    fn row(&mut self, key: &Value, place: &Value) -> Step<Option<Value>> {
        if self.cancel.load(Ordering::Acquire) {
            return Err(Stop::Cancelled);
        }
        self.renew()?;
        Ok(self.call("memory.read_row", key, place)?.ok())
    }

    /// The call name of the next step: its own, and the same however often that step is asked again.
    fn step_name(&mut self) -> String {
        self.steps += 1;
        let run = &self.occ.run;
        format!("kagebunshin-recipe-{}-{}-{}", &run[..run.len().min(32)], self.occ.lane.fork_incarnation, self.steps)
    }

    /// What the spans say: `extract.candidates`, asked once and never again (the module's page, "An answer that is kept
    /// nowhere"). `None` inside: it waits, or what it answered does not read, and no answer is at hand.
    fn candidates(&mut self, spans: &Value, place: &Value) -> Step<Result<Option<Value>, Refused>> {
        let name = self.step_name();
        if self.cancel.load(Ordering::Acquire) {
            return Err(Stop::Cancelled);
        }
        self.renew()?;
        match self.door.output("extract.candidates", spans, Some(place), Some(&name)) {
            Err(DoorError::Held(_)) => Ok(Ok(None)),
            answered => Ok(self.answered("extract.candidates", answered)?.map(|found| reads_as_candidates(&found).then_some(found))),
        }
    }

    /// One call of the Door that is never asked again: a read of a row, and the claim of the lane and its renewals.
    fn call(&self, verb: &str, args: &Value, place: &Value) -> Step<Result<Value, Refused>> {
        self.answered(verb, self.door.output(verb, args, Some(place), None))
    }

    fn answered(&self, verb: &str, answer: Result<Value, DoorError>) -> Step<Result<Value, Refused>> {
        match answer {
            Ok(output) => Ok(Ok(output)),
            Err(DoorError::Refusal { word, why, .. }) => Ok(Err((word, why))),
            Err(DoorError::Held(_)) => Err(Stop::Failed {
                word: WORD_STEP_HELD,
                why: format!("{verb} waits for an approval in the vault; the occurrence does not wait with it."),
            }),
            Err(DoorError::Unreachable(e)) => Err(Stop::Failed {
                word: WORD_DOOR_UNREACHABLE,
                why: format!("the vault did not answer {verb}: {e}"),
            }),
        }
    }

    /// The recipe the wake hands on: a row of the Dreamer's recipes whose file is on the list.
    fn recipe(&mut self) -> Step<Recipe> {
        let unreadable = |why: String| Stop::Failed { word: WORD_RECIPE_UNREADABLE, why };
        if self.cancel.load(Ordering::Acquire) {
            return Err(Stop::Cancelled);
        }
        if self.occ.recipe.is_null() {
            return Err(unreadable("the wake hands on no recipe row".into()));
        }
        let shown = match self.call("memory.read_row", &self.occ.recipe, &self.occ.place)? {
            Ok(shown) => shown,
            Err((word, _)) => return Err(unreadable(format!("the recipe's row is not read ({word})"))),
        };
        let body = shown.pointer("/row/body").cloned().unwrap_or(Value::Null);
        if body["kind"].as_str() != Some(RECIPE_KIND) {
            return Err(unreadable("the row the wake hands on is not shown, or is no recipe of the Dreamer".into()));
        }
        let path = body["fields"][RECIPE_PATH].as_str().unwrap_or("");
        Recipe::of_path(path).ok_or_else(|| Stop::Failed {
            word: WORD_UNKNOWN_RECIPE,
            why: format!("the recipe {path:?} is not one this runner runs: nothing was done"),
        })
    }

    /// A switch as it is in force; a switch that does not read as yes or no stops the occurrence.
    fn switch(&mut self, key: &str) -> Step<bool> {
        let unreadable = |why: String| Stop::Failed { word: WORD_SWITCH_UNREADABLE, why };
        match self.ask("setting.read", &json!(key), &self.occ.place.clone())? {
            Ok(read) => read["value"]["Bool"]
                .as_bool()
                .ok_or_else(|| unreadable(format!("{key} does not read as a yes or a no"))),
            Err((word, _)) => Err(unreadable(format!("{key} is not read ({word})"))),
        }
    }

    fn claim(&mut self) -> Step<()> {
        let not_held = |why: String| Stop::Failed { word: WORD_LANE_NOT_HELD, why };
        let place = self.occ.place.clone();
        if self.cancel.load(Ordering::Acquire) {
            return Err(Stop::Cancelled);
        }
        let claimed = match self.call("dispatch.lane.claim", &json!(self.occ.lane), &place)? {
            Ok(claimed) => claimed,
            Err((word, _)) => return Err(not_held(format!("the lane of this occurrence is not claimed ({word})"))),
        };
        match serde_json::from_value::<LaneClaimed>(claimed) {
            Ok(LaneClaimed::Claimed(fence)) => {
                self.fence = Some(fence);
                self.renewed = Instant::now();
                Ok(())
            }
            Ok(LaneClaimed::Queued { .. }) => Err(not_held("another run drives the lane of this occurrence".into())),
            Err(e) => Err(not_held(format!("the claim does not read: {e}"))),
        }
    }

    /// Renew the claim once a third of its time has passed. A claim that is refused was overtaken: nothing more is
    /// done under it.
    fn renew(&mut self) -> Step<()> {
        let Some(fence) = self.fence.clone() else { return Ok(()) };
        let ttl_ms = self.occ.lane.ttl_ms;
        if self.renewed.elapsed() < Duration::from_millis(ttl_ms / 3) {
            return Ok(());
        }
        let args = LaneRenewArgs { fence, ttl_ms };
        let renewed = self.call("dispatch.lane.renew", &json!(args), &self.occ.place)?;
        let fence = renewed.ok().and_then(|r| serde_json::from_value::<LaneRenewed>(r).ok());
        match fence {
            Some(renewed) => {
                self.fence = Some(renewed.fence);
                self.renewed = Instant::now();
                Ok(())
            }
            None => {
                self.fence = None;
                Err(Stop::Failed {
                    word: WORD_LANE_NOT_HELD,
                    why: "the claim of this occurrence's lane was overtaken: it stopped before its next step".into(),
                })
            }
        }
    }

    /// The lane is let go and its fork ends, with what the occurrence came to. Best effort: the claim runs out by
    /// itself where this does not land.
    fn settle(&mut self, said: &str) {
        let Some(fence) = self.fence.take() else { return };
        let args = LaneSettleArgs {
            fence,
            ended: true,
            native_thread_ref: None,
            takeaway: Some(said.to_owned()).filter(|s| !s.trim().is_empty()),
        };
        let _ = self.door.output("dispatch.lane.settle", &json!(args), Some(&self.occ.place), None);
    }

    fn continuous(&mut self) -> Step<Tally> {
        let places = match self.occ.work_places.as_slice() {
            [] => vec![self.occ.place.clone()],
            named => named.to_vec(),
        };
        let mut tally = Tally::default();
        for place in &places {
            tally.places += 1;
            self.at(place, &mut tally)?;
        }
        Ok(tally)
    }

    /// The recipe at one place. A step the vault refuses ends the plan for this place: nothing of it is marked.
    fn at(&mut self, place: &Value, tally: &mut Tally) -> Step<()> {
        let refused = |tally: &mut Tally, verb: &str, (word, _): Refused| {
            tally.refused.push(format!("{verb}: {word}"));
            tally.lines.push(format!("- {verb} was refused ({word}): the plan for this place ended, and nothing of it was marked"));
        };
        tally.lines.push(format!("place {place}:"));
        // 0. Whether the Owner keeps the Dreamer out of it. Nothing is listed here before that is known.
        let asked = self.ask("setting.read", &json!(REFUSED_PLACES), place)?;
        let here = place_of(place);
        let mut closed = |why: &str| {
            tally.refused.push(format!("{REFUSED_PLACES}: {WORD_PLACE_REFUSED}"));
            tally.lines.push(format!("- {why}: nothing was asked at this place"));
        };
        let kept_out = match asked {
            Ok(answer) => match RefusedPlaces::read(&answer) {
                Some(kept_out) => kept_out,
                None => return Ok(closed(&format!("{REFUSED_PLACES} does not read as a list of ids of places"))),
            },
            Err((word, _)) => return Ok(closed(&format!("{REFUSED_PLACES} is not read ({word})"))),
        };
        match &here {
            None if !kept_out.is_empty() => return Ok(closed(&format!("{REFUSED_PLACES} names places, and this one names no world to hold against it"))),
            Some(here) if kept_out.names(here) => {
                tally.kept_out += 1;
                tally.lines.push(format!("- the Owner keeps the Dreamer out of this place ({REFUSED_PLACES}): nothing was asked here"));
                return Ok(());
            }
            _ => {}
        }
        // 1. The best of what is owed a reading. Spans that stand where the Dreamer is kept out take no room among
        // them: the pages behind are read until there are enough, or no more.
        let (mut sources, mut after, mut left) = (Vec::<Value>::new(), Value::Null, 0_usize);
        let more = loop {
            let asked = json!({"state": "Owed", "after": after, "limit": SPANS_A_PLACE});
            let page = match self.ask("extract.owed.page", &asked, place)? {
                Ok(page) => page,
                Err(no) => return Ok(refused(tally, "extract.owed.page", no)),
            };
            let next = page["next"].clone();
            let mut room = true;
            for source in list(&page["spans"]).iter().map(|span| &span["source"]).filter(|source| !source.is_null()) {
                if sources.len() >= SPANS_A_PLACE as usize {
                    room = false;
                    break;
                }
                if !kept_out.is_empty() {
                    let stands = self.row(&source["key"], place)?.and_then(|shown| place_of(&shown["row"]["place"]));
                    if stands.is_none_or(|stands| kept_out.names(&stands)) {
                        left += 1;
                        continue;
                    }
                }
                sources.push(source.clone());
            }
            let full = !room || sources.len() >= SPANS_A_PLACE as usize;
            // With nothing kept out one page is all that is asked. A page that leads to itself ends the reading too.
            if kept_out.is_empty() || full || next.is_null() || next == after {
                break !room || !next.is_null();
            }
            after = next;
        };
        tally.owed += sources.len();
        tally.lines.push(format!("- owed: {} span(s){}", sources.len(), if more { ", and more behind them" } else { "" }));
        tally.kept_out_spans += left;
        if left > 0 {
            tally.lines.push(format!("- {left} span(s) stand where the Dreamer is kept out, or where that is not known: they were not read and stay owed"));
        }
        if sources.is_empty() {
            return Ok(());
        }
        // 2. What they say, many spans in one call, asked once.
        let found = match self.candidates(&json!({"sources": sources}), place)? {
            Ok(Some(found)) => found,
            Ok(None) => {
                tally.refused.push(format!("extract.candidates: {WORD_ANSWER_NOT_AT_HAND}"));
                tally.lines.push(
                    "- extract.candidates waited (its model is reached by a send, or the Owner is asked first), or answered nothing that reads: the vault keeps no answer of it for a caller at the Door. The plan for this place ended, and nothing of it was marked".into(),
                );
                return Ok(());
            }
            Err(no) => return Ok(refused(tally, "extract.candidates", no)),
        };
        let candidates = list(&found["candidates"]).to_vec();
        // 3. The settlement of all of them at once.
        let settled = if candidates.is_empty() {
            Value::Null
        } else {
            match self.ask("consolidate.settle", &json!({"candidates": candidates}), place)? {
                Ok(settled) => settled,
                Err(no) => return Ok(refused(tally, "consolidate.settle", no)),
            }
        };
        let outcome_of = |index: usize| {
            let item = list(&settled["items"]).iter().find(|item| item["candidate"].as_u64() == Some(index as u64));
            item.map(|item| &item["outcome"])
        };
        // 4. A span is done when it was read and every candidate of it has its answer; a held one stays owed.
        let mut done: Vec<Value> = Vec::new();
        // What the pass is handed here, and apart from it, by the place they stand at, the imported turns further in.
        let mut rows: Vec<Value> = Vec::new();
        let mut came_here: Vec<Value> = Vec::new();
        let mut further_in: BTreeMap<Place, (Vec<Value>, Vec<Value>)> = BTreeMap::new();
        let mut live = 0_usize;
        for source in &sources {
            if let Some(unread) = list(&found["unread"]).iter().find(|u| &u["source"] == source) {
                *tally.unread.entry(tag(&unread["why"]).unwrap_or("unread").to_owned()).or_default() += 1;
                continue;
            }
            let left_out = list(&found["left_out"]).iter().filter(|l| &l["source"] == source).count();
            tally.left_out += left_out;
            let mut answered = left_out == 0;
            let mut came_to = Vec::new();
            for (index, _) in candidates.iter().enumerate().filter(|(_, c)| &c["source"] == source) {
                let outcome = outcome_of(index);
                let kind = outcome.and_then(tag).unwrap_or("Unanswered");
                *tally.outcomes.entry(kind.to_owned()).or_default() += 1;
                let claim = match kind {
                    "NewClaim" => outcome.map(|o| &o["NewClaim"]["claim"]),
                    "Supported" => outcome.map(|o| &o["Supported"]["head"]),
                    "CountedBefore" => outcome.map(|o| &o["CountedBefore"]["head"]),
                    "Replaced" => outcome.map(|o| &o["Replaced"]["by"]),
                    "Proposed" => outcome.map(|o| &o["Proposed"]["proposed"]),
                    "ConflictOpen" | "Refused" => None,
                    _ => {
                        answered = false;
                        None
                    }
                };
                came_to.extend(claim.filter(|key| !key.is_null()).cloned());
            }
            if !answered {
                tally.kept_owed += 1;
                continue;
            }
            done.push(source.clone());
            match source["key"]["table"].as_str() {
                Some("memory.entity" | "memory.record") => rows.push(source["key"].clone()),
                Some("memory.turn") => match self.row(&source["key"], place)?.as_ref().and_then(imported_turn) {
                    Some(stands) if stands_further_in(&stands, here.as_ref()) => {
                        let (turns, claims) = further_in.entry(stands).or_default();
                        turns.push(source["key"].clone());
                        claims.extend(came_to);
                        continue;
                    }
                    Some(_) => rows.push(source["key"].clone()),
                    None => live += 1,
                },
                _ => {}
            }
            came_here.extend(came_to);
        }
        if !done.is_empty() {
            match self.ask("extract.owed.done", &json!({"spans": done}), place)? {
                Ok(marked) => {
                    tally.marked += marked["changed"].as_u64().unwrap_or(0);
                    // The vault marks a settled span by itself too, and may have been first.
                    if let Some(stood) = marked["unchanged"].as_u64().filter(|stood| *stood > 0) {
                        tally.lines.push(format!("- {stood} span(s) were left as they stood: marked before, or moved since they were read"));
                    }
                }
                Err(no) => return Ok(refused(tally, "extract.owed.done", no)),
            }
        }
        tally.lines.push(format!("- read and settled: {} span(s), marked done", done.len()));
        if live > 0 {
            tally.lines.push(format!("- {live} turn(s) of them are live, or do not read as imported: the pass is not handed them"));
        }
        // 5. The pass over what was read and what it came to: it alone writes the note.
        add(&mut rows, came_here);
        let mut passes = Vec::new();
        for (stands, (mut turns, claims)) in further_in {
            add(&mut turns, claims.into_iter().filter(|claim| !rows.contains(claim)));
            passes.push((json!(stands), turns));
        }
        if !rows.is_empty() {
            passes.insert(0, (place.clone(), rows));
        }
        if passes.is_empty() {
            tally.lines.push("- dreamer.pass: no row to read, no note".into());
        }
        for (at, rows) in passes {
            self.pass(&rows, &at, tally)?;
        }
        Ok(())
    }

    /// One pass over `rows`, at the place they are shown at. A refusal of it is an answer: what was settled stands,
    /// and no note was written there.
    fn pass(&mut self, rows: &[Value], place: &Value, tally: &mut Tally) -> Step<()> {
        match self.ask("dreamer.pass", &json!({"rows": rows}), place)? {
            Ok(passed) => match passed["note"].as_str() {
                Some(note) => {
                    tally.lines.push(format!("- dreamer.pass: the note {note}, from {} row(s)", rows.len()));
                    tally.notes.push(note.to_owned());
                }
                None => tally.lines.push("- dreamer.pass answered and named no note: no note is reported here".into()),
            },
            Err((word, _)) => tally.lines.push(format!("- dreamer.pass was refused ({word}): no note here")),
        }
        Ok(())
    }
}

impl Tally {
    fn text(&self, recipe: Recipe) -> String {
        let counted = |counts: &BTreeMap<String, usize>| {
            let each: Vec<String> = counts.iter().map(|(name, n)| format!("{name} {n}")).collect();
            if each.is_empty() { "none".to_owned() } else { each.join(", ") }
        };
        let notes = match self.notes.as_slice() {
            [] => "no note".to_owned(),
            notes => format!("note {}", notes.join(", ")),
        };
        let mut text = format!(
            "Takeaway: {}: {} span(s) owed at {} place(s){}, {} marked done, {} left owed{}; outcomes: {}; {}.",
            recipe.job(),
            self.owed,
            self.places - self.kept_out,
            match self.kept_out {
                0 => String::new(),
                kept_out => format!(" ({kept_out} more kept out by {REFUSED_PLACES})"),
            },
            self.marked,
            self.kept_owed + self.unread.values().sum::<usize>(),
            match self.kept_out_spans {
                0 => String::new(),
                spans => format!(", {spans} kept out"),
            },
            counted(&self.outcomes),
            notes,
        );
        text.push_str(&format!("\n\nunread: {}; candidates left out: {}", counted(&self.unread), self.left_out));
        if !self.refused.is_empty() {
            text.push_str(&format!("\nrefused: {}", self.refused.join("; ")));
        }
        for line in &self.lines {
            text.push('\n');
            text.push_str(line);
        }
        text
    }
}

#[cfg(test)]
mod tests {
    use super::super::door::ScriptedDoor;
    use super::super::process::cancel_token;
    use super::*;
    use forms_dispatch::{ForkSpec, HarnessWant, this_vault};
    use std::sync::Mutex;

    fn id(n: u8) -> core_base::Id {
        super::super::drivers::raw_api::tests::id(&n.to_string())
    }

    fn occurrence() -> Occurrence {
        let spec = ForkSpec::occurrence(id(3), HarnessWant::default());
        let lane = LaneClaimArgs {
            lane: spec.lane(this_vault(), id(1), id(2)),
            run_id: id(2),
            home_term: 0,
            fork_incarnation: 1,
            ttl_ms: 300_000,
            spec: Some(spec),
        };
        Occurrence {
            run: "02".repeat(33),
            recipe: json!({"table": "memory.entity", "key": [1, 2, 3]}),
            place: json!("the vault"),
            work_places: vec![json!("a world")],
            lane,
            step_wait: Duration::from_millis(40),
        }
    }

    fn fence(occ: &Occurrence) -> ClaimFence {
        ClaimFence {
            home_term: 0,
            lane: occ.lane.lane.clone(),
            generation: 1,
            run_id: occ.lane.run_id,
            fork_incarnation: 1,
            stop_rev: 0,
            queue_rev: 0,
            expires_at: core_rows::scope::Moment(1),
        }
    }

    fn source(n: u8) -> Value {
        json!({"key": {"table": "memory.entity", "key": [n]}, "version": format!("v{n}")})
    }

    /// A vault that shows the recipe `path`, both switches as given, three owed spans and what they came to.
    fn vault(path: &'static str, wakes_on: bool, suggest_on: bool) -> ScriptedDoor {
        let occ = occurrence();
        ScriptedDoor::new(move |verb, args| match verb {
            "memory.read_row" => ScriptedDoor::done(json!({"row": {"body": {"kind": RECIPE_KIND, "fields": {"path": path}}}})),
            "setting.read" if args == WAKES_ON => ScriptedDoor::done(json!({"value": {"Bool": wakes_on}})),
            "setting.read" if args == REFUSED_PLACES => ScriptedDoor::done(json!({"value": {"List": []}})),
            "setting.read" => ScriptedDoor::done(json!({"value": {"Bool": suggest_on}})),
            "dispatch.lane.claim" => ScriptedDoor::done(json!(LaneClaimed::Claimed(fence(&occ)))),
            "dispatch.lane.settle" => ScriptedDoor::done(json!({})),
            "extract.owed.page" => ScriptedDoor::done(json!({"spans": [
                {"source": source(1), "state": "Owed"}, {"source": source(2), "state": "Owed"},
                {"source": source(3), "state": "Owed"}, {"source": source(4), "state": "Owed"}], "next": null})),
            "extract.candidates" => ScriptedDoor::done(json!({
                "candidates": [{"source": source(1), "value": "a"}, {"source": source(2), "value": "b"}, {"source": source(1), "value": "c"}],
                "unread": [{"source": source(3), "why": "RouteNotProved"}], "left_out": []})),
            "consolidate.settle" => ScriptedDoor::done(json!({"round": null, "items": [
                {"candidate": 0, "outcome": {"NewClaim": {"claim": {"table": "memory.claim", "key": [9]}}}},
                {"candidate": 1, "outcome": {"Held": {"why": "TaintedEvidence"}}},
                {"candidate": 2, "outcome": {"Supported": {"head": {"table": "memory.claim", "key": [8]}}}}]})),
            "extract.owed.done" => ScriptedDoor::done(json!({"changed": list(&args["spans"]).len(), "unchanged": 0})),
            "dreamer.pass" => ScriptedDoor::done(json!({"note": "the-note", "sources": list(&args["rows"]).len()})),
            other => panic!("the runner calls no {other}"),
        })
    }

    fn text_of(outcome: TurnOutcome) -> String {
        match outcome {
            TurnOutcome::Report { text, .. } => text,
            other => panic!("no report: {other:?}"),
        }
    }

    #[test]
    fn the_continuous_recipe_settles_what_is_owed_marks_what_was_answered_and_passes_over_it() {
        let door = vault(CONTINUOUS_FILE, true, true);
        let text = text_of(run(&door, &occurrence(), &cancel_token()));
        let verbs = door.verbs();
        let order = [
            "memory.read_row", "setting.read", "dispatch.lane.claim", "setting.read", "extract.owed.page", "extract.candidates",
            "consolidate.settle", "extract.owed.done", "dreamer.pass", "dispatch.lane.settle",
        ];
        assert_eq!(verbs, order);
        let calls = door.calls();
        let args_of = |verb: &str| calls.iter().find(|c| c.0 == verb).map(|c| c.1.clone()).unwrap();
        // The span the vault read and settled, and the one that held no candidate, are done; the held one and the
        // unread one stay owed.
        assert_eq!(args_of("extract.owed.done"), json!({"spans": [source(1), source(4)]}));
        let rows = json!([source(1)["key"], source(4)["key"], {"table": "memory.claim", "key": [9]}, {"table": "memory.claim", "key": [8]}]);
        assert_eq!(args_of("dreamer.pass"), json!({"rows": rows}));
        assert_eq!(args_of("extract.candidates"), json!({"sources": [source(1), source(2), source(3), source(4)]}));
        assert!(text.starts_with("Takeaway: dreamer.continuous: 4 span(s) owed at 1 place(s), 2 marked done, 2 left owed;"), "{text}");
        assert!(text.contains("Held 1, NewClaim 1, Supported 1") && text.contains("note the-note"), "{text}");
        assert!(text.contains("unread: RouteNotProved 1"), "{text}");
        let settled = args_of("dispatch.lane.settle");
        assert_eq!((settled["ended"].as_bool(), settled["takeaway"].as_str().map(|t| t.starts_with("dreamer.continuous:"))), (Some(true), Some(true)));
    }

    #[test]
    fn a_switch_that_is_off_and_a_recipe_off_the_list_run_nothing() {
        let off = vault(CONTINUOUS_FILE, false, true);
        assert!(text_of(run(&off, &occurrence(), &cancel_token())).contains("switched off"));
        assert_eq!(off.verbs(), ["memory.read_row", "setting.read"]);

        let quiet = vault(SUGGEST_FILE, true, false);
        assert!(text_of(run(&quiet, &occurrence(), &cancel_token())).contains(SUGGEST_ON));
        assert_eq!(quiet.verbs(), ["memory.read_row", "setting.read", "setting.read"]);

        // Suggestions switched on: no verb of the vault makes them yet, so nothing is read or written.
        let on = vault(SUGGEST_FILE, true, true);
        assert!(text_of(run(&on, &occurrence(), &cancel_token())).contains("no suggestion was written"));
        assert_eq!(on.verbs(), ["memory.read_row", "setting.read", "setting.read", "dispatch.lane.claim", "dispatch.lane.settle"]);

        for path in ["recipes/night.md", "recipes/continuous.md ", "", "../recipes/continuous.md"] {
            let other = vault(path, true, true);
            let outcome = run(&other, &occurrence(), &cancel_token());
            assert_eq!(outcome.word(), Some(WORD_UNKNOWN_RECIPE), "{path:?}");
            assert_eq!(other.verbs(), ["memory.read_row"]);
        }
        // A row that is no recipe of the Dreamer, or is not shown, is no recipe whatever its fields say.
        let shown = [json!(null), json!({"row": {"body": {"kind": "notes.note", "fields": {"path": CONTINUOUS_FILE}}}})];
        for row in shown {
            let door = ScriptedDoor::new(move |_, _| ScriptedDoor::done(row.clone()));
            assert_eq!(run(&door, &occurrence(), &cancel_token()).word(), Some(WORD_RECIPE_UNREADABLE));
            assert_eq!(door.verbs(), ["memory.read_row"]);
        }
    }

    #[test]
    fn a_refused_step_ends_the_plan_and_marks_nothing_and_a_refused_pass_is_an_answer() {
        let refusal = |verb: &str, word: &str| DoorError::Refusal { verb: verb.into(), word: word.into(), why: "no".into(), actor: None };
        let inner = vault(CONTINUOUS_FILE, true, true);
        let door = ScriptedDoor::new(move |verb, args| match verb {
            "consolidate.settle" => Err(refusal(verb, "consolidate.refused")),
            _ => inner.call(verb, args, None, None),
        });
        let outcome = run(&door, &occurrence(), &cancel_token());
        assert_eq!(outcome.word(), Some(WORD_STEP_REFUSED));
        assert_eq!((door.count("extract.owed.done"), door.count("dreamer.pass"), door.count("dispatch.lane.settle")), (0, 0, 1));

        let inner = vault(CONTINUOUS_FILE, true, true);
        let door = ScriptedDoor::new(move |verb, args| match verb {
            "dreamer.pass" => Err(refusal(verb, "dreamer.route_not_proved")),
            _ => inner.call(verb, args, None, None),
        });
        let text = text_of(run(&door, &occurrence(), &cancel_token()));
        assert!(text.contains("dreamer.pass was refused (dreamer.route_not_proved)") && text.contains("no note"), "{text}");
        assert_eq!(door.count("extract.owed.done"), 1, "what was settled is marked all the same");
    }

    #[test]
    fn a_held_step_is_asked_again_under_its_own_name_and_given_up_when_it_stays_held() {
        use std::sync::atomic::AtomicUsize;
        // The pass's model is reached by a send: the step is held twice, and then its answer is there.
        let (inner, held) = (vault(CONTINUOUS_FILE, true, true), AtomicUsize::new(0));
        let door = ScriptedDoor::new(move |verb, args| match verb {
            "dreamer.pass" if held.fetch_add(1, Ordering::SeqCst) < 2 => Err(DoorError::Held(verb.into())),
            _ => inner.call(verb, args, None, None),
        });
        let mut occ = occurrence();
        occ.step_wait = Duration::from_secs(30);
        let text = text_of(run(&door, &occ, &cancel_token()));
        assert!(text.contains("2 marked done") && text.contains("note the-note"), "{text}");
        let calls = door.calls();
        let names = |verb: &str| calls.iter().filter(|c| c.0 == verb).map(|c| c.2.clone().expect("a step has a name")).collect::<Vec<_>>();
        let asked = names("dreamer.pass");
        assert_eq!((asked.len(), asked[0] == asked[1], asked[1] == asked[2]), (3, true, true), "one step, one name: {asked:?}");
        // Every step has a name of its own.
        let steps = ["setting.read", "extract.owed.page", "extract.candidates", "consolidate.settle", "extract.owed.done", "dreamer.pass"];
        let each: std::collections::BTreeSet<String> = steps.iter().map(|verb| names(verb)[0].clone()).collect();
        assert_eq!(each.len(), steps.len(), "{each:?}");

        // A step that stays held (an approval nobody gives) is given up: nothing is marked, and the lane is let go.
        let inner = vault(CONTINUOUS_FILE, true, true);
        let door = ScriptedDoor::new(move |verb, args| match verb {
            "consolidate.settle" => Err(DoorError::Held(verb.into())),
            _ => inner.call(verb, args, None, None),
        });
        let outcome = run(&door, &occurrence(), &cancel_token());
        assert_eq!(outcome.word(), Some(WORD_STEP_HELD));
        assert!(door.count("consolidate.settle") > 1, "it was asked again while it was held");
        assert_eq!((door.count("extract.owed.done"), door.count("dreamer.pass"), door.count("dispatch.lane.settle")), (0, 0, 1));
    }

    /// `extract.candidates` keeps no answer. Where its model is reached by a send (or the Owner is asked first) it is
    /// held, the vault ends it by itself, and asked again it is done and says nothing. That nothing is no reading of
    /// the spans, and a new asking would be a new reading by the model: the step is asked once, the plan for the place
    /// ends, and nothing is settled, marked or passed over.
    #[test]
    fn a_reading_that_waits_or_an_answer_that_does_not_read_is_asked_once_and_marks_nothing() {
        let held = || Err(DoorError::Held("extract.candidates".into()));
        let nothing = |answer: Value| move || ScriptedDoor::done(answer.clone());
        let answers: Vec<Box<dyn Fn() -> crate::kagebunshin::door::DoorResult<Value> + Send + Sync>> = vec![
            Box::new(held),
            Box::new(nothing(Value::Null)),
            Box::new(nothing(json!({}))),
            Box::new(nothing(json!({"candidates": [], "left_out": []}))),
        ];
        for answer in answers {
            let inner = vault(CONTINUOUS_FILE, true, true);
            let door = ScriptedDoor::new(move |verb, args| match verb {
                "extract.candidates" => answer(),
                _ => inner.call(verb, args, None, None),
            });
            let mut occ = occurrence();
            occ.step_wait = Duration::from_secs(30);
            let outcome = run(&door, &occ, &cancel_token());
            assert_eq!(outcome.word(), Some(WORD_STEP_REFUSED));
            assert_eq!(door.count("extract.candidates"), 1, "asked once: each asking is a reading by the model");
            let marked = (door.count("consolidate.settle"), door.count("extract.owed.done"), door.count("dreamer.pass"));
            assert_eq!((marked, door.count("dispatch.lane.settle")), ((0, 0, 0), 1), "nothing is settled, marked or passed over");
            let TurnOutcome::Failed { why, .. } = outcome else { panic!("a failure: {outcome:?}") };
            assert!(why.contains(WORD_ANSWER_NOT_AT_HAND) && why.contains("0 marked done"), "{why}");
        }
    }

    #[test]
    fn a_stop_and_a_lane_that_is_not_held_end_the_runner_before_its_next_step() {
        let door = vault(CONTINUOUS_FILE, true, true);
        let cancel = cancel_token();
        cancel.store(true, Ordering::Release);
        assert!(matches!(run(&door, &occurrence(), &cancel), TurnOutcome::Cancelled));
        assert!(door.verbs().is_empty());

        let inner = vault(CONTINUOUS_FILE, true, true);
        let occ = occurrence();
        let queued = LaneClaimed::Queued { holder: id(7), generation: 2, queue_rev: 1, expires_at: core_rows::scope::Moment(9) };
        let door = ScriptedDoor::new(move |verb, args| match verb {
            "dispatch.lane.claim" => ScriptedDoor::done(json!(queued)),
            _ => inner.call(verb, args, None, None),
        });
        assert_eq!(run(&door, &occ, &cancel_token()).word(), Some(WORD_LANE_NOT_HELD));
        assert_eq!(door.verbs(), ["memory.read_row", "setting.read", "dispatch.lane.claim"]);

        // A claim that is due for its renewal and is refused it: overtaken, and nothing more is asked under it.
        let inner = vault(CONTINUOUS_FILE, true, true);
        let mut soon = occurrence();
        soon.lane.ttl_ms = 0;
        let door = ScriptedDoor::new(move |verb, args| match verb {
            "dispatch.lane.renew" => Err(DoorError::Refusal { verb: verb.into(), word: "dispatch.lane_stale".into(), why: "no".into(), actor: None }),
            _ => inner.call(verb, args, None, None),
        });
        assert_eq!(run(&door, &soon, &cancel_token()).word(), Some(WORD_LANE_NOT_HELD));
        assert_eq!(door.verbs(), ["memory.read_row", "setting.read", "dispatch.lane.claim", "dispatch.lane.renew"]);
    }

    fn place_in(world: core_base::Id, project: Option<core_base::Id>) -> Place {
        Place { project: project.map_or(Axis::Whole, Axis::One), ..Place::whole_world(world) }
    }

    /// The vault of [`vault`] with `dreamer.refused_places` answered as `listed`, and each owed row standing at the
    /// place `stands` says (`None`: its row is not shown).
    fn vault_that_keeps_out(listed: crate::kagebunshin::door::DoorResult<Value>, stands: fn(u64) -> Option<Place>) -> ScriptedDoor {
        let (inner, listed) = (vault(CONTINUOUS_FILE, true, true), Mutex::new(listed));
        ScriptedDoor::new(move |verb, args| match verb {
            "setting.read" if args == REFUSED_PLACES => match &*listed.lock().unwrap() {
                Ok(answer) => Ok(answer.clone()),
                Err(_) => Err(DoorError::Refusal { verb: verb.into(), word: "gate.not_admitted".into(), why: "no".into(), actor: None }),
            },
            "memory.read_row" if args["key"].as_array().is_some_and(|key| key.len() == 1) => match stands(args["key"][0].as_u64().unwrap()) {
                Some(place) => ScriptedDoor::done(json!({"row": {"place": place, "body": {"label": "the words of a row"}}})),
                None => ScriptedDoor::done(Value::Null),
            },
            _ => inner.call(verb, args, None, None),
        })
    }

    fn entries(texts: &[String]) -> crate::kagebunshin::door::DoorResult<Value> {
        let list: Vec<Value> = texts.iter().map(|text| json!({"Text": text})).collect();
        ScriptedDoor::done(json!({"value": {"List": list}}))
    }

    /// The steps that list, send, settle, mark or pass over what is owed.
    fn touched(door: &ScriptedDoor) -> [usize; 5] {
        ["extract.owed.page", "extract.candidates", "consolidate.settle", "extract.owed.done", "dreamer.pass"].map(|verb| door.count(verb))
    }

    /// Astra P1: the Owner's list is asked before anything of a place is. Every spelling the pass's own fence takes
    /// names the place here, and the other places of the same occurrence are worked at.
    #[test]
    fn a_place_the_owner_keeps_the_dreamer_out_of_is_passed_by_before_anything_is_listed_there() {
        let (world, refused, open) = (id(4), id(5), id(6));
        let hex = refused.to_hex();
        for text in [hex.clone(), hex[2..].to_owned(), hex[..8].to_owned(), hex[2..10].to_owned(), hex.to_uppercase(), format!(" {hex} ")] {
            let door = vault_that_keeps_out(entries(std::slice::from_ref(&text)), |_| Some(place_in(id(4), Some(id(6)))));
            let mut occ = occurrence();
            occ.work_places = vec![json!(place_in(world, Some(refused))), json!(place_in(world, Some(open)))];
            let said = text_of(run(&door, &occ, &cancel_token()));
            assert_eq!(touched(&door), [1, 1, 1, 1, 1], "{text}");
            let calls = door.calls();
            let asked: Vec<_> = calls.iter().filter(|c| c.1 == REFUSED_PLACES).collect();
            assert_eq!(asked.len(), 2, "the list is read at each place");
            assert!(said.contains("owed at 1 place(s) (1 more kept out by dreamer.refused_places), 2 marked done"), "{said}");
            assert!(said.contains("note the-note") && !said.contains("the words of a row"), "{said}");

            occ.work_places.truncate(1);
            let door = vault_that_keeps_out(entries(&[text]), |_| None);
            assert!(text_of(run(&door, &occ, &cancel_token())).contains("0 marked done"));
            assert_eq!((touched(&door), door.count("dispatch.lane.settle")), ([0; 5], 1));
        }
        // A world it names holds every place of that world.
        for project in [None, Some(open)] {
            let door = vault_that_keeps_out(entries(&[world.to_hex()]), |_| None);
            let mut occ = occurrence();
            occ.work_places = vec![json!(place_in(world, project))];
            text_of(run(&door, &occ, &cancel_token()));
            assert_eq!(touched(&door), [0; 5]);
        }
    }

    #[test]
    fn a_list_of_refused_places_that_does_not_read_keeps_the_runner_out_of_every_place() {
        let good = id(5).to_hex();
        let wrong = [
            entries(&["0132e28".into()]),
            entries(&[String::new()]),
            entries(&["the owner's home".into()]),
            entries(&["0".repeat(67)]),
            entries(&[good.clone(), "short".into()]),
            ScriptedDoor::done(json!({"value": {"List": [{"Int": 12_345_678}]}})),
            ScriptedDoor::done(json!({"value": {"Text": good}})),
            ScriptedDoor::done(json!({"value": {"Bool": false}})),
            ScriptedDoor::done(json!({"value": null})),
            ScriptedDoor::done(Value::Null),
            Err(DoorError::Held("refused".into())),
        ];
        for listed in wrong {
            let what = format!("{listed:?}");
            let door = vault_that_keeps_out(listed, |_| None);
            let mut occ = occurrence();
            occ.work_places = vec![json!(place_in(id(4), Some(id(6))))];
            let outcome = run(&door, &occ, &cancel_token());
            assert_eq!(outcome.word(), Some(WORD_STEP_REFUSED), "{what}");
            let TurnOutcome::Failed { why, .. } = outcome else { panic!("a failure: {outcome:?}") };
            assert!(why.contains(WORD_PLACE_REFUSED), "{what}: {why}");
            assert_eq!((touched(&door), door.count("dispatch.lane.settle")), ([0; 5], 1), "{what}");
        }
        // A list that names a place, and a place of work that names no world: whether it is that place is not known.
        for nowhere in [Value::Null, json!("a world"), json!({"world": "not an id"})] {
            let door = vault_that_keeps_out(entries(&[id(5).to_hex()]), |_| None);
            let mut occ = occurrence();
            occ.work_places = vec![nowhere];
            assert_eq!(run(&door, &occ, &cancel_token()).word(), Some(WORD_STEP_REFUSED));
            assert_eq!(touched(&door), [0; 5]);
        }
    }

    #[test]
    fn what_stands_further_in_where_the_dreamer_is_kept_out_is_taken_out_before_the_reading() {
        // At the world: the first span stands in the refused project, the second's place is not shown.
        let door = vault_that_keeps_out(entries(&[id(5).to_hex()]), |n| match n {
            1 => Some(place_in(id(4), Some(id(5)))),
            2 => None,
            3 => Some(place_in(id(4), None)),
            _ => Some(place_in(id(4), Some(id(6)))),
        });
        let mut occ = occurrence();
        occ.work_places = vec![json!(place_in(id(4), None))];
        let said = text_of(run(&door, &occ, &cancel_token()));
        let calls = door.calls();
        let args_of = |verb: &str| calls.iter().find(|c| c.0 == verb).map(|c| c.1.clone()).unwrap();
        assert_eq!(args_of("extract.candidates"), json!({"sources": [source(3), source(4)]}));
        assert_eq!(args_of("extract.owed.done"), json!({"spans": [source(4)]}));
        assert!(said.contains("2 span(s) stand where the Dreamer is kept out"), "{said}");
        assert!(said.lines().next().unwrap().contains("left owed, 2 kept out; outcomes"), "{said}");

        // A first page of refused spans alone does not keep the runner from what is owed behind it.
        let inner = vault_that_keeps_out(entries(&[id(5).to_hex()]), |n| Some(place_in(id(4), Some(id(if n == 9 { 5 } else { 6 })))));
        let door = ScriptedDoor::new(move |verb, args| match verb {
            "extract.owed.page" if args["after"].is_null() => {
                ScriptedDoor::done(json!({"spans": [{"source": source(9)}], "next": {"table": "extract.owed", "key": [1]}}))
            }
            _ => inner.call(verb, args, None, None),
        });
        text_of(run(&door, &occ, &cancel_token()));
        let calls = door.calls();
        let pages: Vec<_> = calls.iter().filter(|c| c.0 == "extract.owed.page").map(|c| c.1["after"].clone()).collect();
        assert_eq!(pages, [Value::Null, json!({"table": "extract.owed", "key": [1]})]);
        let read = calls.iter().find(|c| c.0 == "extract.candidates").map(|c| c.1.clone()).unwrap();
        assert_eq!(read, json!({"sources": [source(1), source(2), source(3), source(4)]}));
    }

    fn turn(n: u8) -> Value {
        json!({"key": {"table": "memory.turn", "key": [n]}, "version": format!("v{n}")})
    }

    /// The row of a turn as the Door shows it: its body is the stored bytes.
    fn turn_row(place: Place, kept: &[u8]) -> Value {
        let body = TurnBody {
            conversation: core_rows::conversation::ConversationId(id(1)),
            session: core_rows::conversation::SessionId(id(2)),
            author: id(3),
            at: core_rows::scope::Moment(1),
            follows: None,
            thread: None,
            text: "words nobody else is told".into(),
            level: 1,
            kept: kept.to_vec(),
        };
        json!({"row": {"place": place, "body": core_rows::form::encode(&body).unwrap()}})
    }

    /// A vault that owes `owed`, reads each span to one new claim of its own number, and shows the turns 1 and 2 as
    /// imported (2 further in, in a project), 3 as live and 4 not at all.
    fn vault_with_turns(owed: Vec<Value>) -> ScriptedDoor {
        let inner = vault(CONTINUOUS_FILE, true, true);
        ScriptedDoor::new(move |verb, args| match verb {
            "extract.owed.page" => {
                let spans: Vec<Value> = owed.iter().map(|source| json!({"source": source})).collect();
                ScriptedDoor::done(json!({"spans": spans, "next": null}))
            }
            "memory.read_row" if args["table"] == "memory.turn" => ScriptedDoor::done(match args["key"][0].as_u64().unwrap() {
                1 => turn_row(place_in(id(4), None), br#"{"imported": true}"#),
                2 => turn_row(place_in(id(4), Some(id(6))), br#"{"imported": true}"#),
                3 => turn_row(place_in(id(4), None), br#"{"imported": "true"}"#),
                _ => Value::Null,
            }),
            "extract.candidates" => {
                let found: Vec<Value> = list(&args["sources"]).iter().map(|source| json!({"source": source})).collect();
                ScriptedDoor::done(json!({"candidates": found, "unread": [], "left_out": []}))
            }
            "consolidate.settle" => {
                let items: Vec<Value> = list(&args["candidates"]).iter().enumerate().map(|(index, found)| {
                    let claim = json!({"table": "memory.claim", "key": found["source"]["key"]["key"]});
                    json!({"candidate": index, "outcome": {"NewClaim": {"claim": claim}}})
                }).collect();
                ScriptedDoor::done(json!({"items": items}))
            }
            // The pass refuses a call that names a turn that is not imported, whole.
            "dreamer.pass" if list(&args["rows"]).iter().any(|row| row["table"] == "memory.turn" && row["key"][0].as_u64() > Some(2)) => {
                Err(DoorError::Refusal { verb: verb.into(), word: "dreamer.source_not_shown".into(), why: "no".into(), actor: None })
            }
            _ => inner.call(verb, args, None, None),
        })
    }

    fn passes(door: &ScriptedDoor) -> Vec<Value> {
        door.calls().iter().filter(|c| c.0 == "dreamer.pass").map(|c| c.1["rows"].clone()).collect()
    }

    fn claim(n: u8) -> Value {
        json!({"table": "memory.claim", "key": [n]})
    }

    #[test]
    fn an_imported_turn_is_handed_to_the_pass_and_a_live_one_never_is() {
        let mut occ = occurrence();
        occ.work_places = vec![json!(place_in(id(4), None))];
        let went = |owed: Vec<Value>| {
            let door = vault_with_turns(owed.clone());
            let said = text_of(run(&door, &occ, &cancel_token()));
            assert!(said.contains(&format!("{} marked done", owed.len())), "every settled span is marked: {said}");
            assert!(!said.contains("words nobody else is told") && !said.contains("refused"), "{said}");
            assert_eq!(door.count("recall.ask"), 0);
            (passes(&door), said)
        };
        // Alone.
        assert_eq!(went(vec![turn(1)]).0, [json!([turn(1)["key"], claim(1)])]);
        // Beside an entity and a record.
        let record = json!({"key": {"table": "memory.record", "key": [8]}, "version": "v8"});
        let (beside, _) = went(vec![source(7), turn(1), record.clone()]);
        assert_eq!(beside, [json!([source(7)["key"], turn(1)["key"], record["key"], claim(7), claim(1), claim(8)])]);
        // A live turn, and one that is not shown, are settled and marked, and do not cost the others their note.
        let (mixed, said) = went(vec![turn(3), turn(1), turn(4)]);
        assert_eq!(mixed, [json!([turn(1)["key"], claim(3), claim(1), claim(4)])]);
        assert!(said.contains("2 turn(s) of them are live") && said.contains("note the-note"), "{said}");
        // One further in is passed over where it stands, with what it alone came to.
        let door = vault_with_turns(vec![turn(2), turn(1)]);
        text_of(run(&door, &occ, &cancel_token()));
        assert_eq!(passes(&door), [json!([turn(1)["key"], claim(1)]), json!([turn(2)["key"], claim(2)])]);
    }
}
