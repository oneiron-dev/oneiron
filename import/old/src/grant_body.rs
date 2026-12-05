// PORTED FROM crates/oneiron/src/access_grant/codec.rs @ fc850abbb26
//! The old AccessGrant body (schema 5), read by its strict decode. Nothing new writes this form: new Grants are
//! written by the signed-act codec.
//!
//! Ported for the decode alone, with what it reads of the files beside it: the key set
//! (crates/oneiron-store/src/serialize/access_grant_fields.rs), the scope shapes and `AccessGrant::validate`
//! (crates/oneiron/src/access_grant/record.rs), the shared brief's scope (crates/oneiron/src/share.rs), the six-axis
//! Scope as `scope_codec::decode_scope_value` reads it (crates/oneiron-authority/src/federation/scope.rs and
//! scope_codec.rs: a named map, each axis `{kind, values}`, the ceiling `{kind, value}`) and the erased principal
//! (crates/oneiron-store/src/receipt_identity.rs). A body whose principal was erased is inert history: it reads,
//! with no principal, and grants nothing.

use std::io::Cursor;

use rmpv::Value;

use crate::refusal::over;
use crate::{CEILINGS, ImportRefusal, OldEntityId};

/// The pinned key set of the old Grant body (`ACCESS_GRANT_BODY_KEYS`), in the old encoder's order.
pub const OLD_GRANT_BODY_KEYS: [&str; 11] = [
    "schema_version", "principal_ref", "scope", "capability", "status", "created_at", "revoked_at", "expires_at",
    "authority_scope", "companion_bounds", "witness_read_history",
];

/// The one schema version the old decode read (`ACCESS_GRANT_SCHEMA_VERSION`).
pub const OLD_GRANT_SCHEMA_VERSION: u64 = 5;

/// The principal an erased Grant's inert history names: no one.
const ERASED_PRINCIPAL: &str = "erased";

/// What an old Grant covered (`AccessGrantScope`). Each kind has its own pinned keys.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OldGrantScope {
    Messages { space: OldEntityId },
    Summaries { space: OldEntityId },
    RelationshipClaims { space: OldEntityId },
    ConversationMessages { conversation: OldEntityId },
    /// `left` sorts before `right` (a live body).
    DiaryCoreference { left: OldEntityId, right: OldEntityId },
    SharedBrief { brief: String, worlds: Vec<OldEntityId>, facets: Vec<OldEntityId>, include_unscoped: bool },
    ChannelIdentity { identity: OldEntityId, envelope: OldEntityId },
    CompanionProfile { person: OldEntityId, facet: Option<OldEntityId> },
    /// `rung`: one of full, titles, busy, slots, nothing.
    Calendar { calendar: OldEntityId, rung: &'static str },
}

impl OldGrantScope {
    /// The one capability string that pairs with this scope (`required_capability`).
    pub fn capability(&self) -> &'static str {
        match self {
            Self::Messages { .. } | Self::ConversationMessages { .. } => "messages.read",
            Self::Summaries { .. } => "summaries.read",
            Self::RelationshipClaims { .. } => "relationshipClaims.read",
            Self::CompanionProfile { .. } => "companion_profile.read",
            Self::Calendar { .. } => "calendar.disclosure_read",
            Self::SharedBrief { .. } => "brief.share.read",
            Self::ChannelIdentity { .. } => "channel_identity.scoped_read",
            Self::DiaryCoreference { .. } => "diary_coreference.read",
        }
    }
}

/// One axis of the old six-axis Scope. An empty `Some` reads as `Bottom`, as the old reader read it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OldAxis<T> {
    Bottom,
    All,
    /// Sorted, each member once.
    Some(Vec<T>),
}

/// The old six-axis Scope (`federation::Scope`); a missing axis is `Bottom`. `sensitivity`: `None` is bottom (no
/// content at all), `Some(band)` at most that band (`all` reads as `restricted`, the top band).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OldSixAxisScope {
    pub worlds: OldAxis<OldEntityId>,
    pub facets: OldAxis<OldEntityId>,
    pub bands: OldAxis<u8>,
    pub audience: OldAxis<OldEntityId>,
    pub verbs: OldAxis<String>,
    pub sensitivity: Option<&'static str>,
}

/// `status`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OldGrantStatus {
    Expired,
    Active,
    Revoked,
}

