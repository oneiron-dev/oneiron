// PORTED FROM crates/oneiron-lens-wire/src/lens/generated_ui/genui_app_catalog.rs @ fc850abbb26
//! Component catalogs an app declares (FIX 9891, 9893): the catalog name,
//! its semver `catalogVersion`, the descriptor that names its component
//! schemas, and the component atom a tree names from it.
//!
//! The engine negotiates the component set an app declares and never defines
//! it. A component is data: its props are plain JSON that must
//! meet the schema its app declared, the one action it may carry is the
//! engine's typed action, and every backing read and action on its card stays
//! under engine mediation. The built-in lens atom kit is one supplied
//! descriptor ([`GeneratedUiCatalogDescriptor::lens_atom_kit`]), not the only
//! legal catalog.

use std::collections::HashMap;
use std::fmt;
use std::sync::{Arc, LazyLock, RwLock};

use core_pack_api::rows::store::BlobHash;
use serde::{Deserialize, Deserializer, Serialize, Serializer, de};

use super::genui_expr::validate_prop_expressions;
use crate::wire::atom::LensText;
use crate::wire::bounds::{NEWTYPE_PROPS, NEWTYPE_TOKEN, WireBounds};
use crate::wire::self_ui::SelfUiAction;
use crate::wire::wire_ids::{GeneratedUiCatalogName, GeneratedUiComponentName};
use crate::{Error, Result};

/// The wire name of the built-in lens atom kit.
const LENS_ATOM_KIT_CATALOG: &str = "lens_atom_kit";

/// The semver of the built-in kit's component set (FIX 9893). It is held apart from the u16 kit stamp
/// [`LENS_ATOM_KIT_VERSION`](crate::wire::LENS_ATOM_KIT_VERSION), which says
/// when a lens body is regenerated, and is never derived from it.
pub const LENS_ATOM_KIT_CATALOG_VERSION: &str = "3.0.0";

/// The catalog a card is authored for, a surface draws and a render targets:
/// the engine's built-in lens atom kit, or a catalog an app declared by name.
/// On the wire it is one string: `"lens_atom_kit"` or the app catalog's name.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum GeneratedUiCatalog {
    LensAtomKit,
    App(GeneratedUiCatalogName),
}

impl GeneratedUiCatalog {
    #[must_use]
    pub fn as_str(&self) -> &str {
        match self {
            Self::LensAtomKit => LENS_ATOM_KIT_CATALOG,
            Self::App(name) => name.as_str(),
        }
    }

    pub fn parse(value: &str) -> Result<Self> {
        if value == LENS_ATOM_KIT_CATALOG {
            return Ok(Self::LensAtomKit);
        }
        GeneratedUiCatalogName::new(value).map(Self::App)
    }
}

impl Serialize for GeneratedUiCatalog {
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        match self {
            Self::LensAtomKit => serializer.serialize_str(LENS_ATOM_KIT_CATALOG),
            Self::App(name) => name.serialize(serializer),
        }
    }
}

impl<'de> Deserialize<'de> for GeneratedUiCatalog {
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let value = String::deserialize(deserializer)?;
        Self::parse(&value).map_err(de::Error::custom)
    }
}

/// A component set's semver (`MAJOR.MINOR.PATCH`, with an optional
/// `-prerelease` and `+build`), the `catalogVersion` a card names. It is
/// carried as the app declared it and gates nothing on the built-in kit.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct GeneratedUiCatalogVersion(String);

impl GeneratedUiCatalogVersion {
    pub fn new(value: impl Into<String>) -> Result<Self> {
        let value = value.into();
        validate_semver(&value)?;
        Ok(Self(value))
    }

