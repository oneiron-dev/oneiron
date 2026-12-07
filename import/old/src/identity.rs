//! The identity check: the archive is the vault the person said they bring over.

use std::io::{BufRead, BufReader};

use rmpv::Value as Mp;
use serde_json::Value as Json;

use crate::refusal::over;
use crate::{CEILINGS, ImportRefusal, MemberKind, OldLogOp, RecordKind, VerifiedArchive, decode_old_log_entry};

/// The record file of the old signed log's rows: the registry kind of AUTHORITY_LOG lowercased
/// (crates/oneiron-store/src/batch/export/archive_types.rs, `entity_path`).
pub(crate) const AUTHORITY_LOG_PATH: &str = "records/entity/authority_log.jsonl";
/// The type byte of AUTHORITY_LOG (crates/oneiron-contracts/src/registry/type_bytes.rs).
pub(crate) const AUTHORITY_LOG_TYPE: u64 = 64;

/// An old vault's id: the 32 bytes of BLAKE3 over its signed genesis entry
/// (crates/oneiron-authority/src/authority/log_entry_op.rs, `genesis_vault_id`). Written in an archive's manifest
/// (`source_vault.vault_id`) as 64 lowercase hex digits.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct OldVaultId(pub [u8; 32]);

impl OldVaultId {
    /// Reads 64 lowercase hex digits, and nothing else.
    pub fn from_hex(text: &str) -> Result<Self, ImportRefusal> {
        crate::parse_hex(text, false).map(Self).ok_or_else(|| {
            ImportRefusal::IdentityUnreadable(format!("{} characters, not 64 lowercase hex digits", text.len()))
        })
    }

    /// The 64 lowercase hex digits.
    pub fn to_hex(&self) -> String {
        self.0.iter().map(|byte| format!("{byte:02x}")).collect()
    }
}

/// Holds that `archive` is the vault `expected`, and answers that id.
///
/// Two facts make it: the manifest the archive's members were checked against names `expected`, and the genesis
/// entry the archive KEPT among its rows is a genesis whose frame, signatures and payload hold and whose hash is
/// `expected`. The manifest alone proves nothing (it is unsigned), and no genesis handed in from outside the archive
/// counts. A manifest that names no vault or another one is refused here, and so is an archive that keeps no genesis,
/// or more than one, among the rows of its signed log ([`kept_genesis`]).
pub fn check_identity(archive: &VerifiedArchive, expected: &OldVaultId) -> Result<OldVaultId, ImportRefusal> {
    let claimed = archive
        .source_vault()
        .ok_or_else(|| ImportRefusal::IdentityUnreadable("the manifest names no source vault".to_owned()))?;
    let claimed = OldVaultId::from_hex(claimed)?;
    if claimed != *expected {
        return Err(ImportRefusal::IdentityDisagrees { claimed: claimed.to_hex(), expected: expected.to_hex() });
    }
    genesis_is(&kept_genesis(archive)?, expected)?;
    Ok(claimed)
}

