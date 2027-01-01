//! In-memory counterpart of a narrowed Memory read for library callers.
use crate::{SpeakerRole, search::Corpus};
include!("../../recall_partitions.rs");

pub struct PartitionedGraphVault {
    partitions: Partitions,
    dim: usize,
    bg_rank: usize,
}

impl PartitionedGraphVault {
    pub fn build(rows: &[RowAccessMeta], dim: usize, bg_rank: usize) -> Self {
        Self {
            partitions: Partitions::new(rows),
            dim: dim.clamp(64, 512),
            bg_rank: bg_rank.clamp(4, 24),
        }
    }

    /// Remove every copy of this ID, including held rows.
    pub fn erase_doc(&mut self, id: &str) -> bool {
        self.partitions.erase(id)
    }

    pub fn search_for_viewer(
        &self,
        viewer: &ViewerSight,
        question: &str,
        top_k: usize,
    ) -> Vec<(String, f32)> {
        if top_k == 0 || question.trim().is_empty() {
            return vec![];
        }
        let mut visible: Vec<_> = self.partitions.visible(viewer).flatten().collect();
        if visible.is_empty() {
            return Vec::new();
        }
        visible.sort_by(|a, b| a.id.cmp(&b.id));
        let rows = visible
            .iter()
            .map(|r| {
                let role = match r.writer_class {
                    1 => SpeakerRole::User,
                    2 => SpeakerRole::Assistant,
                    _ => SpeakerRole::Unknown,
                };
                (r.timestamp.saturating_mul(1000), r.text.clone(), role)
            })
            .collect();
        let mut hits: Vec<_> = Corpus::from_rows(rows)
            .combined(question, self.dim, self.bg_rank)
            .into_iter()
            .map(|(id, s)| (visible[id].id.clone(), s))
            .collect();
        hits.sort_unstable_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        hits.truncate(top_k);
        hits
    }
}
