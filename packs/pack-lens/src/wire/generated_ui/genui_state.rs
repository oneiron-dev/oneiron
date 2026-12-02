// PORTED FROM crates/oneiron-lens-wire/src/lens/generated_ui/genui_state.rs @ fc850abbb26
//! Action manifest, typed `$state` schema and patch rules, card lifecycle, and the interactivity gate.

use super::GeneratedUiNode;
use crate::wire::atom::{
    FiniteF64, GeneratedUiResultSetAtom, LensAtom, LensNode, LensText, LensTextSpan,
};
use crate::wire::bounds;
use crate::wire::self_ui::{SelfUiAction, SelfUiValue};
use crate::wire::validate::MAX_LENS_TOKEN_BYTES;
use crate::wire::wire_ids::{
    LensAtomId, LensRenderId, SelfUiActionId, SelfUiOptionValue, SelfUiStateKey,
};
use crate::wire::wire_limits::serialize_tagged;
use crate::{Error, Result};
use serde::{Deserialize, Deserializer, Serialize, Serializer, de};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fmt;

/// JSON-Pointer prefix that addresses the flattened `$state` snapshot. State keys
/// are lens tokens (ASCII alnum, `.`, `_`, `-`), so no pointer escaping is possible
/// and a `/values/` wrapper segment can never appear.
const GENERATED_UI_STATE_POINTER_PREFIX: &str = "/$state/";

/// The longest pointer the state key grammar admits: the prefix plus one lens token.
const MAX_STATE_PATCH_PATH_BYTES: usize =
    GENERATED_UI_STATE_POINTER_PREFIX.len() + MAX_LENS_TOKEN_BYTES;

/// Ruled interaction tiers (ONEIRON-ARCH-0048 G2). Deterministic and model tiers
/// yield triggers only; execution stays behind the host-stamped write chokepoints.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GeneratedUiActionTier {
    Local,
    DeterministicTool,
    ModelRoundTrip,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct GeneratedUiActionDeclaration {
    pub element_id: LensAtomId,
    pub action_id: SelfUiActionId,
    pub tier: GeneratedUiActionTier,
    pub action: SelfUiAction,
}

impl GeneratedUiActionDeclaration {
    pub(super) fn validate(&self) -> Result<()> {
        self.action.validate()?;
        if self.tier == GeneratedUiActionTier::Local
            && self
                .action
                .args
                .iter()
                .any(|arg| matches!(arg, SelfUiValue::Handle(_)))
        {
            return Err(Error::InvalidConfig(
                "generated-ui local actions must not declare host handle arguments".to_string(),
            ));
        }
        Ok(())
    }
}

impl<'de> Deserialize<'de> for GeneratedUiActionDeclaration {
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase", deny_unknown_fields)]
        struct GeneratedUiActionDeclarationWire {
            element_id: LensAtomId,
            action_id: SelfUiActionId,
            tier: GeneratedUiActionTier,
            action: SelfUiAction,
        }

        let wire = GeneratedUiActionDeclarationWire::deserialize(deserializer)?;
        let declaration = Self {
            element_id: wire.element_id,
            action_id: wire.action_id,
            tier: wire.tier,
            action: wire.action,
        };
        declaration.validate().map_err(de::Error::custom)?;
        Ok(declaration)
    }
}

/// Client-authored interaction event. It names *what was touched* and nothing else:
/// no command, actor, source, approval, or authority field exists on the wire.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct GeneratedUiActionEvent {
    pub card_id: LensRenderId,
    pub element_id: LensAtomId,
    pub action_id: SelfUiActionId,
    #[serde(default)]
    pub patch: Vec<GeneratedUiStatePatch>,
    pub occurred_at: u64,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(
    tag = "type",
    content = "value",
    rename_all = "snake_case",
    deny_unknown_fields
)]
pub enum SelfUiStateValue {
    Bool(bool),
    Number(FiniteF64),
    Text(LensText),
    Token(SelfUiOptionValue),
}

impl SelfUiStateValue {
    #[must_use]
    pub fn type_name(&self) -> &'static str {
        match self {
            Self::Bool(_) => "bool",
            Self::Number(_) => "number",
            Self::Text(_) => "text",
            Self::Token(_) => "token",
        }
    }

    fn has_same_type(&self, other: &Self) -> bool {
        std::mem::discriminant(self) == std::mem::discriminant(other)
    }
}

