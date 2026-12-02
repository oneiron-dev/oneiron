//! The compiled body of the tasktype pack. Every entry is called by the Gate after it judged the call; the body
//! answers bytes and a batch, and writes nothing itself. A write answers ids, stamps and states, never words.
//!
//! The rows (each is written once; no row is written over):
//! - a version of a tree is a row of `tasktype.tree` at the place its tree is kept at: a WORLD's tree at the whole
//!   of that world (key `v`, that place, the version's key), a project's fork at the project's place (key `p`, the
//!   place, the version's key). A tree is read and changed in its own world only; a world with no version of its
//!   own reads the seed. A version's key is made from what the version IS ([`version_key`]): the newest sorts
//!   first, and one read decodes one version;
//! - a placement is a row of `tasktype.placement` at the PLACED ROW's place that names that row as its source (key:
//!   the placed row's table, a zero byte, its key, then `/judged/`, the version's number, `v` or `p` and the act; or
//!   `/pin/` and the act; an unpin is the row `/unpin/` and the act of the pin it lifts). The read orders them.

use crate::declaration::{PROMOTE_MIN_HELD_OUT_RUNS, SPLIT_MIN_RUNS_PER_WINNER, THIN_LEAF_MIN_RECEIPTS, declaration};
use crate::forms::{
    Change, Evidence, PathArgs, PathSeen, PinArgs, PlaceArgs, Placed, PlacedBy, PlacedRef, PlacementRow, ProposeArgs, Proposed, Scope, Tree, TreeArgs,
    TreeSeen, TypeOf, TypeRef, Version,
};
use crate::placement::{self, Request};
use crate::tree::{self, Wins};
use crate::{cut, keys, kinds, verbs, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::memory::{MemoryCalls, WriteContext, Writer, WriterClass};
use core_pack_api::rows::scope::{self, Place};
use core_pack_api::rows::store::{Batch, Draft, Expected, KindDecl, Row, RowKey, View};
use core_pack_api::{ActContext, Answer, CompiledBody, CoreCalls, Declaration, HookOutcome, HookPoint, Pin, read_input};
use serde::Serialize;
use serde::de::DeserializeOwned;
use std::collections::{BTreeMap, BTreeSet};

/// A ceiling of the code: the most pieces of evidence and references one proposal hands in.
pub const MAX_EVIDENCE: usize = 4096;
/// A ceiling of the code: the most stored rows that are no version of a tree (data another machine sent) a read
/// passes over before it reaches the tree's newest version.
pub const MAX_PASSED_OVER: usize = 64;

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
        let at = shown_inside(memory, view, cx, &args.placed)?.place;
        let (tree, fork) = tree_in_force(view, &at)?;
        let options = placement::options(&tree);
        // NEED[G9]: no `checkin.decide` reaches a pack yet, so no model is in hand and the rule rung reads alone, as
        // the old code did where no ladder was in hand.
        let request = Request { label: args.label.as_deref(), spec_text: args.spec_text.as_deref(), kind_hint: args.kind_hint };
        let read = placement::rule_read(&tree, &request, &options);
        let (stamp, by) = placement::place_by_rule(&tree, read.as_ref());
        let forked = fork.is_some();
        let row = PlacementRow { placed: args.placed.clone(), type_ref: Some(stamp.clone()), forked, by };
        // The rule made this placement: it is no person's statement, whoever called.
        let batch = self.put_placement(view, memory, &writer(memory, cx, true), at, judged_key(&args.placed, &stamp, forked, cx.act), &row)?;
        done(&placed_of(at.world, stamp, forked, by), batch).map(|answer| answer.ending_in(words::PLACED))
    }

    fn pin_type(&self, cx: &ActContext, view: &dyn View, memory: &dyn MemoryCalls, args: PinArgs) -> Result<Answer, Refusal> {
        let at = shown_inside(memory, view, cx, &args.placed)?.place;
        let (tree, fork) = tree_in_force(view, &at)?;
        let stamp = tree.type_ref(&args.node);
        tree.check_current(&stamp).map_err(|why| Refusal::new(words::UNKNOWN_TYPE, format!("{why}: {}", cut(&args.node, 80))))?;
        let forked = fork.is_some();
        let row = PlacementRow { placed: args.placed.clone(), type_ref: Some(stamp.clone()), forked, by: PlacedBy::Pin };
        let batch = self.put_placement(view, memory, &writer(memory, cx, false), at, pin_key(&args.placed, b"/pin/", &cx.act.to_stored()), &row)?;
        done(&placed_of(at.world, stamp, forked, PlacedBy::Pin), batch).map(|answer| answer.ending_in(words::PINNED))
    }

    /// An unpin lifts the newest pin that stands, by a row of its own: what stood before that pin (an earlier pin,
    /// else the judgment) is read again. With no pin standing it writes nothing.
    fn unpin(&self, cx: &ActContext, view: &dyn View, memory: &dyn MemoryCalls, args: PlacedRef) -> Result<Answer, Refusal> {
        let at = shown_inside(memory, view, cx, &args.placed)?.place;
        let Some((pin, _)) = pin_in_force(view, &cx.place, &args.placed, None) else {
            return done(&TypeOf { placed: type_of(view, &cx.place, &args.placed)? }, Batch::new());
        };
        let row = PlacementRow { placed: args.placed.clone(), type_ref: None, forked: false, by: PlacedBy::Pin };
        let batch = self.put_placement(view, memory, &writer(memory, cx, false), at, pin_key(&args.placed, b"/unpin/", &pin), &row)?;
        let placed = match pin_in_force(view, &cx.place, &args.placed, Some(&pin)) {
            Some((_, placed)) => Some(placed),
            None => newest_judgment(view, &cx.place, &args.placed)?,
        };
        done(&TypeOf { placed }, batch)
    }

    /// One placement row, written once (a key that stands refuses the act), at the place of the row it is about
    /// (`at`, inside the call's place): a reader at that row's place reads it, wherever the caller stood.
    fn put_placement(&self, view: &dyn View, memory: &dyn MemoryCalls, writer: &WriteContext, at: Place, key: RowKey, row: &PlacementRow) -> Result<Batch, Refusal> {
        let draft = Draft::in_form(key.clone(), kinds::PLACEMENT, at, row).map_err(|_| unreadable("a placement does not encode"))?;
        let batch = memory.put_table_row(view, self.kind(&kinds::PLACEMENT), writer, draft, std::slice::from_ref(&row.placed))?;
        Ok(batch.expect(key, Expected::Absent))
    }

    fn of(&self, cx: &ActContext, view: &dyn View, args: PlacedRef) -> Result<Answer, Refusal> {
        done(&TypeOf { placed: type_of(view, &cx.place, &args.placed)? }, Batch::new())
    }

    fn tree_read(&self, cx: &ActContext, view: &dyn View, args: TreeArgs) -> Result<Answer, Refusal> {
        let tree = asked_tree(view, &cx.place, args.version)?;
        done(&TreeSeen { tree }, Batch::new())
    }

    fn path(&self, cx: &ActContext, view: &dyn View, args: PathArgs) -> Result<Answer, Refusal> {
        let tree = asked_tree(view, &cx.place, args.version)?;
        if tree.node(&args.node).is_none() {
            return Err(Refusal::new(words::UNKNOWN_TYPE, format!("the type is not in version {} of the tree: {}", tree.version.number, cut(&args.node, 80))));
        }
        let path = tree.path(&args.node).into_iter().map(|n| (tree::type_id(cx.place.world, &n.node), tree.type_ref(&n.node))).collect();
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
        let world_place = Place::whole_world(cx.place.world);
        // What a caller types is data, not proof: a count is the number of rows the proposal rests on that the
        // act's view gives at the call's place, each counted once in a proposal, and each a run's outcome.
        let mut counted = BTreeSet::new();
        let mut runs = |rests_on: &[RowKey]| -> Result<u64, Refusal> {
            if rests_on.is_empty() {
                return Err(refused_change("evidence names the rows it rests on: an empty list proves nothing", None));
            }
            let mut proved = 0;
            for key in rests_on {
                let row = memory.read_row(view, key).filter(|row| row.place.is_inside(&cx.place));
                let Some(row) = row.filter(|_| counted.insert(key.clone())) else {
                    return Err(refused_change("every row the evidence rests on is there at the call's place, and is counted once", None));
                };
                if !is_a_runs_outcome(&row) {
                    return Err(Refusal::new(words::NOT_A_RUN, "a proposal rests on the outcomes of runs, as the read verb of the pack that owns them gives them; no such verb is published, so no row counts as a run yet"));
                }
                proved += 1;
            }
            Ok(proved)
        };
        if let Change::Promote { fork, node, won, lost } = &args.change {
            if fork_at.is_some() {
                return Err(refused_change("a promotion goes into the world's tree: call it where no fork is in force", None));
            }
            if current.version != args.based_on {
                return Err(moved(&current, args.based_on));
            }
            // An act stays where it was judged: the fork is read only inside the call's place and through the act's
            // view. A fork out of reach is answered in the words of one that is not there.
            let fork_tree = match fork_in_force(view, fork)? {
                Some((tree, kept_at)) if kept_at.is_inside(&cx.place) => tree,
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
            let batch = put_tree(&upstream, &world_place)?;
            return done(&Proposed { version: Some(upstream.version), types: vec![upstream.type_ref(node)], promotion: Some(promotion) }, batch).map(|answer| answer.ending_in(words::RESHAPED));
        }
        let (new, at, types, word) = match &args.change {
            Change::Fork { seeded_at_birth } => {
                if project_of(&cx.place) != Some(cx.place) {
                    return Err(refused_change("a fork is a project's: call at the project's place", None));
                }
                if fork_at.is_some() {
                    return Err(refused_change("this place already holds a fork of the tree", None));
                }
                if current.version != args.based_on {
                    return Err(moved(&current, args.based_on));
                }
                // For both values of the flag the fork carries the current shape and names the version it left (old
                // `task_type/mod.rs` `fork_for_project`).
                (current.fork(*seeded_at_birth), cx.place, Vec::new(), words::FORKED)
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
                        new = Tree::sealed(current.version.number.saturating_add(1), current.scope, before.nodes);
                        Vec::new()
                    }
                    Change::Author { nodes } => {
                        new = current.authored(nodes).map_err(|r| refused_change(r.rule, r.key))?;
                        Vec::new()
                    }
                    Change::Fork { .. } | Change::Promote { .. } => unreachable!("matched above"),
                };
                // A version of a tree is written where that tree's rows sit: a world's tree at the whole of the
                // call's own world, a fork at its own place. A call made elsewhere is refused by the Gate
                // (`gate.outside_the_place`), so a proposal changes the tree of the world it was judged in only.
                (new, fork_at.unwrap_or(world_place), types, words::RESHAPED)
            }
        };
        let batch = put_tree(&new, &at)?;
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
    key.extend_from_slice(&stamp.version.number.to_be_bytes());
    key.push(if forked { b'p' } else { b'v' });
    key.extend_from_slice(&act.to_stored());
    RowKey::new(kinds::PLACEMENT, key)
}

