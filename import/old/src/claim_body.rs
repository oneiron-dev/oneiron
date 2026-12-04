// PORTED FROM crates/oneiron-store/src/write_envelope/claim_body/codec.rs @ fc850abbb26
//! The old CLAIM body (entity type 0) with its four scope stamps, read from its pinned MessagePack bytes.
//!
//! Ported for the decode alone, with what the decode reads of the files beside it: `claim_body/mod.rs` (the key
//! set, the subject's two encodings, the body's fields), `claim_body/scope_stamp.rs` (a stamp id; the reserved base
//! world), `claim_body/scope.rs` (the recognized entries of the opaque `scope` map),
//! `claim_body/relationship_scope.rs` (`decode_relationship_scope`) and `write_envelope/claim_predicate.rs` (the
//! D17 grammar). There is no encoder: nothing new writes this form. The read path of the old engine allowed the
//! reserved predicate namespaces, so this reader does too.
//!
//! The four stamps: `worldId` (16 bytes; the reserved base id reads as `None`), `scopeFacetId` (16 bytes),
//! `scopeRelationshipId` (`all`, or an array of 16-byte ids, `[]` the explicit empty set) and `scopeProjectId`
//! (16 bytes), with `scopeVersion` = 2. A missing stamp, a stamp twice, or a stamp of another shape is refused.

use std::io::Cursor;

use rmpv::Value;

use crate::refusal::over;
use crate::{CEILINGS, ImportRefusal};

/// The pinned key set of the old CLAIM body (`CLAIM_BODY_KEYS`), in the old encoder's order.
pub const OLD_CLAIM_BODY_KEYS: [&str; 21] = [
    "pred", "val", "conf", "sal", "evid", "from", "to", "src", "worldId", "scopeRelationshipId", "subj", "scope",
    "appr", "life", "stale", "sess", "scopeFacetId", "scopeProjectId", "scopeVersion", "confBand", "confBasis",
];

/// The kinds of an old edge, by their stored byte (crates/oneiron-base/src/edge/kind.rs: bytes 0 to 35, no gap).
pub const OLD_EDGE_KINDS: [&str; 36] = [
    "authored_by", "scoped_to", "part_of", "supersedes", "belongs_to", "claim_of", "child_of", "assigned_to",
    "derived_from", "mentions", "about", "supports", "opposes", "participates_in", "attached", "employed_by",
    "has_facet", "facet_of", "in_world", "set_in", "same_as", "merged_into", "split_into", "blocked_by", "blocks",
    "fulfills", "discharged_by", "parent", "spawned_by", "addressed_to", "replies_to", "regenerates", "calls",
    "imports", "refs", "carries",
];

/// An old 16-byte entity id. Its sentinel patterns are refused (`is_reserved_entity_id_bytes` of
/// crates/oneiron-contracts/src/entity_id.rs: all zero, all 0xFF, a type byte and fifteen 0xFF; the last is read
/// here for every type byte, which refuses a little more than the old registry did and never passes less).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct OldEntityId(pub [u8; 16]);

impl OldEntityId {
    /// The reserved id of base reality (`base_world_id`).
    pub const BASE_WORLD: Self = Self([0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1]);
    /// The reserved default project (`default_project_id`).
    pub const DEFAULT_PROJECT: Self = Self([0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 2]);

    /// The id, unless its bytes are a sentinel.
    pub fn from_bytes(bytes: [u8; 16]) -> Option<Self> {
        let sentinel = bytes == [0; 16] || bytes[1..].iter().all(|byte| *byte == 0xFF);
        (!sentinel).then_some(Self(bytes))
    }

    fn from_slice(bytes: &[u8]) -> Option<Self> {
        Self::from_bytes(bytes.try_into().ok()?)
    }

    /// 32 hex digits of either case (`EntityId::from_hex`).
    pub(crate) fn from_hex_any_case(text: &str) -> Option<Self> {
        if text.len() != 32 {
            return None;
        }
        let mut bytes = [0_u8; 16];
        for (at, pair) in text.as_bytes().chunks_exact(2).enumerate() {
            let digit = |byte: u8| (byte as char).to_digit(16).map(|digit| digit as u8);
            bytes[at] = (digit(pair[0])? << 4) | digit(pair[1])?;
        }
        Self::from_bytes(bytes)
    }
}

/// `subj`: an entity (16 bytes) or an edge (33 bytes: source, kind byte, target).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OldClaimSubject {
    Entity(OldEntityId),
    /// `kind` indexes [`OLD_EDGE_KINDS`].
    Edge { source: OldEntityId, kind: u8, target: OldEntityId },
}

/// `confBand`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OldConfidenceBand {
    Low,
    Medium,
    High,
    Certain,
}

