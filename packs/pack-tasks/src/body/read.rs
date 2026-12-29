//! The reads: `tasks.get`, `tasks.list`, `tasks.tree`. "Ready" and the state are worked out here, from the rows
//! this act's view gives; a task the reader is not shown is no task.

use super::newest::made;
use super::rows::{Loaded, ceilings, part_key, task_key};
use crate::forms::DispatchSeen;
use crate::kinds;
use super::{Act, Reading, done, refuse};
use crate::facts::{Fact, FactSeen, TryDisposition};
use crate::forms::{
    ListArgs, ListSeen, QuestionAnswer, QuestionSeen, QuestionsArgs, QuestionsSeen, ResultEntry,
    SetAsideSeen, TaskRef, TaskSeen, TreeArgs, TriesSeen, TryEnd, TryEnded, TrySeen,
};
use crate::forms::{DeclinedReport, PriorCheck, TryDispositionSeen};
use crate::{keys, words};
use crate::state::{Outcome, ReportKind, TaskState};
use crate::tree::Role;
use core_pack_api::Answer;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Refusal;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::store::{Batch, RowKey};
use std::collections::BTreeMap;

fn current_gift(task: &Loaded) -> Option<(Id, Id, Id)> {
    if !matches!(
        task.state,
        TaskState::Assigned | TaskState::Taken | TaskState::Blocked
    ) {
        return None;
    }
    let given = task.standing.assignment?;
    let assignee = task.standing.assignee?;
    let mut gifts = task.facts.iter().filter_map(|seen| {
        let Fact::Given { by, to } = seen.fact else {
            return None;
        };
        let current = task.standing.reopened_at.is_none_or(|at| seen.at > at);
        (current && by == seen.written_by).then_some((seen.id, by, to))
    });
    let (id, by, to) = gifts.next()?;
    (id == given && to == assignee && gifts.next().is_none()).then_some((id, by, to))
}