impl Serialize for SelfUiStateValue {
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        match self {
            Self::Bool(value) => serialize_tagged(serializer, "type", "bool", "value", value),
            Self::Number(value) => serialize_tagged(serializer, "type", "number", "value", value),
            Self::Text(value) => serialize_tagged(serializer, "type", "text", "value", value),
            Self::Token(value) => serialize_tagged(serializer, "type", "token", "value", value),
        }
    }
}

/// The closed set of control properties a `$bind` descriptor may drive. There is no
/// expression language: a binding names one state key and one property, nothing else.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SelfUiBindableProperty {
    Checked,
    Selected,
    Value,
    Text,
}

impl SelfUiBindableProperty {
    pub(super) fn accepts(self, value: &SelfUiStateValue) -> bool {
        match self {
            Self::Checked => matches!(value, SelfUiStateValue::Bool(_)),
            Self::Selected => matches!(value, SelfUiStateValue::Token(_)),
            Self::Text => matches!(value, SelfUiStateValue::Text(_)),
            Self::Value => matches!(
                value,
                SelfUiStateValue::Number(_) | SelfUiStateValue::Text(_)
            ),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SelfUiBinding {
    pub state_key: SelfUiStateKey,
    pub property: SelfUiBindableProperty,
}

/// Typed `$state` snapshot. The wire shape is the map itself — `{"$state":{"<key>":…}}`
/// — so `/$state/<key>` addresses an entry with no `values` wrapper segment.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct GeneratedUiStateSnapshot {
    values: BTreeMap<SelfUiStateKey, SelfUiStateValue>,
}

impl GeneratedUiStateSnapshot {
    #[must_use]
    pub fn values(&self) -> &BTreeMap<SelfUiStateKey, SelfUiStateValue> {
        &self.values
    }

    #[must_use]
    pub fn get(&self, key: &SelfUiStateKey) -> Option<&SelfUiStateValue> {
        self.values.get(key)
    }
}

impl FromIterator<(SelfUiStateKey, SelfUiStateValue)> for GeneratedUiStateSnapshot {
    fn from_iter<I: IntoIterator<Item = (SelfUiStateKey, SelfUiStateValue)>>(iter: I) -> Self {
        Self {
            values: iter.into_iter().collect(),
        }
    }
}

impl Serialize for GeneratedUiStateSnapshot {
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        self.values.serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for GeneratedUiStateSnapshot {
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let values = BTreeMap::<SelfUiStateKey, SelfUiStateValue>::deserialize(deserializer)?;
        Ok(Self { values })
    }
}

/// JSON-Pointer patch over `/$state/`. Paths are exact and never healed.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum GeneratedUiStatePatch {
    Add {
        #[serde(serialize_with = "serialize_state_patch_path")]
        path: String,
        value: SelfUiStateValue,
    },
    Replace {
        #[serde(serialize_with = "serialize_state_patch_path")]
        path: String,
        value: SelfUiStateValue,
    },
    Remove {
        #[serde(serialize_with = "serialize_state_patch_path")]
        path: String,
    },
}

impl<'de> Deserialize<'de> for GeneratedUiStatePatch {
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        #[derive(Deserialize)]
        #[serde(rename_all = "snake_case")]
        enum Operation {
            Add,
            Replace,
            Remove,
        }

        #[derive(Deserialize)]
        #[serde(field_identifier, rename_all = "snake_case")]
        enum Field {
            Op,
            Path,
            Value,
        }

        struct StatePatchPath(String);

        impl<'de> Deserialize<'de> for StatePatchPath {
            fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
            where
                D: Deserializer<'de>,
            {
                deserialize_state_patch_path(deserializer).map(StatePatchPath)
            }
        }

        struct GeneratedUiStatePatchVisitor;

        impl<'de> de::Visitor<'de> for GeneratedUiStatePatchVisitor {
            type Value = GeneratedUiStatePatch;

            fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str("a generated-ui state patch with op, path, and value")
            }

