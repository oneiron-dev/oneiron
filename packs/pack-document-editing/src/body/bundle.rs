//! Plan against a single Gate read. Memory owns the overlay; this body owns the
//! fork verdicts, generation, and one undo boundary for all its head moves.
use super::{
    Act, done, edit, encode, entity_key, forks, generation, head_move_key, not_shown, over_bound,
    stored,
};
use crate::fork_settlement::{HeadAt, SettleRefusal, Settlement, plan_fork_settlement};
use crate::forms::*;
use crate::{receipts, words};
use core_pack_api::Answer;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Refusal;
use core_pack_api::document::{DocumentId, DocumentRead};
use core_pack_api::layout::{DocumentCut, DocumentEdits};
use core_pack_api::rows::memory::{EntityId, ImportAction, ImportStep, Imported};
use core_pack_api::rows::store::{Batch, Expected, KindDecl};
use std::collections::{BTreeMap, BTreeSet};

struct Head {
    kind: KindDecl,
    before: DocumentCut,
    read: DocumentRead,
    after: DocumentCut,
    forks: Vec<ForkSettled>,
}

type Heads = BTreeMap<EntityId, Head>;

fn invalid(why: &'static str) -> Refusal {
    Refusal::new(words::INPUT_UNREADABLE, why)
}

fn native_head(act: &Act, entity: EntityId) -> Result<Head, Refusal> {
    let (place, kind) = act.entity(entity)?;
    // A shipped preset has its own selection and update rules. It isn't a native file.
    if place != act.cx.place || act.shipped(entity)?.is_some() {
        return Err(not_shown());
    }
    let line = DocumentId::head(entity);
    let read = act.text(line, None)?;
    let layout = act.memory.layout_now(act.view, &kind, line)?;
    let before = DocumentCut {
        text: read.version.clone(),
        layout,
    };
    Ok(Head {
        kind,
        read,
        after: before.clone(),
        before,
        forks: Vec::new(),
    })
}

fn valid_path(path: &[u8]) -> bool {
    !path.contains(&0)
        && path
            .split(|b| *b == b'/')
            .all(|part| !matches!(part, b"" | b"." | b".."))
}

fn validate(args: &StageBundleV1) -> Result<(), Refusal> {
    if args.schema_version != 1 || args.entries.is_empty() || args.entries.len() > u32::MAX as usize
    {
        return Err(invalid("expected a nonempty version 1 bundle"));
    }
    let mut paths = BTreeSet::new();
    let mut files = BTreeSet::new();
    let mut entities = BTreeMap::new();
    for entry in &args.entries {
        let text = matches!(entry.payload, BundlePayloadV1::TextLayout { .. });
        if !valid_path(&entry.path_bytes)
            || entry
                .previous_path_bytes
                .as_ref()
                .is_some_and(|p| !valid_path(p))
            || !paths.insert(&entry.path_bytes)
            || !files.insert(entry.file_id)
            || entities.insert(entry.entity, text).is_some()
        {
            return Err(invalid("one relative path, file id and entity per entry"));
        }
        let valid = match &entry.payload {
            BundlePayloadV1::Remove => true,
            BundlePayloadV1::Symlink(_) => entry.mode == FileMode::Symlink,
            BundlePayloadV1::OpaqueBlob { bytes, .. } => {
                entry.mode != FileMode::Symlink && (entry.mode != FileMode::Dir || bytes.is_empty())
            }
            BundlePayloadV1::TextLayout { .. } => {
                matches!(entry.mode, FileMode::File | FileMode::Exec)
            }
        };
        if !valid {
            return Err(invalid("payload does not match file mode"));
        }
    }
    let mut forks = BTreeSet::new();
    for accept in &args.fork_accepts {
        if accept.entity != accept.fork.entity
            || entities.get(&accept.entity) != Some(&true)
            || !forks.insert(accept.fork)
        {
            return Err(invalid("name each fork once, on its own text entry"));
        }
    }
    Ok(())
}