/// True when a tree kept at this place is a project's fork; else the place is the whole of a world, and the tree
/// kept there is that world's.
fn keeps_a_fork(kept_at: &Place) -> bool {
    matches!(kept_at.project, scope::Axis::One(_))
}

/// The start of the keys of one tree's rows: `v` (a world's tree) or `p` (a project's fork), then the place the
/// tree is kept at: the whole of its world, or the project's place. Each world has its own tree's keys.
fn tree_prefix(kept_at: &Place) -> Result<Vec<u8>, Refusal> {
    let mut key = vec![if keeps_a_fork(kept_at) { b'p' } else { b'v' }];
    key.extend(postcard::to_allocvec(kept_at).map_err(|_| unreadable("a place does not encode"))?);
    Ok(key)
}

/// The key of one version inside its tree's keys: the complement of its number, then its mark. What a version IS
/// gives its key, so nothing is numbered at a read (old FIX 5216, and "the same rows give the same state"): one
/// version proposed on two machines is one row, two versions of one number are two rows that both stay under their
/// own names, and a tree's keys sort its newest version first: the highest number, and of two with one number the
/// one whose mark sorts first, on every machine.
fn version_key(version: &Version) -> Vec<u8> {
    let mut key = (!version.number).to_be_bytes().to_vec();
    key.extend_from_slice(&version.mark.to_stored());
    key
}