/// An old Grant body as its bytes said, checked as the old strict decode checked it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OldGrantBody {
    /// `None`: the principal was erased; the body is inert history and grants nothing.
    pub principal: Option<OldEntityId>,
    pub scope: OldGrantScope,
    /// The pinned capability string; always `scope.capability()`.
    pub capability: &'static str,
    pub status: OldGrantStatus,
    pub created_at: u64,
    pub revoked_at: Option<u64>,
    pub expires_at: Option<u64>,
    pub authority_scope: OldSixAxisScope,
    /// The issuing slip's id and its record ceiling (a companion profile's Grant alone).
    pub companion_bounds: Option<(String, OldSixAxisScope)>,
}

fn refuse(reason: &'static str) -> ImportRefusal {
    ImportRefusal::OldBodyRefused { body: "Grant", reason }
}

/// Reads one old Grant body: exactly one MessagePack map and no byte after it, the eleven keys each once and no
/// other, schema 5, every term of its pinned shape; a live body also passes `AccessGrant::validate`, an erased one
/// only the pairing of its scope and capability (as `decode_erased_grant_body` held).
pub fn decode_old_grant_body(data: &[u8]) -> Result<OldGrantBody, ImportRefusal> {
    over("an old Grant body's bytes", data.len() as u64, CEILINGS.body_bytes)?;
    let mut cursor = Cursor::new(data);
    let value = rmpv::decode::read_value(&mut cursor).map_err(|_| refuse("body is not valid MessagePack"))?;
    if cursor.position() != data.len() as u64 {
        return Err(refuse("trailing bytes after body map"));
    }
    let [version, principal, scope, capability, status, created_at, revoked_at, expires_at, authority_scope, bounds, _] =
        exact_keys(&value, &OLD_GRANT_BODY_KEYS, "the body's keys are not the eleven pinned keys")?;
    if version.as_u64() != Some(OLD_GRANT_SCHEMA_VERSION) {
        return Err(refuse("schema_version is not 5"));
    }
    let scope = decode_scope(scope)?;
    let capability = match capability.as_str() {
        Some(text) if text == scope.capability() => scope.capability(),
        _ => return Err(refuse("scope and capability are not a matched pair")),
    };
    let status = match status.as_str() {
        Some("expired") => OldGrantStatus::Expired,
        Some("active") => OldGrantStatus::Active,
        Some("revoked") => OldGrantStatus::Revoked,
        _ => return Err(refuse("status must be one of expired|active|revoked")),
    };
    let created_at = created_at.as_u64().ok_or_else(|| refuse("created_at must be a non-negative integer"))?;
    let optional_time = |value: &Value| match value {
        Value::Nil => Ok(None),
        value => value.as_u64().map(Some).ok_or_else(|| refuse("a time must be nil or a non-negative integer")),
    };
    let body = OldGrantBody {
        principal: match principal.as_str() {
            Some(ERASED_PRINCIPAL) => None,
            _ => Some(entity_ref(principal)?),
        },
        scope,
        capability,
        status,
        created_at,
        revoked_at: optional_time(revoked_at)?,
        expires_at: optional_time(expires_at)?,
        authority_scope: decode_six_axis_scope(authority_scope)?,
        companion_bounds: match bounds {
            Value::Nil => None,
            bounds => {
                let [slip, ceiling] =
                    exact_keys(bounds, &["issuer_slip", "ceiling"], "companion_bounds is not its two keys")?;
                let slip = slip.as_str().ok_or_else(|| refuse("issuer_slip must be a string"))?.to_owned();
                Some((slip, decode_six_axis_scope(ceiling)?))
            }
        },
    };
    if body.principal.is_some() {
        validate_live(&body)?;
    }
    Ok(body)
}

/// `AccessGrant::validate` (with `validate_shared_brief_grant`), over a decoded live body.
fn validate_live(body: &OldGrantBody) -> Result<(), ImportRefusal> {
    match &body.scope {
        OldGrantScope::SharedBrief { brief, .. } if brief.trim().is_empty() => {
            return Err(refuse("a shared brief's brief_ref is blank"));
        }
        OldGrantScope::DiaryCoreference { left, right } if left >= right => {
            return Err(refuse("a diary coreference's left_ref must sort before its right_ref"));
        }
        _ => {}
    }
    if body.expires_at.is_some_and(|end| end < body.created_at) {
        return Err(refuse("expires_at is before created_at"));
    }
    if body.companion_bounds.is_some() && !matches!(body.scope, OldGrantScope::CompanionProfile { .. }) {
        return Err(refuse("companion_bounds on a Grant that is not a companion profile's"));
    }
    match (body.status, body.revoked_at) {
        (OldGrantStatus::Expired, None) if body.expires_at.is_some() => Ok(()),
        (OldGrantStatus::Active, None) => Ok(()),
        (OldGrantStatus::Revoked, Some(revoked_at)) if revoked_at >= body.created_at => Ok(()),
        _ => Err(refuse("status, revoked_at and expires_at disagree")),
    }
}

