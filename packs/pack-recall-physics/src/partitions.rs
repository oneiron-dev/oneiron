//! In-memory counterpart of a narrowed Memory read for library callers.
use crate::corpus::Hits;
use crate::{arms, spinor};
use forms_recall_ranking::ArmAsked;
include!("../../recall_partitions.rs");

type ViewerHits = Vec<(String, f32)>;

pub struct PartitionedPhysicsVault {
    partitions: Partitions,
    dim: usize,
    bg_rank: usize,
}

impl PartitionedPhysicsVault {
    pub fn build(rows: &[RowAccessMeta], dim: usize, bg_rank: usize) -> Self {
        Self {
            partitions: Partitions::new(rows),
            dim: dim.clamp(64, 1024),
            bg_rank: bg_rank.clamp(4, 24),
        }
    }

    /// Remove every copy of this ID, including held rows.
    pub fn erase_exact(&mut self, id: &str) -> bool {
        self.partitions.erase(id)
    }

    pub fn search_for_viewer(
        &self,
        viewer: &ViewerSight,
        question: &str,
        top_k: usize,
    ) -> Vec<(String, f32)> {
        self.single(viewer, question, top_k, arms::PHYS_EMBED)
    }

    pub fn search_local_ridge_qproj_for_viewer(
        &self,
        viewer: &ViewerSight,
        question: &str,
        top_k: usize,
    ) -> Vec<(String, f32)> {
        self.single(viewer, question, top_k, arms::LOCAL_RIDGE_QPROJ)
    }

    pub fn search_causal_chol_ridge_for_viewer(
        &self,
        viewer: &ViewerSight,
        question: &str,
        top_k: usize,
    ) -> Vec<(String, f32)> {
        self.single(viewer, question, top_k, arms::CAUSAL_CHOL_RIDGE)
    }

    /// Returns (phys_embed, local_ridge_qproj, causal_chol_ridge) from one
    /// embedding and one base scan per visible partition.
    pub fn search_phys_embed_with_local_ridges_for_viewer(
        &self,
        viewer: &ViewerSight,
        question: &str,
        top_k: usize,
    ) -> (ViewerHits, ViewerHits, ViewerHits) {
        let [base, r7, r8] = self.search(viewer, question, top_k, |asked, texts, ids| {
            let (base, r7, r8) =
                spinor::search_with_local_ridges(asked, texts, ids, top_k, &|| Ok(()))
                    .expect("no deadline");
            [base, r7, r8]
        });
        (base, r7, r8)
    }

    fn single(
        &self,
        viewer: &ViewerSight,
        question: &str,
        top_k: usize,
        name: crate::Name,
    ) -> ViewerHits {
        let [hits] = self.search(viewer, question, top_k, |asked, texts, ids| {
            let (hits, _) = spinor::search(&name, asked, texts, Some(ids), &[], top_k, &|| Ok(()))
                .expect("no deadline");
            [hits]
        });
        hits
    }

    fn search<const N: usize>(
        &self,
        viewer: &ViewerSight,
        question: &str,
        top_k: usize,
        read: impl Fn(&ArmAsked, &[String], &[&str]) -> [Hits; N],
    ) -> [ViewerHits; N] {
        let mut results = std::array::from_fn(|_| ViewerHits::new());
        if top_k == 0 || question.trim().is_empty() {
            return results;
        }
        let asked = ArmAsked {
            question: question.into(),
            with: BTreeMap::from([
                ("dim".into(), self.dim.to_string()),
                ("bg_rank".into(), self.bg_rank.to_string()),
            ]),
            ..Default::default()
        };
        for partition in self.partitions.visible(viewer) {
            let visible: Vec<_> = partition.collect();
            if visible.is_empty() {
                continue;
            }
            let texts: Vec<_> = visible.iter().map(|r| r.text.clone()).collect();
            let ids: Vec<_> = visible.iter().map(|r| r.id.as_str()).collect();
            for (hits, local) in results.iter_mut().zip(read(&asked, &texts, &ids)) {
                hits.extend(local.into_iter().map(|(i, s)| (ids[i].to_owned(), s)));
            }
        }
        for hits in &mut results {
            hits.sort_unstable_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
            hits.truncate(top_k);
        }
        results
    }
}
