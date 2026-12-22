// PORTED FROM crates/oneiron-lens-wire/src/lens/generated_ui/genui_card.rs @ fc850abbb26
//! Authored-tree [`GeneratedUiCard`] assembly, surface lowering, and validated wire decoding.

use super::genui_app_catalog::catalog_version_or_kit;
use super::genui_state::validate_generated_ui_interactivity;
use super::{
    GENERATED_UI_WIRE_VERSION, GeneratedLens, GeneratedUiActionDeclaration,
    GeneratedUiCardLifecycle, GeneratedUiCatalog, GeneratedUiCatalogVersion, GeneratedUiNode,
    GeneratedUiPrebuilt, GeneratedUiRender, GeneratedUiSegment, GeneratedUiStateSnapshot,
    GeneratedUiSurfaceCapabilities, LensElementRef, LensLoadAction, LensVersionStamp,
    lens_load_action,
};
use crate::wire::atom::{LensAtom, LensNode, LensText};
use crate::wire::validate::{fallback_text_atom, validate_required_lens_text};
use crate::wire::wire_ids::{LensAtomId, LensRenderId};
use crate::{Error, Result};
use serde::{Deserialize, Deserializer, Serialize, de};
use std::collections::HashSet;

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GeneratedUiCard {
    pub protocol_version: u16,
    /// The catalog this card is authored for, and that catalog's semver
    /// (FIX 9893): the built-in kit at its own semver unless an app's.
    pub catalog: GeneratedUiCatalog,
    pub catalog_version: GeneratedUiCatalogVersion,
    pub card_id: LensRenderId,
    /// The whole card as text, readable without knowing this
    /// `protocolVersion` (FIX 7967): the root node's `fallbackText`.
    pub fallback_text: LensText,
    pub tree: GeneratedLens,
    /// Engine-authored action manifest. Serialized with the card; never ambient host state.
    pub actions: Vec<GeneratedUiActionDeclaration>,
    #[serde(rename = "$state")]
    pub state: GeneratedUiStateSnapshot,
}

impl GeneratedUiCard {
    pub fn card(card_id: LensRenderId, root: LensNode) -> Result<Self> {
        Self::new(card_id, GeneratedLens::new(root)?)
    }

    pub fn prebuilt(card_id: LensRenderId, prebuilt: GeneratedUiPrebuilt) -> Result<Self> {
        Self::card(card_id, prebuilt.expand()?)
    }

    pub fn new(card_id: LensRenderId, tree: GeneratedLens) -> Result<Self> {
        Self::interactive(
            card_id,
            tree,
            Vec::new(),
            GeneratedUiStateSnapshot::default(),
        )
    }

    /// Assemble a card with its engine-authored action manifest and initial `$state`.
    /// The manifest and every `$bind` descriptor are proved against the authored tree
    /// here, before any render is emitted. A tree carrying `$bind` must be built this
    /// way: its bindings are only meaningful alongside the `$state` they address.
    pub fn interactive(
        card_id: LensRenderId,
        tree: GeneratedLens,
        actions: Vec<GeneratedUiActionDeclaration>,
        state: GeneratedUiStateSnapshot,
    ) -> Result<Self> {
        let card = Self {
            protocol_version: GENERATED_UI_WIRE_VERSION,
            catalog: GeneratedUiCatalog::LensAtomKit,
            catalog_version: GeneratedUiCatalogVersion::lens_atom_kit(),
            card_id,
            fallback_text: tree.root().fallback_text.clone(),
            tree,
            actions,
            state,
        };
        card.validate()?;
        Ok(card)
    }

    /// The same card, authored for an app's catalog at its declared semver.
    #[must_use]
    pub fn with_catalog(
        mut self,
        catalog: GeneratedUiCatalog,
        catalog_version: GeneratedUiCatalogVersion,
    ) -> Self {
        self.catalog = catalog;
        self.catalog_version = catalog_version;
        self
    }

    /// Attach a manifest and `$state` to an already-valid card. The card
    /// keeps its catalog and catalog version (FIX 9893).
    pub fn with_interactivity(
        mut self,
        actions: Vec<GeneratedUiActionDeclaration>,
        state: GeneratedUiStateSnapshot,
    ) -> Result<Self> {
        self.actions = actions;
        self.state = state;
        self.validate()?;
        Ok(self)
    }

    pub fn render(&self) -> Result<GeneratedUiRender> {
        self.render_for_surface(&GeneratedUiSurfaceCapabilities::all_atom_kit())
    }

