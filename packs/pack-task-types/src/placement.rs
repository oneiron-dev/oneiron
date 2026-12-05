//! The placement (PORT of old `task_type/placement.rs`): a task is placed once, at spawn, by a routed typed
//! judgment whose options are the live types of the tree in force; the keyword reader is its rule rung and reads
//! alone where no model is in hand. Whatever answers, the law is one: unsure uses the root, and a stamp is always
//! made ("missing is invalid, never untyped").
//!
//! What moved out: the ladder, the dial and the bands are the core's `checkin.decide` and `typed-judgments`'. Until
//! that call reaches a pack (need G9) this module holds the rule rung alone: the typed question, the law on its
//! answer and the hint's chance are not built (NOTES.md says what a next run adds).

use crate::forms::{PlacedBy, Seed, Tree, TypeRef};
use crate::cut;
use crate::tree::ROOT;
use std::collections::BTreeSet;

/// The most options one typed choice offers: `typed-judgments`' own bound (`judge.options.max`, 64), not a key of
/// this pack. The options past it are read as their nearest offered ancestor.
pub const MAX_OPTIONS: usize = 64;
/// The longest node id offered as an option (old: 256 bytes).
pub const MAX_OPTION_BYTES: usize = 256;
/// A ceiling of the code: the most bytes of the label and the spec read for keywords (each). Longer text is read up
/// to it; the words past it are not looked at.
pub const MAX_TEXT_BYTES: usize = 65_536;

/// The rule rung's keywords for each seed (old `SEED_KEYWORDS`, word for word).
const SEED_KEYWORDS: [(Seed, &[&str]); 7] = [
    (Seed::Generate, &["generate", "draft", "write", "create", "compose", "brainstorm"]),
    (Seed::Refine, &["refine", "improve", "polish", "edit", "revise", "rewrite"]),
    (Seed::Solve, &["solve", "fix", "debug", "diagnose", "repair", "resolve"]),
    (Seed::Research, &["research", "investigate", "explore", "survey", "find", "search"]),
    (Seed::Judge, &["judge", "review", "evaluate", "assess", "critique", "score"]),
    (Seed::Build, &["build", "implement", "ship", "develop", "code", "construct"]),
    (Seed::Negotiate, &["negotiate", "persuade", "agree", "settle", "bargain", "convince"]),
];

/// What a placer may look at: the task as the spawner described it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Request<'a> {
    pub label: Option<&'a str>,
    pub spec_text: Option<&'a str>,
    /// A weak prior from a typed surface, never the placement itself.
    pub kind_hint: Option<Seed>,
}

impl Request<'_> {
    /// The label, a space, the spec, in lower case (ASCII), each cut at [`MAX_TEXT_BYTES`] on a character's edge.
    fn haystack(&self) -> String {
        let mut text = String::new();
        if let Some(label) = self.label {
            text.push_str(cut(label, MAX_TEXT_BYTES));
            text.push(' ');
        }
        if let Some(spec) = self.spec_text {
            text.push_str(cut(spec, MAX_TEXT_BYTES));
        }
        text.to_ascii_lowercase()
    }
}

/// What the rule rung read: an offered type, and whether keyword evidence (not only a kind hint) put it there.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RuleRead {
    pub node: String,
    pub evidence: bool,
}

/// The question's options: the live types, the root first and each type after its parent, at most [`MAX_OPTIONS`].
pub fn options(tree: &Tree) -> Vec<String> {
    let mut options = vec![ROOT.to_owned()];
    let mut offered = BTreeSet::from([ROOT.to_owned()]);
    let mut next = 0;
    while next < options.len() && options.len() < MAX_OPTIONS {
        let children: Vec<String> =
            tree.children(&options[next]).into_iter().map(|c| c.node.clone()).filter(|id| id.len() <= MAX_OPTION_BYTES && offered.insert(id.clone())).collect();
        for child in children {
            if options.len() == MAX_OPTIONS {
                break;
            }
            options.push(child);
        }
        next += 1;
    }
    options
}

/// A type as an offered option: a merged-away type reads as the type it merged into, and a type past the offered
/// set as its nearest offered ancestor; the root when nothing on the chain is offered.
pub fn offered(tree: &Tree, node: &str, options: &[String]) -> String {
    let mut at = tree.resolve(node).map(|n| n.node.as_str());
    let mut walked = BTreeSet::new();
    while let Some(id) = at {
        if options.iter().any(|o| o == id) {
            return id.to_owned();
        }
        if !walked.insert(id) {
            break;
        }
        at = tree.node(id).and_then(|n| n.parent.as_deref());
    }
    ROOT.to_owned()
}

fn contains_word(haystack: &str, word: &str) -> bool {
    haystack.split(|ch: char| !ch.is_ascii_alphanumeric()).any(|token| token == word)
}

/// The rule rung's reading: keyword evidence over the label and the spec, carried down into split children whose
/// winner the text names; else a live kind hint; no evidence, or a tie between seeds, reads nothing.
pub fn rule_read(tree: &Tree, request: &Request<'_>, options: &[String]) -> Option<RuleRead> {
    let haystack = request.haystack();
    let mut best: Option<(Seed, usize)> = None;
    let mut tied = false;
    for (seed, keywords) in SEED_KEYWORDS {
        let score = keywords.iter().filter(|k| contains_word(&haystack, k)).count();
        match best {
            Some((_, best_score)) if score == best_score && score > 0 => tied = true,
            Some((_, best_score)) if score <= best_score => {}
            _ if score > 0 => {
                best = Some((seed, score));
                tied = false;
            }
            _ => {}
        }
    }
    if let Some((seed, _)) = best.filter(|_| !tied) {
        let node = descend(tree, seed.word(), &haystack);
        return Some(RuleRead { node: offered(tree, &node, options), evidence: true });
    }
    if let Some(hint) = request.kind_hint
        && tree.node(hint.word()).is_some_and(|n| n.merged_into.is_none())
    {
        return Some(RuleRead { node: offered(tree, hint.word(), options), evidence: false });
    }
    None
}

/// From a seed down through the live split children whose winner the text names as a word, to the deepest.
fn descend(tree: &Tree, seed: &str, haystack: &str) -> String {
    let mut current = seed.to_owned();
    for _ in 0..=tree.nodes.len() {
        let next = tree
            .children(&current)
            .into_iter()
            .find(|child| child.split_winner.as_ref().is_some_and(|w| contains_word(haystack, &w.to_ascii_lowercase())))
            .map(|child| child.node.clone());
        match next {
            Some(child) => current = child,
            None => break,
        }
    }
    current
}

/// The law on the rule rung read alone (no model in hand): keyword evidence places its type; a hint alone or no
/// reading is unsure, and unsure is the root.
pub fn place_by_rule(tree: &Tree, read: Option<&RuleRead>) -> (TypeRef, PlacedBy) {
    match read {
        Some(read) if read.evidence => (tree.type_ref(&read.node), PlacedBy::Rule),
        _ => (tree.root_ref(), PlacedBy::Unsure),
    }
}
