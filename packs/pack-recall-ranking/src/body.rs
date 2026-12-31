//! The body of the ranked search. It runs only after the Gate judged the call; it reads through the act's view
//! and `core.memory()`, ranks what it is handed and never widens. A search, a step and each arm are reads and write
//! nothing; a caller can save plans, keep questions to judge them by and calibrate vector floors.

mod arms;
mod ask;
mod calibrate;
mod operators;
mod plan_of;
mod plan_versions;
mod program_step;
mod render;
mod run_plan;
mod stats;
mod step;
mod telemetry;
mod two_plans;
mod walk;
#[cfg(test)]
mod floor_tests;
#[cfg(test)]
mod replies_of_today;
#[cfg(test)]
mod run_plan_tests;
#[cfg(test)]
mod stand_in_tests;

pub(crate) use program_step::CODE_VIEW;

use crate::time_score::MAX_SEARCH_LIMIT;
use crate::declaration::{CAPTURE_RUNS, DEFAULT_ENTRY, FUSION_LIST_DEPTH, NO_SEARCH, ROWS_DEFAULT};
use crate::declaration::{FRAME_PLACE, PASSAGE_TOKENS};
use crate::effort_plan::{DEFAULT_HALF_LIFE_DAYS, Effort};
use crate::evidence_floors::{EvidenceFloors, NoMatchFloors};
use crate::claim_decay::{AccessPolicy, AgingPolicies};
use crate::linear_blend::BlendWeights;
use crate::forms::{AskArgs, Mark, PrewarmArgs, PrewarmReply, Reply};
use crate::prewarm;
use crate::reply_presentation::READER_TOKEN_BUDGET;
use crate::{PACK, declaration, keys, verbs, words};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::store::{Batch, View};
use core_pack_api::{ActContext, Answer, CompiledBody, CoreCalls, HookOutcome, HookPoint, Pin, SettingsInForce, read_input};
use std::collections::BTreeMap;

/// The compiled body.
pub struct RecallBody;

impl CompiledBody for RecallBody {
    fn pin(&self) -> Pin {
        declaration().pin()
    }

