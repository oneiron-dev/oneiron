//! Local draft agreements and travelling, individually erasable parts of kept models.

use super::*;
use crate::declaration::kind_decision;
use crate::forms::{Decision, DecisionArgs};
use std::collections::BTreeSet;

/// The keeper's own words. They stand in the keeper's part alone, so erasing the keeper takes them.
#[derive(Clone, Serialize, Deserialize)]
struct KeeperText {
    name: String,
    // Left out when none is given, so a part stored before this field still reads.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    stated: Option<Stated>,
}

#[derive(Serialize, Deserialize)]
struct LinkRow {
    id: Id,
    person: Id,
    slot: u64,
    yes: Option<ParentDecision>,
    keeper: Option<KeeperText>,
}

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

fn link_prefix(id: Id) -> Vec<u8> {
    let mut bytes = prefix(id);
    bytes.extend_from_slice(b"p/");
    bytes
}

fn link_key(id: Id, slot: u64) -> RowKey {
    let mut bytes = link_prefix(id);
    bytes.extend_from_slice(&slot.to_be_bytes());
    RowKey::new(kinds::DECISION, bytes)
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
    let mut acts = BTreeSet::new();
    decisions
        .windows(2)
        .all(|w| w[0].parent.to_stored() < w[1].parent.to_stored())
        && decisions
            .iter()
            .all(|d| d.yes && parents.contains(&d.parent) && acts.insert(d.act))
        && latest_words(decisions) == words
}

pub(super) fn add_links(
    view: &dyn View,
    core: &dyn CoreCalls,
    wcx: &WriteContext,
    draft: &DraftRow,
    mut batch: Batch,
) -> Result<Batch, Refusal> {
    // A promoted set is complete and sorted in the same order as the parents.
    let mut agreements = draft.decisions.iter();
    for (slot, person) in draft.participants() {
        let part = LinkRow {
            id: draft.id,
            person,
            slot,
            yes: agreements.next().cloned(),
            keeper: (person == draft.keeper).then(|| KeeperText {
                name: draft.name.clone(),
                stated: draft.stated.clone(),
            }),
        };
        let row = Draft::in_form(
            link_key(draft.id, slot),
            kinds::DECISION,
            draft.place,
            &part,
        )
        .map_err(|_| invalid("failed to encode keepsake link"))?;
        batch = batch.and(put_part(view, core, wcx, row, person)?);
    }
    Ok(batch)
}

fn put_part(
    view: &dyn View,
    core: &dyn CoreCalls,
    wcx: &WriteContext,
    row: Draft,
    person: Id,
) -> Result<Batch, Refusal> {
    let key = row.key.clone();
    if view.get(&key).is_some() {
        return Err(unavailable("keepsake part already exists"));
    }
    let source = RowKey::by_id(TABLE_ENTITY, person);
    let mut batch = core
        .memory()
        .put_table_row(view, &kind_decision(), wcx, row, &[source])
        .map_err(|_| unavailable("keepsake part is unavailable"))?;
    ensure_expect(&mut batch, key, Expected::Absent);
    Ok(batch)
}

fn sourced_from(view: &dyn View, core: &dyn CoreCalls, key: &RowKey, person: Id) -> bool {
    let Some(seen) = core.memory().sources_seen(view, key) else {
        return false;
    };
    match (seen.shown, seen.withheld, seen.gone) {
        (1, 0, 0) => core.memory().sources_of(view, key).is_some_and(|sources| {
            sources.not_shown == 0 && sources.shown == [RowKey::by_id(TABLE_ENTITY, person)]
        }),
        (0, 1, 0) => true,
        _ => false,
    }
}

impl LinkRow {
    fn valid_for(&self, root: &KeptRow) -> bool {
        self.id == root.id
            && self.slot <= root.parent_count
            && (self.slot != 0 || (self.keeper.is_some() && self.yes.is_none()))
            && self
                .yes
                .as_ref()
                .is_none_or(|d| d.parent == self.person && d.yes)
            && self
                .keeper
                .as_ref()
                .is_none_or(|text| validate_name(&text.name).is_ok())
    }

