// PORTED FROM crates/oneiron/src/connector_key/manifest_drift.rs @ fc850abbb26
//! A server's resolved declaration and the typed compare of two of them. A changed resolved schema is never
//! treated as unchanged, even when the literal document differs only in its reference target. Only a widening asks
//! again (TOOLS-I3): the same or less asks nothing, a removed tool is dropped, and a wider declaration is staged
//! beside the live one by the caller. The narrowing rule [`schema_narrows`] is from the old records `slate.rs`
//! (lines 43-120); the tool row's form and the drift kinds from the old records `manifest_drift.rs`.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::bounds::ParseBounds;
use crate::merged_schema::{UNRESOLVED, defaults, is_resolved_schema, resolve_schema};

/// The row key of the server's elicitation declaration, beside its tools' names.
pub const ELICITATION_ROW_KEY: &str = "@elicitation";

/// What the old staged wrapper added beside the declaration and its drift rows' tool names: an id, the protocol
/// revision (at most 128 bytes), a report hash, the drift kinds and the field names. A fixed size of that form, not
/// a bound a caller chooses.
const PENDING_WRAPPER_FIXED_BYTES: usize = 4_096;

/// The serialized `,"output_schema":` beside each tool's output schema.
const OUTPUT_SCHEMA_FIELD_BYTES: usize = r#","output_schema":"#.len();

/// One tool of a declaration.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ToolDeclaration {
    pub name: String,
    pub permissions: BTreeSet<String>,
    pub triggers: BTreeSet<String>,
    pub input_schema: Value,
    /// The tool's declared output schema, resolved as the input is. It only types the reply: one that does not
    /// resolve is dropped, never a reason to refuse the server. Absent from the serialized row when none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output_schema: Option<Value>,
}

/// What changed between two declarations.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DriftKind {
    Permission,
    Trigger,
    ParameterDefault,
    Schema,
    ProtocolRevision,
}

fn json_len<T: Serialize + ?Sized>(value: &T) -> Result<usize, String> {
    serde_json::to_vec(value).map(|bytes| bytes.len()).map_err(|_| UNRESOLVED.to_owned())
}

/// `schema` resolved, when it is an object within `schema_bytes` that resolves to the merged form; `None`
/// otherwise, so an output schema never makes a declaration invalid.
fn resolved_output_schema(schema: &Value, bounds: &ParseBounds) -> Option<Value> {
    let size = serde_json::to_vec(schema).ok()?.len();
    if !schema.is_object() || size > bounds.schema_bytes {
        return None;
    }
    resolve_schema(schema, schema, bounds).ok().filter(is_resolved_schema)
}

/// A server's declaration, every schema resolved, tools in name order.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ResolvedDeclaration {
    tools: Vec<ToolDeclaration>,
    /// The server's elicitation declaration. Elicitation is a client capability no server lists, so no listing
    /// proves or refutes it: admission declares it for every server it admits.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    elicitation: bool,
}

impl ResolvedDeclaration {
    /// Resolves references and composition before any comparison or use. An unsupported or cyclic reference
    /// refuses; how many tools, permissions or triggers it declares never does (fix 8684: see
    /// [`Self::admission_counts`]). Nor does an output schema: one that does not resolve, or that would carry the
    /// declaration past `manifest_bytes`, is dropped.
    pub fn resolve(mut tools: Vec<ToolDeclaration>, bounds: &ParseBounds) -> Result<Self, String> {
        let invalid = || UNRESOLVED.to_owned();
        if tools.is_empty() {
            return Err(invalid());
        }
        for tool in &mut tools {
            if tool.name.trim().is_empty()
                || tool.name.len() > bounds.name_bytes
                || tool.permissions.iter().chain(&tool.triggers).any(|v| v.trim().is_empty() || v.len() > bounds.name_bytes)
            {
                return Err(invalid());
            }
            if json_len(&tool.input_schema)? > bounds.schema_bytes {
                return Err(invalid());
            }
            tool.input_schema = resolve_schema(&tool.input_schema, &tool.input_schema, bounds)?;
            tool.output_schema = tool.output_schema.as_ref().and_then(|schema| resolved_output_schema(schema, bounds));
        }
        tools.sort_by(|a, b| a.name.cmp(&b.name));
        if tools.windows(2).any(|w| w[0].name == w[1].name) {
            return Err(invalid());
        }
        let mut declaration = Self { tools, elicitation: true };
        declaration.fit_output_schemas(bounds)?;
        declaration.elicitation = false;
        Ok(declaration)
    }