    fn call(&self, name: &Name, cx: &ActContext, view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        if *name == verbs::RUN_RECORD {
            return record_run(cx, input);
        }
        if *name == verbs::STATS && input.len() > 64 * 1024 {
            return Err(refused(
                words::INPUT_REFUSED,
                "recall.stats input exceeds 64 KiB",
            ));
        }
        let d = declaration();
        let verb = d.verbs.iter().find(|verb| &verb.name == name).ok_or_else(|| refused(words::INPUT_REFUSED, format!("{PACK} has no verb {name}")))?;
        let frame = read_input(verb, &cx.place, input)?;
        if *name == verbs::STATS {
            return stats::answer(cx, view, core, decode(&frame.args)?);
        }
        if *name == verbs::OUTCOME_PUT {
            return telemetry::outcome_put(cx, view, decode(&frame.args)?);
        }
        if *name == verbs::EXPLAIN {
            return telemetry::explain(cx, view, decode(&frame.args)?);
        }
        if *name == verbs::RUN_DROP {
            return telemetry::run_drop(cx, view, decode(&frame.args)?);
        }
        if *name == verbs::PRUNE {
            return telemetry::prune(cx, view, decode(&frame.args)?);
        }
        if *name == verbs::PREWARM {
            let status = prewarm_draft(cx, view, core, &decode(&frame.args)?)?;
            return Ok(Answer {
                output: encode(&status, "the prewarm result")?,
                batch: Batch::new(),
                ..Answer::default()
            });
        }
        if *name == verbs::FLOOR_CALIBRATE {
            return calibrate::calibrate(cx, view, decode(&frame.args)?);
        }
        if *name == verbs::PLAN_SAVE {
            return plan_versions::save(cx, view, core, decode(&frame.args)?);
        }
        if *name == verbs::PLAN_GET {
            return plan_versions::get(cx, view, core, &decode(&frame.args)?);
        }
        if *name == verbs::QUESTION_PUT {
            return two_plans::keep_question(cx, view, core, decode(&frame.args)?);
        }
        if *name == verbs::PLAN_MAKE {
            return two_plans::make(view, core, &decode(&frame.args)?);
        }
        if *name == verbs::PLAN_RUN {
            return two_plans::run(cx, view, core, &decode(&frame.args)?);
        }
        if *name == verbs::PLAN_COMPARE {
            return two_plans::compare(view, core, &decode(&frame.args)?);
        }
        let ops = operators::Reads { view, core };
        if *name == verbs::OP_RERANK {
            return operators::answer(&frame.args, |args| ops.rerank(args));
        }
        if *name == verbs::OP_DIFFUSE {
            return operators::answer(&frame.args, |args| ops.diffuse(args));
        }
        if *name == verbs::OP_DIVERSIFY {
            return operators::answer(&frame.args, |args| ops.diversify(args));
        }
        if *name == verbs::OP_EXPAND {
            return operators::answer(&frame.args, |args| ops.expand(args));
        }
        if crate::arms::ALL.contains(name) {
            let found = arms::arm(cx, view, core, name, decode(&frame.args)?)?;
            return Ok(Answer { output: encode(&found, "the rows found")?, ..Answer::default() });
        }
        let reply = if *name == verbs::ASK {
            let args = decode(&frame.args)?;
            let mut reply = match warm_reply(cx, view, core, &args) {
                Some(reply) => reply,
                None => ask::ask(cx, view, core, &args, None)?,
            };
            // With `recall.capture.runs` on, an ask that was not skipped has a run, whose row the work enqueued after
            // it writes; the id may still name no row when the core lands the act without its work (NOTES.md).
            reply.run = (reply.mark != Mark::Skipped && Keys::read(&cx.settings).capture_runs).then(|| crate::run_of(cx.act));
            reply
        } else if *name == verbs::STEP {
            step::step(cx, view, core, &decode(&frame.args)?)?
        } else {
            return Err(refused(words::INPUT_REFUSED, format!("{PACK} has no verb {name}")));
        };
        answer(reply)
    }

    /// `recall.keep_run`, after `recall.ask`: one piece of the work `recall.run.record` holding the ask's act id,
    /// unless `recall.capture.runs` is off or `recall.reader_budget` is `none` for the ask's reader (skipped: no run
    /// row, no run id).
    fn hook(&self, hook: &Name, cx: &ActContext, _view: &dyn View, point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        if *hook != crate::HOOK_KEEP_RUN || point.verb != verbs::ASK {
            return Err(refused(words::INPUT_REFUSED, format!("{PACK} declares no hook {hook} on {}", point.verb)));
        }
        let d = declaration();
        let verb = d.verbs.iter().find(|verb| verb.name == verbs::ASK).ok_or_else(|| refused(words::INPUT_REFUSED, "no verb recall.ask"))?;
        let args: crate::forms::AskArgs = decode(&read_input(verb, &cx.place, &point.args)?.args)?;
        let keys = Keys::read(&cx.settings);
        if !keys.capture_runs || keys.reader_tokens(args.reader.as_deref()).is_none() {
            return Ok(Vec::new());
        }
        let work = postcard::to_allocvec(&crate::forms::RunWork { act: cx.act }).map_err(|e| refused(words::INPUT_REFUSED, format!("the run's work does not encode: {e}")))?;
        Ok(vec![HookOutcome::Enqueue { verb: verbs::RUN_RECORD, input: work }])
    }
}

/// The speculative plan cannot follow a saved plan, invoke a program or ask for an embedding.
fn lexical_plan() -> crate::plan::PlanAsked {
    use crate::plan::{Decision, Next, Operation, Plan, PlanAsked, Process, Round};
    let decision = Decision {
        operations: vec![
            Operation::Blend {
                weights: BTreeMap::new(),
            },
            Operation::Cut { rows: None },
            Operation::Pack { tokens: None },
        ],
        next: Next::Return,
    };
    PlanAsked::Written(Plan {
        name: verbs::PREWARM.as_str().into(),
        rounds: vec![Round {
            gather: vec![crate::arms::WORDS.into()],
            process: Process::Fixed(decision),
        }],
    })
}