    /// Lowers the card for `surface` in one pass: every atom
    /// the surface does not draw becomes its `fallbackText`, and a degraded
    /// element can neither host an action nor drive a bound property.
    /// A result set the surface cannot draw lowers too (FIX 9892), with its
    /// backing refs, and the controls its action bar allowlists lower beside
    /// it, their declarations and backing refs gone: what it could not offer
    /// leaves the render, and the rest of the card renders as it would.
    pub fn render_for_surface(
        &self,
        surface: &GeneratedUiSurfaceCapabilities,
    ) -> Result<GeneratedUiRender> {
        let root = self.tree.root();
        let stripped_controls = self.unsupported_result_set_controls(surface);
        let mut nodes = Vec::new();
        let mut stack = vec![(root, None::<LensAtomId>)];

        while let Some((node, parent)) = stack.pop() {
            let child_refs = node
                .children
                .iter()
                .map(|child| child.id.clone())
                .collect::<Vec<_>>();
            let stripped = stripped_controls.contains(node.id.as_str());
            let supported = !stripped && surface.supports_atom(&node.atom, &self.state);
            let backed = supported || !(stripped || matches!(node.atom, LensAtom::ResultSet(_)));
            nodes.push(GeneratedUiNode {
                id: node.id.clone(),
                parent,
                atom: if supported {
                    node.atom.clone()
                } else {
                    fallback_text_atom(&node.fallback_text)
                },
                fallback_text: node.fallback_text.clone(),
                bindings: if backed {
                    node.bindings.clone()
                } else {
                    Vec::new()
                },
                state_bindings: if supported {
                    node.state_bindings.clone()
                } else {
                    Vec::new()
                },
                child_refs,
            });

            for child in node.children.iter().rev() {
                stack.push((child, Some(node.id.clone())));
            }
        }

        // An element the surface still draws keeps its action's declaration; a
        // lowered one became text, which carries no action.
        let offered = nodes
            .iter()
            .filter(|node| node.atom.action().is_some())
            .map(|node| node.id.as_str().to_owned())
            .collect::<HashSet<_>>();
        let actions = self
            .actions
            .iter()
            .filter(|declaration| offered.contains(declaration.element_id.as_str()))
            .cloned()
            .collect();

        GeneratedUiRender::interactive(
            self.card_id.clone(),
            surface.catalog.clone(),
            surface.catalog_version.clone(),
            root.id.clone(),
            nodes,
            actions,
            self.state.clone(),
            GeneratedUiCardLifecycle::initial(),
        )
    }

    /// The elements of the controls whose actions a result set `surface`
    /// cannot draw allowlists (FIX 9892).
    fn unsupported_result_set_controls(
        &self,
        surface: &GeneratedUiSurfaceCapabilities,
    ) -> HashSet<&str> {
        let mut lowered_actions = HashSet::new();
        let mut stack = vec![self.tree.root()];
        while let Some(node) = stack.pop() {
            if let Some(result_set) = node.atom.result_set_payload()
                && !surface.supports_atom(&node.atom, &self.state)
            {
                lowered_actions.extend(result_set.action_bar.iter().map(|id| id.as_str()));
            }
            stack.extend(node.children.iter());
        }
        self.actions
            .iter()
            .filter(|declaration| lowered_actions.contains(declaration.action_id.as_str()))
            .map(|declaration| declaration.element_id.as_str())
            .collect()
    }

    pub fn segments(&self) -> Result<Vec<GeneratedUiSegment>> {
        Ok(self.render()?.segments())
    }

    /// The card's stream for `surface`, framed in the stream profile the
    /// surface negotiated (FIX 7968).
    pub fn segments_for_surface(
        &self,
        surface: &GeneratedUiSurfaceCapabilities,
    ) -> Result<Vec<GeneratedUiSegment>> {
        Ok(self
            .render_for_surface(surface)?
            .segments_for_profile(surface.stream))
    }

    /// The card's stream as JSON lines, one per segment.
    pub fn json_lines(&self) -> Result<Vec<String>> {
        self.segments()?
            .iter()
            .map(GeneratedUiSegment::to_json_line)
            .collect()
    }

    /// The card's stream for `surface` as JSON lines, one per segment.
    pub fn json_lines_for_surface(
        &self,
        surface: &GeneratedUiSurfaceCapabilities,
    ) -> Result<Vec<String>> {
        self.segments_for_surface(surface)?
            .iter()
            .map(GeneratedUiSegment::to_json_line)
            .collect()
    }

