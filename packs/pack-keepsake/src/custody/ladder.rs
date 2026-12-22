//! The three direct writes on a kept model. Archive and restore move one bit of its root and
//! undo each other. Delete takes the root with every part in one commit, one way.

use super::*;
use crate::NO_DELETE;
use core_pack_api::rows::memory::{SourcesOf, SourcesSeen};
use std::collections::BTreeSet;

/// `keepsake.archive` and `keepsake.restore`: the parts, the file's use, the place and the
/// settings frozen at keep stay as they stand. A model already so is not written.
pub(super) fn set_archived(
    cx: &ActContext,
    view: &dyn View,
    args_bytes: &[u8],
    core: &dyn CoreCalls,
    archived: bool,
) -> Result<Answer, Refusal> {
    let which: WhichArgs = decode_strict(args_bytes)?;
    let caller = direct_person(cx, core)?;
    let (row, mut root) = read_root(cx, view, core, which.id)
        .ok_or_else(|| unavailable("keepsake is unavailable at this place"))?;
    if root.is_archived() == archived {
        return Ok(echo(&which, Batch::new()));
    }
    let key = kept_key(which.id);
    let memory = core.memory();
    // The policy frozen at keep decides here, never the live setting.
    let sources = match root.parent_erase_takes_it() {
        Some(true) => parents_again(
            root.parent_count,
            memory.sources_seen(view, &key),
            memory.sources_of(view, &key),
        ),
        Some(false) => Some(Vec::new()),
        None => None,
    }
    .ok_or_else(|| unavailable("keepsake sources are unavailable"))?;
    root.archived = Some(archived);
    let draft = Draft::in_form(key.clone(), kinds::KEPT, row.place, &root)
        .map_err(|_| invalid("failed to encode kept keepsake"))?;
    let wcx = WriteContext {
        writer: caller.writer,
        at: cx.at,
    };
    let mut batch = memory
        .put_table_row(view, &kind_kept(), &wcx, draft, &sources)
        .map_err(|_| unavailable("keepsake sources are unavailable"))?;
    ensure_expect(&mut batch, key, Expected::Version(row.version()));
    Ok(echo(&which, batch))
}

/// `keepsake.delete`. The live setting is asked before the model is looked up, so its refusal
/// tells nothing of the model. Memory takes the whole reach or refuses in its own word.
pub(super) fn delete(
    cx: &ActContext,
    view: &dyn View,
    args_bytes: &[u8],
    core: &dyn CoreCalls,
) -> Result<Answer, Refusal> {
    let which: WhichArgs = decode_strict(args_bytes)?;
    let caller = direct_person(cx, core)?;
    if cx.settings.get(&NO_DELETE) == Some(&Value::Bool(true)) {
        return Err(unavailable("keepsake.no_delete is on"));
    }
    let (row, _) = read_root(cx, view, core, which.id)
        .ok_or_else(|| unavailable("keepsake is unavailable at this place"))?;
    let key = kept_key(which.id);
    let wcx = WriteContext {
        writer: caller.writer,
        at: cx.at,
    };
    let mut batch = core.memory().delete_own_kind(view, &wcx, &key)?;
    ensure_expect(&mut batch, key, Expected::Version(row.version()));
    Ok(echo(&which, batch))
}

fn echo(which: &WhichArgs, batch: Batch) -> Answer {
    Answer {
        output: encode_postcard(which),
        batch,
        ..Answer::default()
    }
}

/// What a write of a root its parents take names as its sources, so that the lineage it was
/// kept with is the lineage it still has. `None`: Memory's two answers do not prove all
/// `parent_count` parents standing, and the root is not written.
///
/// Memory gives the row the sources its last write names. With every parent shown the write
/// names exactly those keys again. With one withheld it names none: that adds nothing to the
/// lineage, which Memory then leaves as it stands. The shown part alone is never handed in.
fn parents_again(
    parent_count: u64,
    seen: Option<SourcesSeen>,
    named: Option<SourcesOf>,
) -> Option<Vec<RowKey>> {
    let (seen, named) = (seen?, named?);
    let people: BTreeSet<&RowKey> = named
        .shown
        .iter()
        .filter(|key| key.table == TABLE_ENTITY && Id::from_stored(&key.key).is_some())
        .collect();
    let every_parent_stands = seen.gone == 0
        && seen.shown.checked_add(seen.withheld) == usize::try_from(parent_count).ok()
        && named.shown.len() == seen.shown
        && named.not_shown == seen.withheld
        && people.len() == seen.shown;
    if !every_parent_stands {
        return None;
    }
    Some(if named.not_shown == 0 {
        named.shown
    } else {
        Vec::new()
    })
}

#[cfg(test)]
mod unit_tests {
    use super::*;
    use core_pack_api::base::fingerprint::Purpose;
    use proptest::prelude::*;

    const SHOWN: u8 = 0;
    const GONE: u8 = 2;

    proptest! {
        // Each parent is shown to the act, withheld from it, or gone. Memory gives a row the
        // sources its last write names, except that a write naming none leaves the lineage of
        // a row with a source the act is not shown.
        #[test]
        fn a_flip_leaves_the_whole_lineage_or_is_refused(
            sight in proptest::collection::vec(SHOWN..=GONE, 1..12),
        ) {
            let parents: Vec<RowKey> = (0..sight.len()).map(|slot| {
                let person = Id::of(Purpose::new("keepsake.test.parent"), &[&slot.to_le_bytes()]);
                RowKey::by_id(TABLE_ENTITY, person)
            }).collect();
            let of = |kind: u8| -> Vec<RowKey> {
                parents.iter().zip(&sight).filter(|(_, is)| **is == kind)
                    .map(|(key, _)| key.clone()).collect()
            };
            let (shown, gone) = (of(SHOWN), of(GONE).len());
            let not_shown = parents.len() - shown.len();
            let seen = SourcesSeen { shown: shown.len(), withheld: not_shown - gone, gone };
            let named = SourcesOf { shown: shown.clone(), not_shown };
            let count = parents.len() as u64;
            let again = parents_again(count, Some(seen), Some(named.clone()));
            prop_assert_eq!(again.is_some(), gone == 0);
            if let Some(again) = again {
                let after = if not_shown != 0 && again.is_empty() { &parents } else { &again };
                prop_assert_eq!(after, &parents);
            }

            // Answers that miss a parent, add one or contradict each other prove nothing.
            for other in [count - 1, count + 1] {
                prop_assert_eq!(parents_again(other, Some(seen), Some(named.clone())), None);
            }
            prop_assert_eq!(parents_again(count, None, Some(named.clone())), None);
            prop_assert_eq!(parents_again(count, Some(seen), None), None);
            let one_more = SourcesOf { not_shown: not_shown + 1, ..named.clone() };
            prop_assert_eq!(parents_again(count, Some(seen), Some(one_more)), None);
            // A key named twice, or one of another table, stands for no parent.
            if let Some((last, others)) = shown.split_last() {
                let part = RowKey::new(kinds::DECISION, last.key.clone());
                for stranger in others.first().cloned().into_iter().chain([part]) {
                    let mut keys = others.to_vec();
                    keys.push(stranger);
                    let named = SourcesOf { shown: keys, not_shown };
                    prop_assert_eq!(parents_again(count, Some(seen), Some(named)), None);
                }
            }
        }
    }
}
