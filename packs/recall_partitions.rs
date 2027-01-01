use std::collections::{BTreeMap, HashMap};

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
        row.place_id == self.place_id
            && row.level <= self.max_level
            && row.writer_class < 64
            && self.allowed_writer_mask & (1 << row.writer_class) != 0
            && (!row.held || row.readers.contains(&self.reader_id))
    }
}

// Slots keep surviving rows in insertion order. The by-ID index is only
// for erasure and cannot affect the accumulation order of numeric scores.
struct Partitions {
    groups: BTreeMap<ScopePartitionKey, Vec<usize>>,
    rows: Vec<Option<RowAccessMeta>>,
    by_id: HashMap<String, Vec<usize>>,
}

impl Partitions {
    fn new(rows: &[RowAccessMeta]) -> Self {
        let mut groups = BTreeMap::<_, Vec<_>>::new();
        let mut by_id = HashMap::<_, Vec<_>>::new();
        for (slot, row) in rows.iter().enumerate() {
            let key = ScopePartitionKey {
                place_id: row.place_id,
                level: row.level,
                unheld_only: !row.held,
            };
            groups.entry(key).or_default().push(slot);
            by_id.entry(row.id.clone()).or_default().push(slot);
        }
        Self {
            groups,
            rows: rows.iter().cloned().map(Some).collect(),
            by_id,
        }
    }

    fn erase(&mut self, id: &str) -> bool {
        let Some(slots) = self.by_id.remove(id) else {
            return false;
        };
        for slot in slots {
            self.rows[slot] = None;
        }
        true
    }

    fn visible<'a>(
        &'a self,
        viewer: &'a ViewerSight,
    ) -> impl Iterator<Item = impl Iterator<Item = &'a RowAccessMeta>> {
        self.groups
            .iter()
            .filter(move |(key, _)| {
                key.place_id == viewer.place_id && key.level <= viewer.max_level
            })
            .map(move |(_, slots)| {
                slots
                    .iter()
                    .filter_map(move |&slot| self.rows[slot].as_ref())
                    .filter(move |row| viewer.can_see(row) && !row.text.trim().is_empty())
            })
    }
}
