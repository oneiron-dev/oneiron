//! Only edges with both endpoints shown can affect the order. Reciprocity is tested separately
//! for provenance, explicit links and document mentions, never across those sources.

use super::{Document, Links};
use core_pack_api::rows::scope::Place;
use std::collections::{BTreeMap, BTreeSet};

pub(super) struct Graph {
    pub(super) recip: Vec<BTreeSet<usize>>,
    pub(super) superseded: Vec<bool>,
}

/// Deterministic visible-only link target resolver: exact lowercase `qualified_id`, then
/// same-`Place` lowercase `doc.id`, then globally unique bare `doc.id`.
pub(super) struct LinkIndex {
    by_qualified: BTreeMap<String, Vec<usize>>,
    by_place_id: BTreeMap<(Place, String), Vec<usize>>,
    by_bare: BTreeMap<String, Vec<usize>>,
}

impl LinkIndex {
    pub(super) fn new(docs: &[Document]) -> Self {
        let mut by_qualified: BTreeMap<String, Vec<usize>> = BTreeMap::new();
        let mut by_place_id: BTreeMap<(Place, String), Vec<usize>> = BTreeMap::new();
        let mut by_bare: BTreeMap<String, Vec<usize>> = BTreeMap::new();
        for (i, doc) in docs.iter().enumerate() {
            if !doc.qualified_id.is_empty() {
                by_qualified
                    .entry(doc.qualified_id.to_lowercase())
                    .or_default()
                    .push(i);
            }
            if !doc.id.is_empty() {
                let id = doc.id.to_lowercase();
                by_place_id
                    .entry((doc.row.place, id.clone()))
                    .or_default()
                    .push(i);
                by_bare.entry(id).or_default().push(i);
            }
        }
        Self {
            by_qualified,
            by_place_id,
            by_bare,
        }
    }

    pub(super) fn resolve(&self, place: Place, tok: &str) -> &[usize] {
        if tok.is_empty() {
            return &[];
        }
        if let Some(targets) = self.by_qualified.get(tok) {
            return targets;
        }
        if let Some(targets) = self.by_place_id.get(&(place, tok.to_owned())) {
            return targets;
        }
        if let Some(targets) = self.by_bare.get(tok)
            && targets.len() == 1
        {
            return targets;
        }
        &[]
    }
}

pub(super) fn split_link_tokens(value: &str) -> impl Iterator<Item = &str> {
    value
        .split(|c: char| c.is_whitespace() || matches!(c, ',' | ';'))
        .map(str::trim)
        .filter(|s| !s.is_empty())
}

fn retired(doc: &Document) -> bool {
    let field = |name: &str| {
        doc.row
            .fields
            .get(name)
            .map(|s| s.trim().to_ascii_lowercase())
    };
    matches!(field("superseded").as_deref(), Some("true" | "1" | "yes"))
        || matches!(
            field("status").as_deref(),
            Some("superseded" | "deprecated" | "replaced" | "obsolete")
        )
}

fn mentions(text: &str, id: &str) -> bool {
    let joined = |c: char| c.is_alphanumeric() || matches!(c, '-' | '_');
    text.match_indices(id)
        .any(|(at, _)| !text[..at].ends_with(joined) && !text[at + id.len()..].starts_with(joined))
}

impl Graph {
    pub(super) fn new(docs: &[Document], links: &[Links], allow_text_mentions: bool) -> Self {
        let mut graph = Self {
            recip: vec![BTreeSet::new(); docs.len()],
            superseded: docs.iter().map(retired).collect(),
        };
        graph.provenance(docs, links);
        graph.fields(docs);
        if allow_text_mentions {
            graph.mentions(docs);
        }
        graph
    }

    fn pair(&mut self, i: usize, j: usize) {
        if i != j {
            self.recip[i].insert(j);
            self.recip[j].insert(i);
        }
    }

    fn provenance(&mut self, docs: &[Document], links: &[Links]) {
        let numbers: BTreeMap<_, _> = docs
            .iter()
            .enumerate()
            .map(|(i, doc)| (doc.row.n, i))
            .collect();
        let mut edges = BTreeSet::new();
        for link in links {
            let Some(&i) = numbers.get(&link.n) else {
                continue;
            };
            if let Some(&old) = link.supersedes.and_then(|n| numbers.get(&n)) {
                self.superseded[old] = true;
            }
            for &j in link.written_from.iter().filter_map(|n| numbers.get(n)) {
                if edges.contains(&(j, i)) {
                    self.pair(i, j);
                }
                edges.insert((i, j));
            }
        }
    }

    fn fields(&mut self, docs: &[Document]) {
        const EXPLICIT_FIELDS: [&str; 5] =
            ["links", "references", "links_to", "backlinks", "supersedes"];
        if !docs.iter().any(|doc| {
            EXPLICIT_FIELDS
                .iter()
                .any(|field| doc.row.fields.contains_key(*field))
        }) {
            return;
        }
        let index = LinkIndex::new(docs);
        let mut forward = BTreeSet::new();
        let mut back = BTreeSet::new();
        for (i, doc) in docs.iter().enumerate() {
            let targets = |name: &str| {
                doc.row
                    .fields
                    .get(name)
                    .into_iter()
                    .flat_map(|s| split_link_tokens(s))
                    .flat_map(|raw| {
                        let tok = raw.to_lowercase();
                        index.resolve(doc.row.place, &tok).iter().copied()
                    })
            };
            for field in ["links", "references", "links_to"] {
                forward.extend(targets(field).map(|j| (i, j)));
            }
            back.extend(targets("backlinks").map(|j| (i, j)));
            for old in targets("supersedes") {
                self.superseded[old] = true;
            }
        }
        for &(i, j) in &forward {
            if forward.contains(&(j, i)) || back.contains(&(j, i)) {
                self.pair(i, j);
            }
        }
    }

    fn mentions(&mut self, docs: &[Document]) {
        let named: Vec<_> = docs
            .iter()
            .enumerate()
            .filter(|(_, doc)| doc.id.chars().nth(2).is_some())
            .map(|(i, doc)| (i, doc.id.to_lowercase(), doc.row.text.to_lowercase()))
            .collect();
        for (at, (i, id, text)) in named.iter().enumerate() {
            for (j, other, body) in &named[..at] {
                if mentions(text, other) && mentions(body, id) {
                    self.pair(*i, *j);
                }
            }
        }
    }
}