            fn visit_map<A>(self, mut map: A) -> std::result::Result<Self::Value, A::Error>
            where
                A: de::MapAccess<'de>,
            {
                let mut op: Option<Operation> = None;
                let mut path: Option<String> = None;
                let mut value: Option<SelfUiStateValue> = None;
                while let Some(key) = map.next_key::<Field>()? {
                    match key {
                        Field::Op => {
                            if op.is_some() {
                                return Err(de::Error::duplicate_field("op"));
                            }
                            op = Some(map.next_value()?);
                        }
                        Field::Path => {
                            if path.is_some() {
                                return Err(de::Error::duplicate_field("path"));
                            }
                            path = Some(map.next_value::<StatePatchPath>()?.0);
                        }
                        Field::Value => {
                            if value.is_some() {
                                return Err(de::Error::duplicate_field("value"));
                            }
                            value = Some(map.next_value::<SelfUiStateValue>()?);
                        }
                    }
                }
                let op = op.ok_or_else(|| de::Error::missing_field("op"))?;
                let path = path.ok_or_else(|| de::Error::missing_field("path"))?;
                match op {
                    Operation::Add => {
                        let value = value.ok_or_else(|| de::Error::missing_field("value"))?;
                        Ok(GeneratedUiStatePatch::Add { path, value })
                    }
                    Operation::Replace => {
                        let value = value.ok_or_else(|| de::Error::missing_field("value"))?;
                        Ok(GeneratedUiStatePatch::Replace { path, value })
                    }
                    Operation::Remove => {
                        if value.is_some() {
                            return Err(de::Error::unknown_field("value", &["op", "path"]));
                        }
                        Ok(GeneratedUiStatePatch::Remove { path })
                    }
                }
            }
        }

        deserializer.deserialize_map(GeneratedUiStatePatchVisitor)
    }
}

/// A patch path writes the newtype `LensStatePath`, which JSON writes as the bare
/// string, so `check_wire_bounds` finds it by that name.
fn serialize_state_patch_path<S: Serializer>(path: &str, serializer: S) -> std::result::Result<S::Ok, S::Error> {
    serializer.serialize_newtype_struct(bounds::NEWTYPE_STATE_PATH, path)
}

/// Refuses a patch path longer than any pointer the key grammar admits while it is
/// decoded, so the event stops at that patch instead of reading every later one.
/// The grammar itself is still checked where the patch is applied.
fn deserialize_state_patch_path<'de, D>(deserializer: D) -> std::result::Result<String, D::Error>
where
    D: Deserializer<'de>,
{
    struct StatePatchPathVisitor;

    impl de::Visitor<'_> for StatePatchPathVisitor {
        type Value = String;

        fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
            write!(
                formatter,
                "a {GENERATED_UI_STATE_POINTER_PREFIX}<key> pointer of at most {MAX_STATE_PATCH_PATH_BYTES} bytes"
            )
        }

        fn visit_str<E>(self, path: &str) -> std::result::Result<Self::Value, E>
        where
            E: de::Error,
        {
            if path.len() > MAX_STATE_PATCH_PATH_BYTES {
                return Err(E::custom(format!(
                    "generated-ui state patch path must be at most {MAX_STATE_PATCH_PATH_BYTES} bytes"
                )));
            }
            Ok(path.to_owned())
        }
    }

    deserializer.deserialize_str(StatePatchPathVisitor)
}

impl GeneratedUiStatePatch {
    #[must_use]
    pub fn path(&self) -> &str {
        match self {
            Self::Add { path, .. } | Self::Replace { path, .. } | Self::Remove { path } => path,
        }
    }
}

