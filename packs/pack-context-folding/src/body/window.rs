//! `fold.window`: what to put in the model's window before one model call, and the pressure. It writes nothing.

use super::ledger_rows::{StubRow, run_rows};
use super::{Call, output};
use crate::fold_ledger::FoldKind;
use crate::forms::{EpochRef, Mode, Pressure, StubLine, Window, WindowArgs};
use crate::{keys, log_coverage};
use crate::pressure::MarginLaw;
use core_pack_api::Answer;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Refusal;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::memory::EntityId;

/// Who folds, as `fold.mode` says; a value the pack does not know folds nothing.
fn mode(call: &Call<'_>) -> Mode {
    match call.cx.settings.get(&keys::MODE) {
        Some(Value::Text(mode)) if mode == "self" => Mode::Own,
        Some(Value::Text(mode)) if mode == "harness" => Mode::Harness,
        None => Mode::Own,
        _ => Mode::Off,
    }
}

/// `percent` of the window, rounded down; a share past the largest count is the largest count, one below zero none.
pub(crate) fn percent_of(window: u64, percent: i64) -> u64 {
    u64::try_from(percent).map_or(0, |percent| u64::try_from(u128::from(window) * u128::from(percent) / 100).unwrap_or(u64::MAX))
}

/// None below the soft threshold, Soft from it, Hard from the hard one. The soft threshold is `fold.pressure.soft`
/// percent of the window, or, absent, the ported margin law at its seeds (no fold has measured it in this pack yet).
pub(crate) fn pressure(call: &Call<'_>, used: u64, window: u64) -> Pressure {
    let soft = match call.cx.settings.get(&keys::PRESSURE_SOFT) {
        Some(Value::Int(percent)) => percent_of(window, *percent),
        _ => MarginLaw::new().fold_at(window),
    };
    let hard = match call.cx.settings.get(&keys::PRESSURE_HARD) {
        Some(Value::Int(percent)) => percent_of(window, *percent),
        _ => window,
    };
    if used >= hard {
        Pressure::Hard
    } else if used >= soft {
        Pressure::Soft
    } else {
        Pressure::None
    }
}

/// The text a fold shows in its span's place: a whole fold's stub; a fold by kind's head, then each folded step's
/// own stub with its handles (a program's speech is read from the run's record, which this pack does not read yet).
fn stub_text(call: &Call<'_>, row: &StubRow) -> String {
    let mut record = row.record.clone();
    // A whole fold's words are its epoch's document, read through the caller's view.
    if let Some(epoch) = &row.epoch {
        record.summary = Id::from_stored(&epoch.key.key).and_then(|id| call.core.memory().read_document(call.view, EntityId(id)));
    }
    let mut text = record.stub();
    for (index, folded) in record.outputs.iter().enumerate() {
        let step = match record.kind {
            Some(FoldKind::Program) => record.program_stub(folded.step, index == 0, |_| None),
            _ => record.output_stub(folded.step, index == 0),
        };
        if let Some(step) = step {
            text.push('\n');
            text.push_str(&step);
        }
    }
    text
}

pub(crate) fn window(call: &Call<'_>, args: WindowArgs) -> Result<Answer, Refusal> {
    let mode = mode(call);
    let pressure = pressure(call, args.used_tokens, args.window_tokens);
    let mut window = Window { mode, epoch: None, stubs: Vec::new(), raw_from: 0, unfolded: Vec::new(), pressure, raw: Vec::new() };
    let listed: Vec<u64> = (0..args.turns.len() as u64).collect();
    let shown = |turn: &u64| usize::try_from(*turn).ok().and_then(|at| args.turns.get(at)).is_some_and(|key| call.view.get(key).is_some());
    if mode != Mode::Own {
        window.raw = listed.into_iter().filter(shown).collect();
        return Ok(Answer { output: output(&window), ..Answer::default() });
    }
    // The rows of a fold are given only to a reader of every turn it folds: a reader who may not read one of
    // them is shown neither its stub nor its epoch, and reads those turns raw.
    let rows = run_rows(call, args.run);
    // Each epoch shown to this reader, oldest first, with its turns in the caller's list: it stands for them when its
    // stub was written from exactly those turns (the read plan's standing check, ported).
    let shown_epochs: Vec<(EpochRef, Vec<u64>)> = rows
        .stubs
        .iter()
        .filter_map(|(_, row)| {
            let epoch = super::ledger_rows::epoch_as_read(call, row.epoch.as_ref()?)?;
            let stands = super::ledger_rows::span_sources(&args.turns, epoch.from, epoch.through).ok().as_ref() == Some(&row.sources);
            stands.then(|| (epoch.clone(), (epoch.from..=epoch.through).collect()))
        })
        .collect();
    let Ok(coverage) = log_coverage::cover_turns(&listed, shown_epochs, |_| Ok::<_, std::convert::Infallible>(Some(String::new())));
    // The standing epoch, by key and by its row's version as this reader's view gives it (none if not shown).
    window.epoch = coverage.standing.iter().map(|(epoch, _)| epoch.clone()).max_by_key(|epoch| epoch.number);
    window.raw_from = window.epoch.as_ref().map_or(0, |epoch| epoch.through.saturating_add(1));
    let (prefix, tail) = log_coverage::split_plan(&listed, &coverage, shown);
    window.raw = prefix.into_iter().filter_map(|planned| if let log_coverage::PlannedTurn::Raw(turn) = planned { Some(turn) } else { None }).chain(tail).collect();
    window.stubs = rows
        .stubs
        .iter()
        .map(|(_, row)| StubLine { fold: row.record.fold, from: row.record.from, through: row.record.through, kind: row.record.kind, text: Some(stub_text(call, row)) })
        .collect();
    window.unfolded = rows.stubs.iter().flat_map(|(_, row)| row.unfolds.iter().map(|at| (row.record.fold, *at))).collect();
    window.unfolded.sort_by_key(|(fold, at)| (*at, *fold));
    Ok(Answer { output: output(&window), ..Answer::default() })
}