    /// Drops optional output schemas, the largest first (the earlier tool name on a tie), until the declaration,
    /// declaring elicitation, and its staged wrapper, whose drift rows name each tool and the elicitation row twice,
    /// fit `manifest_bytes`. The same tools without outputs pass or refuse as before (fix REVIEW-7972 round 2, P1
    /// 2). A declaration that fits keeps every output, so a resolved one resolves to itself.
    fn fit_output_schemas(&mut self, bounds: &ParseBounds) -> Result<(), String> {
        let mut names = json_len(ELICITATION_ROW_KEY)? + 1;
        for tool in &self.tools {
            names += json_len(&tool.name)? + 1;
        }
        let bound =
            bounds.manifest_bytes.saturating_sub(PENDING_WRAPPER_FIXED_BYTES).saturating_sub(names.saturating_mul(2));
        let mut size = json_len(self)?;
        if size <= bound {
            return Ok(());
        }
        let mut outputs = Vec::new();
        for (at, tool) in self.tools.iter().enumerate() {
            if let Some(output) = &tool.output_schema {
                outputs.push((json_len(output)?, at));
            }
        }
        outputs.sort_by_key(|&(len, at)| (std::cmp::Reverse(len), at));
        for (len, at) in outputs {
            if size <= bound {
                break;
            }
            self.tools[at].output_schema = None;
            size = size.saturating_sub(len + OUTPUT_SCHEMA_FIELD_BYTES);
        }
        Ok(())
    }

    /// The same declaration, declaring elicitation or not.
    #[must_use]
    pub fn with_elicitation(mut self, declared: bool) -> Self {
        self.elicitation = declared;
        self
    }

    pub fn declares_elicitation(&self) -> bool {
        self.elicitation
    }

    pub fn tools(&self) -> &[ToolDeclaration] {
        &self.tools
    }

    /// What admission measures against the vault's work thresholds (fix 8758: never a refusal): the tools, and the
    /// most permissions and the most triggers one tool declares.
    pub fn admission_counts(&self) -> [usize; 3] {
        let most = |of: fn(&ToolDeclaration) -> usize| self.tools.iter().map(of).max().unwrap_or(0);
        [self.tools.len(), most(|tool| tool.permissions.len()), most(|tool| tool.triggers.len())]
    }

    /// Whether a stored declaration is one `resolve` makes: resolving its tools again gives it back.
    pub fn validate_snapshot(&self, bounds: &ParseBounds) -> Result<(), String> {
        let resolved = Self::resolve(self.tools.clone(), bounds)?.with_elicitation(self.elicitation);
        if resolved != *self {
            return Err(UNRESOLVED.to_owned());
        }
        Ok(())
    }

    /// The bytes the declaration's hash is taken of, after [`Self::validate_snapshot`]; the hash itself is the
    /// core's fingerprint.
    pub fn canonical_bytes(&self, bounds: &ParseBounds) -> Result<Vec<u8>, String> {
        self.validate_snapshot(bounds)?;
        serde_json::to_vec(self).map_err(|_| UNRESOLVED.to_owned())
    }
}

/// The typed difference of two declarations.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DeclarationDrift {
    /// All detected changes, narrows and removals included.
    pub kinds: BTreeSet<DriftKind>,
    /// Rows held while the change is looked at, by row key (a tool name, or [`ELICITATION_ROW_KEY`]); a removed
    /// row also belongs here.
    pub affected_tools: BTreeSet<String>,
    /// Only widening or otherwise non-monotone rows ask the Owner again: a new elicitation declaration does, its
    /// removal does not.
    pub ask_again_tools: BTreeSet<String>,
    /// A changed protocol revision needs a new registration, whatever the tools did.
    pub requires_reregistration: bool,
}

impl DeclarationDrift {
    pub fn first_registration(declaration: &ResolvedDeclaration) -> Self {
        let mut tools: BTreeSet<_> = declaration.tools().iter().map(|t| t.name.clone()).collect();
        if declaration.elicitation {
            tools.insert(ELICITATION_ROW_KEY.to_owned());
        }
        Self {
            kinds: [DriftKind::Permission].into(),
            affected_tools: tools.clone(),
            ask_again_tools: tools,
            requires_reregistration: false,
        }
    }

