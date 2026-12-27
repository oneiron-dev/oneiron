//! Native tree commitments. Use the receipt v2 shape (indexed, bottom-up paths,
//! promotion of an odd rightmost node) in a separate document hash domain.
use super::bundle::*;
use core_pack_api::base::fingerprint::{Id, Purpose, file_hash};
use core_pack_api::rows::store::RowKey;
use std::collections::{BTreeMap, BTreeSet};

type Digest = [u8; 32];

fn hash(parts: &[&[u8]]) -> Digest {
    *Id::of(Purpose::new("documents.tree.v1"), parts).as_bytes()
}

fn node(left: &Digest, right: &Digest) -> Digest {
    hash(&[b"node", left, right])
}

impl SaltedLeafProofV1 {
    pub fn digest(salt: &Digest, bytes: &[u8]) -> Digest {
        file_hash(&[salt.as_slice(), bytes].concat())
    }

    fn leaf(&self, kind: BundleKindV1) -> Digest {
        hash(&[
            b"leaf",
            &self.path_bytes,
            &self.mode.to_be_bytes(),
            &[kind as u8],
            &self.leaf_digest,
        ])
    }

    /// Inclusion is relative to an independently supplied root. It cannot attest a receipt.
    pub fn verify(&self, root: TreeId, opening: &BundleOpeningV1, bytes: &[u8]) -> bool {
        self.leaf_digest == Self::digest(&opening.salt, bytes) && self.includes(root, opening)
    }

    fn includes(&self, root: TreeId, opening: &BundleOpeningV1) -> bool {
        let (mut index, mut width) = (opening.leaf_index, opening.tree_size);
        if root != self.tree_root || index >= width {
            return false;
        }
        let mut digest = self.leaf(opening.kind);
        let mut path = self.siblings.iter();
        while width > 1 {
            if index ^ 1 < width {
                let Some(sibling) = path.next() else {
                    return false;
                };
                digest = if index % 2 == 0 {
                    node(&digest, sibling)
                } else {
                    node(sibling, &digest)
                };
            }
            width = width.div_ceil(2);
            index /= 2;
        }
        path.next().is_none() && digest == root.0
    }
}

impl BundleProjectionV1 {
    /// Rebuild only from a full set of distinct native paths. No salt, Git object name,
    /// revision history or request id is used for ordering.
    pub(crate) fn build(mut leaves: Vec<(BundleOpeningV1, SaltedLeafProofV1)>) -> Self {
        leaves.sort_unstable_by(|a, b| a.1.path_bytes.cmp(&b.1.path_bytes));
        let size = leaves.len() as u32;
        let mut level = Vec::with_capacity(leaves.len());
        for (i, (opening, proof)) in leaves.iter_mut().enumerate() {
            opening.leaf_index = i as u32;
            opening.tree_size = size;
            proof.siblings.clear();
            level.push(proof.leaf(opening.kind));
        }
        let mut depth = 0;
        while level.len() > 1 {
            for (index, (_, proof)) in leaves.iter_mut().enumerate() {
                if let Some(sibling) = level.get((index >> depth) ^ 1) {
                    proof.siblings.push(*sibling);
                }
            }
            level = level
                .chunks(2)
                .map(|pair| match pair {
                    [a, b] => node(a, b),
                    _ => pair[0],
                })
                .collect();
            depth += 1;
        }
        let tree_id = TreeId(level.first().copied().unwrap_or_else(|| hash(&[b"empty"])));
        for (_, proof) in &mut leaves {
            proof.tree_root = tree_id;
        }
        Self { tree_id, leaves }
    }

    /// Validate a reference against the current projection, not a root the presenter chose.
    pub fn allows(&self, file_id: Id, proof: &SaltedLeafProofV1) -> bool {
        self.leaves.iter().any(|(opening, held)| {
            opening.file_id == file_id && held == proof && proof.includes(self.tree_id, opening)
        })
    }

    /// Erase a native file and its transitive derivatives (source, derived), never parents
    /// or rewrite predecessors merely because they share history. Only a full provider can
    /// reissue a tree. Its new root has no coverage from the previous receipt.
    pub fn erase(&mut self, file_id: Id, lineage: &[(Id, Id)]) -> Option<ReplacementExportMapV1> {
        let previous = self.tree_id;
        let full = self.leaves.iter().enumerate().all(|(i, (opening, proof))| {
            opening.tree_size as usize == self.leaves.len()
                && opening.leaf_index as usize == i
                && proof.includes(previous, opening)
        });
        if !full {
            return None;
        }
        let mut children = BTreeMap::<Id, Vec<Id>>::new();
        for &(source, child) in lineage {
            children.entry(source).or_default().push(child);
        }
        let mut gone = BTreeSet::new();
        let mut todo = vec![file_id];
        while let Some(next) = todo.pop() {
            if gone.insert(next) {
                todo.extend(children.remove(&next).unwrap_or_default());
            }
        }
        let mut leaves = self.leaves.clone();
        leaves.retain(|(opening, _)| !gone.contains(&opening.file_id));
        if leaves.len() == self.leaves.len() {
            return None;
        }
        for (_, proof) in &mut leaves {
            proof.verified_by_receipt = false;
        }
        *self = Self::build(leaves);
        let replacement = self.tree_id;
        let exports = self
            .leaves
            .iter()
            .map(|(opening, _)| {
                let id = opening.file_id;
                let export = |root: TreeId| {
                    Id::of(
                        Purpose::new("documents.export"),
                        &[&id.to_stored(), &root.0],
                    )
                };
                (id, export(previous), export(replacement))
            })
            .collect();
        Some(ReplacementExportMapV1 {
            previous,
            replacement,
            exports,
        })
    }
}

impl BundleSettledV1 {
    /// No pin, path, salt, identity or hint of a sealed sibling travels in a projection.
    pub fn project(&self, mut allowed: impl FnMut(&BundleOpeningV1) -> bool) -> BundleProjectionV1 {
        let leaves = self
            .pin
            .openings
            .iter()
            .zip(&self.proofs)
            .filter(|(opening, _)| allowed(opening))
            .map(|(opening, proof)| (opening.clone(), proof.clone()))
            .collect();
        BundleProjectionV1 {
            tree_id: self.tree_id,
            leaves,
        }
    }

    /// The Gate signs changed *keys*, not row bodies. A receipt verifier looks for this
    /// one generation key among its authorized lines after verifying the enclosing receipt.
    pub fn receipt_key(&self) -> Option<RowKey> {
        if !self.receipt_covered || self.conflicts.is_some() {
            return None;
        }
        let pin =
            postcard::to_allocvec(&(&self.pin, &self.settled_forks)).expect("bundle metadata");
        let generation = hash(&[
            b"generation",
            &self.request_id.to_stored(),
            &self.change_id.to_stored(),
            &pin,
        ]);
        let key = [b"root/".as_slice(), &generation, &self.tree_id.0].concat();
        Some(RowKey::new(crate::kinds::HEAD_MOVE, key))
    }
}
