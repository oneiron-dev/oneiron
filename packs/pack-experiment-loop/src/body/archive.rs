//! A campaign pins its niches once. Keep the receipts, not a second copy of the winners.

use super::rows::{self, ArchiveEntryRow, ArchiveSpecRow};
use super::{Call, campaign, done, draft, stored};
use crate::forms::{
    ArchiveConfigureArgs, ArchiveConfigured, ArchiveRecordArgs, ArchiveRecorded, ArchiveView,
    ArchiveWinner, CampaignRef,
};
use crate::output_archive::{ArchiveRefusal, OutputArchive};
use crate::{kinds, words};
use core_pack_api::Answer;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::store::Batch;

fn invalid(reason: ArchiveRefusal) -> Refusal {
    Refusal::new(
        words::ARCHIVE_INVALID,
        format!("invalid archive: {reason:?}"),
    )
}

fn spec(call: &Call, id: Id) -> Result<Option<ArchiveSpecRow>, Refusal> {
    call.own_row(&rows::archive_spec_key(id))
        .map(|row| stored(&row, "the archive descriptor"))
        .transpose()
}

fn configured(call: &Call, id: Id) -> Result<ArchiveSpecRow, Refusal> {
    spec(call, id)?.ok_or_else(|| {
        Refusal::new(
            words::ARCHIVE_NOT_CONFIGURED,
            "the campaign has no archive: experiment.archive.configure first",
        )
    })
}

pub(crate) fn configure(call: &Call, args: ArchiveConfigureArgs) -> Result<Answer, Refusal> {
    let id = args.campaign;
    let (row, campaign) = campaign::running(call, id)?;
    campaign::pin_stands(call, &campaign)?;
    if args.pin_version.trim().is_empty() {
        return Err(Refusal::new(
            words::ARCHIVE_INVALID,
            "blank archive pin_version",
        ));
    }
    args.descriptor.validate().map_err(invalid)?;
    let requested = ArchiveSpecRow {
        pin_version: args.pin_version,
        descriptor: args.descriptor,
    };
    let batch = if let Some(pinned) = spec(call, id)? {
        if pinned != requested {
            return Err(Refusal::new(
                words::CAMPAIGN_PINNED_OTHERWISE,
                "the campaign already pins another archive version or descriptor",
            ));
        }
        Batch::new()
    } else {
        let key = rows::archive_spec_key(id);
        let pin = draft(key, kinds::ARCHIVE_SPEC, row.place, &requested)?;
        campaign::put_from_sources(call, &campaign, pin)?
    };
    done(
        &ArchiveConfigured {
            campaign: id,
            pin_version: requested.pin_version,
        },
        batch,
    )
}

/// Join a proposed pair alongside the standing receipts, never in place of an
/// earlier score or placement that could conflict with it.
fn rebuild(
    call: &Call,
    id: Id,
    spec: &ArchiveSpecRow,
    proposed: Option<&ArchiveEntryRow>,
) -> Result<OutputArchive, Refusal> {
    let prefix = rows::prefix_under(id, &[rows::ARCHIVE_ENTRIES]);
    let mut placements = Vec::new();
    let mut scores = Vec::new();
    for (_, row) in call.own_rows(&kinds::ARCHIVE_ENTRY, &prefix) {
        let entry: ArchiveEntryRow = stored(&row, "the archive entry")?;
        placements.push(entry.placement);
        scores.push(entry.score);
    }
    if let Some(entry) = proposed {
        placements.push(entry.placement.clone());
        scores.push(entry.score.clone());
    }
    OutputArchive::rebuild(&spec.pin_version, &spec.descriptor, &placements, &scores)
        .map_err(invalid)
}

/// Both counts are bounded by ARCHIVE_RECEIPTS_MAX. Repeated identical receipts
/// count once, and outputs that lost their cell still count.
fn counts(archive: &OutputArchive) -> (u32, u32) {
    let cells = archive.cell_counts();
    (cells.len() as u32, cells.values().sum::<usize>() as u32)
}

pub(crate) fn record(call: &Call, args: ArchiveRecordArgs) -> Result<Answer, Refusal> {
    let id = args.campaign;
    let (row, campaign) = campaign::running(call, id)?;
    campaign::pin_stands(call, &campaign)?;
    let spec = configured(call, id)?;
    if args.placement.output != args.score.output {
        return Err(Refusal::new(
            words::ARCHIVE_INVALID,
            "the placement and score name different outputs",
        ));
    }
    let entry = ArchiveEntryRow {
        placement: args.placement,
        score: args.score,
    };
    let archive = rebuild(call, id, &spec, Some(&entry))?;
    let (occupied_cells, outputs) = counts(&archive);
    let key = rows::archive_entry_key(id, &entry.placement.output);
    let receipt = draft(key, kinds::ARCHIVE_ENTRY, row.place, &entry)?;
    done(
        &ArchiveRecorded {
            campaign: id,
            cell: entry.placement.cell,
            occupied_cells,
            outputs,
        },
        campaign::put_from_sources(call, &campaign, receipt)?,
    )
}

pub(crate) fn read(call: &Call, of: CampaignRef) -> Result<Answer, Refusal> {
    campaign::load(call, of.campaign)?;
    let spec = configured(call, of.campaign)?;
    let archive = rebuild(call, of.campaign, &spec, None)?;
    let (occupied_cells, outputs) = counts(&archive);
    let best = archive
        .best_of_each_cell()
        .map(|entry| ArchiveWinner {
            cell: entry.placement.cell.clone(),
            output: entry.placement.output.clone(),
            quality: entry.score.quality,
        })
        .collect();
    done(
        &ArchiveView {
            campaign: of.campaign,
            pin_version: spec.pin_version,
            outputs,
            occupied_cells,
            needs_axes_reproposal: archive.needs_axes_reproposal(),
            best,
        },
        Batch::new(),
    )
}