/// `confBasis`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OldVerdictBasis {
    CalibratedModel,
    DeterministicFallback,
}

/// `appr`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OldApproval {
    Auto,
    Proposed,
    Approved,
    Rejected,
}

/// `life`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OldLifecycle {
    Active,
    Superseded,
    Retracted,
}

/// `src`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OldClaimSource {
    UserStated,
    Observed,
    Inferred,
    Imported,
    ToolOutput,
    Generated,
}

/// An old CLAIM body as its bytes said, checked as the old decoder checked it. `val`, `evid` and `scope` stay the
/// opaque MessagePack values they were.
#[derive(Debug, Clone, PartialEq)]
pub struct OldClaimBody {
    pub predicate: String,
    pub subject: OldClaimSubject,
    pub value: Value,
    pub confidence: f32,
    pub confidence_band: OldConfidenceBand,
    pub confidence_basis: OldVerdictBasis,
    pub approval: OldApproval,
    pub lifecycle: OldLifecycle,
    pub salience: Option<f32>,
    pub evidence: Option<Value>,
    pub valid_from: Option<u64>,
    pub valid_to: Option<u64>,
    pub source: Option<OldClaimSource>,
    /// `worldId`; `None` is the reserved base world, stamped on the wire.
    pub world: Option<OldEntityId>,
    /// `scopeRelationshipId`; `None` is `all`, `Some(empty)` the explicit empty set; sorted, each id once.
    pub relationships: Option<Vec<OldEntityId>>,
    pub scope: Option<Value>,
    pub scope_facet: OldEntityId,
    pub scope_project: OldEntityId,
    pub session_tag: Option<String>,
    pub stale: bool,
}

fn refuse(reason: &'static str) -> ImportRefusal {
    ImportRefusal::OldBodyRefused { body: "claim", reason }
}

