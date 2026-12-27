//! Native document bundles. Paths and link targets are bytes, never host paths.
use super::{AcceptHow, Settled};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::declaration::ReplaceTarget;
use core_pack_api::decls::setting::Value;
use core_pack_api::document::DocumentId;
use core_pack_api::layout::{DocumentCut, LayoutChange};
use core_pack_api::rows::memory::EntityId;
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::BlobHash;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StageBundleV1 {
    pub schema_version: u16,
    pub request_id: Id,
    /// Stable native identity. A rewrite gets a fresh request, not a new change.
    pub change_id: Id,
    pub parents: Vec<Id>,
    pub predecessors: Vec<Id>,
    /// One complete tree. A removal records history but contributes no live leaf.
    pub entries: Vec<BundleEntryV1>,
    /// In import order. A direct edit of an entry precedes its imports.
    pub fork_accepts: Vec<BundleForkAcceptV1>,
    pub checkpoint_unverified: bool,
    pub policy: Option<BundlePolicyOverride>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BundleEntryV1 {
    pub entity: EntityId,
    /// None takes the head at admission, including its layout.
    pub expected_head: Option<DocumentCut>,
    pub path_bytes: Vec<u8>,
    pub mode: FileMode,
    pub file_id: Id,
    pub previous_path_bytes: Option<Vec<u8>>,
    pub payload: BundlePayloadV1,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[repr(u32)]
pub enum FileMode {
    Dir = 0o040000,
    File = 0o100644,
    Exec = 0o100755,
    Symlink = 0o120000,
    Submodule = 0o160000,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum BundlePayloadV1 {
    /// Exact UTF-8, without newline conversion. None keeps text (e.g. mode-only).
    TextLayout {
        text: Option<String>,
        layout: Vec<LayoutChange>,
    },
    /// The bytes to stage and their expected native blob reference.
    OpaqueBlob {
        hash: BlobHash,
        bytes: Vec<u8>,
    },
    Symlink(Vec<u8>),
    Remove,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BundleForkAcceptV1 {
    pub entity: EntityId,
    pub fork: DocumentId,
    pub how: AcceptHow,
    pub at: Option<DocumentCut>,
}

/// Explicit request, not authority. The replacement must also be enabled in the vault.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct BundlePolicyOverride {
    pub allow_replace: bool,
}

impl BundlePolicyOverride {
    /// For a provider's install preview. The core, not the provider, obtains consent.
    pub fn replacement(&self) -> ReplaceTarget {
        ReplaceTarget {
            target: crate::keys::ALLOW_REPLACE,
            purpose: "Replace a native file identity at an occupied path".into(),
            compatibility: Value::Bool(false),
            value: Value::Bool(self.allow_replace),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BundlePinV1 {
    pub act: Id,
    pub initial_revisions: Vec<(DocumentId, DocumentCut)>,
    pub source_placements: Vec<(EntityId, Place, Id)>,
    /// Symbol key and the exact generation leased, None for an unoccupied key.
    pub symbol_leases: Vec<(Id, Option<Id>)>,
    pub grant_digest: Id,
    pub policy: BundlePolicyOverride,
    pub parents: Vec<Id>,
    pub predecessors: Vec<Id>,
    /// One undo handle for the whole generation, usable with any participating entity.
    pub head_move: Id,
    pub openings: Vec<BundleOpeningV1>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct TreeId(pub [u8; 32]);

/// Nonempty odd-length sum, starting and ending with an addition.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct MergeTree<T = TreeId> {
    pub terms: Vec<T>,
}

impl<'de, T: Deserialize<'de>> Deserialize<'de> for MergeTree<T> {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        struct Sum<T> {
            terms: Vec<T>,
        }
        let Sum { terms } = Sum::deserialize(d)?;
        if terms.len() % 2 == 0 {
            return Err(serde::de::Error::custom(
                "a merge has an odd number of terms",
            ));
        }
        Ok(Self { terms })
    }
}

impl<T: PartialEq> MergeTree<T> {
    pub fn simplify(&mut self) -> &mut Self {
        let mut reduced = Vec::new();
        for term in self.terms.drain(..) {
            if reduced.last() == Some(&term) {
                reduced.pop();
            } else {
                reduced.push(term);
            }
        }
        self.terms = reduced;
        self
    }

    pub fn is_resolved(&self) -> bool {
        self.terms.len() == 1
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BundleConflictV1 {
    pub tree: MergeTree<TreeId>,
    pub conflicting_paths: Vec<Vec<u8>>,
    pub derived_claim_hints: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SaltedLeafProofV1 {
    pub path_bytes: Vec<u8>,
    pub mode: u32,
    pub leaf_digest: [u8; 32],
    pub siblings: Vec<[u8; 32]>,
    pub tree_root: TreeId,
    pub verified_by_receipt: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[repr(u8)]
pub enum BundleKindV1 {
    TextLayout,
    OpaqueBlob,
    Symlink,
}

/// Authorized opening only. Positions refer to the full tree, even in a thin projection.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BundleOpeningV1 {
    pub file_id: Id,
    pub entity: EntityId,
    pub kind: BundleKindV1,
    pub salt: [u8; 32],
    pub leaf_index: u32,
    pub tree_size: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BundleProjectionV1 {
    pub tree_id: TreeId,
    pub leaves: Vec<(BundleOpeningV1, SaltedLeafProofV1)>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReplacementExportMapV1 {
    pub previous: TreeId,
    pub replacement: TreeId,
    /// Stable native id, old export, replacement export. Erased ids have no mapping.
    pub exports: Vec<(Id, Id, Id)>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BundleSettledV1 {
    pub request_id: Id,
    pub change_id: Id,
    pub tree_id: TreeId,
    pub merge_tree: MergeTree<TreeId>,
    pub pin: BundlePinV1,
    pub proofs: Vec<SaltedLeafProofV1>,
    pub receipt_covered: bool,
    pub settled_forks: Vec<Settled>,
    pub conflicts: Option<BundleConflictV1>,
}
