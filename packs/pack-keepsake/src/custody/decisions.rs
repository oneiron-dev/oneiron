//! Local draft agreements and immutable, travelling decisions on kept models.

use super::*;
use crate::declaration::kind_decision;
use crate::forms::{Decision, DecisionArgs};

#[derive(Serialize, Deserialize)]
struct DecisionRow {
    id: Id,
    decision: ParentDecision,
}

fn prefix(id: Id) -> Vec<u8> {
    let mut bytes = id.to_stored().to_vec();
    bytes.push(b'/');
    bytes
}

fn decision_key(id: Id, act: Id) -> RowKey {
    let mut bytes = prefix(id);
    bytes.extend_from_slice(&act.to_stored());
    RowKey::new(kinds::DECISION, bytes)
}

fn chronological(d: &ParentDecision) -> (Moment, [u8; 33]) {
    (d.at, d.act.to_stored())
}

fn latest_words(decisions: &[ParentDecision]) -> &str {
    decisions
        .iter()
        .max_by_key(|d| chronological(d))
        .map_or("", |d| d.words.as_str())
}

// Inline decisions are always a canonical set of distinct draft agreements. Only
// the separately keyed parts may repeat a parent or record a negative decision.
pub(super) fn valid_agreements(parents: &[Id], decisions: &[ParentDecision], words: &str) -> bool {
    decisions
        .windows(2)
        .all(|w| w[0].parent.to_stored() < w[1].parent.to_stored())
        && decisions
            .iter()
            .all(|d| d.yes && parents.contains(&d.parent))
        && latest_words(decisions) == words
}

pub(super) fn join_parts(kept: &mut KeptRow, view: &dyn View, core: &dyn CoreCalls) {
    for (raw, row) in view.scan(&kinds::DECISION, &prefix(kept.id)) {
        if row.kind != kinds::DECISION || row.place != kept.place {
            continue;
        }
        let Ok(part) = row.read_in_form::<DecisionRow>() else {
            continue;
        };
        let key = decision_key(kept.id, part.decision.act);
        if part.id == kept.id
            && raw == key.key
            && kept.parents.contains(&part.decision.parent)
            && sources_complete(view, core, &key, 1)
        {
            kept.decisions.push(part.decision);
        }
    }
}

pub(super) fn project(
    parents: &[Id],
    mut history: Vec<ParentDecision>,
) -> (Vec<Decision>, Vec<Id>, String) {
    history.sort_by_key(chronological);
    let mut last = BTreeMap::new();
    let mut decisions = Vec::with_capacity(history.len());
    for d in history {
        last.insert(d.parent, d.yes);
        decisions.push(Decision {
            parent: d.parent,
            at: d.at,
            yes: d.yes,
            words: d.words,
        });
    }
    let agreed = parents
        .iter()
        .copied()
        .filter(|parent| last.get(parent) == Some(&true))
        .collect();
    let words = decisions
        .last()
        .map(|d| d.words.clone())
        .unwrap_or_default();
    (decisions, agreed, words)
}