fn pin_heads(act: &Act, args: &StageBundleV1, pin: &mut BundlePinV1) -> Result<Heads, Refusal> {
    let mut heads = Heads::new();
    for entry in &args.entries {
        let entity = entry.entity;
        let head = native_head(act, entity)?;
        let row = act.view.get(&entity_key(entity)).ok_or_else(not_shown)?;
        pin.source_placements
            .push((entity, row.place, row.version()));
        pin.initial_revisions
            .push((DocumentId::head(entity), head.before.clone()));
        heads.insert(entity, head);
    }
    Ok(heads)
}

fn edit_step(act: &Act, entry: &BundleEntryV1, head: &Head) -> Result<ImportStep, Refusal> {
    let mut edits = DocumentEdits::default();
    let mut written_from = Vec::new();
    if let BundlePayloadV1::TextLayout { text, layout } = &entry.payload {
        edits.layout = layout.clone();
        if let Some(text) = text {
            if text.len() > TEXT_BYTES {
                return Err(over_bound("bundle text"));
            }
            let (changes, copied) = edit::changes_to(&head.read, text);
            edits.text = changes;
            if let Some((start, end)) = copied {
                written_from =
                    forks::sources_of_words(act, entry.entity, &head.read.places[start..end])?;
            }
        }
    }
    Ok(ImportStep {
        kind: head.kind.clone(),
        into: DocumentId::head(entry.entity),
        action: ImportAction::Edit {
            at: head.before.clone(),
            edits,
            source: act.source(),
            written_from,
        },
    })
}

/// Keep import order, but check coverage per proposal regardless of the reviewer's setting.
fn checked_forks(act: &Act, accepts: &[BundleForkAcceptV1]) -> Result<Vec<ForkRow>, Refusal> {
    let mut rows = Vec::with_capacity(accepts.len());
    let mut named = BTreeMap::<_, BTreeMap<_, BTreeSet<_>>>::new();
    for accept in accepts {
        let row = act.fork_row(accept.fork)?;
        if row.state != ForkState::Open || row.fork == act.home(accept.entity)? {
            return Err(Refusal::new(
                words::FORK_NOT_OPEN,
                "a bundle can only join an open fork other than the active head",
            ));
        }
        let group = named
            .entry(accept.entity)
            .or_default()
            .entry(row.proposal)
            .or_default();
        if group.is_empty() {
            forks::verdict_is_not_the_openers(act, accept.entity, row.proposal)?;
        }
        group.insert(accept.fork);
        rows.push(row);
    }
    // Scan each document once, even if the bundle touches many proposals on it.
    // Remove only the forks of those proposals; the rows keep the caller's order.
    for (entity, mut proposals) in named {
        for fork in forks::pending_forks(act, entity)? {
            if let Some(group) = proposals.get_mut(&fork.proposal)
                && !group.remove(&fork.fork)
            {
                return Err(Refusal::new(
                    words::VERDICT_FOR_EACH_FORK,
                    "a bundle must settle every open fork of a proposal together",
                ));
            }
        }
        if proposals.values().any(|group| !group.is_empty()) {
            return Err(Refusal::new(
                words::FORK_NOT_OPEN,
                "a bundle fork is not pending on its proposal",
            ));
        }
    }
    Ok(rows)
}

fn imports(
    act: &Act,
    args: &StageBundleV1,
    heads: &Heads,
    pin: &mut BundlePinV1,
) -> Result<(Imported, Batch, Vec<ForkRow>), Refusal> {
    let rows = checked_forks(act, &args.fork_accepts)?;
    let mut steps = Vec::new();
    for entry in &args.entries {
        steps.push(edit_step(act, entry, &heads[&entry.entity])?);
    }
    for accept in &args.fork_accepts {
        let kind = heads[&accept.entity].kind.clone();
        let read = act.text(accept.fork, accept.at.as_ref().map(|at| &at.text))?;
        let layout = match accept.at.as_ref().and_then(|at| at.layout.clone()) {
            Some(version) => Some(version),
            None => act.memory.layout_now(act.view, &kind, accept.fork)?,
        };
        let at = DocumentCut {
            text: read.version,
            layout,
        };
        pin.initial_revisions.push((accept.fork, at.clone()));
        steps.push(ImportStep {
            kind,
            into: DocumentId::head(accept.entity),
            action: ImportAction::Join {
                from: accept.fork,
                at,
            },
        });
    }
    let (result, batch) = act.memory.import_batch(act.view, &act.writer(), steps)?;
    Ok((result, batch, rows))
}

