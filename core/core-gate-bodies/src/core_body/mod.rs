//! Core verbs return proposed batches and unsigned drafts. The Gate decides whether
//! to sign and commit them. Some effects depend on the arguments (see [`reaches`]).

pub mod held_operands;
pub mod opening;
pub mod part_a;
pub mod part_b;

use crate::types::CoreVerb;
use core_rows::store::{ROWS_A_LOOK, Row, RowKey};

pub fn all() -> Vec<CoreVerb> {
    let mut v = part_a::verbs();
    v.extend(part_b::verbs());
    v
}

/// ERASE-WAIT records the erase in the same commit at the vault log place.
/// Owners can read it regardless of the original row's place. The erased
/// person's id must stay out of the entry.
pub(crate) fn erase_entry(
    cx: &core_pack_api::ActContext,
    verb: core_base::register::Name,
    what: core_checkin::Erased,
    erased: Option<core_people::PersonId>,
) -> core_rows::store::Batch {
    let entry = core_checkin::EraseEntry { by: cx.actor, verb, at: cx.at, what };
    core_checkin::record_erase(&entry, cx.act, erased, core_vault::log::log_place())
}

/// Guarded effects that depend on the arguments and the current view.
/// The Gate combines these with the verb's unconditional declared effects.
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

/// A direct call needs standing authority for the actor and the beneficiary.
/// Only a proved Owner-grade call may rely on structural ownership. Other
/// callers need a non-proposal Grant. Both act powers and ordinary powers
/// respect the vault's delegation depth and access pauses.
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
    ) -> Vec<(Vec<u8>, Row)> {
        if !core_rows::store::is_search_index_table(table) {
            return Vec::new();
        }
        visible_range(
            table,
            from,
            to,
            limit,
            |cursor, take| {
                self.view
                    .probe_search_index_scan_range(table, cursor, to, take)
            },
            |_, row| self.covers(&row.place),
        )
    }

    fn probe_search_index_scan_range_over(
        &self,
        staged: &dyn core_rows::store::StagedView,
        table: &core_base::register::Name,
        from: &[u8],
        to: Option<&[u8]>,
        limit: usize,
    ) -> Option<Vec<(Vec<u8>, Row)>> {
        if !core_rows::store::is_search_index_table(table) {
            return Some(Vec::new());
        }
        try_visible_range(
            table,
            from,
            to,
            limit,
            |cursor, take| {
                self.view
                    .probe_search_index_scan_range_over(staged, table, cursor, to, take)
                    .ok_or(())
            },
            |_, row| self.covers(&row.place),
        )
        .ok()
    }
}

/// The first key past every key that begins with `prefix` (`None`: there is none).
fn past_prefix(prefix: &[u8]) -> Option<Vec<u8>> {
    let mut end = prefix.to_vec();
    while let Some(last) = end.pop() {
        if let Some(next) = last.checked_add(1) {
            end.push(next);
            return Some(end);
        }
    }
    None
}

type Rows = Vec<(Vec<u8>, Row)>;

fn visible_range(
    table: &core_base::register::Name,
    from: &[u8],
    to: Option<&[u8]>,
    limit: usize,
    mut page: impl FnMut(&[u8], usize) -> Rows,
    allows: impl Fn(&RowKey, &Row) -> bool,
) -> Rows {
    let Ok(rows) = try_visible_range(
        table,
        from,
        to,
        limit,
        |cursor, take| Ok::<_, std::convert::Infallible>(page(cursor, take)),
        allows,
    );
    rows
}

// A hidden row still advances the cursor but never spends the caller's limit. A staged
// probe can be unsupported (None), which must remain distinct from a complete empty page.
fn try_visible_range<E>(
    table: &core_base::register::Name,
    from: &[u8],
    to: Option<&[u8]>,
    limit: usize,
    mut page: impl FnMut(&[u8], usize) -> Result<Rows, E>,
    allows: impl Fn(&RowKey, &Row) -> bool,
) -> Result<Rows, E> {
    let mut out = Vec::new();
    let mut cursor = from.to_vec();
    let mut take = limit.min(ROWS_A_LOOK);
    while out.len() < limit {
        let rows = page(&cursor, take)?;
        let Some((last, _)) = rows.last() else { break };
        if last < &cursor {
            break;
        }
        cursor.clone_from(last);
        cursor.push(0);
        let ended = rows.len() < take;
        for (k, row) in rows {
            let key = RowKey::new(table.clone(), k);
            if allows(&key, &row) {
                out.push((key.key, row));
                if out.len() == limit {
                    return Ok(out);
                }
            }
        }
        if ended || to.is_some_and(|hi| cursor.as_slice() >= hi) {
            break;
        }
        take = take.saturating_mul(2).min(ROWS_A_LOOK);
    }
    Ok(out)
}

#[cfg(test)]
mod memory_search_tests;
#[cfg(test)]
mod signed_tests;
