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

type StoredStub = (RowKey, RowMeta, StubRow);

enum StubText {
    Stored,
    Document(EpochRef, String),
}

fn standing_text(
    call: &Call<'_>,
    turns: &[RowKey],
    vector: &VectorView,
    (key, _, row): &StoredStub,
    cache: &mut BTreeMap<RowKey, Option<String>>,
) -> Option<StubText> {
    let record = &row.record;
    let (from, through) = (record.from, record.through);
    if (record.kind.is_some() && row.epoch.is_some())
        || span_sources(turns, from, through).ok()? != row.sources
        || !(from..=through).all(|pos| vector.is_shown(pos))
        || !vector.span_has_complete_talk_turns(from, through)
        || !lineage_covers_span(call, vector, key, from, through)
    {
        return None;
    }
    if record.kind.is_some() {
        let mut seen = BTreeSet::new();
        return record
            .outputs
            .iter()
            .all(|output| (from..=through).contains(&output.step) && seen.insert(output.step))
            .then_some(StubText::Stored);
    }
    let Some(stored) = &row.epoch else {
        return record
            .summary
            .as_ref()
            .filter(|s| !s.trim().is_empty())
            .map(|_| StubText::Stored);
    };
    if stored.from != from || stored.through != through {
        return None;
    }
    let epoch = epoch_as_read(call, stored)?;
    if !lineage_covers_span(call, vector, &epoch.key, from, through) {
        return None;
    }
    let doc = read_epoch_doc_once(call, cache, &epoch.key).filter(|s| !s.trim().is_empty())?;
    Some(StubText::Document(epoch, doc))
}

