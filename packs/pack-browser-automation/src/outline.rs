// PORTED FROM crates/oneiron-browser/src/outline.rs @ fc850abbb26
//! The accessibility tree as rows a program reads: a closed set of roles,
//! closed menus collapsed, layout and text-run noise left out, and each row
//! named by a locator built from its role, its name and its named
//! ancestors. Its live handle is minted once the rows are read
//! (`driver::handles`); here the row's `ref` stays empty.
//!
//! A link row's destination (`url`) and a heading row's level (`level`),
//! as the tree names them, ride beside the row, never in it or its locator:
//! the capture joins them to its DOM read (`driver::row_metadata`, FIX
//! 6851), and a settle poll's fingerprint hashes the row's fields as before.
//!
//! A read's secrets (FIX 8028) are found on its rows as the tree names
//! them, then the rows are read again through the read's [`Masks`]: a
//! secret field's value shows its handle, and a name or value that echoes
//! a secret shows the same in its place, before any locator is built. A
//! locator or scope key holds `[secret]` there, never the handle, so it
//! stays as it was however the handle changes.

//!
//! Changes against the old file: maps and sets are ordered ones (no random seed in the process); the twins of a key
//! are counted by the key's hash (a key holds every named scope above its row); the locator's hash is the core's plain
//! hash of bytes (`file_hash`), the same BLAKE3 the old file called; a tree past [`OUTLINE_NODES_CEILING`] nodes, a
//! row under more than [`OUTLINE_SCOPE_DEPTH_CEILING`] named scopes, and a text past [`OUTLINE_TEXT_BYTES_CEILING`]
//! are refused by name (a row's key grows with its depth, so the walk was quadratic in a deep tree's size), and so is
//! a read whose names and values, times the bytes of its secrets, pass the mask's work ceiling for one scan.

use crate::row::Row;
use crate::secret_fields::{RowSecret, SECRET_ECHO_WORK_CEILING, SECRET_MARK, SecretReadTooLarge, secret_echo_policy};
use core_pack_api::base::fingerprint::file_hash;
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

/// The most nodes one tree read takes.
pub const OUTLINE_NODES_CEILING: usize = 1 << 20;

/// The most named scopes a row may stand under.
pub const OUTLINE_SCOPE_DEPTH_CEILING: usize = 256;

/// The longest visible text [`text_nodes`] reads, in bytes.
pub const OUTLINE_TEXT_BYTES_CEILING: usize = 16 * 1024 * 1024;

/// A tree or a text past a ceiling of the outline: no row of it is read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OutlineRefused {
    Nodes { count: usize, ceiling: usize },
    ScopeDepth { ceiling: usize },
    TextBytes { bytes: usize, ceiling: usize },
    Secret(SecretReadTooLarge),
}

impl From<SecretReadTooLarge> for OutlineRefused {
    fn from(too_large: SecretReadTooLarge) -> Self {
        Self::Secret(too_large)
    }
}

/// Roles a program acts on.
pub const CONTROLS: &[&str] = &[
    "button",
    "link",
    "textbox",
    "searchbox",
    "combobox",
    "listbox",
    "option",
    "checkbox",
    "radio",
    "switch",
    "slider",
    "spinbutton",
    "menuitem",
    "menuitemcheckbox",
    "menuitemradio",
    "tab",
    "treeitem",
];

/// Roles a program reads but does not act on.
const READS: &[&str] = &[
    "heading",
    "dialog",
    "alertdialog",
    "alert",
    "status",
    "img",
    "StaticText",
];

/// Roles whose name, when they have one, joins the ref of every row inside.
pub const SCOPES: &[&str] = &[
    "dialog",
    "alertdialog",
    "form",
    "region",
    "navigation",
    "main",
    "banner",
    "contentinfo",
    "complementary",
    "search",
    "list",
    "listitem",
    "row",
    "table",
    "grid",
    "group",
    "radiogroup",
    "menu",
    "menubar",
    "tablist",
    "toolbar",
    "article",
    "tree",
];

