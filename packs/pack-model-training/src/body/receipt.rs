//! What enters a run's receipt, and from where: the cut from the answer of the act that made it, a launch from what
//! it pinned, a take from what the compute told, and the rest from the row itself at each write
//! (`TrainBody::put_run`). Beside it, the files that the reading of a run joins.

use super::beside_run;
use crate::formats::KeptFile;
use crate::forms::{
    Attempt, AttemptEnd, Controls, Evidence, FilePin, Measure, PinnedPlan, Prepared, ProbeOutcome,
    RunDetails, RunReceipt, RunRow, RunState, gpu,
};
use crate::pure::{TOLD_MAX, as_pinned};
use crate::timeline::{DataTimeline, MixturePin};
use crate::{gpu as gpu_names, kinds};
use core_pack_api::ActContext;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::store::{Row, View};

/// The receipt of a cut: who made it, in which act and where, the share the caller chose, and what the act answers.
pub(super) fn of_cut(cx: &ActContext, held_out_permille: u16, cut: &Prepared) -> RunReceipt {
    RunReceipt {
        prepared_by: cx.actor,
        prepared_for: cx.for_whom,
        act: cx.act,
        place: cx.place,
        held_out_permille,
        training: cut.training.clone(),
        held_out: cut.held_out.clone(),
        exact_overlaps: cut.exact_overlaps,
        left_out: cut.left_out.clone(),
        launch: RunDetails::default(),
        take: RunDetails::default(),
    }
}

/// Adds to the receipt what the launch of a run did. `put_run` writes it. A run without a receipt gets none: its cut
/// was not taken down, and is not made up.
pub(super) fn add_launch(body: &mut RunRow, told: RunDetails) {
    if let Some(receipt) = &mut body.receipt {
        receipt.launch.add(told);
    }
}

/// The same for the take of a run.
pub(super) fn add_take(body: &mut RunRow, told: RunDetails) {
    if let Some(receipt) = &mut body.receipt {
        receipt.take.add(told);
    }
}

/// What `gpu-jobs` tells of a run by its order: the bounds the order ran under, and every attempt at it with where it
/// ran, how it ended and what it cost. A tool, a feature or a reason in the order's rows was typed: none is taken.
pub(super) fn of_order(seen: &gpu::OrderSeen) -> Evidence {
    let (order, asked) = (&seen.row, &seen.row.request);
    let claims = asked.devices.iter();
    let controls = Controls {
        threads: asked.threads,
        memory_mib: asked.memory_mib,
        disk_mib: asked.disk_mib,
        whole_machine: asked.whole_machine,
        devices: claims
            .map(|claim| (claim.kind.clone(), claim.count, claim.memory_mib))
            .collect(),
        cutoff_ms: order.cutoff_ms,
        network: order.network.clone(),
        retry_on: order.retry_on.clone(),
        stop: seen
            .cancelled
            .as_ref()
            .map(|stop| (stop.why.clone(), stop.at)),
    };
    let attempt = |(n, row): &(u16, gpu::AttemptRow)| {
        let placed = seen.placements.iter().find(|(of, _)| of == n);
        let placed = placed.map(|(_, placement)| placement);
        Attempt {
            n: *n,
            machine: row.machine,
            devices: placed.map_or_else(Vec::new, |placement| {
                placement.devices.iter().map(|id| as_pinned(id)).collect()
            }),
            box_id: placed.and_then(|placement| placement.box_id),
            hold: placed.and_then(|placement| placement.hold),
            started_at: row.started_at,
            end: row.end.as_ref().map(|end| AttemptEnd {
                cause: end.cause.clone(),
                exit: end.exit,
                occupied_ms: end.occupied_ms,
                checkpoint: end.checkpoint,
            }),
        }
    };
    let attempts: Vec<Attempt> = seen.attempts.iter().map(attempt).collect();
    let well = |end: &AttemptEnd| end.cause == gpu_names::EXITED && end.exit == Some(0);
    let ended_well = attempts.iter().filter(|a| a.end.as_ref().is_some_and(well));
    Evidence {
        controls: Some(controls),
        succeeded: ended_well.map(|attempt| attempt.n).max(),
        attempts,
        ..Evidence::default()
    }
}

