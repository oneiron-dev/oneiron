//! The compiled body of the tasktype pack. Every entry is called by the Gate after it judged the call; the body
//! answers bytes and a batch, and writes nothing itself. A write answers ids, stamps and states, never words.
//!
//! The rows (each is written once; no row is written over):
//! - a version of a tree is a row of `tasktype.tree`: the vault's at the vault's place (key `v`, the version, the
//!   act), a project's fork at the place it was made at (key `p`, the place, the version, the act);
//! - a placement is a row of `tasktype.placement` at the call's place that names the placed row as its source (key:
//!   the placed row's table, a zero byte, its key, then `/judged/`, the version, `v` or `p` and the act; or `/pin/`
//!   and the act; an unpin is the row `/unpin/` and the act of the pin it lifts). The read orders them.

use crate::declaration::{PROMOTE_MIN_HELD_OUT_RUNS, SPLIT_MIN_RUNS_PER_WINNER, THIN_LEAF_MIN_RECEIPTS, declaration};
use crate::forms::{
    Change, Evidence, PathArgs, PathSeen, PinArgs, PlaceArgs, Placed, PlacedBy, PlacedRef, PlacementRow, ProposeArgs, Proposed, Scope, Tree, TreeArgs,
    TreeSeen, TypeOf, TypeRef,
};
use crate::placement::{self, Request};
use crate::tree::{self, Wins};
use crate::{cut, keys, kinds, verbs, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::memory::{MemoryCalls, WriteContext, Writer, WriterClass};
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::{Batch, Draft, Expected, KindDecl, Row, RowKey, View};
use core_pack_api::{ActContext, Answer, CompiledBody, CoreCalls, Declaration, HookOutcome, HookPoint, Pin, read_input};
use serde::Serialize;
use serde::de::DeserializeOwned;
use std::collections::{BTreeMap, BTreeSet};

/// A ceiling of the code: the most pieces of evidence and references one proposal hands in.
pub const MAX_EVIDENCE: usize = 4096;

/// The compiled body. It holds its own declaration, so its kinds are read from the one source the core carries the
/// pack by.
#[derive(Clone, Debug)]
pub struct TaskTypesBody {
    declaration: Declaration,
    pin: Pin,
}

impl Default for TaskTypesBody {
    fn default() -> Self {
        TaskTypesBody::new()
    }
}

impl TaskTypesBody {
    pub fn new() -> TaskTypesBody {
        let declaration = declaration();
        let pin = declaration.pin();
        TaskTypesBody { declaration, pin }
    }

    fn kind(&self, name: &Name) -> &KindDecl {
        self.declaration.kinds.iter().find(|k| &k.name == name).expect("the body names only kinds its declaration holds")
    }

    fn args_of<T: DeserializeOwned>(&self, name: &Name, cx: &ActContext, input: &[u8]) -> Result<T, Refusal> {
        let verb = self.declaration.verbs.iter().find(|v| &v.name == name).ok_or_else(|| no_such_entry(name))?;
        let frame = read_input(verb, &cx.place, input)?;
        postcard::from_bytes(&frame.args).map_err(|_| Refusal::new(words::INPUT_UNREADABLE, format!("the arguments of {name} do not read as its form")))
    }

    fn place(&self, cx: &ActContext, view: &dyn View, memory: &dyn MemoryCalls, args: PlaceArgs) -> Result<Answer, Refusal> {
        shown_inside(memory, view, cx, &args.placed)?;
        let (tree, fork) = tree_in_force(view, &cx.place)?;
        let options = placement::options(&tree);
        // NEED[G9]: no `checkin.decide` reaches a pack yet, so no model is in hand and the rule rung reads alone, as
        // the old code did where no ladder was in hand.
        let request = Request { label: args.label.as_deref(), spec_text: args.spec_text.as_deref(), kind_hint: args.kind_hint };
        let read = placement::rule_read(&tree, &request, &options);
        let (stamp, by) = placement::place_by_rule(&tree, read.as_ref());
        let forked = fork.is_some();
        let row = PlacementRow { placed: args.placed.clone(), type_ref: Some(stamp.clone()), forked, by };
        // The rule made this placement: it is no person's statement, whoever called.
        let batch = self.put_placement(cx, view, memory, judged_key(&args.placed, &stamp, forked, cx.act), &row, true)?;
        done(&placed_of(stamp, forked, by), batch).map(|answer| answer.ending_in(words::PLACED))
    }

    fn pin_type(&self, cx: &ActContext, view: &dyn View, memory: &dyn MemoryCalls, args: PinArgs) -> Result<Answer, Refusal> {
        shown_inside(memory, view, cx, &args.placed)?;
        let (tree, fork) = tree_in_force(view, &cx.place)?;
        let stamp = tree.type_ref(&args.node);
        tree.check_current(&stamp).map_err(|why| Refusal::new(words::UNKNOWN_TYPE, format!("{why}: {}", cut(&args.node, 80))))?;
        let forked = fork.is_some();
        let row = PlacementRow { placed: args.placed.clone(), type_ref: Some(stamp.clone()), forked, by: PlacedBy::Pin };
        let batch = self.put_placement(cx, view, memory, pin_key(&args.placed, b"/pin/", &cx.act.to_stored()), &row, false)?;
        done(&placed_of(stamp, forked, PlacedBy::Pin), batch).map(|answer| answer.ending_in(words::PINNED))
    }

    /// An unpin lifts the newest pin that stands, by a row of its own: what stood before that pin (an earlier pin,
    /// else the judgment) is read again. With no pin standing it writes nothing.
    fn unpin(&self, cx: &ActContext, view: &dyn View, memory: &dyn MemoryCalls, args: PlacedRef) -> Result<Answer, Refusal> {
        shown_inside(memory, view, cx, &args.placed)?;
        let Some((pin, _)) = pin_in_force(view, cx, &args.placed, None) else {
            return done(&TypeOf { placed: newest_judgment(view, cx, &args.placed) }, Batch::new());
        };
        let row = PlacementRow { placed: args.placed.clone(), type_ref: None, forked: false, by: PlacedBy::Pin };
        let batch = self.put_placement(cx, view, memory, pin_key(&args.placed, b"/unpin/", &pin), &row, false)?;
        let placed = pin_in_force(view, cx, &args.placed, Some(&pin)).map(|(_, placed)| placed).or_else(|| newest_judgment(view, cx, &args.placed));
        done(&TypeOf { placed }, batch)
    }

    /// One placement row, written once (a key that stands refuses the act).
    fn put_placement(&self, cx: &ActContext, view: &dyn View, memory: &dyn MemoryCalls, key: RowKey, row: &PlacementRow, by_rule: bool) -> Result<Batch, Refusal> {
        let draft = Draft::in_form(key.clone(), kinds::PLACEMENT, cx.place, row).map_err(|_| unreadable("a placement does not encode"))?;
        let batch = memory.put_table_row(view, self.kind(&kinds::PLACEMENT), &writer(memory, cx, by_rule), draft, std::slice::from_ref(&row.placed))?;
        Ok(batch.expect(key, Expected::Absent))
    }

    fn of(&self, cx: &ActContext, view: &dyn View, args: PlacedRef) -> Result<Answer, Refusal> {
        // TYPE-I1: the newest pin that stands, else the judgment in force. A placement the caller is not shown reads
        // as none.
        let placed = pin_in_force(view, cx, &args.placed, None).map(|(_, placed)| placed).or_else(|| newest_judgment(view, cx, &args.placed));
        done(&TypeOf { placed }, Batch::new())
    }

    fn tree_read(&self, cx: &ActContext, view: &dyn View, args: TreeArgs) -> Result<Answer, Refusal> {
        let tree = asked_tree(view, &cx.place, args.version)?;
        done(&TreeSeen { tree }, Batch::new())
    }

    fn path(&self, cx: &ActContext, view: &dyn View, args: PathArgs) -> Result<Answer, Refusal> {
        let tree = asked_tree(view, &cx.place, args.version)?;
        if tree.node(&args.node).is_none() {
            return Err(Refusal::new(words::UNKNOWN_TYPE, format!("the type is not in version {} of the tree: {}", tree.version, cut(&args.node, 80))));
        }
        let path = tree.path(&args.node).into_iter().map(|n| (tree::type_id(&n.node), tree.type_ref(&n.node))).collect();
        let thin = int_key(cx, &keys::THIN_LEAF_MIN_RECEIPTS, THIN_LEAF_MIN_RECEIPTS).max(0) as u64;
        done(&PathSeen { path, thin_leaf_min_receipts: thin }, Batch::new())
    }

    fn propose(&self, cx: &ActContext, view: &dyn View, memory: &dyn MemoryCalls, args: ProposeArgs) -> Result<Answer, Refusal> {
        let handed_in = match &args.change {
            Change::Split { evidence, .. } | Change::Merge { evidence, .. } => evidence.len() + evidence.iter().map(|e| e.rests_on.len()).sum::<usize>(),
            Change::Promote { won, lost, .. } => won.len() + lost.len(),
            Change::Author { nodes } => nodes.len(),
            _ => 0,
        };
        let names_too_long = match &args.change {
            Change::Split { node, evidence, .. } => node.len() > tree::MAX_NAME_BYTES || evidence.iter().any(|e| e.winner.len() > tree::MAX_NAME_BYTES || e.node.len() > tree::MAX_NAME_BYTES),
            Change::Merge { a, b, evidence } => a.len().max(b.len()) > tree::MAX_NAME_BYTES || evidence.iter().any(|e| e.winner.len() > tree::MAX_NAME_BYTES || e.node.len() > tree::MAX_NAME_BYTES),
            Change::Promote { node, .. } => node.len() > tree::MAX_NAME_BYTES,
            _ => false,
        };
        if names_too_long {
            return Err(Refusal::new(words::INPUT_TOO_LARGE, format!("a type's id or a winner's name has at most {} bytes (tree::MAX_NAME_BYTES)", tree::MAX_NAME_BYTES)));
        }
        if handed_in > MAX_EVIDENCE {
            return Err(Refusal::new(words::INPUT_TOO_LARGE, format!("a proposal hands in at most {MAX_EVIDENCE} pieces of evidence and references (body::MAX_EVIDENCE)")));
        }
        let (current, fork_at) = tree_in_force(view, &cx.place)?;
        let vault_place = Place::whole_world(cx.place.world);
        // What a caller types is data, not proof: a count is the number of rows the proposal rests on that the
        // act's view gives at the call's place, each counted once in a proposal.
        let mut counted = BTreeSet::new();
        let mut runs = |rests_on: &[RowKey]| -> Result<u64, Refusal> {
            if rests_on.is_empty() {
                return Err(refused_change("evidence names the rows it rests on: an empty list proves nothing", None));
            }
            for key in rests_on {
                if memory.read_row(view, key).is_none_or(|row| !row.place.is_inside(&cx.place)) || !counted.insert(key.clone()) {
                    return Err(refused_change("every row the evidence rests on is there at the call's place, and is counted once", None));
                }
            }
            Ok(rests_on.len() as u64)
        };
        if let Change::Promote { fork, node, won, lost } = &args.change {
            if fork_at.is_some() {
                return Err(refused_change("a promotion goes into the vault's tree: call it where no fork is in force", None));
            }
            if current.version != args.based_on {
                return Err(moved(&current, args.based_on));
            }
            // An act stays where it was judged: the fork is read only inside the call's place and through the act's
            // view. A fork out of reach is answered in the words of one that is not there.
            let fork_tree = match tree_in_force(view, fork)? {
                (tree, Some(_)) if fork.is_inside(&cx.place) => tree,
                _ => return Err(refused_change("there is no fork at that place to promote from", None)),
            };
            let wins = runs(won)?;
            let losses = if lost.is_empty() { 0 } else { runs(lost)? };
            let mut upstream = current.clone();
            let min = int_key(cx, &keys::PROMOTE_MIN_HELD_OUT_RUNS, PROMOTE_MIN_HELD_OUT_RUNS).max(1) as u64;
            let (promotion, changed) = fork_tree.promote_leaf_to(&mut upstream, node, wins.saturating_add(losses), wins, min).map_err(|r| refused_change(r.rule, r.key))?;
            if !changed {
                return done(&Proposed { version: None, types: Vec::new(), promotion: Some(promotion) }, Batch::new());
            }
            let batch = put_tree(&upstream, &vault_place, cx.act)?;
            return done(&Proposed { version: Some(upstream.version), types: vec![upstream.type_ref(node)], promotion: Some(promotion) }, batch).map(|answer| answer.ending_in(words::RESHAPED));
        }
        let (new, at, types, word) = match &args.change {
            Change::Fork { seeded_at_birth } => {
                if fork_at.is_some() {
                    return Err(refused_change("this place already holds a fork of the tree", None));
                }
                if cx.place == vault_place {
                    return Err(refused_change("a fork is a project's: call at the project's place", None));
                }
                if current.version != args.based_on {
                    return Err(moved(&current, args.based_on));
                }
                let fork = if *seeded_at_birth {
                    // A birth fork for a domain known to be different: the seeded shape, from the project's start.
                    Tree { scope: Scope::Project { forked_from_version: tree::SEEDED_VERSION, seeded_at_birth: true }, ..Tree::seeded() }
                } else {
                    current.fork(false)
                };
                (fork, cx.place, Vec::new(), words::FORKED)
            }
            change => {
                if current.version != args.based_on {
                    return Err(moved(&current, args.based_on));
                }
                let mut new = current.clone();
                // A bound below 1 reads as 1: no winner qualifies on no run.
                let min = int_key(cx, &keys::SPLIT_MIN_RUNS_PER_WINNER, SPLIT_MIN_RUNS_PER_WINNER).max(1) as u64;
                let mut wins = |evidence: &[Evidence]| -> Result<Wins, Refusal> {
                    let mut won = Vec::with_capacity(evidence.len());
                    for e in evidence {
                        won.push((e.node.as_str(), e.axis, e.winner.as_str(), runs(&e.rests_on)?));
                    }
                    Ok(Wins::of(won))
                };
                let types = match change {
                    Change::Split { node, axis, evidence } => new.split(node, *axis, &wins(evidence)?, min).map_err(|r| refused_change(r.rule, r.key))?,
                    Change::Merge { a, b, evidence } => vec![new.merge(a, b, &wins(evidence)?, min).map_err(|r| refused_change(r.rule, r.key))?],
                    Change::Restore { version } => {
                        let before = asked_tree(view, &cx.place, Some(*version))?;
                        new.nodes = before.nodes;
                        new.version = current.version.saturating_add(1);
                        Vec::new()
                    }
                    Change::Author { nodes } => {
                        new = current.authored(nodes).map_err(|r| refused_change(r.rule, r.key))?;
                        Vec::new()
                    }
                    Change::Fork { .. } | Change::Promote { .. } => unreachable!("matched above"),
                };
                // A version of a tree is written where that tree's rows sit: the vault's at the vault's place, a
                // fork at its own. A call made elsewhere is refused by the Gate (`gate.outside_the_place`).
                (new, fork_at.unwrap_or(vault_place), types, words::RESHAPED)
            }
        };
        let batch = put_tree(&new, &at, cx.act)?;
        done(&Proposed { version: Some(new.version), types, promotion: None }, batch).map(|answer| answer.ending_in(word))
    }
}

impl CompiledBody for TaskTypesBody {
    fn pin(&self) -> Pin {
        self.pin.clone()
    }

    fn call(&self, name: &Name, cx: &ActContext, view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let memory = core.memory();
        if name == &verbs::PLACE {
            self.place(cx, view, memory, self.args_of(name, cx, input)?)
        } else if name == &verbs::PIN {
            self.pin_type(cx, view, memory, self.args_of(name, cx, input)?)
        } else if name == &verbs::UNPIN {
            self.unpin(cx, view, memory, self.args_of(name, cx, input)?)
        } else if name == &verbs::PROPOSE {
            self.propose(cx, view, memory, self.args_of(name, cx, input)?)
        } else if name == &verbs::OF {
            self.of(cx, view, self.args_of(name, cx, input)?)
        } else if name == &verbs::TREE_READ {
            self.tree_read(cx, view, self.args_of(name, cx, input)?)
        } else if name == &verbs::PATH {
            self.path(cx, view, self.args_of(name, cx, input)?)
        } else {
            Err(no_such_entry(name))
        }
    }

    fn hook(&self, hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Err(no_such_entry(hook))
    }
}

// ---------------------------------------------------------------------------------------------
// The rows
// ---------------------------------------------------------------------------------------------

/// The writer of a row: the act's proved writer, as the Gate read it. A placement the rule made is no person's
/// statement, so on a person's call it is written as generated (an agent's class), never as a human's.
fn writer(memory: &dyn MemoryCalls, cx: &ActContext, by_rule: bool) -> WriteContext {
    let proved = memory.writer().unwrap_or(Writer { id: cx.actor.id, class: WriterClass::Outside });
    let class = if by_rule && proved.class == WriterClass::Human { WriterClass::Agent } else { proved.class };
    WriteContext { writer: Writer { id: proved.id, class }, at: cx.at }
}

/// The start of every placement key of one placed row.
fn placed_prefix(placed: &RowKey, part: &[u8]) -> Vec<u8> {
    let mut key = placed.table.as_str().as_bytes().to_vec();
    key.push(0);
    key.extend_from_slice(&placed.key);
    key.extend_from_slice(part);
    key
}

/// A pin's row (`/pin/` and the act that pinned) or the row that lifts it (`/unpin/` and that same act).
fn pin_key(placed: &RowKey, part: &[u8], pinned_by: &[u8]) -> RowKey {
    let mut key = placed_prefix(placed, part);
    key.extend_from_slice(pinned_by);
    RowKey::new(kinds::PLACEMENT, key)
}

fn judged_key(placed: &RowKey, stamp: &TypeRef, forked: bool, act: Id) -> RowKey {
    let mut key = placed_prefix(placed, b"/judged/");
    key.extend_from_slice(&stamp.version.to_be_bytes());
    key.push(if forked { b'p' } else { b'v' });
    key.extend_from_slice(&act.to_stored());
    RowKey::new(kinds::PLACEMENT, key)
}

/// The start of the keys of one tree's rows: `v` (the vault's) or `p` and the place (the fork made there).
fn tree_prefix(fork: Option<&Place>) -> Result<Vec<u8>, Refusal> {
    match fork {
        None => Ok(vec![b'v']),
        Some(at) => {
            let mut key = vec![b'p'];
            key.extend(postcard::to_allocvec(at).map_err(|_| unreadable("a place does not encode"))?);
            Ok(key)
        }
    }
}

/// The row of a new version: its key ends with the act's id, so two versions of one number proposed apart (on two
/// machines) both stay, and [`versions`] numbers them apart. A tree that is not whole is not written (old FIX 9566).
fn put_tree(tree: &Tree, at: &Place, act: Id) -> Result<Batch, Refusal> {
    tree.check_whole().map_err(|why| refused_change(why, None))?;
    let mut key = tree_prefix(is_fork(tree).then_some(at))?;
    key.extend_from_slice(&tree.version.to_be_bytes());
    key.extend_from_slice(&act.to_stored());
    let key = RowKey::new(kinds::TREE, key);
    let draft = Draft::in_form(key.clone(), kinds::TREE, *at, tree).map_err(|_| unreadable("a tree does not encode"))?;
    Ok(Batch::new().expect(key, Expected::Absent).put(draft))
}

/// The stored versions of one tree (the vault's, or the fork made at a place), each under the number it is read by.
/// Old FIX 5216: no number ever names two structures. Two rows that carry one number and differ (two machines
/// proposed apart) do not share it: the first in key order keeps it, and each other moves to the highest number
/// plus one, in key order, so the same rows give the same numbers on every machine. Only keys are read here; no
/// row is decoded.
pub(crate) fn versions(view: &dyn View, fork: Option<&Place>) -> Result<BTreeMap<u64, Row>, Refusal> {
    let prefix = tree_prefix(fork)?;
    let mut by_number: BTreeMap<u64, Row> = BTreeMap::new();
    let mut clashing = Vec::new();
    for (key, row) in view.scan(&kinds::TREE, &prefix) {
        let number = key.get(prefix.len()..prefix.len() + 8).and_then(|bytes| bytes.try_into().ok()).map(u64::from_be_bytes);
        let Some(number) = number.filter(|_| key.len() == prefix.len() + 8 + 33 && row.kind == kinds::TREE && fork.is_none_or(|at| at == &row.place)) else {
            continue;
        };
        match by_number.get(&number) {
            None => {
                by_number.insert(number, row);
            }
            Some(first) if first.body != row.body => clashing.push(row),
            Some(_) => {}
        }
    }
    let mut highest = by_number.keys().next_back().copied().unwrap_or(0);
    for row in clashing {
        // A tree already at the last number has no next one (the old rule's one exception): it is not read.
        let Some(next) = highest.checked_add(1) else { break };
        highest = next;
        by_number.insert(next, row);
    }
    Ok(by_number)
}

/// One stored version under its number, through the strict reader: whole (old FIX 9566) and of the tree its key
/// names; else it is not a tree (a row is data, not proof).
fn read_version(number: u64, row: &Row, fork: bool) -> Option<Tree> {
    let mut tree: Tree = row.read_in_form().ok()?;
    if is_fork(&tree) != fork || tree.check_whole().is_err() {
        return None;
    }
    tree.version = number;
    Some(tree)
}

/// The places that hold a fork's rows, each once. Read from the rows' places alone: no row is decoded.
fn fork_places(view: &dyn View) -> Vec<Place> {
    let mut places: Vec<Place> = view.scan(&kinds::TREE, b"p").into_iter().map(|(_, row)| row.place).collect();
    places.dedup();
    places
}

/// The fork a place belongs to: the narrowest place that holds it and holds a fork's rows.
fn fork_holding(view: &dyn View, place: &Place) -> Option<Place> {
    fork_places(view).into_iter().filter(|at| place.is_inside(at)).reduce(|a, b| if b.is_inside(&a) { b } else { a })
}

/// The tree in force at a place: the newest version of the fork the place belongs to, else the newest version of
/// the vault's tree, else the seed. With the fork's place (`None` for the vault's tree). Only the version chosen is
/// decoded and checked.
fn tree_in_force(view: &dyn View, place: &Place) -> Result<(Tree, Option<Place>), Refusal> {
    for at in fork_holding(view, place).map(Some).into_iter().chain([None]) {
        let newest = versions(view, at.as_ref())?.iter().rev().find_map(|(number, row)| read_version(*number, row, at.is_some()));
        if let Some(tree) = newest {
            return Ok((tree, at));
        }
    }
    Ok((Tree::seeded(), None))
}

/// The tree in force at the place, or the version asked of that same tree (the vault's version 1 is the seed).
fn asked_tree(view: &dyn View, place: &Place, version: Option<u64>) -> Result<Tree, Refusal> {
    let (current, fork) = tree_in_force(view, place)?;
    let Some(version) = version.filter(|v| *v != current.version) else {
        return Ok(current);
    };
    match versions(view, fork.as_ref())?.get(&version).and_then(|row| read_version(version, row, fork.is_some())) {
        Some(tree) => Ok(tree),
        None if fork.is_none() && version == tree::SEEDED_VERSION => Ok(Tree::seeded()),
        None => Err(Refusal::new(words::NO_SUCH_VERSION, format!("no version {version} of the tree in force here"))),
    }
}

/// The placement rows of one placed row under one part of its key that the caller is shown at the call's place,
/// each with the end of its key.
fn placement_rows(view: &dyn View, cx: &ActContext, placed: &RowKey, part: &[u8]) -> Vec<(Vec<u8>, Row, PlacementRow)> {
    let prefix = placed_prefix(placed, part);
    view.scan(&kinds::PLACEMENT, &prefix)
        .into_iter()
        .filter(|(_, row)| row.kind == kinds::PLACEMENT && row.place.is_inside(&cx.place))
        .filter_map(|(key, row)| {
            let p: PlacementRow = row.read_in_form().ok()?;
            (&p.placed == placed).then(|| (key[prefix.len()..].to_vec(), row, p))
        })
        .collect()
}

/// The newest pin of a placed row that no unpin lifted (nor the one being lifted now), with the act that pinned.
fn pin_in_force(view: &dyn View, cx: &ActContext, placed: &RowKey, lifted_now: Option<&[u8]>) -> Option<(Vec<u8>, Placed)> {
    placement_rows(view, cx, placed, b"/pin/")
        .into_iter()
        .filter(|(pinned_by, _, _)| lifted_now != Some(pinned_by.as_slice()) && view.get(&pin_key(placed, b"/unpin/", pinned_by)).is_none())
        .filter_map(|(pinned_by, row, p)| Some(((row.stamp.when, pinned_by.clone()), (pinned_by, placed_of(p.type_ref?, p.forked, PlacedBy::Pin)))))
        .max_by(|a, b| a.0.cmp(&b.0))
        .map(|(_, pin)| pin)
}

/// The judgment in force for a placed row: one made in the tree its place belongs to now (the fork's while a fork
/// holds the place, else the vault's) stands before one made in the other tree, whatever their numbers: a fork's
/// versions and the vault's are two countings. Then the highest version, the later stamp, the key.
fn newest_judgment(view: &dyn View, cx: &ActContext, placed: &RowKey) -> Option<Placed> {
    let forks = fork_places(view);
    placement_rows(view, cx, placed, b"/judged/")
        .into_iter()
        .filter_map(|(end, row, p)| {
            let stamp = p.type_ref.filter(|_| p.by != PlacedBy::Pin)?;
            let of_its_tree = p.forked == forks.iter().any(|at| row.place.is_inside(at));
            Some(((of_its_tree, stamp.version, row.stamp.when, end), placed_of(stamp, p.forked, p.by)))
        })
        .max_by(|a, b| a.0.cmp(&b.0))
        .map(|(_, placed)| placed)
}

/// The placed row must be shown to the caller and sit inside the call's place; else it reads as not there.
fn shown_inside(memory: &dyn MemoryCalls, view: &dyn View, cx: &ActContext, placed: &RowKey) -> Result<Row, Refusal> {
    memory
        .read_row(view, placed)
        .filter(|row| row.place.is_inside(&cx.place))
        .ok_or_else(|| Refusal::new(words::NO_SUCH_ROW, "the placed row is not there at the call's place"))
}

// ---------------------------------------------------------------------------------------------
// Small helpers
// ---------------------------------------------------------------------------------------------

fn is_fork(tree: &Tree) -> bool {
    matches!(tree.scope, Scope::Project { .. })
}

fn placed_of(type_ref: TypeRef, forked: bool, by: PlacedBy) -> Placed {
    Placed { type_id: tree::type_id(&type_ref.node), type_ref, forked, by }
}

fn int_key(cx: &ActContext, key: &Name, default: i64) -> i64 {
    match cx.settings.get(key) {
        Some(Value::Int(value)) => *value,
        _ => default,
    }
}

fn done<T: Serialize>(output: &T, batch: Batch) -> Result<Answer, Refusal> {
    let output = postcard::to_allocvec(output).map_err(|_| unreadable("an answer does not encode"))?;
    Ok(Answer { output, batch, ..Answer::default() })
}

fn moved(current: &Tree, based_on: u64) -> Refusal {
    Refusal::new(words::VERSION_MOVED, format!("the proposal was read from version {based_on}; the tree here is at version {}", current.version))
}

fn refused_change(rule: &str, key: Option<&str>) -> Refusal {
    match key {
        Some(key) => Refusal::new(words::CHANGE_REFUSED, format!("{rule}; the Setting {key} would let it in")),
        None => Refusal::new(words::CHANGE_REFUSED, rule.to_owned()),
    }
}

fn unreadable(why: &str) -> Refusal {
    Refusal::new(words::ROW_UNREADABLE, why.to_owned())
}

fn no_such_entry(name: &Name) -> Refusal {
    Refusal::new(words::NO_SUCH_ENTRY, format!("the pack has no entry {name}"))
}