/// Canonical card lifecycle. `completed`/`expired` are archive *reasons*, not phases.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize,
)]
#[serde(rename_all = "snake_case")]
pub enum GeneratedUiCardPhase {
    Generating,
    Active,
    Responded,
    Archived,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GeneratedUiArchiveReason {
    Completed,
    Expired,
    Dismissed,
    Superseded,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct GeneratedUiCardLifecycle {
    pub phase: GeneratedUiCardPhase,
    pub revision: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub archive_reason: Option<GeneratedUiArchiveReason>,
}

impl GeneratedUiCardLifecycle {
    /// The phase a completed tree emits in `card_state_update`.
    #[must_use]
    pub fn initial() -> Self {
        Self {
            phase: GeneratedUiCardPhase::Active,
            revision: 0,
            archive_reason: None,
        }
    }

    pub fn new(
        phase: GeneratedUiCardPhase,
        revision: u64,
        archive_reason: Option<GeneratedUiArchiveReason>,
    ) -> Result<Self> {
        let lifecycle = Self {
            phase,
            revision,
            archive_reason,
        };
        lifecycle.validate()?;
        Ok(lifecycle)
    }

    /// Advance the lifecycle. Phases are totally ordered, so this admits exactly the
    /// forward edges of `generating → active → responded → archived`, rejects
    /// backwards and self transitions, and makes `archived` terminal.
    pub fn transition(
        &self,
        next: GeneratedUiCardPhase,
        archive_reason: Option<GeneratedUiArchiveReason>,
    ) -> Result<Self> {
        if next <= self.phase {
            return Err(Error::InvalidConfig(format!(
                "generated-ui card lifecycle must advance: {:?} cannot become {next:?}",
                self.phase
            )));
        }
        let revision = self.revision.checked_add(1).ok_or_else(|| {
            Error::InvalidConfig("generated-ui card lifecycle revision overflowed".to_string())
        })?;
        Self::new(next, revision, archive_reason)
    }

    pub(super) fn validate(&self) -> Result<()> {
        match (self.phase, self.archive_reason) {
            (GeneratedUiCardPhase::Archived, None) => Err(Error::InvalidConfig(
                "generated-ui archived cards must carry an archive reason".to_string(),
            )),
            (phase, Some(_)) if phase != GeneratedUiCardPhase::Archived => {
                Err(Error::InvalidConfig(
                    "generated-ui archive reasons are only valid on archived cards".to_string(),
                ))
            }
            _ => Ok(()),
        }
    }
}

impl<'de> Deserialize<'de> for GeneratedUiCardLifecycle {
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase", deny_unknown_fields)]
        struct GeneratedUiCardLifecycleWire {
            phase: GeneratedUiCardPhase,
            revision: u64,
            #[serde(default)]
            archive_reason: Option<GeneratedUiArchiveReason>,
        }

        let wire = GeneratedUiCardLifecycleWire::deserialize(deserializer)?;
        Self::new(wire.phase, wire.revision, wire.archive_reason).map_err(de::Error::custom)
    }
}

/// One addressable element of a card, in either the authored tree or the lowered
/// flat render. Interactivity validation is shape-agnostic across the two.
pub struct LensElementRef<'a> {
    id: &'a LensAtomId,
    atom: &'a LensAtom,
    state_bindings: &'a [SelfUiBinding],
}

impl<'a> LensElementRef<'a> {
    pub(super) fn collect_tree(root: &'a LensNode) -> Vec<Self> {
        let mut elements = Vec::new();
        let mut stack = vec![root];
        while let Some(node) = stack.pop() {
            elements.push(Self {
                id: &node.id,
                atom: &node.atom,
                state_bindings: &node.state_bindings,
            });
            stack.extend(node.children.iter());
        }
        elements
    }

    pub fn collect_flat(nodes: &'a [GeneratedUiNode]) -> Vec<Self> {
        nodes
            .iter()
            .map(|node| Self {
                id: &node.id,
                atom: &node.atom,
                state_bindings: &node.state_bindings,
            })
            .collect()
    }
}