/// The bytes of the genesis entry among the rows `archive` kept in its folder: the old signed log's rows lie in
/// `records/entity/authority_log.jsonl`, one `ExportEntity` per line (crates/oneiron/src/batch/export/document_types.rs),
/// each body an `ExportBody::MessagePack` value (crates/oneiron/src/serialize/export_value.rs) written as its nodes in
/// postorder; the value read back is encoded as the old store encoded it, which gives the entry's exact signed bytes
/// ([`decode_old_log_entry`] holds that they are the shortest forms). Exactly one row whose op is a genesis is the
/// answer; none, two, or a row of the file that does not read is refused. A row whose body the export nulled is no
/// genesis of this archive: an archive written without its keys and signatures cannot show its identity.
fn kept_genesis(archive: &VerifiedArchive) -> Result<Vec<u8>, ImportRefusal> {
    let member = archive
        .members()
        .iter()
        .find(|member| member.name == AUTHORITY_LOG_PATH && member.kind == MemberKind::Records(RecordKind::Entity))
        .ok_or_else(|| ImportRefusal::IdentityUnreadable("the archive keeps no row of the old signed log".to_owned()))?;
    let file = std::fs::File::open(archive.folder().join(&member.name))
        .map_err(|error| ImportRefusal::Unreadable(format!("the kept rows of the old signed log: {error}")))?;
    let mut genesis = None;
    for line in BufReader::new(file).split(b'\n') {
        let line = line.map_err(|error| ImportRefusal::Unreadable(format!("the kept rows of the old signed log: {error}")))?;
        over("a row of a record file", line.len() as u64, CEILINGS.row_bytes)?;
        let Some(bytes) = signed_log_row(&line)? else { continue };
        if is_genesis(&bytes) {
            if genesis.replace(bytes).is_some() {
                return Err(ImportRefusal::IdentityUnreadable("the archive keeps two geneses among its rows".to_owned()));
            }
        }
    }
    genesis.ok_or_else(|| ImportRefusal::IdentityUnreadable("the archive keeps no genesis among its rows".to_owned()))
}

/// One kept row of the old signed log read back into the entry's bytes; `None` for a row whose body the export
/// nulled (or wrote in another codec), which carries no entry.
fn signed_log_row(line: &[u8]) -> Result<Option<Vec<u8>>, ImportRefusal> {
    let unreadable = |reason: &'static str| ImportRefusal::OldBodyRefused { body: "kept signed log row", reason };
    let row: Json = serde_json::from_slice(line).map_err(|_| unreadable("the row is not JSON"))?;
    if row.get("entity_type").and_then(Json::as_u64) != Some(AUTHORITY_LOG_TYPE) {
        return Err(unreadable("a row of the signed log's file is of another type"));
    }
    let body = row.get("body").ok_or_else(|| unreadable("the row has no body"))?;
    if body.get("codec").and_then(Json::as_str) != Some("message_pack") {
        return Ok(None);
    }
    let nodes = body.get("value").and_then(Json::as_array).ok_or_else(|| unreadable("the body's value is not its nodes"))?;
    let value = value_of_nodes(nodes).map_err(unreadable)?;
    let mut bytes = Vec::new();
    rmpv::encode::write_value(&mut bytes, &value).map_err(|_| unreadable("the body does not encode"))?;
    Ok(Some(bytes))
}

/// The MessagePack value an exported value's nodes in postorder build (each container after its items, as the count
/// of items it holds; the root last), as the old `NodesVisitor` and `to_msgpack` read them back: an integer by its
/// decimal text, a float by its bits, an id reference, inspectable binary and raw binary all as binary.
fn value_of_nodes(nodes: &[Json]) -> Result<Mp, &'static str> {
    let mut built: Vec<(Mp, usize)> = Vec::new();
    for node in nodes {
        let value = match node {
            Json::Null => (Mp::Nil, 0),
            Json::Object(node) => {
                if node.keys().any(|key| key != "type" && key != "value") {
                    return Err("a node has a field other than its type and value");
                }
                let kind = node.get("type").and_then(Json::as_str).ok_or("a node names no type")?;
                let value = node.get("value").ok_or("a node has no value")?;
                match kind {
                    "array" | "map" => {
                        let len = value.as_u64().and_then(|len| usize::try_from(len).ok()).ok_or("a container's count is not a count")?;
                        let items = if kind == "map" { len.checked_mul(2).ok_or("a map names more items than precede it")? } else { len };
                        let at = built.len().checked_sub(items).ok_or("a container names more items than precede it")?;
                        let items = built.split_off(at);
                        let nesting = items.iter().map(|(_, nesting)| *nesting).max().unwrap_or(0) + 1;
                        // The old archive reader's own bound (crates/oneiron/src/serialize/export_value/tree.rs, `nesting`).
                        if nesting > rmpv::decode::MAX_DEPTH {
                            return Err("the value nests past what the old decoder reads");
                        }
                        let mut items = items.into_iter().map(|(item, _)| item);
                        let container = if kind == "map" {
                            let mut entries = Vec::with_capacity(len);
                            while let (Some(key), Some(value)) = (items.next(), items.next()) {
                                entries.push((key, value));
                            }
                            Mp::Map(entries)
                        } else {
                            Mp::Array(items.collect())
                        };
                        (container, nesting)
                    }
                    _ => (leaf(kind, value)?, 0),
                }
            }
            _ => return Err("a node is neither null nor a typed value"),
        };
        built.push(value);
    }
    match (built.pop(), built.is_empty()) {
        (Some((value, _)), true) => Ok(value),
        _ => Err("the nodes do not form one value"),
    }
}

