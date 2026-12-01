// PORTED FROM crates/oneiron/src/autoreason_campaign/archive.rs @ fc850abbb26
//! The archive of best outputs by niche, rebuilt from placement and scoring receipts. It owns no output body; "best
//! of a niche" is a read.
//!
//! Also carries the pure rules of `archive/axes.rs` (the descriptor, its cells, the nearest cluster) and
//! `coverage.rs` (the coverage floor). The pin's version digest, the goal's digest and the receipts' minting are the
//! spine's: the version is an argument here.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::goal_vector::{AxisKind, AxisScore};

/// The name of the coverage floor a goal declares (old `coverage.rs::check_floor`).
pub const COVERAGE_AXIS: &str = "coverage";
/// Bins on one descriptor axis, at most. A ceiling of this port: the old code took any count.
pub const AXIS_BINS_MAX: usize = 64;
/// Cluster centres of an embedding descriptor, at most. A ceiling of this port.
pub const CLUSTERS_MAX: usize = 256;
/// Dimensions of one embedding, at most. A ceiling of this port.
pub const EMBEDDING_DIMENSIONS_MAX: usize = 8_192;
/// Placement or score receipts one rebuild reads, at most. A ceiling of this port.
pub const ARCHIVE_RECEIPTS_MAX: usize = 65_536;

/// A specific output revision: an entity and an immutable revision of it.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OutputRef {
    pub entity: [u8; 16],
    pub revision: String,
}

/// One niche of the archive.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum ArchiveCell {
    Axes { bins: Vec<String> },
    Cluster { index: usize },
}

/// One axis of output kinds, with its named bins.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ArchiveAxis {
    pub name: String,
    pub bins: Vec<String>,
}

/// The output kinds a campaign sorts by: two or three named axes, or fixed embedding clusters (no generated names).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum ArchiveDescriptor {
    Axes {
        axes: Vec<ArchiveAxis>,
    },
    EmbeddingClusters {
        model_revision: String,
        centers: Vec<Vec<f64>>,
    },
}

/// Why a descriptor, a cell, a receipt or an archive read is refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ArchiveRefusal {
    /// Not two or three axes, a blank or repeated axis or bin, or fewer than two bins.
    AxesInvalid,
    /// No centre, a centre of another length, a non-finite value, or a repeated centre.
    ClustersInvalid,
    /// A size over its ceiling (the constant's name).
    OverCeiling(&'static str),
    /// The cell is not one of the pinned descriptor's.
    CellNotOfDescriptor,
    /// A categorical campaign got an embedding, or the embedding is of another model or shape.
    EmbeddingMismatch,
    /// A blank revision on an output.
    OutputRevisionBlank,
    /// A receipt of another pin version, or a quality outside 0..=1.
    ReceiptNotOfPin,
    /// Two different placements or two different scores for one output.
    ConflictingReceipts,
    /// A scored output with no placement, or a placed output with no score.
    UnjoinedReceipt,
    /// The same output twice in one replay arm.
    DuplicateOutput,
    /// The incumbent arm has no outputs, so its coverage is unknown.
    IncumbentCoverageUnknown,
    /// One body with two different coverages.
    ConflictingArmCoverage,
}

fn blank(text: &str) -> bool {
    text.trim().is_empty()
}