/// Each kind competes for coverage independently, oldest handle first. Only whole spans
/// suppress raw positions, so a withdrawn epoch leaves a raw hole before any later epoch.
fn standing_stubs(
    call: &Call<'_>,
    args: &WindowArgs,
    vector: &VectorView,
    listed: &[u64],
) -> (Vec<(StoredStub, StubText)>, BTreeMap<u64, usize>) {
    let mut stubs = run_stubs_with_meta(call, args.run);
    let mut cache = BTreeMap::new();
    let mut standing = Vec::new();
    let mut whole_covering = BTreeMap::new();
    for kind in [None, Some(FoldKind::ReplOutput), Some(FoldKind::Program)] {
        if stubs.is_empty() {
            break;
        }
        let candidates = stubs
            .extract_if(.., |(_, _, row)| row.record.kind == kind)
            .filter(|(_, _, row)| row.record.through < listed.len() as u64)
            .map(|stub| {
                let record = &stub.2.record;
                let positions = (record.from..=record.through).collect();
                (stub, positions)
            });
        let Ok((accepted, covering)) = log_coverage::cover_spans(listed, candidates, |stub| {
            Ok::<_, std::convert::Infallible>(standing_text(
                call,
                &args.turns,
                vector,
                stub,
                &mut cache,
            ))
        });
        if kind.is_none() {
            whole_covering = covering;
        }
        standing.extend(accepted);
    }
    standing.sort_by_key(|((_, _, row), _)| row.record.fold);
    (standing, whole_covering)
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

fn render_stub(
    turns: &[RowKey],
    (key, meta, row): StoredStub,
    text: StubText,
) -> (StubLine, ActiveStub, Option<StandingKeyframe>) {
    let mut record = row.record;
    let epoch = match text {
        StubText::Stored => None,
        StubText::Document(epoch, doc) => {
            record.summary = Some(doc);
            Some(epoch)
        }
    };
    let mut legacy = record.stub();
    let head = record.summary_free_ref(epoch.as_ref().map(|e| e.number));
    let mut replacements = Vec::new();
    if let Some(kind) = record.kind {
        // Legacy clients read stored order. The typed plan attaches the note to the earliest step.
        let first = record.outputs.iter().map(|output| output.step).min();
        let note = record.note.as_deref();
        replacements.reserve(record.outputs.len());
        for (index, output) in record.outputs.into_iter().enumerate() {
            let stored = note.filter(|_| index == 0);
            let ordered = note.filter(|_| Some(output.step) == first);
            let mut text = output.stub_text(kind, record.fold, stored);
            legacy.push('\n');
            legacy.push_str(&text);
            if stored != ordered {
                text = output.stub_text(kind, record.fold, ordered);
            }
            replacements.push(PositionReplacement {
                position: output.step,
                key: turns[output.step as usize].clone(),
                text,
                handles: output.handles,
                ids: output.ids,
            });
        }
        replacements.sort_by_key(|replacement| replacement.position);
    }
    let line = StubLine {
        fold: record.fold,
        from: record.from,
        through: record.through,
        kind: record.kind,
        text: Some(legacy),
    };
    let span = ActiveStub {
        fold: record.fold,
        handle: fold_handle(record.fold),
        from: record.from,
        through: record.through,
        kind: record.kind,
        row_key: key,
        row_version: meta.version,
        source_keys: row.sources,
        epoch,
        head,
        handles: record.handles,
        ids: record.ids,
        replacements,
    };
    let frame = span
        .epoch
        .as_ref()
        .zip(record.summary.as_deref())
        .map(|(epoch, doc)| keyframe(&span, epoch.clone(), doc));
    (line, span, frame)
}

fn keyframe(span: &ActiveStub, epoch: EpochRef, doc: &str) -> StandingKeyframe {
    StandingKeyframe {
        fold: span.fold,
        handle: span.handle.clone(),
        stub_key: span.row_key.clone(),
        stub_version: span.row_version,
        body: KeyframeBody::EscapedDocument(escape_compacted_text(doc)),
        in_log_ref: KeyframeInLogRef {
            fold: span.fold,
            handle: span.handle.clone(),
            epoch: epoch.clone(),
            stub_key: span.row_key.clone(),
            stub_version: span.row_version,
            text: span.head.clone(),
            handles: span.handles.clone(),
            ids: span.ids.clone(),
        },
        epoch,
    }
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

    let (standing, covered) = if mode == Mode::Own {
        standing_stubs(call, &args, &vector, &listed)
    } else {
        Default::default()
    };
    let mut earlier_keyframes = Vec::new();
    let mut append_events = Vec::new();
    let mut seen_appends = BTreeSet::new();
    let mut sources = BTreeSet::new();
    let mut spans = Vec::with_capacity(standing.len());
    for (stub, text) in standing {
        let (key, meta, row) = &stub;
        sources.insert(SourceIdentity {
            key: key.clone(),
            version: meta.version,
        });
        for pos in row.record.from..=row.record.through {
            vector.collect_sources(pos, &mut sources);
        }
        for &at in &row.unfolds {
            if seen_appends.insert((at, row.record.fold)) {
                append_events.push(AppendEvent {
                    at,
                    fold: row.record.fold,
                    handle: fold_handle(row.record.fold),
                    from: row.record.from,
                    through: row.record.through,
                    kind: row.record.kind,
                    stub_key: key.clone(),
                    stub_version: meta.version,
                    source_keys: row.sources.clone(),
                    stamped_at: meta.stamped_at,
                });
            }
        }
        let (line, span, frame) = render_stub(&args.turns, stub, text);
        if let Some(frame) = frame {
            sources.insert(SourceIdentity {
                key: frame.epoch.key.clone(),
                version: frame.epoch.version,
            });
            earlier_keyframes.push(frame);
        }
        window.stubs.push(line);
        spans.push(span);
    }

    spans.sort_by_key(|span| (span.from, span.fold));
    append_events.sort_by_key(|event| (event.at, event.fold));
    window.unfolded = append_events
        .iter()
        .map(|event| (event.fold, event.at))
        .collect();

    window.epoch = earlier_keyframes
        .iter()
        .map(|kf| &kf.epoch)
        .max_by_key(|ep| ep.number)
        .cloned();
    window.raw_from = window
        .epoch
        .as_ref()
        .map_or(0, |epoch| epoch.through.saturating_add(1));
    earlier_keyframes.sort_by_key(|kf| (kf.epoch.from, kf.epoch.number));
    let epochs = earlier_keyframes
        .iter()
        .map(|kf| kf.epoch.clone())
        .collect();
    let keyframe = window.epoch.as_ref().and_then(|epoch| {
        let index = earlier_keyframes
            .iter()
            .position(|kf| kf.epoch.number == epoch.number)?;
        Some(earlier_keyframes.remove(index))
    });

    let policy = (mode == Mode::Own).then(|| output_policy(call));
    let mut raw = Vec::new();
    for pos in listed.into_iter().filter(|pos| !covered.contains_key(pos)) {
        let Some(mut item) = vector.raw_position(pos) else {
            continue;
        };
        if let Some(policy) = policy
            && let (RawItem::ClosedStep(projection), Some(SlotKind::ClosedStep(step))) =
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
        window.raw.push(pos);
        raw.push(item);
        vector.collect_sources(pos, &mut sources);
    }

    let eligible_prefix_ends = if mode == Mode::Own {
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

        eligible_prefix_ends(
            call,
            &args.turns,
            &vector,
            window.raw_from,
            bounds.max_cold_end,
            &append_events,
            packet_band,
        )
    } else {
        Vec::new()
    };

    let latest_append_covered = keyframe
        .as_ref()
        .and_then(|kf| latest_append_up_to(&append_events, kf.epoch.through));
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
