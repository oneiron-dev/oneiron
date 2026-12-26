//! `recall.floor.calibrate`: replace the one pair for a space only after the input is sound.

use super::{encode, refused};
use crate::declaration::DEFAULT_ENTRY;
use crate::evidence_floors::EvidenceFloors;
use crate::floor_probe::{
    ADMISSION_PROBE_PAIRS, FloorSource, ProbeDiagnostic, calibrate_from_embeddings,
};
use crate::forms::{FloorCalibrateArgs, FloorProbeRow};
use crate::{kinds, words};
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::store::{Batch, Draft, Expected, RowKey, View};
use core_pack_api::{ActContext, Answer};

fn key(space: &str) -> RowKey {
    RowKey::new(kinds::TABLE_FLOOR_PROBE, space.as_bytes())
}

pub(super) fn stored(view: &dyn View, space: &str) -> Option<FloorProbeRow> {
    view.get(&key(space))?.read_in_form().ok()
}

pub(super) fn calibrate(
    cx: &ActContext,
    view: &dyn View,
    args: FloorCalibrateArgs,
) -> Result<Answer, Refusal> {
    let mut probe = measured(args)?;
    let key = key(&probe.space);
    let previous = view.get(&key);
    let expected = previous
        .as_ref()
        .map_or(Expected::Absent, |row| Expected::Version(row.version()));
    let mut batch = Batch::new().expect(key.clone(), expected);
    // An unreachable endpoint does not displace a measurement of this very binding.
    if probe.source == FloorSource::ModelDefFallback
        && let Some(previous) = previous
        && let Ok(held) = previous.read_in_form::<FloorProbeRow>()
        && held.binding == probe.binding
        && held.source == FloorSource::AutoProbed
    {
        probe = held;
    } else {
        let draft = Draft::in_form(key, kinds::FLOOR_PROBE, cx.place, &probe).map_err(|e| {
            refused(
                words::INPUT_REFUSED,
                format!("the calibration does not encode: {e:?}"),
            )
        })?;
        batch = batch.put(draft);
    }
    Ok(Answer {
        output: encode(&probe, "the calibration")?,
        batch,
        ..Answer::default()
    })
}

fn measured(args: FloorCalibrateArgs) -> Result<FloorProbeRow, Refusal> {
    let FloorCalibrateArgs {
        space,
        binding,
        query_vectors,
        doc_vectors,
        model_default,
    } = args;
    if space != binding.space
        || space.trim().is_empty()
        || space.contains('/')
        || space == DEFAULT_ENTRY
    {
        return Err(refused(
            words::INPUT_REFUSED,
            "name the same embedding space in space and binding.space",
        ));
    }
    if binding.model_id.trim().is_empty() || binding.fast_dims == Some(0) {
        return Err(refused(
            words::INPUT_REFUSED,
            "a binding needs a model_id and, if set, positive fast_dims",
        ));
    }
    let (floors, source, stats) = match (query_vectors, doc_vectors, model_default) {
        (Some(queries), Some(docs), None) => {
            let measured = calibrate_from_embeddings(
                ADMISSION_PROBE_PAIRS,
                &queries,
                &docs,
                binding.fast_dims,
            )
            .map_err(diagnostic)?;
            (
                measured.floors,
                FloorSource::AutoProbed,
                Some(measured.stats),
            )
        }
        (None, None, Some(pair)) => {
            let floors =
                EvidenceFloors::checked(pair.weak as f32 / 100.0, pair.strong as f32 / 100.0)
                    .map_err(|_| {
                        refused(
                            words::INPUT_REFUSED,
                            "model_default needs 0 <= weak <= strong <= 100",
                        )
                    })?;
            (floors, FloorSource::ModelDefFallback, None)
        }
        _ => {
            return Err(refused(
                words::INPUT_REFUSED,
                "supply query_vectors and doc_vectors together, or model_default alone",
            ));
        }
    };
    Ok(FloorProbeRow {
        space,
        binding,
        floors,
        source,
        stats,
    })
}

fn diagnostic(reason: ProbeDiagnostic) -> Refusal {
    let (word, why) = match reason {
        ProbeDiagnostic::CollapsedDistribution => (
            words::PROBE_COLLAPSED,
            "too little separation; check role prefixes and fast_dims",
        ),
        ProbeDiagnostic::InvertedDistribution => (
            words::PROBE_INVERTED,
            "positive scores must exceed all negative scores; check probe order",
        ),
        _ => (
            words::INPUT_REFUSED,
            "supply one finite, nonzero vector of the same width per role and pair; fast_dims cannot exceed that width",
        ),
    };
    refused(word, format!("admission probe: {reason:?}: {why}"))
}