/// Judge a switch at its actual position in the overlay, not at the initial head.
fn settle(
    act: &Act,
    args: &StageBundleV1,
    heads: &mut Heads,
    rows: Vec<ForkRow>,
    imported: &Imported,
    answer: &mut BundleSettledV1,
) -> Result<Batch, Refusal> {
    let mut cuts = imported.cuts.iter();
    for entry in &args.entries {
        heads.get_mut(&entry.entity).unwrap().after = cuts.next().ok_or_else(not_shown)?.clone();
    }
    let mut batch = Batch::new();
    for (accept, mut row) in args.fork_accepts.iter().zip(rows) {
        let head = heads.get_mut(&accept.entity).unwrap();
        let line = DocumentId::head(accept.entity);
        let base = DocumentCut {
            text: row.base.clone(),
            layout: head
                .before
                .layout
                .as_ref()
                .map(|_| row.layout_base.clone().unwrap_or_default()),
        };
        let how = match accept.how {
            AcceptHow::Switch => Settlement::Switch,
            AcceptHow::Merge => Settlement::Merge,
        };
        let at = |version| HeadAt {
            document: &line,
            version,
        };
        let change = plan_fork_settlement(
            how,
            row.state == ForkState::Open,
            at(&base),
            at(&head.after),
        );
        if let Err(why) = change {
            return Err(match why {
                SettleRefusal::AlreadySettled => {
                    Refusal::new(words::FORK_NOT_OPEN, "fork is no longer open")
                }
                SettleRefusal::BaseMoved => {
                    Refusal::new(words::BASE_MOVED, "an earlier edit moved the switch base")
                }
            });
        }
        head.after = cuts.next().ok_or_else(not_shown)?.clone();
        row.reopened = None;
        row.state = match accept.how {
            AcceptHow::Switch => ForkState::Switched,
            AcceptHow::Merge => ForkState::Merged,
        };
        batch = batch.and(act.put_fork(&act.cx.place, &row)?);
        let settled = ForkSettled {
            fork: row.fork,
            state: row.state,
            head_move: Some(answer.pin.head_move),
        };
        head.forks.push(settled.clone());
        answer.settled_forks.push(Settled {
            forks: vec![settled],
            head: Some(head.after.text.clone()),
        });
    }
    Ok(batch)
}

fn moved(act: &Act, entity: EntityId, head: &Head, answer: &BundleSettledV1) -> HeadMoveRow {
    let layout = head
        .before
        .layout
        .clone()
        .zip(head.after.layout.clone())
        .map(|(before, after)| LayoutMoved { before, after });
    let last = head.forks.last();
    let how = if last.is_some_and(|f| f.state == ForkState::Switched) {
        HeadMoveHow::Switch
    } else {
        HeadMoveHow::Merge
    };
    HeadMoveRow {
        head_move: answer.pin.head_move,
        before: head.before.text.clone(),
        after: head.after.text.clone(),
        how,
        fork: last.map_or(DocumentId::head(entity), |f| f.fork),
        at: act.cx.at,
        undone: false,
        bundle: Some(answer.request_id),
        layout,
    }
}

fn leaf(
    entry: &BundleEntryV1,
    text: &str,
    salt: [u8; 32],
    covered: bool,
) -> Option<(BundleOpeningV1, SaltedLeafProofV1)> {
    let (kind, bytes) = match &entry.payload {
        BundlePayloadV1::Remove => return None,
        BundlePayloadV1::Symlink(bytes) => (BundleKindV1::Symlink, bytes.as_slice()),
        BundlePayloadV1::OpaqueBlob { bytes, .. } => (BundleKindV1::OpaqueBlob, bytes.as_slice()),
        BundlePayloadV1::TextLayout { .. } => (BundleKindV1::TextLayout, text.as_bytes()),
    };
    let opening = BundleOpeningV1 {
        file_id: entry.file_id,
        entity: entry.entity,
        kind,
        salt,
        leaf_index: 0,
        tree_size: 0,
    };
    let proof = SaltedLeafProofV1 {
        path_bytes: entry.path_bytes.clone(),
        mode: entry.mode as u32,
        leaf_digest: SaltedLeafProofV1::digest(&salt, bytes),
        siblings: Vec::new(),
        tree_root: TreeId([0; 32]),
        verified_by_receipt: covered,
    };
    Some((opening, proof))
}