impl Act<'_> {
    pub fn get(&self, args: TaskRef) -> Result<Answer, Refusal> {
        let task = ready!(self.load(args.task));
        let seen = ready!(self.seen(&task, true, &BTreeMap::new()));
        let mut answer = done(&seen, Batch::new())?;
        // A task that names a reviewer or has a short name says so after the landed form; any other answer ends where
        // that form ends.
        if let Some(review) = task.review() {
            let review = postcard::to_allocvec(&review);
            answer.output.extend(review.expect("an output form encodes: plain data"));
        }
        Ok(answer)
    }

    /// Consume the optional suffix here, not in the shared prefix decoder. Plain
    /// calls (including unrecognised suffixes) stay on the TaskRef read.
    pub fn get_query(&self, raw: &[u8]) -> Result<Answer, Refusal> {
        let (args, tail) = postcard::take_from_bytes::<TaskRef>(raw).map_err(|_| {
            refuse(
                words::INPUT_UNREADABLE,
                "the arguments of tasks.get do not read as its input form",
            )
        })?;
        if tail != [1] {
            return self.get(args);
        }
        let task = ready!(self.load(args.task));
        let seen = ready!(self.seen(&task, true, &BTreeMap::new()));
        let mut answer = done(&seen, Batch::new())?;
        let view = postcard::to_allocvec(&self.dispatch_view(&task)).expect("plain dispatch data");
        let length = u32::try_from(view.len())
            .map_err(|_| refuse(words::ROW_UNREADABLE, "dispatch projection too large"))?;
        answer.output.extend(view);
        answer.output.extend(length.to_le_bytes());
        Ok(answer)
    }

    /// A historical gift, an ordinary assignment (even to the same person), and a fork
    /// are not proof. Use the fold's effective slot and the writer from the row stamp.
    fn dispatch_view(&self, task: &Loaded) -> Option<DispatchSeen> {
        let (given, by, to) = current_gift(task)?;
        let mut briefs = self.briefs(task);
        let revision = briefs.len() as u32;
        let brief = postcard::to_allocvec(&briefs.pop()?).ok()?;
        Some(DispatchSeen {
            task: task.id,
            place: task.place,
            given,
            by,
            to,
            attempt: task.standing.holder.map(|h| h.attempt),
            revision,
            digest: core_pack_api::base::fingerprint::file_hash(&brief),
            versions: self.dispatch_versions(task)?,
        })
    }

    /// Include the inputs to the assignment/try fold as well as the entity (revision
    /// counter) and its document edits. Different readers must see the same evidence.
    fn dispatch_versions(&self, task: &Loaded) -> Option<Vec<(RowKey, Id)>> {
        let entity = task_key(task.id);
        let mut versions = BTreeMap::new();
        versions.insert(entity.clone(), self.view.get(&entity)?.version());
        let parts =
            [kinds::FACT, kinds::REPORT, kinds::RESULT].map(|kind| part_key(&kind, task.id, b""));
        let document = RowKey::by_id(
            core_pack_api::base::register::Name::new("memory.document"),
            task.id,
        );
        for prefix in parts.into_iter().chain([document]) {
            for (key, row) in self.view.scan(&prefix.table, &prefix.key) {
                if row.place == task.place {
                    versions.insert(RowKey::new(prefix.table.clone(), key), row.version());
                }
            }
        }
        Some(versions.into_iter().collect())
    }

    /// `tasks.tries`: every try of a task and how each ended. A try ends in its holder's newest result, else in the
    /// give-back or the refusal that names it, else it is set aside when the fold closed it; else it is open.
    pub fn tries(&self, args: crate::forms::TriesArgs) -> Result<Answer, Refusal> {
        let task = ready!(self.load(args.task));
        let (entries, next) = self.entry_page(&task, args.page)?;
        let closing = task.closing().filter(|(seen, _)| seen.attempt.is_none());
        let tries = task.standing.tries.iter().map(|holder| {
            let result = task.results.iter().filter(|(seen, _)| seen.attempt == Some(holder.attempt) && seen.by == holder.by).max_by_key(|(seen, _)| (seen.at, seen.id));
            let result = result.map(|(seen, row)| TryEnded { how: if row.outcome == Outcome::Done { TryEnd::Done } else { TryEnd::Failed }, at: Some(seen.at), text: row.text.clone() });
            let back = || {
                let report = task.reports.iter().filter(|(seen, _)| seen.attempt == Some(holder.attempt) && matches!(seen.kind, ReportKind::GivenBack | ReportKind::Refused)).max_by_key(|(seen, _)| (seen.at, seen.id));
                report.map(|(seen, row)| TryEnded { how: if seen.kind == ReportKind::Refused { TryEnd::Refused } else { TryEnd::GivenBack }, at: Some(seen.at), text: row.text.clone() })
            };
            let set_aside = || task.standing.overruled.contains(&holder.attempt).then(|| TryEnded { how: TryEnd::SetAside, at: None, text: String::new() });
            // A try still open on a task that ended by a result with no try (the Owner's close, a close as failed)
            // ends with it: set aside at that result's time, its words the close's reason (row m3-table-close-is-closed-in-the-vault).
            let closed = || closing.filter(|_| task.state.is_end()).map(|(seen, row)| TryEnded { how: TryEnd::SetAside, at: Some(seen.at), text: row.text.clone() });
            // A try a reopen ended (row m3-done-task-opens-again) stays ended where it ended: at the first close with no
            // try after it began and not after the reopen, its words that close's reason; else at the reopen.
            let reopened = || {
                let at = task.standing.reopened_at.filter(|_| task.standing.ended_by_reopen.contains(&holder.attempt))?;
                let close = task.results.iter().filter(|(seen, _)| seen.attempt.is_none() && seen.at >= holder.at && seen.at <= at).min_by_key(|(seen, _)| (seen.at, seen.id));
                Some(close.map_or(TryEnded { how: TryEnd::SetAside, at: Some(at), text: String::new() }, |(seen, row)| TryEnded { how: TryEnd::SetAside, at: Some(seen.at), text: row.text.clone() }))
            };
            TrySeen { attempt: holder.attempt, number: holder.number, by: holder.by, at: holder.at, ended: result.or_else(back).or_else(set_aside).or_else(reopened).or_else(closed) }
        });
        // Every result with who set it aside, when and why (row m3-done-task-opens-again): nothing of an earlier end is lost.
        let closes_now = task.closing().map(|(seen, _)| seen.id);
        let mut results: Vec<ResultEntry> = task
            .results
            .iter()
            .map(|(seen, row)| {
                let aside = task
                    .facts
                    .iter()
                    .filter_map(|fact| match &fact.fact {
                        Fact::Reopened { by, sets_aside } if *by == fact.written_by && *sets_aside == seen.id => Some(SetAsideSeen { by: *by, at: fact.at, why: words_of_act(&task, fact) }),
                        // A redo's reason, when its writer gave one.
                        Fact::Assigned { by, sets_aside: Some(aside), .. }
                        | Fact::LeadAssigned { by, sets_aside: Some(aside), .. }
                            if *by == fact.written_by && *aside == seen.id => {
                            Some(SetAsideSeen { by: *by, at: fact.at, why: words_of_act(&task, fact) })
                        }
                        _ => None,
                    })
                    .min_by_key(|aside| aside.at);
                ResultEntry { result: seen.id, attempt: seen.attempt, outcome: seen.outcome, by: seen.by, at: seen.at, text: row.text.clone(), closes: closes_now == Some(seen.id), set_aside: aside }
            })
            .collect();
        results.sort_by_key(|entry| (entry.at, entry.result));
        let caller = self.me();
        let mut declined: Vec<DeclinedReport> = task
            .reports
            .iter()
            .filter(|(seen, _)| seen.kind == ReportKind::Declined && seen.by == caller)
            .map(|(seen, row)| DeclinedReport {
                report: seen.id,
                at: seen.at,
                text: row.text.clone(),
            })
            .collect();
        declined.sort_by_key(|entry| (entry.at, entry.report));
        let made = made(&task);
        let prior_check = self.prior_check(&task, &results);
        done(
            &TriesSeen {
                task: task.id,
                state: task.state,
                tries: tries.collect(),
                made_by: made.map(|seen| seen.written_by),
                made_at: made.map(|seen| seen.at),
                results,
                declined,
                dispositions: dispositions_of(&task),
                pauses: task.pauses.history,
                prior_check,
                entries,
                next,
            },
            Batch::new(),
        )
    }

    /// The check recorded with the kept result of a LIVE task repeated after `tasks.redo` or a steering reopen (row
    /// tasks-repeat-shows-result-and-check): of `results`, the newest Done result of a real try (it names its try)
    /// that was set aside and closes nothing now, the greatest `(at, result)`; with what its finish recorded (the ask
    /// or the review behind it, where it was judged) and the done means of the revision it was judged against, from
    /// that revision alone. An ended task, or a live one with no such result, has none.
    fn prior_check(&self, task: &Loaded, results: &[ResultEntry]) -> Option<PriorCheck> {
        if task.state.is_end() {
            return None;
        }
        let kept = results
            .iter()
            .filter(|entry| entry.outcome == Outcome::Done && entry.attempt.is_some())
            .filter(|entry| entry.set_aside.is_some() && !entry.closes)
            .max_by_key(|entry| (entry.at, entry.result))?;
        let (_, row) = task.results.iter().find(|(seen, _)| seen.id == kept.result)?;
        let at = row.judged.and_then(|judged| (judged.brief_revision as usize).checked_sub(1));
        let brief = at.and_then(|at| self.briefs(task).into_iter().nth(at));
        let done_means = brief.map(|brief| brief.done_means).unwrap_or_default();
        Some(PriorCheck { result: kept.result, behind: row.behind, judged: row.judged, done_means })
    }

    /// `tasks.questions` (row m3-question-rows-inside): the asks at the call's place, in the order of their ids, each
    /// with the row it hangs on (its id and line), the question in full, its asker and when it was asked, what the
    /// asker does meanwhile, its state and its answer: the ask's closing result (a steering answer), its text whole,
    /// who wrote it and when. `asker` keeps the asks of that person; `open_only` those still open.
    pub fn questions(&self, args: QuestionsArgs) -> Result<Answer, Refusal> {
        let keep = |task: &Loaded| {
            task.meta.role == Role::Ask
                && task.meta.ask.is_some()
                && args.asker.is_none_or(|asker| task.standing.owner == Some(asker))
                && !(args.open_only && task.state != TaskState::Asked)
        };
        let (mut questions, mut from) = (Vec::new(), None);
        loop {
            // A task that is no ask is passed over on its own row, its parts unread (`keep` turns it down).
            let walked = ready!(self.walk_where(
                from,
                ceilings::TASKS_READ,
                |meta| meta.role == Role::Ask && meta.ask.is_some(),
                |task| Ok(keep(task)),
            ));
            for ask in &walked.tasks {
                let Some(spec) = &ask.meta.ask else { continue };
                let row = match ask.meta.parent {
                    Some(parent) => ready!(self.try_load(parent)),
                    None => None,
                };
                let asked = made(ask);
                let answer = ask.closing().map(|(seen, row)| QuestionAnswer { text: row.text.clone(), by: row.by, at: seen.at });
                questions.push(QuestionSeen {
                    ask: ask.id,
                    row: ask.meta.parent,
                    row_line: row.map(|row| row.line),
                    question: spec.what.clone(),
                    asker: ask.standing.owner,
                    asked_at: asked.map(|seen| seen.at),
                    meanwhile: spec.default,
                    state: ask.state,
                    answer,
                    until: (ask.state == TaskState::Asked).then_some(spec.until).flatten(),
                });
            }
            match walked.next {
                Some(next) => from = Some(next),
                None => break,
            }
        }
        done(&QuestionsSeen { questions }, Batch::new())
    }

    /// The task ended by a steering close: its closing result is one a Closed fact names.
    fn closed_by_the_table(task: &Loaded) -> bool {
        task.closing().is_some_and(|(seen, _)| task.standing.closed_by_steering.iter().any(|(result, _)| *result == seen.id))
    }

    pub(super) fn states(tasks: &[Loaded]) -> BTreeMap<Id, TaskState> {
        tasks.iter().map(|task| (task.id, task.state)).collect()
    }

    /// `tasks.list`: the tasks at the call's place, in the order of their ids (the same rows give the same list),
    /// from the row after `after`. One call loads at most the ceiling of tasks; `more` with `next` says where the
    /// next call goes on, so a live task is never hidden behind ended ones. `newest_first` gives the same tasks in the
    /// order they were made ([`Act::newest_page`]).
    pub fn list(&self, args: ListArgs, newest_first: bool) -> Reading<ListSeen> {
        let default = self.cx.settings.get(&keys::LIST_DEFAULT_COUNT).and_then(Value::as_int).unwrap_or(crate::declaration::defaults::LIST_DEFAULT_COUNT).clamp(1, ceilings::TASKS_READ as i64) as usize;
        let count = if args.count == 0 { default } else { (args.count as usize).min(ceilings::TASKS_READ) };
        let wanted = |task: &Loaded| {
            // What is still open with a person: the open asks that name them, and the open tasks assigned to them.
            let open_with = |person: Id| match task.meta.role {
                Role::Ask => task.state == TaskState::Asked && task.meta.ask.as_ref().is_some_and(|spec| spec.who.contains(&person)),
                // A task the table closed (the steering close, `tasks.steer` Close) while the person's try stands (row
                // m3-table-close-is-closed-in-the-vault) is still with them: their start shows it closed, by whom and why,
                // until their try ends. Any other ended task is not.
                _ => task.standing.assignee == Some(person) && (!task.state.is_end() || (task.standing.holder.is_some_and(|holder| holder.by == person) && Self::closed_by_the_table(task))),
            };
            let asked = args.asked.is_none_or(open_with);
            asked && args.origin.is_none_or(|origin| task.meta.origin == Some(origin)) && args.role.is_none_or(|role| task.meta.role == role) && !(args.live_only && task.state.is_end())
        };
        let next_up = |task: &Loaded| {
            task.state == TaskState::Open && task.meta.open_to_take && wanted(task)
        };
        if newest_first {
            // What is next is read as `ready_page` reads it: open to take, with a result on everything it waits on.
            return self.newest_page(args.after, count, |task| {
                if args.ready_only {
                    Ok(next_up(task) && self.seen(task, false, &BTreeMap::new())?.ready)
                } else {
                    Ok(wanted(task))
                }
            });
        }
        if args.ready_only {
            return self.ready_page(args.after, count, next_up);
        }
        // Without a filter Memory can cut the page itself, with one row of lookahead.
        let filtered = args.asked.is_some()
            || args.origin.is_some()
            || args.role.is_some()
            || args.live_only;
        let most = if filtered { ceilings::TASKS_READ } else { count };
        let walked = self.walk_where(args.after, most, |_| true, |task| Ok(wanted(task)))?;
        let states = Self::states(&walked.tasks);
        let mut seen = Vec::new();
        for task in walked.tasks.iter().take(count) {
            seen.push((0, self.seen(task, false, &states)?));
        }
        // Cut at the count: the next call goes on after the last task given; else after the last row walked.
        let next = if walked.tasks.len() > seen.len() { seen.last().map(|(_, last)| last.task) } else { walked.next };
        let waits = walked.tasks.iter().take(count).filter_map(Loaded::task_wait).collect();
        let short_names = walked.tasks.iter().take(count).filter_map(Loaded::task_short_name).collect();
        Ok(ListSeen { more: next.is_some(), tasks: seen, unreadable: walked.unreadable, next, cut: None, waits, short_names })
    }

    /// What is next (`ready_only`): open to take (a task held for an assign is no one's next), and everything it waits on has a result (read once when it is not among
    /// these); in the order its owner gave (the priority of `tasks.revise`, 1 first; a task with none after those
    /// with one), then by id. Every open task of the place is walked, walk after walk, so the order is the place's
    /// and not one walk's. A page is cut as a room's read is: `next` names its last task when more ready tasks
    /// follow, and a call with that `after` goes on after it in this order (a task taken since keeps its place in
    /// the order: its priority and id are read again).
    fn ready_page(&self, after: Option<Id>, count: usize, keep: impl Fn(&Loaded) -> bool) -> Reading<ListSeen> {
        let (mut open, mut unreadable, mut from) = (Vec::new(), 0, None);
        loop {
            let walked =
                self.walk_where(from, ceilings::TASKS_READ, |_| true, |task| Ok(keep(task)))?;
            unreadable += walked.unreadable;
            open.extend(walked.tasks);
            match walked.next {
                Some(next) => from = Some(next),
                None => break,
            }
        }
        let states = Self::states(&open);
        let order = |task: &Loaded| Self::order_key(task.meta.priority, task.id);
        let mut ready = Vec::new();
        for task in &open {
            let seen = self.seen(task, false, &states)?;
            if seen.state == TaskState::Open && seen.ready {
                ready.push((task, seen));
            }
        }
        ready.sort_by_key(|(task, _)| order(*task));
        let start = match after {
            None => 0,
            Some(after) => {
                let at = match open.iter().find(|task| task.id == after) {
                    Some(task) => Some(order(task)),
                    None => self.try_load(after)?.map(|task| order(&task)),
                };
                let at = at.ok_or_else(|| refuse(words::INPUT_UNREADABLE, "the `after` of a ready read names no task of this place the reader is shown"))?;
                ready.partition_point(|(task, _)| order(*task) <= at)
            }
        };
        let end = start.saturating_add(count).min(ready.len());
        let next = (end < ready.len() && end > start).then(|| ready[end - 1].0.id);
        let given: Vec<(&Loaded, TaskSeen)> = ready.drain(start..end).collect();
        let short_names = given.iter().filter_map(|(task, _)| task.task_short_name()).collect();
        let tasks = given.into_iter().map(|(_, seen)| (0, seen)).collect();
        // A task that is next is open: no result of it waits.
        Ok(ListSeen { more: next.is_some(), tasks, unreadable, next, short_names, ..ListSeen::default() })
    }

    /// `tasks.tree`: a task and what hangs under it, depth first, each task after its parent, from the row after
    /// `after`. A part of a ROOTED tree that does not hold the root (a later part) gives the part's tasks under that
    /// root, each at its depth under the root.
    pub fn tree(&self, args: TreeArgs) -> Result<Answer, Refusal> {
        let walked = ready!(self.walk_where(
            args.after,
            ceilings::TASKS_WALKED,
            |_| true,
            |_| Ok(true),
        ));
        let (tasks, next, unreadable) = (walked.tasks, walked.next, walked.unreadable);
        let states = Self::states(&tasks);
        let depth_most = if args.depth == 0 { ceilings::TREE_DEPTH } else { args.depth.min(ceilings::TREE_DEPTH) };
        let by_id: BTreeMap<Id, &Loaded> = tasks.iter().map(|task| (task.id, task)).collect();
        let mut children: BTreeMap<Option<Id>, Vec<Id>> = BTreeMap::new();
        for task in &tasks {
            // A task whose parent is not among the tasks here hangs at the top: its parent is not shown or not here.
            children.entry(task.meta.parent.filter(|parent| by_id.contains_key(parent))).or_default().push(task.id);
        }
        let (mut out, mut waits, mut short_names) = (Vec::new(), Vec::new(), Vec::new());
        // An explicit stack: a chain of parents a caller made cannot overflow the call stack, and a cycle ends at the depth.
        // How deep under the root a task of this part hangs: its parents are climbed, one outside the part read once
        // through this act's view, as far as the depth asked. `None`: it does not hang under the root.
        let mut parents: BTreeMap<Id, Option<Id>> = BTreeMap::new();
        let mut depth_under = |root: Id, mut at: Id| -> Reading<Option<u32>> {
            for depth in 1..=depth_most {
                let parent = match by_id.get(&at) {
                    Some(task) => task.meta.parent,
                    None => match parents.entry(at) {
                        std::collections::btree_map::Entry::Occupied(e) => *e.get(),
                        std::collections::btree_map::Entry::Vacant(e) => {
                            *e.insert(self.try_load(at)?.and_then(|task| task.meta.parent))
                        }
                    },
                };
                let Some(parent) = parent else { return Ok(None) };
                at = parent;
                if at == root {
                    return Ok(Some(depth));
                }
            }
            Ok(None)
        };
        let mut stack: Vec<(u32, Id)> = match args.root {
            // The root, where this part holds it, and every task of the part that hangs under the root by a parent
            // the part does not hold (the root or a task between them was in another part).
            Some(root) => {
                let root = ready!(self.load(root)).id;
                let mut roots = Vec::new();
                for &top in children.get(&None).into_iter().flatten().rev() {
                    if top != root && let Some(depth) = ready!(depth_under(root, top)) {
                        roots.push((depth, top));
                    }
                }
                roots.push((0, root));
                roots
            }
            None => children.get(&None).into_iter().flatten().rev().map(|id| (0, *id)).collect(),
        };
        while let Some((depth, id)) = stack.pop() {
            let Some(task) = by_id.get(&id) else { continue };
            out.push((depth, ready!(self.seen(task, false, &states))));
            waits.extend(task.task_wait());
            short_names.extend(task.task_short_name());
            if depth < depth_most && out.len() < ceilings::TASKS_WALKED {
                stack.extend(children.get(&Some(id)).into_iter().flatten().rev().map(|child| (depth + 1, *child)));
            }
        }
        // Cut at the ceiling of one walk: `next` is where the next call goes on (its `after`); with no root, a task
        // whose parent was in an earlier part hangs at the top of its own part.
        done(&ListSeen { tasks: out, more: next.is_some(), unreadable, next, cut: None, waits, short_names }, Batch::new())
    }
}

