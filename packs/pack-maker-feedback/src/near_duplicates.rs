// PORTED FROM crates/oneiron/src/feedback/intake.rs @ fc850abbb26 (lines 38-72, 170-200) and
// crates/oneiron/src/feedback/intake/report/erase.rs (lines 263-293)
//! Near notes are shown as one: a note that arrived joins the open cluster of its kind whose centre is nearest,
//! when that is at least `feedback.duplicate.near` per mille (default 920, the old 0.92); else it starts a cluster.
//! The centre is the running mean of its members; when a member is erased the centre is made again from the
//! members left. Vectors are compared after scaling to length 1.

/// Default of `feedback.duplicate.near`, per mille.
pub const DEFAULT_NEAR_PER_MILLE: u32 = 920;
/// Ceiling on a vector's dimensions.
pub const MAX_DIMENSIONS: usize = 8192;

/// Why a vector or a bound was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NearRefused {
    /// The bound is over 1000 per mille.
    BoundOutOfRange,
    /// Empty, over [`MAX_DIMENSIONS`], of length 0, or not finite.
    DegenerateVector,
    /// Two vectors of different dimensions where one cluster needs one.
    DimensionsDiffer,
}

/// The similarity at or above which two notes are shown as one.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct NearBound(f32);

impl NearBound {
    /// The bound from the Setting's value, per mille, 0 to 1000.
    pub fn from_per_mille(per_mille: u32) -> Result<Self, NearRefused> {
        if per_mille > 1000 {
            return Err(NearRefused::BoundOutOfRange);
        }
        Ok(Self(per_mille as f32 / 1000.0))
    }
}

/// `vector` scaled to length 1.
pub fn normalized(vector: &[f32]) -> Result<Vec<f32>, NearRefused> {
    if vector.len() > MAX_DIMENSIONS {
        return Err(NearRefused::DegenerateVector);
    }
    let norm = vector.iter().map(|v| f64::from(*v).powi(2)).sum::<f64>().sqrt();
    if vector.is_empty() || !norm.is_finite() || norm == 0.0 {
        return Err(NearRefused::DegenerateVector);
    }
    Ok(vector.iter().map(|v| (f64::from(*v) / norm) as f32).collect())
}

/// An open or closed cluster as the spine read it: its kind (the category and the encoding of its notes) and its
/// centre.
#[derive(Debug, Clone, Copy)]
pub struct ClusterView<'a, K> {
    pub kind: &'a K,
    pub open: bool,
    pub centre: &'a [f32],
}