    // Missing slots are legitimate; contradictory ranks or roles are not evidence.
    fn conflicts(&self, other: &Self) -> bool {
        self.person == other.person
            || self.slot == other.slot
            || (self.keeper.is_some() && other.keeper.is_some())
            || (self.slot != 0
                && other.slot != 0
                && self.slot.cmp(&other.slot)
                    != self.person.to_stored().cmp(&other.person.to_stored()))
            || matches!((&self.yes, &other.yes), (Some(a), Some(b)) if a.act == b.act)
    }
}

/// A view-local join. No serializer: these fields never go back on the root.
pub(super) struct VisibleKept {
    pub(super) root: KeptRow,
    parents: BTreeMap<Id, (RowKey, Id)>,
    keeper: Option<(Id, KeeperText)>,
    decisions: Vec<ParentDecision>,
}

pub(super) fn join_links(root: KeptRow, view: &dyn View, core: &dyn CoreCalls) -> VisibleKept {
    let mut links = Vec::new();
    for (raw, row) in view.scan(&kinds::DECISION, &link_prefix(root.id)) {
        if row.kind != kinds::DECISION || row.place != root.place {
            continue;
        }
        let Ok(link) = row.read_in_form::<LinkRow>() else {
            continue;
        };
        let key = link_key(root.id, link.slot);
        if raw == key.key && link.valid_for(&root) && sourced_from(view, core, &key, link.person) {
            links.push((link, key, row.version()));
        }
    }
    let mut kept = VisibleKept {
        root,
        parents: BTreeMap::new(),
        keeper: None,
        decisions: Vec::new(),
    };
    for (i, (link, key, version)) in links.iter().enumerate() {
        if links
            .iter()
            .enumerate()
            .any(|(j, (other, _, _))| i != j && link.conflicts(other))
        {
            continue;
        }
        if link.slot != 0 {
            kept.parents.insert(link.person, (key.clone(), *version));
            kept.decisions.extend(link.yes.clone());
        }
        if let Some(text) = &link.keeper {
            kept.keeper = Some((link.person, text.clone()));
        }
    }
    kept
}

impl VisibleKept {
    pub(super) fn parent(&self, id: Id) -> Option<&(RowKey, Id)> {
        self.parents.get(&id)
    }

    pub(super) fn summary(&self) -> Summary {
        let mut parents: Vec<_> = self.parents.keys().copied().collect();
        parents.sort_by_key(Id::to_stored);
        Summary {
            id: self.root.id,
            name: self.keeper.as_ref().map(|(_, text)| text.name.clone()),
            parents,
            place: self.root.place,
            date: self.root.kept_at,
            made: self.keeper.as_ref().map(|&(outside, _)| Made { outside }),
            size: self.root.file.size,
            state: SummaryState::Kept,
            parent_count: self.root.parent_count,
        }
    }