fn prewarm_draft(
    cx: &ActContext,
    view: &dyn View,
    core: &dyn CoreCalls,
    args: &PrewarmArgs,
) -> Result<PrewarmReply, Refusal> {
    let draft = prewarm::normalize_draft(&args.draft);
    let len = draft.text.chars().count();
    let mut status = PrewarmReply {
        normalized_len: len as u32,
        ..PrewarmReply::default()
    };
    if len < prewarm::MIN_DRAFT_CHARS {
        status.skipped_short = true;
        return Ok(status);
    }
    let Some(_permit) = prewarm::global_gate().try_acquire() else {
        status.busy = true;
        return Ok(status);
    };
    ask::check_named(&args.draft, &args.kinds, &[])?;
    ask::check_places(&args.places)?;
    let mut ask_args = prewarm::ask_from_prewarm(args);
    let scope = prewarm::scope_key(cx, &ask_args, args.room, args.thread);
    let fresh = |reply: &Reply| still_visible(view, core, reply);
    status.warmed = true;
    if let Some(reply) = prewarm::lookup_fresh(&scope, &draft, cx.at, false, fresh) {
        status.cache_hit = true;
        status.candidate_rows = reply.rows.len() as u32;
        return Ok(status);
    }
    ask_args.plan = Some(lexical_plan());
    let mut reply = ask::ask(cx, view, core, &ask_args, None)?;
    reply.run = None;
    status.candidate_rows = reply.rows.len() as u32;
    prewarm::global_cache()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .insert(scope, draft, reply, cx.at);
    Ok(status)
}

fn warm_reply(
    cx: &ActContext,
    view: &dyn View,
    core: &dyn CoreCalls,
    args: &AskArgs,
) -> Option<Reply> {
    if !prewarm::has_prewarmed()
        || args.plan.is_some()
        || args.vector.is_some()
        || args.vector_space.is_some()
        || args.window.is_some()
        || !args.seeds.is_empty()
        || args.spread_stretches.is_some()
        || args.deadline_ms.is_some()
        || args.writer_classes.is_some()
        || args.include_vectors.is_some()
        || !args.required_places.is_empty()
        || ask::check_ceilings(args).is_err()
        || args.question.trim().len() < prewarm::MIN_DRAFT_CHARS
    {
        return None;
    }
    let draft = prewarm::normalize_draft(&args.question);
    if draft.text.chars().count() < prewarm::MIN_DRAFT_CHARS {
        return None;
    }
    // A plain AskArgs names no room or thread. Neither absence is a wildcard.
    let scope = prewarm::scope_key(cx, args, None, None);
    prewarm::lookup_fresh(&scope, &draft, cx.at, true, |reply| {
        still_visible(view, core, reply)
    })
}

fn still_visible(view: &dyn View, core: &dyn CoreCalls, reply: &Reply) -> bool {
    // An empty reply has no version to validate against new writes.
    if reply.rows.is_empty() {
        return false;
    }
    let memory = core.memory();
    for (i, served) in reply.rows.iter().enumerate() {
        let Some(row) = memory.read_row(view, &served.key) else {
            return false;
        };
        if row.version() != served.version {
            return false;
        }
        // Document edits and the visibility of source references can change independently.
        if let Some(heads) = reply.document_versions.as_ref().and_then(|v| v[i].as_ref())
            && ask::words_and_document_version_of(core, view, &served.key, &row)
                .1
                .as_ref()
                != Some(heads)
        {
            return false;
        }
        if !served.sources.is_empty()
            && memory
                .sources_of(view, &served.key)
                .is_none_or(|s| s.shown != served.sources)
        {
            return false;
        }
    }
    reply
        .cut
        .iter()
        .all(|cut| memory.read_row(view, &cut.key).is_some())
}