const STATES: &[&str] = &[
    "focused", "disabled", "checked", "expanded", "selected", "required", "invalid", "pressed",
];

/// The longest name or text a row carries.
const NAME_CHARS: usize = 200;

/// A row, the DOM node it was read from, and the frame whose document
/// holds it, when the tree names one; with a link row's destination and a
/// heading row's level as the tree names them.
pub struct Line {
    pub row: Row,
    pub backend_node: Option<u64>,
    pub frame: Option<String>,
    pub ax_url: Option<String>,
    pub ax_level: Option<u32>,
    /// The accessibility node the row was read from.
    pub ax_id: Option<String>,
    /// The row shows a secret in place, its own or one it echoes: a
    /// screenshot masks it.
    pub masked: bool,
    /// What the page holds where the row shows a secret in place, whole:
    /// never in the row, only for the read's own comparisons.
    pub original: Option<String>,
}

/// What a read's secrets make of its rows (FIX 8028). Empty, the rows are
/// as the tree names them: a settle poll's, which only a hash reads.
#[derive(Default)]
pub struct Masks {
    /// Each secret row's own secret, by its accessibility node.
    pub fields: BTreeMap<String, Masked>,
    /// Each secret the read found, as its page holds it, with what shows in
    /// its place wherever a name or a value echoes it.
    pub echoes: Vec<(String, String)>,
}

/// One secret row's secret: what its value shows, none when the secret is
/// the row's own text (its name), and the secret it carries.
pub struct Masked {
    pub shown: Option<String>,
    pub secret: RowSecret,
}

impl Masks {
    pub fn is_empty(&self) -> bool {
        self.fields.is_empty() && self.echoes.is_empty()
    }
}

/// Whether a row of `role` is a control, whose text the outline folds into
/// its name.
pub fn is_control(role: &str) -> bool {
    CONTROLS.contains(&role)
}

struct Node<'a> {
    raw: &'a Value,
    role: &'a str,
    /// The name the row shows.
    name: String,
    /// The name its locator and scope key hold, where a secret it echoes
    /// makes it differ from `name`.
    label: Option<String>,
}

impl Node<'_> {
    /// The name the row's locator and its scope's key are built from.
    fn key(&self) -> &str {
        self.label.as_deref().unwrap_or(&self.name)
    }
}

/// Reads `Accessibility.getFullAXTree`'s `nodes` into rows, in page order,
/// each secret in them as `masks` has it.
/// Whether any node of a tree read has a role a row is read from: a tree
/// with none reads as no row.
pub fn has_rows(nodes: &[Value]) -> bool {
    nodes.iter().any(|node| {
        let role = field(node, "role").unwrap_or("");
        CONTROLS.contains(&role) || READS.contains(&role)
    })
}

/// A loaded page's visible text as a tree of its own (FIX 7717): a root,
/// and each nonblank line of `text` a read-only text node under it, which
/// no DOM node backs, so no act reaches it. Every line is kept; the rows
/// read from it go through the same secret classification as any read.
pub fn text_nodes(text: &str) -> Result<Vec<Value>, OutlineRefused> {
    if text.len() > OUTLINE_TEXT_BYTES_CEILING {
        return Err(OutlineRefused::TextBytes { bytes: text.len(), ceiling: OUTLINE_TEXT_BYTES_CEILING });
    }
    let lines: Vec<&str> = text
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect();
    let ids: Vec<String> = (0..lines.len()).map(|at| format!("text:{at}")).collect();
    let root = serde_json::json!({
        "nodeId": "text:root",
        "role": {"value": "RootWebArea"},
        "childIds": ids,
    });
    Ok(std::iter::once(root)
        .chain(lines.iter().zip(&ids).map(|(line, id)| {
            serde_json::json!({
                "nodeId": id,
                "parentId": "text:root",
                "role": {"value": "StaticText"},
                "name": {"value": line},
            })
        }))
        .collect())
}