/// A steering reopen's remaining work or a redo's reason; empty when the act wrote none.
/// One writer can act twice in the same millisecond, so join on the act's basis too.
fn words_of_act(task: &Loaded, fact: &FactSeen) -> String {
    let words = task.reports.iter().find(|(report, _)| {
        report.by == fact.written_by
            && report.at == fact.at
            && report.attempt.is_none()
            && report.kind == ReportKind::Progress
            && task.report_bases.get(&report.id) == task.fact_bases.get(&fact.id)
    });
    words.map(|(_, row)| row.text.clone()).unwrap_or_default()
}

/// Try dispositions a read gives. A fact counts only when `by` is the proved writer. A refused
/// start and a continuation fold to the earliest `(at, id)` of that `(attempt, kind)`. Each
/// receipt is kept by its own id. The list is ordered by `(at, id)`.
fn dispositions_of(task: &Loaded) -> Vec<TryDispositionSeen> {
    let mut folded: BTreeMap<(Id, TryDisposition), TryDispositionSeen> = BTreeMap::new();
    let mut receipts: BTreeMap<Id, TryDispositionSeen> = BTreeMap::new();
    for seen in &task.facts {
        let Fact::TryDisposed { by, attempt, kind, reason } = &seen.fact else { continue };
        if *by != seen.written_by {
            continue;
        }
        let entry = TryDispositionSeen {
            id: seen.id,
            attempt: *attempt,
            kind: *kind,
            by: *by,
            at: seen.at,
            reason: reason.clone(),
        };
        if *kind == TryDisposition::RowReceipt {
            receipts.entry(seen.id).or_insert(entry);
            continue;
        }
        let key = (*attempt, *kind);
        let earlier = match folded.get(&key) {
            Some(prior) => (entry.at, entry.id) < (prior.at, prior.id),
            None => true,
        };
        if earlier {
            folded.insert(key, entry);
        }
    }
    let mut dispositions: Vec<_> = folded.into_values().chain(receipts.into_values()).collect();
    dispositions.sort_by_key(|entry| (entry.at, entry.id));
    dispositions
}