/// The values of a map that holds exactly `keys` (each once, every one, no other), in the order of `keys`
/// (`Entries::exact_keys` of crates/oneiron-contracts/src/msgpack.rs).
fn exact_keys<'a, const N: usize>(
    value: &'a Value,
    keys: &[&str; N],
    reason: &'static str,
) -> Result<[&'a Value; N], ImportRefusal> {
    let Value::Map(entries) = value else {
        return Err(refuse(reason));
    };
    let mut found: [Option<&Value>; N] = [None; N];
    for (key, value) in entries {
        let at = key.as_str().and_then(|key| keys.iter().position(|known| *known == key)).ok_or_else(|| refuse(reason))?;
        if found[at].replace(value).is_some() {
            return Err(refuse(reason));
        }
    }
    let mut out = [&Value::Nil; N];
    for (slot, value) in out.iter_mut().zip(found) {
        *slot = value.ok_or_else(|| refuse(reason))?;
    }
    Ok(out)
}

/// `decode_entity_ref`: 32 hex digits of either case, not a sentinel.
fn entity_ref(value: &Value) -> Result<OldEntityId, ImportRefusal> {
    value.as_str().and_then(OldEntityId::from_hex_any_case).ok_or_else(|| refuse("an id must be 32 hex digits"))
}

/// `decode_scope`: the kind selects the key set.
fn decode_scope(value: &Value) -> Result<OldGrantScope, ImportRefusal> {
    let kind = match value {
        Value::Map(entries) => entries.iter().find(|(key, _)| key.as_str() == Some("kind")).and_then(|(_, v)| v.as_str()),
        _ => None,
    };
    let shape = "the scope's keys are not its kind's pinned keys";
    Ok(match kind.ok_or_else(|| refuse("the scope has no kind"))? {
        kind @ ("messages" | "summaries" | "relationshipClaims") => {
            let [_, space] = exact_keys(value, &["kind", "space_ref"], shape)?;
            let space = entity_ref(space)?;
            match kind {
                "messages" => OldGrantScope::Messages { space },
                "summaries" => OldGrantScope::Summaries { space },
                _ => OldGrantScope::RelationshipClaims { space },
            }
        }
        "conversation_messages" => {
            let [_, conversation] = exact_keys(value, &["kind", "conversation_ref"], shape)?;
            OldGrantScope::ConversationMessages { conversation: entity_ref(conversation)? }
        }
        "diary_coreference" => {
            let [_, left, right] = exact_keys(value, &["kind", "left_ref", "right_ref"], shape)?;
            OldGrantScope::DiaryCoreference { left: entity_ref(left)?, right: entity_ref(right)? }
        }
        "shared_brief" => {
            let [_, brief, worlds, facets, include] =
                exact_keys(value, &["kind", "brief_ref", "world_refs", "facet_refs", "include_unscoped"], shape)?;
            OldGrantScope::SharedBrief {
                brief: brief.as_str().ok_or_else(|| refuse("brief_ref must be a string"))?.to_owned(),
                worlds: distinct_refs(worlds)?,
                facets: distinct_refs(facets)?,
                include_unscoped: include.as_bool().ok_or_else(|| refuse("include_unscoped must be a boolean"))?,
            }
        }
        "channel_identity" => {
            let [_, identity, envelope] = exact_keys(value, &["kind", "identity_ref", "envelope_ref"], shape)?;
            OldGrantScope::ChannelIdentity { identity: entity_ref(identity)?, envelope: entity_ref(envelope)? }
        }
        "companion_profile" => {
            let [_, person, facet] = exact_keys(value, &["kind", "person_ref", "facet_ref"], shape)?;
            let facet = match facet {
                Value::Nil => None,
                facet => Some(entity_ref(facet)?),
            };
            OldGrantScope::CompanionProfile { person: entity_ref(person)?, facet }
        }
        "calendar" => {
            let [_, calendar, rung] = exact_keys(value, &["kind", "calendar_ref", "rung"], shape)?;
            let rung = ["full", "titles", "busy", "slots", "nothing"]
                .into_iter()
                .find(|known| rung.as_str() == Some(known))
                .ok_or_else(|| refuse("rung must be one of full|titles|busy|slots|nothing"))?;
            OldGrantScope::Calendar { calendar: entity_ref(calendar)?, rung }
        }
        _ => return Err(refuse("the scope's kind is not one of the old Grant's nine")),
    })
}