impl ArchiveDescriptor {
    /// Two or three distinct axes of at least two distinct bins; or aligned, finite, distinct centres.
    pub fn validate(&self) -> Result<(), ArchiveRefusal> {
        match self {
            Self::Axes { axes } => {
                if !(2..=3).contains(&axes.len()) {
                    return Err(ArchiveRefusal::AxesInvalid);
                }
                let mut names = BTreeSet::new();
                for axis in axes {
                    if axis.bins.len() > AXIS_BINS_MAX {
                        return Err(ArchiveRefusal::OverCeiling("AXIS_BINS_MAX"));
                    }
                    if blank(&axis.name) || !names.insert(&axis.name) || axis.bins.len() < 2 {
                        return Err(ArchiveRefusal::AxesInvalid);
                    }
                    let mut bins = BTreeSet::new();
                    if axis.bins.iter().any(|bin| blank(bin) || !bins.insert(bin)) {
                        return Err(ArchiveRefusal::AxesInvalid);
                    }
                }
            }
            Self::EmbeddingClusters {
                model_revision,
                centers,
            } => {
                if centers.len() > CLUSTERS_MAX {
                    return Err(ArchiveRefusal::OverCeiling("CLUSTERS_MAX"));
                }
                let dimensions = centers.first().map_or(0, Vec::len);
                if dimensions > EMBEDDING_DIMENSIONS_MAX {
                    return Err(ArchiveRefusal::OverCeiling("EMBEDDING_DIMENSIONS_MAX"));
                }
                if blank(model_revision) || dimensions == 0 {
                    return Err(ArchiveRefusal::ClustersInvalid);
                }
                // The old code compared each centre with every earlier one; a set of bit patterns keeps it linear.
                let mut seen = BTreeSet::new();
                for center in centers {
                    if center.len() != dimensions
                        || center.iter().any(|value| !value.is_finite())
                        || !seen.insert(
                            center
                                .iter()
                                .map(|value| value.to_bits())
                                .collect::<Vec<_>>(),
                        )
                    {
                        return Err(ArchiveRefusal::ClustersInvalid);
                    }
                }
            }
        }
        Ok(())
    }

    /// The cell belongs to this descriptor: one pinned bin per axis, in order, or an index of a centre.
    pub fn validate_cell(&self, cell: &ArchiveCell) -> Result<(), ArchiveRefusal> {
        let valid = match (self, cell) {
            (Self::Axes { axes }, ArchiveCell::Axes { bins }) => {
                bins.len() == axes.len()
                    && axes
                        .iter()
                        .zip(bins)
                        .all(|(axis, bin)| axis.bins.contains(bin))
            }
            (Self::EmbeddingClusters { centers, .. }, ArchiveCell::Cluster { index }) => {
                *index < centers.len()
            }
            _ => false,
        };
        if valid {
            Ok(())
        } else {
            Err(ArchiveRefusal::CellNotOfDescriptor)
        }
    }

    /// The nearest centre by squared distance; a tie keeps the first centre, so a rebuild never shuffles cells.
    pub fn nearest_cluster(
        &self,
        model_revision: &str,
        embedding: &[f64],
    ) -> Result<ArchiveCell, ArchiveRefusal> {
        let Self::EmbeddingClusters {
            model_revision: pinned,
            centers,
        } = self
        else {
            return Err(ArchiveRefusal::EmbeddingMismatch);
        };
        self.validate()?;
        if pinned != model_revision
            || embedding.len() != centers[0].len()
            || embedding.iter().any(|value| !value.is_finite())
        {
            return Err(ArchiveRefusal::EmbeddingMismatch);
        }
        let mut best = (0, f64::INFINITY);
        for (index, center) in centers.iter().enumerate() {
            let distance: f64 = embedding
                .iter()
                .zip(center)
                .map(|(a, b)| (a - b).powi(2))
                .sum();
            if !distance.is_finite() {
                return Err(ArchiveRefusal::EmbeddingMismatch);
            }
            if distance < best.1 {
                best = (index, distance);
            }
        }
        Ok(ArchiveCell::Cluster { index: best.0 })
    }
}

/// A receipted placement of one output in one cell, under one pin version.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Placement {
    pub receipt: [u8; 16],
    pub pin_version: String,
    pub output: OutputRef,
    pub cell: ArchiveCell,
}

/// A receipted score of one output on the pin's quality ruler, 0..=1, higher better.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Score {
    pub receipt: [u8; 16],
    pub pin_version: String,
    pub output: OutputRef,
    pub quality: f64,
}

/// The two receipts of one output.
#[derive(Debug, Clone, PartialEq)]
pub struct ArchiveEntry {
    pub placement: Placement,
    pub score: Score,
}

/// A disposable view: losing outputs stay, so coverage is measured apart from who holds a cell's best.
#[derive(Debug, Clone, PartialEq)]
pub struct OutputArchive {
    outputs: BTreeMap<OutputRef, ArchiveEntry>,
    best: BTreeMap<ArchiveCell, OutputRef>,
}