/// Reads one old CLAIM body: exactly one MessagePack map, no byte after it, every key from
/// [`OLD_CLAIM_BODY_KEYS`] at most once, every required key present, each value of its pinned shape.
pub fn decode_old_claim_body(data: &[u8]) -> Result<OldClaimBody, ImportRefusal> {
    over("an old claim body's bytes", data.len() as u64, CEILINGS.body_bytes)?;
    let mut cursor = Cursor::new(data);
    let value = rmpv::decode::read_value(&mut cursor).map_err(|_| refuse("body is not valid MessagePack"))?;
    if cursor.position() != data.len() as u64 {
        return Err(refuse("trailing bytes after body map"));
    }
    let Value::Map(entries) = value else {
        return Err(refuse("body must be a MessagePack map"));
    };

    let mut predicate = None;
    let mut subject = None;
    let mut claim_value = None;
    let mut confidence = None;
    let mut confidence_band = None;
    let mut confidence_basis = None;
    let mut approval = None;
    let mut lifecycle = None;
    let mut salience = None;
    let mut evidence = None;
    let mut valid_from = None;
    let mut valid_to = None;
    let mut source = None;
    let mut world = None;
    let mut relationships = None;
    let mut scope = None;
    let mut session_tag = None;
    let mut stale = None;
    let mut scope_facet = None;
    let mut scope_project = None;
    let mut scope_version = None;

    let mut seen = [false; OLD_CLAIM_BODY_KEYS.len()];
    for (key, value) in entries {
        let key = key.as_str().ok_or_else(|| refuse("body keys must be strings"))?;
        let index = OLD_CLAIM_BODY_KEYS
            .iter()
            .position(|known| *known == key)
            .ok_or_else(|| refuse("body key is not in the pinned CLAIM_BODY_KEYS set"))?;
        if std::mem::replace(&mut seen[index], true) {
            return Err(refuse("duplicate body key"));
        }
        match key {
            "pred" => predicate = Some(value.as_str().ok_or_else(|| refuse("pred must be a string"))?.to_owned()),
            "val" => claim_value = Some(value),
            "conf" => confidence = Some(unit_interval_f32(&value).ok_or_else(|| refuse("conf must be finite in [0, 1]"))?),
            "confBand" => {
                confidence_band = Some(match value.as_str() {
                    Some("low") => OldConfidenceBand::Low,
                    Some("medium") => OldConfidenceBand::Medium,
                    Some("high") => OldConfidenceBand::High,
                    Some("certain") => OldConfidenceBand::Certain,
                    _ => return Err(refuse("confBand must be one of low|medium|high|certain")),
                });
            }
            "confBasis" => {
                confidence_basis = Some(match value.as_str() {
                    Some("calibrated_model") => OldVerdictBasis::CalibratedModel,
                    Some("deterministic_fallback") => OldVerdictBasis::DeterministicFallback,
                    _ => return Err(refuse("confBasis must be one of calibrated_model|deterministic_fallback")),
                });
            }
            "sal" => salience = Some(unit_interval_f32(&value).ok_or_else(|| refuse("sal must be finite in [0, 1]"))?),
            "evid" => evidence = Some(value),
            "from" => valid_from = Some(value.as_u64().ok_or_else(|| refuse("from must be a non-negative integer"))?),
            "to" => valid_to = Some(value.as_u64().ok_or_else(|| refuse("to must be a non-negative integer"))?),
            "src" => {
                source = Some(match value.as_str() {
                    Some("user_stated") => OldClaimSource::UserStated,
                    Some("observed") => OldClaimSource::Observed,
                    Some("inferred") => OldClaimSource::Inferred,
                    Some("imported") => OldClaimSource::Imported,
                    Some("tool_output") => OldClaimSource::ToolOutput,
                    Some("generated") => OldClaimSource::Generated,
                    _ => {
                        return Err(refuse(
                            "src must be one of user_stated|observed|inferred|imported|tool_output|generated",
                        ));
                    }
                });
            }
            "worldId" => world = Some(scope_id(&value)?),
            "scopeFacetId" => scope_facet = Some(scope_id(&value)?),
            "scopeProjectId" => scope_project = Some(scope_id(&value)?),
            "scopeVersion" => scope_version = value.as_u64(),
            "scopeRelationshipId" => relationships = decode_relationship_scope(&value)?,
            "subj" => {
                let Value::Binary(bytes) = &value else {
                    return Err(refuse("subj must be MessagePack binary"));
                };
                subject = Some(decode_subject(bytes)?);
            }
            "scope" => scope = Some(value),
            "appr" => {
                approval = Some(match value.as_str() {
                    Some("auto") => OldApproval::Auto,
                    Some("proposed") => OldApproval::Proposed,
                    Some("approved") => OldApproval::Approved,
                    Some("rejected") => OldApproval::Rejected,
                    _ => return Err(refuse("appr must be one of auto|proposed|approved|rejected")),
                });
            }
            "life" => {
                lifecycle = Some(match value.as_str() {
                    Some("active") => OldLifecycle::Active,
                    Some("superseded") => OldLifecycle::Superseded,
                    Some("retracted") => OldLifecycle::Retracted,
                    _ => return Err(refuse("life must be one of active|superseded|retracted")),
                });
            }
            "stale" => {
                let Value::Boolean(flag) = value else {
                    return Err(refuse("stale must be a boolean"));
                };
                stale = Some(flag);
            }
            // "sess", the last key of the set.
            _ => {
                let tag = value.as_str().ok_or_else(|| refuse("sess must be a string"))?;
                if tag.trim().is_empty() {
                    return Err(refuse("sess must be a non-empty, non-whitespace string"));
                }
                session_tag = Some(tag.to_owned());
            }
        }
    }

    let relationships_stamped = seen[9];
    if scope_version != Some(2) || !relationships_stamped {
        return Err(refuse("missing required scope stamp/version"));
    }
    let stamped_world = world.ok_or_else(|| refuse("missing worldId"))?;
    let predicate = predicate.ok_or_else(|| refuse("missing required field pred"))?;
    validate_predicate(&predicate)?;
    validate_known_scope_entries(scope.as_ref())?;
    Ok(OldClaimBody {
        predicate,
        subject: subject.ok_or_else(|| refuse("missing required field subj"))?,
        value: claim_value.ok_or_else(|| refuse("missing required field val"))?,
        confidence: confidence.ok_or_else(|| refuse("missing required field conf"))?,
        confidence_band: confidence_band.ok_or_else(|| refuse("missing required field confBand"))?,
        confidence_basis: confidence_basis.ok_or_else(|| refuse("missing required field confBasis"))?,
        approval: approval.ok_or_else(|| refuse("missing required field appr"))?,
        lifecycle: lifecycle.ok_or_else(|| refuse("missing required field life"))?,
        salience,
        evidence,
        valid_from,
        valid_to,
        source,
        world: (stamped_world != OldEntityId::BASE_WORLD).then_some(stamped_world),
        relationships,
        scope,
        scope_facet: scope_facet.ok_or_else(|| refuse("missing scopeFacetId"))?,
        scope_project: scope_project.ok_or_else(|| refuse("missing scopeProjectId"))?,
        session_tag,
        stale: stale.unwrap_or(false),
    })
}

/// `unit_interval_f32` of claim_body/source_trust.rs: a float or an integer, finite, in `[0, 1]`.
fn unit_interval_f32(value: &Value) -> Option<f32> {
    let parsed = match value {
        Value::F32(v) => f64::from(*v),
        Value::F64(v) => *v,
        Value::Integer(v) => v.as_i64()? as f64,
        _ => return None,
    };
    (parsed.is_finite() && (0.0..=1.0).contains(&parsed)).then_some(parsed as f32)
}