/// A tree past [`OUTLINE_NODES_CEILING`] nodes, or a row under more than [`OUTLINE_SCOPE_DEPTH_CEILING`] named
/// scopes, is refused, as is a name or value past the mask's own ceiling.
pub fn lines(nodes: &[Value], masks: &Masks) -> Result<Vec<Line>, OutlineRefused> {
    if nodes.len() > OUTLINE_NODES_CEILING {
        return Err(OutlineRefused::Nodes { count: nodes.len(), ceiling: OUTLINE_NODES_CEILING });
    }
    // Every name and value is scanned for every secret the read found: the whole read's work is bound as one scan's.
    let secret_bytes: u64 = masks.echoes.iter().map(|(secret, _)| secret.len() as u64).sum();
    if secret_bytes > 0 {
        let text_bytes: u64 = nodes
            .iter()
            .map(|n| [field(n, "name"), field(n, "value")].into_iter().flatten().map(|t| t.len() as u64).sum::<u64>())
            .sum();
        let work = secret_bytes.saturating_mul(text_bytes);
        if work > SECRET_ECHO_WORK_CEILING {
            return Err(SecretReadTooLarge::EchoWork { work, ceiling: SECRET_ECHO_WORK_CEILING }.into());
        }
    }
    let by_id: BTreeMap<&str, &Value> = nodes
        .iter()
        .filter_map(|n| Some((n.get("nodeId")?.as_str()?, n)))
        .collect();
    let Some(root) = nodes.iter().find(|n| n.get("parentId").is_none()) else {
        return Ok(Vec::new());
    };
    let mut walk = Walk {
        by_id: &by_id,
        scope: Vec::new(),
        seen: BTreeMap::new(),
        out: Vec::new(),
        visited: BTreeSet::new(),
        masks,
        shown: masks
            .echoes
            .iter()
            .map(|(secret, shown)| (secret.as_str(), shown.as_str()))
            .collect(),
        marks: masks
            .echoes
            .iter()
            .map(|(secret, _)| (secret.as_str(), SECRET_MARK))
            .collect(),
    };
    walk.visit(root)?;
    Ok(walk.out)
}

/// One step of an outline walk: a node to read, whether it is inside a
/// control and the frame of the nearest node above that named one; or the
/// end of a scope a node opened, once every node under it was read.
enum Step<'a> {
    Enter(&'a Value, bool, Option<&'a str>),
    Leave,
}

struct Walk<'a> {
    by_id: &'a BTreeMap<&'a str, &'a Value>,
    scope: Vec<String>,
    seen: BTreeMap<[u8; 32], u32>,
    out: Vec<Line>,
    visited: BTreeSet<&'a str>,
    masks: &'a Masks,
    /// Each secret with what a row shows in its place, and with what a
    /// locator holds there.
    shown: Vec<(&'a str, &'a str)>,
    marks: Vec<(&'a str, &'a str)>,
}

impl<'a> Walk<'a> {
    /// Visits `root` and the rows under it, in page order, with an explicit
    /// stack (FIX 10330), so a deep tree reads as a shallow one does: each
    /// node before its children, its children in order, and a scope it
    /// opens closed once they were read. A node's frame is its own, else
    /// the nearest one above that named one: a document's nodes are its
    /// frame's.
    fn visit(&mut self, root: &'a Value) -> Result<(), OutlineRefused> {
        let mut stack = vec![Step::Enter(root, false, None)];
        while let Some(step) = stack.pop() {
            match step {
                Step::Enter(raw, in_control, frame) => {
                    self.enter(raw, in_control, frame, &mut stack)?;
                }
                Step::Leave => {
                    self.scope.pop();
                }
            }
        }
        Ok(())
    }