    pub(super) fn to_read_reply(
        mut self,
        view: &dyn View,
        core: &dyn CoreCalls,
        current: Option<(Id, CopyTaken)>,
    ) -> ReadReply {
        let summary = self.summary();
        let root = &self.root;
        let initial: BTreeSet<_> = self.decisions.iter().map(|d| d.act).collect();
        let prefix = prefix(root.id);
        for (raw, row) in view.scan(&kinds::DECISION, &prefix) {
            if raw.len() != prefix.len() + root.id.to_stored().len()
                || row.kind != kinds::DECISION
                || row.place != root.place
            {
                continue;
            }
            let Ok(part) = row.read_in_form::<DecisionRow>() else {
                continue;
            };
            let d = part.decision;
            let key = decision_key(root.id, d.act);
            if part.id == root.id
                && raw == key.key
                && self.parent(d.parent).is_some()
                && !initial.contains(&d.act)
                && sourced_from(view, core, &key, d.parent)
            {
                self.decisions.push(d);
            }
        }
        let (decisions, agreed, words) = project(&summary.parents, self.decisions);
        let (keeper, stated) = self.keeper.map(|(id, text)| (id, text.stated)).unzip();
        ReadReply {
            summary,
            corpus_hash: BlobHash(root.corpus_hash),
            items: root.items,
            keeper,
            proposed_at: root.proposed_at,
            kept_at: Some(root.kept_at),
            file: root.file.to_meta(),
            agreed,
            words,
            settings_at_keep: Some(self.root.settings_at_keep),
            decisions,
            copies: copies::history(view, self.root.id, self.root.place, current),
            stated: stated.flatten(),
            run_link: self.root.run_link,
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
    kept: &VisibleKept,
    version: Id,
    decision: ParentDecision,
) -> Result<Batch, Refusal> {
    let id = kept.root.id;
    let person = decision.parent;
    let (link, link_version) = kept
        .parent(person)
        .ok_or_else(|| not_parent("caller is not a named parent of this keepsake"))?;
    if kept.decisions.iter().any(|d| d.act == decision.act) {
        return Err(unavailable("keepsake decision already exists"));
    }
    let (voter, voter_version) = verify_person_row(view, core, person, true)?;
    let key = decision_key(id, decision.act);
    let part = DecisionRow { id, decision };
    let row = Draft::in_form(key, kinds::DECISION, kept.root.place, &part)
        .map_err(|_| invalid("failed to encode keepsake decision"))?;
    let mut batch = put_part(view, core, wcx, row, person)?;
    ensure_expect(&mut batch, link.clone(), Expected::Version(*link_version));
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
    save(cx, view, core, wcx, draft, Save::Yes(version))
}

#[cfg(test)]
mod unit_tests {
    use super::*;
    use core_pack_api::base::fingerprint::Purpose;
    use core_pack_api::rows::form;
    use proptest::prelude::*;

    // The keeper's part as it was stored before a statement could stand in it.
    #[derive(Serialize)]
    struct EarlierText {
        name: String,
    }

    #[derive(Serialize)]
    struct EarlierLink {
        id: Id,
        person: Id,
        slot: u64,
        yes: Option<ParentDecision>,
        keeper: Option<EarlierText>,
    }

    #[test]
    fn rows_stored_before_statements_still_read_and_keep_their_bytes() {
        let id = Id::of(Purpose::new("keepsake.test.model"), &[b"earlier"]);
        let person = Id::of(Purpose::new("keepsake.test.person"), &[b"keeper"]);
        let earlier = form::encode(&EarlierLink {
            id,
            person,
            slot: 0,
            yes: None,
            keeper: Some(EarlierText {
                name: "Earlier".into(),
            }),
        })
        .unwrap();
        let link: LinkRow = form::decode(&earlier).expect("an earlier part reads");
        let text = link.keeper.as_ref().unwrap();
        assert_eq!(text.name, "Earlier");
        assert_eq!(text.stated, None);
        assert_eq!(form::encode(&link).unwrap(), earlier);

        let draft = DraftRow {
            id,
            name: "Earlier".into(),
            parents: vec![person],
            place: Place::whole_world(id),
            corpus_hash: [1; 32],
            items: 1,
            keeper: person,
            proposed_at: Moment(1),
            file: StoredFile {
                name: MODEL_FILE_NAME.into(),
                hash: [2; 32],
                size: 8,
            },
            decisions: Vec::new(),
            words: String::new(),
            stated: None,
            run_link: None,
        };
        let stored = form::encode(&draft).unwrap();
        assert!(!stored.windows(6).any(|bytes| bytes == b"stated"));
        assert_eq!(form::decode::<DraftRow>(&stored).unwrap(), draft);
    }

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
