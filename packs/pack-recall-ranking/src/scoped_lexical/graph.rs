//! Only edges with both endpoints shown can affect the order. Reciprocity is tested separately
//! for provenance, explicit links and document mentions, never across those sources.

use super::{Document, Links};
use std::collections::{BTreeMap, BTreeSet};

pub(super) struct Graph {
    pub(super) recip: Vec<BTreeSet<usize>>,
    pub(super) superseded: Vec<bool>,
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
    pub(super) fn new(docs: &[Document], links: &[Links]) -> Self {
        let mut graph = Self {
            recip: vec![BTreeSet::new(); docs.len()],
            superseded: docs.iter().map(retired).collect(),
        };
        graph.provenance(docs, links);
        graph.fields(docs);
        graph.mentions(docs);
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
        let mut ids: BTreeMap<String, Vec<usize>> = BTreeMap::new();
        for (i, doc) in docs.iter().enumerate() {
            if !doc.id.is_empty() {
                ids.entry(doc.id.to_lowercase()).or_default().push(i);
            }
        }
        let mut forward = BTreeSet::new();
        let mut back = BTreeSet::new();
        for (i, doc) in docs.iter().enumerate() {
            let targets = |name: &str| {
                doc.row
                    .fields
                    .get(name)
                    .into_iter()
                    .flat_map(|s| s.split(|c: char| c.is_whitespace() || matches!(c, ',' | ';')))
                    .filter_map(|s| ids.get(&s.to_lowercase()))
                    .flatten()
                    .copied()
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