/// The index of the cluster `vector` joins, with its similarity: the open cluster of the same kind and dimensions
/// whose centre is nearest, at least `bound`; the earlier of two equally near. `None`: it starts a cluster. A
/// stored centre that is degenerate refuses, as the old door did.
pub fn nearest_cluster<K: PartialEq>(
    vector: &[f32],
    kind: &K,
    clusters: &[ClusterView<'_, K>],
    bound: NearBound,
) -> Result<Option<(usize, f32)>, NearRefused> {
    let vector = normalized(vector)?;
    let mut best: Option<(usize, f32)> = None;
    for (index, cluster) in clusters.iter().enumerate() {
        if !cluster.open || cluster.kind != kind || cluster.centre.len() != vector.len() {
            continue;
        }
        let centre = normalized(cluster.centre)?;
        let similarity = vector.iter().zip(&centre).map(|(a, b)| a * b).sum::<f32>();
        if similarity >= bound.0 && best.is_none_or(|(_, score)| similarity > score) {
            best = Some((index, similarity));
        }
    }
    Ok(best)
}

/// The centre after a note joins a cluster of `members` notes: the running mean.
pub fn centre_after_join(centre: &[f32], members: usize, vector: &[f32]) -> Result<Vec<f32>, NearRefused> {
    if centre.len() != vector.len() {
        return Err(NearRefused::DimensionsDiffer);
    }
    let n = members as f32;
    Ok(centre.iter().zip(vector).map(|(a, b)| (a * n + b) / (n + 1.0)).collect())
}

/// The centre made again from the members left (after an erase): their sum scaled to length 1; `None` for none.
pub fn centre_of(members: &[&[f32]]) -> Result<Option<Vec<f32>>, NearRefused> {
    let Some(first) = members.first() else {
        return Ok(None);
    };
    let mut sum = vec![0.0; first.len()];
    for member in members {
        if member.len() != sum.len() {
            return Err(NearRefused::DimensionsDiffer);
        }
        for (total, value) in sum.iter_mut().zip(member.iter()) {
            *total += value;
        }
    }
    normalized(&sum).map(Some)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bound() -> NearBound {
        NearBound::from_per_mille(DEFAULT_NEAR_PER_MILLE).expect("in range")
    }

    #[test]
    fn a_near_note_of_the_same_kind_joins_the_nearest_open_cluster() {
        let (bug, idea) = ("bug", "idea");
        let near = [1.0, 0.05];
        let nearer = [1.0, 0.01];
        let clusters = [
            ClusterView { kind: &bug, open: true, centre: &near },
            ClusterView { kind: &bug, open: true, centre: &nearer },
            ClusterView { kind: &idea, open: true, centre: &[1.0, 0.0] },
            ClusterView { kind: &bug, open: false, centre: &[1.0, 0.0] },
        ];
        let found = nearest_cluster(&[1.0, 0.0], &bug, &clusters, bound()).expect("vectors are sound");
        assert_eq!(found.map(|(index, _)| index), Some(1));
    }

    #[test]
    fn a_far_note_or_another_kind_starts_a_cluster() {
        let bug = "bug";
        let clusters = [ClusterView { kind: &bug, open: true, centre: &[0.0, 1.0] }];
        assert_eq!(nearest_cluster(&[1.0, 0.0], &bug, &clusters, bound()), Ok(None));
        assert_eq!(nearest_cluster(&[0.0, 1.0], &"idea", &[], bound()), Ok(None));
        let other_dims = [ClusterView { kind: &bug, open: true, centre: &[0.0, 1.0, 0.0] }];
        assert_eq!(nearest_cluster(&[0.0, 1.0], &bug, &other_dims, bound()), Ok(None));
    }

    #[test]
    fn the_bound_is_the_similarity_itself_inclusive() {
        let bug = "bug";
        let clusters = [ClusterView { kind: &bug, open: true, centre: &[1.0, 0.0] }];
        let exact = NearBound::from_per_mille(1000).expect("in range");
        assert!(nearest_cluster(&[2.0, 0.0], &bug, &clusters, exact).expect("sound").is_some());
        assert_eq!(NearBound::from_per_mille(1001), Err(NearRefused::BoundOutOfRange));
    }

    #[test]
    fn degenerate_vectors_are_refused() {
        assert_eq!(normalized(&[]), Err(NearRefused::DegenerateVector));
        assert_eq!(normalized(&[0.0, 0.0]), Err(NearRefused::DegenerateVector));
        assert_eq!(normalized(&[f32::NAN]), Err(NearRefused::DegenerateVector));
        assert_eq!(normalized(&vec![1.0; MAX_DIMENSIONS + 1]), Err(NearRefused::DegenerateVector));
        let bug = "bug";
        let broken = [ClusterView { kind: &bug, open: true, centre: &[0.0, 0.0] }];
        assert_eq!(nearest_cluster(&[1.0, 0.0], &bug, &broken, bound()), Err(NearRefused::DegenerateVector));
    }

    #[test]
    fn the_centre_is_a_running_mean_and_is_made_again_after_an_erase() {
        assert_eq!(centre_after_join(&[1.0, 0.0], 1, &[0.0, 1.0]), Ok(vec![0.5, 0.5]));
        assert_eq!(centre_after_join(&[1.0], 1, &[0.0, 1.0]), Err(NearRefused::DimensionsDiffer));
        let left: [&[f32]; 2] = [&[3.0, 0.0], &[0.0, 4.0]];
        let centre = centre_of(&left).expect("same dimensions").expect("members left");
        assert!((centre[0] - 0.6).abs() < 1e-6 && (centre[1] - 0.8).abs() < 1e-6);
        assert_eq!(centre_of(&[]), Ok(None));
        assert_eq!(centre_of(&[&[1.0], &[1.0, 2.0]]), Err(NearRefused::DimensionsDiffer));
    }
}
