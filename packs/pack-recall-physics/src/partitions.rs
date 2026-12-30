//! In-memory counterpart of a narrowed Memory read for library callers.
use crate::{arms, spinor};
use forms_recall_ranking::ArmAsked;
use std::collections::BTreeMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ScopePartitionKey {
    pub place_id: u64,
    pub level: u8,
    pub unheld_only: bool,
}

#[derive(Debug, Clone)]
pub struct RowAccessMeta {
    pub id: String,
    pub place_id: u64,
    pub level: u8,
    pub held: bool,
    pub readers: Vec<u64>,
    pub writer_class: u8,
    pub timestamp: u64,
    pub text: String,
}

#[derive(Debug, Clone)]
pub struct ViewerSight {
    pub place_id: u64,
    pub max_level: u8,
    pub reader_id: u64,
    pub allowed_writer_mask: u64,
}

impl ViewerSight {
    pub fn can_see(&self, row: &RowAccessMeta) -> bool {
        if row.place_id != self.place_id || row.level > self.max_level {
            return false;
        }
        if row.writer_class >= 64 || (self.allowed_writer_mask & (1 << row.writer_class)) == 0 {
            return false;
        }
        if row.held {
            row.readers.contains(&self.reader_id)
        } else {
            true
        }
    }
}

/// Statistics are never shared across partitions or writer masks. Each
/// search builds its operators after narrowing, including the held overlay.
pub struct PartitionedPhysicsVault {
    partitions: BTreeMap<ScopePartitionKey, Vec<RowAccessMeta>>,
    dim: usize,
    bg_rank: usize,
}

impl PartitionedPhysicsVault {
    pub fn build(rows: &[RowAccessMeta], dim: usize, bg_rank: usize) -> Self {
        let mut partitions = BTreeMap::<_, Vec<_>>::new();
        for row in rows {
            let key = ScopePartitionKey {
                place_id: row.place_id,
                level: row.level,
                unheld_only: !row.held,
            };
            partitions.entry(key).or_default().push(row.clone());
        }
        Self {
            partitions,
            dim: dim.clamp(64, 1024),
            bg_rank: bg_rank.clamp(4, 24),
        }
    }

    /// IDs identify rows throughout this vault. Erasure removes the source
    /// text itself; there are no precomputed statistics to subtract from.
    pub fn erase_exact(&mut self, id: &str) -> bool {
        let mut removed = false;
        self.partitions.retain(|_, rows| {
            let before = rows.len();
            rows.retain(|r| r.id != id);
            removed |= rows.len() != before;
            !rows.is_empty()
        });
        removed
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
        let asked = ArmAsked {
            question: question.into(),
            with: BTreeMap::from([
                ("dim".into(), self.dim.to_string()),
                ("bg_rank".into(), self.bg_rank.to_string()),
            ]),
            ..Default::default()
        };
        let mut hits = Vec::new();
        for (key, rows) in &self.partitions {
            if key.place_id != viewer.place_id || key.level > viewer.max_level {
                continue;
            }
            let visible: Vec<_> = rows
                .iter()
                .filter(|r| viewer.can_see(r) && !r.text.trim().is_empty())
                .collect();
            if visible.is_empty() {
                continue;
            }
            let texts: Vec<_> = visible.iter().map(|r| r.text.clone()).collect();
            // The library has no clock and no deadline.
            let local =
                spinor::search(&arms::PHYS_EMBED, &asked, &texts, &[], texts.len(), &|| {
                    Ok(())
                })
                .expect("no deadline");
            hits.extend(local.into_iter().map(|(i, s)| (visible[i].id.clone(), s)));
        }
        hits.sort_unstable_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        hits.truncate(top_k);
        hits
    }
}
