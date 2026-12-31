//! The core's own verbs, declared like a pack's (step 2, 4.1 rule 1). One file per notion; each
//! gives `pub(crate) fn verbs() -> Vec<crate::types::CoreVerb>`. Part A: Memory, Scope, Setting,
//! Pack, Project, Schedule. Part B: People, Grant, Machine, Secret, Line, Check-in, Replica, Vault.

pub mod opening;
pub mod part_a;
pub mod part_b;

use crate::types::CoreVerb;

/// Every verb of the core with its body, part A then part B.
pub fn all() -> Vec<CoreVerb> {
    let mut v = part_a::verbs();
    v.extend(part_b::verbs());
    v
}

/// The ruling ERASE-WAIT: the entry of an erase in the vault's activity, for the batch of the act that erases, so
/// both land in one commit or neither does. Every verb of the class `checkin.class.erase` joins it (memory.erase,
/// secret.erase, vault.erase). It sits at the vault's log place, where the vault's Owners read it, whatever place
/// the erased row had; it is keyed by the act. `erased` is the person the act erases, if any: their id is written
/// nowhere in it. It reaches Check-in's table of entries and nothing else.
pub(crate) fn erase_entry(
    cx: &core_pack_api::ActContext,
    verb: core_base::register::Name,
    what: core_checkin::Erased,
    erased: Option<core_people::PersonId>,
) -> core_rows::store::Batch {
    let entry = core_checkin::EraseEntry { by: cx.actor, verb, at: cx.at, what };
    core_checkin::record_erase(&entry, cx.act, erased, core_vault::log::log_place())
}

/// What THIS call of a core verb reaches beyond the effects its verb declares for every call (card
/// T15): a guarded effect bound to the change and not to the verb. The Gate's door asks it once per
/// act, with the view its judgement read, and hands the answer to `core_checkin::undeclared_guarded`
/// beside the verb's declared effects. A verb with no such effect reaches nothing more. The effect that says a verb
/// is an export (`checkin.effect.export`, card T10: the Owner's own export) is no such effect: it is not guarded
/// and both exports declare it for every call, so the door reads it from the declaration and nothing is answered here.
pub fn reaches(
    verb: &core_base::register::Name,
    cx: &core_pack_api::ActContext,
    view: &dyn core_rows::store::View,
    input: &[u8],
    facts: &crate::types::CoreFacts<'_>,
) -> Result<std::collections::BTreeSet<core_base::register::Name>, core_base::register::Refusal> {
    if *verb == part_b::checkin::WRITE_MODE_ROW {
        part_b::checkin::mode_change_reaches(view, input)
    } else if part_a::setting::changes_a_value(verb) {
        part_a::setting::change_reaches(verb, cx, view, input, facts)
    } else if *verb == part_a::scope::ADD_TO_ROOM || *verb == part_a::scope::ADD_TO_THREAD {
        part_a::scope::add_reaches(verb, cx, input, facts)
    } else if part_a::pack::BRING_INTO_FORCE.contains(verb) {
        part_a::pack::reaches(verb, cx, view, input, facts)
    } else if *verb == part_b::checkin::ANSWER {
        opening::answer_reaches(view, input)
    } else {
        Ok(std::collections::BTreeSet::new())
    }
}

/// Grant's answer for a body that gates one of its moves on a Grant power: the call is made directly (no other body
/// made it inside an act) and every holder of it (its actor, and the one it acts for) holds `power` at `reach` now, by
/// a Grant that is no proposal. An Owner holds every power through the Owner Grant, and that counts only where the
/// Gate proved this call an Owner's own at owner grade (`GrantBasis::Owner`): an Owner's key of a lesser grade acts as
/// anyone else. Anyone else holds it through a Grant an Owner gave (to a person or an agent alike). A registered act
/// power (`x.power.y`) is judged as the Gate judges it before a body runs (`judge_act_power_with_max_hops_folded`: a
/// named Grant, a role's power cell, a translated opening, honoring `grant.delegation.max_hops`); any other power by
/// Grant's `max_hops`-aware plain judgement (`judge_with_table_max_hops_folded`). ONE rule for every move of
/// the core that an Owner may hand on, so none of them asks "is the caller an Owner" where a Grant suffices.
pub(crate) fn caller_holds_power(
    cx: &core_pack_api::ActContext,
    view: &dyn core_rows::store::View,
    facts: &crate::types::CoreFacts<'_>,
    power: &core_base::register::Name,
    reach: &core_grant::Reach,
) -> bool {
    if facts.called_by.is_some() {
        return false;
    }
    let f = facts.folded;
    let chain = match reach {
        core_grant::Reach::Vault => part_b::chain_of(reach),
        core_grant::Reach::At(place) => {
            chain_at(view, place).unwrap_or_else(|_| core_scope::ParentChain::alone(*place))
        }
    };
    let descriptor = core_grant::verb_of_act_power(power)
        .and_then(|verb| facts.act_power_descriptor(&verb))
        .filter(|desc| desc.branch_power() == power);
    let pause_after = pause_after_in_force(view, facts.tables, &chain);
    let last_use_of = |id: &core_grant::GrantId| core_grant::access::last_use_of(view, id);
    let proved_owner = facts.grant_basis().is_direct_owner();
    let holds = |holder: &core_decls::grant::Holder| match &descriptor {
        Some(desc) => {
            let query = core_grant::ActPowerQuery {
                descriptor: desc,
                holder: *holder,
                reach,
                chain: &chain,
                route: core_grant::ActPowerRoute::Direct {
                    direct_owner_eligible: proved_owner,
                    machine_reach: core_grant::AgentReach::Acts,
                    run_grants: None,
                },
                context: core_grant::ActPowerContext::Live {
                    authority_now: facts.times.authority,
                    recording_now: facts.times.recording,
                    pause_after: &pause_after,
                    last_use_of: &last_use_of,
                },
                role_presets: None,
            };
            matches!(
                core_gate_read::judge::judge_act_power_with_max_hops_folded(
                    f,
                    &facts.tables.keys,
                    &chain,
                    &query,
                ),
                core_grant::ActPowerJudgement::Allowed(allowed) if !allowed.proposal_only
            )
        }
        None => match core_gate_read::judge::judge_with_table_max_hops_folded(
            f,
            &facts.tables.keys,
            holder,
            power,
            reach,
            f.role_table(),
            &chain,
            facts.times.authority,
        ) {
            core_grant::Verdict::Yes(allowed) => allowed.under.iter().all(|u| match u.basis {
                core_grant::Basis::Owner(_) => proved_owner,
                core_grant::Basis::Grant(id) => f.grant.grant(&id).is_some_and(|(g, _)| {
                    !g.kind.is_proposal()
                        && core_gate_read::judge::grant_chain_not_paused_with_view(
                            f,
                            view,
                            g,
                            &pause_after,
                            facts.times.recording,
                        )
                        .is_ok()
                }),
                _ => false,
            }),
            core_grant::Verdict::No(_) => false,
        },
    };
    holds(&cx.actor) && (cx.for_whom == cx.actor || holds(&cx.for_whom))
}

/// The value in force of the Setting that pauses an agent's unused access (`grant.agent_access_pauses_after_unused_ms`),
/// at `chain`, as the Gate's act-power judgement reads it.
pub(crate) fn pause_after_in_force(
    view: &dyn core_rows::store::View,
    tables: &core_pack::Tables,
    chain: &core_scope::ParentChain,
) -> core_decls::setting::Value {
    let key = core_decls::grant::keys::AGENT_ACCESS_PAUSES_AFTER_UNUSED_MS;
    if tables.keys.get(&key).is_none() {
        return core_decls::setting::Value::Absent;
    }
    let at = core_setting::ReadAt {
        chain: chain.clone(),
        ..core_setting::ReadAt::vault()
    };
    core_setting::value_in_force(view, &tables.keys, &key, &at)
        .map(|v| v.value)
        .unwrap_or(core_decls::setting::Value::Int(0))
}

/// The chain of parents a judgement at `place` reads: Project's links for a place inside a project, the place alone
/// for a whole world. ONE rule for Setting's read (`setting::read_at`) and for the reach of a read by id
/// ([`WithinReach`]), so the two cannot differ on a Grant that sits at a parent project.
pub(crate) fn chain_at(
    view: &dyn core_rows::store::View,
    place: &core_rows::scope::Place,
) -> Result<core_scope::ParentChain, core_base::register::Refusal> {
    match place.project {
        core_rows::scope::Axis::One(project) => core_project::parent_chain(view, core_project::ProjectId(project)),
        core_rows::scope::Axis::Whole => Ok(core_scope::ParentChain::alone(*place)),
    }
}