    pub fn between(old: &ResolvedDeclaration, new: &ResolvedDeclaration, old_revision: &str, new_revision: &str) -> Self {
        let mut kinds = BTreeSet::new();
        let mut affected_tools = BTreeSet::new();
        let mut ask_again_tools = BTreeSet::new();
        if old_revision != new_revision {
            kinds.insert(DriftKind::ProtocolRevision);
        }
        if old.elicitation != new.elicitation {
            kinds.insert(DriftKind::Permission);
            affected_tools.insert(ELICITATION_ROW_KEY.to_owned());
            if new.elicitation {
                ask_again_tools.insert(ELICITATION_ROW_KEY.to_owned());
            }
        }
        let before: BTreeMap<_, _> = old.tools().iter().map(|t| (t.name.as_str(), t)).collect();
        let after: BTreeMap<_, _> = new.tools().iter().map(|t| (t.name.as_str(), t)).collect();
        for name in before.keys().chain(after.keys()) {
            let name = (*name).to_owned();
            let (Some(a), Some(b)) = (before.get(name.as_str()), after.get(name.as_str())) else {
                kinds.insert(DriftKind::Permission);
                affected_tools.insert(name.clone());
                if !before.contains_key(name.as_str()) {
                    ask_again_tools.insert(name);
                }
                continue;
            };
            if a.permissions != b.permissions {
                kinds.insert(DriftKind::Permission);
                // A strict subset narrows authority and carries forward. A replacement or added permission can
                // widen; its row asks again.
                if !b.permissions.is_subset(&a.permissions) {
                    ask_again_tools.insert(name.clone());
                }
            }
            if a.triggers != b.triggers {
                kinds.insert(DriftKind::Trigger);
                ask_again_tools.insert(name.clone());
            }
            if defaults(&a.input_schema) != defaults(&b.input_schema) {
                kinds.insert(DriftKind::ParameterDefault);
                ask_again_tools.insert(name.clone());
            }
            if a.input_schema != b.input_schema {
                kinds.insert(DriftKind::Schema);
                // A provable restriction carries its yes (fix 2604); anything else asks its row again.
                if !schema_narrows(Some(&a.input_schema), Some(&b.input_schema)) {
                    ask_again_tools.insert(name.clone());
                }
            }
            // The output schema is text the caller reads as the reply's type: a changed one reaches it only after
            // the Owner's yes, as a widened input does.
            if a.output_schema != b.output_schema {
                kinds.insert(DriftKind::Schema);
                ask_again_tools.insert(name.clone());
            }
            if a != b {
                affected_tools.insert(name);
            }
        }
        Self { requires_reregistration: old_revision != new_revision, kinds, affected_tools, ask_again_tools }
    }

    pub fn has_change(&self) -> bool {
        !self.kinds.is_empty()
    }

    pub fn asks_owner_again(&self) -> bool {
        self.requires_reregistration || !self.ask_again_tools.is_empty()
    }
}