/// `recall.run.record`, the entry of the pack's one kind of work: the run row of the ask whose act the hook named,
/// keyed by its run id, at the ask's place. A second try writes the same row again.
fn record_run(cx: &ActContext, input: &[u8]) -> Result<Answer, Refusal> {
    use core_pack_api::rows::store::{Draft, RowKey};
    let work: crate::forms::RunWork = postcard::from_bytes(&core_pack_api::WorkTry::read(input)?.bytes).map_err(|e| refused(words::INPUT_REFUSED, format!("the run's work does not read: {e}")))?;
    let run = crate::run_of(work.act);
    let row = crate::forms::RunRow {
        run,
        act: work.act,
        at: cx.at,
        sealed: false,
    };
    let draft = Draft::in_form(RowKey::new(crate::kinds::TABLE_RUN, run.to_stored().to_vec()), crate::kinds::RUN, cx.place.clone(), &row).map_err(|e| refused(words::INPUT_REFUSED, format!("the run row does not encode: {e:?}")))?;
    let output = postcard::to_allocvec(&row).map_err(|e| refused(words::INPUT_REFUSED, format!("the run row does not encode: {e}")))?;
    Ok(Answer { output, batch: Batch::new().put(draft), ..Answer::default() })
}

/// The reply as the output, its receipt ending in the word of its mark (none for a full reply).
fn answer(reply: Reply) -> Result<Answer, Refusal> {
    let word = match reply.mark {
        Mark::Full => None,
        Mark::Degraded => Some(words::DEGRADED),
        Mark::Partial => Some(words::PARTIAL),
        Mark::Abstained => Some(words::ABSTAINED),
        Mark::Skipped => Some(words::SKIPPED),
        // The loop ended as its caller asked: nothing was read and nothing is wrong.
        Mark::Stopped => None,
    };
    let answer = Answer { output: encode(&reply, "the reply")?, ..Answer::default() };
    Ok(match word {
        Some(word) => answer.ending_in(word),
        None => answer,
    })
}

fn encode<T: serde::Serialize>(value: &T, what: &str) -> Result<Vec<u8>, Refusal> {
    postcard::to_allocvec(value).map_err(|e| refused(words::INPUT_REFUSED, format!("{what} does not encode: {e}")))
}

fn decode<T: serde::de::DeserializeOwned>(args: &[u8]) -> Result<T, Refusal> {
    postcard::from_bytes(args).map_err(|e| refused(words::INPUT_REFUSED, format!("the input does not decode: {e}")))
}

pub(crate) fn refused(word: Name, why: impl Into<String>) -> Refusal {
    Refusal::new(word, why.into())
}

/// The values of the pack's keys in force for the act, each read with today's value where the act holds none.
pub(crate) struct Keys {
    pub effort_default: Effort,
    /// Which saved plan each effort is answered by ([`Keys::saved_plan`]).
    pub effort_plans: BTreeMap<String, Value>,
    pub rows_default: u32,
    pub reader_budget: BTreeMap<String, Value>,
    /// Whether the act holds a value of that key, as every act of the core does. Without one the code's budget cuts.
    pub budget_named: bool,
    /// The longest a row's words are served whole, in tokens; 0: whole rows.
    pub passage_tokens: usize,
    pub list_depth: usize,
    /// What `recall.floor` says ([`Keys::floors`]), or which of its entries do not read.
    floors: Result<NoMatchFloors, String>,
    pub half_lives: BTreeMap<String, Value>,
    pub blend_weights: BlendWeights,
    pub aging: AgingPolicies,
    pub capture_runs: bool,
    /// An ask that names no place looks inside the place of its act; else wherever its asker reads.
    pub inside_frame_place: bool,
}