/// `scope_stamp::scope_id`: 16 binary bytes, not a sentinel.
fn scope_id(value: &Value) -> Result<OldEntityId, ImportRefusal> {
    let Value::Binary(bytes) = value else {
        return Err(refuse("scope id must be binary"));
    };
    if bytes.len() != 16 {
        return Err(refuse("scope id must be 16 bytes"));
    }
    OldEntityId::from_slice(bytes).ok_or_else(|| refuse("invalid scope id"))
}

/// `decode_relationship_scope`: `all` is `None`; an array of stamp ids is the set, sorted, each id once.
fn decode_relationship_scope(value: &Value) -> Result<Option<Vec<OldEntityId>>, ImportRefusal> {
    if value.as_str() == Some("all") {
        return Ok(None);
    }
    let Value::Array(ids) = value else {
        return Err(refuse("invalid relationship scope"));
    };
    let mut set = ids.iter().map(scope_id).collect::<Result<Vec<_>, _>>()?;
    set.sort_unstable();
    set.dedup();
    Ok(Some(set))
}

/// `ClaimSubject::decode`.
fn decode_subject(bytes: &[u8]) -> Result<OldClaimSubject, ImportRefusal> {
    match bytes.len() {
        16 => OldEntityId::from_slice(bytes)
            .map(OldClaimSubject::Entity)
            .ok_or_else(|| refuse("subj entity id is reserved")),
        33 => {
            let source = OldEntityId::from_slice(&bytes[..16]).ok_or_else(|| refuse("subj EdgeRef source id"))?;
            let kind = bytes[16];
            if usize::from(kind) >= OLD_EDGE_KINDS.len() {
                return Err(refuse("subj EdgeRef kind byte is not a registered EdgeKind"));
            }
            let target = OldEntityId::from_slice(&bytes[17..]).ok_or_else(|| refuse("subj EdgeRef target id"))?;
            Ok(OldClaimSubject::Edge { source, kind, target })
        }
        _ => Err(refuse("subj must be a 16-byte entity id or a 33-byte EdgeRef")),
    }
}

/// The D17 grammar (`validate_predicate`, read path): at most 128 bytes, at least two segments joined by `.`,
/// each `[a-z][a-z0-9_]*`.
fn validate_predicate(predicate: &str) -> Result<(), ImportRefusal> {
    if predicate.len() > 128 {
        return Err(refuse("pred exceeds 128 bytes"));
    }
    let segment = |text: &str| {
        let bytes = text.as_bytes();
        bytes.first().is_some_and(u8::is_ascii_lowercase)
            && bytes[1..].iter().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || *b == b'_')
    };
    if !predicate.split('.').all(segment) {
        return Err(refuse("pred segments must match [a-z][a-z0-9_]*"));
    }
    if predicate.split('.').count() < 2 {
        return Err(refuse("pred requires at least 2 dot-joined segments"));
    }
    Ok(())
}

/// `validate_known_claim_scope_entries` (claim_body/scope.rs): inside an opaque `scope` map, `principal` at most
/// once and 16 binary bytes; one of `facet`/`facet_ref`/`facetRef` at most once and one `scopeProjectId` at most
/// once, each an id as binary or as hex. Every other entry stays unread.
fn validate_known_scope_entries(scope: Option<&Value>) -> Result<(), ImportRefusal> {
    let Some(Value::Map(entries)) = scope else {
        return Ok(());
    };
    let (mut principal_seen, mut facet_seen, mut project_seen) = (false, false, false);
    for (key, value) in entries {
        let seen = match key.as_str() {
            Some("principal") => {
                let Value::Binary(bytes) = value else {
                    return Err(refuse("invalid or duplicate principal scope"));
                };
                if std::mem::replace(&mut principal_seen, true) || OldEntityId::from_slice(bytes).is_none() {
                    return Err(refuse("invalid or duplicate principal scope"));
                }
                continue;
            }
            Some("facet" | "facet_ref" | "facetRef") => &mut facet_seen,
            Some("scopeProjectId") => &mut project_seen,
            _ => continue,
        };
        if std::mem::replace(seen, true) {
            return Err(refuse("duplicate scope selector"));
        }
        let id = match value {
            Value::Binary(bytes) => OldEntityId::from_slice(bytes),
            Value::String(text) => text.as_str().and_then(OldEntityId::from_hex_any_case),
            _ => None,
        };
        id.ok_or_else(|| refuse("scope selector id"))?;
    }
    Ok(())
}