/// The row of a new version, under the key its name gives. A tree that is not whole is not written (old FIX 9566).
fn put_tree(tree: &Tree, at: &Place) -> Result<Batch, Refusal> {
    tree.check_whole().map_err(|why| refused_change(why, None))?;
    let mut key = tree_prefix(at)?;
    key.extend(version_key(&tree.version));
    let key = RowKey::new(kinds::TREE, key);
    let draft = Draft::in_form(key.clone(), kinds::TREE, *at, tree).map_err(|_| unreadable("a tree does not encode"))?;
    Ok(Batch::new().expect(key, Expected::Absent).put(draft))
}

/// One stored version, through the strict reader: of the tree and under the name its key gives, AT THE PLACE ITS
/// TREE IS KEPT AT (a world's tree at the whole of that world, a fork at its project's place: a row that sits
/// anywhere else is no version of this tree, whatever its key says), and whole with the mark of what it is (old
/// FIX 9566, FIX 5216); else it is not a version (a row is data, not proof).
fn read_version(named: &[u8], row: &Row, kept_at: &Place) -> Option<Tree> {
    let tree: Tree = row.read_in_form().ok().filter(|_| row.kind == kinds::TREE && &row.place == kept_at)?;
    (version_key(&tree.version) == named && is_fork(&tree) == keeps_a_fork(kept_at) && tree.check_whole().is_ok()).then_some(tree)
}

