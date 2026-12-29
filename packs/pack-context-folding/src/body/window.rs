//! `fold.window`: what to put in the model's window before one model call, the pressure, and the
//! typed `SeatPlan` after the legacy `Window` postcard prefix. It writes nothing.

use super::ledger_rows::{RowMeta, StubRow, epoch_as_read, run_stubs_with_meta, span_sources};
use super::seat_sources::{SlotKind, VectorView, inspect_vector, read_closed_step};
use super::{Call, output};
use crate::fold_ledger::{FoldKind, escape_compacted_text, fold_handle};
use crate::forms::{
    ActiveStub, AppendEvent, AppendEventRef, EligiblePrefixEnd, EpochRef, KeyframeBody,
    KeyframeInLogRef, Mode, OutputBytes, OutputReadArgs, PositionReplacement, PrefixCutKind,
    Pressure, RawItem, RawPosition, SeatPlan, SourceIdentity, StandingKeyframe, StubLine, Window,
    WindowArgs, WindowWithPlan,
};
use crate::output_decay::{self, DecayPolicy, OUTPUT_WINDOW_BYTES, OutputView};
use crate::pressure::MarginLaw;
use crate::{keys, log_coverage, words};
use core_pack_api::Answer;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Refusal;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::memory::EntityId;
use core_pack_api::rows::scope::level;
use core_pack_api::rows::store::RowKey;
use std::collections::{BTreeMap, BTreeSet};

/// One stored output per closed step. The number is the step's own, not a position in
/// the caller's vector (which may have a Talk prefix or holes).
pub(super) fn output_handle(step: u64) -> String {
    format!("out:{step}")
}

pub(super) fn output_read(call: &Call<'_>, args: OutputReadArgs) -> Result<Answer, Refusal> {
    let gone = || Refusal::new(words::SOURCE_GONE, "no output shown for this handle");
    let step = args
        .handle
        .strip_prefix("out:")
        .and_then(|number| number.parse::<u64>().ok())
        .filter(|step| output_handle(*step) == args.handle)
        .ok_or_else(gone)?;
    let key = RowKey::new(
        crate::loop_step::STEP,
        [
            args.run.to_stored().as_slice(),
            b"/step/",
            &step.to_be_bytes(),
            b"/1",
        ]
        .concat(),
    );
    let shown = read_closed_step(call, args.run, &key)
        .filter(|step| step.band != level::SEALED && !step.projection.console.is_empty())
        .ok_or_else(gone)?;
    let bytes = shown.projection.console.as_bytes();
    let total = bytes.len() as u64;
    let from = args.from.min(total) as usize;
    let len = args.len.min(OUTPUT_WINDOW_BYTES as u64) as usize;
    let rest = &bytes[from..];
    Ok(Answer {
        output: output(&OutputBytes {
            bytes: rest[..len.min(rest.len())].to_vec(),
            total,
        }),
        ..Answer::default()
    })
}

fn output_policy(call: &Call<'_>) -> DecayPolicy {
    let mut policy = DecayPolicy::default();
    if let Some(Value::Map(after)) = call.cx.settings.get(&keys::OUTPUT_AFTER_TURNS) {
        let turns = |tier: &str| {
            after
                .get(tier)
                .and_then(Value::as_int)
                .and_then(|n| u64::try_from(n).ok())
        };
        policy.overview_after_turns = turns("overview").unwrap_or(policy.overview_after_turns);
        policy.stub_after_turns = turns("stub").unwrap_or(policy.stub_after_turns);
    }
    policy
}

