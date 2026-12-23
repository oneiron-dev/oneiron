//! What enters a run's receipt, and from where: the cut from the answer of the act that made it, a launch from what
//! it pinned, and the rest from the row itself at each write (`TrainBody::put_run`). Beside it, the files that the
//! reading of a run joins.

use super::beside_run;
use crate::forms::{FilePin, PinnedPlan, Prepared, RunDetails, RunReceipt, RunRow, RunState};
use crate::kinds;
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

/// The files a take kept beside a run, in path order.
pub(super) fn files_beside(view: &dyn View, run: Id) -> Vec<FilePin> {
    let mut files: Vec<FilePin> = view
        .scan(&kinds::TABLE_RUN, &beside_run(run, b"result/").key)
        .into_iter()
        .filter_map(|(_, row)| row.read_in_form().ok())
        .collect();
    files.sort_by(|a, b| a.name.cmp(&b.name));
    files
}
