//! The stored forms of a commit and of a tree, as values: a commit's link is the named fields of its Record, a tree
//! is the text of its snapshot Records (one line per path). Values in, values out.

use std::collections::BTreeMap;

use core_pack_api::base::fingerprint::Id;
use core_pack_api::document::Version;

use crate::code_refusal::CodeRefusal;
use crate::commit_chain::{CommitKind, DocumentAtVersion, commit_tree_hash};
use crate::file_mode::validate_code_file_mode;
use crate::forms::{TreeMap, TreePath};
use crate::repository_path::check_repository_path;
use crate::tree_partition::TreeBlob;

/// The length of a vault tree's hash ([`tree_hash`]: 32 bytes) in hex. A vault writes it in lower case, and a
/// conflict and a locator read it in lower case only: one tree has one spelling.
pub const VAULT_TREE_HASH_HEX_LEN: usize = 64;

/// Lowercase hex of bytes.
pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// The bytes of lowercase or uppercase hex; `None` for any other text.
pub fn unhex(text: &str) -> Option<Vec<u8>> {
    let digits = text.as_bytes();
    if digits.len() % 2 != 0 {
        return None;
    }
    let digit = |byte: u8| (byte as char).to_digit(16).map(|value| value as u8);
    digits.chunks(2).map(|pair| Some(digit(pair[0])? << 4 | digit(pair[1])?)).collect()
}

/// An id as the text a field holds: the hex of its stored form.
pub fn id_text(id: Id) -> String {
    hex(&id.to_stored())
}

pub fn text_id(text: &str) -> Option<Id> {
    Id::from_stored(&unhex(text)?)
}

fn ids_text(ids: &[Id]) -> String {
    ids.iter().map(|id| id_text(*id)).collect::<Vec<_>>().join(",")
}

fn text_ids(text: &str) -> Option<Vec<Id>> {
    text.split(',').filter(|part| !part.is_empty()).map(text_id).collect()
}

/// What a commit's Record holds beside its message.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommitStored {
    pub repository: Id,
    pub kind: CommitKind,
    pub parent: Option<Id>,
    pub reverted_to: Option<Id>,
    /// The snapshot Records that hold its tree, in path order.
    pub snapshots: Vec<Id>,
    pub tree_hash: [u8; 32],
    pub fold: Id,
    /// The act that recorded it: the id of its receipt, which names who, which run and which request.
    pub receipt: Id,
    /// What the caller handed in to say the tree was tested. CHOICE[CODEH-2]: kept, never judged here.
    pub evidence: Vec<Id>,
}

impl CommitStored {
    pub fn to_fields(&self) -> BTreeMap<String, String> {
        let mut fields = BTreeMap::new();
        let mut set = |name: &str, value: String| fields.insert(name.to_owned(), value);
        set("repository", id_text(self.repository));
        set("kind", if self.kind == CommitKind::Revert { "revert" } else { "commit" }.to_owned());
        if let Some(parent) = self.parent {
            set("parent", id_text(parent));
        }
        if let Some(to) = self.reverted_to {
            set("reverted_to", id_text(to));
        }
        set("snapshots", ids_text(&self.snapshots));
        set("tree_hash", hex(&self.tree_hash));
        set("fold", id_text(self.fold));
        set("receipt", id_text(self.receipt));
        set("evidence", ids_text(&self.evidence));
        fields
    }

    /// `None` for fields that are no commit's (a field missing, or one that does not read).
    pub fn from_fields(fields: &BTreeMap<String, String>) -> Option<CommitStored> {
        let id = |name: &str| fields.get(name).map(|text| text_id(text));
        let optional = |name: &str| match id(name) {
            None => Some(None),
            Some(read) => read.map(Some),
        };
        Some(CommitStored {
            repository: id("repository")??,
            kind: match fields.get("kind")?.as_str() {
                "commit" => CommitKind::Commit,
                "revert" => CommitKind::Revert,
                _ => return None,
            },
            parent: optional("parent")?,
            reverted_to: optional("reverted_to")?,
            snapshots: text_ids(fields.get("snapshots")?)?,
            tree_hash: unhex(fields.get("tree_hash")?)?.try_into().ok()?,
            fold: id("fold")??,
            receipt: id("receipt")??,
            evidence: text_ids(fields.get("evidence")?)?,
        })
    }
}

/// Every path and mode of a tree checked by the pack's one path rule and the modes a tree keeps.
pub fn check_tree(tree: &TreeMap) -> Result<(), CodeRefusal> {
    for (path, entry) in tree {
        check_repository_path(path)?;
        validate_code_file_mode(entry.mode())?;
    }
    Ok(())
}

/// The stored bytes of a document's version: postcard of the core's `Version` (the ids of its operations, never a
/// word of the text). One spelling for the manifest and the tree's hash.
pub fn version_bytes(version: &Version) -> Vec<u8> {
    postcard::to_allocvec(version).expect("plain data")
}

