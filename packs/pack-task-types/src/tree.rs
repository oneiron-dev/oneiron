//! The tree's vocabulary and its upkeep rules, values in and values out (PORT of old `task_type/mod.rs`,
//! `task_type/split.rs`, `task_type/promote.rs`). "Types split when their tasks disagree on a decision and merge
//! when siblings agree, never by topic."
//!
//! What moved out: the counts (receipts, decision wins, held-out runs) are not kept in the tree. They are
//! attribution's rows; a proposal names them, the body counts the rows it is given, and these rules judge the counts
//! (`// CHOICE[split-evidence]`). A threshold is a Setting's value, handed in.

use crate::forms::{AuthoredType, Axis, Node, Promotion, Scope, Seed, Tree, TypeRef, Version};
use core_pack_api::base::register::Name;
use core_pack_api::base::fingerprint::{Id, Purpose};
use std::collections::{BTreeMap, BTreeSet};

/// The root's node id: every unsure placement lands here.
pub const ROOT: &str = "root";
/// The version the seeded tree starts at.
pub const SEEDED_VERSION: u64 = 1;
/// The fingerprint's purpose of a type's id ([`type_id`]).
pub const TYPE_PURPOSE: Purpose = Purpose::new("tasktype.type");
/// The fingerprint's purpose of a version's mark.
pub const VERSION_PURPOSE: Purpose = Purpose::new("tasktype.version");
/// The fingerprint's purpose of a split child's node id.
pub const SPLIT_CHILD_PURPOSE: Purpose = Purpose::new("tasktype.split_child");
/// A ceiling of the code, not a policy: the most types one tree holds, and so the longest chain a read walks. It
/// keeps a stored tree that a peer wrote from making a walk run on.
pub const MAX_NODES: usize = 4096;
/// A ceiling of the code: the most bytes of a winner's name or a node id handed in.
pub const MAX_NAME_BYTES: usize = 256;

/// Why a change was refused: the rule, and the key that would let it in when one would.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Refused {
    pub rule: &'static str,
    pub key: Option<&'static str>,
}

fn refused(rule: &'static str) -> Refused {
    Refused { rule, key: None }
}

impl Seed {
    pub const ALL: [Seed; 7] = [Seed::Generate, Seed::Refine, Seed::Solve, Seed::Research, Seed::Judge, Seed::Build, Seed::Negotiate];

    /// The seed's node id and word.
    pub const fn word(self) -> &'static str {
        match self {
            Seed::Generate => "generate",
            Seed::Refine => "refine",
            Seed::Solve => "solve",
            Seed::Research => "research",
            Seed::Judge => "judge",
            Seed::Build => "build",
            Seed::Negotiate => "negotiate",
        }
    }
}

impl Axis {
    pub const ALL: [Axis; 3] = [Axis::WinningPattern, Axis::WinningModel, Axis::TrustedCritic];

    pub const fn word(self) -> &'static str {
        match self {
            Axis::WinningPattern => "winning_pattern",
            Axis::WinningModel => "winning_model",
            Axis::TrustedCritic => "trusted_critic",
        }
    }

    /// The decision's short word, as a split child's id spells it (old `SplitDecision`).
    pub const fn decision(self) -> &'static str {
        match self {
            Axis::WinningPattern => "pattern",
            Axis::WinningModel => "model",
            Axis::TrustedCritic => "critic",
        }
    }
}

/// A type's id. A type of the crate's seed (the root and the seven) is no world's: its id is the fingerprint of its
/// node id alone, one id in every world. A type born in a world's tree (of a split, a merge, a promotion or a
/// person's authored tree) takes that world beside its node id: one id in the world's tree and in every fork of it,
/// and another in another world, however alike the node ids are spelled.
pub fn type_id(world: Id, node: &str) -> Id {
    if is_seeded(node) { Id::of(TYPE_PURPOSE, &[node.as_bytes()]) } else { Id::of(TYPE_PURPOSE, &[node.as_bytes(), &world.to_stored()]) }
}

/// True for a node id of the crate's seed: the root and the seven seed types.
pub fn is_seeded(node: &str) -> bool {
    node == ROOT || Seed::ALL.iter().any(|seed| seed.word() == node)
}