/// What a service outside tells of a run in its report. Its names and reasons are texts of its own, so each is taken as
/// [`as_pinned`] takes it. A timeline is taken whole or not at all: cut short, it would tell of another training.
pub(super) fn of_service(
    mut measures: Vec<Measure>,
    mut probes: Vec<ProbeOutcome>,
    timeline: Option<DataTimeline>,
) -> Evidence {
    let told = measures.len() + probes.len() + usize::from(timeline.is_some());
    measures.truncate(TOLD_MAX);
    for measure in &mut measures {
        measure.name = as_pinned(&measure.name);
    }
    probes.retain(|probe| probe.max_logit_difference.is_finite());
    probes.truncate(TOLD_MAX);
    for probe in &mut probes {
        probe.probe = as_pinned(&probe.probe);
    }
    let phases = timeline.filter(|timeline| timeline.validate().is_ok());
    let phases = phases.and_then(pinned);
    let taken = measures.len() + probes.len() + usize::from(phases.is_some());
    Evidence {
        measures,
        probes,
        phases,
        left_out: (told - taken) as u64,
        ..Evidence::default()
    }
}

/// A timeline with each of its texts as [`as_pinned`] takes it; `None` when its phases and the sources of their
/// mixtures are more than [`TOLD_MAX`].
fn pinned(mut timeline: DataTimeline) -> Option<DataTimeline> {
    let mut lines = 0;
    let mut pin = |mixture: &mut MixturePin| {
        lines += 1 + mixture.weights.len();
        let weights = std::mem::take(&mut mixture.weights).into_iter();
        let pinned = weights.map(|(source, weight)| (as_pinned(&source), weight));
        mixture.weights = pinned.collect();
    };
    for phase in &mut timeline.planned {
        pin(&mut phase.mixture);
    }
    for phase in &mut timeline.executed {
        pin(&mut phase.mixture);
        if let Some(parent) = &mut phase.parent {
            parent.reason = as_pinned(&parent.reason);
        }
    }
    (lines <= TOLD_MAX).then_some(timeline)
}

/// Adds what a launch pinned in the row, the plan of a start by a skill's version, and the Settings in force for its
/// act. No erase reaches the row, so a value that may hold what a person typed (a text, a list, a map) stays out of it.
pub(super) fn add_pinned(cx: &ActContext, body: &mut RunRow, plan: Option<PinnedPlan>) {
    let typed = |value: &Value| matches!(value, Value::Text(_) | Value::List(_) | Value::Map(_));
    let mut settings = cx.settings.clone();
    settings.retain(|_, value| !typed(value));
    let program = match body.state {
        RunState::Dispatching { workload, .. } => workload,
        RunState::Ticketed { workload, .. } => Some(workload),
        _ => None,
    };
    let pinned = RunDetails {
        settings: Some(settings),
        base: body.base.clone(),
        recipe: Some(body.recipe.clone()),
        program,
        plan,
        ..RunDetails::default()
    };
    add_launch(body, pinned);
}

/// What the machine of an attempt read of itself. Each reading is the machine's own text. The name of a tool was asked
/// for, so it is taken as a pin is.
pub(super) fn of_machine(told: gpu::RanOn) -> gpu::RanOn {
    let tools = told.tools.into_iter().take(TOLD_MAX);
    let tools = tools.map(|(name, version)| (as_pinned(&name), version));
    gpu::RanOn {
        tools: tools.collect(),
        ..told
    }
}

/// The run as it is written over `row`, its receipt completed from the two: the order a run leaves behind when its
/// state stops naming it (a give-up can find an order whose launch never heard of it), and the checkpoint a take
/// kept.
pub(super) fn completed(row: &Row, body: &RunRow) -> RunRow {
    let mut body = body.clone();
    if let Ok(RunState::Ordered { order }) = row.read_in_form::<RunRow>().map(|was| was.state) {
        let left = RunDetails {
            order: Some(order),
            ..RunDetails::default()
        };
        add_launch(&mut body, left);
    }
    let kept = RunDetails {
        result: body.checkpoint,
        ..RunDetails::default()
    };
    add_take(&mut body, kept);
    body
}

/// The files a take kept beside a run, in path order. A row of before files were kept by kind and in parts holds the
/// pin alone.
pub(super) fn files_beside(view: &dyn View, run: Id) -> Vec<FilePin> {
    let pin = |row: Row| match row.read_in_form() {
        Ok(KeptFile(_, pin, _)) => Some(pin),
        Err(_) => row.read_in_form().ok(),
    };
    let mut files: Vec<FilePin> = view
        .scan(&kinds::TABLE_RUN, &beside_run(run, b"result/").key)
        .into_iter()
        .filter_map(|(_, row)| pin(row))
        .collect();
    files.sort_by(|a, b| a.name.cmp(&b.name));
    files
}