fn conflict(
    act: &Act,
    args: &StageBundleV1,
    heads: &Heads,
    mut answer: BundleSettledV1,
    conflicting_paths: Vec<Vec<u8>>,
) -> Result<Answer, Refusal> {
    let mut current = Vec::new();
    let mut base = Vec::new();
    let mut proposed = Vec::new();
    for entry in &args.entries {
        let actual = &heads[&entry.entity].read.text;
        let expected = match &entry.expected_head {
            Some(at) => {
                act.text(DocumentId::head(entry.entity), Some(&at.text))?
                    .text
            }
            None => actual.clone(),
        };
        let requested = match &entry.payload {
            BundlePayloadV1::TextLayout {
                text: Some(text), ..
            } => text,
            _ => &expected,
        };
        let salt = act.core.act_random()?;
        current.extend(leaf(entry, actual, salt, false));
        base.extend(leaf(entry, &expected, salt, false));
        proposed.extend(leaf(entry, requested, salt, false));
    }
    let tree = |leaves| BundleProjectionV1::build(leaves).tree_id;
    answer.tree_id = tree(current);
    answer.merge_tree = MergeTree {
        terms: vec![answer.tree_id, tree(base), tree(proposed)],
    };
    answer.conflicts = Some(BundleConflictV1 {
        tree: answer.merge_tree.clone(),
        conflicting_paths,
        derived_claim_hints: Vec::new(),
    });
    done(&answer, Batch::new(), None)
}

pub(super) fn stage(act: &Act, args: StageBundleV1) -> Result<Answer, Refusal> {
    validate(&args)?;
    if let Some(answer) = generation::replay(act, &args)? {
        return done(&answer, Batch::new(), None);
    }
    let grant = act.core.grant_basis();
    let grant_digest = Id::of(Purpose::new("documents.grant"), &[&encode(&grant)]);
    let head_move = Id::of(
        super::PURPOSE_HEAD_MOVE,
        &[b"bundle", &args.request_id.to_stored()],
    );
    let mut pin = BundlePinV1 {
        act: act.cx.act,
        initial_revisions: Vec::new(),
        source_placements: Vec::new(),
        symbol_leases: Vec::new(),
        grant_digest,
        policy: generation::policy(act, &args)?,
        parents: args.parents.clone(),
        predecessors: args.predecessors.clone(),
        head_move,
        openings: Vec::new(),
    };
    let mut heads = pin_heads(act, &args, &mut pin)?;
    let leases = generation::Leases::acquire(act, &args, &mut pin)?;
    let mut answer = BundleSettledV1 {
        request_id: args.request_id,
        change_id: args.change_id,
        tree_id: TreeId([0; 32]),
        merge_tree: MergeTree {
            terms: vec![TreeId([0; 32])],
        },
        pin,
        proofs: Vec::new(),
        receipt_covered: false,
        settled_forks: Vec::new(),
        conflicts: None,
    };
    let stale: Vec<_> = args
        .entries
        .iter()
        .filter(|entry| {
            entry
                .expected_head
                .as_ref()
                .is_some_and(|at| *at != heads[&entry.entity].before)
        })
        .map(|entry| entry.path_bytes.clone())
        .collect();
    if !stale.is_empty() {
        return conflict(act, &args, &heads, answer, stale);
    }
    let (imported, mut batch, rows) = imports(act, &args, &heads, &mut answer.pin)?;
    batch = batch.and(settle(
        act,
        &args,
        &mut heads,
        rows,
        &imported,
        &mut answer,
    )?);
    for &(entity, _, version) in &answer.pin.source_placements {
        batch = batch.expect(entity_key(entity), Expected::Version(version));
    }
    let covered = !args.checkpoint_unverified;
    let mut leaves = Vec::new();
    for entry in &args.entries {
        let head = &heads[&entry.entity];
        let movement = moved(act, entry.entity, head, &answer);
        batch = batch.and(act.put_head_move(&act.cx.place, entry.entity, &movement)?);
        batch = batch.and(generation::revision(act, &args, entry, head.after.clone())?);
        let text = &imported.text[&DocumentId::head(entry.entity)];
        leaves.extend(leaf(entry, text, act.core.act_random()?, covered));
    }
    let projection = BundleProjectionV1::build(leaves);
    answer.tree_id = projection.tree_id;
    answer.merge_tree = MergeTree {
        terms: vec![projection.tree_id],
    };
    (answer.pin.openings, answer.proofs) = projection.leaves.into_iter().unzip();
    answer.receipt_covered = covered;
    batch = batch.and(generation::record(act, &args, answer.clone(), leases)?);
    done(&answer, batch, Some(receipts::BUNDLED))
}