/// Change only the view of the sandbox console. A stub never includes a preview; its
/// handle resolves through the same verified closed step on every read.
fn decay_console(
    console: &mut String,
    step: u64,
    now: u64,
    band: u8,
    policy: DecayPolicy,
) -> Result<(), Refusal> {
    if console.is_empty() {
        return Ok(());
    }
    let handle = output_handle(step);
    let total = console.len() as u64;
    let overview = format!("[{handle} · {total} bytes]");
    let view = policy
        .view(step, now, &overview, || {
            Ok::<_, Refusal>(band != level::SEALED)
        })?
        .map_err(|_| {
            Refusal::new(
                words::INPUT_UNREADABLE,
                "fold.output.after_turns: overview must not follow stub",
            )
        })?;
    match view {
        OutputView::Full => {
            if let Some(cap) = output_decay::window_read(total, OUTPUT_WINDOW_BYTES) {
                let end = console.floor_char_boundary(cap);
                console.truncate(end);
                console.push_str(&output_decay::window_note(end, total, &handle));
            }
        }
        OutputView::FullWithheld => *console = output_decay::WITHHELD_MARK.to_owned(),
        OutputView::Overview(text) => *console = text,
        OutputView::Stub => *console = handle,
    }
    Ok(())
}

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
    u64::try_from(percent).map_or(0, |percent| {
        u64::try_from(u128::from(window) * u128::from(percent) / 100).unwrap_or(u64::MAX)
    })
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

/// Reads an epoch entity's document at most once under the viewer for this `fold.window` call.
fn read_epoch_doc_once(
    call: &Call<'_>,
    cache: &mut BTreeMap<RowKey, Option<String>>,
    epoch_key: &RowKey,
) -> Option<String> {
    cache
        .entry(epoch_key.clone())
        .or_insert_with(|| {
            Id::from_stored(&epoch_key.key)
                .and_then(|id| call.core.memory().read_document(call.view, EntityId(id)))
        })
        .clone()
}