/// The newest stored version of the one tree kept at a place (a world's, or a project's fork): the first row of its keys,
/// asked as a range of that tree's keys with a limit of one. One row is decoded; a row that is no version of this
/// tree is passed over, within a ceiling.
fn newest(view: &dyn View, kept_at: &Place) -> Result<Option<Tree>, Refusal> {
    let prefix = tree_prefix(kept_at)?;
    // The first key after every key of this tree: the prefix with its last byte below 255 raised by one.
    let end = prefix.iter().rposition(|byte| *byte < u8::MAX).map(|last| [&prefix[..last], &[prefix[last] + 1]].concat());
    let mut from = prefix.clone();
    for _ in 0..MAX_PASSED_OVER {
        let Some((key, row)) = view.scan_range(&kinds::TREE, &from, end.as_deref(), 1).pop().filter(|(key, _)| key.starts_with(&prefix)) else {
            return Ok(None);
        };
        if let Some(tree) = read_version(&key[prefix.len()..], &row, kept_at) {
            return Ok(Some(tree));
        }
        from = key;
        from.push(0);
    }
    Err(unreadable("more stored rows than body::MAX_PASSED_OVER stand before the tree's newest version and are no version of it"))
}

/// The project a place sits in, as a place: where that project's fork of the tree is kept when it has one. A fork
/// is a project's, so the fork a place belongs to is found by its key, with no scan of every fork.
fn project_of(place: &Place) -> Option<Place> {
    matches!(place.project, scope::Axis::One(_)).then(|| Place { project: place.project, ..Place::whole_world(place.world) })
}

/// The fork a place belongs to: the newest version of the fork of the project the place sits in, with the
/// project's place. A place in no project reads nothing.
fn fork_in_force(view: &dyn View, place: &Place) -> Result<Option<(Tree, Place)>, Refusal> {
    let Some(project) = project_of(place) else { return Ok(None) };
    Ok(newest(view, &project)?.map(|tree| (tree, project)))
}

/// The tree in force at a place: the fork the place belongs to, else the newest version of the tree of the place's
/// OWN WORLD, else the seed (a world that has no version of its own stands on the seeded tree, whatever another
/// world's tree is at). With the fork's place (`None` for the world's tree).
fn tree_in_force(view: &dyn View, place: &Place) -> Result<(Tree, Option<Place>), Refusal> {
    match fork_in_force(view, place)? {
        Some((tree, at)) => Ok((tree, Some(at))),
        None => Ok((newest(view, &Place::whole_world(place.world))?.unwrap_or_else(Tree::seeded), None)),
    }
}

/// The tree in force at the place, or the version of that same tree under the name asked, read by its key (a
/// world's seed is data in the crate).
pub(crate) fn asked_tree(view: &dyn View, place: &Place, version: Option<Version>) -> Result<Tree, Refusal> {
    let (current, fork) = tree_in_force(view, place)?;
    let Some(version) = version.filter(|v| *v != current.version) else {
        return Ok(current);
    };
    let named = version_key(&version);
    let kept_at = fork.unwrap_or(Place::whole_world(place.world));
    let mut key = tree_prefix(&kept_at)?;
    key.extend_from_slice(&named);
    match view.get(&RowKey::new(kinds::TREE, key)).and_then(|row| read_version(&named, &row, &kept_at)) {
        Some(tree) => Ok(tree),
        None if fork.is_none() && version == Tree::seeded().version => Ok(Tree::seeded()),
        None => Err(Refusal::new(words::NO_SUCH_VERSION, format!("no version {} of the tree in force here under that name", version.number))),
    }
}