/// The rows a read by id may answer from: those within the caller's reach. A row is within reach when it sits inside
/// the place the call was judged at (there the Gate proved the caller's power), or when Grant says the caller holds
/// the verb's power at the row's own place now. A body of the core is handed the whole view, so a read that names a
/// thing by its id or lists things of many places (a line, a project, its seats, its parents, the Grants, the due
/// jobs, an erase's report, an item's Setting) reads through this: a thing beyond the caller's reach
/// is, for the notion's reader, not there, and the answer is the same word and the same bytes as for a thing that
/// does not exist. The reach is judged from the row's own place, the context, the folded Grants and the chain of the
/// place's project (Project's links, read through the same view), and the row is read once.
///
/// What this type cannot hold: a row's place is known only from the row (a key is a table and an id, and the seam's
/// `View` has no read of a place alone), so the inner view has read a row when its reach is judged. The judgement
/// comes before the row is handed to the notion's reader, never before the inner view's read.
// TRIAL[join-reach-before-read]: an inner view that records what it gives (the Gate's narrowed view) has recorded a row this type then hides, so the Gate's list of what a read was shown can name a thing beyond the caller's reach. No line of this crate mends it: the body is handed one view, and that view records. The mend is where the row is recorded: the Gate hands a core body's read a view that records only what the body's reader was given (this type's judgement, as a rule of the narrowed view), or hands this type a second view of the same commit that does not record, to read the place from.
pub(crate) struct WithinReach<'a> {
    view: &'a dyn core_rows::store::View,
    cx: &'a core_pack_api::ActContext,
    facts: &'a crate::types::CoreFacts<'a>,
    power: core_base::register::Name,
}

pub(crate) fn within_reach<'a>(
    cx: &'a core_pack_api::ActContext,
    view: &'a dyn core_rows::store::View,
    facts: &'a crate::types::CoreFacts<'a>,
    power: core_base::register::Name,
) -> WithinReach<'a> {
    WithinReach { view, cx, facts, power }
}

impl WithinReach<'_> {
    /// True when a row at `place` is within the caller's reach for the verb's power.
    pub(crate) fn covers(&self, place: &core_rows::scope::Place) -> bool {
        place.is_inside(&self.cx.place) || self.holds(&core_grant::Reach::At(*place), place)
    }

    /// The same judgement for a thing the fold holds and no row carries: a Grant, by the reach it was given at.
    pub(crate) fn covers_reach(&self, reach: &core_grant::Reach) -> bool {
        match reach {
            core_grant::Reach::At(place) => self.covers(place),
            core_grant::Reach::Vault => self.holds(reach, &self.cx.place),
        }
    }

    /// Grant's answer: the caller holds the verb's power at `reach` now.
    fn holds(&self, reach: &core_grant::Reach, chain_of: &core_rows::scope::Place) -> bool {
        let f = self.facts.folded;
        // The project's real chain, as Setting's read takes it: a Grant at a parent project reaches a row of a
        // sub-project. A chain that does not read is judged at the place alone, the narrower answer.
        let chain = chain_at(self.view, chain_of).unwrap_or_else(|_| core_scope::ParentChain::alone(*chain_of));
        core_gate_read::judge::judge_with_table_max_hops_folded(
            f,
            &self.facts.tables.keys,
            &self.cx.actor,
            &self.power,
            reach,
            f.role_table(),
            &chain,
            self.facts.times.authority,
        )
        .into_result()
        .is_ok()
    }
}

impl core_rows::store::View for WithinReach<'_> {
    fn get(&self, key: &core_rows::store::RowKey) -> Option<core_rows::store::Row> {
        self.view.get(key).filter(|row| self.covers(&row.place))
    }
    fn scan(&self, table: &core_base::register::Name, prefix: &[u8]) -> Vec<(Vec<u8>, core_rows::store::Row)> {
        self.view.scan(table, prefix).into_iter().filter(|(_, row)| self.covers(&row.place)).collect()
    }
    fn seq(&self) -> u64 {
        self.view.seq()
    }
    fn ahead(&self, keys: &[core_rows::store::RowKey]) {
        self.view.ahead(keys)
    }
    fn weighs(&self, begins: bool) -> bool {
        self.view.weighs(begins)
    }
    fn returns(&self, key: &core_rows::store::RowKey) {
        self.view.returns(key);
    }
    fn document_admitted(&self, entity: core_rows::memory::EntityId) -> bool {
        self.view.document_admitted(entity)
    }
    fn document_admitted_over(
        &self,
        staged: &dyn core_rows::store::StagedView,
        entity: core_rows::memory::EntityId,
    ) -> Option<bool> {
        self.view.document_admitted_over(staged, entity)
    }
    fn row_admitted_for_all_holders(&self, key: &core_rows::store::RowKey) -> Option<bool> {
        self.view.row_admitted_for_all_holders(key)
    }
    fn row_admitted_for_all_holders_over(
        &self,
        staged: &dyn core_rows::store::StagedView,
        key: &core_rows::store::RowKey,
    ) -> Option<bool> {
        self.view.row_admitted_for_all_holders_over(staged, key)
    }
    fn probe_search_index_get(
        &self,
        key: &core_rows::store::RowKey,
    ) -> Option<core_rows::store::Row> {
        if !core_rows::store::is_search_index_table(&key.table) {
            return None;
        }
        self.view
            .probe_search_index_get(key)
            .filter(|row| self.covers(&row.place))
    }
    fn probe_search_index_get_over(
        &self,
        staged: &dyn core_rows::store::StagedView,
        key: &core_rows::store::RowKey,
    ) -> Option<Option<core_rows::store::Row>> {
        if !core_rows::store::is_search_index_table(&key.table) {
            return Some(None);
        }
        self.view
            .probe_search_index_get_over(staged, key)
            .map(|opt| opt.filter(|row| self.covers(&row.place)))
    }
    fn probe_search_index_scan(
        &self,
        table: &core_base::register::Name,
        prefix: &[u8],
    ) -> Vec<(Vec<u8>, core_rows::store::Row)> {
        if !core_rows::store::is_search_index_table(table) {
            return Vec::new();
        }
        self.view
            .probe_search_index_scan(table, prefix)
            .into_iter()
            .filter(|(_, row)| self.covers(&row.place))
            .collect()
    }
    fn probe_search_index_scan_over(
        &self,
        staged: &dyn core_rows::store::StagedView,
        table: &core_base::register::Name,
        prefix: &[u8],
    ) -> Option<Vec<(Vec<u8>, core_rows::store::Row)>> {
        if !core_rows::store::is_search_index_table(table) {
            return Some(Vec::new());
        }
        self.view
            .probe_search_index_scan_over(staged, table, prefix)
            .map(|rows| {
                rows.into_iter()
                    .filter(|(_, row)| self.covers(&row.place))
                    .collect()
            })
    }
    fn probe_search_index_scan_in_time(
        &self,
        table: &core_base::register::Name,
        prefix: &[u8],
        each: &mut dyn FnMut(core_rows::store::Row),
    ) -> bool {
        if !core_rows::store::is_search_index_table(table) {
            return true;
        }
        self.view
            .probe_search_index_scan_in_time(table, prefix, &mut |row| {
                if self.covers(&row.place) {
                    each(row);
                }
            })
    }
    fn probe_search_index_scan_in_time_over(
        &self,
        staged: &dyn core_rows::store::StagedView,
        table: &core_base::register::Name,
        prefix: &[u8],
        each: &mut dyn FnMut(core_rows::store::Row),
    ) -> Option<bool> {
        if !core_rows::store::is_search_index_table(table) {
            return Some(true);
        }
        self.view
            .probe_search_index_scan_in_time_over(staged, table, prefix, &mut |row| {
                if self.covers(&row.place) {
                    each(row);
                }
            })
    }
    fn probe_search_index_scan_range(
        &self,
        table: &core_base::register::Name,
        from: &[u8],
        to: Option<&[u8]>,
        limit: usize,
    ) -> Vec<(Vec<u8>, core_rows::store::Row)> {
        if !core_rows::store::is_search_index_table(table) || limit == 0 {
            return Vec::new();
        }
        let mut out = Vec::new();
        let mut cursor = from.to_vec();
        let mut window = limit;
        while out.len() < limit {
            let take = window.min(core_rows::store::ROWS_A_LOOK);
            let rows = self
                .view
                .probe_search_index_scan_range(table, &cursor, to, take);
            let Some((last, _)) = rows.last() else {
                break;
            };
            if last < &cursor {
                break;
            }
            cursor.clone_from(last);
            cursor.push(0);
            let ended = rows.len() < take;
            for (k, row) in rows {
                if self.covers(&row.place) {
                    out.push((k, row));
                    if out.len() == limit {
                        return out;
                    }
                }
            }
            if ended || to.is_some_and(|hi| cursor.as_slice() >= hi) {
                break;
            }
            window = window.saturating_mul(2);
        }
        out
    }
    fn probe_search_index_scan_range_over(
        &self,
        staged: &dyn core_rows::store::StagedView,
        table: &core_base::register::Name,
        from: &[u8],
        to: Option<&[u8]>,
        limit: usize,
    ) -> Option<Vec<(Vec<u8>, core_rows::store::Row)>> {
        if !core_rows::store::is_search_index_table(table) {
            return Some(Vec::new());
        }
        if limit == 0 {
            return Some(Vec::new());
        }
        let mut out = Vec::new();
        let mut cursor = from.to_vec();
        let mut window = limit;
        while out.len() < limit {
            let take = window.min(core_rows::store::ROWS_A_LOOK);
            let rows = self
                .view
                .probe_search_index_scan_range_over(staged, table, &cursor, to, take)?;
            let Some((last, _)) = rows.last() else {
                break;
            };
            if last < &cursor {
                break;
            }
            cursor.clone_from(last);
            cursor.push(0);
            let ended = rows.len() < take;
            for (k, row) in rows {
                if self.covers(&row.place) {
                    out.push((k, row));
                    if out.len() == limit {
                        return Some(out);
                    }
                }
            }
            if ended || to.is_some_and(|hi| cursor.as_slice() >= hi) {
                break;
            }
            window = window.saturating_mul(2);
        }
        Some(out)
    }
}