    /// Surface the stale-card decision to a shell loader. A decoded card body always
    /// stays mountable; only the returned action says whether regeneration is owed.
    #[must_use]
    pub const fn load_action(&self) -> LensLoadAction {
        lens_load_action(self.tree.version_stamp(), LensVersionStamp::current())
    }

    fn validate(&self) -> Result<()> {
        if self.protocol_version != GENERATED_UI_WIRE_VERSION {
            return Err(Error::InvalidConfig(format!(
                "unsupported generated-ui wire version {}",
                self.protocol_version
            )));
        }
        validate_required_lens_text("generated-ui card fallbackText", &self.fallback_text)?;
        self.tree.validate()?;
        validate_generated_ui_interactivity(
            &LensElementRef::collect_tree(self.tree.root()),
            &self.actions,
            &self.state,
        )
    }
}

impl<'de> Deserialize<'de> for GeneratedUiCard {
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase", deny_unknown_fields)]
        struct GeneratedUiCardWire {
            protocol_version: u16,
            catalog: GeneratedUiCatalog,
            #[serde(default)]
            catalog_version: Option<GeneratedUiCatalogVersion>,
            card_id: LensRenderId,
            #[serde(default)]
            fallback_text: Option<LensText>,
            #[serde(default)]
            tree: Option<GeneratedLens>,
            #[serde(default)]
            prebuilt: Option<GeneratedUiPrebuilt>,
            #[serde(default)]
            actions: Vec<GeneratedUiActionDeclaration>,
            #[serde(rename = "$state", default)]
            state: GeneratedUiStateSnapshot,
        }

        let wire = GeneratedUiCardWire::deserialize(deserializer)?;
        let tree = match (wire.tree, wire.prebuilt) {
            (Some(tree), None) => tree,
            (None, Some(prebuilt)) => {
                let root = prebuilt.expand().map_err(de::Error::custom)?;
                GeneratedLens::new(root).map_err(de::Error::custom)?
            }
            (Some(_), Some(_)) => {
                return Err(de::Error::custom(
                    "generated-ui card must contain either tree or prebuilt, not both",
                ));
            }
            (None, None) => {
                return Err(de::Error::custom(
                    "generated-ui card must contain tree or prebuilt",
                ));
            }
        };
        let catalog_version = catalog_version_or_kit(&wire.catalog, wire.catalog_version)
            .map_err(de::Error::custom)?;
        let card = Self {
            protocol_version: wire.protocol_version,
            catalog: wire.catalog,
            catalog_version,
            card_id: wire.card_id,
            fallback_text: wire
                .fallback_text
                .unwrap_or_else(|| tree.root().fallback_text.clone()),
            tree,
            actions: wire.actions,
            state: wire.state,
        };
        card.validate().map_err(de::Error::custom)?;
        Ok(card)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wire::atom::{CollectionAtom, ThrobberAtom};
    use super::super::GeneratedUiPrimitive;
    use serde_json::json;

    fn id(value: &str) -> LensAtomId {
        LensAtomId::new(value).expect("a node id")
    }

    fn text(value: &str) -> LensText {
        LensText::new(value).expect("a lens text")
    }

    #[test]
    fn prebuilt_shorthand_expands_server_side_into_tree() {
        let card: GeneratedUiCard = serde_json::from_value(json!({
            "protocolVersion": GENERATED_UI_WIRE_VERSION,
            "catalog": "lens_atom_kit",
            "cardId": "summary-card",
            "prebuilt": {"name": "summary_card", "props": {
                "title": "Send summary",
                "body": "Approve one send.",
                "details": [{"label": "principal", "value": "user:one"}, {"label": "scope", "value": "just_once"}]
            }}
        }))
        .expect("prebuilt shorthand decodes");
        let value = serde_json::to_value(&card).unwrap();
        assert!(value.get("tree").is_some(), "the shorthand writes as the tree");
        assert!(value.get("prebuilt").is_none(), "prebuilt names never reach the client wire");
        let render = card.render().unwrap();
        let primitives = render.nodes.iter().map(|node| node.atom.primitive()).collect::<Vec<_>>();
        assert_eq!(
            primitives,
            [GeneratedUiPrimitive::Sheet, GeneratedUiPrimitive::TextBlock, GeneratedUiPrimitive::MetaLine, GeneratedUiPrimitive::MetaLine]
        );
        assert_eq!(
            render.nodes[0].child_refs,
            [id("summary-card-body"), id("summary-card-detail-0"), id("summary-card-detail-1")]
        );
    }