pub(super) fn decide(
    cx: &ActContext,
    view: &dyn View,
    args_bytes: &[u8],
    core: &dyn CoreCalls,
    yes: bool,
) -> Result<Answer, Refusal> {
    let DecisionArgs { id, words } = decode_strict(args_bytes)?;
    let caller = direct_person(cx, core)?;
    let wcx = WriteContext {
        writer: caller.writer,
        at: cx.at,
    };
    let decision = ParentDecision {
        parent: caller.id,
        act: cx.act,
        at: cx.at,
        yes,
        words,
    };

    // A pending draft keeps its original terms, even after the setting is cleared.
    let (batch, state) = if let Some((row, draft)) = read_visible_draft(cx, view, core, id) {
        if read_own_table_row(view, core, &kept_key(id)).is_some() {
            return Err(unavailable("keepsake is already kept"));
        }
        require_parent(&draft.parents, caller.id)?;
        let version = row.version();
        if yes {
            agree(cx, view, core, &wcx, draft, version, decision)?
        } else {
            let key = draft_key(id);
            let (voter, voter_version) = verify_person_row(view, core, caller.id, true)?;
            let mut batch = core
                .memory()
                .delete_own_kind(view, &wcx, &key)
                .map_err(|_| unavailable("pending keepsake draft is unavailable"))?;
            ensure_expect(&mut batch, key, Expected::Version(version));
            ensure_expect(&mut batch, voter, Expected::Version(voter_version));
            (batch, ReplyState::Ended)
        }
    } else {
        let (row, kept) = read_visible_kept(cx, view, core, id)
            .ok_or_else(|| unavailable("keepsake is unavailable at this place"))?;
        if parents_yes_required(cx) {
            return Err(unavailable("keepsake is already kept"));
        }
        require_parent(&kept.parents, caller.id)?;
        let batch = append(view, core, &wcx, &kept, row.version(), decision)?;
        (batch, ReplyState::Kept)
    };
    Ok(Answer {
        output: encode_postcard(&Reply { id, state }),
        batch,
        ..Answer::default()
    })
}

fn require_parent(parents: &[Id], id: Id) -> Result<(), Refusal> {
    if !parents.contains(&id) {
        return Err(not_parent("caller is not a named parent of this keepsake"));
    }
    Ok(())
}

fn append(
    view: &dyn View,
    core: &dyn CoreCalls,
    wcx: &WriteContext,
    kept: &KeptRow,
    version: Id,
    decision: ParentDecision,
) -> Result<Batch, Refusal> {
    let id = kept.id;
    let key = decision_key(id, decision.act);
    if kept.decisions.iter().any(|d| d.act == decision.act)
        || read_own_table_row(view, core, &key).is_some()
    {
        return Err(unavailable("keepsake decision already exists"));
    }
    let (voter, voter_version) = verify_person_row(view, core, decision.parent, true)?;
    let part = DecisionRow { id, decision };
    let row = Draft::in_form(key.clone(), kinds::DECISION, kept.place, &part)
        .map_err(|_| invalid("failed to encode keepsake decision"))?;
    let mut batch = core
        .memory()
        .put_table_row(
            view,
            &kind_decision(),
            wcx,
            row,
            std::slice::from_ref(&voter),
        )
        .map_err(|_| unavailable("keepsake decision is unavailable"))?;
    ensure_expect(&mut batch, key, Expected::Absent);
    ensure_expect(&mut batch, kept_key(id), Expected::Version(version));
    ensure_expect(&mut batch, voter, Expected::Version(voter_version));
    Ok(batch)
}

fn agree(
    cx: &ActContext,
    view: &dyn View,
    core: &dyn CoreCalls,
    wcx: &WriteContext,
    mut draft: DraftRow,
    version: Id,
    decision: ParentDecision,
) -> Result<(Batch, ReplyState), Refusal> {
    let voter = decision.parent;
    if draft
        .decisions
        .iter()
        .any(|d| d.parent == voter || d.act == decision.act)
    {
        return Err(unavailable("parent has already agreed to this keepsake"));
    }
    draft.decisions.push(decision);
    draft.decisions.sort_by_key(|d| d.parent.to_stored());
    draft.words = latest_words(&draft.decisions).to_owned();
    let is_final = draft.decisions.len() == draft.parents.len();

    let mut parent_keys = Vec::with_capacity(draft.parents.len());
    let mut parent_versions = Vec::with_capacity(draft.parents.len());
    for &parent in &draft.parents {
        let require_in = is_final || parent == voter;
        let (key, version) = verify_person_row(view, core, parent, require_in)?;
        parent_keys.push(key.clone());
        parent_versions.push((key, version));
    }

    let d_key = draft_key(draft.id);
    let k_key = kept_key(draft.id);
    let (mut batch, state) = if is_final {
        let batch = finalize(cx, view, core, wcx, draft, &parent_keys)?;
        (batch, ReplyState::Kept)
    } else {
        if !draft.is_well_formed(draft.id, cx.place) {
            return Err(unavailable("pending keepsake draft state is inconsistent"));
        }
        let row = Draft::in_form(d_key.clone(), kinds::DRAFT, cx.place, &draft)
            .map_err(|_| invalid("failed to encode keepsake draft"))?;
        let batch = core
            .memory()
            .put_table_row(view, &kind_draft(), wcx, row, &parent_keys)
            .map_err(|_| unavailable("named parent is unavailable"))?;
        (batch, ReplyState::Proposed)
    };
    ensure_expect(&mut batch, d_key, Expected::Version(version));
    ensure_expect(&mut batch, k_key, Expected::Absent);
    for (p_key, p_ver) in parent_versions {
        ensure_expect(&mut batch, p_key, Expected::Version(p_ver));
    }
    Ok((batch, state))
}