    /// Reads `raw`, then puts its children on `stack`, the first on top,
    /// under the end of the scope it opens.
    fn enter(
        &mut self,
        raw: &'a Value,
        in_control: bool,
        frame: Option<&'a str>,
        stack: &mut Vec<Step<'a>>,
    ) -> Result<(), OutlineRefused> {
        if let Some(id) = raw.get("nodeId").and_then(Value::as_str)
            && !self.visited.insert(id)
        {
            return Ok(());
        }
        let frame = raw.get("frameId").and_then(Value::as_str).or(frame);
        let ignored = raw.get("ignored").and_then(Value::as_bool).unwrap_or(false);
        let (name, label) = self.names(field(raw, "name").unwrap_or(""))?;
        let node = Node {
            raw,
            role: field(raw, "role").unwrap_or(""),
            name,
            label,
        };
        let control = CONTROLS.contains(&node.role);
        if !ignored {
            // A control's own text is already its name.
            let read = READS.contains(&node.role)
                && !node.name.is_empty()
                && !(node.role == "StaticText" && in_control);
            if control || read {
                self.emit(&node, frame)?;
            }
            if SCOPES.contains(&node.role) && !node.name.is_empty() {
                if self.scope.len() >= OUTLINE_SCOPE_DEPTH_CEILING {
                    return Err(OutlineRefused::ScopeDepth { ceiling: OUTLINE_SCOPE_DEPTH_CEILING });
                }
                self.scope.push(format!("{} \"{}\"", node.role, node.key()));
                stack.push(Step::Leave);
            }
        }
        // A closed menu, list or tree shows its own row and none of its items.
        if state(raw, "expanded").as_deref() != Some("false") {
            let by_id = self.by_id;
            let inside = in_control || control;
            stack.extend(
                raw.get("childIds")
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                    .filter_map(|child| child.as_str().and_then(|id| by_id.get(id).copied()))
                    .rev()
                    .map(|child| Step::Enter(child, inside, frame)),
            );
        }
        Ok(())
    }

    /// A node's name as its row shows it, and, where a secret it echoes
    /// shows in its place, as its locator holds it.
    fn names(&self, raw: &str) -> Result<(String, Option<String>), OutlineRefused> {
        Ok(match secret_echo_policy(raw, &self.shown)? {
            Some(shown) => {
                let label = secret_echo_policy(raw, &self.marks)?.unwrap_or_default();
                (clip(&shown), Some(clip(&label)))
            }
            None => (clip(raw), None),
        })
    }

    fn emit(&mut self, node: &Node<'_>, frame: Option<&str>) -> Result<(), OutlineRefused> {
        let key = row_key(&self.scope, node.role, node.key());
        let twin = self.seen.entry(file_hash(key.as_bytes())).or_insert(0);
        *twin += 1;
        let locator = locator_of(&key, *twin);
        let states = STATES
            .iter()
            .filter_map(|&name| match state(node.raw, name).as_deref() {
                None | Some("false") => None,
                Some("true") => Some(name.to_owned()),
                Some(other) => Some(format!("{name}={other}")),
            })
            .collect();
        let ax_id = node.raw.get("nodeId").and_then(Value::as_str);
        let raw_value = field(node.raw, "value").filter(|v| !v.is_empty());
        let own = ax_id.and_then(|id| self.masks.fields.get(id));
        let (value, secret, echoed) = match own {
            Some(masked) => (masked.shown.clone(), Some(masked.secret.clone()), false),
            None => match raw_value.map(|raw| secret_echo_policy(raw, &self.shown)).transpose()?.flatten() {
                Some(shown) => (Some(clip(&shown)), None, true),
                None => (raw_value.map(clip), None, false),
            },
        };
        let masked = secret.is_some() || echoed || node.label.is_some();
        // A secret that is the row's own text is its name, as the page
        // holds it.
        let original = match own {
            _ if !masked => None,
            Some(own) if own.shown.is_none() => field(node.raw, "name").map(str::to_owned),
            _ => raw_value.map(str::to_owned),
        };
        let row = Row {
            quote: None,
            item_id: None,
            item_from: None,
            target: String::new(),
            locator,
            role: node.role.to_owned(),
            name: node.name.clone(),
            value,
            states,
            depth: u16::try_from(self.scope.len()).unwrap_or(u16::MAX),
            href: None,
            level: None,
            datetimes: Vec::new(),
            unavailable: Vec::new(),
            secret,
        };
        let backend_node = node.raw.get("backendDOMNodeId").and_then(Value::as_u64);
        // Only a link's `url` is its destination and only a heading's
        // `level` its rank: a document, an image or a list item names
        // its own. Chromium writes the level as a number, Lightpanda as a
        // decimal string.
        let ax_url = (node.role == "link")
            .then(|| state(node.raw, "url"))
            .flatten()
            .filter(|url| !url.is_empty());
        let ax_level = (node.role == "heading")
            .then(|| state(node.raw, "level"))
            .flatten()
            .and_then(|level| level.trim().parse::<u32>().ok())
            .filter(|level| *level > 0);
        self.out.push(Line {
            row,
            backend_node,
            frame: frame.map(str::to_owned),
            ax_url,
            ax_level,
            ax_id: ax_id.map(str::to_owned),
            masked,
            original,
        });
        Ok(())
    }
}