    #[test]
    fn card_refuses_no_tree_and_app_catalog_without_version() {
        let neither = serde_json::from_value::<GeneratedUiCard>(json!({
            "protocolVersion": GENERATED_UI_WIRE_VERSION, "catalog": "lens_atom_kit", "cardId": "c"
        }));
        assert!(neither.unwrap_err().to_string().contains("must contain tree or prebuilt"));
        let app_without_version = serde_json::from_value::<GeneratedUiCard>(json!({
            "protocolVersion": GENERATED_UI_WIRE_VERSION, "catalog": "acme_cards", "cardId": "c",
            "prebuilt": {"name": "summary_card", "props": {"title": "t", "body": "b"}}
        }));
        assert!(app_without_version.unwrap_err().to_string().contains("must declare its catalogVersion"));
    }

    #[test]
    fn text_only_surface_lowers_every_atom_to_its_fallback_text() {
        let mut root = LensNode::with_fallback_text(
            id("root"),
            LensAtom::Sheet(CollectionAtom { title: text("Unsupported root"), rows: Vec::new() }),
            text("Unsupported root"),
        );
        root.children.push(LensNode::with_fallback_text(
            id("busy"),
            LensAtom::Throbber(ThrobberAtom { label: text("loading") }),
            text("Busy fallback"),
        ));
        let card = GeneratedUiCard::card(LensRenderId::new("degrade-card").unwrap(), root).unwrap();
        let surface = GeneratedUiSurfaceCapabilities::text_only();
        let render = card.render_for_surface(&surface).unwrap();
        assert!(render.nodes.iter().all(|node| node.atom.primitive() == GeneratedUiPrimitive::TextBlock));
        assert_eq!(render.nodes[0].child_refs, [id("busy")]);
        assert_eq!(render.nodes[0].fallback_text.as_str(), "Unsupported root");
        assert_eq!(render.nodes[1].atom.default_fallback_text().as_str(), "Busy fallback");
        let segments = card.segments_for_surface(&surface).unwrap();
        assert_eq!(GeneratedUiRender::from_segments(&segments).unwrap(), render);
        let lines = card.json_lines_for_surface(&surface).unwrap();
        assert_eq!(lines.len(), segments.len());
        assert!(lines.iter().all(|line| !line.contains('\n')));
    }

    mod component_actions {
        //! The card's manifest may declare an action for every element that carries one: a quick filter's own action
        //! and an app component's one action stand beside the controls. The render keeps the declaration while the
        //! surface draws the element, and a lowered element loses it.
        use crate::wire::atom::{
            CollectionAtom, LensAtom, LensNode, LensText, QuickFilterAtom,
        };
        use crate::wire::generated_ui::{
            GeneratedLens, GeneratedUiActionDeclaration, GeneratedUiActionTier, GeneratedUiCard, GeneratedUiRender, GeneratedUiStateSnapshot, SelfUiStateValue,
        };
        use crate::wire::self_ui::{SelfUiAction, SelfUiOption};
        use crate::wire::wire_ids::{
            LensAtomId, LensRenderId, SelfUiActionId,
            SelfUiControlId, SelfUiOptionValue, SelfUiStateKey,
        };
        use serde_json::{Value, json};

        const CATALOG: &str = "stores";
        const COMPONENT: &str = "list_foot";

        fn text(value: &str) -> LensText {
            LensText::new(value).expect("lens text")
        }

        fn atom_id(value: &str) -> LensAtomId {
            LensAtomId::new(value).expect("atom id")
        }

        fn option(value: &str) -> SelfUiOptionValue {
            SelfUiOptionValue::new(value).expect("option value")
        }

        fn action(command: &str) -> SelfUiAction {
            SelfUiAction {
                command: SelfUiActionId::new(command).expect("action id"),
                args: Vec::new(),
            }
        }

        fn declaration(
            element: &str,
            command: &str,
            tier: GeneratedUiActionTier,
        ) -> GeneratedUiActionDeclaration {
            GeneratedUiActionDeclaration {
                element_id: atom_id(element),
                action_id: SelfUiActionId::new(command).expect("action id"),
                tier,
                action: action(command),
            }
        }

