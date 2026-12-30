//! In-memory counterpart of a narrowed Memory read for library callers.
use crate::corpus::Hits;
use crate::{arms, spinor};
use forms_recall_ranking::ArmAsked;
use std::collections::{BTreeMap, HashMap};

type ViewerHits = Vec<(String, f32)>;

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
    partitions: BTreeMap<ScopePartitionKey, Vec<usize>>,
    rows: Vec<Option<RowAccessMeta>>,
    // Lookup only. Partition and row order never depend on the hash table.
    by_id: HashMap<String, Vec<usize>>,
    dim: usize,
    bg_rank: usize,
}

impl PartitionedPhysicsVault {
    pub fn build(rows: &[RowAccessMeta], dim: usize, bg_rank: usize) -> Self {
        let mut partitions = BTreeMap::<_, Vec<_>>::new();
        let mut by_id = HashMap::<_, Vec<_>>::new();
        for (slot, row) in rows.iter().enumerate() {
            let key = ScopePartitionKey {
                place_id: row.place_id,
                level: row.level,
                unheld_only: !row.held,
            };
            partitions.entry(key).or_default().push(slot);
            by_id.entry(row.id.clone()).or_default().push(slot);
        }
        Self {
            partitions,
            rows: rows.iter().cloned().map(Some).collect(),
            by_id,
            dim: dim.clamp(64, 1024),
            bg_rank: bg_rank.clamp(4, 24),
        }
    }

    /// IDs identify rows throughout this vault. Erasure removes the source
    /// text itself; there are no precomputed statistics to subtract from.
    pub fn erase_exact(&mut self, id: &str) -> bool {
        let Some(slots) = self.by_id.remove(id) else {
            return false;
        };
        // Leave the surviving rows in their original accumulation order.
        for slot in slots {
            self.rows[slot] = None;
        }
        true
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
        for (key, rows) in &self.partitions {
            if key.place_id != viewer.place_id || key.level > viewer.max_level {
                continue;
            }
            let visible: Vec<_> = rows
                .iter()
                .filter_map(|&slot| self.rows[slot].as_ref())
                .filter(|r| viewer.can_see(r) && !r.text.trim().is_empty())
                .collect();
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