fn finalize(
    cx: &ActContext,
    view: &dyn View,
    core: &dyn CoreCalls,
    wcx: &WriteContext,
    draft: DraftRow,
    parent_keys: &[RowKey],
) -> Result<Batch, Refusal> {
    let d_key = draft_key(draft.id);
    let k_key = kept_key(draft.id);
    let file_hash = BlobHash(draft.file.hash);
    let bytes = core
        .read_blob(
            view,
            &d_key,
            &file_hash,
            ByteRange {
                from: 0,
                len: draft.file.size,
            },
        )
        .map_err(|_| unavailable("keepsake file bytes are unavailable"))?;
    validate_file_bytes(&draft.file.name, file_hash, draft.file.size, &bytes)?;

    let staged = core.stage_blob(&bytes)?;
    if staged != file_hash {
        return Err(invalid("staged model digest mismatch"));
    }

    let kept = draft.promote(cx)?;
    let kept_row_draft = Draft::in_form(k_key.clone(), kinds::KEPT, cx.place, &kept)
        .map_err(|_| invalid("failed to encode kept keepsake"))?;
    let put_kept = core
        .memory()
        .put_table_row(view, &kind_kept(), wcx, kept_row_draft, parent_keys)
        .map_err(|_| unavailable("named parent is unavailable"))?;
    let delete_draft = core
        .memory()
        .delete_own_kind(view, wcx, &d_key)
        .map_err(|_| unavailable("pending keepsake draft is unavailable"))?;

    Ok(put_kept.use_blob(k_key, staged).and(delete_draft))
}

#[cfg(test)]
mod unit_tests {
    use super::*;
    use core_pack_api::base::fingerprint::Purpose;
    use proptest::prelude::*;

    proptest! {
        #[test]
        fn history_and_last_answers_are_independent_of_arrival_order(
            votes in proptest::collection::vec((0usize..3, 0u64..4, any::<bool>(), ".{0,12}"), 0..32),
        ) {
            let mut parents = [0, 1, 2].map(|n| Id::of(Purpose::new("keepsake.test.parent"), &[&[n]]));
            parents.sort_by_key(Id::to_stored);
            let mut history: Vec<_> = votes.into_iter().enumerate()
                .map(|(i, (p, time, yes, words))| ParentDecision {
                    parent: parents[p],
                    act: Id::of(Purpose::new("keepsake.test.act"), &[&i.to_le_bytes()]),
                    at: Moment(time),
                    yes,
                    words,
                })
                .collect();
            let projected = project(&parents, history.clone());
            history.reverse();
            prop_assert_eq!(&projected, &project(&parents, history.clone()));
            let (decisions, agreed, words) = projected;
            prop_assert_eq!(decisions.len(), history.len());
            let latest = history.iter().max_by_key(|d| (d.at, d.act.to_stored()));
            prop_assert_eq!(words, latest.map_or("", |d| d.words.as_str()));
            let expected: Vec<_> = parents.into_iter().filter(|p| {
                history.iter().filter(|d| d.parent == *p)
                    .max_by_key(|d| (d.at, d.act.to_stored())).is_some_and(|d| d.yes)
            }).collect();
            prop_assert_eq!(agreed, expected);
        }
    }
}
