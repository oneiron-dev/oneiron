//! L3: the symbols of a tree, each held by two cursors in its document, the edges between them, and what a change of
//! one reaches.
//!
//! A symbol's anchor is its FIRST and its LAST character, not an offset: an edit above moves it, an edit inside widens
//! it, and a rename of the file or of the function leaves it where it was. Its span is read from the document at any
//! version; no offset is kept.
//!
//! An edge is found by name: the nearest place a name can mean is asked first (the file, then what the file imports,
//! then the whole tree), and where several symbols fit equally well the edge goes to each, `among` how many.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use core_base::fingerprint::{Id, Purpose};
use core_rows::document::{DocumentRead, TextCursor, Version};
use core_rows::memory::EntityId;

use super::syntax::{Item, ItemKind, Language, Source, TokenKind, language_of};
use crate::code_weave::weave::{CodeWeave, Entry, FrontierId, WeaveError, Woven};

core_base::typed_id!(
    /// A symbol: its document, its kind, the name it was found under and its place among those of the same name.
    pub SymbolId, "code.symbol"
);

/// The stretch of a document a symbol stands on, by the cursors of its first and last character.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Anchor {
    pub file: EntityId,
    first: TextCursor,
    last: TextCursor,
}

impl Anchor {
    /// Holds the characters `from..to` of a read document; `None` for an empty stretch.
    pub fn of(file: EntityId, read: &DocumentRead, from: usize, to: usize) -> Option<Anchor> {
        (from < to && to <= read.places.len()).then(|| Anchor {
            file,
            first: read.cursor(from + 1),
            last: read.cursor(to),
        })
    }

    /// The characters it stands on at a version (`None`: as the document stands), or `None` when nothing of it is left.
    pub fn span(&self, weave: &CodeWeave, at: Option<&Version>) -> Option<(usize, usize)> {
        let read = weave.read(self.file, at)?;
        // A first character that is gone leaves its place: what follows it is the first one now.
        let stands = self
            .first
            .after
            .and_then(|first| read.places.iter().position(|place| *place == first));
        let from = match stands {
            Some(at) => at,
            None => weave.cursor_offset(self.file, at, &self.first)?,
        };
        let to = weave.cursor_offset(self.file, at, &self.last)?;
        (from < to).then_some((from, to))
    }

    /// The text it stands on at a version.
    pub fn text(&self, weave: &CodeWeave, at: Option<&Version>) -> Option<String> {
        let (from, to) = self.span(weave, at)?;
        Some(
            weave
                .read(self.file, at)?
                .text
                .chars()
                .skip(from)
                .take(to - from)
                .collect(),
        )
    }
}

#[derive(Clone, Debug)]
pub struct Symbol {
    pub id: SymbolId,
    pub path: String,
    pub kind: ItemKind,
    pub name: String,
    pub qualified: String,
    pub owner: Option<String>,
    /// `None` for a file nobody edited in the vault: it has no document to hold on to.
    pub anchor: Option<Anchor>,
    /// Where it stood when the graph was read, in lines from 1, both ends in.
    pub lines: (usize, usize),
}

