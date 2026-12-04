//! The owed push: the filler's entry of `tasks.tracker.changed`, the entry that hears the kinds of `tasks` (the
//! fallback of a missed fill), and the try of an owed push's work.

use super::*;

impl LinearBody {
    pub(super) fn task_changed(&self, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, told: TrackerChanged) -> Result<Answer, Refusal> {
        if told.how == TrackerHow::Gone {
            // The link and the events name the task as their source: the task's erase takes them. A task archived or
            // deleted leaves its link unbound, by a put (a plain delete of a travelling row comes back); a pending
            // push keeps its link until its outcome settles.
            return match self.link(cx, view, &told.task)? {
                Some((row, link)) if !link.opted_out && link.pushed_in.is_none() => {
                    let released = self.release_issue(cx, view, core, &told.task, &link, row.place)?;
                    done(&TrackerTold { mirrored: false }, self.put_link(cx, view, core, &told.task, row.place, &Self::unbound(told.task, &link))?.and(released))
                }
                _ => done(&TrackerTold { mirrored: false }, Batch::new()),
            };
        }
        match self.link(cx, view, &told.task)? {
            Some((row, link)) if !link.opted_out => {
                let link = LinkRow { told_edits: told.edits, ..link };
                let (batch, work) = self.mark_owed(cx, view, core, &told.task, row.place, link)?;
                Ok(Answer { work: work.into_iter().collect(), ..done(&TrackerTold { mirrored: true }, batch)? })
            }
            _ => done(&TrackerTold { mirrored: false }, Batch::new()),
        }
    }

    /// A change of a task told: the link is marked owed and its count of changes told goes up. One work per told
    /// change (one kind and key is one work for ever): the key is the task and that count, which an assign or a
    /// cancel raises as an edit does. While only a create leaves, a task whose issue exists has nothing that could
    /// leave (`linear.no_atomic_compare`): the change stays owed in the link's row and no send is asked.
    fn mark_owed(&self, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, task: &Id, place: core_pack_api::rows::scope::Place, link: LinkRow) -> Result<(Batch, Option<EnqueueWork>), Refusal> {
        let issued = link.issue.is_some();
        let next = LinkRow { owed: true, changes_told: link.changes_told.saturating_add(1), ..link };
        let batch = self.put_link(cx, view, core, task, place, &next)?;
        let work = (!issued).then(|| EnqueueWork { kind: verbs::PUSH_OWED, key: [&task.to_stored()[..], &next.changes_told.to_le_bytes()[..]].concat(), bytes: encode(task) });
        Ok((batch, work))
    }

    /// The fallback of a missed fill: a row of a kind of `tasks` was written or changed. The task's id is the heard
    /// key's first 33 bytes; the task is read through `tasks.get` AT THE HEARD ROW'S PLACE (the core's page 15);
    /// a bound link that is not owed yet is marked owed as the filler's entry marks it. A change it cannot read or
    /// that names no link is acknowledged with nothing done: it refuses nothing it can acknowledge.
    pub(super) fn tasks_heard(&self, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, heard: HeardChanges) -> Result<Answer, Refusal> {
        let (mut batch, mut work, mut marked) = (Batch::new(), Vec::new(), std::collections::BTreeSet::new());
        for change in heard.changes.iter().filter(|change| matches!(change.how, HeardHow::Written | HeardHow::Changed)) {
            let Some(task) = change.key.key.get(..33).and_then(Id::from_stored) else { continue };
            let Some(row) = view.get(&change.key) else { continue };
            if marked.contains(&task) {
                continue;
            }
            let input = ActInput { place: Some(row.place), args: encode(&crate::tasks_forms::TaskRef { task }), ..ActInput::default() }.encode();
            let InnerCall::Done(_) = core.call_verb(&Name::new("tasks.get"), &input) else { continue };
            let Ok(Some((link_row, link))) = self.link(cx, view, &task) else { continue };
            if link.opted_out || link.owed {
                continue;
            }
            let (more, owed) = self.mark_owed(cx, view, core, &task, link_row.place, link)?;
            batch = batch.and(more);
            work.extend(owed);
            marked.insert(task);
        }
        Ok(Answer { work, ..done(&(), batch)? })
    }

    /// The try of an owed push: `linear.push` with what it is asked under now, at the task's place. A push held for
    /// the Owner is waited on (the try ends and the next one finds the same held push); a task no longer owed, bound
    /// or pushable ends the work.
    pub(super) fn push_owed(&self, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, work: WorkTry) -> Result<Answer, Refusal> {
        let task: Id = postcard::from_bytes(&work.bytes).map_err(|_| Refusal::new(words::INPUT_UNREADABLE, "the work names no task"))?;
        let (Some((_, link)), Some(task_row)) = (self.link(cx, view, &task)?, view.get(&task_key(&task))) else { return Ok(Answer::default()) };
        // A work enqueued before the create finds the issue made: nothing more could leave (create-only).
        if link.issue.is_some() {
            return Ok(Answer::default());
        }
        let Some(args) = self.push_args(cx, view, core, &task, &task_row, &link) else { return Ok(Answer::default()) };
        // The request is made from the task's row and the link's: the call names both (landing 61), so a change of
        // either between the Owner's ask and the yes runs nothing under that yes.
        let input = ActInput { args: encode(&args), place: Some(cx.place), binds: vec![task_key(&task), link_key(&task)], ..ActInput::default() }.encode();
        match core.call_verb(&verbs::PUSH, &input) {
            InnerCall::Done(_) | InnerCall::DoneNotAtHand(_) => Ok(Answer::default()),
            InnerCall::Held(held) => Ok(Answer::waiting_on(held)),
            InnerCall::Refused(refusal) => Err(refusal),
        }
    }
}