/// A split child's node id: the fingerprint of its parent, axis, exact winner and generation (old FIX 2971: a
/// fresh id for each generation; FIX 9053: depth does not lengthen it), as lower-case hex. Two trees that split the
/// same way spell the same child alike; two winners are never folded into one spelling.
pub fn split_child_id(parent: &str, axis: Axis, winner: &str, generation: u64) -> String {
    Id::of(SPLIT_CHILD_PURPOSE, &[parent.as_bytes(), axis.decision().as_bytes(), winner.as_bytes(), &generation.to_le_bytes()]).to_hex()
}

/// A version's mark: the fingerprint of its number, its scope and its types as they are stored.
fn mark(number: u64, scope: &Scope, nodes: &[Node]) -> Id {
    let what_it_is = postcard::to_allocvec(&(number, scope, nodes)).expect("numbers, texts and options encode");
    Id::of(VERSION_PURPOSE, &[&what_it_is])
}

fn node(id: &str, parent: Option<&str>, name: &str, seed: Option<Seed>) -> Node {
    Node { node: id.to_owned(), parent: parent.map(str::to_owned), name: name.to_owned(), seed, split_axis: None, split_winner: None, merged_into: None }
}

/// The runs each winner won, by node and axis, summed from the counted evidence (node, axis, winner, runs).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Wins(BTreeMap<(String, Axis), BTreeMap<String, u64>>);

impl Wins {
    pub fn of<'a>(counted: impl IntoIterator<Item = (&'a str, Axis, &'a str, u64)>) -> Wins {
        let mut wins = Wins::default();
        for (node, axis, winner, runs) in counted {
            let sum = wins.0.entry((node.to_owned(), axis)).or_default().entry(winner.to_owned()).or_default();
            *sum = sum.saturating_add(runs);
        }
        wins
    }

    fn on(&self, node: &str, axis: Axis) -> Option<&BTreeMap<String, u64>> {
        self.0.get(&(node.to_owned(), axis))
    }

    /// The clear winner on an axis: a strict leader with at least `min_runs` runs. A tie and thin data read `None`.
    pub fn clear_winner(&self, node: &str, axis: Axis, min_runs: u64) -> Option<&str> {
        let mut best: Option<(&str, u64)> = None;
        let mut tied = false;
        for (winner, runs) in self.on(node, axis)? {
            match best {
                Some((_, best_runs)) if *runs == best_runs => tied = true,
                Some((_, best_runs)) if *runs < best_runs => {}
                _ => {
                    best = Some((winner, *runs));
                    tied = false;
                }
            }
        }
        match best {
            Some((winner, runs)) if !tied && runs >= min_runs => Some(winner),
            _ => None,
        }
    }

    /// The winners on an axis that carry at least `min_runs` runs, in winner order.
    pub fn qualifying(&self, node: &str, axis: Axis, min_runs: u64) -> Vec<String> {
        self.on(node, axis).map(|by| by.iter().filter(|(_, runs)| **runs >= min_runs).map(|(w, _)| w.clone()).collect()).unwrap_or_default()
    }

    /// True when two winners on one axis each carry enough runs: the type's tasks disagree on that decision.
    pub fn disagree_on(&self, node: &str, axis: Axis, min_runs: u64) -> bool {
        self.qualifying(node, axis, min_runs).len() >= 2
    }
}

impl Tree {
    /// The seeded tree as shipped: the root and the seven seed types. Every world's tree starts from it.
    // OPEN[G14]: the seed is data in the crate until the core reads a pack's file by its kind.
    pub fn seeded() -> Tree {
        let mut nodes = vec![node(ROOT, None, "any task", None)];
        nodes.extend(Seed::ALL.into_iter().map(|seed| node(seed.word(), Some(ROOT), seed.word(), Some(seed))));
        nodes.sort_by(|a, b| a.node.cmp(&b.node));
        Tree::sealed(SEEDED_VERSION, Scope::Vault, nodes)
    }

    /// A tree under the name that says what it is: the number and the mark of this number, scope and types.
    pub fn sealed(number: u64, scope: Scope, nodes: Vec<Node>) -> Tree {
        Tree { version: Version { number, mark: mark(number, &scope, &nodes) }, scope, nodes }
    }