impl OutputArchive {
    /// Joins the receipts by output. A rescoring that disagrees and mixed pin versions are refused, never averaged.
    pub fn rebuild(
        pin_version: &str,
        descriptor: &ArchiveDescriptor,
        placements: &[Placement],
        scores: &[Score],
    ) -> Result<Self, ArchiveRefusal> {
        if placements.len() > ARCHIVE_RECEIPTS_MAX || scores.len() > ARCHIVE_RECEIPTS_MAX {
            return Err(ArchiveRefusal::OverCeiling("ARCHIVE_RECEIPTS_MAX"));
        }
        descriptor.validate()?;
        let mut placed: BTreeMap<&OutputRef, &Placement> = BTreeMap::new();
        for placement in placements {
            if blank(&placement.output.revision) {
                return Err(ArchiveRefusal::OutputRevisionBlank);
            }
            if placement.pin_version != pin_version {
                return Err(ArchiveRefusal::ReceiptNotOfPin);
            }
            descriptor.validate_cell(&placement.cell)?;
            if placed
                .insert(&placement.output, placement)
                .is_some_and(|previous| previous != placement)
            {
                return Err(ArchiveRefusal::ConflictingReceipts);
            }
        }
        let mut outputs: BTreeMap<OutputRef, ArchiveEntry> = BTreeMap::new();
        for score in scores {
            if blank(&score.output.revision) {
                return Err(ArchiveRefusal::OutputRevisionBlank);
            }
            if score.pin_version != pin_version
                || !score.quality.is_finite()
                || !(0.0..=1.0).contains(&score.quality)
            {
                return Err(ArchiveRefusal::ReceiptNotOfPin);
            }
            let placement = placed
                .get(&score.output)
                .ok_or(ArchiveRefusal::UnjoinedReceipt)?;
            let entry = ArchiveEntry {
                placement: (*placement).clone(),
                score: score.clone(),
            };
            if outputs
                .insert(score.output.clone(), entry.clone())
                .is_some_and(|previous| previous != entry)
            {
                return Err(ArchiveRefusal::ConflictingReceipts);
            }
        }
        if placed.len() != outputs.len() {
            return Err(ArchiveRefusal::UnjoinedReceipt);
        }
        // The map's order of outputs breaks a quality tie the same way each time; a replacement competes only
        // within its own cell.
        let mut best: BTreeMap<ArchiveCell, OutputRef> = BTreeMap::new();
        for (output, entry) in &outputs {
            let holder = best.get(&entry.placement.cell);
            if holder.is_none_or(|held| entry.score.quality > outputs[held].score.quality) {
                best.insert(entry.placement.cell.clone(), output.clone());
            }
        }
        Ok(Self { outputs, best })
    }

    /// One winner per cell: a diverse set of parents for the next round.
    pub fn best_of_each_cell(&self) -> impl Iterator<Item = &ArchiveEntry> {
        self.best.values().map(|output| &self.outputs[output])
    }

    /// The entry of one output.
    pub fn output(&self, output: &OutputRef) -> Option<&ArchiveEntry> {
        self.outputs.get(output)
    }

    /// Every measured output counted by cell, the winners and the rest.
    pub fn cell_counts(&self) -> BTreeMap<ArchiveCell, usize> {
        let mut counts = BTreeMap::new();
        for entry in self.outputs.values() {
            *counts.entry(entry.placement.cell.clone()).or_insert(0) += 1;
        }
        counts
    }

    /// Most outputs bunched in one cell (a strict majority): the axes should be proposed again, in a new campaign.
    pub fn needs_axes_reproposal(&self) -> bool {
        self.outputs.len() > 1
            && self
                .cell_counts()
                .values()
                .any(|count| *count > self.outputs.len() / 2)
    }

    /// The cells one replay arm's outputs fall in, losers included. Missing evidence never counts as a kind.
    pub fn coverage(&self, outputs: &[OutputRef]) -> Result<BTreeSet<ArchiveCell>, ArchiveRefusal> {
        let mut cells = BTreeSet::new();
        let mut seen = BTreeSet::new();
        for output in outputs {
            if !seen.insert(output) {
                return Err(ArchiveRefusal::DuplicateOutput);
            }
            let entry = self
                .outputs
                .get(output)
                .ok_or(ArchiveRefusal::UnjoinedReceipt)?;
            cells.insert(entry.placement.cell.clone());
        }
        Ok(cells)
    }
}