        /// A quick filter over the stores list; its choice is card `$state`.
        fn status_filter() -> LensNode {
            LensNode::new(
                atom_id("status"),
                LensAtom::QuickFilter(QuickFilterAtom {
                    id: SelfUiControlId::new("status").expect("control id"),
                    label: text("Status"),
                    options: vec![
                        SelfUiOption {
                            value: option("open"),
                            label: text("Open"),
                        },
                        SelfUiOption {
                            value: option("closed"),
                            label: text("Closed"),
                        },
                    ],
                    selected: vec![option("open")],
                    action: action("stores.filter"),
                }),
            )
        }

        /// The app's list foot component, as its wire carries it.
        fn list_foot_wire(action: Option<Value>) -> Value {
            let mut props = json!({
                "catalog": CATALOG,
                "name": COMPONENT,
                "props": { "label": "show 10 more" },
            });
            if let Some(action) = action {
                props["action"] = action;
            }
            json!({ "kind": "component", "props": props })
        }

        fn list_foot(action: Option<Value>) -> LensNode {
            let atom = serde_json::from_value::<LensAtom>(list_foot_wire(action))
                .expect("an app component that carries an action decodes");
            LensNode::with_fallback_text(atom_id("foot"), atom, text("show 10 more"))
        }

        fn stores_tree(children: Vec<LensNode>) -> GeneratedLens {
            let mut root = LensNode::new(
                atom_id("stores"),
                LensAtom::Sheet(CollectionAtom {
                    title: text("Stores"),
                    rows: Vec::new(),
                }),
            );
            root.children = children;
            GeneratedLens::new(root).expect("generated lens")
        }

        fn filter_state() -> GeneratedUiStateSnapshot {
            let open = serde_json::from_value::<SelfUiStateValue>(json!({
                "type": "token",
                "value": "open"
            }))
            .expect("token state value");
            [(SelfUiStateKey::new("status").expect("state key"), open)]
                .into_iter()
                .collect()
        }

        fn card(
            children: Vec<LensNode>,
            actions: Vec<GeneratedUiActionDeclaration>,
        ) -> Result<GeneratedUiCard, impl std::fmt::Debug> {
            GeneratedUiCard::interactive(
                LensRenderId::new("stores-card").expect("card id"),
                stores_tree(children),
                actions,
                filter_state(),
            )
        }

        fn declared_elements(render: &GeneratedUiRender) -> Vec<&str> {
            render
                .actions
                .iter()
                .map(|declaration| declaration.element_id.as_str())
                .collect()
        }

        /// The index of node `id` in a serialized render's `nodes`.
        fn node_index(wire: &Value, id: &str) -> usize {
            wire["nodes"]
                .as_array()
                .expect("render nodes")
                .iter()
                .position(|node| node["id"] == id)
                .expect("node in render")
        }

        #[test]
        fn quick_filter_action_in_the_manifest_assembles_and_renders() {
            let card = card(
                vec![status_filter()],
                vec![declaration(
                    "status",
                    "stores.filter",
                    GeneratedUiActionTier::Local,
                )],
            )
            .expect("a manifest may declare a quick filter's own action");
            let render = card.render().expect("render");
            assert_eq!(
                declared_elements(&render),
                vec!["status"],
                "a surface that draws the quick filter keeps its declaration"
            );
            let wire = serde_json::to_value(&render).expect("serialize render");
            serde_json::from_value::<GeneratedUiRender>(wire).expect("the decoded render proves it again");
        }

        #[test]
        fn component_without_an_action_keeps_its_wire_shape() {
            let atom = serde_json::from_value::<LensAtom>(list_foot_wire(None)).expect("component");
            assert_eq!(
                serde_json::to_value(&atom).expect("serialize component"),
                list_foot_wire(None),
                "a component with no action serializes as it did before the field existed"
            );
        }
    }

    mod card_expressions {
        //! An app component's props may read the card's `$state` directly or through a `$computed` call of the fixed
        //! function set. Only a surface that declares the expression tier, with every function the props call, keeps such a
        //! component; the props it resolves must meet the component's schema, and every key an expression reads is declared.
        use crate::wire::atom::{CollectionAtom, FiniteF64, LensAtom, LensNode, LensText};
        use crate::wire::generated_ui::{
            GeneratedLens, GeneratedUiCard,
            GeneratedUiStateSnapshot, SelfUiStateValue,
        };
        use crate::wire::wire_ids::{LensAtomId, LensRenderId, SelfUiStateKey};
        use serde_json::{Value, json};