    /// The built-in kit's component-set version, [`LENS_ATOM_KIT_CATALOG_VERSION`].
    #[must_use]
    pub fn lens_atom_kit() -> Self {
        Self(LENS_ATOM_KIT_CATALOG_VERSION.to_owned())
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl Default for GeneratedUiCatalogVersion {
    fn default() -> Self {
        Self::lens_atom_kit()
    }
}

impl fmt::Display for GeneratedUiCatalogVersion {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl Serialize for GeneratedUiCatalogVersion {
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        // A token: the Settings' token bound is held on it after the decode.
        serializer.serialize_newtype_struct(NEWTYPE_TOKEN, &self.0)
    }
}

impl<'de> Deserialize<'de> for GeneratedUiCatalogVersion {
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let value = String::deserialize(deserializer)?;
        Self::new(value).map_err(de::Error::custom)
    }
}

/// The semver a decoded envelope carries for `catalog`: the one it names, else
/// the built-in kit's own. An app catalog always names its semver.
pub(super) fn catalog_version_or_kit(
    catalog: &GeneratedUiCatalog,
    version: Option<GeneratedUiCatalogVersion>,
) -> Result<GeneratedUiCatalogVersion> {
    match (version, catalog) {
        (Some(version), _) => Ok(version),
        (None, GeneratedUiCatalog::LensAtomKit) => Ok(GeneratedUiCatalogVersion::lens_atom_kit()),
        (None, GeneratedUiCatalog::App(_)) => Err(Error::InvalidConfig(
            "a generated-ui app catalog must declare its catalogVersion".to_string(),
        )),
    }
}

/// Semver 2.0.0 grammar: three numeric core parts without leading zeros, then
/// dot-separated pre-release and build identifiers of ASCII alnum and `-`.
fn validate_semver(value: &str) -> Result<()> {
    let invalid = || {
        Error::InvalidConfig(format!(
            "generated-ui catalogVersion {value:?} must be a semver MAJOR.MINOR.PATCH"
        ))
    };
    let (rest, build) = match value.split_once('+') {
        Some((rest, build)) => (rest, Some(build)),
        None => (value, None),
    };
    let (core, pre) = match rest.split_once('-') {
        Some((core, pre)) => (core, Some(pre)),
        None => (rest, None),
    };
    let numeric = |part: &str| {
        !part.is_empty()
            && part.bytes().all(|byte| byte.is_ascii_digit())
            && (part == "0" || !part.starts_with('0'))
    };
    let identifier = |part: &str| {
        !part.is_empty()
            && part
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
    };
    let parts = core.split('.').collect::<Vec<_>>();
    if parts.len() != 3 || !parts.iter().all(|part| numeric(part)) {
        return Err(invalid());
    }
    if let Some(pre) = pre
        && !pre.split('.').all(|part| {
            identifier(part) && (!part.bytes().all(|byte| byte.is_ascii_digit()) || numeric(part))
        })
    {
        return Err(invalid());
    }
    if let Some(build) = build
        && !build.split('.').all(identifier)
    {
        return Err(invalid());
    }
    Ok(())
}

/// One component an app's catalog declares: its name and the JSON Schema
/// (Draft 2020-12) its props meet. `true` or `{}` admits any props.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct GeneratedUiComponentSchema {
    pub name: GeneratedUiComponentName,
    #[serde(default = "admit_any_props")]
    pub schema: serde_json::Value,
}

fn admit_any_props() -> serde_json::Value {
    serde_json::Value::Object(serde_json::Map::new())
}

/// The props under their newtype name, so the Settings' expression depth is held on them after the decode; JSON
/// writes them as the bare object.
fn serialize_props<S: Serializer>(
    props: &serde_json::Value,
    serializer: S,
) -> std::result::Result<S::Ok, S::Error> {
    serializer.serialize_newtype_struct(NEWTYPE_PROPS, props)
}

const VALIDATOR_CACHE_CAP: usize = 256;

static VALIDATOR_CACHE: LazyLock<RwLock<HashMap<BlobHash, Option<Arc<jsonschema::Validator>>>>> =
    LazyLock::new(|| RwLock::new(HashMap::new()));

impl GeneratedUiComponentSchema {
    /// Whether `props` meets this declaration's schema. A schema that does not
    /// compile admits nothing, so its component lowers to text.
    /// Compiled Draft 2020-12 validators are cached by schema content hash.
    pub(super) fn admits(&self, props: &serde_json::Value) -> bool {
        match &self.schema {
            serde_json::Value::Object(map) if map.is_empty() => return true,
            serde_json::Value::Bool(allowed) => return *allowed,
            _ => {}
        }
        let Ok(bytes) = serde_json::to_vec(&self.schema) else {
            return false;
        };
        let key = BlobHash::of(&bytes);
        if let Ok(guard) = VALIDATOR_CACHE.read()
            && let Some(cached) = guard.get(&key)
        {
            return cached
                .as_ref()
                .is_some_and(|validator| validator.is_valid(props));
        }
        let compiled = jsonschema::draft202012::new(&self.schema)
            .ok()
            .map(Arc::new);
        let valid = compiled
            .as_ref()
            .is_some_and(|validator| validator.is_valid(props));
        if let Ok(mut guard) = VALIDATOR_CACHE.write() {
            if guard.len() >= VALIDATOR_CACHE_CAP && !guard.contains_key(&key) {
                guard.clear();
            }
            guard.insert(key, compiled);
        }
        valid
    }
}