/// A row's key: its named ancestors' scopes, each `role "name"`, outermost
/// first, then its own role and name.
pub fn row_key(scopes: &[String], role: &str, name: &str) -> String {
    let mut key = scopes.join(" > ");
    key.push_str(&format!(" > {role} \"{name}\""));
    key
}

/// The locator of the row `key` names, at `twin` among its identical twins
/// (same role, name and named ancestors) from 1: twins are told apart by
/// their order among themselves alone.
pub fn locator_of(key: &str, twin: u32) -> String {
    let hash = if twin > 1 { file_hash(format!("{key} ~{twin}").as_bytes()) } else { file_hash(key.as_bytes()) };
    let hex: String = hash[..6].iter().map(|byte| format!("{byte:02x}")).collect();
    format!("e{hex}")
}

/// An accessibility node's `name`, `value`, `description` or `role` text,
/// as the tree names it.
pub fn field<'v>(node: &'v Value, name: &str) -> Option<&'v str> {
    node.get(name)?.get("value")?.as_str()
}

/// Whether the tree marks the node `protected`, as it marks a concealed
/// field's.
pub fn protected(node: &Value) -> bool {
    state(node, "protected").as_deref() == Some("true")
}

/// Whether a row of `role` reads text, whose text is its name.
pub fn is_read(role: &str) -> bool {
    READS.contains(&role)
}

fn state(node: &Value, name: &str) -> Option<String> {
    let property = node
        .get("properties")?
        .as_array()?
        .iter()
        .find(|p| p.get("name").and_then(Value::as_str) == Some(name))?;
    match property.get("value")?.get("value")? {
        Value::String(text) => Some(text.clone()),
        other => Some(other.to_string()),
    }
}

