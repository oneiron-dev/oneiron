//! The Gate supplies the reader's view. Queries, steps and arms never write
//! or widen that view. Run capture happens separately through the hook.

mod arms;
mod ask;
mod calibrate;
#[cfg(test)]
mod floor_tests;
mod operators;
mod plan_of;
mod plan_versions;
mod program_step;
mod render;
#[cfg(test)]
mod replies_of_today;
mod run_plan;
mod settings;
#[cfg(test)]
mod stand_in_tests;
mod stats;
mod step;
mod telemetry;
mod two_plans;
mod walk;

pub(crate) use program_step::CODE_VIEW;
pub(crate) use settings::Keys;

use crate::forms::{AskArgs, Mark, PrewarmArgs, PrewarmReply, Reply};
use crate::prewarm;
use crate::{PACK, declaration, verbs, words};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::store::{Batch, View};
use core_pack_api::{
    ActContext, Answer, CompiledBody, CoreCalls, Declaration, HookOutcome, HookPoint, Pin,
    read_input,
};
use std::collections::BTreeMap;
use std::sync::LazyLock;

static DECLARED: LazyLock<Declaration> = LazyLock::new(declaration);

/// The compiled body.
pub struct RecallBody;

impl CompiledBody for RecallBody {
    fn pin(&self) -> Pin {
        static PIN: LazyLock<Pin> = LazyLock::new(|| DECLARED.pin());
        (*PIN).clone()
    }