/// The placement rows of one placed row under one part of its key that the caller is shown at the call's place,
/// each with the end of its key.
fn placement_rows(view: &dyn View, at: &Place, placed: &RowKey, part: &[u8]) -> Vec<(Vec<u8>, Row, PlacementRow)> {
    let prefix = placed_prefix(placed, part);
    view.scan(&kinds::PLACEMENT, &prefix)
        .into_iter()
        .filter(|(_, row)| row.kind == kinds::PLACEMENT && row.place.is_inside(at))
        .filter_map(|(key, row)| {
            let p: PlacementRow = row.read_in_form().ok()?;
            (&p.placed == placed).then(|| (key[prefix.len()..].to_vec(), row, p))
        })
        .collect()
}

/// The newest pin of a placed row that no unpin lifted (nor the one being lifted now), with the act that pinned.
fn pin_in_force(view: &dyn View, at: &Place, placed: &RowKey, lifted_now: Option<&[u8]>) -> Option<(Vec<u8>, Placed)> {
    placement_rows(view, at, placed, b"/pin/")
        .into_iter()
        .filter(|(pinned_by, _, _)| lifted_now != Some(pinned_by.as_slice()) && view.get(&pin_key(placed, b"/unpin/", pinned_by)).is_none())
        .filter_map(|(pinned_by, row, p)| Some(((row.stamp.when, pinned_by.clone()), (pinned_by, placed_of(row.place.world, p.type_ref?, p.forked, PlacedBy::Pin)))))
        .max_by(|a, b| a.0.cmp(&b.0))
        .map(|(_, pin)| pin)
}

/// The judgment in force for a placed row: one made in the tree its place belongs to now (the fork's while a fork
/// holds the place, else the world's) stands before one made in the other tree, whatever their numbers: a fork's
/// versions and the world's tree's are two countings. Then the highest number, the later stamp, the key.
fn newest_judgment(view: &dyn View, at: &Place, placed: &RowKey) -> Result<Option<Placed>, Refusal> {
    // Whether a fork holds a place now, read once for each place the judgments sit at (the placed row's). A fork
    // that does not read answers its own refusal: it is not read as "no fork".
    let mut forked_now = BTreeMap::new();
    let mut judged = Vec::new();
    for (end, row, p) in placement_rows(view, at, placed, b"/judged/") {
        let Some(stamp) = p.type_ref.filter(|_| p.by != PlacedBy::Pin) else { continue };
        let fork_holds = match forked_now.get(&row.place) {
            Some(holds) => *holds,
            None => *forked_now.entry(row.place).or_insert(fork_in_force(view, &row.place)?.is_some()),
        };
        judged.push(((p.forked == fork_holds, stamp.version.number, row.stamp.when, end), placed_of(row.place.world, stamp, p.forked, p.by)));
    }
    Ok(judged.into_iter().max_by(|a, b| a.0.cmp(&b.0)).map(|(_, placed)| placed))
}

/// TYPE-I1: the placement in force for a placed row, as `tasktype.of` answers it: the newest pin that stands, else
/// the judgment in force. A placement the caller is not shown at the call's place (`at`) reads as none.
pub(crate) fn type_of(view: &dyn View, at: &Place, placed: &RowKey) -> Result<Option<Placed>, Refusal> {
    match pin_in_force(view, at, placed, None) {
        Some((_, placed)) => Ok(Some(placed)),
        None => newest_judgment(view, at, placed),
    }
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

/// What counts as a run is a row that IS a run's outcome, as the read verb of the pack that owns such rows gives it.
// NAMES[outcome-attribution]: that verb (`attribution.outcomes` in its brief) is not published, and a pack reads
// another pack's rows only through that pack's verb. Until it is, no row is proved to be a run under this type won
// by this winner: a note of the caller's own must not let a split, a merge or a promotion in.
fn is_a_runs_outcome(_row: &Row) -> bool {
    false
}

fn is_fork(tree: &Tree) -> bool {
    matches!(tree.scope, Scope::Project { .. })
}

/// A placement as the verbs answer it. `world` is the world of the placement's row: the tree it was made in is that
/// world's (or a fork of it).
fn placed_of(world: Id, type_ref: TypeRef, forked: bool, by: PlacedBy) -> Placed {
    Placed { type_id: tree::type_id(world, &type_ref.node), type_ref, forked, by }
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

fn moved(current: &Tree, based_on: Version) -> Refusal {
    let (from, now) = (based_on.number, current.version.number);
    Refusal::new(words::VERSION_MOVED, format!("the proposal was read from version {from}; the tree here is at version {now}, or at another version of that number: read the tree again"))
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
