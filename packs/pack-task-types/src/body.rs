//! The compiled body of the tasktype pack. Every entry is called by the Gate after it judged the call; the body
//! answers bytes and a batch, and writes nothing itself. A write answers ids, stamps and states, never words.
//!
//! The rows:
//! - a version of a tree is a row of `tasktype.tree`: the vault's at the vault's place (key `v`, the version), a
//!   project's fork at the place it was made at (key `p`, the place, the version);
//! - a placement is a row of `tasktype.placement` at the placed row's place that names the placed row as its source
//!   (key: the placed row's table, a zero byte, its key, then `/pin` or `/judged/`, the version and `v` or `p`).

use crate::declaration::{HINT_PROBABILITY_PERMILLE, PROMOTE_MIN_HELD_OUT_RUNS, SPLIT_MIN_RUNS_PER_WINNER, THIN_LEAF_MIN_RECEIPTS, declaration};
use crate::forms::{
    Change, PathArgs, PathSeen, PinArgs, PlaceArgs, Placed, PlacedBy, PlacedRef, PlacementRow, ProposeArgs, Proposed, Scope, Tree, TreeArgs,
    TreeSeen, TypeOf, TypeRef,
};
use crate::placement::{self, Request};
use crate::tree::{self, Wins};
use crate::{keys, kinds, verbs, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::memory::{MemoryCalls, WriteContext, Writer, WriterClass};
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::{Batch, Draft, Expected, KindDecl, Row, RowKey, View};
use core_pack_api::{ActContext, Answer, CompiledBody, CoreCalls, Declaration, HookOutcome, HookPoint, Pin, read_input};
use serde::Serialize;
use serde::de::DeserializeOwned;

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

/// A version of a tree as read from its row, with the place the row sits at.
struct TreeAt {
    tree: Tree,
    place: Place,
    key: Vec<u8>,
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
        let (tree, _) = tree_in_force(view, &cx.place)?;
        let options = placement::options(&tree);
        // The question that places the row, with the tree's live types as its labels. NEED[G9]: no `checkin.decide`
        // reaches a pack yet, so no model is in hand and the rule rung reads alone, as the old code did where no
        // ladder was in hand. When it lands, the body asks `placement::question` and places by
        // `placement::place_from_answer`; the rule rung's reading is then one rung, with the chance below.
        let _question = placement::question(&tree, &args.placed, &options);
        let request = Request { label: args.label.as_deref(), spec_text: args.spec_text.as_deref(), kind_hint: args.kind_hint };
        let read = placement::rule_read(&tree, &request, &options);
        let _rule_chance = read.as_ref().map(|r| placement::rule_chance_permille(r, int_key(cx, &keys::HINT_PROBABILITY_PERMILLE, HINT_PROBABILITY_PERMILLE) as u16));
        let (stamp, by) = placement::place_by_rule(&tree, read.as_ref());
        let forked = is_fork(&tree);
        let row = PlacementRow { placed: args.placed.clone(), type_ref: Some(stamp.clone()), forked, by };
        let batch = self.put_placement(cx, view, memory, judged_key(&args.placed, &stamp, forked), &row)?;
        done(&placed_of(stamp, forked, by), batch)
    }

    fn pin_type(&self, cx: &ActContext, view: &dyn View, memory: &dyn MemoryCalls, args: PinArgs) -> Result<Answer, Refusal> {
        shown_inside(memory, view, cx, &args.placed)?;
        let (tree, _) = tree_in_force(view, &cx.place)?;
        let stamp = tree.type_ref(&args.node);
        tree.check_current(&stamp).map_err(|why| Refusal::new(words::UNKNOWN_TYPE, format!("{why}: {}", short(&args.node))))?;
        let forked = is_fork(&tree);
        let row = PlacementRow { placed: args.placed.clone(), type_ref: Some(stamp.clone()), forked, by: PlacedBy::Pin };
        let batch = self.put_placement(cx, view, memory, pin_key(&args.placed), &row)?;
        done(&placed_of(stamp, forked, PlacedBy::Pin), batch)
    }

    fn unpin(&self, cx: &ActContext, view: &dyn View, memory: &dyn MemoryCalls, args: PlacedRef) -> Result<Answer, Refusal> {
        shown_inside(memory, view, cx, &args.placed)?;
        let row = PlacementRow { placed: args.placed.clone(), type_ref: None, forked: false, by: PlacedBy::Pin };
        let batch = self.put_placement(cx, view, memory, pin_key(&args.placed), &row)?;
        // What stands once the pin is gone: the newest judgment.
        done(&TypeOf { placed: newest_judgment(view, cx, &args.placed) }, batch)
    }

    fn put_placement(&self, cx: &ActContext, view: &dyn View, memory: &dyn MemoryCalls, key: RowKey, row: &PlacementRow) -> Result<Batch, Refusal> {
        let draft = Draft::in_form(key, kinds::PLACEMENT, cx.place, row).map_err(|_| unreadable("a placement does not encode"))?;
        memory.put_table_row(view, self.kind(&kinds::PLACEMENT), &writer(cx), draft, std::slice::from_ref(&row.placed))
    }

    fn of(&self, cx: &ActContext, view: &dyn View, args: PlacedRef) -> Result<Answer, Refusal> {
        // TYPE-I1: the newest pin, else the newest judgment. A placement the caller is not shown reads as none.
        let pinned = view
            .get(&pin_key(&args.placed))
            .filter(|row| row.place.is_inside(&cx.place))
            .and_then(|row| row.read_in_form::<PlacementRow>().ok())
            .filter(|p| p.placed == args.placed)
            .and_then(|p| p.type_ref.map(|stamp| placed_of(stamp, p.forked, PlacedBy::Pin)));
        let placed = pinned.or_else(|| newest_judgment(view, cx, &args.placed));
        done(&TypeOf { placed }, Batch::new())
    }

    fn tree_read(&self, cx: &ActContext, view: &dyn View, args: TreeArgs) -> Result<Answer, Refusal> {
        let tree = asked_tree(view, &cx.place, args.version)?;
        done(&TreeSeen { tree }, Batch::new())
    }

    fn path(&self, cx: &ActContext, view: &dyn View, args: PathArgs) -> Result<Answer, Refusal> {
        let tree = asked_tree(view, &cx.place, args.version)?;
        if tree.node(&args.node).is_none() {
            return Err(Refusal::new(words::UNKNOWN_TYPE, format!("the type is not in version {} of the tree: {}", tree.version, short(&args.node))));
        }
        let path = tree.path(&args.node).into_iter().map(|n| (tree::type_id(&n.node), tree.type_ref(&n.node))).collect();
        let thin = int_key(cx, &keys::THIN_LEAF_MIN_RECEIPTS, THIN_LEAF_MIN_RECEIPTS).max(0) as u64;
        done(&PathSeen { path, thin_leaf_min_receipts: thin }, Batch::new())
    }

    fn propose(&self, cx: &ActContext, view: &dyn View, args: ProposeArgs) -> Result<Answer, Refusal> {
        let evidence_count = match &args.change {
            Change::Split { evidence, .. } | Change::Merge { evidence, .. } => evidence.len() + evidence.iter().map(|e| e.rests_on.len()).sum::<usize>(),
            Change::Promote { rests_on, .. } => rests_on.len(),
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
        if evidence_count > MAX_EVIDENCE {
            return Err(Refusal::new(words::INPUT_TOO_LARGE, format!("a proposal hands in at most {MAX_EVIDENCE} pieces of evidence and references (body::MAX_EVIDENCE)")));
        }
        let (current, current_place) = tree_in_force(view, &cx.place)?;
        let vault_place = Place::whole_world(cx.place.world);
        if let Change::Promote { fork, node, held_out_runs, held_out_wins, .. } = &args.change {
            // The fork's leaf is read at the fork's place, through the view; the vault's tree is written here.
            if is_fork(&current) {
                return Err(refused_change("a promotion goes into the vault's tree: call it where no fork is in force", None));
            }
            if current.version != args.based_on {
                return Err(moved(&current, args.based_on));
            }
            let (fork_tree, _) = tree_in_force(view, fork)?;
            if !is_fork(&fork_tree) {
                return Err(refused_change("there is no fork at that place to promote from", None));
            }
            let mut upstream = current.clone();
            let min = int_key(cx, &keys::PROMOTE_MIN_HELD_OUT_RUNS, PROMOTE_MIN_HELD_OUT_RUNS).max(0) as u64;
            let (promotion, changed) = fork_tree.promote_leaf_to(&mut upstream, node, *held_out_runs, *held_out_wins, min).map_err(|r| refused_change(r.rule, r.key))?;
            if !changed {
                return done(&Proposed { version: None, types: Vec::new(), promotion: Some(promotion) }, Batch::new());
            }
            let batch = put_tree(&upstream, &vault_place, cx.act)?;
            return done(&Proposed { version: Some(upstream.version), types: vec![upstream.type_ref(node)], promotion: Some(promotion) }, batch);
        }
        let (new, at, types) = match &args.change {
            Change::Fork { seeded_at_birth } => {
                if is_fork(&current) {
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
                (fork, cx.place, Vec::new())
            }
            change => {
                if current.version != args.based_on {
                    return Err(moved(&current, args.based_on));
                }
                let mut new = current.clone();
                let min = int_key(cx, &keys::SPLIT_MIN_RUNS_PER_WINNER, SPLIT_MIN_RUNS_PER_WINNER).max(0) as u64;
                let types = match change {
                    Change::Split { node, axis, evidence } => new.split(node, *axis, &Wins::of(evidence), min).map_err(|r| refused_change(r.rule, r.key))?,
                    Change::Merge { a, b, evidence } => vec![new.merge(a, b, &Wins::of(evidence), min).map_err(|r| refused_change(r.rule, r.key))?],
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
                let at = if is_fork(&current) { current_place.unwrap_or(cx.place) } else { vault_place };
                (new, at, types)
            }
        };
        let batch = put_tree(&new, &at, cx.act)?;
        done(&Proposed { version: Some(new.version), types, promotion: None }, batch)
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
            self.propose(cx, view, self.args_of(name, cx, input)?)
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

fn writer(cx: &ActContext) -> WriteContext {
    WriteContext { writer: Writer { id: cx.actor.id, class: WriterClass::Human }, at: cx.at }
}

/// The start of every placement key of one placed row.
fn placed_prefix(placed: &RowKey) -> Vec<u8> {
    let mut key = placed.table.as_str().as_bytes().to_vec();
    key.push(0);
    key.extend_from_slice(&placed.key);
    key
}

pub fn pin_key(placed: &RowKey) -> RowKey {
    let mut key = placed_prefix(placed);
    key.extend_from_slice(b"/pin");
    RowKey::new(kinds::PLACEMENT, key)
}

fn judged_prefix(placed: &RowKey) -> Vec<u8> {
    let mut key = placed_prefix(placed);
    key.extend_from_slice(b"/judged/");
    key
}

pub fn judged_key(placed: &RowKey, stamp: &TypeRef, forked: bool) -> RowKey {
    let mut key = judged_prefix(placed);
    key.extend_from_slice(&stamp.version.to_be_bytes());
    key.push(if forked { b'p' } else { b'v' });
    RowKey::new(kinds::PLACEMENT, key)
}

/// The start of a tree row's key: `v` (the vault's) or `p` and the place (a fork's), then the version.
fn tree_prefix(tree: &Tree, at: &Place) -> Result<Vec<u8>, Refusal> {
    let mut key = Vec::new();
    match tree.scope {
        Scope::Vault => key.push(b'v'),
        Scope::Project { .. } => {
            key.push(b'p');
            key.extend(postcard::to_allocvec(at).map_err(|_| unreadable("a place does not encode"))?);
        }
    }
    key.extend_from_slice(&tree.version.to_be_bytes());
    Ok(key)
}

/// The row of a new version: its key ends with the act's id, so two versions of one number proposed apart (on two
/// machines) both stay and the one with the higher key is read (old FIX 5216: a clash never takes an occupied
/// version's place). A tree that is not whole is not written (old FIX 9566).
fn put_tree(tree: &Tree, at: &Place, act: Id) -> Result<Batch, Refusal> {
    tree.check_whole().map_err(|why| refused_change(why, None))?;
    let mut key = tree_prefix(tree, at)?;
    key.extend_from_slice(&act.to_stored());
    let key = RowKey::new(kinds::TREE, key);
    let draft = Draft::in_form(key.clone(), kinds::TREE, *at, tree).map_err(|_| unreadable("a tree does not encode"))?;
    Ok(Batch::new().expect(key, Expected::Absent).put(draft))
}

/// Every version of a tree the view gives, read through the strict reader; a row that does not read as a tree, or
/// whose key does not name its version and scope, is not a tree (it is data, not proof).
fn trees(view: &dyn View) -> Vec<TreeAt> {
    view.scan(&kinds::TREE, &[])
        .into_iter()
        .filter(|(_, row)| row.kind == kinds::TREE)
        .filter_map(|(key, row)| {
            let tree: Tree = row.read_in_form().ok()?;
            let prefix = tree_prefix(&tree, &row.place).ok()?;
            let named = key.len() == prefix.len() + 33 && key.starts_with(&prefix);
            (named && tree.check_whole().is_ok()).then_some(TreeAt { tree, place: row.place, key })
        })
        .collect()
}

/// The tree in force at a place: the newest version of a fork whose place holds it, else the newest version of the
/// vault's tree, else the seed. With the place of the row it was read from (`None` for the seed).
fn tree_in_force(view: &dyn View, place: &Place) -> Result<(Tree, Option<Place>), Refusal> {
    let all = trees(view);
    let newest = |fork: bool| all.iter().filter(|t| is_fork(&t.tree) == fork && place.is_inside(&t.place)).max_by(|a, b| (a.tree.version, &a.key).cmp(&(b.tree.version, &b.key)));
    Ok(match newest(true).or_else(|| newest(false)) {
        Some(t) => (t.tree.clone(), Some(t.place)),
        None => (Tree::seeded(), None),
    })
}

/// The tree in force at the place, or the version asked of that same tree (the vault's version 1 is the seed).
fn asked_tree(view: &dyn View, place: &Place, version: Option<u64>) -> Result<Tree, Refusal> {
    let (current, at) = tree_in_force(view, place)?;
    let Some(version) = version.filter(|v| *v != current.version) else {
        return Ok(current);
    };
    let fork = is_fork(&current);
    let found = trees(view)
        .into_iter()
        .filter(|t| t.tree.version == version && is_fork(&t.tree) == fork && (!fork || Some(t.place) == at))
        .max_by(|a, b| a.key.cmp(&b.key))
        .map(|t| t.tree);
    match found {
        Some(tree) => Ok(tree),
        None if !fork && version == tree::SEEDED_VERSION => Ok(Tree::seeded()),
        None => Err(Refusal::new(words::NO_SUCH_VERSION, format!("no version {version} of the tree in force here"))),
    }
}

/// The newest judgment of a placed row the caller is shown at the call's place: the highest version, then the
/// later stamp, then the key.
fn newest_judgment(view: &dyn View, cx: &ActContext, placed: &RowKey) -> Option<Placed> {
    view.scan(&kinds::PLACEMENT, &judged_prefix(placed))
        .into_iter()
        .filter(|(_, row)| row.kind == kinds::PLACEMENT && row.place.is_inside(&cx.place))
        .filter_map(|(key, row)| {
            let p: PlacementRow = row.read_in_form().ok()?;
            let stamp = p.type_ref.filter(|_| &p.placed == placed && p.by != PlacedBy::Pin)?;
            Some(((stamp.version, row.stamp.when, key), placed_of(stamp, p.forked, p.by)))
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

/// A node id as a refusal shows it: at most 80 bytes, on a character's edge.
fn short(node: &str) -> &str {
    let mut end = node.len().min(80);
    while !node.is_char_boundary(end) {
        end -= 1;
    }
    &node[..end]
}