impl Keys {
    pub fn read(settings: &SettingsInForce) -> Keys {
        let int = |key: &Name, default: i64| match settings.get(key) {
            Some(Value::Int(n)) if *n >= 0 => *n,
            _ => default,
        };
        let map = |key: &Name| match settings.get(key) {
            Some(Value::Map(map)) => map.clone(),
            _ => BTreeMap::new(),
        };
        let effort_default = match settings.get(&keys::EFFORT_DEFAULT) {
            Some(Value::Name(name)) => Effort::from_name(name.as_str()),
            Some(Value::Text(text)) => Effort::from_name(text),
            _ => None,
        };
        Keys {
            effort_default: effort_default.unwrap_or_default(),
            effort_plans: map(&keys::EFFORT_PLANS),
            rows_default: u32::try_from(int(&keys::ROWS_DEFAULT, ROWS_DEFAULT)).unwrap_or(u32::MAX),
            reader_budget: map(&keys::READER_BUDGET),
            budget_named: settings.get(&keys::READER_BUDGET).is_some(),
            // The core hands an act a value of every key its pack declares; one that holds none is served as it was
            // before there was a key, whole rows.
            passage_tokens: settings.get(&keys::PASSAGE_TOKENS).map_or(0, |_| {
                usize::try_from(int(&keys::PASSAGE_TOKENS, PASSAGE_TOKENS)).unwrap_or(usize::MAX)
            }),
            // A depth past the ceiling of the code would lift the ceiling of every read with it: today's value.
            list_depth: usize::try_from(int(&keys::FUSION_LIST_DEPTH, FUSION_LIST_DEPTH)).ok().filter(|depth| *depth <= MAX_SEARCH_LIMIT).unwrap_or(FUSION_LIST_DEPTH as usize),
            floors: floors_of(&map(&keys::FLOOR)),
            half_lives: map(&keys::DECAY_HALF_LIFE),
            blend_weights: weights_of(&map(&keys::BLEND_WEIGHTS)),
            aging: aging_of(&map(&keys::DECAY_ACCESS)),
            capture_runs: settings.get(&keys::CAPTURE_RUNS).and_then(Value::as_bool).unwrap_or(CAPTURE_RUNS),
            // Any other word leaves today's value, everything.
            inside_frame_place: match settings.get(&keys::INSIDE_DEFAULT) {
                Some(Value::Name(name)) => name.as_str() == FRAME_PLACE,
                Some(Value::Text(text)) => text == FRAME_PLACE,
                _ => false,
            },
        }
    }

    /// The floors a vector score is judged by. Refused while an entry of `recall.floor` does not read: the refusal
    /// names the entry, which is never left out in silence.
    pub fn floors(&self) -> Result<&NoMatchFloors, Refusal> {
        let floors = self.floors.as_ref();
        floors.map_err(|why| refused(words::INPUT_REFUSED, why))
    }

    /// The entry of `recall.effort.plans` for an effort; `None`: it names none for it.
    pub fn saved_plan(&self, effort: Effort) -> Option<&str> {
        match self.effort_plans.get(effort.name())? {
            Value::Text(entry) => Some(entry),
            Value::Name(entry) => Some(entry.as_str()),
            _ => None,
        }
    }

    /// The reader's budget: `None` when it is `none` (no ranked search), else the tokens (0: no cut).
    pub fn reader_tokens(&self, reader: Option<&str>) -> Option<u64> {
        let entry = reader.and_then(|reader| self.reader_budget.get(reader)).or_else(|| self.reader_budget.get(DEFAULT_ENTRY));
        match entry {
            Some(Value::Text(text)) if text == NO_SEARCH => None,
            Some(Value::Name(name)) if name.as_str() == NO_SEARCH => None,
            Some(Value::Int(n)) if *n >= 0 => Some(*n as u64),
            _ => Some(READER_TOKEN_BUDGET as u64),
        }
    }

    /// The half-life in days of a kind: its entry, else the map's `default`, else today's default.
    pub fn half_life_days(&self, kind: &str) -> f64 {
        match self.half_lives.get(kind).or_else(|| self.half_lives.get(DEFAULT_ENTRY)) {
            Some(Value::Int(days)) if *days > 0 => *days as f64,
            _ => f64::from(DEFAULT_HALF_LIFE_DAYS),
        }
    }
}