/// The coverage floor over two replay arms of the same target and cases.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CoverageFloor {
    pub before_cells: BTreeSet<ArchiveCell>,
    pub after_cells: BTreeSet<ArchiveCell>,
}

impl CoverageFloor {
    /// Both arms through one archive. `same_body` says the two arms ran the same body (version and instructions
    /// digest), which must then cover the same cells.
    pub fn project(
        archive: &OutputArchive,
        before: &[OutputRef],
        after: &[OutputRef],
        same_body: bool,
    ) -> Result<Self, ArchiveRefusal> {
        let before_cells = archive.coverage(before)?;
        let after_cells = archive.coverage(after)?;
        if before_cells.is_empty() {
            return Err(ArchiveRefusal::IncumbentCoverageUnknown);
        }
        if same_body && before_cells != after_cells {
            return Err(ArchiveRefusal::ConflictingArmCoverage);
        }
        Ok(Self {
            before_cells,
            after_cells,
        })
    }

    /// Every incumbent kind survives; extra kinds never offset a lost one.
    pub fn preserves_coverage(&self) -> bool {
        self.before_cells.is_subset(&self.after_cells)
    }

    /// The kinds the candidate lost.
    pub fn lost_cells(&self) -> impl Iterator<Item = &ArchiveCell> {
        self.before_cells.difference(&self.after_cells)
    }