#[cfg(test)]
mod memory {
    mod tests {
        use super::super::part_a::memory::{
            PUT_RECORD, PutRecordInput, SEARCH, SearchHit, SearchQuery, search_by_meaning, verbs,
        };
        use super::super::part_a::testing::{Bench, id, output, world};
        use core_gate_read::overlay::Overlay;
        use core_gate_read::types::{ReadState, Times};
        use core_gate_read::verbs::VerbTable;
        use core_gate_read::view::{BodyOf, NarrowedView, Reader, viewer_row_level};
        use core_memory::index::{
            GRAPH_FROM, IndexedRow, NodeEntry, TABLE_VECTOR, TABLE_VECTOR_NODE, VectorEntry,
            encode_row_key, node_key, text_fingerprint, unnamed_space, vector_key,
        };
        use core_people::PersonKind;
        use core_rows::memory::Source;
        use core_rows::readers::Readers;
        use core_rows::scope::{Axis, Moment, Place, ScopeValue, Sight, Window, level};
        use core_rows::store::{Batch, Change, Draft, RowKey, Stamp, View};
        use core_scope::disclosure::{
            Clamp, DisclosureProfile, DisclosureSurface, Tier, effective_tier,
        };
        use std::collections::{BTreeMap, BTreeSet};
        use std::sync::Arc;

        fn record_input(text: &str, source: Source) -> PutRecordInput {
            PutRecordInput {
                kind: core_memory::shapes::KIND_RECORD,
                text: text.into(),
                fields: BTreeMap::new(),
                source,
                level: 0,
                written_from: Vec::new(),
                origin: text.bytes().map(|b| b.wrapping_add(1)).collect(),
                occurred: None,
            }
        }

        #[test]
        fn search_served_hold_public_row_denied_by_readers_omitted_and_absent_from_served() {
            let mut b = Bench::new();
            let alice = b.person("alice", PersonKind::Human);
            let bob = b.person("bob", PersonKind::Human);
            b.owner(alice);

            let (store, mut write) = core_store::Store::open_in_memory();
            write.set_kinds(&b.tables.kinds).expect("kinds set");
            let put_verb = verbs()
                .into_iter()
                .find(|v| v.decl.name == PUT_RECORD)
                .expect("memory.put_record exists");
            let search_verb = verbs()
                .into_iter()
                .find(|v| v.decl.name == SEARCH)
                .expect("memory.search exists");

            let seq = std::cell::Cell::new(1u64);
            let mut put = |text: &str| -> RowKey {
                let n = seq.get() + 1;
                seq.set(n);
                let mut input = record_input(text, Source::Observed);
                input.level = level::PUBLIC;
                let (frame, cx) = b.framed(
                    &put_verb,
                    alice,
                    world(),
                    postcard::to_allocvec(&input).unwrap(),
                );
                let snap = store.snapshot();
                let facts = b.facts();
                let ans = (put_verb.run)(&cx, &snap, &frame, &facts).unwrap();
                let key: RowKey = output(&ans);
                let stamp = Stamp {
                    who: alice.id,
                    when: Moment(n),
                    basis: id(&format!("readers-hold-{n}")),
                    machine: b.machine,
                };
                write
                    .apply(Change::from_batch(ans.batch, &stamp))
                    .expect("put_record applies");
                key
            };

            let rk_shared = put("feldspar shared public match");
            let rk_denied = put("feldspar feldspar feldspar restricted by readers");

            // Keep existing word-index entries while setting row.readers = [alice] (excluding bob).
            let denied_row = store.snapshot().get(&rk_denied).expect("denied row");
            let stamp_readers = Stamp {
                who: alice.id,
                when: Moment(seq.get() + 1),
                basis: id("readers-hold-rewrite"),
                machine: b.machine,
            };
            seq.set(seq.get() + 1);
            write
                .apply(Change::from_batch(
                    Batch::new().put(
                        Draft::new(
                            rk_denied.clone(),
                            denied_row.kind,
                            denied_row.place,
                            denied_row.body,
                        )
                        .with_readers(Some(Readers::named([alice.id]))),
                    ),
                    &stamp_readers,
                ))
                .expect("rewrite with row.readers applies");

            let build_multi_view = |now: Moment| -> NarrowedView {
                let read = ReadState {
                    snapshot: store.snapshot(),
                    folded: Arc::new(b.folded.clone()),
                    tables: Arc::new(b.tables.clone()),
                    verbs: Arc::new(VerbTable::default()),
                    copy: core_rows::replica::CopyState {
                        storage: b.copy,
                        joined: true,
                    },
                    machine: b.machine,
                    times: Times {
                        recording: now,
                        authority: now,
                    },
                };
                let bob_scope = ScopeValue {
                    reader: bob.id,
                    at: now,
                    sights: vec![Sight {
                        place: world(),
                        window: Window::ALWAYS,
                        floor: level::PUBLIC,
                    }],
                };
                NarrowedView::new(
                    &read,
                    BodyOf::Core,
                    Reader::Everything {
                        reader: alice.id,
                        at: now,
                    },
                    vec![Reader::Value(bob_scope)],
                )
                .judging_writes_by(&[true, true])
            };

            let query = SearchQuery {
                words: Some("feldspar".into()),
                vector: None,
                tables: vec![core_rows::memory::TABLE_RECORD],
                limit: 10,
                inside: Vec::new(),
            };
            let now = Moment(seq.get() + 1);
            let (frame, mut cx) = b.framed(
                &search_verb,
                alice,
                world(),
                postcard::to_allocvec(&query).unwrap(),
            );
            cx.at = now;
            cx.scope.at = now;
            let denied_encoded = encode_row_key(&rk_denied);

            // 1. Direct multi-holder NarrowedView (word-index fast path).
            let narrowed = build_multi_view(now);
            let hits: Vec<SearchHit> =
                output(&search_by_meaning(&cx, &narrowed, &frame, |_| None).unwrap());
            assert_eq!(
                hits.iter().map(|h| &h.key).collect::<Vec<_>>(),
                vec![&rk_shared],
                "PUBLIC row denied by row.readers must be omitted from SearchHits"
            );
            let served: BTreeSet<RowKey> = narrowed.served().into_iter().map(|s| s.key).collect();
            assert!(served.contains(&rk_shared));
            assert!(
                !served.contains(&rk_denied),
                "PUBLIC row denied by row.readers must be absent from NarrowedView::served()"
            );
            assert!(
                !served.iter().any(|k| k.key.ends_with(&denied_encoded)),
                "no index row for denied PUBLIC row may appear in NarrowedView::served()"
            );

            // 2. Overlay over NarrowedView (forces scan path without WordIndex).
            let narrowed_scan = build_multi_view(now);
            let overlay = Overlay::new(&narrowed_scan);
            let scan_hits: Vec<SearchHit> =
                output(&search_by_meaning(&cx, &overlay, &frame, |_| None).unwrap());
            assert_eq!(
                scan_hits.iter().map(|h| &h.key).collect::<Vec<_>>(),
                vec![&rk_shared]
            );
            let scan_served: BTreeSet<RowKey> =
                narrowed_scan.served().into_iter().map(|s| s.key).collect();
            assert!(scan_served.contains(&rk_shared));
            assert!(
                !scan_served.contains(&rk_denied),
                "scan path: denied PUBLIC row must be absent from NarrowedView::served()"
            );
            assert!(
                !scan_served.iter().any(|k| k.key.ends_with(&denied_encoded)),
                "scan path: no index row for denied PUBLIC row may appear in NarrowedView::served()"
            );
        }