/// A commit's tree as its snapshot Records keep it: every path by the id of its NAME ROW (a Record of
/// `kinds::PATH_NAME` written from the file document or the bytes it names and from the repository, whose text is
/// the path). A path is a name a person chose, whatever the file holds: a tree row holds no path, and the erase of
/// the file or of its bytes takes the name row, the only copy of the name. `bytes` holds the paths of bytes of a
/// tree written before 0.2.0 named them (its tree row keeps the path, read as it was written).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct StoredTree {
    pub bytes: TreeMap,
    pub named: BTreeMap<Id, TreePath>,
}

/// The lines of a snapshot Record: `<mode in octal> blob:<hash in hex> <bytes> <name row's id>` for bytes and
/// `<mode in octal> doc:<file's id> <version in hex> <name row's id>` for a file document; a tree written before
/// 0.2.0 named its bytes holds `<mode in octal> <hash in hex> <bytes> <path>`, read and never written. A hash in hex
/// never starts with `doc:` or `blob:`.
pub fn manifest_lines(tree: &StoredTree) -> Vec<String> {
    let bytes = tree.bytes.iter().filter_map(|(path, entry)| match entry {
        TreePath::Bytes { hash, bytes, mode } => Some(format!("{mode:o} {} {bytes} {path}\n", hex(hash))),
        TreePath::Document { .. } => None,
    });
    let named = tree.named.iter().map(|(name, entry)| match entry {
        TreePath::Document { file, version, mode } => format!("{mode:o} {DOCUMENT_MARK}{} {} {}\n", id_text(*file), hex(&version_bytes(version)), id_text(*name)),
        TreePath::Bytes { hash, bytes, mode } => format!("{mode:o} {BYTES_MARK}{} {bytes} {}\n", hex(hash), id_text(*name)),
    });
    bytes.chain(named).collect()
}

const DOCUMENT_MARK: &str = "doc:";
const BYTES_MARK: &str = "blob:";

/// The entries of a snapshot Record's text, added to `tree`; `None` for a text that is no manifest (a 0.2.0 tree row
/// written before name rows, whose last part is a path and no id, is one).
pub fn read_manifest(text: &str, tree: &mut StoredTree) -> Option<()> {
    for line in text.lines() {
        let mut parts = line.splitn(4, ' ');
        let mode = u32::from_str_radix(parts.next()?, 8).ok()?;
        let named = parts.next()?;
        if let Some(file) = named.strip_prefix(DOCUMENT_MARK) {
            let entry = TreePath::Document { file: text_id(file)?, version: postcard::from_bytes(&unhex(parts.next()?)?).ok()?, mode };
            tree.named.insert(text_id(parts.next()?)?, entry);
        } else if let Some(hash) = named.strip_prefix(BYTES_MARK) {
            let entry = TreePath::Bytes { hash: unhex(hash)?.try_into().ok()?, bytes: parts.next()?.parse().ok()?, mode };
            tree.named.insert(text_id(parts.next()?)?, entry);
        } else {
            let entry = TreePath::Bytes { hash: unhex(named)?.try_into().ok()?, bytes: parts.next()?.parse().ok()?, mode };
            tree.bytes.insert(parts.next()?.to_owned(), entry);
        }
    }
    Some(())
}

/// What a commit's tree hashes to: its message, every file document with its entity, pinned version and mode and
/// every file of bytes with their hash, length and mode, each under the id of its name row (never its path: the
/// hash is computed again after the erase took the name). A tree written before 0.2.0 named its bytes hashes its
/// bytes under their paths, as it did when it was written.
pub fn tree_hash(message: &str, tree: &StoredTree) -> [u8; 32] {
    let blob = |hash: &[u8; 32], bytes: u64, mode: u32| TreeBlob { object_id: String::new(), content_hash: *hash, size_bytes: bytes, mode };
    let old = tree.bytes.iter().filter_map(|(path, entry)| match entry {
        TreePath::Bytes { hash, bytes, mode } => Some((path.clone(), blob(hash, *bytes, *mode))),
        TreePath::Document { .. } => None,
    });
    let named = tree.named.iter().filter_map(|(name, entry)| match entry {
        TreePath::Bytes { hash, bytes, mode } => Some((id_text(*name), blob(hash, *bytes, *mode))),
        TreePath::Document { .. } => None,
    });
    let documents = tree.named.iter().filter_map(|(name, entry)| match entry {
        TreePath::Document { file, version, mode } => Some((id_text(*name), DocumentAtVersion { document: *file, version: version_bytes(version), mode: *mode })),
        TreePath::Bytes { .. } => None,
    });
    commit_tree_hash(message, &documents.collect(), &old.chain(named).collect())
}