pub fn clip(text: &str) -> String {
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    match text.char_indices().nth(NAME_CHARS) {
        Some((end, _)) => format!("{}…", &text[..end]),
        None => text,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::secret_fields::SecretKind;
    use serde_json::json;

    fn node(id: &str, parent: Option<&str>, role: &str, name: &str, children: &[&str]) -> Value {
        let mut n = json!({"nodeId": id, "role": {"value": role}, "name": {"value": name}, "childIds": children});
        if let Some(parent) = parent {
            n["parentId"] = json!(parent);
        }
        n
    }

    fn read(nodes: &[Value]) -> Vec<Line> {
        lines(nodes, &Masks::default()).expect("within the ceilings")
    }

    #[test]
    fn rows_are_read_in_page_order_with_scopes_in_their_locator_and_twins_told_apart() {
        let nodes = vec![
            node("1", None, "RootWebArea", "", &["2", "5"]),
            node("2", Some("1"), "form", "Sign up", &["3", "4"]),
            node("3", Some("2"), "button", "Go", &[]),
            node("4", Some("2"), "button", "Go", &[]),
            node("5", Some("1"), "button", "Go", &[]),
        ];
        let rows = read(&nodes);
        let names: Vec<(&str, u16)> = rows.iter().map(|l| (l.row.name.as_str(), l.row.depth)).collect();
        assert_eq!(names, vec![("Go", 1), ("Go", 1), ("Go", 0)]);
        let key = row_key(&["form \"Sign up\"".to_owned()], "button", "Go");
        assert_eq!(rows[0].row.locator, locator_of(&key, 1));
        assert_eq!(rows[1].row.locator, locator_of(&key, 2));
        assert_ne!(rows[0].row.locator, rows[1].row.locator);
        assert_ne!(rows[0].row.locator, rows[2].row.locator, "a scope is in the key");
        assert_eq!(rows[0].row.locator.len(), 13);
        assert!(rows.iter().all(|l| l.row.target.is_empty()));
    }

    #[test]
    fn a_closed_menu_shows_its_own_row_and_a_controls_text_is_its_name() {
        let mut menu = node("2", Some("1"), "button", "More", &["3"]);
        menu["properties"] = json!([{"name": "expanded", "value": {"value": false}}]);
        let nodes = vec![
            node("1", None, "RootWebArea", "", &["2", "4"]),
            menu,
            node("3", Some("2"), "menuitem", "Delete", &[]),
            node("4", Some("1"), "link", "Home", &["5"]),
            node("5", Some("4"), "StaticText", "Home", &[]),
        ];
        let rows = read(&nodes);
        let names: Vec<&str> = rows.iter().map(|l| l.row.name.as_str()).collect();
        assert_eq!(names, vec!["More", "Home"]);
        assert_eq!(rows[0].row.states, Vec::<String>::new(), "expanded=false is no state");
    }

    #[test]
    fn fix_6851_only_a_link_carries_a_url_and_only_a_heading_a_level() {
        let mut link = node("2", Some("1"), "link", "Docs", &[]);
        link["properties"] = json!([{"name": "url", "value": {"value": "https://example.com/docs"}}]);
        let mut heading = node("3", Some("1"), "heading", "Title", &[]);
        heading["properties"] = json!([{"name": "level", "value": {"value": " 2"}}]);
        let mut image = node("4", Some("1"), "img", "Logo", &[]);
        image["properties"] = json!([{"name": "url", "value": {"value": "https://example.com/a.png"}}, {"name": "level", "value": {"value": 3}}]);
        let mut zero = node("5", Some("1"), "heading", "Zero", &[]);
        zero["properties"] = json!([{"name": "level", "value": {"value": 0}}]);
        let nodes = vec![node("1", None, "RootWebArea", "", &["2", "3", "4", "5"]), link, heading, image, zero];
        let rows = read(&nodes);
        assert_eq!(rows[0].ax_url.as_deref(), Some("https://example.com/docs"));
        assert_eq!(rows[1].ax_level, Some(2), "a decimal string reads");
        assert_eq!((rows[2].ax_url.as_deref(), rows[2].ax_level), (None, None));
        assert_eq!(rows[3].ax_level, None, "level 0 is no level");
    }

    #[test]
    fn fix_8028_a_secret_field_shows_its_handle_and_an_echo_is_masked_out_of_the_locator() {
        let mut masks = Masks::default();
        masks.fields.insert(
            "2".to_owned(),
            Masked {
                shown: Some("[secret sc1]".to_owned()),
                secret: RowSecret { kind: SecretKind::Password, handle: Some("sc1".to_owned()), note: None },
            },
        );
        masks.echoes.push(("hunter2".to_owned(), "[secret sc1]".to_owned()));
        let mut field = node("2", Some("1"), "textbox", "Password", &[]);
        field["value"] = json!({"value": "hunter2"});
        let nodes = vec![
            node("1", None, "RootWebArea", "", &["2", "3"]),
            field,
            node("3", Some("1"), "StaticText", "You typed hunter2", &[]),
        ];
        let rows = lines(&nodes, &masks).expect("within the ceilings");
        assert_eq!(rows[0].row.value.as_deref(), Some("[secret sc1]"));
        assert!(rows[0].masked && rows[0].original.as_deref() == Some("hunter2"));
        assert_eq!(rows[1].row.name, "You typed [secret sc1]");
        let key = row_key(&[], "StaticText", "You typed [secret]");
        assert_eq!(rows[1].row.locator, locator_of(&key, 1), "a locator holds the mark, never the handle");
        assert!(rows.iter().all(|l| !l.row.name.contains("hunter2") && l.row.value.as_deref() != Some("hunter2")));
    }

    #[test]
    fn fix_10330_a_deep_tree_reads_without_recursion_and_a_cycle_ends() {
        let depth = 100_000;
        let mut nodes = vec![node("0", None, "RootWebArea", "", &["1"])];
        for at in 1..depth {
            let child = (at + 1).to_string();
            let kids: Vec<&str> = if at + 1 < depth { vec![child.as_str()] } else { vec!["0"] };
            nodes.push(node(&at.to_string(), Some(&(at - 1).to_string()), "generic", "", &kids));
        }
        nodes.push(node("leaf", Some("1"), "button", "Deep", &[]));
        nodes[1]["childIds"] = json!(["2", "leaf"]);
        let rows = read(&nodes);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].row.name, "Deep");
    }

    #[test]
    fn fix_7717_visible_text_reads_as_rows_of_its_own() {
        let nodes = text_nodes("  Hello   world \n\n Second line ").expect("within the ceiling");
        assert!(has_rows(&nodes));
        let rows = read(&nodes);
        let names: Vec<&str> = rows.iter().map(|l| l.row.name.as_str()).collect();
        assert_eq!(names, vec!["Hello world", "Second line"]);
        assert!(rows.iter().all(|l| l.backend_node.is_none()));
        assert!(!has_rows(&[node("1", None, "generic", "x", &[])]));
    }

    #[test]
    fn a_name_is_clipped_to_200_characters() {
        let long = "é".repeat(250);
        assert_eq!(clip(&long).chars().count(), 201);
        assert!(clip(&long).ends_with('…'));
        assert_eq!(clip(" a \n b "), "a b");
    }

    #[test]
    fn a_tree_past_its_ceilings_is_refused_by_name() {
        let mut nodes = vec![node("0", None, "RootWebArea", "", &["1"])];
        for at in 1..=OUTLINE_SCOPE_DEPTH_CEILING + 1 {
            let child = (at + 1).to_string();
            nodes.push(node(&at.to_string(), Some(&(at - 1).to_string()), "group", "g", &[child.as_str()]));
        }
        assert_eq!(
            lines(&nodes, &Masks::default()).err(),
            Some(OutlineRefused::ScopeDepth { ceiling: OUTLINE_SCOPE_DEPTH_CEILING })
        );
        nodes.truncate(OUTLINE_SCOPE_DEPTH_CEILING + 1);
        assert!(lines(&nodes, &Masks::default()).is_ok(), "at the ceiling it reads");
        let many = vec![Value::Null; OUTLINE_NODES_CEILING + 1];
        assert_eq!(
            lines(&many, &Masks::default()).err(),
            Some(OutlineRefused::Nodes { count: many.len(), ceiling: OUTLINE_NODES_CEILING })
        );
        let mut masks = Masks::default();
        masks.echoes.push(("7".repeat(4096), "[secret sc1]".to_owned()));
        let name = "1 ".repeat(1 << 10);
        let mut wide = vec![node("0", None, "RootWebArea", "", &[])];
        wide.extend((1..=1024).map(|at| node(&at.to_string(), Some("0"), "StaticText", &name, &[])));
        assert!(
            matches!(lines(&wide, &masks), Err(OutlineRefused::Secret(SecretReadTooLarge::EchoWork { .. }))),
            "the work of one read is bound across its nodes, not per node"
        );
        let text = "a".repeat(OUTLINE_TEXT_BYTES_CEILING + 1);
        assert!(matches!(text_nodes(&text), Err(OutlineRefused::TextBytes { .. })));
    }
}