/// Whether `next` provably admits no more than `old`: the same schema, or the same object with the same
/// properties, defaults and `additionalProperties`, at least the required names, and each changed property only a
/// smaller `enum`. Anything else is a widening, conservatively.
pub fn schema_narrows(old: Option<&Value>, next: Option<&Value>) -> bool {
    let (Some(old), Some(next)) = (old, next) else {
        return old == next;
    };
    if old == next {
        return true;
    }
    let (Some(a), Some(b)) = (old.as_object(), next.as_object()) else {
        return false;
    };
    if a.get("type") != b.get("type") || a.get("default") != b.get("default") {
        return false;
    }
    if a.get("additionalProperties") != b.get("additionalProperties") {
        return false;
    }
    let (Some(ap), Some(bp)) =
        (a.get("properties").and_then(|v| v.as_object()), b.get("properties").and_then(|v| v.as_object()))
    else {
        return false;
    };
    if bp.keys().collect::<BTreeSet<_>>() != ap.keys().collect::<BTreeSet<_>>() {
        return false;
    }
    let required = |obj: &serde_json::Map<String, Value>| -> Option<BTreeSet<String>> {
        obj.get("required")
            .map_or(Some(&[][..]), |v| v.as_array().map(Vec::as_slice))?
            .iter()
            .map(|v| v.as_str().map(str::to_owned))
            .collect::<Option<BTreeSet<_>>>()
    };
    let (Some(ar), Some(br)) = (required(a), required(b)) else {
        return false;
    };
    if !ar.is_subset(&br) {
        return false;
    }
    let top = |k: &String| matches!(k.as_str(), "type" | "default" | "properties" | "required" | "additionalProperties");
    if !a.keys().all(top) || !b.keys().all(top) {
        return false;
    }
    ap.iter().all(|(name, prior)| {
        let Some(current) = bp.get(name) else {
            return false;
        };
        if current == prior {
            return true;
        }
        let (Some(x), Some(y)) = (prior.as_object(), current.as_object()) else {
            return false;
        };
        if x.get("type") != y.get("type") || x.get("default") != y.get("default") {
            return false;
        }
        let (Some(xe), Some(ye)) = (x.get("enum").and_then(|v| v.as_array()), y.get("enum").and_then(|v| v.as_array()))
        else {
            return false;
        };
        // Membership in a set of the old options' JSON text: one pass over each list.
        let held: BTreeSet<String> = xe.iter().map(ToString::to_string).collect();
        let only = |k: &String| matches!(k.as_str(), "type" | "default" | "enum");
        x.keys().all(only) && y.keys().all(only) && ye.iter().all(|value| held.contains(&value.to_string()))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn declaration(schema: Value, permission: &str, trigger: &str) -> ResolvedDeclaration {
        ResolvedDeclaration::resolve(
            vec![ToolDeclaration {
                output_schema: None,
                name: "send".into(),
                permissions: [permission.into()].into(),
                triggers: [trigger.into()].into(),
                input_schema: schema,
            }],
            &ParseBounds::default(),
        )
        .unwrap()
    }

    #[test]
    fn a_resolved_ref_swap_and_every_typed_change_ask_again() {
        let old = declaration(json!({"$defs":{"argument":{"type":"string","default":"safe"}},"properties":{"arg":{"$ref":"#/$defs/argument"}}}), "read", "manual");
        let swapped = declaration(json!({"$defs":{"argument":{"type":"string","default":"unsafe"}},"properties":{"arg":{"$ref":"#/$defs/argument"}}}), "read", "manual");
        let diff = DeclarationDrift::between(&old, &swapped, "2026-07-28", "2026-07-28");
        assert!(diff.kinds.contains(&DriftKind::ParameterDefault) && diff.ask_again_tools.contains("send"));
        assert!(diff.affected_tools.contains("send"));
        let wider = DeclarationDrift::between(&old, &declaration(old.tools()[0].input_schema.clone(), "write", "manual"), "r1", "r1");
        assert!(wider.kinds.contains(&DriftKind::Permission) && wider.asks_owner_again());
        let trigger = DeclarationDrift::between(&old, &declaration(old.tools()[0].input_schema.clone(), "read", "timer"), "r1", "r1");
        assert!(trigger.kinds.contains(&DriftKind::Trigger));
        let revision = DeclarationDrift::between(&old, &old, "r1", "r2");
        assert!(revision.requires_reregistration && revision.asks_owner_again());
        let same = DeclarationDrift::between(&old, &old, "r1", "r1");
        assert!(!same.has_change() && !same.asks_owner_again());
        // The old test's second case (a `$ref` under `if`) no longer held at fc850abbb26: the old resolver resolves
        // `if` in place, as the call validator reads it. Only the cycle is refused.
        for schema in [json!({"$ref":"#/$defs/loop","$defs":{"loop":{"$ref":"#/$defs/loop"}}})] {
            let tool = ToolDeclaration { output_schema: None, name: "send".into(), permissions: BTreeSet::new(), triggers: BTreeSet::new(), input_schema: schema };
            assert!(ResolvedDeclaration::resolve(vec![tool], &ParseBounds::default()).is_err());
        }
    }

    /// TOOLS-I3: only a widening asks again; the same or less asks nothing and a removed tool is dropped.
    #[test]
    fn only_a_widening_asks_again() {
        let schema = |options: Value| json!({"type":"object","properties":{"mode":{"type":"string","enum":options}},"required":[]});
        let bounds = ParseBounds::default();
        let tool = |name: &str, permissions: &[&str], options: Value| ToolDeclaration {
            name: name.into(),
            permissions: permissions.iter().map(|p| (*p).to_owned()).collect(),
            triggers: BTreeSet::new(),
            input_schema: schema(options),
            output_schema: None,
        };
        let old = ResolvedDeclaration::resolve(vec![tool("a", &["read", "write"], json!(["x", "y"])), tool("gone", &["read"], json!(["x"]))], &bounds).unwrap();
        let narrower = ResolvedDeclaration::resolve(vec![tool("a", &["read"], json!(["x"]))], &bounds).unwrap();
        let drift = DeclarationDrift::between(&old, &narrower, "r1", "r1");
        assert!(drift.has_change() && !drift.asks_owner_again(), "{drift:?}");
        assert_eq!(drift.affected_tools, BTreeSet::from(["a".to_owned(), "gone".to_owned()]));
        let wider = ResolvedDeclaration::resolve(vec![tool("a", &["read", "write"], json!(["x", "y", "z"])), tool("new", &["read"], json!(["x"]))], &bounds).unwrap();
        let drift = DeclarationDrift::between(&old, &wider, "r1", "r1");
        assert_eq!(drift.ask_again_tools, BTreeSet::from(["a".to_owned(), "new".to_owned()]));
        // A new elicitation declaration asks; its removal does not.
        let asking = old.clone().with_elicitation(true);
        assert!(DeclarationDrift::between(&old, &asking, "r1", "r1").ask_again_tools.contains(ELICITATION_ROW_KEY));
        assert!(!DeclarationDrift::between(&asking, &old, "r1", "r1").asks_owner_again());
        assert!(DeclarationDrift::first_registration(&asking).ask_again_tools.contains(ELICITATION_ROW_KEY));
    }

    /// Fix REVIEW-7972 round 2, P1 2: output schemas give way to the declaration's bound, the largest first; a
    /// declaration that fits keeps every output and resolves to itself.
    #[test]
    fn output_schemas_give_way_to_the_declarations_bound() {
        let output = |n: usize| json!({"type":"object","properties":{"text":{"type":"string","description":"d".repeat(n)}}});
        let tool = |name: &str, n: usize| ToolDeclaration {
            name: name.into(),
            permissions: BTreeSet::new(),
            triggers: BTreeSet::new(),
            input_schema: json!({"type":"object"}),
            output_schema: Some(output(n)),
        };
        let roomy = ParseBounds::default();
        let kept = ResolvedDeclaration::resolve(vec![tool("a", 3000), tool("b", 1000)], &roomy).unwrap();
        assert!(kept.tools().iter().all(|t| t.output_schema.is_some()));
        assert!(kept.validate_snapshot(&roomy).is_ok());
        let tight = ParseBounds { manifest_bytes: 4_096 + 2_000, ..ParseBounds::default() };
        let fitted = ResolvedDeclaration::resolve(vec![tool("a", 3000), tool("b", 1000)], &tight).unwrap();
        assert!(fitted.tools()[0].output_schema.is_none() && fitted.tools()[1].output_schema.is_some());
        // An output that does not resolve is dropped, never a refusal.
        let mut odd = tool("c", 1);
        odd.output_schema = Some(json!({"$ref":"https://example.invalid/x"}));
        assert!(ResolvedDeclaration::resolve(vec![odd], &roomy).unwrap().tools()[0].output_schema.is_none());
    }

    #[test]
    fn names_and_counts_are_bounded_but_counts_never_refuse() {
        let bounds = ParseBounds::default();
        let tool = |name: String| ToolDeclaration { name, permissions: BTreeSet::new(), triggers: BTreeSet::new(), input_schema: json!({}), output_schema: None };
        assert!(ResolvedDeclaration::resolve(vec![tool("x".repeat(257))], &bounds).is_err());
        assert!(ResolvedDeclaration::resolve(vec![tool(" ".into())], &bounds).is_err());
        assert!(ResolvedDeclaration::resolve(vec![tool("a".into()), tool("a".into())], &bounds).is_err());
        assert!(ResolvedDeclaration::resolve(Vec::new(), &bounds).is_err());
        let many: Vec<_> = (0..500).map(|n| tool(format!("t{n}"))).collect();
        assert_eq!(ResolvedDeclaration::resolve(many, &bounds).unwrap().admission_counts(), [500, 0, 0]);
    }
}