    /// The next version of this tree, after its types changed: the next number and the mark of what it now is.
    fn seal_next(&mut self) {
        *self = Tree::sealed(self.version.number.saturating_add(1), self.scope, std::mem::take(&mut self.nodes));
    }

    pub fn node(&self, id: &str) -> Option<&Node> {
        self.nodes.binary_search_by(|n| n.node.as_str().cmp(id)).ok().map(|at| &self.nodes[at])
    }

    fn node_mut(&mut self, id: &str) -> Option<&mut Node> {
        self.nodes.binary_search_by(|n| n.node.as_str().cmp(id)).ok().map(|at| &mut self.nodes[at])
    }

    fn insert(&mut self, new: Node) {
        if let Err(at) = self.nodes.binary_search_by(|n| n.node.cmp(&new.node)) {
            self.nodes.insert(at, new);
        }
    }

    pub fn type_ref(&self, id: &str) -> TypeRef {
        TypeRef { node: id.to_owned(), version: self.version }
    }

    pub fn root_ref(&self) -> TypeRef {
        self.type_ref(ROOT)
    }

    /// A tree is whole (old FIX 9566, checked on every store and every read): a version from 1 whose mark is the
    /// fingerprint of what the tree is (old FIX 5216: a name stands for one structure), each type once and
    /// in order within the ceiling, a root with no parent, every parent a stored type and every parent chain ending
    /// at the root, every merge chain ending at a live type. A self link, a cycle or a missing target is refused,
    /// found with visited sets.
    pub fn check_whole(&self) -> Result<(), &'static str> {
        if self.version.number == 0 {
            return Err("a tree's version starts at 1");
        }
        if self.version.mark != mark(self.version.number, &self.scope, &self.nodes) {
            return Err("a version's mark is the fingerprint of its number, scope and types");
        }
        if self.nodes.len() > MAX_NODES {
            return Err("a tree holds at most tree::MAX_NODES types");
        }
        if !self.nodes.windows(2).all(|w| w[0].node < w[1].node) {
            return Err("each type is in the tree once, in order");
        }
        match self.node(ROOT) {
            None => return Err("a tree has a root"),
            Some(root) if root.parent.is_some() => return Err("the root has no parent"),
            Some(_) => {}
        }
        if self.nodes.iter().any(|n| n.parent.as_deref().is_some_and(|p| self.node(p).is_none())) {
            return Err("every type names a stored parent");
        }
        let mut rooted: BTreeSet<&str> = BTreeSet::from([ROOT]);
        let mut live_end: BTreeSet<&str> = BTreeSet::new();
        for n in &self.nodes {
            let (mut walked, mut at) = (BTreeSet::new(), n.node.as_str());
            while !rooted.contains(at) {
                if !walked.insert(at) {
                    return Err("a type's parent chain comes back on itself");
                }
                at = self.node(at).and_then(|x| x.parent.as_deref()).ok_or("every type's parent chain ends at the root")?;
            }
            rooted.append(&mut walked);
            let mut at = n.node.as_str();
            while !live_end.contains(at) {
                if !walked.insert(at) {
                    return Err("a type's merge chain comes back on itself");
                }
                match self.node(at).ok_or("a type merges into a stored type")?.merged_into.as_deref() {
                    Some(into) => at = into,
                    None => break,
                }
            }
            live_end.append(&mut walked);
        }
        Ok(())
    }

    /// The live type a node reads as, following `merged_into`, so a placement made before a merge still reads. The
    /// version is not checked: old placements keep their old version. A chain that loops reads as nothing.
    pub fn resolve(&self, id: &str) -> Option<&Node> {
        let mut at = self.node(id)?;
        for _ in 0..=self.nodes.len() {
            match &at.merged_into {
                None => return Some(at),
                Some(into) => at = self.node(into)?,
            }
        }
        None
    }

    /// A stamp made NOW: the node is live in this tree and the version is this tree's.
    pub fn check_current(&self, stamp: &TypeRef) -> Result<(), &'static str> {
        if stamp.node.is_empty() {
            return Err("a type's node id must not be empty");
        }
        if stamp.version != self.version {
            return Err("the version is not the current version of the tree");
        }
        match self.node(&stamp.node) {
            Some(n) if n.merged_into.is_none() => Ok(()),
            Some(_) => Err("the type has merged away"),
            None => Err("the type is not in the tree"),
        }
    }

    /// The live children of a node, in node-id order.
    pub fn children(&self, id: &str) -> Vec<&Node> {
        self.nodes.iter().filter(|n| n.merged_into.is_none() && n.parent.as_deref() == Some(id)).collect()
    }

    /// A type's path to the root: the type first, the root last. A chain that loops or leaves the tree ends there.
    pub fn path(&self, id: &str) -> Vec<&Node> {
        let mut path = Vec::new();
        let mut walked = BTreeSet::new();
        let mut at = self.node(id);
        while let Some(n) = at {
            if !walked.insert(n.node.as_str()) {
                break;
            }
            path.push(n);
            at = n.parent.as_deref().and_then(|parent| self.node(parent));
        }
        path
    }

    /// Splits one node on a decision its tasks disagree on: one child for each winner with `min_runs`. Bumps the
    /// version. Refused when the node does not disagree on `axis` (no split by name or topic). A winner with a live
    /// child under the node keeps it; one whose children all merged away gets a fresh child beside the tombstones.
    pub fn split(&mut self, id: &str, axis: Axis, wins: &Wins, min_runs: u64) -> Result<Vec<TypeRef>, Refused> {
        match self.node(id) {
            None => return Err(refused("the type to split is not in the tree")),
            Some(n) if n.merged_into.is_some() => return Err(refused("the type to split has merged away")),
            Some(_) => {}
        }
        if !wins.disagree_on(id, axis, min_runs) {
            return Err(Refused {
                rule: "a type splits only when its tasks disagree on a decision: two winners each with the runs the key asks",
                key: Some("tasktype.split.min_runs_per_winner"),
            });
        }
        let mut created = Vec::new();
        for winner in wins.qualifying(id, axis, min_runs) {
            let mut generation = 0_u64;
            let mut live = false;
            for n in self.nodes.iter().filter(|n| n.parent.as_deref() == Some(id) && n.split_axis == Some(axis) && n.split_winner.as_deref() == Some(winner.as_str())) {
                generation = generation.saturating_add(1);
                live |= n.merged_into.is_none();
            }
            let child = split_child_id(id, axis, &winner, generation);
            if live || self.node(&child).is_some() {
                continue;
            }
            if self.nodes.len() >= MAX_NODES {
                return Err(refused("the tree holds the most types the code reads (tree::MAX_NODES)"));
            }
            let mut new = node(&child, Some(id), &format!("{id} where {} is {winner}", axis.word()), None);
            new.split_axis = Some(axis);
            new.split_winner = Some(winner);
            self.insert(new);
            created.push(child);
        }
        if created.is_empty() {
            return Err(refused("the split made no new type"));
        }
        self.seal_next();
        Ok(created.iter().map(|c| self.type_ref(c)).collect())
    }

    /// True when two live siblings read the same on every decision: wherever both have a clear winner, it is one,
    /// and on at least one decision both have one (no evidence is no agreement).
    pub fn siblings_agree(&self, a: &str, b: &str, wins: &Wins, min_runs: u64) -> bool {
        let (Some(na), Some(nb)) = (self.node(a), self.node(b)) else {
            return false;
        };
        if na.merged_into.is_some() || nb.merged_into.is_some() || na.parent.is_none() || na.parent != nb.parent {
            return false;
        }
        let both = |axis: &Axis| wins.clear_winner(a, *axis, min_runs).zip(wins.clear_winner(b, *axis, min_runs));
        Axis::ALL.iter().filter_map(both).all(|(left, right)| left == right) && Axis::ALL.iter().any(|axis| both(axis).is_some())
    }

    /// Merges two agreeing siblings into their parent: both stay as tombstones (`merged_into`) so old placements
    /// keep reading. Bumps the version and answers the parent's stamp.
    pub fn merge(&mut self, a: &str, b: &str, wins: &Wins, min_runs: u64) -> Result<TypeRef, Refused> {
        if a == b {
            return Err(refused("a type does not merge with itself"));
        }
        if !self.siblings_agree(a, b, wins, min_runs) {
            return Err(refused("siblings merge only when they agree on every decision"));
        }
        let parent = self.node(a).and_then(|n| n.parent.clone()).ok_or_else(|| refused("the siblings to merge have no parent"))?;
        for child in [a, b] {
            if let Some(n) = self.node_mut(child) {
                n.merged_into = Some(parent.clone());
            }
        }
        self.seal_next();
        Ok(self.type_ref(&parent))
    }

    /// A person's authored structure as the next version of this tree (old `team/doors.rs` `authored_tree` and
    /// `check_structure`): unique, non-empty type ids, the root the one type with no parent, every other parent an
    /// authored type, every chain reaching the root (checked by [`Tree::check_whole`] on the result).
    pub fn authored(&self, nodes: &[AuthoredType]) -> Result<Tree, Refused> {
        if nodes.len() > MAX_NODES {
            return Err(refused("a tree holds at most tree::MAX_NODES types"));
        }
        if nodes.iter().any(|n| Name::parse(&n.node).is_err() || n.name.len() > MAX_NAME_BYTES) {
            return Err(refused("a type's id is spelled as a name (segments of a-z, 0-9, '_', '-' joined by '.'), and its name has at most tree::MAX_NAME_BYTES bytes"));
        }
        if nodes.iter().any(|n| n.parent.is_none() && n.node != ROOT) {
            return Err(refused("only the root has no parent"));
        }
        let mut new = Tree { version: self.version, scope: self.scope, nodes: Vec::new() };
        for n in nodes {
            if new.node(&n.node).is_some() {
                return Err(refused("a type is authored twice"));
            }
            new.insert(Node { node: n.node.clone(), parent: n.parent.clone(), name: n.name.clone(), seed: None, split_axis: None, split_winner: None, merged_into: None });
        }
        new.seal_next();
        new.check_whole().map_err(refused)?;
        Ok(new)
    }

    /// Forks this (a world's) tree for one project: the fork carries the current shape and names the version it left;
    /// its versions advance on their own from here.
    pub fn fork(&self, seeded_at_birth: bool) -> Tree {
        Tree::sealed(self.version.number.saturating_add(1), Scope::Project { forked_from_version: self.version, seeded_at_birth }, self.nodes.clone())
    }

    /// Offers a leaf of this fork to `upstream`: promoted only when its held-out wins outnumber its losses over at
    /// least `min_held_out` runs. A live upstream twin of the leaf's split is the promoted type (old FIX 9052).
    /// Answers whether `upstream` changed.
    pub fn promote_leaf_to(&self, upstream: &mut Tree, id: &str, held_out_runs: u64, held_out_wins: u64, min_held_out: u64) -> Result<(Promotion, bool), Refused> {
        let leaf = self.node(id).filter(|n| n.merged_into.is_none()).ok_or_else(|| refused("the leaf to promote is not a live type of the fork"))?;
        if held_out_wins > held_out_runs {
            return Err(refused("held-out wins cannot outnumber held-out runs"));
        }
        if held_out_runs < min_held_out {
            return Ok((Promotion::HeldOutInsufficient, false));
        }
        if held_out_wins.saturating_mul(2) <= held_out_runs {
            return Ok((Promotion::NotUsefulUpstream, false));
        }
        if upstream.node(id).is_some() {
            return Ok((Promotion::Promoted(upstream.type_ref(id)), false));
        }
        if let Some(twin) = upstream.live_split_twin(leaf) {
            return Ok((Promotion::Promoted(upstream.type_ref(&twin)), false));
        }
        if upstream.nodes.len() >= MAX_NODES {
            return Err(refused("the tree holds the most types the code reads (tree::MAX_NODES)"));
        }
        upstream.insert(leaf.clone());
        upstream.seal_next();
        Ok((Promotion::Promoted(upstream.type_ref(id)), true))
    }

    /// The id of this tree's live child that `leaf`, another tree's split child, is the same split as: the same
    /// parent, axis and exact winner, whatever generation each tree's history gave its id.
    fn live_split_twin(&self, leaf: &Node) -> Option<String> {
        let parent = leaf.parent.as_deref()?;
        let axis = leaf.split_axis?;
        let winner = leaf.split_winner.as_deref()?;
        self.nodes
            .iter()
            .find(|n| n.merged_into.is_none() && n.parent.as_deref() == Some(parent) && n.split_axis == Some(axis) && n.split_winner.as_deref() == Some(winner))
            .map(|n| n.node.clone())
    }
}