/// Legacy `StubLine::text`: full old stub text, using an already-read `summary_doc` for whole-span
/// epoch stubs so the document is read once under the viewer.
fn legacy_stub_text(row: &StubRow, summary_doc: Option<&str>) -> String {
    let mut record = row.record.clone();
    if let Some(summary) = summary_doc {
        record.summary = Some(summary.to_owned());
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

/// True when `row_key` has non-empty standing lineage with zero withheld sources covering every
/// resolved Memory lineage key of `from..=through`.
fn lineage_covers_span(
    call: &Call<'_>,
    vector: &VectorView,
    row_key: &RowKey,
    from: u64,
    through: u64,
) -> bool {
    let Some(sources) = call.core.memory().sources_of(call.view, row_key) else {
        return false;
    };
    if sources.not_shown != 0 || sources.shown.is_empty() {
        return false;
    }
    let mut expected = BTreeSet::new();
    for pos in from..=through {
        vector.collect_lineage_keys(pos, &mut expected);
    }
    !expected.is_empty()
        && expected
            .iter()
            .all(|key| sources.shown.iter().any(|shown| shown == key))
}

/// For a candidate already filtered by run, place and span order, check the exact shown keys,
/// complete Talk turn boundaries and standing lineage with zero withheld sources.
fn stub_evidence_holds(
    call: &Call<'_>,
    args: &WindowArgs,
    vector: &VectorView,
    stub_key: &RowKey,
    row: &StubRow,
) -> bool {
    if span_sources(&args.turns, row.record.from, row.record.through)
        .ok()
        .as_ref()
        != Some(&row.sources)
    {
        return false;
    }
    if !(row.record.from..=row.record.through).all(|pos| vector.is_shown(pos)) {
        return false;
    }
    if !vector.span_has_complete_talk_turns(row.record.from, row.record.through) {
        return false;
    }
    lineage_covers_span(call, vector, stub_key, row.record.from, row.record.through)
}

struct WholeStanding {
    epoch: Option<EpochRef>,
    summary_doc: String,
}

fn append_ref_of(event: &AppendEvent) -> AppendEventRef {
    AppendEventRef {
        at: event.at,
        fold: event.fold,
        stub_key: event.stub_key.clone(),
        stub_version: event.stub_version,
        stamped_at: event.stamped_at,
    }
}

/// Latest standing append event covered by a prefix ending at `end` (`event.at <= end`).
/// `events` must already be sorted in `(at, fold)` order.
fn latest_append_up_to(events: &[AppendEvent], end: u64) -> Option<AppendEventRef> {
    events
        .iter()
        .rfind(|event| event.at <= end)
        .map(append_ref_of)
}

/// Eligible complete prefix ends in order. Never split Talk or cross unseen/SEALED rows.
/// A private prefix needs a proven local writer, including at every cut after a closed step.
fn eligible_prefix_ends(
    call: &Call<'_>,
    turns: &[RowKey],
    vector: &VectorView,
    raw_from: u64,
    max_cold_end: Option<u64>,
    append_events: &[AppendEvent],
    mut band: u8,
) -> Vec<EligiblePrefixEnd> {
    let Some(max_cold) = max_cold_end else {
        return Vec::new();
    };
    let mut out = Vec::new();
    let mut pos = raw_from;
    let home = std::cell::LazyCell::new(|| super::owed_fold::writer_served_at_home(call));
    while pos <= max_cold {
        let (end, next_band) = match vector.slot(pos) {
            Some(SlotKind::TalkMessage(msg)) => {
                let Some((start, end)) = msg.complete_group else {
                    break;
                };
                if start != pos || end > max_cold {
                    break;
                }
                (end, msg.group_band)
            }
            Some(SlotKind::ClosedStep(step)) => (pos, step.band),
            Some(SlotKind::Record { band, .. }) => (pos, *band),
            _ => break,
        };
        band = band.max(next_band);
        if band == level::SEALED {
            break;
        }
        let cut_kind = if forms_model_call::may_hand_to_model(band, band > level::PUBLIC && *home) {
            PrefixCutKind::GeneratedSummary
        } else {
            PrefixCutKind::ReferenceOnly
        };
        out.push(EligiblePrefixEnd {
            end,
            key: turns[end as usize].clone(),
            cut_kind,
            latest_append_covered: latest_append_up_to(append_events, end),
        });
        pos = end + 1;
    }
    out
}

fn build_active_stub(
    turns: &[RowKey],
    stub_key: &RowKey,
    meta: &RowMeta,
    row: &StubRow,
    epoch_ref: Option<EpochRef>,
) -> ActiveStub {
    let (head, replacements) = if let Some(kind) = row.record.kind {
        let mut outputs_sorted: Vec<_> = row.record.outputs.iter().collect();
        outputs_sorted.sort_by_key(|output| output.step);
        let mut reps = Vec::with_capacity(outputs_sorted.len());
        for (index, folded) in outputs_sorted.into_iter().enumerate() {
            let rendered = match kind {
                FoldKind::Program => row.record.program_stub(folded.step, index == 0, |_| None),
                FoldKind::ReplOutput => row.record.output_stub(folded.step, index == 0),
            };
            if let Some(text) = rendered {
                reps.push(PositionReplacement {
                    position: folded.step,
                    key: turns[folded.step as usize].clone(),
                    text,
                    handles: folded.handles.clone(),
                    ids: folded.ids.clone(),
                });
            }
        }
        (row.record.kind_head(kind), reps)
    } else {
        (
            row.record
                .summary_free_ref(epoch_ref.as_ref().map(|e| e.number)),
            Vec::new(),
        )
    };

    ActiveStub {
        fold: row.record.fold,
        handle: fold_handle(row.record.fold),
        from: row.record.from,
        through: row.record.through,
        kind: row.record.kind,
        row_key: stub_key.clone(),
        row_version: meta.version,
        source_keys: row.sources.clone(),
        epoch: epoch_ref,
        head,
        handles: row.record.handles.clone(),
        ids: row.record.ids.clone(),
        replacements,
    }
}

fn build_keyframes(
    stubs: &[(RowKey, RowMeta, StubRow)],
    standing_whole: &[(usize, WholeStanding)],
    selected_number: Option<u64>,
) -> (
    Option<StandingKeyframe>,
    Vec<StandingKeyframe>,
    Vec<EpochRef>,
) {
    let mut epoch_keyframes: Vec<StandingKeyframe> = standing_whole
        .iter()
        .filter_map(|(idx, whole)| {
            let epoch = whole.epoch.as_ref()?.clone();
            let (stub_key, meta, row) = &stubs[*idx];
            let handle = fold_handle(row.record.fold);
            let in_log_ref = KeyframeInLogRef {
                fold: row.record.fold,
                handle: handle.clone(),
                epoch: epoch.clone(),
                stub_key: stub_key.clone(),
                stub_version: meta.version,
                text: row.record.summary_free_ref(Some(epoch.number)),
                handles: row.record.handles.clone(),
                ids: row.record.ids.clone(),
            };
            Some(StandingKeyframe {
                epoch,
                fold: row.record.fold,
                handle,
                stub_key: stub_key.clone(),
                stub_version: meta.version,
                body: KeyframeBody::EscapedDocument(escape_compacted_text(&whole.summary_doc)),
                in_log_ref,
            })
        })
        .collect();
    epoch_keyframes.sort_by_key(|kf| (kf.epoch.from, kf.epoch.number));

    let epochs: Vec<EpochRef> = epoch_keyframes.iter().map(|kf| kf.epoch.clone()).collect();
    let mut keyframe: Option<StandingKeyframe> = None;
    let mut earlier_keyframes: Vec<StandingKeyframe> = Vec::new();
    for kf in epoch_keyframes {
        if selected_number == Some(kf.epoch.number) && keyframe.is_none() {
            keyframe = Some(kf);
        } else {
            earlier_keyframes.push(kf);
        }
    }
    (keyframe, earlier_keyframes, epochs)
}

pub(crate) fn window(call: &Call<'_>, args: WindowArgs) -> Result<Answer, Refusal> {
    let vector = inspect_vector(call, args.run, &args.turns)?;
    let mode = mode(call);
    let pressure = pressure(call, args.used_tokens, args.window_tokens);
    let bounds =
        log_coverage::hot_policy_bounds(args.turns.len(), super::owed_fold::hot_steps(call));

    let mut window = Window {
        mode,
        epoch: None,
        stubs: Vec::new(),
        raw_from: 0,
        unfolded: Vec::new(),
        pressure,
        raw: Vec::new(),
    };
    let listed: Vec<u64> = (0..args.turns.len() as u64).collect();

    if mode != Mode::Own {
        window.raw = listed
            .into_iter()
            .filter(|pos| vector.is_shown(*pos))
            .collect();
        let mut sources = BTreeSet::new();
        let mut raw = Vec::with_capacity(window.raw.len());
        for &pos in &window.raw {
            if let Some(item) = vector.raw_position(pos) {
                raw.push(item);
                vector.collect_sources(pos, &mut sources);
            }
        }
        let plan = SeatPlan {
            keyframe: None,
            earlier_keyframes: Vec::new(),
            epochs: Vec::new(),
            spans: Vec::new(),
            raw,
            append_events: Vec::new(),
            hot_steps: bounds.hot_steps,
            hot_from: bounds.hot_from,
            max_cold_end: bounds.max_cold_end,
            eligible_prefix_ends: Vec::new(),
            latest_append_covered: None,
            sources: sources.into_iter().collect(),
        };
        return Ok(Answer {
            output: output(&WindowWithPlan { window, plan }),
            ..Answer::default()
        });
    }

    let stubs = run_stubs_with_meta(call, args.run);
    let mut doc_cache: BTreeMap<RowKey, Option<String>> = BTreeMap::new();

    // 1. Standing whole-span stubs (oldest/handle order, no overlap twice, document shown).
    let whole_candidates: Vec<(usize, Vec<u64>)> = stubs
        .iter()
        .enumerate()
        .filter(|(_, (_, _, row))| {
            row.record.kind.is_none() && row.record.from <= row.record.through
        })
        .map(|(idx, (_, _, row))| (idx, (row.record.from..=row.record.through).collect()))
        .collect();

    let Ok((standing_whole, whole_covering)) =
        log_coverage::cover_spans(&listed, whole_candidates, |&idx| {
            let (stub_key, _, row) = &stubs[idx];
            if !stub_evidence_holds(call, &args, &vector, stub_key, row) {
                return Ok::<_, std::convert::Infallible>(None);
            }
            if let Some(stub_epoch) = &row.epoch {
                if stub_epoch.from != row.record.from || stub_epoch.through != row.record.through {
                    return Ok(None);
                }
                let Some(epoch) = epoch_as_read(call, stub_epoch) else {
                    return Ok(None);
                };
                if !lineage_covers_span(
                    call,
                    &vector,
                    &epoch.key,
                    row.record.from,
                    row.record.through,
                ) {
                    return Ok(None);
                }
                let Some(doc) = read_epoch_doc_once(call, &mut doc_cache, &epoch.key)
                    .filter(|doc| !doc.trim().is_empty())
                else {
                    return Ok(None);
                };
                Ok(Some(WholeStanding {
                    epoch: Some(epoch),
                    summary_doc: doc,
                }))
            } else {
                let Some(doc) = row
                    .record
                    .summary
                    .as_ref()
                    .filter(|s| !s.trim().is_empty())
                    .cloned()
                else {
                    return Ok(None);
                };
                Ok(Some(WholeStanding {
                    epoch: None,
                    summary_doc: doc,
                }))
            }
        });

    // 2. Standing by-kind stubs, intersected with standing evidence and no overlap twice per kind.
    let mut standing_by_kind: Vec<usize> = Vec::new();
    for kind in [FoldKind::ReplOutput, FoldKind::Program] {
        let kind_candidates: Vec<(usize, Vec<u64>)> = stubs
            .iter()
            .enumerate()
            .filter(|(_, (_, _, row))| {
                row.record.kind == Some(kind) && row.record.from <= row.record.through
            })
            .map(|(idx, (_, _, row))| (idx, (row.record.from..=row.record.through).collect()))
            .collect();
        let Ok((standing_of_kind, _)) =
            log_coverage::cover_spans(&listed, kind_candidates, |&idx| {
                let (stub_key, _, row) = &stubs[idx];
                if row.epoch.is_some() || !stub_evidence_holds(call, &args, &vector, stub_key, row)
                {
                    return Ok::<_, std::convert::Infallible>(None);
                }
                // Verify recorded outputs lie inside the span without duplicate positions.
                let mut seen_steps = BTreeSet::new();
                for output in &row.record.outputs {
                    if output.step < row.record.from
                        || output.step > row.record.through
                        || !seen_steps.insert(output.step)
                    {
                        return Ok(None);
                    }
                }
                Ok(Some(()))
            });
        standing_by_kind.extend(standing_of_kind.into_iter().map(|(idx, ())| idx));
    }

    // 3. Whole-span coverage plan: failed masking stubs never suppress raw holes (even before a later epoch).
    let whole_coverage = log_coverage::Coverage {
        standing: standing_whole
            .iter()
            .map(|(idx, _)| (*idx, String::new()))
            .collect(),
        covering: whole_covering,
    };
    window.epoch = standing_whole
        .iter()
        .filter_map(|(_, whole)| whole.epoch.as_ref())
        .max_by_key(|epoch| epoch.number)
        .cloned();
    window.raw_from = window
        .epoch
        .as_ref()
        .map_or(0, |epoch| epoch.through.saturating_add(1));

    let (prefix, tail) =
        log_coverage::split_plan(&listed, &whole_coverage, |pos| vector.is_shown(*pos));
    window.raw = prefix
        .into_iter()
        .filter_map(|planned| match planned {
            log_coverage::PlannedTurn::Raw(turn) => Some(turn),
            log_coverage::PlannedTurn::Covered { .. } => None,
        })
        .chain(tail)
        .collect();

    // Map standing whole-span stub index -> WholeStanding for single-pass construction.
    let mut whole_map: BTreeMap<usize, &WholeStanding> = BTreeMap::new();
    for (idx, whole) in &standing_whole {
        whole_map.insert(*idx, whole);
    }

    // Collect every standing stub index (whole-span + by-kind), in handle order for legacy `window.stubs`.
    let mut standing_indices: Vec<usize> = standing_whole
        .iter()
        .map(|(idx, _)| *idx)
        .chain(standing_by_kind.iter().copied())
        .collect();
    standing_indices.sort_by_key(|&idx| stubs[idx].2.record.fold);

    // 4. Legacy `window.stubs` (handle order, full old stub text) and `window.unfolded` + `plan.append_events`.
    let mut append_events: Vec<AppendEvent> = Vec::new();
    let mut seen_appends: BTreeSet<(u64, u64)> = BTreeSet::new();
    let mut sources: BTreeSet<SourceIdentity> = BTreeSet::new();
    let mut spans: Vec<ActiveStub> = Vec::with_capacity(standing_indices.len());

    for &idx in &standing_indices {
        let (stub_key, meta, row) = &stubs[idx];
        let whole = whole_map.get(&idx).copied();
        let summary_doc = whole.map(|w| w.summary_doc.as_str());
        let epoch_ref = whole.and_then(|w| w.epoch.clone());

        window.stubs.push(StubLine {
            fold: row.record.fold,
            from: row.record.from,
            through: row.record.through,
            kind: row.record.kind,
            text: Some(legacy_stub_text(row, summary_doc)),
        });

        sources.insert(SourceIdentity {
            key: stub_key.clone(),
            version: meta.version,
        });
        if let Some(ep) = &epoch_ref {
            sources.insert(SourceIdentity {
                key: ep.key.clone(),
                version: ep.version,
            });
        }
        for pos in row.record.from..=row.record.through {
            vector.collect_sources(pos, &mut sources);
        }

        // Unfolds intersected with standing stubs only, ordered by `(at, fold)`.
        for &at in &row.unfolds {
            if seen_appends.insert((at, row.record.fold)) {
                window.unfolded.push((row.record.fold, at));
                append_events.push(AppendEvent {
                    at,
                    fold: row.record.fold,
                    handle: fold_handle(row.record.fold),
                    from: row.record.from,
                    through: row.record.through,
                    kind: row.record.kind,
                    stub_key: stub_key.clone(),
                    stub_version: meta.version,
                    source_keys: row.sources.clone(),
                    stamped_at: meta.stamped_at,
                });
            }
        }

        spans.push(build_active_stub(
            &args.turns,
            stub_key,
            meta,
            row,
            epoch_ref,
        ));
    }

    spans.sort_by_key(|span| (span.from, span.fold));
    window.unfolded.sort_by_key(|(fold, at)| (*at, *fold));
    append_events.sort_by_key(|event| (event.at, event.fold));

    // 5. Standing keyframes & epochs: distinguish escaped document from summary-free in-log reference.
    let (keyframe, earlier_keyframes, epochs) = build_keyframes(
        &stubs,
        &standing_whole,
        window.epoch.as_ref().map(|e| e.number),
    );

    // 6. Visible raw positions & their visibility-checked source identities.
    let policy = output_policy(call);
    let mut raw = Vec::with_capacity(window.raw.len());
    for &pos in &window.raw {
        if let Some(mut item) = vector.raw_position(pos) {
            if let (RawItem::ClosedStep(projection), Some(SlotKind::ClosedStep(step))) =
                (&mut item.item, vector.slot(pos))
            {
                decay_console(
                    &mut projection.console,
                    step.step,
                    args.step,
                    step.band,
                    policy,
                )?;
            }
            raw.push(item);
            vector.collect_sources(pos, &mut sources);
        }
    }
    // Handoffs follow the log, not interleaved with positional turns or counted as folds.
    let mut packet_band = level::PUBLIC;
    for (position, packet) in
        (args.turns.len() as u64..).zip(super::packet::visible(call, args.run))
    {
        packet_band = packet_band.max(packet.band);
        sources.insert(packet.source.clone());
        raw.push(RawPosition {
            position,
            key: packet.source.key,
            version: packet.source.version,
            item: RawItem::Record {
                kind: crate::kinds::PACKET,
                text: packet.text,
            },
        });
    }

    // 7. Eligible complete prefix ends & latest append event covered.
    let latest_append_covered = keyframe
        .as_ref()
        .and_then(|kf| latest_append_up_to(&append_events, kf.epoch.through));
    let eligible_prefix_ends = eligible_prefix_ends(
        call,
        &args.turns,
        &vector,
        window.raw_from,
        bounds.max_cold_end,
        &append_events,
        packet_band,
    );

    let plan = SeatPlan {
        keyframe,
        earlier_keyframes,
        epochs,
        spans,
        raw,
        append_events,
        hot_steps: bounds.hot_steps,
        hot_from: bounds.hot_from,
        max_cold_end: bounds.max_cold_end,
        eligible_prefix_ends,
        latest_append_covered,
        sources: sources.into_iter().collect(),
    };

    Ok(Answer {
        output: output(&WindowWithPlan { window, plan }),
        ..Answer::default()
    })
}