/// Any member's move takes the generation back, once. Memory restores words and layout
/// from their original sources. The immutable request still answers a replay after undo.
pub(super) fn undo(act: &Act, args: UndoAcceptArgs, request: Id) -> Result<Answer, Refusal> {
    let gone = || Refusal::new(words::NO_SUCH_HEAD_MOVE, "no live bundle move is shown");
    let generation = generation::load(act, request)?.ok_or_else(gone)?;
    let answer = &generation.answer;
    if answer.pin.head_move != args.head_move {
        return Err(gone());
    }
    let mut steps = Vec::new();
    let mut moves = Vec::new();
    for &(entity, place, _) in &answer.pin.source_placements {
        let head = native_head(act, entity)?;
        let key = head_move_key(entity, args.head_move);
        let movement: HeadMoveRow = stored(act.view.get(&key).ok_or_else(gone)?)?;
        if movement.undone || movement.bundle != Some(request) || place != act.cx.place {
            return Err(gone());
        }
        let (before, after) = match &movement.layout {
            Some(layout) => (Some(layout.before.clone()), Some(layout.after.clone())),
            None => (None, None),
        };
        if head.before.text != movement.after || head.before.layout != after {
            return Err(Refusal::new(
                words::BASE_MOVED,
                "a bundle head moved since acceptance",
            ));
        }
        steps.push(ImportStep {
            kind: head.kind,
            into: DocumentId::head(entity),
            action: ImportAction::Restore {
                before: DocumentCut {
                    text: movement.before.clone(),
                    layout: before,
                },
                after: head.before,
                source: act.source(),
            },
        });
        moves.push((entity, movement));
    }
    let (imported, mut batch) = act.memory.import_batch(act.view, &act.writer(), steps)?;
    batch = batch.and(generation.restore_symbols(act)?);
    let mut result = Settled {
        forks: Vec::new(),
        head: None,
    };
    let undo = Id::of(
        super::PURPOSE_HEAD_MOVE,
        &[&args.head_move.to_stored(), &act.cx.act.to_stored()],
    );
    for ((entity, mut movement), cut) in moves.into_iter().zip(imported.cuts) {
        movement.undone = true;
        batch = batch.and(act.put_head_move(&act.cx.place, entity, &movement)?);
        let layout = movement
            .layout
            .map(|m| m.after)
            .zip(cut.layout)
            .map(|(before, after)| LayoutMoved { before, after });
        let row = HeadMoveRow {
            head_move: undo,
            before: movement.after,
            after: cut.text,
            how: HeadMoveHow::Undo,
            fork: movement.fork,
            at: act.cx.at,
            undone: false,
            bundle: Some(request),
            layout,
        };
        batch = batch.and(act.put_head_move(&act.cx.place, entity, &row)?);
        if entity == args.entity {
            result.head = Some(row.after);
        }
    }
    for settled in &answer.settled_forks {
        for fork in &settled.forks {
            result.forks.push(ForkSettled {
                head_move: Some(undo),
                ..fork.clone()
            });
        }
    }
    done(&result, batch, Some(receipts::UNDONE))
}