        const CATALOG: &str = "stores";

        fn text(value: &str) -> LensText {
            LensText::new(value).expect("lens text")
        }

        fn atom_id(value: &str) -> LensAtomId {
            LensAtomId::new(value).expect("atom id")
        }

        fn token(value: &str) -> SelfUiStateValue {
            serde_json::from_value(json!({ "type": "token", "value": value })).expect("token state value")
        }

        fn number(value: f64) -> SelfUiStateValue {
            SelfUiStateValue::Number(FiniteF64::new(value).expect("finite number"))
        }

        fn state(entries: Vec<(&str, SelfUiStateValue)>) -> GeneratedUiStateSnapshot {
            entries
                .into_iter()
                .map(|(key, value)| (SelfUiStateKey::new(key).expect("state key"), value))
                .collect()
        }

        fn component_atom(name: &str, props: Value) -> Result<LensAtom, serde_json::Error> {
            serde_json::from_value(json!({
                "kind": "component",
                "props": { "catalog": CATALOG, "name": name, "props": props },
            }))
        }

        fn component(id: &str, name: &str, props: Value) -> LensNode {
            let atom = component_atom(name, props).expect("component atom decodes");
            LensNode::with_fallback_text(atom_id(id), atom, text(id))
        }

        fn card(
            children: Vec<LensNode>,
            state: GeneratedUiStateSnapshot,
        ) -> Result<GeneratedUiCard, impl std::fmt::Debug> {
            let mut root = LensNode::new(
                atom_id("stores"),
                LensAtom::Sheet(CollectionAtom {
                    title: text("Stores"),
                    rows: Vec::new(),
                }),
            );
            root.children = children;
            GeneratedUiCard::interactive(
                LensRenderId::new("stores-card").expect("card id"),
                GeneratedLens::new(root).expect("generated lens"),
                Vec::new(),
                state,
            )
        }