/// One leaf node of an exported value, by its type.
fn leaf(kind: &str, value: &Json) -> Result<Mp, &'static str> {
    let bytes = |value: &Json| -> Result<Vec<u8>, &'static str> {
        let items = value.as_array().ok_or("binary is not a list of bytes")?;
        items.iter().map(|byte| byte.as_u64().and_then(|byte| u8::try_from(byte).ok()).ok_or("binary is not a list of bytes")).collect()
    };
    Ok(match kind {
        "boolean" => Mp::Boolean(value.as_bool().ok_or("a boolean is not one")?),
        "integer" => {
            let text = value.as_str().ok_or("an integer is not its decimal text")?;
            if text.starts_with('-') {
                Mp::from(text.parse::<i64>().map_err(|_| "an integer does not read")?)
            } else {
                Mp::from(text.parse::<u64>().map_err(|_| "an integer does not read")?)
            }
        }
        "f32" => Mp::F32(f32::from_bits(value.as_u64().and_then(|bits| u32::try_from(bits).ok()).ok_or("a float is not its bits")?)),
        "f64" => Mp::F64(f64::from_bits(value.as_u64().ok_or("a float is not its bits")?)),
        "string" => Mp::from(value.as_str().ok_or("a string is not text")?),
        "binary_text" => Mp::Binary(value.as_str().ok_or("inspectable binary is not text")?.as_bytes().to_vec()),
        "entity_reference" | "binary" => Mp::Binary(bytes(value)?),
        "ext" => {
            let [kind, body] = value.as_array().map(Vec::as_slice).ok_or("an ext is not its kind and bytes")? else {
                return Err("an ext is not its kind and bytes");
            };
            let kind = kind.as_i64().and_then(|kind| i8::try_from(kind).ok()).ok_or("an ext's kind is not one")?;
            Mp::Ext(kind, bytes(body)?)
        }
        _ => return Err("a node's type is not one the old export writes"),
    })
}

/// Whether `bytes` are an entry whose op names the kind genesis (its frame and signatures are held by
/// [`genesis_is`]).
fn is_genesis(bytes: &[u8]) -> bool {
    let Ok(Mp::Map(entries)) = rmpv::decode::read_value(&mut &bytes[..]) else { return false };
    let op = entries.iter().find(|(key, _)| key.as_str() == Some("op")).map(|(_, op)| op);
    let Some(Mp::Map(op)) = op else { return false };
    op.iter().any(|(key, kind)| key.as_str() == Some("kind") && kind.as_str() == Some("genesis"))
}

/// Holds that `genesis` is a genesis entry whose frame, signatures and payload hold and whose hash is `expected`.
pub(crate) fn genesis_is(genesis: &[u8], expected: &OldVaultId) -> Result<(), ImportRefusal> {
    let entry = decode_old_log_entry(genesis)?;
    if !matches!(entry.op, OldLogOp::Genesis { .. }) {
        return Err(ImportRefusal::IdentityUnreadable("the entry kept as the genesis is of another kind".to_owned()));
    }
    if entry.hash != expected.0 {
        return Err(ImportRefusal::IdentityDisagrees { claimed: OldVaultId(entry.hash).to_hex(), expected: expected.to_hex() });
    }
    Ok(())
}