/// The single interactivity gate: every card, render, and reconstructed segment stream
/// proves its manifest and `$bind` descriptors against its own elements and `$state`.
pub(super) fn validate_generated_ui_interactivity(
    elements: &[LensElementRef<'_>],
    actions: &[GeneratedUiActionDeclaration],
    state: &GeneratedUiStateSnapshot,
) -> Result<()> {
    let by_id = elements
        .iter()
        .map(|element| (element.id.as_str(), element))
        .collect::<HashMap<_, _>>();

    let mut declared_actions = HashSet::with_capacity(actions.len());
    let mut declared_elements = HashSet::with_capacity(actions.len());
    for declaration in actions {
        declaration.validate()?;
        if !declared_actions.insert(declaration.action_id.as_str()) {
            return Err(Error::InvalidConfig(
                "generated-ui action ids must be declared exactly once".to_string(),
            ));
        }
        if !declared_elements.insert(declaration.element_id.as_str()) {
            return Err(Error::InvalidConfig(
                "generated-ui elements must declare at most one action".to_string(),
            ));
        }
        let element = by_id.get(declaration.element_id.as_str()).ok_or_else(|| {
            Error::InvalidConfig(
                "generated-ui action declarations must reference a declared element".to_string(),
            )
        })?;
        // A `self.ui` control, a quick filter and an app component each carry their
        // own action; the manifest may only declare that same action for them.
        let Some(action) = element.atom.action() else {
            return Err(Error::InvalidConfig(
                "generated-ui action declarations must reference an element that carries an action"
                    .to_string(),
            ));
        };
        if action != &declaration.action {
            return Err(Error::InvalidConfig(
                "generated-ui element action must match its manifest declaration".to_string(),
            ));
        }
    }

    // A result set declares no action of its own; its action bar is an eligibility
    // allowlist over the manifest above. Membership is proved here so an undeclared,
    // local, or model-round-trip id can never reach a rendered action bar, and so one
    // id cannot be allowlisted by two different result sets in the same card.
    let mut allowlisted = HashSet::new();
    let declared = GeneratedUiResultSetAtom::declared_actions(actions);
    for element in elements {
        let Some(result_set) = element.atom.result_set_payload() else {
            continue;
        };
        result_set.validate_against_declared_actions(&declared)?;
        for action_id in &result_set.action_bar {
            if !allowlisted.insert(action_id.as_str()) {
                return Err(Error::InvalidConfig(
                    "generated-ui result set action ids must be allowlisted by at most one atom"
                        .to_string(),
                ));
            }
        }
    }

    validate_generated_ui_state_bindings(elements, state)
}

/// Prove every `$bind` descriptor and every text interpolation against a `$state`
/// snapshot. This runs at card assembly *and* after every accepted patch, so the
/// domain a control declares for itself is the same domain a client patch has to
/// land inside, and a patch can never remove the key a text block reads.
pub fn validate_generated_ui_state_bindings(
    elements: &[LensElementRef<'_>],
    state: &GeneratedUiStateSnapshot,
) -> Result<()> {
    for element in elements {
        validate_generated_ui_text_interpolation(element.atom, state)?;
        if element.state_bindings.is_empty() {
            continue;
        }
        let LensAtom::SelfUi(control) = element.atom else {
            return Err(Error::InvalidConfig(
                "generated-ui $bind descriptors are only valid on self.ui controls".to_string(),
            ));
        };
        let mut bound_properties = HashSet::with_capacity(element.state_bindings.len());
        for binding in element.state_bindings {
            if !bound_properties.insert(binding.property) {
                return Err(Error::InvalidConfig(
                    "generated-ui $bind must bind each control property at most once".to_string(),
                ));
            }
            let value = state.get(&binding.state_key).ok_or_else(|| {
                Error::InvalidConfig(
                    "generated-ui $bind must reference a declared $state key".to_string(),
                )
            })?;
            if !binding.property.accepts(value) {
                return Err(Error::InvalidConfig(format!(
                    "generated-ui $bind property {:?} does not accept a {} value",
                    binding.property,
                    value.type_name()
                )));
            }
            control.accepts_bound_value(binding.property, value)?;
        }
    }

    // An app component's prop expressions read `$state` too: each key they read
    // stays declared and present, so a patch cannot remove it.
    for element in elements {
        if let LensAtom::Component(component) = element.atom {
            super::genui_expr::check_prop_expressions(&component.props, state)?;
        }
    }

    Ok(())
}

/// In a generated card, a text block's one escaped interpolation reads `$state`: its
/// key names a declared `$state` key, and the client draws that value as escaped text
/// (or the span's fallback where it draws no state). Only a text, number or token
/// value has one text form, so a bool is refused. The engine's instrument renderer
/// keeps reading the same span's key as a host-bound backing handle; it draws atom
/// streams, which carry no `$state`.
fn validate_generated_ui_text_interpolation(
    atom: &LensAtom,
    state: &GeneratedUiStateSnapshot,
) -> Result<()> {
    let LensAtom::TextBlock(text) = atom else {
        return Ok(());
    };
    for span in &text.spans {
        let LensTextSpan::Interpolation { key, .. } = span else {
            continue;
        };
        let key = SelfUiStateKey::new(key.as_str())?;
        let value = state.get(&key).ok_or_else(|| {
            Error::InvalidConfig(
                "generated-ui interpolation must read a declared $state key".to_string(),
            )
        })?;
        if matches!(value, SelfUiStateValue::Bool(_)) {
            return Err(Error::InvalidConfig(
                "generated-ui interpolation must not read a bool $state value".to_string(),
            ));
        }
    }
    Ok(())
}

/// Resolve `/$state/<key>` to its key. Exact match only — no healing, no nesting, and
/// no `/values/` segment can survive because state keys are lens tokens.
fn generated_ui_state_patch_key(path: &str) -> Result<SelfUiStateKey> {
    let key = path
        .strip_prefix(GENERATED_UI_STATE_POINTER_PREFIX)
        .ok_or_else(|| {
            Error::InvalidConfig(format!(
                "generated-ui state patch path must be an exact {GENERATED_UI_STATE_POINTER_PREFIX}<key> pointer"
            ))
        })?;
    SelfUiStateKey::new(key)
}

/// Apply a client patch to the current snapshot under the card's declared schema.
/// The declared snapshot is the closed key space *and* the type schema: undeclared
/// keys and type changes are rejected before any trigger is returned.
pub fn apply_generated_ui_state_patch(
    schema: &GeneratedUiStateSnapshot,
    current: &GeneratedUiStateSnapshot,
    patch: &[GeneratedUiStatePatch],
) -> Result<GeneratedUiStateSnapshot> {
    for (key, value) in current.values() {
        let declared = schema.get(key).ok_or_else(|| {
            Error::InvalidConfig(
                "generated-ui card state must not contain undeclared $state keys".to_string(),
            )
        })?;
        if !declared.has_same_type(value) {
            return Err(Error::InvalidConfig(
                "generated-ui card state must not change a declared $state type".to_string(),
            ));
        }
    }

    let mut next = current.clone();
    for op in patch {
        let key = generated_ui_state_patch_key(op.path())?;
        let declared = schema.get(&key).ok_or_else(|| {
            Error::InvalidConfig(
                "generated-ui state patch must address a declared $state key".to_string(),
            )
        })?;
        if !matches!(op, GeneratedUiStatePatch::Add { .. }) && !next.values.contains_key(&key) {
            return Err(Error::InvalidConfig(
                "generated-ui state patch must address a present $state key".to_string(),
            ));
        }
        match op {
            GeneratedUiStatePatch::Add { value, .. }
            | GeneratedUiStatePatch::Replace { value, .. } => {
                if !declared.has_same_type(value) {
                    return Err(Error::InvalidConfig(format!(
                        "generated-ui state patch must not change {} to {}",
                        declared.type_name(),
                        value.type_name()
                    )));
                }
                next.values.insert(key, value.clone());
            }
            GeneratedUiStatePatch::Remove { .. } => {
                next.values.remove(&key);
            }
        }
    }

    Ok(next)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    fn number(value: f64) -> SelfUiStateValue {
        SelfUiStateValue::Number(FiniteF64::new(value).unwrap())
    }

    fn state(entries: Vec<(&str, SelfUiStateValue)>) -> GeneratedUiStateSnapshot {
        entries.into_iter().map(|(key, value)| (SelfUiStateKey::new(key).unwrap(), value)).collect()
    }

    /// A text block whose one interpolation reads `$state[key]` (the old foot-count card of
    /// crates/oneiron-lens-wire/tests/genui_interpolation_state_key.rs, as a node).
    fn foot_count(key: &str) -> LensNode {
        serde_json::from_value(json!({
            "id": "foot",
            "atom": { "kind": "text_block", "props": { "spans": [
                { "type": "interpolation", "value": { "key": key, "fallback": "12" } },
            ] } },
            "fallbackText": "12 picked",
        }))
        .unwrap()
    }

    fn bindings_hold(node: &LensNode, state: &GeneratedUiStateSnapshot) -> Result<()> {
        validate_generated_ui_state_bindings(&LensElementRef::collect_tree(node), state)
    }

    #[test]
    fn interpolation_reads_a_declared_text_number_or_token_key_only() {
        let node = foot_count("picked");
        assert_eq!(bindings_hold(&node, &state(vec![("picked", number(12.0))])), Ok(()));
        assert_eq!(
            bindings_hold(&node, &state(vec![("picked", SelfUiStateValue::Text(LensText::new("twelve").unwrap()))])),
            Ok(())
        );
        let token: SelfUiStateValue = serde_json::from_value(json!({ "type": "token", "value": "reading-b" })).unwrap();
        assert_eq!(bindings_hold(&node, &state(vec![("picked", token)])), Ok(()));
        for undeclared in [GeneratedUiStateSnapshot::default(), state(vec![("total", number(14.0))])] {
            assert_eq!(
                bindings_hold(&node, &undeclared),
                Err(Error::InvalidConfig("generated-ui interpolation must read a declared $state key".into()))
            );
        }
        assert_eq!(
            bindings_hold(&node, &state(vec![("picked", SelfUiStateValue::Bool(true))])),
            Err(Error::InvalidConfig("generated-ui interpolation must not read a bool $state value".into()))
        );
    }

    #[test]
    fn a_patch_that_moves_the_count_is_accepted_and_one_that_removes_the_read_key_is_refused() {
        let node = foot_count("picked");
        let declared = state(vec![("picked", number(12.0))]);
        let replace = [GeneratedUiStatePatch::Replace { path: "/$state/picked".into(), value: number(13.0) }];
        let next = apply_generated_ui_state_patch(&declared, &declared, &replace).unwrap();
        assert_eq!(bindings_hold(&node, &next), Ok(()));
        assert_eq!(next.get(&SelfUiStateKey::new("picked").unwrap()), Some(&number(13.0)));

        let remove = [GeneratedUiStatePatch::Remove { path: "/$state/picked".into() }];
        let next = apply_generated_ui_state_patch(&declared, &declared, &remove).expect("the patch rules alone admit a remove");
        assert!(bindings_hold(&node, &next).is_err());
    }

    #[test]
    fn a_patch_stays_inside_the_declared_keys_and_types() {
        let declared = state(vec![("picked", number(12.0))]);
        let refuse = |patch: GeneratedUiStatePatch, current: &GeneratedUiStateSnapshot| {
            apply_generated_ui_state_patch(&declared, current, &[patch]).unwrap_err().to_string()
        };
        assert_eq!(
            refuse(GeneratedUiStatePatch::Add { path: "/$state/other".into(), value: number(1.0) }, &declared),
            "generated-ui state patch must address a declared $state key"
        );
        assert_eq!(
            refuse(GeneratedUiStatePatch::Replace { path: "/$state/picked".into(), value: SelfUiStateValue::Bool(true) }, &declared),
            "generated-ui state patch must not change number to bool"
        );
        assert_eq!(
            refuse(GeneratedUiStatePatch::Replace { path: "/$state/picked".into(), value: number(1.0) }, &GeneratedUiStateSnapshot::default()),
            "generated-ui state patch must address a present $state key"
        );
        assert_eq!(
            refuse(GeneratedUiStatePatch::Replace { path: "/values/picked".into(), value: number(1.0) }, &declared),
            "generated-ui state patch path must be an exact /$state/<key> pointer"
        );
        assert_eq!(
            refuse(GeneratedUiStatePatch::Remove { path: "/$state/picked".into() }, &state(vec![("extra", number(1.0))])),
            "generated-ui card state must not contain undeclared $state keys"
        );
        assert_eq!(
            refuse(GeneratedUiStatePatch::Remove { path: "/$state/picked".into() }, &state(vec![("picked", SelfUiStateValue::Bool(false))])),
            "generated-ui card state must not change a declared $state type"
        );
        // Added when absent.
        assert!(apply_generated_ui_state_patch(&declared, &GeneratedUiStateSnapshot::default(), &[GeneratedUiStatePatch::Add { path: "/$state/picked".into(), value: number(2.0) }]).is_ok());
    }

    #[test]
    fn a_patch_path_writes_its_bare_string_and_a_long_one_is_refused_at_decode() {
        let patch = GeneratedUiStatePatch::Replace { path: "/$state/picked".into(), value: number(13.0) };
        let wire = serde_json::to_value(&patch).unwrap();
        assert_eq!(wire, json!({ "op": "replace", "path": "/$state/picked", "value": { "type": "number", "value": 13.0 } }));
        assert_eq!(serde_json::from_value::<GeneratedUiStatePatch>(wire).unwrap(), patch);

        let long = format!("/$state/{}", "a".repeat(MAX_STATE_PATCH_PATH_BYTES));
        let refused = serde_json::from_value::<GeneratedUiStatePatch>(json!({ "op": "remove", "path": long }));
        assert!(refused.unwrap_err().to_string().contains(&format!(
            "generated-ui state patch path must be at most {MAX_STATE_PATCH_PATH_BYTES} bytes"
        )));
        let with_value: Value = json!({ "op": "remove", "path": "/$state/picked", "value": 1 });
        assert!(serde_json::from_value::<GeneratedUiStatePatch>(with_value).is_err());
    }

    #[test]
    fn a_snapshot_round_trips_its_typed_values() {
        let snapshot = state(vec![("picked", number(12.0)), ("on", SelfUiStateValue::Bool(true))]);
        let wire = serde_json::to_value(&snapshot).unwrap();
        assert_eq!(wire["picked"], json!({ "type": "number", "value": 12.0 }));
        assert_eq!(serde_json::from_value::<GeneratedUiStateSnapshot>(wire).unwrap(), snapshot);
    }
}