    /// A binary floor: 1 when every incumbent kind survives, else 0, so a lost kind rejects even if quality rises.
    pub fn axis_score(&self) -> AxisScore {
        AxisScore {
            kind: AxisKind::Floor,
            before: 1.0,
            after: if self.preserves_coverage() { 1.0 } else { 0.0 },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn axes() -> ArchiveDescriptor {
        let axis = |name: &str| ArchiveAxis {
            name: name.into(),
            bins: vec!["a".into(), "b".into()],
        };
        ArchiveDescriptor::Axes {
            axes: vec![axis("tone"), axis("length")],
        }
    }

    fn cell(tone: &str, length: &str) -> ArchiveCell {
        ArchiveCell::Axes {
            bins: vec![tone.into(), length.into()],
        }
    }

    fn output(n: u8) -> OutputRef {
        OutputRef {
            entity: [n; 16],
            revision: format!("r{n}"),
        }
    }

    fn receipts(rows: &[(u8, ArchiveCell, f64)]) -> (Vec<Placement>, Vec<Score>) {
        let placements = rows
            .iter()
            .map(|(n, cell, _)| Placement {
                receipt: [*n; 16],
                pin_version: "v1".into(),
                output: output(*n),
                cell: cell.clone(),
            })
            .collect();
        let scores = rows
            .iter()
            .map(|(n, _, quality)| Score {
                receipt: [*n; 16],
                pin_version: "v1".into(),
                output: output(*n),
                quality: *quality,
            })
            .collect();
        (placements, scores)
    }

    #[test]
    fn the_best_of_a_niche_competes_only_within_its_cell_and_losers_stay() {
        let (placements, scores) = receipts(&[
            (1, cell("a", "a"), 0.4),
            (2, cell("a", "a"), 0.6),
            (3, cell("b", "a"), 0.1),
        ]);
        let archive = OutputArchive::rebuild("v1", &axes(), &placements, &scores).unwrap();
        let best: Vec<_> = archive
            .best_of_each_cell()
            .map(|entry| entry.score.output.clone())
            .collect();
        assert_eq!(best, [output(2), output(3)]);
        assert!(
            archive.output(&output(1)).is_some(),
            "a losing output is kept as evidence"
        );
        assert!(
            archive.needs_axes_reproposal(),
            "two of three outputs in one cell is a strict majority"
        );
    }

    #[test]
    fn receipts_that_disagree_or_do_not_join_are_refused() {
        let (mut placements, scores) = receipts(&[(1, cell("a", "a"), 0.4)]);
        placements.push(Placement {
            cell: cell("b", "b"),
            ..placements[0].clone()
        });
        assert_eq!(
            OutputArchive::rebuild("v1", &axes(), &placements, &scores),
            Err(ArchiveRefusal::ConflictingReceipts)
        );
        let (placements, _) = receipts(&[(1, cell("a", "a"), 0.4)]);
        assert_eq!(
            OutputArchive::rebuild("v1", &axes(), &placements, &[]),
            Err(ArchiveRefusal::UnjoinedReceipt)
        );
        let (placements, scores) = receipts(&[(1, cell("a", "a"), 1.5)]);
        assert_eq!(
            OutputArchive::rebuild("v1", &axes(), &placements, &scores),
            Err(ArchiveRefusal::ReceiptNotOfPin)
        );
        let (placements, scores) = receipts(&[(1, cell("a", "c"), 0.5)]);
        assert_eq!(
            OutputArchive::rebuild("v1", &axes(), &placements, &scores),
            Err(ArchiveRefusal::CellNotOfDescriptor)
        );
        assert_eq!(
            OutputArchive::rebuild("v2", &axes(), &placements, &scores),
            Err(ArchiveRefusal::ReceiptNotOfPin)
        );
    }

    #[test]
    fn a_descriptor_needs_two_or_three_axes_and_distinct_centres() {
        let one = ArchiveDescriptor::Axes {
            axes: vec![ArchiveAxis {
                name: "tone".into(),
                bins: vec!["a".into(), "b".into()],
            }],
        };
        assert_eq!(one.validate(), Err(ArchiveRefusal::AxesInvalid));
        let repeated = ArchiveDescriptor::EmbeddingClusters {
            model_revision: "m@1".into(),
            centers: vec![vec![0.0, 1.0], vec![0.0, 1.0]],
        };
        assert_eq!(repeated.validate(), Err(ArchiveRefusal::ClustersInvalid));
        let too_many = ArchiveDescriptor::EmbeddingClusters {
            model_revision: "m@1".into(),
            centers: (0..=CLUSTERS_MAX).map(|i| vec![i as f64]).collect(),
        };
        assert_eq!(
            too_many.validate(),
            Err(ArchiveRefusal::OverCeiling("CLUSTERS_MAX"))
        );
    }

    #[test]
    fn the_nearest_centre_wins_and_a_tie_keeps_the_first() {
        let clusters = ArchiveDescriptor::EmbeddingClusters {
            model_revision: "m@1".into(),
            centers: vec![vec![0.0], vec![2.0]],
        };
        assert_eq!(
            clusters.nearest_cluster("m@1", &[1.0]),
            Ok(ArchiveCell::Cluster { index: 0 })
        );
        assert_eq!(
            clusters.nearest_cluster("m@1", &[1.6]),
            Ok(ArchiveCell::Cluster { index: 1 })
        );
        assert_eq!(
            clusters.nearest_cluster("m@2", &[1.0]),
            Err(ArchiveRefusal::EmbeddingMismatch)
        );
        assert_eq!(
            axes().nearest_cluster("m@1", &[1.0]),
            Err(ArchiveRefusal::EmbeddingMismatch)
        );
    }

    #[test]
    fn a_lost_kind_fails_the_floor_and_extra_kinds_do_not_offset_it() {
        let (placements, scores) = receipts(&[
            (1, cell("a", "a"), 0.4),
            (2, cell("b", "a"), 0.6),
            (3, cell("b", "b"), 0.9),
        ]);
        let archive = OutputArchive::rebuild("v1", &axes(), &placements, &scores).unwrap();
        let floor = CoverageFloor::project(
            &archive,
            &[output(1), output(2)],
            &[output(2), output(3)],
            false,
        )
        .unwrap();
        assert!(!floor.preserves_coverage());
        assert_eq!(
            floor.lost_cells().cloned().collect::<Vec<_>>(),
            [cell("a", "a")]
        );
        assert_eq!(floor.axis_score().after, 0.0);
        assert_eq!(
            CoverageFloor::project(&archive, &[], &[output(1)], false),
            Err(ArchiveRefusal::IncumbentCoverageUnknown)
        );
        assert_eq!(
            CoverageFloor::project(&archive, &[output(1)], &[output(2)], true),
            Err(ArchiveRefusal::ConflictingArmCoverage)
        );
        assert_eq!(
            archive.coverage(&[output(1), output(1)]),
            Err(ArchiveRefusal::DuplicateOutput)
        );
    }
}
