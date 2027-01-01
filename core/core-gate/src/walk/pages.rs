//! Faults in compacted pages, isolated from the journal and older files.
use crate::Gate;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

pub(crate) fn compact_new_files(dir: &Path, gate: &mut Gate) -> Vec<PathBuf> {
    let files = || {
        std::fs::read_dir(dir)
            .unwrap()
            .map(|e| e.unwrap())
            .filter(|e| {
                e.file_name()
                    .to_str()
                    .unwrap()
                    .starts_with("oneiron.pages.")
            })
            .map(|e| e.path())
            .collect::<BTreeSet<_>>()
    };
    let before = files();
    gate.writer.handle.compact().unwrap();
    let added: Vec<_> = files().difference(&before).cloned().collect();
    assert!(!added.is_empty(), "compaction wrote no page file");
    added
}

// Keep the header and index readable so the first failed operation is a page read.
pub(crate) fn corrupt_all_pages(path: &Path) -> Vec<u8> {
    let original = std::fs::read(path).unwrap();
    let mut bytes = original.clone();
    let head_len = u32::from_le_bytes(bytes[24..28].try_into().unwrap()) as usize;
    let index_at = u64::from_le_bytes(bytes[28..36].try_into().unwrap()) as usize;
    let start = 44 + head_len;
    assert!(index_at > start, "no page bytes");
    for b in &mut bytes[start..index_at] {
        *b ^= 0x55;
    }
    std::fs::write(path, bytes).unwrap();
    original
}