    fn call(
        &self,
        name: &Name,
        cx: &ActContext,
        view: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        if *name == verbs::RUN_RECORD {
            return record_run(cx, input);
        }
        if *name == verbs::STATS && input.len() > 64 * 1024 {
            return Err(refused(
                words::INPUT_REFUSED,
                "recall.stats input exceeds 64 KiB",
            ));
        }
        let verb = DECLARED
            .verbs
            .iter()
            .find(|verb| &verb.name == name)
            .ok_or_else(|| refused(words::INPUT_REFUSED, format!("{PACK} has no verb {name}")))?;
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
            return Ok(Answer {
                output: encode(&found, "the rows found")?,
                ..Answer::default()
            });
        }
        let reply = if *name == verbs::ASK {
            let args = decode(&frame.args)?;
            let mut reply = match warm_reply(cx, view, core, &args) {
                Some(reply) => reply,
                None => ask::ask(cx, view, core, &args)?,
            };
            // The hook writes the run later. Its ID can precede the stored row.
            reply.run = (reply.mark != Mark::Skipped && settings::capture_runs(&cx.settings))
                .then(|| crate::run_of(cx.act));
            reply
        } else if *name == verbs::STEP {
            step::step(cx, view, core, &decode(&frame.args)?)?
        } else {
            return Err(refused(
                words::INPUT_REFUSED,
                format!("{PACK} has no verb {name}"),
            ));
        };
        answer(reply)
    }

    /// Only the act ID crosses into the asynchronous run record.
    fn hook(
        &self,
        hook: &Name,
        cx: &ActContext,
        _view: &dyn View,
        point: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        if *hook != crate::HOOK_KEEP_RUN || point.verb != verbs::ASK {
            return Err(refused(
                words::INPUT_REFUSED,
                format!("{PACK} declares no hook {hook} on {}", point.verb),
            ));
        }
        let verb = DECLARED
            .verbs
            .iter()
            .find(|verb| verb.name == verbs::ASK)
            .ok_or_else(|| refused(words::INPUT_REFUSED, "no verb recall.ask"))?;
        let args: crate::forms::AskArgs = decode(&read_input(verb, &cx.place, &point.args)?.args)?;
        if !settings::capture_runs(&cx.settings)
            || settings::reader_tokens(&cx.settings, args.reader.as_deref()).is_none()
        {
            return Ok(Vec::new());
        }
        let work = postcard::to_allocvec(&crate::forms::RunWork { act: cx.act }).map_err(|e| {
            refused(
                words::INPUT_REFUSED,
                format!("the run's work does not encode: {e}"),
            )
        })?;
        Ok(vec![HookOutcome::Enqueue {
            verb: verbs::RUN_RECORD,
            input: work,
        }])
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

fn prewarm_budget_exceeded(view: &dyn View, core: &dyn CoreCalls, budget_ms: u64) -> bool {
    view.past_deadline()
        || core
            .act_spent_micros()
            .map_or(true, |spent| spent >= budget_ms.saturating_mul(1_000))
}

fn prewarm_draft(
    cx: &ActContext,
    view: &dyn View,
    core: &dyn CoreCalls,
    args: &PrewarmArgs,
) -> Result<PrewarmReply, Refusal> {
    // 1. O(1) argument bounds checks and mandatory deadline installation BEFORE any work
    //    (including normalization). Without a steady clock (`reads_end_by == None`), skip
    //    speculative work so `recall.prewarm` can never execute unbounded (P1-5).
    ask::check_named(&args.draft, &args.kinds, &[])?;
    ask::check_places(&args.places)?;
    let Some(budget_ms) = core.reads_end_by(Some(prewarm::DEFAULT_PREWARM_DEADLINE_MS)) else {
        return Ok(PrewarmReply {
            busy: true,
            ..PrewarmReply::default()
        });
    };
    if core_pack_api::body::speculative_work_skipped_here() {
        return Ok(PrewarmReply {
            busy: true,
            ..PrewarmReply::default()
        });
    }
    if prewarm_budget_exceeded(view, core, budget_ms) {
        return Ok(PrewarmReply::default());
    }
    let Some(_permit) = prewarm::global_gate().try_acquire() else {
        return Ok(PrewarmReply {
            busy: true,
            ..PrewarmReply::default()
        });
    };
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
    if prewarm_budget_exceeded(view, core, budget_ms) {
        return Ok(status);
    }
    let mut ask_args = prewarm::ask_from_prewarm(args);
    ask_args.deadline_ms = Some(budget_ms);
    let scope = prewarm::scope_key(cx, &ask_args, args.room, args.thread);
    let fresh = |reply: &Reply| still_visible(view, core, reply);
    if let Some(reply) =
        prewarm::try_lookup_fresh(&scope, &draft, cx.at, view.seq(), false, fresh)
    {
        if view.fault().is_some() || prewarm_budget_exceeded(view, core, budget_ms) {
            return Ok(status);
        }
        status.warmed = true;
        status.cache_hit = true;
        status.candidate_rows = reply.rows.len() as u32;
        return Ok(status);
    }
    if view.fault().is_some() || prewarm_budget_exceeded(view, core, budget_ms) {
        return Ok(status);
    }
    ask_args.plan = Some(lexical_plan());
    let mut reply = ask::ask(cx, view, core, &ask_args)?;
    if reply.mark == Mark::Partial
        || view.fault().is_some()
        || prewarm_budget_exceeded(view, core, budget_ms)
        || reply
            .why
            .iter()
            .any(|why| matches!(why, crate::forms::Why::Deadline { .. }))
    {
        status.warmed = false;
        status.candidate_rows = 0;
        return Ok(status);
    }
    reply.run = None;
    let candidate_rows = reply.rows.len() as u32;
    if prewarm::try_insert_at_seq(scope, draft, reply, cx.at, view.seq()) {
        status.warmed = true;
        status.candidate_rows = candidate_rows;
    } else {
        status.busy = true;
    }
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
    let work: crate::forms::RunWork =
        postcard::from_bytes(&core_pack_api::WorkTry::read(input)?.bytes).map_err(|e| {
            refused(
                words::INPUT_REFUSED,
                format!("the run's work does not read: {e}"),
            )
        })?;
    let run = crate::run_of(work.act);
    let row = crate::forms::RunRow {
        run,
        act: work.act,
        at: cx.at,
        sealed: false,
    };
    let draft = Draft::in_form(
        RowKey::new(crate::kinds::TABLE_RUN, run.to_stored().to_vec()),
        crate::kinds::RUN,
        cx.place.clone(),
        &row,
    )
    .map_err(|e| {
        refused(
            words::INPUT_REFUSED,
            format!("the run row does not encode: {e:?}"),
        )
    })?;
    let output = postcard::to_allocvec(&row).map_err(|e| {
        refused(
            words::INPUT_REFUSED,
            format!("the run row does not encode: {e}"),
        )
    })?;
    Ok(Answer {
        output,
        batch: Batch::new().put(draft),
        ..Answer::default()
    })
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
    let answer = Answer {
        output: encode(&reply, "the reply")?,
        ..Answer::default()
    };
    Ok(match word {
        Some(word) => answer.ending_in(word),
        None => answer,
    })
}

fn encode<T: serde::Serialize>(value: &T, what: &str) -> Result<Vec<u8>, Refusal> {
    postcard::to_allocvec(value)
        .map_err(|e| refused(words::INPUT_REFUSED, format!("{what} does not encode: {e}")))
}

fn decode<T: serde::de::DeserializeOwned>(args: &[u8]) -> Result<T, Refusal> {
    postcard::from_bytes(args).map_err(|e| {
        refused(
            words::INPUT_REFUSED,
            format!("the input does not decode: {e}"),
        )
    })
}

pub(crate) fn refused(word: Name, why: impl Into<String>) -> Refusal {
    Refusal::new(word, why.into())
}