        #[test]
        fn search_served_hold_unrelated_outside_inside_and_below_limit_public_rows_absent_from_served()
        {
            let mut b = Bench::new();
            let alice = b.person("alice", PersonKind::Human);
            let bob = b.person("bob", PersonKind::Human);
            b.owner(alice);

            let proj_a = Place {
                project: Axis::One(id("proj-a")),
                ..world()
            };
            let proj_b = Place {
                project: Axis::One(id("proj-b")),
                ..world()
            };

            let (store, mut write) = core_store::Store::open_in_memory();
            write.set_kinds(&b.tables.kinds).expect("kinds set");
            let put_verb = verbs()
                .into_iter()
                .find(|v| v.decl.name == PUT_RECORD)
                .expect("memory.put_record exists");
            let search_verb = verbs()
                .into_iter()
                .find(|v| v.decl.name == SEARCH)
                .expect("memory.search exists");

            let seq = std::cell::Cell::new(1u64);
            let mut put = |place: Place, text: &str| -> RowKey {
                let n = seq.get() + 1;
                seq.set(n);
                let mut input = record_input(text, Source::Observed);
                input.level = level::PUBLIC;
                let (frame, cx) = b.framed(
                    &put_verb,
                    alice,
                    place,
                    postcard::to_allocvec(&input).unwrap(),
                );
                let snap = store.snapshot();
                let facts = b.facts();
                let ans = (put_verb.run)(&cx, &snap, &frame, &facts).unwrap();
                let key: RowKey = output(&ans);
                let stamp = Stamp {
                    who: alice.id,
                    when: Moment(n),
                    basis: id(&format!("unreturned-hold-{n}")),
                    machine: b.machine,
                };
                write
                    .apply(Change::from_batch(ans.batch, &stamp))
                    .expect("put_record applies");
                key
            };

            let rk_hit = put(proj_a, "granite granite granite primary match");
            let rk_unrelated = put(proj_a, "totally unrelated lavender orchid");
            let rk_outside = put(proj_b, "granite granite granite granite outside");
            let rk_below_limit = put(
                proj_a,
                "granite secondary lower score filler words one two three four",
            );

            let now = Moment(seq.get() + 1);
            let bob_scope = ScopeValue {
                reader: bob.id,
                at: now,
                sights: vec![Sight {
                    place: world(),
                    window: Window::ALWAYS,
                    floor: level::PUBLIC,
                }],
            };
            let read = ReadState {
                snapshot: store.snapshot(),
                folded: Arc::new(b.folded.clone()),
                tables: Arc::new(b.tables.clone()),
                verbs: Arc::new(VerbTable::default()),
                copy: core_rows::replica::CopyState {
                    storage: b.copy,
                    joined: true,
                },
                machine: b.machine,
                times: Times {
                    recording: now,
                    authority: now,
                },
            };
            let narrowed = NarrowedView::new(
                &read,
                BodyOf::Core,
                Reader::Everything {
                    reader: alice.id,
                    at: now,
                },
                vec![Reader::Value(bob_scope.clone())],
            )
            .judging_writes_by(&[true, true]);

            let query = SearchQuery {
                words: Some("granite".into()),
                vector: None,
                tables: vec![core_rows::memory::TABLE_RECORD],
                limit: 1,
                inside: vec![proj_a],
            };
            let (frame, mut cx) = b.framed(
                &search_verb,
                alice,
                proj_a,
                postcard::to_allocvec(&query).unwrap(),
            );
            cx.at = now;
            cx.scope.at = now;

            let hits: Vec<SearchHit> =
                output(&search_by_meaning(&cx, &narrowed, &frame, |_| None).unwrap());
            assert_eq!(
                hits.iter().map(|h| &h.key).collect::<Vec<_>>(),
                vec![&rk_hit],
                "only the top hit inside proj_a may be returned"
            );

            let served: BTreeSet<RowKey> = narrowed.served().into_iter().map(|s| s.key).collect();
            assert_eq!(
                served,
                BTreeSet::from([rk_hit.clone()]),
                "ONLY the returned hit may appear in NarrowedView::served()"
            );
            assert!(!served.contains(&rk_unrelated));
            assert!(!served.contains(&rk_outside));
            assert!(!served.contains(&rk_below_limit));

            // Viewer-read disclosure enforcement scoped strictly to proj_a / PUBLIC succeeds.
            let snap = store.snapshot();
            let viewer_bob = ScopeValue {
                reader: bob.id,
                at: now,
                sights: vec![Sight {
                    place: proj_a,
                    window: Window::ALWAYS,
                    floor: level::PUBLIC,
                }],
            };
            let clamp = Clamp::with_profile(
                &cx.scope,
                Some(&cx.scope),
                std::slice::from_ref(&viewer_bob),
                DisclosureProfile::MeetAllReaders,
            );
            for key in &served {
                let row = snap.get(key).expect("served row exists");
                let row_level = viewer_row_level(&snap, key, &row);
                let tier = if row.readers.is_some() {
                    Tier::A
                } else {
                    effective_tier(Tier::B, row_level)
                };
                let verdict = clamp.admits_row(
                    DisclosureSurface::ViewerRead,
                    tier,
                    &row.place,
                    row.stamp.when,
                    row_level,
                );
                assert!(
                    verdict.admitted,
                    "viewer-read disclosure must admit served row {key:?} with no audience_wider"
                );
                assert!(core_memory::readers_field_admits(&snap, &bob_scope, &row));
            }
        }