/// A file, or a symbol in one.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Node {
    File(String),
    Symbol(SymbolId),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum EdgeKind {
    /// A file or an item holds an item.
    Defines,
    /// A file takes another file, or a symbol of it.
    Imports,
    Calls,
    /// A name is used and not called: a type, a constant, a function handed on.
    Refs,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Edge {
    pub from: Node,
    pub to: Node,
    pub kind: EdgeKind,
    /// How many symbols the name could have meant: 1 is certain as far as names go.
    pub among: usize,
}

#[derive(Debug, Default)]
pub struct CodeGraph {
    symbols: BTreeMap<SymbolId, Symbol>,
    edges: BTreeMap<(Node, Node, EdgeKind), usize>,
}

/// One file as read for the graph.
struct Read<'a> {
    path: &'a str,
    source: Source<'a>,
    items: Vec<Item>,
    ids: Vec<Option<SymbolId>>,
    /// Each name the file imports: the name it has here, the name it has there, and the file, when that is in the tree.
    imports: Vec<(String, String, Option<&'a str>)>,
}

impl CodeGraph {
    /// Reads the graph of a frontier: every Rust and script file of it.
    pub fn of_frontier(weave: &CodeWeave, frontier: FrontierId) -> Woven<CodeGraph> {
        let entries = weave.frontier(frontier)?.entries;
        let mut texts: Vec<(&str, Language, String, Option<(EntityId, DocumentRead)>)> = Vec::new();
        for (path, entry) in &entries {
            let Some(language) = language_of(path) else {
                continue;
            };
            match entry {
                Entry::Document { file, version, .. } => {
                    let read = weave
                        .read(*file, Some(version))
                        .ok_or(WeaveError::Unreadable("a pinned version"))?;
                    texts.push((path, language, read.text.clone(), Some((*file, read))));
                }
                Entry::Bytes { .. } => {
                    if let Ok(text) = String::from_utf8(weave.bytes_of(entry)?) {
                        texts.push((path, language, text, None));
                    }
                }
            }
        }
        let mut graph = CodeGraph::default();
        let mut files: Vec<Read<'_>> = Vec::new();
        for (path, language, text, document) in &texts {
            let source = Source::read(text, *language);
            let items = source.items();
            let ids = graph.define(path, &source, &items, document.as_ref());
            files.push(Read {
                path,
                source,
                items,
                ids,
                imports: Vec::new(),
            });
        }
        let paths: BTreeSet<&str> = texts.iter().map(|(path, ..)| *path).collect();
        for file in &mut files {
            file.imports = imports(file, &paths);
        }
        graph.connect(&files);
        Ok(graph)
    }

    /// The symbols of a file, with who holds whom.
    fn define(
        &mut self,
        path: &str,
        source: &Source<'_>,
        items: &[Item],
        document: Option<&(EntityId, DocumentRead)>,
    ) -> Vec<Option<SymbolId>> {
        // Byte offsets to characters, once for the file.
        let starts: Vec<usize> = source.text.char_indices().map(|(at, _)| at).collect();
        let character = |byte: usize| starts.partition_point(|start| *start < byte);
        let mut seen: BTreeMap<(ItemKind, &str), u64> = BTreeMap::new();
        let mut ids: Vec<Option<SymbolId>> = Vec::new();
        for item in items {
            if item.kind == ItemKind::Import {
                ids.push(None);
                continue;
            }
            let number = seen.entry((item.kind, &item.qualified)).or_default();
            let of = document.map_or_else(
                || Id::of(Purpose::new("code.symbol.path"), &[path.as_bytes()]),
                |(file, _)| file.0,
            );
            let id = SymbolId::of(&[
                &of.to_stored(),
                format!("{:?}", item.kind).as_bytes(),
                item.qualified.as_bytes(),
                &number.to_le_bytes(),
            ]);
            *number += 1;
            let anchor = document.and_then(|(file, read)| {
                Anchor::of(*file, read, character(item.from), character(item.to))
            });
            self.symbols.insert(
                id,
                Symbol {
                    id,
                    path: path.to_owned(),
                    kind: item.kind,
                    name: item.name.clone(),
                    qualified: item.qualified.clone(),
                    owner: item.owner.clone(),
                    anchor,
                    lines: (source.line(item.from), source.line(item.to - 1)),
                },
            );
            let holder = item
                .holder
                .and_then(|holder| ids[holder])
                .map_or_else(|| Node::File(path.to_owned()), Node::Symbol);
            self.edge(holder, Node::Symbol(id), EdgeKind::Defines, 1);
            ids.push(Some(id));
        }
        ids
    }

    fn edge(&mut self, from: Node, to: Node, kind: EdgeKind, among: usize) {
        if from != to {
            let held = self.edges.entry((from, to, kind)).or_insert(among);
            *held = among.min(*held);
        }
    }

    fn connect(&mut self, files: &[Read<'_>]) {
        let mut named: BTreeMap<String, Vec<SymbolId>> = BTreeMap::new();
        for symbol in self
            .symbols
            .values()
            .filter(|symbol| symbol.kind != ItemKind::Impl)
        {
            named
                .entry(symbol.name.clone())
                .or_default()
                .push(symbol.id);
        }
        for file in files {
            let here = Node::File(file.path.to_owned());
            for (_, name, from) in &file.imports {
                let Some(from) = from else { continue };
                self.edge(
                    here.clone(),
                    Node::File((*from).to_owned()),
                    EdgeKind::Imports,
                    1,
                );
                let taken: Vec<SymbolId> = named
                    .get(name)
                    .into_iter()
                    .flatten()
                    .copied()
                    .filter(|id| self.symbols[id].path == *from && self.symbols[id].owner.is_none())
                    .collect();
                for id in &taken {
                    self.edge(
                        here.clone(),
                        Node::Symbol(*id),
                        EdgeKind::Imports,
                        taken.len(),
                    );
                }
            }
            // The innermost item of each token: items come holder first, so the last one that holds it.
            let mut within: Vec<Option<usize>> = vec![None; file.source.tokens.len()];
            for (at, item) in file.items.iter().enumerate() {
                let from = file
                    .source
                    .tokens
                    .partition_point(|token| token.from < item.from);
                let to = file
                    .source
                    .tokens
                    .partition_point(|token| token.to <= item.to);
                within[from..to].fill(Some(at));
            }
            for at in 0..file.source.tokens.len() {
                let holder = within[at];
                if file.source.kind(at) != Some(TokenKind::Word)
                    || holder.is_some_and(|holder| own_name(&file.items[holder], at))
                {
                    continue;
                }
                let (kind, found) = self.meant(file, at, &named, holder);
                let from = holder
                    .and_then(|holder| file.ids[holder])
                    .map_or_else(|| here.clone(), Node::Symbol);
                for id in &found {
                    self.edge(from.clone(), Node::Symbol(*id), kind, found.len());
                }
            }
        }
    }

    /// What the name at a token can mean, by the nearest place that has it.
    fn meant(
        &self,
        file: &Read<'_>,
        at: usize,
        named: &BTreeMap<String, Vec<SymbolId>>,
        holder: Option<usize>,
    ) -> (EdgeKind, Vec<SymbolId>) {
        let source = &file.source;
        let (name, before) = (
            source.word(at),
            at.checked_sub(1).map_or("", |at| source.word(at)),
        );
        let turbofish = (source.word(at + 1) == "::")
            .then(|| source.after_angles(at + 2))
            .flatten();
        let next = turbofish
            .or_else(|| source.after_angles(at + 1))
            .unwrap_or(at + 1);
        let called = source.word(next) == "("
            || (source.word(at + 1) == "!" && ["(", "[", "{"].contains(&source.word(at + 2)));
        let kind = if called {
            EdgeKind::Calls
        } else {
            EdgeKind::Refs
        };
        let owner_word = match (before, at.checked_sub(2)) {
            ("::", Some(at)) => Some(source.word(at)),
            (".", Some(at)) if ["self", "this", "Self"].contains(&source.word(at)) => Some("Self"),
            _ => None,
        };
        let own = holder.and_then(|holder| file.items[holder].owner.as_deref());
        let owner = match owner_word {
            Some("Self" | "self" | "this") => own,
            other => other,
        };
        // The name a file gives to what it imports, turned back into the name it has where it is made.
        let import = file.imports.iter().find(|(here, ..)| here == name);
        let wanted = match import {
            Some((_, there, _)) if before != "." && before != "::" => there.as_str(),
            _ => name,
        };
        let Some(all) = named.get(wanted) else {
            return (kind, Vec::new());
        };
        let method = before == "." || before == "?.";
        let fits = |id: &&SymbolId| {
            let symbol = &self.symbols[*id];
            match (&symbol.owner, symbol.kind) {
                // A method is named after a dot, or after its type.
                (
                    Some(of),
                    ItemKind::Method | ItemKind::Constant | ItemKind::Function | ItemKind::Type,
                ) => {
                    if owner.is_some() {
                        owner == Some(of)
                    } else {
                        method && called
                    }
                }
                _ => {
                    !method
                        && (owner_word.is_none()
                            || owner_word != Some("Self") && self.module_fits(symbol, owner_word))
                }
            }
        };
        let fitting: Vec<SymbolId> = all.iter().filter(fits).copied().collect();
        let in_file = |path: &str| {
            fitting
                .iter()
                .copied()
                .filter(|id| self.symbols[id].path == path)
                .collect::<Vec<_>>()
        };
        let near = in_file(file.path);
        if !near.is_empty() {
            return (kind, near);
        }
        for path in import
            .into_iter()
            .chain(file.imports.iter())
            .filter_map(|(.., from)| *from)
        {
            let taken = in_file(path);
            if !taken.is_empty() {
                return (kind, taken);
            }
        }
        // A plain name that is neither here nor imported is somebody else's, unless it is written with its module.
        if !method && owner_word.is_none() {
            return (kind, Vec::new());
        }
        (kind, fitting)
    }

    /// Whether `module::name` can mean a symbol: the module is its file, its folder or what holds it.
    fn module_fits(&self, symbol: &Symbol, module: Option<&str>) -> bool {
        let Some(module) = module.filter(|module| !["crate", "super", "self"].contains(module))
        else {
            return true;
        };
        let stem = symbol
            .path
            .rsplit_once('.')
            .map_or(symbol.path.as_str(), |(stem, _)| stem);
        let named = stem
            .rsplit('/')
            .find(|part| !["mod", "index", "lib", "main"].contains(part));
        named == Some(module) || symbol.qualified.rsplit("::").nth(1) == Some(module)
    }

    pub fn symbols(&self) -> impl Iterator<Item = &Symbol> {
        self.symbols.values()
    }

    pub fn symbol(&self, id: SymbolId) -> Option<&Symbol> {
        self.symbols.get(&id)
    }

    /// The one symbol of this whole name in a file, or `None` when there is none or more than one.
    pub fn named(&self, path: &str, qualified: &str) -> Option<&Symbol> {
        let mut found = self
            .symbols
            .values()
            .filter(|symbol| symbol.path == path && symbol.qualified == qualified);
        found.next().filter(|_| found.next().is_none())
    }

    pub fn edges(&self) -> Vec<Edge> {
        self.edges
            .iter()
            .map(|((from, to, kind), among)| Edge {
                from: from.clone(),
                to: to.clone(),
                kind: *kind,
                among: *among,
            })
            .collect()
    }

    fn file_of<'n>(&'n self, node: &'n Node) -> &'n str {
        match node {
            Node::File(path) => path,
            Node::Symbol(id) => self.symbols.get(id).map_or("", |symbol| &symbol.path),
        }
    }

    /// What a change of `changed` reaches: everything that uses it, directly or through others, and how near it is.
    pub fn impact(&self, changed: &[SymbolId]) -> Impact {
        // Who uses each node: the edges turned round. What merely holds it is not said to use it.
        let mut users: BTreeMap<&Node, Vec<(&Node, EdgeKind)>> = BTreeMap::new();
        for (from, to, kind) in self
            .edges
            .keys()
            .filter(|(.., kind)| *kind != EdgeKind::Defines)
        {
            users.entry(to).or_default().push((from, *kind));
        }
        let starts: Vec<Node> = changed
            .iter()
            .filter(|id| self.symbols.contains_key(id))
            .map(|id| Node::Symbol(*id))
            .collect();
        let chains = |starts: &[Node], follows: &[EdgeKind]| {
            let mut came: BTreeMap<Node, Option<Node>> =
                starts.iter().map(|start| (start.clone(), None)).collect();
            let (mut waits, mut order): (VecDeque<Node>, Vec<Node>) =
                (starts.iter().cloned().collect(), Vec::new());
            while let Some(node) = waits.pop_front() {
                for (user, _) in users
                    .get(&node)
                    .into_iter()
                    .flatten()
                    .filter(|(_, kind)| follows.contains(kind))
                {
                    if !came.contains_key(*user) {
                        came.insert((*user).clone(), Some(node.clone()));
                        waits.push_back((*user).clone());
                        order.push((*user).clone());
                    }
                }
            }
            // Each chain from the change to the node it reaches; breadth first, so none is shorter.
            order
                .into_iter()
                .map(|node| {
                    let mut chain = vec![node];
                    while let Some(Some(before)) = came.get(&chain[chain.len() - 1]) {
                        chain.push(before.clone());
                    }
                    chain.reverse();
                    chain
                })
                .collect::<Vec<_>>()
        };
        let calls = chains(&starts, &[EdgeKind::Calls, EdgeKind::Refs]);
        let homes: BTreeSet<Node> = starts
            .iter()
            .map(|node| Node::File(self.file_of(node).to_owned()))
            .collect();
        let imports = chains(&homes.into_iter().collect::<Vec<_>>(), &[EdgeKind::Imports]);
        let symbols: BTreeSet<SymbolId> = calls
            .iter()
            .filter_map(|chain| match chain.last() {
                Some(Node::Symbol(id)) => Some(*id),
                _ => None,
            })
            .collect();
        // A file is reached by a symbol of it, by its loose code, or by taking the changed symbol by name.
        let takes = starts
            .iter()
            .filter_map(|start| users.get(start))
            .flatten()
            .filter(|(_, kind)| *kind == EdgeKind::Imports)
            .map(|(user, _)| *user);
        let reached = calls.iter().filter_map(|chain| chain.last()).chain(takes);
        let files = reached
            .map(|node| self.file_of(node).to_owned())
            .filter(|path| !path.is_empty())
            .collect();
        let ranked = self.push(&starts, PushSettings::default()).ranked(&starts);
        Impact {
            symbols,
            files,
            calls,
            imports,
            ranked,
        }
    }

    /// Personalised PageRank from `starts` over who uses whom, by forward push: mass moves only where enough waits, so
    /// the work is bounded by `1 / (left * stop)` whatever the size of the tree.
    pub fn push(&self, starts: &[Node], settings: PushSettings) -> Pushed {
        let out = self.users_weighed(settings.same_file);
        let mut pushed = Pushed {
            rank: BTreeMap::new(),
            waiting: BTreeMap::new(),
            pushes: 0,
        };
        let share = 1.0 / starts.len().max(1) as f64;
        starts
            .iter()
            .for_each(|start| *pushed.waiting.entry(start.clone()).or_default() += share);
        let mut queue: VecDeque<Node> = starts.iter().cloned().collect();
        while let Some(node) = queue.pop_front() {
            let waits = pushed.waiting.get(&node).copied().unwrap_or(0.0);
            let users = out.get(&node).map_or(&[][..], Vec::as_slice);
            if waits < settings.enough * users.len().max(1) as f64 {
                continue;
            }
            pushed.pushes += 1;
            pushed.waiting.insert(node.clone(), 0.0);
            // Nobody uses it: the walk ends here with all it carries.
            let stays = if users.is_empty() {
                waits
            } else {
                settings.stop * waits
            };
            *pushed.rank.entry(node).or_default() += stays;
            for (user, weight) in users {
                let held = pushed.waiting.entry(user.clone()).or_default();
                *held += (waits - stays) * weight;
                if *held
                    >= settings.enough * out.get(user).map_or(1, |users| users.len().max(1)) as f64
                {
                    queue.push_back(user.clone());
                }
            }
        }
        pushed
    }

    /// For each node, who uses it, with weights that sum to 1. A call says more than a mention, a name that could mean
    /// several symbols says less, and a user in the same file says `same_file` times as much.
    pub(in crate::code_weave) fn users_weighed(
        &self,
        same_file: f64,
    ) -> BTreeMap<Node, Vec<(Node, f64)>> {
        let mut out: BTreeMap<Node, BTreeMap<Node, f64>> = BTreeMap::new();
        for ((from, to, kind), among) in &self.edges {
            let says = match kind {
                EdgeKind::Defines => continue,
                EdgeKind::Calls => 1.0,
                EdgeKind::Refs => 0.6,
                EdgeKind::Imports => 0.3,
            };
            let near = if self.file_of(from) == self.file_of(to) {
                same_file
            } else {
                1.0
            };
            *out.entry(to.clone())
                .or_default()
                .entry(from.clone())
                .or_default() += says * near / *among as f64;
        }
        out.into_iter()
            .map(|(node, users)| {
                let total: f64 = users.values().sum();
                (
                    node,
                    users
                        .into_iter()
                        .map(|(user, weight)| (user, weight / total))
                        .collect(),
                )
            })
            .collect()
    }
}

#[derive(Clone, Copy, Debug)]
pub struct PushSettings {
    /// The share of a walk that stops at each node.
    pub stop: f64,
    /// A node is pushed while this much waits at it for each of its users.
    pub enough: f64,
    /// How much more a user in the same file counts.
    pub same_file: f64,
}

impl Default for PushSettings {
    fn default() -> PushSettings {
        PushSettings {
            stop: 0.15,
            enough: 1e-6,
            same_file: 1.5,
        }
    }
}

/// What a push left: the rank of each node, and the mass that still waits. Together they are always 1.
#[derive(Clone, Debug)]
pub struct Pushed {
    pub rank: BTreeMap<Node, f64>,
    pub waiting: BTreeMap<Node, f64>,
    pub pushes: usize,
}

impl Pushed {
    fn ranked(&self, starts: &[Node]) -> Vec<(Node, f64)> {
        let mut ranked: Vec<(Node, f64)> = self
            .rank
            .iter()
            .filter(|(node, _)| !starts.contains(node))
            .map(|(node, rank)| (node.clone(), *rank))
            .collect();
        ranked.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        ranked
    }
}

#[derive(Clone, Debug)]
pub struct Impact {
    /// Every symbol that uses a changed one, directly or through others.
    pub symbols: BTreeSet<SymbolId>,
    /// The files those stand in, and those that take a changed symbol by name.
    pub files: BTreeSet<String>,
    /// For each node reached by use, a shortest chain from the changed symbol to it, the nearest first.
    pub calls: Vec<Vec<Node>>,
    /// The same over files and what they import.
    pub imports: Vec<Vec<Node>>,
    /// The nodes by how much of the change reaches them, the most first.
    pub ranked: Vec<(Node, f64)>,
}

/// Whether a token is the name an item gives itself, or a part of an import: neither uses anything.
fn own_name(item: &Item, at: usize) -> bool {
    item.kind == ItemKind::Import || (item.kind != ItemKind::Impl && item.head.0 + 1 == at)
}

/// What a file imports, with the file of the tree each name comes from.
fn imports<'a>(
    file: &Read<'a>,
    paths: &BTreeSet<&'a str>,
) -> Vec<(String, String, Option<&'a str>)> {
    let source = &file.source;
    let mut found = Vec::new();
    for item in file
        .items
        .iter()
        .filter(|item| item.kind == ItemKind::Import)
    {
        let (from, to) = item.head;
        if source.language == Language::Rust {
            let mut names = Vec::new();
            rust_uses(source, from + 1, to, &mut Vec::new(), &mut names);
            for (path, here) in names {
                let (Some(there), module) =
                    (path.last().cloned(), &path[..path.len().saturating_sub(1)])
                else {
                    continue;
                };
                // `use a::b`: b in the file a, or the file b itself.
                let home = rust_file(module, paths).or_else(|| rust_file(&path, paths));
                found.push((here, there, home));
            }
        } else {
            let Some(at) = (from..to)
                .rev()
                .find(|at| source.kind(*at) == Some(TokenKind::Text))
            else {
                continue;
            };
            let home = script_file(file.path, source.word(at).trim_matches(['"', '\'']), paths);
            let mut names = 0;
            let mut word = from + 1;
            while word < at {
                let (name, next) = (source.word(word), source.word(word + 1));
                let skip = source.kind(word) != Some(TokenKind::Word)
                    || ["from", "type"].contains(&name)
                        && source.kind(word + 1) != Some(TokenKind::Sign);
                if !skip && next == "as" {
                    found.push((source.word(word + 2).to_owned(), name.to_owned(), home));
                    (names, word) = (names + 1, word + 2);
                } else if !skip {
                    found.push((name.to_owned(), name.to_owned(), home));
                    names += 1;
                }
                word += 1;
            }
            if names == 0 {
                // `import "./a"`, `export * from "./a"`: the file, no name of it.
                found.push((String::new(), String::new(), home));
            }
        }
    }
    found
}

/// The paths a `use` names, each with the name it has in this file.
fn rust_uses(
    source: &Source<'_>,
    mut at: usize,
    to: usize,
    path: &mut Vec<String>,
    found: &mut Vec<(Vec<String>, String)>,
) {
    let held = path.len();
    while at < to {
        match source.word(at) {
            "::" => {}
            "{" => {
                let end = source.after(at);
                rust_uses(source, at + 1, end - 1, path, found);
                path.truncate(held);
                at = end;
                continue;
            }
            "," => path.truncate(held),
            "as" => {
                if let Some((_, here)) = found.last_mut() {
                    *here = source.word(at + 1).to_owned();
                }
                at += 2;
                continue;
            }
            word => {
                path.push(word.to_owned());
                // A name ends its path where no `::` follows.
                if source.word(at + 1) != "::" {
                    if word == "self" {
                        path.pop();
                    }
                    let here = path.last().cloned().unwrap_or_default();
                    found.push((path.clone(), here));
                }
            }
        }
        at += 1;
    }
}

/// The file of a module's path: the one whose own path ends with the most of it.
fn rust_file<'a>(module: &[String], paths: &BTreeSet<&'a str>) -> Option<&'a str> {
    let names: Vec<&str> = module
        .iter()
        .map(String::as_str)
        .filter(|name| !["crate", "super", "self"].contains(name))
        .collect();
    let last = names.last()?;
    let fits = |path: &str| {
        let stem = path.strip_suffix(".rs")?;
        let parts: Vec<&str> = stem
            .strip_suffix("/mod")
            .unwrap_or(stem)
            .split('/')
            .collect();
        (parts.last() == Some(last)).then(|| {
            parts
                .iter()
                .rev()
                .zip(names.iter().rev())
                .take_while(|(part, name)| part == name)
                .count()
        })
    };
    let best = paths
        .iter()
        .filter_map(|path| Some((fits(path)?, *path)))
        .collect::<Vec<_>>();
    let most = best.iter().map(|(held, _)| *held).max()?;
    let mut of_most = best.into_iter().filter(|(held, _)| *held == most);
    let (_, path) = of_most.next()?;
    // Two files fit equally well: neither is taken.
    of_most.next().is_none().then_some(path)
}

/// The file a script's `./path` names.
fn script_file<'a>(of: &str, named: &str, paths: &BTreeSet<&'a str>) -> Option<&'a str> {
    if !named.starts_with('.') {
        return None;
    }
    let mut parts: Vec<&str> = of.split('/').collect();
    parts.pop();
    for part in named.split('/') {
        match part {
            "." | "" => {}
            ".." => {
                parts.pop()?;
            }
            part => parts.push(part),
        }
    }
    let stem = parts.join("/");
    let bare = ["js", "jsx", "mjs", "cjs"]
        .iter()
        .find_map(|end| stem.strip_suffix(end)?.strip_suffix('.'))
        .unwrap_or(&stem);
    let ends = ["ts", "tsx", "mts", "cts", "js", "jsx", "mjs", "cjs"];
    let tries = [stem.clone()]
        .into_iter()
        .chain(ends.iter().map(|end| format!("{bare}.{end}")))
        .chain(ends.iter().map(|end| format!("{stem}/index.{end}")));
    tries
        .into_iter()
        .find_map(|path| paths.get(path.as_str()).copied())
}