/// A component catalog as its app declares it (FIX 9891): its name, its semver and its named component schemas. A
/// surface profile names the same three fields inline.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct GeneratedUiCatalogDescriptor {
    pub catalog: GeneratedUiCatalog,
    pub catalog_version: GeneratedUiCatalogVersion,
    /// Component data is negotiated independently of the closed primitive inventory.
    #[serde(default)]
    pub components: Vec<GeneratedUiComponentSchema>,
}

impl From<&crate::forms::ThemeComponents> for super::ComponentBindings {
    fn from(slots: &crate::forms::ThemeComponents) -> Self {
        let mut components = slots.extra.clone();
        for (slot, pack) in [
            ("chart", &slots.chart),
            ("card", &slots.card),
            ("divider", &slots.divider),
            ("empty_state", &slots.empty_state),
        ] {
            if let Some(pack) = pack {
                components.insert(slot.into(), pack.clone());
            }
        }
        Self {
            component_pack: slots.component_pack.clone(),
            components,
        }
    }
}

impl super::GeneratedUiSurfaceCapabilities {
    /// Replace, never merge, client-supplied bindings with the resolved slot.
    pub fn apply_theme(&mut self, theme: &crate::forms::ThemeProjection) {
        self.theme = Some((&theme.components).into());
    }
}

impl GeneratedUiCatalogDescriptor {
    /// The built-in lens atom kit at [`LENS_ATOM_KIT_CATALOG_VERSION`].
    #[must_use]
    pub fn lens_atom_kit() -> Self {
        Self {
            catalog: GeneratedUiCatalog::LensAtomKit,
            catalog_version: GeneratedUiCatalogVersion::lens_atom_kit(),
            components: STOCK.clone(),
        }
    }
}

/// A node drawn by a component the app declared (FIX 9891): the app catalog
/// and component it names, its props as plain JSON data, and at most one action
/// such as a foot's "show 10 more". It is kept on a
/// surface that declares that catalog and component and whose schema the props
/// meet; on any other surface it lowers to its node's `fallbackText`, and the
/// declaration of its action leaves the render with it. It grants no read, and
/// its action grants no authority: the action is the engine's typed
/// [`SelfUiAction`], beside the props and outside the app's schema, and like a
/// `self.ui` control's it sends only when the card's engine-authored manifest
/// declares that same action for this element.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct GeneratedUiComponentAtom {
    pub catalog: GeneratedUiCatalogName,
    pub name: GeneratedUiComponentName,
    /// Plain JSON in which any value may be an expression of the closed tier
    /// of expressions: `{"$state": "/<key>"}`, a `$computed` call, a `$cond`
    /// over the closed predicate algebra or a `$template`. Only a surface that
    /// declares [`GeneratedUiExpressionProfile`](super::GeneratedUiExpressionProfile)
    /// keeps a component whose props hold one, and it resolves each against the
    /// card's `$state`, so the component sees plain values only.
    #[serde(default = "admit_any_props", serialize_with = "serialize_props")]
    pub props: serde_json::Value,
    /// Custom inputs bind by schema property name. The ordinary node-level
    /// SelfUiBinding stays a closed vocabulary for built-in controls.
    #[serde(
        rename = "$bind",
        default,
        skip_serializing_if = "std::collections::BTreeMap::is_empty"
    )]
    pub bindings: std::collections::BTreeMap<String, crate::wire::wire_ids::SelfUiStateKey>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub action: Option<SelfUiAction>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub execution: Option<super::ExecutionRequest>,
}