        #[test]
        fn search_served_hold_vector_only_hnsw_never_serves_uncached_withheld_private_rows() {
            let mut b = Bench::new();
            let alice = b.person("alice", PersonKind::Human);
            let bob = b.person("bob", PersonKind::Human);
            b.owner(alice);

            let (store, mut write) = core_store::Store::open_in_memory();
            write.set_kinds(&b.tables.kinds).expect("kinds set");
            let put_verb = verbs()
                .into_iter()
                .find(|v| v.decl.name == PUT_RECORD)
                .expect("memory.put_record exists");
            let search_verb = verbs()
                .into_iter()
                .find(|v| v.decl.name == SEARCH)
                .expect("memory.search exists");

            let find_origin = |prefix: &str, pred: fn(u8) -> bool| -> Vec<u8> {
                for i in 0u64..10_000 {
                    let origin = format!("{prefix}-{i}").into_bytes();
                    let rid =
                        core_memory::shapes::record_id(&core_memory::shapes::KIND_RECORD, &origin);
                    if pred(rid.0.to_stored()[1]) {
                        return origin;
                    }
                }
                panic!("could not find origin for {prefix}");
            };

            let seq = std::cell::Cell::new(1u64);
            let mut put_with_origin = |origin: Vec<u8>, text: &str, lvl: u8| -> (RowKey, Moment) {
                let n = seq.get() + 1;
                seq.set(n);
                let mut input = record_input(text, Source::Observed);
                input.level = lvl;
                input.origin = origin;
                let (frame, cx) = b.framed(
                    &put_verb,
                    alice,
                    world(),
                    postcard::to_allocvec(&input).unwrap(),
                );
                let snap = store.snapshot();
                let facts = b.facts();
                let ans = (put_verb.run)(&cx, &snap, &frame, &facts).unwrap();
                let key: RowKey = output(&ans);
                let when = Moment(n);
                let stamp = Stamp {
                    who: alice.id,
                    when,
                    basis: id(&format!("hnsw-hold-{n}")),
                    machine: b.machine,
                };
                write
                    .apply(Change::from_batch(ans.batch, &stamp))
                    .expect("put_record applies");
                (key, when)
            };

            // Ensure rk_public_hit sorts strictly first so SpaceGraph::usable_entry picks it.
            let (rk_public_hit, m_hit) = put_with_origin(
                find_origin("hnsw-hit", |b1| b1 < 0x40),
                "public vec hit",
                level::PUBLIC,
            );
            let (rk_private_withheld, m_priv) = put_with_origin(
                find_origin("hnsw-priv", |b1| b1 >= 0x80),
                "private vec secret",
                level::PRIVATE,
            );
            let (rk_readers_withheld, m_rdr) = put_with_origin(
                find_origin("hnsw-rdr", |b1| b1 >= 0x80),
                "public readers secret",
                level::PUBLIC,
            );
            let (rk_unlinked_control, m_unlinked) = put_with_origin(
                find_origin("hnsw-unlinked", |b1| b1 >= 0x80),
                "unlinked vector control",
                level::PUBLIC,
            );

            let enc_hit = encode_row_key(&rk_public_hit);
            let enc_priv = encode_row_key(&rk_private_withheld);
            let enc_rdr = encode_row_key(&rk_readers_withheld);
            assert!(enc_hit < enc_priv && enc_hit < enc_rdr);

            let rdr_row = store
                .snapshot()
                .get(&rk_readers_withheld)
                .expect("readers row");
            let n_rdr = seq.get() + 1;
            seq.set(n_rdr);
            let space = unnamed_space();
            let make_vec = |key: &RowKey, written: Moment, lvl: u8, vec: Vec<f32>, text: &str| {
                let entry = VectorEntry {
                    of: IndexedRow {
                        row: key.clone(),
                        place: world(),
                        written,
                        level: lvl,
                        sources: Vec::new(),
                    },
                    vector: vec,
                    text: text_fingerprint(text),
                    space,
                };
                core_memory::stored::draft(
                    vector_key(&encode_row_key(key)),
                    TABLE_VECTOR,
                    world(),
                    &entry,
                )
            };

            // First verify vector-scan (< GRAPH_FROM) never serves withheld rows or vectors.
            let scan_batch = Batch::new()
                .put(
                    Draft::new(
                        rk_readers_withheld.clone(),
                        rdr_row.kind,
                        rdr_row.place,
                        rdr_row.body,
                    )
                    .with_readers(Some(Readers::named([alice.id]))),
                )
                .put(make_vec(
                    &rk_public_hit,
                    m_hit,
                    level::PUBLIC,
                    vec![0.9, 0.1],
                    "public vec hit",
                ))
                .put(make_vec(
                    &rk_private_withheld,
                    m_priv,
                    level::PRIVATE,
                    vec![1.0, 0.0],
                    "private vec secret",
                ))
                .put(make_vec(
                    &rk_readers_withheld,
                    m_rdr,
                    level::PUBLIC,
                    vec![1.0, 0.0],
                    "public readers secret",
                ))
                .put(make_vec(
                    &rk_unlinked_control,
                    m_unlinked,
                    level::PUBLIC,
                    vec![1.0, 0.0],
                    "unlinked vector control",
                ));
            write
                .apply(Change::from_batch(
                    scan_batch,
                    &Stamp {
                        who: alice.id,
                        when: Moment(n_rdr),
                        basis: id("hnsw-hold-vecs"),
                        machine: b.machine,
                    },
                ))
                .expect("vector entries apply");

            let build_multi_view = |now: Moment| -> NarrowedView {
                let bob_scope = ScopeValue {
                    reader: bob.id,
                    at: now,
                    sights: vec![Sight {
                        place: world(),
                        window: Window::ALWAYS,
                        floor: level::PUBLIC,
                    }],
                };
                let read = ReadState {
                    snapshot: store.snapshot(),
                    folded: Arc::new(b.folded.clone()),
                    tables: Arc::new(b.tables.clone()),
                    verbs: Arc::new(VerbTable::default()),
                    copy: core_rows::replica::CopyState {
                        storage: b.copy,
                        joined: true,
                    },
                    machine: b.machine,
                    times: Times {
                        recording: now,
                        authority: now,
                    },
                };
                NarrowedView::new(
                    &read,
                    BodyOf::Core,
                    Reader::Everything {
                        reader: alice.id,
                        at: now,
                    },
                    vec![Reader::Value(bob_scope)],
                )
                .judging_writes_by(&[true, true])
            };

            let query = SearchQuery {
                words: None,
                vector: Some(vec![1.0, 0.0]),
                tables: vec![core_rows::memory::TABLE_RECORD],
                limit: 5,
                inside: Vec::new(),
            };
            let query_bytes = postcard::to_allocvec(&query).unwrap();
            let priv_vec_key = vector_key(&enc_priv);
            let rdr_vec_key = vector_key(&enc_rdr);

            let now_scan = Moment(seq.get() + 1);
            let (frame_scan, mut cx_scan) =
                b.framed(&search_verb, alice, world(), query_bytes.clone());
            cx_scan.at = now_scan;
            cx_scan.scope.at = now_scan;
            let scan_view = build_multi_view(now_scan);
            let scan_hits: Vec<SearchHit> =
                output(&search_by_meaning(&cx_scan, &scan_view, &frame_scan, |_| None).unwrap());
            assert!(scan_hits.iter().any(|h| h.key == rk_public_hit));
            assert!(scan_hits.iter().all(|h| {
                h.key != rk_private_withheld && h.key != rk_readers_withheld
            }));
            let scan_served: BTreeSet<RowKey> =
                scan_view.served().into_iter().map(|s| s.key).collect();
            assert!(!scan_served.contains(&rk_private_withheld));
            assert!(!scan_served.contains(&priv_vec_key));
            assert!(!scan_served.contains(&rk_readers_withheld));
            assert!(!scan_served.contains(&rdr_vec_key));

            // Now add GRAPH_FROM HNSW nodes so score_by_graph traverses TABLE_VECTOR_NODE -> TABLE_VECTOR.
            let mut node_batch = Batch::new()
                .put(core_memory::stored::draft(
                    node_key(&space, &enc_hit),
                    TABLE_VECTOR_NODE,
                    world(),
                    &NodeEntry {
                        neighbours: vec![enc_priv.clone(), enc_rdr.clone()],
                    },
                ))
                .put(core_memory::stored::draft(
                    node_key(&space, &enc_priv),
                    TABLE_VECTOR_NODE,
                    world(),
                    &NodeEntry {
                        neighbours: vec![enc_hit.clone()],
                    },
                ))
                .put(core_memory::stored::draft(
                    node_key(&space, &enc_rdr),
                    TABLE_VECTOR_NODE,
                    world(),
                    &NodeEntry {
                        neighbours: vec![enc_hit.clone()],
                    },
                ));
            for i in 0..(GRAPH_FROM - 3) {
                let stub = format!("z_stub_{i:05}").into_bytes();
                node_batch = node_batch.put(core_memory::stored::draft(
                    node_key(&space, &stub),
                    TABLE_VECTOR_NODE,
                    world(),
                    &NodeEntry {
                        neighbours: Vec::new(),
                    },
                ));
            }
            let n_graph = seq.get() + 1;
            seq.set(n_graph);
            write
                .apply(Change::from_batch(
                    node_batch,
                    &Stamp {
                        who: alice.id,
                        when: Moment(n_graph),
                        basis: id("hnsw-hold-graph"),
                        machine: b.machine,
                    },
                ))
                .expect("HNSW graph batch applies");

            let now = Moment(seq.get() + 1);
            let (frame, mut cx) = b.framed(&search_verb, alice, world(), query_bytes);
            cx.at = now;
            cx.scope.at = now;
            let narrowed = build_multi_view(now);

            let hits: Vec<SearchHit> =
                output(&search_by_meaning(&cx, &narrowed, &frame, |_| None).unwrap());
            assert_eq!(
                hits.iter().map(|h| &h.key).collect::<Vec<_>>(),
                vec![&rk_public_hit],
                "HNSW search must return only rk_public_hit (omitting withheld rows and unlinked)"
            );
            assert!(
                hits.iter().all(|h| h.key != rk_unlinked_control),
                "absence of rk_unlinked_control proves HNSW score_by_graph ran instead of scan"
            );

            let served: BTreeSet<RowKey> = narrowed.served().into_iter().map(|s| s.key).collect();
            assert!(served.contains(&rk_public_hit));
            assert!(
                !served.contains(&rk_private_withheld),
                "uncached withheld PRIVATE content row must never appear in NarrowedView::served()"
            );
            assert!(
                !served.contains(&priv_vec_key),
                "uncached withheld PRIVATE TABLE_VECTOR row must never appear in served()"
            );
            assert!(
                !served.contains(&rk_readers_withheld),
                "uncached withheld PUBLIC row.readers content row must never appear in served()"
            );
            assert!(
                !served.contains(&rdr_vec_key),
                "uncached withheld PUBLIC row.readers TABLE_VECTOR row must never appear in served()"
            );
        }