        fn node<'a>(wire: &'a Value, id: &str) -> &'a Value {
            wire["nodes"]
                .as_array()
                .expect("render nodes")
                .iter()
                .find(|node| node["id"] == id)
                .expect("node in render")
        }

        #[test]
        fn expressions_nest_at_most_eight_deep() {
            let nested_props = |depth: usize| {
                let mut value = json!({ "$state": "/weight.a" });
                for _ in 1..depth {
                    value = json!({ "$computed": "sum", "args": { "of": [value] } });
                }
                json!({ "picked": value, "total": 3 })
            };
            let eight = card(
                vec![component("foot", "list_foot", nested_props(8))],
                state(vec![("weight.a", number(1.0))]),
            );
            assert!(eight.is_ok(), "eight levels assemble");
            // The decode holds the ceiling; the Setting's eight levels are held after it on the props newtype.
            let ninth = component_atom("list_foot", nested_props(9)).expect("the ceiling admits a ninth level");
            let today = crate::wire::bounds::WireBounds::TODAY;
            assert_eq!(today.prop_expression_depth, 8);
            assert!(
                crate::wire::bounds::check_wire_bounds(&ninth, &today).is_err(),
                "a ninth level is refused by today's Setting"
            );
            let past_ceiling = crate::wire::bounds::WireBounds::CEILING.prop_expression_depth + 1;
            assert!(
                component_atom("list_foot", nested_props(past_ceiling)).is_err(),
                "a level past the ceiling is refused at decode"
            );
        }
    }

    mod cond_template {
        //! An app component's prop may be a `$cond` over the closed predicate algebra or a `$template`: a predicate is
        //! `true`, `false`, a comparison of one declared key with `eq`, `neq`, `gt`, `gte`, `lt` or `lte`, a list, `$and` or
        //! `$or`; a template draws text around at most one read. Every key either reads is declared and stays present.
        use crate::wire::atom::{CollectionAtom, FiniteF64, LensAtom, LensNode, LensText};
        use crate::wire::generated_ui::{
            GeneratedLens, GeneratedUiCard, GeneratedUiRender,
            GeneratedUiStateSnapshot, GeneratedUiSurfaceCapabilities, SelfUiStateValue,
        };
        use crate::wire::wire_ids::{LensAtomId, LensRenderId, SelfUiStateKey};
        use serde_json::{Value, json};

        const CATALOG: &str = "stores";
        const COMPONENT: &str = "badge";

        fn text(value: &str) -> LensText {
            LensText::new(value).expect("lens text")
        }

        fn atom_id(value: &str) -> LensAtomId {
            LensAtomId::new(value).expect("atom id")
        }

        fn token(value: &str) -> SelfUiStateValue {
            serde_json::from_value(json!({ "type": "token", "value": value })).expect("token state value")
        }

        fn number(value: f64) -> SelfUiStateValue {
            SelfUiStateValue::Number(FiniteF64::new(value).expect("finite number"))
        }

        /// One key of each kind: a count, a reading switch, a name and a pick.
        fn badge_state(name: &str, picked: bool) -> GeneratedUiStateSnapshot {
            [
                ("count", number(2.0)),
                ("reading", token("units")),
                ("name", SelfUiStateValue::Text(text(name))),
                ("picked", SelfUiStateValue::Bool(picked)),
            ]
            .into_iter()
            .map(|(key, value)| (SelfUiStateKey::new(key).expect("state key"), value))
            .collect()
        }

        fn badge_card(props: Value, state: GeneratedUiStateSnapshot) -> Option<GeneratedUiCard> {
            let atom = serde_json::from_value::<LensAtom>(json!({
                "kind": "component",
                "props": { "catalog": CATALOG, "name": COMPONENT, "props": props },
            }))
            .ok()?;
            let mut root = LensNode::new(
                atom_id("stores"),
                LensAtom::Sheet(CollectionAtom {
                    title: text("Stores"),
                    rows: Vec::new(),
                }),
            );
            root.children = vec![LensNode::with_fallback_text(
                atom_id("badge"),
                atom,
                text("badge"),
            )];
            GeneratedUiCard::interactive(
                LensRenderId::new("stores-card").expect("card id"),
                GeneratedLens::new(root).expect("generated lens"),
                Vec::new(),
                state,
            )
            .ok()
        }

        fn assembles(props: Value) -> bool {
            badge_card(props, badge_state("reader", true)).is_some()
        }

        fn surface(schema: Value, expressions: Option<Value>) -> GeneratedUiSurfaceCapabilities {
            let mut wire = json!({
                "catalog": CATALOG,
                "catalogVersion": "1.0.0",
                "primitives": ["sheet", "text_block"],
                "components": [{ "name": COMPONENT, "schema": schema }],
            });
            if let Some(expressions) = expressions {
                wire["expressions"] = expressions;
            }
            serde_json::from_value(wire).expect("surface decodes")
        }

        /// The badge as `surface` draws it: `component`, or `text_block` once lowered.
        fn render(props: Value, state: GeneratedUiStateSnapshot, schema: Value) -> GeneratedUiRender {
            badge_card(props, state)
                .expect("the badge card assembles")
                .render_for_surface(&surface(schema, Some(json!({ "computed": ["count"] }))))
                .expect("render")
        }

        fn badge_wire(render: &GeneratedUiRender) -> Value {
            let wire = serde_json::to_value(render).expect("serialize render");
            wire["nodes"]
                .as_array()
                .expect("render nodes")
                .iter()
                .find(|node| node["id"] == "badge")
                .expect("badge in render")["atom"]
                .clone()
        }

        fn label_schema(label: &str) -> Value {
            json!({ "type": "object", "properties": { "label": { "const": label } } })
        }

        fn yes_or_no(predicate: Value) -> Value {
            json!({ "label": { "$cond": predicate, "$then": "yes", "$else": "no" } })
        }

        /// Whether `predicate` holds under [`badge_state`], read from the lowering's
        /// schema check: the badge is kept only when its label resolves to "yes".
        fn holds(predicate: Value) -> bool {
            let atom = badge_wire(&render(
                yes_or_no(predicate),
                badge_state("reader", true),
                label_schema("yes"),
            ));
            atom["kind"] == "component"
        }

        #[test]
        fn predicate_algebra_is_canons_closed_set() {
            let count = |op: &str, literal: f64| json!({ "$state": "/count", op: literal });
            let reading = |op: &str, literal: &str| json!({ "$state": "/reading", op: literal });
            let cases = [
                (json!(true), true),
                (json!(false), false),
                (count("eq", 2.0), true),
                (count("neq", 2.0), false),
                (count("gt", 1.0), true),
                (count("gt", 2.0), false),
                (count("gte", 2.0), true),
                (count("lt", 2.0), false),
                (count("lte", 2.0), true),
                (reading("eq", "units"), true),
                (reading("neq", "units"), false),
                (json!({ "$state": "/name", "eq": "reader" }), true),
                (json!({ "$state": "/picked", "eq": true }), true),
                (json!({ "$state": "/picked", "neq": true }), false),
                (json!([count("gt", 1.0), reading("eq", "units")]), true),
                (json!([count("gt", 1.0), reading("eq", "revenue")]), false),
                (json!({ "$and": [true, count("lt", 3.0)] }), true),
                (json!({ "$or": [false, reading("eq", "revenue")] }), false),
                (json!({ "$or": [false, reading("eq", "units")] }), true),
                (json!({ "$or": [[true, false], { "$and": [true] }] }), true),
            ];
            for (predicate, expected) in cases {
                assert_eq!(holds(predicate.clone()), expected, "{predicate}");
            }
        }

        #[test]
        fn predicates_outside_the_algebra_are_refused() {
            for predicate in [
                json!({ "not": { "$state": "/picked", "eq": true } }),
                json!({ "$not": { "$state": "/picked", "eq": true } }),
                json!({ "$state": "/count", "in": [1, 2] }),
                json!({ "$state": "/count", "eq": 1, "neq": 2 }),
                json!({ "$state": "/count" }),
                json!({ "$state": "/count", "eq": null }),
                json!({ "$state": "/count", "eq": { "$state": "/count" } }),
                json!({ "$state": "/reading", "gt": "a" }),
                json!({ "$state": "count", "eq": 2 }),
                json!([]),
                json!({ "$and": [] }),
                json!({ "$or": "picked" }),
                json!({ "$and": [true], "$or": [true] }),
                json!(1),
                json!("true"),
                json!(null),
            ] {
                assert!(
                    !assembles(yes_or_no(predicate.clone())),
                    "{predicate} is not of the closed predicate algebra"
                );
            }
            for cond in [
                json!({ "$cond": true, "$then": "yes" }),
                json!({ "$cond": true, "$else": "no" }),
                json!({ "$cond": true, "$then": "yes", "$else": "no", "$default": "maybe" }),
            ] {
                assert!(
                    !assembles(json!({ "label": cond.clone() })),
                    "{cond} is not a $cond"
                );
            }
        }

        #[test]
        fn comparison_with_an_undeclared_key_or_another_kind_is_refused() {
            for predicate in [
                json!({ "$state": "/missing", "eq": 1 }),
                json!({ "$state": "/count", "eq": "2" }),
                json!({ "$state": "/reading", "eq": true }),
                json!({ "$state": "/reading", "gt": 1 }),
                json!({ "$state": "/picked", "lte": 1 }),
            ] {
                assert!(
                    !assembles(yes_or_no(predicate.clone())),
                    "{predicate} must read a declared key of its literal's kind"
                );
            }
        }

        #[test]
        fn template_reads_one_declared_key() {
            let greeting = json!({ "label": { "$template": "Hello, ${/name}!" } });
            let reader = render(
                greeting.clone(),
                badge_state("reader", true),
                label_schema("Hello, reader!"),
            );
            assert_eq!(badge_wire(&reader)["kind"], "component");
            assert_eq!(
                badge_wire(&reader)["props"]["props"]["label"],
                json!({ "$template": "Hello, ${/name}!" })
            );
            let yuki = render(
                greeting,
                badge_state("yuki", true),
                label_schema("Hello, reader!"),
            );
            assert_eq!(
                badge_wire(&yuki)["kind"],
                "text_block",
                "the template resolves to the name it reads"
            );
            for (template, label) in [
                ("${/count} of 3 in", "2 of 3 in"),
                ("reading ${/reading}", "reading units"),
                ("no read at all", "no read at all"),
            ] {
                let rendered = render(
                    json!({ "label": { "$template": template } }),
                    badge_state("reader", true),
                    label_schema(label),
                );
                assert_eq!(badge_wire(&rendered)["kind"], "component", "{template}");
            }
        }

        #[test]
        fn templates_outside_the_one_read_rule_are_refused() {
            for template in [
                json!({ "$template": "${/name} reads ${/reading}" }),
                json!({ "$template": "${/picked}" }),
                json!({ "$template": "${name}" }),
                json!({ "$template": "${/missing}" }),
                json!({ "$template": "${/name" }),
                json!({ "$template": 3 }),
                json!({ "$template": "x", "fallback": "y" }),
            ] {
                assert!(
                    !assembles(json!({ "label": template.clone() })),
                    "{template} must not assemble"
                );
            }
        }
    }
}