impl GeneratedUiComponentAtom {
    pub(in crate::wire) fn validate(&self) -> Result<()> {
        validate_prop_expressions(&self.props, WireBounds::CEILING.prop_expression_depth)?;
        for property in self.bindings.keys() {
            crate::wire::validate::validate_lens_token("component input", property)?;
            if self.props.get(property).is_some() {
                return Err(Error::InvalidConfig(
                    "component $bind conflicts with a literal input".into(),
                ));
            }
        }
        if !self.props.is_object() {
            return Err(Error::InvalidConfig(
                "generated-ui component props must be a JSON object".to_string(),
            ));
        }
        if self.catalog.as_str() == LENS_ATOM_KIT_CATALOG
            && matches!(self.name.as_str(), "Drawing" | "Motion")
        {
            // Geometry is typed data, never a deferred expression that could
            // evade accounting until after the segment became visible.
            let _: super::Drawing = serde::Deserialize::deserialize(&self.props["drawing"])
                .map_err(|e| Error::InvalidConfig(format!("invalid drawing data: {e}")))?;
        }
        if let Some(action) = &self.action {
            action.validate()?;
        }
        Ok(())
    }

    #[must_use]
    pub(in crate::wire) fn fallback_text(&self) -> LensText {
        LensText::new(self.name.as_str()).expect("LensText accepts any string")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn catalog_version_holds_semver_grammar_at_any_length() {
        let long = format!("1.2.3-{}", "a".repeat(4 * 1024));
        for good in [
            "0.0.0",
            "1.2.3",
            "1.0.0-alpha.1+build.5",
            "3.0.0-rc-1",
            "1.2.3+001",
            long.as_str(),
        ] {
            assert!(GeneratedUiCatalogVersion::new(good).is_ok(), "{good}");
        }
        for bad in [
            "01.2.3",
            "1.2",
            "1.2.3.4",
            "1.2.3-01",
            "1.2.3-",
            "1.2.3+",
            "1.2.3-a..b",
            "v1.2.3",
        ] {
            let error = GeneratedUiCatalogVersion::new(bad).unwrap_err();
            assert!(error.to_string().contains("must be a semver MAJOR.MINOR.PATCH"), "{bad}");
        }
    }

    #[test]
    fn built_in_kit_names_its_own_version_and_writes_bare_strings() {
        assert_eq!(GeneratedUiCatalog::parse("lens_atom_kit").unwrap(), GeneratedUiCatalog::LensAtomKit);
        let version =
            catalog_version_or_kit(&GeneratedUiCatalog::LensAtomKit, None).unwrap();
        assert_eq!(version.as_str(), LENS_ATOM_KIT_CATALOG_VERSION);
        assert_eq!(serde_json::to_value(&version).unwrap(), json!("3.0.0"));
        let stock = GeneratedUiCatalogDescriptor::lens_atom_kit();
        let names: Vec<_> = stock.components.iter().map(|c| c.name.as_str()).collect();
        assert_eq!(names, ["Chart", "Drawing", "Motion", "architecture_diagram"]);
        assert_eq!(
            serde_json::to_value(GeneratedUiCatalogDescriptor::lens_atom_kit()).unwrap(),
            json!({"catalog": "lens_atom_kit", "catalogVersion": "3.0.0", "components": stock_components()})
        );
    }

    #[test]
    fn architecture_diagram_stock_schema_accepts_valid_and_rejects_invalid() {
        use crate::wire::atom::{LensAtom, LensNode};
        use crate::wire::generated_ui::{GeneratedUiCard, GeneratedUiSurfaceCapabilities};
        use crate::wire::wire_ids::{LensAtomId, LensRenderId};

        let surface = GeneratedUiSurfaceCapabilities::all_atom_kit();
        let state = Default::default();
        let component: GeneratedUiComponentAtom = serde_json::from_value(json!({
            "catalog": "lens_atom_kit", "name": "architecture_diagram",
            "props": {
                "title": "Request path", "subtitle": "界".repeat(160), "layout": "grid",
                "groups": [{
                    "id": "n0", "label": "Front end", "subtitle": "Public",
                    "tone": "accent", "column": 23, "row": 0
                }],
                "nodes": [
                    {"id": "n0", "groupId": "n0", "label": "API", "sublabel": "Gateway",
                     "badge": "Live", "metric": "5 ms", "tone": "good", "detail": "界".repeat(1024)},
                    {"id": "n1", "label": "Store"}
                ],
                "edges": [
                    {"from": "n0", "to": "n1", "label": "Read", "style": "solid"},
                    {"from": "n0", "to": "n1", "label": "Write", "style": "dashed"},
                    {"from": "n1", "to": "n1", "label": "Retry"}
                ]
            }
        }))
        .unwrap();
        assert!(surface.supports_atom(&LensAtom::Component(component.clone()), &state));
        assert_eq!(
            surface.component_inputs(&component, &state).as_ref(),
            Some(&component.props)
        );

        let group = &component.props["groups"][0];
        let nodes = &component.props["nodes"];
        let items = |count| {
            (0..count)
                .map(|i| json!({"id": format!("n{i}"), "label": "Service"}))
                .collect::<Vec<_>>()
        };
        for (path, bad) in [
            ("/groups", json!([group, group])),
            ("/nodes", json!([nodes[0], nodes[1], nodes[0]])),
            ("/nodes/0/groupId", json!("n1")),
            ("/edges/0/from", json!("missing")),
            ("/edges/0/to", json!("missing")),
            (
                "/nodes/1",
                json!({"id": "n1", "label": "Store", "extra": true}),
            ),
            ("/nodes/1/label", json!(" \t")),
            ("/edges/0/label", json!("界".repeat(161))),
            ("/nodes/0/detail", json!("")),
            ("/nodes/0/detail", json!("界".repeat(1025))),
            ("/groups", json!(items(25))),
            ("/nodes", json!([])),
            ("/nodes", json!(items(65))),
            (
                "/edges",
                json!(vec![json!({"from": "n0", "to": "n1"}); 129]),
            ),
            ("/layout", json!("circle")),
            ("/groups/0/tone", json!("blue")),
            ("/nodes/0/tone", json!("blue")),
            ("/edges/0/style", json!("dotted")),
        ] {
            let mut invalid = component.clone();
            *invalid.props.pointer_mut(path).unwrap() = bad;
            let atom = LensAtom::Component(invalid);
            assert!(!surface.supports_atom(&atom, &state), "{path}");
            let root = LensNode::with_fallback_text(
                LensAtomId::new("diagram").unwrap(),
                atom,
                LensText::new("API to store").unwrap(),
            );
            let card = GeneratedUiCard::card(LensRenderId::new("flow").unwrap(), root).unwrap();
            let render = card.render_for_surface(&surface).unwrap();
            let fallback = &render.nodes[0].atom;
            assert!(matches!(fallback, LensAtom::TextBlock(_)), "{path}");
            assert_eq!(
                fallback.default_fallback_text().as_str(),
                "API to store",
                "{path}"
            );
        }
    }

    #[test]
    fn surface_app_catalog_name_checked_against_token_max() {
        use crate::wire::bounds::check_wire_bounds;
        use crate::wire::generated_ui::GeneratedUiSurfaceCapabilities;

        let catalog_name = "app_catalog_over_limit";
        let surface: GeneratedUiSurfaceCapabilities = serde_json::from_value(json!({
            "catalog": catalog_name,
            "catalogVersion": "1.0.0",
        }))
        .expect("app surface capabilities");

        assert_eq!(
            serde_json::to_value(&surface.catalog).unwrap(),
            json!(catalog_name)
        );
        assert_eq!(
            serde_json::to_value(GeneratedUiCatalog::LensAtomKit).unwrap(),
            json!("lens_atom_kit")
        );

        let too_tight = WireBounds {
            token_max: catalog_name.len() - 1,
            ..WireBounds::TODAY
        };
        let err = check_wire_bounds(&surface, &too_tight)
            .expect_err("app catalog name past token_max must be refused");
        assert!(err.to_string().contains("lens.token_max"), "{err}");

        let exact = WireBounds {
            token_max: catalog_name.len(),
            ..WireBounds::TODAY
        };
        check_wire_bounds(&surface, &exact).expect("app catalog name at token_max passes");

        let built_in_bounds = WireBounds {
            token_max: LENS_ATOM_KIT_CATALOG_VERSION.len(),
            ..WireBounds::TODAY
        };
        check_wire_bounds(&GeneratedUiSurfaceCapabilities::text_only(), &built_in_bounds)
            .expect("built-in kit catalog passes");
    }
}

pub(super) static STOCK: LazyLock<Vec<GeneratedUiComponentSchema>> =
    LazyLock::new(stock_components);

static STOCK_VALIDATORS: LazyLock<Vec<Option<Arc<jsonschema::Validator>>>> = LazyLock::new(|| {
    STOCK
        .iter()
        .map(|declared| {
            jsonschema::draft202012::new(&declared.schema)
                .ok()
                .map(Arc::new)
        })
        .collect()
});

pub(super) fn stock_admits(index: usize, props: &serde_json::Value) -> bool {
    STOCK_VALIDATORS
        .get(index)
        .and_then(Option::as_ref)
        .is_some_and(|validator| validator.is_valid(props))
}

fn stock_components() -> Vec<GeneratedUiComponentSchema> {
    use serde_json::json;
    let color = json!({"type":"string", "pattern":"^(token:[a-zA-Z0-9_.-]+|#[0-9a-fA-F]{6})$"});
    let dimension = json!({"type":"number", "exclusiveMinimum":0});
    let mut result = Vec::new();
    for (name, slot, payload, data) in [
        (
            "Chart",
            "chart",
            "values",
            json!({"type":"array","items":{"type":"number"},"minItems":1}),
        ),
        (
            "Drawing",
            "drawing",
            "drawing",
            json!({"type":"object","required":["nodes","label"]}),
        ),
        (
            "Motion",
            "motion",
            "drawing",
            json!({"type":"object","required":["nodes","motion","label"]}),
        ),
    ] {
        let schema = json!({
            "type":"object", "additionalProperties":false, "component_slot":slot,
            "required":["label","width","height","color",payload],
            "properties":{
                "label":{"type":"string","pattern":"[^\\s]"}, "width":dimension, "height":dimension,
                "color":color, (payload):data,
            }
        });
        result.push(GeneratedUiComponentSchema {
            name: GeneratedUiComponentName::new(name).unwrap(),
            schema,
        });
    }
    result.push(GeneratedUiComponentSchema {
        name: GeneratedUiComponentName::new("architecture_diagram").unwrap(),
        schema: architecture_diagram_schema(),
    });
    result
}

fn architecture_diagram_schema() -> serde_json::Value {
    use super::genui_drawing::{
        DIAGRAM_DETAIL_MAX, DIAGRAM_EDGES_MAX, DIAGRAM_GROUPS_MAX, DIAGRAM_LABEL_MAX,
        DIAGRAM_NODES_MAX,
    };
    use serde_json::json;

    let token = json!({"type": "string", "pattern": "^[A-Za-z0-9._-]{1,128}$"});
    let diagram_label = json!({
        "type": "string", "minLength": 1, "maxLength": DIAGRAM_LABEL_MAX, "pattern": r"\S"
    });
    let diagram_detail = json!({"type": "string", "minLength": 1, "maxLength": DIAGRAM_DETAIL_MAX});
    let diagram_tone = json!({
        "type": "string", "enum": ["neutral", "good", "warn", "bad", "accent"]
    });
    let diagram_grid_index = json!({"type": "integer", "minimum": 0, "maximum": 23});
    json!({
        "type": "object", "additionalProperties": false,
        "component_slot": "architecture_diagram",
        "required": ["title", "groups", "nodes", "edges"],
        "properties": {
            "title": diagram_label, "subtitle": diagram_label,
            "layout": {
                "type": "string",
                "enum": ["left-to-right", "top-to-bottom", "split-compare", "grid"]
            },
            "groups": {
                "type": "array", "maxItems": DIAGRAM_GROUPS_MAX,
                "items": {
                    "type": "object", "additionalProperties": false, "required": ["id", "label"],
                    "properties": {
                        "id": token, "label": diagram_label, "subtitle": diagram_label,
                        "tone": diagram_tone,
                        "column": diagram_grid_index, "row": diagram_grid_index
                    }
                }
            },
            "nodes": {
                "type": "array", "minItems": 1, "maxItems": DIAGRAM_NODES_MAX,
                "items": {
                    "type": "object", "additionalProperties": false, "required": ["id", "label"],
                    "properties": {
                        "id": token, "groupId": token, "label": diagram_label,
                        "sublabel": diagram_label, "badge": diagram_label, "metric": diagram_label,
                        "tone": diagram_tone, "detail": diagram_detail
                    }
                }
            },
            "edges": {
                "type": "array", "maxItems": DIAGRAM_EDGES_MAX,
                "items": {
                    "type": "object", "additionalProperties": false, "required": ["from", "to"],
                    "properties": {
                        "from": token, "to": token, "label": diagram_label,
                        "style": {
                            "type": "string", "enum": ["solid", "dashed", "highlight", "blocked"]
                        }
                    }
                }
            }
        }
    })
}