        #[test]
        fn search_served_hold_meso_overlay_fallback_and_vector_hnsw_never_pollute_served() {
            let mut b = Bench::new();
            let alice = b.person("alice", PersonKind::Human);
            let bob = b.person("bob", PersonKind::Human);
            b.owner(alice);

            let proj_a = Place {
                project: Axis::One(id("meso-proj-a")),
                ..world()
            };
            let proj_b = Place {
                project: Axis::One(id("meso-proj-b")),
                ..world()
            };

            let (store, mut write) = core_store::Store::open_in_memory();
            write.set_kinds(&b.tables.kinds).expect("kinds set");
            let put_verb = verbs()
                .into_iter()
                .find(|v| v.decl.name == PUT_RECORD)
                .expect("memory.put_record exists");
            let search_verb = verbs()
                .into_iter()
                .find(|v| v.decl.name == SEARCH)
                .expect("memory.search exists");

            let find_origin = |prefix: &str, pred: fn(u8) -> bool| -> Vec<u8> {
                for i in 0u64..10_000 {
                    let origin = format!("{prefix}-{i}").into_bytes();
                    let rid =
                        core_memory::shapes::record_id(&core_memory::shapes::KIND_RECORD, &origin);
                    if pred(rid.0.to_stored()[1]) {
                        return origin;
                    }
                }
                panic!("could not find origin for {prefix}");
            };

            let seq = std::cell::Cell::new(1u64);
            let mut put_rec =
                |place: Place, origin: Vec<u8>, text: &str| -> (RowKey, Moment) {
                    let n = seq.get() + 1;
                    seq.set(n);
                    let mut input = record_input(text, Source::Observed);
                    input.level = level::PUBLIC;
                    input.origin = origin;
                    let (frame, cx) = b.framed(
                        &put_verb,
                        alice,
                        place,
                        postcard::to_allocvec(&input).unwrap(),
                    );
                    let snap = store.snapshot();
                    let facts = b.facts();
                    let ans = (put_verb.run)(&cx, &snap, &frame, &facts).unwrap();
                    let key: RowKey = output(&ans);
                    let when = Moment(n);
                    let stamp = Stamp {
                        who: alice.id,
                        when,
                        basis: id(&format!("meso-f1-{n}")),
                        machine: b.machine,
                    };
                    write
                        .apply(Change::from_batch(ans.batch, &stamp))
                        .expect("put_record applies");
                    (key, when)
                };

            let (rk_hit, m_hit) = put_rec(
                proj_a,
                find_origin("meso-hit", |b1| b1 < 0x40),
                "basalt basalt basalt primary match",
            );
            let (rk_unrelated, m_unrel) = put_rec(
                proj_a,
                find_origin("meso-unrel", |b1| b1 >= 0x80),
                "completely unrelated marigold petal",
            );
            let (rk_outside, m_out) = put_rec(
                proj_b,
                find_origin("meso-out", |b1| b1 >= 0x80),
                "basalt basalt basalt basalt outside proj_b",
            );
            let (rk_below, m_below) = put_rec(
                proj_a,
                find_origin("meso-below", |b1| b1 >= 0x80),
                "basalt secondary lower score filler words one two three four five",
            );
            let (rk_unlinked, m_unlinked) = put_rec(
                proj_a,
                find_origin("meso-unlinked", |b1| b1 >= 0x80),
                "unlinked hnsw control",
            );

            let enc_hit = encode_row_key(&rk_hit);
            let enc_unrel = encode_row_key(&rk_unrelated);
            let enc_out = encode_row_key(&rk_outside);
            let enc_below = encode_row_key(&rk_below);
            assert!(enc_hit < enc_unrel && enc_hit < enc_out && enc_hit < enc_below);

            let space = unnamed_space();
            let make_vec = |key: &RowKey,
                            place: Place,
                            written: Moment,
                            vec: Vec<f32>,
                            text: &str| {
                let entry = VectorEntry {
                    of: IndexedRow {
                        row: key.clone(),
                        place,
                        written,
                        level: level::PUBLIC,
                        sources: Vec::new(),
                    },
                    vector: vec,
                    text: text_fingerprint(text),
                    space,
                };
                core_memory::stored::draft(
                    vector_key(&encode_row_key(key)),
                    TABLE_VECTOR,
                    place,
                    &entry,
                )
            };
            let n_vec = seq.get() + 1;
            seq.set(n_vec);
            write
                .apply(Change::from_batch(
                    Batch::new()
                        .put(make_vec(&rk_hit, proj_a, m_hit, vec![0.99, 0.01], "hit"))
                        .put(make_vec(
                            &rk_unrelated,
                            proj_a,
                            m_unrel,
                            vec![0.0, 1.0],
                            "unrel",
                        ))
                        .put(make_vec(
                            &rk_outside,
                            proj_b,
                            m_out,
                            vec![0.95, 0.05],
                            "out",
                        ))
                        .put(make_vec(
                            &rk_below,
                            proj_a,
                            m_below,
                            vec![0.70, 0.30],
                            "below",
                        ))
                        .put(make_vec(
                            &rk_unlinked,
                            proj_a,
                            m_unlinked,
                            vec![1.0, 0.0],
                            "unlinked",
                        )),
                    &Stamp {
                        who: alice.id,
                        when: Moment(n_vec),
                        basis: id("meso-f1-vecs"),
                        machine: b.machine,
                    },
                ))
                .expect("vectors apply");

            let build_multi_view = |now: Moment| -> NarrowedView {
                let bob_scope = ScopeValue {
                    reader: bob.id,
                    at: now,
                    sights: vec![Sight {
                        place: world(),
                        window: Window::ALWAYS,
                        floor: level::PUBLIC,
                    }],
                };
                let read = ReadState {
                    snapshot: store.snapshot(),
                    folded: Arc::new(b.folded.clone()),
                    tables: Arc::new(b.tables.clone()),
                    verbs: Arc::new(VerbTable::default()),
                    copy: core_rows::replica::CopyState {
                        storage: b.copy,
                        joined: true,
                    },
                    machine: b.machine,
                    times: Times {
                        recording: now,
                        authority: now,
                    },
                };
                NarrowedView::new(
                    &read,
                    BodyOf::Core,
                    Reader::Everything {
                        reader: alice.id,
                        at: now,
                    },
                    vec![Reader::Value(bob_scope)],
                )
                .judging_writes_by(&[true, true])
            };

            let assert_served_only_hit_and_clamp_ok =
                |label: &str, narrowed: &NarrowedView, now: Moment, cx_scope: &ScopeValue| {
                    let served: BTreeSet<RowKey> =
                        narrowed.served().into_iter().map(|s| s.key).collect();
                    assert_eq!(
                        served,
                        BTreeSet::from([rk_hit.clone()]),
                        "{label}: narrowed.served() must contain ONLY rk_hit, got {served:?}"
                    );
                    let snap = store.snapshot();
                    let viewer_bob = ScopeValue {
                        reader: bob.id,
                        at: now,
                        sights: vec![Sight {
                            place: proj_a,
                            window: Window::ALWAYS,
                            floor: level::PUBLIC,
                        }],
                    };
                    let clamp = Clamp::with_profile(
                        cx_scope,
                        Some(cx_scope),
                        std::slice::from_ref(&viewer_bob),
                        DisclosureProfile::MeetAllReaders,
                    );
                    for key in &served {
                        let row = snap.get(key).expect("served row exists");
                        let row_level = viewer_row_level(&snap, key, &row);
                        let tier = if row.readers.is_some() {
                            Tier::A
                        } else {
                            effective_tier(Tier::B, row_level)
                        };
                        let verdict = clamp.admits_row(
                            DisclosureSurface::ViewerRead,
                            tier,
                            &row.place,
                            row.stamp.when,
                            row_level,
                        );
                        assert!(
                            verdict.admitted,
                            "{label}: viewer-read Clamp scoped to proj_a must admit {key:?} with zero audience_wider"
                        );
                    }
                };

            // 1. Word fallback scan through Overlay::new(&narrowed) (forces find_words == None).
            let now = Moment(seq.get() + 1);
            let q_word = SearchQuery {
                words: Some("basalt".into()),
                vector: None,
                tables: vec![core_rows::memory::TABLE_RECORD],
                limit: 1,
                inside: vec![proj_a],
            };
            let (frame_word, mut cx_word) = b.framed(
                &search_verb,
                alice,
                proj_a,
                postcard::to_allocvec(&q_word).unwrap(),
            );
            cx_word.at = now;
            cx_word.scope.at = now;
            let nv_word = build_multi_view(now);
            let ov_word = Overlay::new(&nv_word);
            let word_hits: Vec<SearchHit> =
                output(&search_by_meaning(&cx_word, &ov_word, &frame_word, |_| None).unwrap());
            assert_eq!(
                word_hits.iter().map(|h| &h.key).collect::<Vec<_>>(),
                vec![&rk_hit]
            );
            assert_served_only_hit_and_clamp_ok(
                "overlay word fallback",
                &nv_word,
                now,
                &cx_word.scope,
            );

            // 2. Vector scan (direct and through Overlay) with query.inside == [proj_a], limit == 1.
            let q_vec_scan = SearchQuery {
                words: None,
                vector: Some(vec![0.99, 0.01]),
                tables: vec![core_rows::memory::TABLE_RECORD],
                limit: 1,
                inside: vec![proj_a],
            };
            let (frame_vscan, mut cx_vscan) = b.framed(
                &search_verb,
                alice,
                proj_a,
                postcard::to_allocvec(&q_vec_scan).unwrap(),
            );
            cx_vscan.at = now;
            cx_vscan.scope.at = now;
            let nv_vscan = build_multi_view(now);
            let vscan_hits: Vec<SearchHit> =
                output(&search_by_meaning(&cx_vscan, &nv_vscan, &frame_vscan, |_| None).unwrap());
            assert_eq!(
                vscan_hits.iter().map(|h| &h.key).collect::<Vec<_>>(),
                vec![&rk_hit]
            );
            assert_served_only_hit_and_clamp_ok(
                "vector scan direct",
                &nv_vscan,
                now,
                &cx_vscan.scope,
            );

            let nv_vscan_ov = build_multi_view(now);
            let ov_vscan = Overlay::new(&nv_vscan_ov);
            let vscan_ov_hits: Vec<SearchHit> =
                output(&search_by_meaning(&cx_vscan, &ov_vscan, &frame_vscan, |_| None).unwrap());
            assert_eq!(
                vscan_ov_hits.iter().map(|h| &h.key).collect::<Vec<_>>(),
                vec![&rk_hit]
            );
            assert_served_only_hit_and_clamp_ok(
                "vector scan overlay",
                &nv_vscan_ov,
                now,
                &cx_vscan.scope,
            );

            // 3. Add GRAPH_FROM HNSW nodes and verify HNSW search (direct + Overlay) never pollutes served().
            let mut node_batch = Batch::new()
                .put(core_memory::stored::draft(
                    node_key(&space, &enc_hit),
                    TABLE_VECTOR_NODE,
                    world(),
                    &NodeEntry {
                        neighbours: vec![enc_out.clone(), enc_below.clone(), enc_unrel.clone()],
                    },
                ))
                .put(core_memory::stored::draft(
                    node_key(&space, &enc_out),
                    TABLE_VECTOR_NODE,
                    world(),
                    &NodeEntry {
                        neighbours: vec![enc_hit.clone()],
                    },
                ))
                .put(core_memory::stored::draft(
                    node_key(&space, &enc_below),
                    TABLE_VECTOR_NODE,
                    world(),
                    &NodeEntry {
                        neighbours: vec![enc_hit.clone()],
                    },
                ))
                .put(core_memory::stored::draft(
                    node_key(&space, &enc_unrel),
                    TABLE_VECTOR_NODE,
                    world(),
                    &NodeEntry {
                        neighbours: vec![enc_hit.clone()],
                    },
                ));
            for i in 0..(GRAPH_FROM - 4) {
                let stub = format!("z_meso_stub_{i:05}").into_bytes();
                node_batch = node_batch.put(core_memory::stored::draft(
                    node_key(&space, &stub),
                    TABLE_VECTOR_NODE,
                    world(),
                    &NodeEntry {
                        neighbours: Vec::new(),
                    },
                ));
            }
            let n_graph = seq.get() + 1;
            seq.set(n_graph);
            write
                .apply(Change::from_batch(
                    node_batch,
                    &Stamp {
                        who: alice.id,
                        when: Moment(n_graph),
                        basis: id("meso-f1-hnsw"),
                        machine: b.machine,
                    },
                ))
                .expect("HNSW nodes apply");

            let now_hnsw = Moment(seq.get() + 1);
            let q_hnsw = SearchQuery {
                words: None,
                vector: Some(vec![1.0, 0.0]),
                tables: vec![core_rows::memory::TABLE_RECORD],
                limit: 1,
                inside: Vec::new(),
            };
            let (frame_hnsw, mut cx_hnsw) = b.framed(
                &search_verb,
                alice,
                world(),
                postcard::to_allocvec(&q_hnsw).unwrap(),
            );
            cx_hnsw.at = now_hnsw;
            cx_hnsw.scope.at = now_hnsw;
            let nv_hnsw = build_multi_view(now_hnsw);
            let hnsw_hits: Vec<SearchHit> =
                output(&search_by_meaning(&cx_hnsw, &nv_hnsw, &frame_hnsw, |_| None).unwrap());
            assert_eq!(
                hnsw_hits.iter().map(|h| &h.key).collect::<Vec<_>>(),
                vec![&rk_hit],
                "HNSW must return rk_hit (not rk_unlinked with cosine 1.0, proving HNSW ran)"
            );
            assert_served_only_hit_and_clamp_ok("HNSW direct", &nv_hnsw, now_hnsw, &cx_hnsw.scope);

            let nv_hnsw_ov = build_multi_view(now_hnsw);
            let ov_hnsw = Overlay::new(&nv_hnsw_ov);
            let hnsw_ov_hits: Vec<SearchHit> =
                output(&search_by_meaning(&cx_hnsw, &ov_hnsw, &frame_hnsw, |_| None).unwrap());
            assert_eq!(
                hnsw_ov_hits.iter().map(|h| &h.key).collect::<Vec<_>>(),
                vec![&rk_hit]
            );
            assert_served_only_hit_and_clamp_ok(
                "HNSW overlay",
                &nv_hnsw_ov,
                now_hnsw,
                &cx_hnsw.scope,
            );

            // 4. Strict table allowlist guardrail: probe seam fails closed on content & side tables.
            let nv_guard = build_multi_view(now_hnsw);
            let ov_guard = Overlay::new(&nv_guard);
            let forbidden_keys = [
                rk_hit.clone(),
                RowKey::by_id(core_rows::memory::TABLE_ENTITY, id("fake-entity")),
                core_memory::lineage_key(&rk_hit),
                core_memory::holders::holders_key(&rk_hit),
                RowKey::new(core_memory::shapes::TABLE_DOCUMENT, b"fake-doc".to_vec()),
            ];
            for fk in &forbidden_keys {
                assert_eq!(
                    nv_guard.probe_search_index_get(fk),
                    None,
                    "NarrowedView::probe_search_index_get must fail closed on {fk:?}"
                );
                assert_eq!(
                    ov_guard.probe_search_index_get(fk),
                    None,
                    "Overlay::probe_search_index_get must fail closed on {fk:?}"
                );
            }
            for table in [
                core_rows::memory::TABLE_RECORD,
                core_rows::memory::TABLE_ENTITY,
                core_memory::shapes::TABLE_LINEAGE,
                core_memory::shapes::TABLE_DOCUMENT,
                core_rows::memory::TABLE_HOLDERS,
            ] {
                let mut nv_rows = Vec::new();
                assert!(nv_guard.probe_search_index_scan_in_time(&table, b"", &mut |r| {
                    nv_rows.push(r)
                }));
                assert!(
                    nv_rows.is_empty(),
                    "NarrowedView::probe_search_index_scan_in_time must emit 0 rows on {table}"
                );
                let mut ov_rows = Vec::new();
                assert!(ov_guard.probe_search_index_scan_in_time(&table, b"", &mut |r| {
                    ov_rows.push(r)
                }));
                assert!(
                    ov_rows.is_empty(),
                    "Overlay::probe_search_index_scan_in_time must emit 0 rows on {table}"
                );
            }
            assert!(
                nv_guard.served().is_empty(),
                "content-table fail-closed probes must leave served() empty"
            );
        }