/// The policies of `recall.decay.access`: one floor in thousandths for the three classes. A policy out of range is not
/// taken (refused, never clamped): today's stands.
fn aging_of(map: &BTreeMap<String, Value>) -> AgingPolicies {
    let today = AgingPolicies::today();
    let floor = match map.get("floor") {
        Some(Value::Int(n)) => *n as f32 / 1000.0,
        _ => today.standard.floor,
    };
    let policy = |name: &str, today: AccessPolicy| {
        let days = match map.get(name) {
            Some(Value::Int(n)) => *n as f64,
            _ => today.half_life_secs / 86_400.0,
        };
        AccessPolicy::checked(days, floor).unwrap_or(today)
    };
    AgingPolicies { durable: policy("durable_days", today.durable), standard: policy("standard_days", today.standard), ephemeral: policy("ephemeral_days", today.ephemeral) }
}

/// The weights of `recall.blend.w` in thousandths; an entry missing or below zero leaves its seed weight.
fn weights_of(map: &BTreeMap<String, Value>) -> BlendWeights {
    let seed = BlendWeights::seed();
    let weight = |name: &str, seed: f32| match map.get(name) {
        Some(Value::Int(n)) if *n >= 0 => *n as f32 / 1000.0,
        _ => seed,
    };
    BlendWeights {
        recency: weight("recency", seed.recency),
        salience: weight("salience", seed.salience),
        confidence: weight("confidence", seed.confidence),
        gravity: weight("gravity", seed.gravity),
        relevance: weight("relevance", seed.relevance),
    }
}

/// The floors of the key: a pair under `<space>/<kind>`, one under `<space>` for every kind there, and one under
/// `default` for every space with none of its own. `Err`: the entries that do not read as one of these, each by name. A
/// pair out of range is never clamped. Hex space names ignore case; kind names do not. Two entries
/// for the same key are refused rather than choosing one in map order.
fn floors_of(map: &BTreeMap<String, Value>) -> Result<NoMatchFloors, String> {
    let mut floors = NoMatchFloors::default();
    let mut unread = Vec::new();
    // `default` is not a hex space id, so it has no kinds.
    let is_space = |space: &str| !space.is_empty() && space.bytes().all(|b| b.is_ascii_hexdigit());
    let is_kind = |kind: &str| !kind.is_empty() && !kind.contains('/');
    for (entry, value) in map {
        match (entry.split_once('/'), floors_in_hundredths(value)) {
            (None, Some(pair)) if entry == DEFAULT_ENTRY => floors.pair = Some(pair),
            (None, Some(pair)) if is_space(entry) => {
                if floors.by_space.insert(entry.to_ascii_lowercase(), pair).is_some() {
                    unread.push(format!("{entry:?}"));
                }
            }
            (Some((space, kind)), Some(pair)) if is_space(space) && is_kind(kind) => {
                let of_space = floors.keyed.entry(space.to_ascii_lowercase()).or_default();
                if of_space.insert(kind.to_owned(), pair).is_some() {
                    unread.push(format!("{entry:?}"));
                }
            }
            _ => unread.push(format!("{entry:?}")),
        }
    }
    if unread.is_empty() {
        return Ok(floors);
    }
    Err(format!(
        "these entries of {} do not read: {}. An entry is named `<space>/<kind>`, `<space>` (the \
         space's id in hex) or `default`, and holds {{\"weak\": w, \"strong\": s}} and nothing else, \
         in whole hundredths (30 is a cosine of 0.30), 0 <= w <= s <= 100",
        keys::FLOOR,
        unread.join(", ")
    ))
}

/// One pair of floors, as an entry of `recall.floor` holds it (`declaration::floor_pair`): its two numbers and no more.
fn floors_in_hundredths(value: &Value) -> Option<EvidenceFloors> {
    let Value::Map(pair) = value else { return None };
    let hundredths = |name: &str| match pair.get(name) {
        Some(Value::Int(n)) => Some(*n as f32 / 100.0),
        _ => None,
    };
    let floors = EvidenceFloors::checked(hundredths("weak")?, hundredths("strong")?);
    floors.ok().filter(|_| pair.len() == 2)
}