/// `decode_refs` of the shared brief: an array of ids, each once.
fn distinct_refs(value: &Value) -> Result<Vec<OldEntityId>, ImportRefusal> {
    let Value::Array(values) = value else {
        return Err(refuse("refs must be an array"));
    };
    let mut refs = values.iter().map(entity_ref).collect::<Result<Vec<_>, _>>()?;
    refs.sort_unstable();
    let before = refs.len();
    refs.dedup();
    if refs.len() != before {
        return Err(refuse("a ref is named twice"));
    }
    Ok(refs)
}

/// The six-axis Scope as its serde derive read it from a named map: the axes of `Scope` (each optional, a missing one
/// is bottom), no other key, no key twice.
fn decode_six_axis_scope(value: &Value) -> Result<OldSixAxisScope, ImportRefusal> {
    let Value::Map(entries) = value else {
        return Err(refuse("a six-axis scope must be a map"));
    };
    const AXES: [&str; 6] = ["worlds", "facets", "bands", "audience", "verbs", "sensitivity"];
    let mut found: [Option<&Value>; 6] = [None; 6];
    for (key, value) in entries {
        let at = key
            .as_str()
            .and_then(|key| AXES.iter().position(|axis| *axis == key))
            .ok_or_else(|| refuse("a six-axis scope holds a key that is not an axis"))?;
        if found[at].replace(value).is_some() {
            return Err(refuse("a six-axis scope names an axis twice"));
        }
    }
    let id = |value: &Value| {
        // `ScopeId`: canonical lower hex only.
        let text = value.as_str().filter(|text| !text.bytes().any(|b| b.is_ascii_uppercase()));
        text.and_then(OldEntityId::from_hex_any_case).ok_or_else(|| refuse("a scope id is not 32 lower hex digits"))
    };
    let band = |value: &Value| {
        value.as_u64().and_then(|band| u8::try_from(band).ok()).ok_or_else(|| refuse("a band is not a byte"))
    };
    let verb = |value: &Value| value.as_str().map(str::to_owned).ok_or_else(|| refuse("a verb is not a string"));
    Ok(OldSixAxisScope {
        worlds: axis(found[0], id)?,
        facets: axis(found[1], id)?,
        bands: axis(found[2], band)?,
        audience: axis(found[3], id)?,
        verbs: axis(found[4], verb)?,
        sensitivity: match found[5] {
            None => None,
            Some(ceiling) => {
                let (kind, band) = tagged(ceiling, "value")?;
                match (kind, band.map(Value::as_str)) {
                    ("bottom", None) => None,
                    ("all", None) => Some("restricted"),
                    ("at_most", Some(Some(band))) => Some(
                        ["public", "private", "sensitive", "restricted"]
                            .into_iter()
                            .find(|known| *known == band)
                            .ok_or_else(|| refuse("a sensitivity band is not one of the four"))?,
                    ),
                    _ => return Err(refuse("a sensitivity ceiling is not bottom, all or at_most")),
                }
            }
        },
    })
}

/// One adjacently tagged value `{kind, <content>}`: its kind and its content, if present (a nil content of a unit
/// kind reads as absent, as serde reads it).
fn tagged<'a>(value: &'a Value, content: &str) -> Result<(&'a str, Option<&'a Value>), ImportRefusal> {
    let Value::Map(entries) = value else {
        return Err(refuse("a tagged scope value must be a map"));
    };
    let (mut kind, mut inner) = (None, None);
    for (key, value) in entries {
        let slot = match key.as_str() {
            Some("kind") => &mut kind,
            Some(key) if key == content => &mut inner,
            _ => return Err(refuse("a tagged scope value holds another key")),
        };
        if slot.replace(value).is_some() {
            return Err(refuse("a tagged scope value names a key twice"));
        }
    }
    let kind = kind.and_then(Value::as_str).ok_or_else(|| refuse("a tagged scope value has no kind"))?;
    Ok((kind, inner.filter(|inner| !inner.is_nil())))
}

/// One axis: missing or `bottom` is bottom, `all` is all, `some` with its values (empty reads as bottom).
fn axis<T: Ord>(
    value: Option<&Value>,
    member: impl Fn(&Value) -> Result<T, ImportRefusal>,
) -> Result<OldAxis<T>, ImportRefusal> {
    let Some(value) = value else {
        return Ok(OldAxis::Bottom);
    };
    Ok(match tagged(value, "values")? {
        ("bottom", None) => OldAxis::Bottom,
        ("all", None) => OldAxis::All,
        ("some", Some(Value::Array(values))) => {
            let mut members = values.iter().map(member).collect::<Result<Vec<_>, _>>()?;
            members.sort();
            members.dedup();
            if members.is_empty() { OldAxis::Bottom } else { OldAxis::Some(members) }
        }
        _ => return Err(refuse("a scope axis is not bottom, all or some with values")),
    })
}