        #[test]
        fn search_served_hold_meso_overlay_staged_restore_widen_tombstone_and_narrow() {
            let mut b = Bench::new();
            let alice = b.person("alice", PersonKind::Human);
            let bob = b.person("bob", PersonKind::Human);
            b.owner(alice);

            let (store, mut write) = core_store::Store::open_in_memory();
            write.set_kinds(&b.tables.kinds).expect("kinds set");
            let put_verb = verbs()
                .into_iter()
                .find(|v| v.decl.name == PUT_RECORD)
                .expect("memory.put_record exists");
            let search_verb = verbs()
                .into_iter()
                .find(|v| v.decl.name == SEARCH)
                .expect("memory.search exists");

            let seq = std::cell::Cell::new(1u64);
            let mut put_rec = |text: &str| -> (RowKey, Moment) {
                let n = seq.get() + 1;
                seq.set(n);
                let mut input = record_input(text, Source::Observed);
                input.level = level::PUBLIC;
                let (frame, cx) = b.framed(
                    &put_verb,
                    alice,
                    world(),
                    postcard::to_allocvec(&input).unwrap(),
                );
                let snap = store.snapshot();
                let facts = b.facts();
                let ans = (put_verb.run)(&cx, &snap, &frame, &facts).unwrap();
                let key: RowKey = output(&ans);
                let when = Moment(n);
                let stamp = Stamp {
                    who: alice.id,
                    when,
                    basis: id(&format!("meso-f2-{n}")),
                    machine: b.machine,
                };
                write
                    .apply(Change::from_batch(ans.batch, &stamp))
                    .expect("put_record applies");
                (key, when)
            };

            let (rk_arch, _) = put_rec("topaz restored archived record");
            let (rk_mark, _) = put_rec("topaz restored marked record");
            let (rk_widen, _) = put_rec("topaz widened readers record");
            let (rk_tomb, _) = put_rec("topaz tombstoned live record");
            let (rk_narrow, _) = put_rec("topaz narrowed live record");
            let (rk_control, _) = put_rec("topaz live control record");

            // Base state: archive rk_arch, mark-delete rk_mark, restrict rk_widen with row.readers = [alice].
            let arch_key = core_memory::archive_key_of(&rk_arch);
            let mark_key = core_memory::mark_key_of(&rk_mark);
            let snap0 = store.snapshot();
            let widen_row = snap0.get(&rk_widen).expect("widen row");
            let narrow_row = snap0.get(&rk_narrow).expect("narrow row");
            let n_prep = seq.get() + 1;
            seq.set(n_prep);
            write
                .apply(Change::from_batch(
                    Batch::new()
                        .put(Draft::of(
                            arch_key.clone(),
                            core_memory::shapes::KIND_ARCHIVE_MARK,
                            world(),
                            &core_memory::marks::ArchiveMark {
                                at: Moment(n_prep),
                            },
                        ))
                        .put(Draft::of(
                            mark_key.clone(),
                            core_memory::shapes::KIND_DELETE_MARK,
                            world(),
                            &core_memory::Mark::Deleted {
                                at: Moment(n_prep),
                                by_retention: false,
                                parts: Vec::new(),
                                kind: Some(core_memory::shapes::KIND_RECORD),
                            },
                        ))
                        .put(
                            Draft::new(
                                rk_widen.clone(),
                                widen_row.kind.clone(),
                                widen_row.place,
                                widen_row.body.clone(),
                            )
                            .with_readers(Some(Readers::named([alice.id]))),
                        ),
                    &Stamp {
                        who: alice.id,
                        when: Moment(n_prep),
                        basis: id("meso-f2-prep"),
                        machine: b.machine,
                    },
                ))
                .expect("base prep applies");

            let build_multi_view = |now: Moment| -> NarrowedView {
                let bob_scope = ScopeValue {
                    reader: bob.id,
                    at: now,
                    sights: vec![Sight {
                        place: world(),
                        window: Window::ALWAYS,
                        floor: level::PUBLIC,
                    }],
                };
                let read = ReadState {
                    snapshot: store.snapshot(),
                    folded: Arc::new(b.folded.clone()),
                    tables: Arc::new(b.tables.clone()),
                    verbs: Arc::new(VerbTable::default()),
                    copy: core_rows::replica::CopyState {
                        storage: b.copy,
                        joined: true,
                    },
                    machine: b.machine,
                    times: Times {
                        recording: now,
                        authority: now,
                    },
                };
                NarrowedView::new(
                    &read,
                    BodyOf::Core,
                    Reader::Everything {
                        reader: alice.id,
                        at: now,
                    },
                    vec![Reader::Value(bob_scope)],
                )
                .judging_writes_by(&[true, true])
            };

            let now = Moment(seq.get() + 1);
            let q = SearchQuery {
                words: Some("topaz".into()),
                vector: None,
                tables: vec![core_rows::memory::TABLE_RECORD],
                limit: 20,
                inside: Vec::new(),
            };
            let (frame, mut cx) = b.framed(
                &search_verb,
                alice,
                world(),
                postcard::to_allocvec(&q).unwrap(),
            );
            cx.at = now;
            cx.scope.at = now;

            // Baseline without staged edits: only rk_tomb, rk_narrow, rk_control are live & open.
            let nv_base = build_multi_view(now);
            let base_hits: BTreeSet<RowKey> =
                output::<Vec<SearchHit>>(&search_by_meaning(&cx, &nv_base, &frame, |_| None).unwrap())
                    .into_iter()
                    .map(|h| h.key)
                    .collect();
            assert_eq!(
                base_hits,
                BTreeSet::from([rk_tomb.clone(), rk_narrow.clone(), rk_control.clone()])
            );

            // Overlay staging:
            // - restore rk_arch (Delete(TABLE_ARCHIVED)) and rk_mark (Delete(TABLE_MARK))
            // - widen rk_widen (Put with readers = None)
            // - tombstone rk_tomb (Delete(rk_tomb))
            // - narrow rk_narrow (Put with readers = Some([alice]))
            let nv_ov = build_multi_view(now);
            let mut ov = Overlay::new(&nv_ov);
            ov.take_in(
                Batch::new()
                    .delete(arch_key)
                    .delete(mark_key)
                    .put(Draft::new(
                        rk_widen.clone(),
                        widen_row.kind,
                        widen_row.place,
                        widen_row.body,
                    ))
                    .delete(rk_tomb.clone())
                    .put(
                        Draft::new(
                            rk_narrow.clone(),
                            narrow_row.kind,
                            narrow_row.place,
                            narrow_row.body,
                        )
                        .with_readers(Some(Readers::named([alice.id]))),
                    ),
            );

            let ov_hits: BTreeSet<RowKey> =
                output::<Vec<SearchHit>>(&search_by_meaning(&cx, &ov, &frame, |_| None).unwrap())
                    .into_iter()
                    .map(|h| h.key)
                    .collect();
            assert_eq!(
                ov_hits,
                BTreeSet::from([
                    rk_arch.clone(),
                    rk_mark.clone(),
                    rk_widen.clone(),
                    rk_control.clone(),
                ]),
                "staged restore + widening must appear in hits; staged tombstone + narrowing must be omitted"
            );

            let served: BTreeSet<RowKey> = nv_ov.served().into_iter().map(|s| s.key).collect();
            let enc_tomb = encode_row_key(&rk_tomb);
            let enc_narrow = encode_row_key(&rk_narrow);
            assert!(!served.contains(&rk_tomb));
            assert!(!served.contains(&rk_narrow));
            assert!(
                !served.iter().any(|k| k.key.ends_with(&enc_tomb)),
                "tombstoned row's base index rows must NOT enter narrowed.served(): {served:?}"
            );
            assert!(
                !served.iter().any(|k| k.key.ends_with(&enc_narrow)),
                "narrowed row's base index rows must NOT enter narrowed.served(): {served:?}"
            );
            assert!(
                !served
                    .iter()
                    .any(|k| core_rows::store::is_search_index_table(&k.table)),
                "zero search-index rows may enter narrowed.served(): {served:?}"
            );
        }

        #[test]
        fn search_served_hold_meso_nested_overlay_and_written_put_over_delete_on_snapshot() {
            let mut b = Bench::new();
            let alice = b.person("alice", PersonKind::Human);
            b.owner(alice);

            let (store, mut write) = core_store::Store::open_in_memory();
            write.set_kinds(&b.tables.kinds).expect("kinds set");
            let put_verb = verbs()
                .into_iter()
                .find(|v| v.decl.name == PUT_RECORD)
                .expect("memory.put_record exists");
            let search_verb = verbs()
                .into_iter()
                .find(|v| v.decl.name == SEARCH)
                .expect("memory.search exists");

            let mut input = record_input("jasper nested overlay put over delete", Source::Observed);
            input.level = level::PUBLIC;
            let (frame_put, cx_put) = b.framed(
                &put_verb,
                alice,
                world(),
                postcard::to_allocvec(&input).unwrap(),
            );
            let ans = (put_verb.run)(&cx_put, &store.snapshot(), &frame_put, &b.facts()).unwrap();
            let rk: RowKey = output(&ans);
            write
                .apply(Change::from_batch(
                    ans.batch,
                    &Stamp {
                        who: alice.id,
                        when: Moment(10),
                        basis: id("meso-f3-put"),
                        machine: b.machine,
                    },
                ))
                .expect("put lands");

            let snap = store.snapshot();
            let base_row = snap.get(&rk).expect("base row exists");

            // inner Overlay deletes rk over bare Snapshot; outer Overlay re-puts rk.
            let mut inner = Overlay::new(&snap);
            inner.take_in(Batch::new().delete(rk.clone()));
            assert_eq!(inner.row_admitted_for_all_holders(&rk), Some(false));

            let mut outer = Overlay::new(&inner);
            outer.take_in(Batch::new().put(Draft::new(
                rk.clone(),
                base_row.kind,
                base_row.place,
                base_row.body,
            )));
            assert_ne!(
                outer.row_admitted_for_all_holders(&rk),
                Some(false),
                "outer Put over inner Delete on bare Snapshot must not shadow with Some(false)"
            );
            assert_eq!(outer.row_admitted_for_all_holders(&rk), None);

            // 3-deep nested Overlay (untouched top layer over outer Put over inner Delete).
            let outer_top = Overlay::new(&outer);
            assert_eq!(outer_top.row_admitted_for_all_holders(&rk), None);

            let q = SearchQuery {
                words: Some("jasper".into()),
                vector: None,
                tables: vec![core_rows::memory::TABLE_RECORD],
                limit: 10,
                inside: Vec::new(),
            };
            let (frame_s, mut cx_s) = b.framed(
                &search_verb,
                alice,
                world(),
                postcard::to_allocvec(&q).unwrap(),
            );
            cx_s.at = Moment(20);
            cx_s.scope.at = Moment(20);

            assert!(
                core_memory::read_row(&outer, &cx_s.scope, &rk).is_some(),
                "read_row sees live re-put row through nested Overlay"
            );
            let outer_hits: Vec<SearchHit> =
                output(&search_by_meaning(&cx_s, &outer, &frame_s, |_| None).unwrap());
            assert_eq!(
                outer_hits.iter().map(|h| &h.key).collect::<Vec<_>>(),
                vec![&rk],
                "search_by_meaning sees live re-put row through nested Overlay"
            );
            let top_hits: Vec<SearchHit> =
                output(&search_by_meaning(&cx_s, &outer_top, &frame_s, |_| None).unwrap());
            assert_eq!(
                top_hits.iter().map(|h| &h.key).collect::<Vec<_>>(),
                vec![&rk],
                "search_by_meaning sees live re-put row through 3-deep nested Overlay"
            );
        }
    }
}
