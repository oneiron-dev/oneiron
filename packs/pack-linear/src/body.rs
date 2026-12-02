//! The compiled body of the linear pack. Every entry is called by the Gate after it judged the call, with one
//! context, a narrowed view and the input's frame, and answers output bytes and a `Batch`. A body judges no power and
//! sends nothing itself: a request leaves through `call_port`, after the act's commit for a mutation.
//!
//! The link and the event rows are written naming the task's row as their source (`put_table_row`): only whoever
//! reads the task reads them, and an erase of the task takes them. They hold ids, hashes and states, never a word of
//! the task: the words are read from `tasks.get` when a push is shaped.

use crate::declaration::declaration;
use crate::forms::*;
use crate::merge;
use crate::tasks_forms::{AssignArgs, NoteArgs, TaskSeen, TaskState, TrackerChanged, TrackerHow, TrackerTold};
use crate::wire::{self, Mapping};
use crate::{JOB_PULL, PACK, keys, kinds, ports, verbs, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::memory::{TABLE_ENTITY, WriteContext, Writer, WriterClass};
use core_pack_api::rows::store::{Batch, Draft, KindDecl, Row, RowKey, View};
use core_pack_api::{ActContext, ActInput, Answer, CompiledBody, CoreCalls, Declaration, EnqueueWork, HeardChanges, HeardHow, HookOutcome, HookPoint, InnerCall, OutcomeTold, OutsideOutcome, Pin, PortCall, WorkTry, read_input};
use serde::Serialize;
use serde::de::DeserializeOwned;

/// The compiled body. It holds its own declaration, read for the verbs' forms and the keys' defaults.
#[derive(Clone, Debug)]
pub struct LinearBody {
    declaration: Declaration,
    pin: Pin,
}

impl Default for LinearBody {
    fn default() -> Self {
        LinearBody::new()
    }
}

/// The key of a task's row in Memory's entity table (NAMES[tasks], section 4).
pub fn task_key(task: &Id) -> RowKey {
    RowKey::by_id(TABLE_ENTITY, *task)
}

/// The key of a task's link: the task's stored id, then `/link`.
pub fn link_key(task: &Id) -> RowKey {
    RowKey::new(kinds::LINK, [&task.to_stored()[..], b"/link"].concat())
}

/// The key of one event row: the task's stored id, `/`, the digest's stored id. One row per digest: the replay
/// identity of what made it.
pub fn event_key(task: &Id, digest: &Id) -> RowKey {
    RowKey::new(kinds::EVENT, [&task.to_stored()[..], b"/", &digest.to_stored()[..]].concat())
}

/// The key of a push act's row: the act's id.
pub fn pushed_key(act: &Id) -> RowKey {
    RowKey::by_id(kinds::PUSHED, *act)
}

/// The key of an issue's row: the issue id's bytes, at most [`ISSUE_ID_MOST`] of them.
pub fn issue_key(issue_id: &str) -> RowKey {
    RowKey::new(kinds::ISSUE, issue_id.as_bytes())
}

/// A ceiling on an issue id's bytes (Linear's ids are UUIDs, 36 bytes): it keeps a key small, it is no policy.
pub const ISSUE_ID_MOST: usize = 128;

const CURSOR_KEY: &[u8] = b"pull";
const ACCOUNT_KEY: &[u8] = b"login";

fn encode<T: Serialize>(value: &T) -> Vec<u8> {
    postcard::to_allocvec(value).expect("a form of plain data encodes")
}

fn done<T: Serialize>(output: &T, batch: Batch) -> Result<Answer, Refusal> {
    Ok(Answer { output: encode(output), batch, ..Answer::default() })
}

fn unreadable_row(key: &RowKey) -> Refusal {
    Refusal::new(words::ROW_UNREADABLE, format!("a row of {} does not read in its form", key.table))
}

impl LinearBody {
    pub fn new() -> LinearBody {
        let declaration = declaration();
        let pin = declaration.pin();
        LinearBody { declaration, pin }
    }

    pub fn declaration(&self) -> &Declaration {
        &self.declaration
    }

    fn kind(&self, name: &Name) -> &KindDecl {
        self.declaration.kinds.iter().find(|k| &k.name == name).expect("a kind this pack declares")
    }

    fn args<T: DeserializeOwned>(&self, name: &Name, cx: &ActContext, input: &[u8]) -> Result<T, Refusal> {
        let verb = self.declaration.verbs.iter().find(|v| &v.name == name).ok_or_else(|| no_such_entry(name))?;
        let frame = read_input(verb, &cx.place, input)?;
        postcard::from_bytes(&frame.args).map_err(|_| Refusal::new(words::INPUT_UNREADABLE, format!("the input of {name} does not read as its form")))
    }

    fn setting(&self, cx: &ActContext, key: &Name) -> Value {
        let declared = || self.declaration.keys.iter().find(|k| &k.name == key).map(|k| k.default.clone());
        cx.settings.get(key).cloned().or_else(declared).expect("a key the body reads is a key the pack declares")
    }

    fn int(&self, cx: &ActContext, key: &Name) -> i64 {
        self.setting(cx, key).as_int().unwrap_or_default()
    }

    /// The mapping in force: the team and the two maps of text to text. A map entry that is not text is left out.
    fn mapping(&self, cx: &ActContext) -> Result<Mapping, Refusal> {
        let text_map = |key: &Name| match self.setting(cx, key) {
            Value::Map(entries) => entries.into_iter().filter_map(|(k, v)| if let Value::Text(t) = v { Some((k, t)) } else { None }).collect(),
            _ => Default::default(),
        };
        let team = match self.setting(cx, &keys::TEAM) {
            Value::Text(team) => team,
            _ => String::new(),
        };
        let mapping = Mapping { team, status_ids: text_map(&keys::STATUS_MAP), assignee_ids: text_map(&keys::ASSIGNEE_MAP) };
        mapping.check()?;
        Ok(mapping)
    }

    fn writer(cx: &ActContext) -> WriteContext {
        WriteContext { writer: Writer { id: cx.actor.id, class: WriterClass::Outside }, at: cx.at }
    }

    /// The link of a task, through the view: a row the act is not shown, or outside the call's place for a call that
    /// is not the pack's own, reads as no link.
    fn link(&self, cx: &ActContext, view: &dyn View, task: &Id) -> Result<Option<(Row, LinkRow)>, Refusal> {
        let key = link_key(task);
        let Some(row) = view.get(&key) else { return Ok(None) };
        if !cx.is_own_act_of(&PACK) && !row.place.is_inside(&cx.place) {
            return Ok(None);
        }
        let link: LinkRow = row.read_in_form().map_err(|_| unreadable_row(&key))?;
        Ok(Some((row, link)))
    }

    /// A put of the link, named from the task's row, at the link's own place (or the call's for a new one).
    fn put_link(&self, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, task: &Id, place: core_pack_api::rows::scope::Place, link: &LinkRow) -> Result<Batch, Refusal> {
        let draft = Draft::in_form(link_key(task), kinds::LINK, place, link).map_err(|_| unreadable_row(&link_key(task)))?;
        core.memory().put_table_row(view, self.kind(&kinds::LINK), &Self::writer(cx), draft, &[task_key(task)])
    }

    /// One event row, named from the task's row. `None` when a row with that digest already stands: a replay.
    fn put_event(&self, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, place: core_pack_api::rows::scope::Place, event: &EventRow) -> Result<Option<Batch>, Refusal> {
        let key = event_key(&event.task, &event.digest);
        if view.get(&key).is_some() {
            return Ok(None);
        }
        let draft = Draft::in_form(key.clone(), kinds::EVENT, place, event).map_err(|_| unreadable_row(&key))?;
        core.memory().put_table_row(view, self.kind(&kinds::EVENT), &Self::writer(cx), draft, &[task_key(&event.task)]).map(Some)
    }

    // ---------------------------------------------------------------------------------------------
    // The link's own verbs
    // ---------------------------------------------------------------------------------------------

    fn connect(&self, cx: &ActContext, args: ConnectArgs) -> Result<Answer, Refusal> {
        let draft = Draft::in_form(RowKey::new(kinds::ACCOUNT, ACCOUNT_KEY), kinds::ACCOUNT, cx.place, &AccountRow { login: args.login }).map_err(|_| Refusal::new(words::INPUT_UNREADABLE, "the login handle"))?;
        done(&Connected { login: args.login }, Batch::new().put(draft))
    }

    fn state(task: Id, link: &LinkRow) -> LinkState {
        LinkState { task, bound: !link.opted_out, opted_out: link.opted_out, mapping_revision: link.mapping_revision }
    }

    /// The task must be shown to the caller, inside the call's place.
    fn shown_task(&self, cx: &ActContext, view: &dyn View, task: &Id) -> Result<Row, Refusal> {
        let row = view.get(&task_key(task)).filter(|row| row.place.is_inside(&cx.place) && row.kind == kinds::TASK);
        row.ok_or_else(|| Refusal::new(words::NO_SUCH_TASK, "no such task at this place"))
    }

    fn bind(&self, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, args: BindArgs) -> Result<Answer, Refusal> {
        let task_row = self.shown_task(cx, view, &args.task)?;
        let before = self.link(cx, view, &args.task)?.map(|(_, link)| link);
        if before.as_ref().is_some_and(|link| !link.opted_out) {
            return Err(Refusal::new(words::ALREADY_BOUND, "the task is bound already: unbind it first"));
        }
        if let Some(issue) = &args.issue {
            self.issue_free(cx, issue)?;
        }
        // The link's generation only goes up (an unbind keeps the row): an old expected revision never reads as
        // current again, and a create of this generation is a new operation.
        let changes_told = before.as_ref().map_or(0, |link| link.changes_told);
        let generation = before.map_or(1, |link| link.mapping_revision.saturating_add(1));
        let claim = match &args.issue {
            Some(issue) => self.claim_issue(cx, view, core, &issue.issue_id, &args.task, task_row.place)?,
            None => Batch::new(),
        };
        let link = LinkRow { task: Some(args.task), issue: args.issue, mapping_revision: generation, owed: true, changes_told, ..LinkRow::default() };
        let batch = self.put_link(cx, view, core, &args.task, task_row.place, &link)?.and(claim);
        done(&Self::state(args.task, &link), batch)
    }

    /// An issue of the team in force that no other task links (old `LinearMappingOp::Link`: "an issue of the
    /// configured tracker team that no other TASK links").
    /// Old `linear_sync/facade.rs` lines 376 to 387: a team is set, the issue is of it, its id and identifier are
    /// not blank (and the id within its ceiling).
    fn issue_free(&self, cx: &ActContext, issue: &IssueRef) -> Result<(), Refusal> {
        let team = self.mapping(cx)?.team;
        if team.is_empty() || issue.team_id != team {
            return Err(Refusal::new(words::INPUT_UNREADABLE, format!("{} is not an issue of the team that {} names", issue.identifier, keys::TEAM)));
        }
        if issue.issue_id.trim().is_empty() || issue.identifier.trim().is_empty() || issue.issue_id.len() > ISSUE_ID_MOST {
            return Err(Refusal::new(words::INPUT_UNREADABLE, format!("an issue's id and identifier are not blank, and the id holds at most {ISSUE_ID_MOST} bytes")));
        }
        Ok(())
    }

    /// The issue's row for this task, put naming the task as its source. A row that names another task refuses
    /// (`linear.issue_taken`); one this act is not shown refuses in Memory (`memory.not_shown`) and tells nothing of
    /// the task behind it. So two tasks never link one issue, whoever can see whom.
    fn claim_issue(&self, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, issue_id: &str, task: &Id, place: core_pack_api::rows::scope::Place) -> Result<Batch, Refusal> {
        let key = issue_key(issue_id);
        if let Some(row) = view.get(&key) {
            let held: IssueLinkRow = row.read_in_form().map_err(|_| unreadable_row(&key))?;
            if held.task.is_some_and(|other| &other != task) {
                return Err(Refusal::new(words::ISSUE_TAKEN, "another task links this issue"));
            }
            // A released issue row still names the task that released it as its source: bound to ANOTHER task it
            // would join that task's lineage, and that task's erase would take the live row. Until the core frees
            // a key (ISSUE-KEY-RELEASE) such a rebind is refused; only the task that released it binds it again.
            let only_this_task = |sources: core_pack_api::rows::memory::SourcesOf| sources.not_shown == 0 && sources.shown == [task_key(task)];
            if held.task.is_none() && !core.memory().sources_of(view, &key).is_some_and(only_this_task) {
                return Err(Refusal::new(words::ISSUE_RELEASED, "this issue was released by another task: binding it again waits for ISSUE-KEY-RELEASE"));
            }
        }
        self.put_issue(cx, view, core, issue_id, task, place, Some(*task))
    }

    fn put_issue(&self, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, issue_id: &str, task: &Id, place: core_pack_api::rows::scope::Place, holder: Option<Id>) -> Result<Batch, Refusal> {
        let draft = Draft::in_form(issue_key(issue_id), kinds::ISSUE, place, &IssueLinkRow { task: holder }).map_err(|_| unreadable_row(&issue_key(issue_id)))?;
        core.memory().put_table_row(view, self.kind(&kinds::ISSUE), &Self::writer(cx), draft, &[task_key(task)])
    }

    /// The link's issue row, released: it stays, holding no task.
    fn release_issue(&self, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, task: &Id, link: &LinkRow, place: core_pack_api::rows::scope::Place) -> Result<Batch, Refusal> {
        match &link.issue {
            Some(issue) if view.get(&issue_key(&issue.issue_id)).is_some() => self.put_issue(cx, view, core, &issue.issue_id, task, place, None),
            _ => Ok(Batch::new()),
        }
    }

    /// The task linked to an issue, by the issue's key (old `task_verb/linear_store.rs` lines 252 to 257).
    fn task_of_issue(&self, view: &dyn View, issue_id: &str) -> Option<(Id, Row, LinkRow)> {
        let held: IssueLinkRow = view.get(&issue_key(issue_id))?.read_in_form().ok()?;
        let task = held.task?;
        let row = view.get(&link_key(&task))?;
        let link: LinkRow = row.read_in_form().ok()?;
        (!link.opted_out && link.issue.as_ref().is_some_and(|i| i.issue_id == issue_id)).then_some((task, row, link))
    }

    /// An unbind keeps the link's row with a state that says unbound (a plain delete of a row that travels comes
    /// back from another machine): no issue, no watermark, no hash; its generation goes up.
    fn unbind(&self, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, args: TaskRef) -> Result<Answer, Refusal> {
        let (row, link) = self.link(cx, view, &args.task)?.filter(|(_, link)| !link.opted_out).ok_or_else(|| Refusal::new(words::NOT_BOUND, "the task has no link"))?;
        merge::refuse_while_pending(&link)?;
        let unbound = Self::unbound(args.task, &link);
        let released = self.release_issue(cx, view, core, &args.task, &link, row.place)?;
        done(&Self::state(args.task, &unbound), self.put_link(cx, view, core, &args.task, row.place, &unbound)?.and(released))
    }

    fn unbound(task: Id, link: &LinkRow) -> LinkRow {
        LinkRow { task: Some(task), opted_out: true, mapping_revision: link.mapping_revision.saturating_add(1), changes_told: link.changes_told, ..LinkRow::default() }
    }

    fn read_mapping(&self, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, args: TaskRef) -> Result<Answer, Refusal> {
        let task_row = self.shown_task(cx, view, &args.task)?;
        let seen = match self.link(cx, view, &args.task)? {
            None => MappingSeen { task: args.task, link: None, opted_out: false, mapping_revision: 0, push: None },
            Some((_, link)) => MappingSeen {
                task: args.task,
                opted_out: link.opted_out,
                mapping_revision: link.mapping_revision,
                link: Some(LinkSeen { issue: link.issue.clone(), task_revision: link.task_revision, issue_updated_at_ms: link.issue_updated_at_ms, clashes: link.clashes.clone(), link_revision: link.link_revision }),
                push: self.push_args(cx, view, core, &args.task, &task_row, &link),
            },
        };
        done(&seen, Batch::new())
    }

    /// What a push of the task would be asked under now: `None` with no team, no login, an unbound link or a task
    /// `tasks.get` does not give.
    fn push_args(&self, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, task: &Id, task_row: &Row, link: &LinkRow) -> Option<PushArgs> {
        let mapping = self.mapping(cx).ok().filter(|m| !m.team.is_empty() && !link.opted_out)?;
        let fields = Self::task_fields(&self.task_seen(cx, core, task).ok()?).hashes();
        Some(PushArgs { task: *task, task_version: task_row.version(), link_generation: link.mapping_revision, mapping: mapping.digest(), login: self.login(view).ok()?, fields })
    }

    /// A mapping edit (old `mirror_edit.rs` and the facade's mapping door): only the Owner of the task (need G82:
    /// the body checks the task's owner from `tasks.get`); the mapping revision is compared first.
    fn edit_mapping(&self, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, args: MappingEdit) -> Result<Answer, Refusal> {
        let task_row = self.shown_task(cx, view, &args.task)?;
        let seen = self.task_seen(cx, core, &args.task)?;
        if seen.owner != Some(cx.actor.id) {
            return Err(Refusal::new(words::NOT_OWNER, "only the task's owner edits its mapping"));
        }
        let current = self.link(cx, view, &args.task)?.map(|(_, link)| link).unwrap_or_default();
        merge::refuse_while_pending(&current)?;
        if current.mapping_revision != args.expected_mapping_revision {
            return Err(Refusal::new(words::MAPPING_STALE, format!("the mapping is at revision {}", current.mapping_revision)));
        }
        let revision = current.mapping_revision.saturating_add(1);
        let mut issue_rows = Batch::new();
        let next = match args.op {
            MappingOp::Link { issue } => {
                if current.issue.is_some() && !current.opted_out {
                    return Err(Refusal::new(words::ALREADY_BOUND, "the task is linked already: unlink it first"));
                }
                self.issue_free(cx, &issue)?;
                issue_rows = self.claim_issue(cx, view, core, &issue.issue_id, &args.task, task_row.place)?;
                // A link with no common base: every field that differs at the next change is a clash.
                LinkRow { task: Some(args.task), issue: Some(issue), mapping_revision: revision, changes_told: current.changes_told, ..LinkRow::default() }
            }
            MappingOp::Unlink => {
                issue_rows = self.release_issue(cx, view, core, &args.task, &current, task_row.place)?;
                LinkRow { task: Some(args.task), opted_out: true, mapping_revision: revision, changes_told: current.changes_told, ..LinkRow::default() }
            }
            MappingOp::Mirror => {
                if current.issue.is_some() && !current.opted_out {
                    return Err(Refusal::new(words::ALREADY_BOUND, "the task is linked already"));
                }
                LinkRow { task: Some(args.task), mapping_revision: revision, owed: true, changes_told: current.changes_told, ..LinkRow::default() }
            }
        };
        let mut batch = self.put_link(cx, view, core, &args.task, task_row.place, &next)?.and(issue_rows);
        let digest = Id::of(crate::purposes::EVENT, &[b"mapping", &args.task.to_stored(), &revision.to_le_bytes()]);
        let event = EventRow { task: args.task, kind: EventKind::MappingEdit, direction: Direction::TaskToIssue, digest, how: ApplyHow::Applied, at: cx.at, content: None };
        if let Some(more) = self.put_event(cx, view, core, task_row.place, &event)? {
            batch = batch.and(more);
        }
        done(&Self::state(args.task, &next), batch)
    }

    fn provenance(&self, cx: &ActContext, view: &dyn View, args: ProvenanceArgs) -> Result<Answer, Refusal> {
        self.shown_task(cx, view, &args.task)?;
        let count = args.count.map_or_else(|| self.int(cx, &keys::PROVENANCE_PAGE).max(1) as usize, |c| c.max(1) as usize);
        let prefix = [&args.task.to_stored()[..], b"/"].concat();
        let mut events: Vec<EventRow> = view
            .scan(&kinds::EVENT, &prefix)
            .into_iter()
            .filter(|(_, row)| row.place.is_inside(&cx.place))
            .filter_map(|(_, row)| row.read_in_form::<EventRow>().ok())
            .filter(|e| args.before.is_none_or(|before| e.at < before))
            .collect();
        events.sort_by(|a, b| b.at.cmp(&a.at).then(b.digest.to_stored().cmp(&a.digest.to_stored())));
        let more = events.len() > count;
        events.truncate(count);
        done(&ProvenancePage { task: args.task, events, more }, Batch::new())
    }

    // ---------------------------------------------------------------------------------------------
    // The filler's entry: a push is owed, or the task is gone
    // ---------------------------------------------------------------------------------------------

    fn task_changed(&self, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, told: TrackerChanged) -> Result<Answer, Refusal> {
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
    fn tasks_heard(&self, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, heard: HeardChanges) -> Result<Answer, Refusal> {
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
    fn push_owed(&self, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, work: WorkTry) -> Result<Answer, Refusal> {
        let task: Id = postcard::from_bytes(&work.bytes).map_err(|_| Refusal::new(words::INPUT_UNREADABLE, "the work names no task"))?;
        let (Some((_, link)), Some(task_row)) = (self.link(cx, view, &task)?, view.get(&task_key(&task))) else { return Ok(Answer::default()) };
        // A work enqueued before the create finds the issue made: nothing more could leave (create-only).
        if link.issue.is_some() {
            return Ok(Answer::default());
        }
        let Some(args) = self.push_args(cx, view, core, &task, &task_row, &link) else { return Ok(Answer::default()) };
        let input = ActInput { args: encode(&args), place: Some(cx.place), ..ActInput::default() }.encode();
        match core.call_verb(&verbs::PUSH, &input) {
            InnerCall::Done(_) | InnerCall::DoneNotAtHand(_) => Ok(Answer::default()),
            InnerCall::Held(held) => Ok(Answer::waiting_on(held)),
            InnerCall::Refused(refusal) => Err(refusal),
        }
    }

    // ---------------------------------------------------------------------------------------------
    // The vault's side of a task
    // ---------------------------------------------------------------------------------------------

    /// The frame of a call of `tasks`: the pack's own act names its place (`tasks` answers a task only at its place,
    /// and the pull's apply runs at the link's place); a person's act names none (the Gate refuses it,
    /// `pack.input_frame`), and the inner act is judged at the act's own place.
    fn tasks_input<T: Serialize>(cx: &ActContext, args: &T) -> Vec<u8> {
        ActInput { args: encode(args), place: cx.is_own_act_of(&PACK).then_some(cx.place), ..ActInput::default() }.encode()
    }

    /// The task as `tasks.get` gives it (NAMES[tasks]).
    fn task_seen(&self, cx: &ActContext, core: &dyn CoreCalls, task: &Id) -> Result<TaskSeen, Refusal> {
        match core.call_verb(&Name::new("tasks.get"), &Self::tasks_input(cx, &crate::tasks_forms::TaskRef { task: *task })) {
            InnerCall::Done(bytes) => postcard::from_bytes(&bytes).map_err(|_| Refusal::new(words::ANSWER_UNREADABLE, "tasks.get answered another form")),
            InnerCall::Refused(refusal) => Err(refusal),
            _ => Err(Refusal::new(words::NO_SUCH_TASK, "tasks.get gave no task")),
        }
    }

    /// The five fields of a task as the vault holds them: the line, the brief's objective, no priority (tasks keeps
    /// none), the assignee's id in hex, the state's name.
    fn task_fields(seen: &TaskSeen) -> Fields {
        let description = seen.brief.as_ref().map(|b| b.objective.clone()).filter(|o| !o.is_empty());
        Fields { title: seen.line.clone(), description, priority: None, assignee_ref: seen.assignee.map(|a| a.to_hex()), status: state_name(seen.state).to_owned() }
    }

    // ---------------------------------------------------------------------------------------------
    // Inbound: one issue change through the merge
    // ---------------------------------------------------------------------------------------------

    /// The entry of the pack's own pull (what arrives is data, not proof): no other act reaches it with a change of
    /// its own making. A delivery from outside comes in only through a door whose origin the host proves (G5).
    fn apply(&self, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, change: IssueChange) -> Result<Answer, Refusal> {
        if !cx.is_own_act_of(&PACK) {
            return Err(Refusal::new(words::NOT_OWN_PULL, "linear.apply is the entry of the pack's own pull: a change is pulled, not handed in"));
        }
        if change.event_id.trim().is_empty() {
            return Err(Refusal::new(words::INPUT_UNREADABLE, "a change with a blank event id has no replay identity"));
        }
        let ignored = || Ok(Answer { ends_in: Some(words::IGNORED), ..done(&Applied { task: None, how: ApplyHow::Ignored }, Batch::new())? });
        // The configured team and the linked issue's identity are compared before a merge: a change of another
        // team, or one whose team or identifier differs from the link's, merges nothing.
        if change.issue.team_id != self.mapping(cx)?.team {
            return ignored();
        }
        let Some((task, row, link)) = self.task_of_issue(view, &change.issue.issue_id) else { return ignored() };
        if link.issue.as_ref() != Some(&change.issue) {
            return ignored();
        }
        let digest = merge::event_digest(&change.issue.issue_id, &change.event_id);
        let content = merge::content_digest(&change);
        let recorded = view.get(&event_key(&task, &digest)).and_then(|row| row.read_in_form::<EventRow>().ok());
        if recorded.as_ref().is_some_and(|event| event.content.is_some_and(|c| c != content)) {
            return Err(Refusal::new(words::DELIVERY_REUSED, "this delivery id was recorded with another content"));
        }
        let seen_before = recorded.is_some();
        let seen = match self.task_seen(cx, core, &task) {
            Err(refusal) if refusal.word == words::NO_SUCH_TASK => return ignored(),
            other => other?,
        };
        let fields = Self::task_fields(&seen);
        let revision = link.task_revision;
        let mut inbound = merge::inbound(&link, &task, &fields, revision, &change, seen_before);
        let Some(mut next) = inbound.link.take() else { return done(&Applied { task: Some(task), how: inbound.how }, Batch::new()) };
        // The assignee and the status are applied through the moves of `tasks`; the title and the description in ONE
        // call of `tasks.revise` (its line and its brief's objective). A priority is not applied: `tasks.get` gives
        // none, so the vault's side of it is unknown here. A field `tasks` refuses stays on the link as a clash.
        let mut how = inbound.how;
        let revised = if inbound.wins.contains(&Field::Title) || inbound.wins.contains(&Field::Description) {
            self.apply_revise(cx, core, &task, &inbound.wins, &inbound.merged)?
        } else {
            false
        };
        for field in inbound.wins.clone() {
            let applied = match field {
                Field::AssigneeRef => self.apply_assignee(cx, core, &task, &seen, inbound.merged.assignee_ref.as_deref())?,
                Field::Status => self.apply_status(cx, core, &task, &inbound.merged.status)?,
                Field::Title | Field::Description => revised,
                Field::Priority => false,
            };
            if !applied {
                let clash = FieldClash { field, task_hash: merge::field_hash(fields.value(field).as_deref()), issue_hash: merge::field_hash(change.fields.value(field).as_deref()) };
                next.clashes.push(clash);
                match link.base.get(&field) {
                    Some(hash) => next.base.insert(field, *hash),
                    None => next.base.remove(&field),
                };
                how = ApplyHow::ClashKept;
            }
        }
        let mut batch = self.put_link(cx, view, core, &task, row.place, &next)?;
        let event = EventRow { task, kind: EventKind::Pull, direction: Direction::IssueToTask, digest, how, at: cx.at, content: Some(content) };
        if let Some(more) = self.put_event(cx, view, core, row.place, &event)? {
            batch = batch.and(more);
        }
        let word = match how {
            ApplyHow::Applied => words::APPLIED,
            ApplyHow::Ignored => words::IGNORED,
            ApplyHow::ClashKept => words::CLASH_KEPT,
            ApplyHow::NoopEcho => words::NOOP_ECHO,
        };
        Ok(Answer { ends_in: Some(word), ..done(&Applied { task: Some(task), how }, batch)? })
    }

    /// A title and a description edited in Linear, through `tasks.revise` (by the task's owner: a refusal leaves both
    /// as a clash).
    fn apply_revise(&self, cx: &ActContext, core: &dyn CoreCalls, task: &Id, wins: &std::collections::BTreeSet<Field>, merged: &Fields) -> Result<bool, Refusal> {
        let line = wins.contains(&Field::Title).then(|| merged.title.clone());
        let objective = wins.contains(&Field::Description).then(|| merged.description.clone().unwrap_or_default());
        self.call_tasks(cx, core, "tasks.revise", &crate::tasks_forms::ReviseArgs::of(*task, line, objective))
    }

    /// A new assignee through `tasks.reassign` (or `tasks.assign` for a task no one holds). An assignee Linear names
    /// that the map does not hold is not applied.
    fn apply_assignee(&self, cx: &ActContext, core: &dyn CoreCalls, task: &Id, seen: &TaskSeen, to: Option<&str>) -> Result<bool, Refusal> {
        let Some(to) = to.and_then(id_of_hex) else { return Ok(false) };
        let verb = if seen.assignee.is_some() { "tasks.reassign" } else { "tasks.assign" };
        self.call_tasks(cx, core, verb, &AssignArgs { task: *task, to })
    }

    /// A status that says cancelled through `tasks.cancel`; any other is not applied and stays a clash for a person.
    /// A tracker's status never authors a completion or a result of a task (old `task_verb/linear_store.rs` lines
    /// 219 to 222): an inbound "done" calls no `tasks.finish`.
    fn apply_status(&self, cx: &ActContext, core: &dyn CoreCalls, task: &Id, status: &str) -> Result<bool, Refusal> {
        match status {
            "cancelled" => self.call_tasks(cx, core, "tasks.cancel", &NoteArgs { task: *task, text: String::new() }),
            _ => Ok(false),
        }
    }

    /// One call of a verb of `tasks`: done is applied; a refusal leaves the field as a clash; a held act waits.
    fn call_tasks<T: Serialize>(&self, cx: &ActContext, core: &dyn CoreCalls, verb: &'static str, args: &T) -> Result<bool, Refusal> {
        match core.call_verb(&Name::new(verb), &Self::tasks_input(cx, args)) {
            InnerCall::Done(_) | InnerCall::DoneNotAtHand(_) => Ok(true),
            InnerCall::Held(_) => Ok(false),
            InnerCall::Refused(_) => Ok(false),
        }
    }

    // ---------------------------------------------------------------------------------------------
    // Outbound: the push and its outcome
    // ---------------------------------------------------------------------------------------------

    fn login(&self, view: &dyn View) -> Result<Id, Refusal> {
        let row = view.get(&RowKey::new(kinds::ACCOUNT, ACCOUNT_KEY)).ok_or_else(|| Refusal::new(words::NOT_CONNECTED, "no login is connected: linear.connect"))?;
        Ok(row.read_in_form::<AccountRow>().map_err(|_| unreadable_row(&RowKey::new(kinds::ACCOUNT, ACCOUNT_KEY)))?.login)
    }

    fn with_login(&self, view: &dyn View, mut frame: core_pack_api::RequestFrame) -> Result<core_pack_api::RequestFrame, Refusal> {
        let login = self.login(view)?;
        frame.login = Some(core_pack_api::LoginUse { login, account: crate::account_id(), destination: core_pack_api::decls::secret::Destination { host: wire::HOST.into(), subdomains: false } });
        Ok(frame)
    }

    /// A push runs after the Owner's yes: what was approved is what is sent. Every value the input names is
    /// compared with the live one and a difference refuses with a word of its own; the fill is bound to the task's
    /// row at the approved version and to the one account.
    fn push(&self, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, args: PushArgs) -> Result<Answer, Refusal> {
        let not_mirrored = || done(&Pushed { task: args.task, how: PushHow::NotMirrored }, Batch::new());
        let mapping = self.mapping(cx)?;
        if mapping.team.is_empty() {
            return not_mirrored();
        }
        let Some((row, link)) = self.link(cx, view, &args.task)? else { return not_mirrored() };
        if link.mapping_revision != args.link_generation {
            return Err(Refusal::new(words::LINK_REBOUND, "the link was bound, unbound or rebound since the push was asked"));
        }
        if link.opted_out {
            return not_mirrored();
        }
        // A push whose outcome has not come yet: nothing more leaves until it settles (a second create would make a
        // second issue). A change told meanwhile stays owed.
        if link.pushed_in.is_some() {
            return done(&Pushed { task: args.task, how: PushHow::Unchanged }, Batch::new());
        }
        let task_row = self.shown_task(cx, view, &args.task)?;
        if task_row.version() != args.task_version {
            return Err(Refusal::new(words::TASK_EDITED, "the task was edited since the push was asked: ask again"));
        }
        if mapping.digest() != args.mapping {
            return Err(Refusal::new(words::ACCOUNT_CHANGED, format!("{} or a map changed since the push was asked", keys::TEAM)));
        }
        if self.login(view)? != args.login {
            return Err(Refusal::new(words::ACCOUNT_CHANGED, "another login was connected since the push was asked"));
        }
        let seen = self.task_seen(cx, core, &args.task)?;
        let fields = Self::task_fields(&seen);
        // An assign, a reassign or a cancel writes a fact row and leaves the task row's version (and the envelope
        // bound to it) as it was: the fields as sent are compared with the fields as the asker read them.
        if fields.hashes() != args.fields {
            return Err(Refusal::new(words::TASK_EDITED, "the task was assigned, cancelled or edited since the push was asked: ask again"));
        }
        let revision = link.task_revision.saturating_add(u64::from(link.owed));
        let Some(operation) = merge::sendable(merge::plan_push(&link, &args.task, &fields, revision))? else {
            return done(&Pushed { task: args.task, how: PushHow::Unchanged }, Batch::new());
        };
        // The issue id is the link's create operation's, never the call's. An unknown outcome is not looked up: the
        // port declares no look-up (need LOOKUP-BODY), so it stays unknown and the Owner is asked.
        let frame = self.with_login(view, mapping.create(&fields, &wire::issue_id_of(&operation)))?;
        // The fill is bound to the task's row as this act read it: an erase or an edit of the task between the ask
        // and the send stops it (a second ask), so the request never leaves with words changed since the ask.
        let bound = core_pack_api::BoundEnvelope::of_row(task_key(&args.task), args.task_version, crate::account_id());
        core.call_port(&PortCall::new(ports::API, ports::MUTATE), &frame.encode(), Some(&bound)).journalled()?;
        // The link records the operation now and is settled by the outcome on Linear's answer only.
        let pushed_under = Some(PushedUnder { team: mapping.team.clone(), mapping: args.mapping });
        let pending = LinkRow { last_operation: Some(operation), last_direction: Some(Direction::TaskToIssue), task_revision: revision, owed: false, pushed_in: Some(cx.act), pushed_under, ..link };
        let pushed = Draft::in_form(pushed_key(&cx.act), kinds::PUSHED, row.place, &PushedRow { task: args.task }).map_err(|_| unreadable_row(&pushed_key(&cx.act)))?;
        let pushed = core.memory().put_table_row(view, self.kind(&kinds::PUSHED), &Self::writer(cx), pushed, &[task_key(&args.task)])?;
        let batch = self.put_link(cx, view, core, &args.task, row.place, &pending)?.and(pushed);
        Ok(Answer { ends_in: Some(words::PUSHED), ..done(&Pushed { task: args.task, how: PushHow::Journalled }, batch)? })
    }

    /// The outcome of a push: "sent" only on the issue Linear's answer names; a failure leaves the push owed; an
    /// unknown outcome changes nothing here (the Gate looks it up; it never sends again blindly).
    fn push_outcome(&self, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, told: OutcomeTold) -> Result<Answer, Refusal> {
        // The link the push recorded its act on, by the act's key (no scan of every link).
        let found = view.get(&pushed_key(&told.act)).and_then(|row| row.read_in_form::<PushedRow>().ok()).and_then(|pushed| {
            let row = view.get(&link_key(&pushed.task))?;
            let link: LinkRow = row.read_in_form().ok()?;
            (link.pushed_in == Some(told.act)).then_some((pushed.task, row, link))
        });
        let Some((task, row, link)) = found else { return done(&(), Batch::new()) };
        let answer = match told.outcome {
            OutsideOutcome::Sent { answer } => answer,
            // It did not happen: the push is owed again and a later push may send it.
            OutsideOutcome::Failed { .. } => {
                let owed = LinkRow { owed: true, pushed_in: None, last_operation: None, ..link };
                return done(&(), self.put_link(cx, view, core, &task, row.place, &owed)?);
            }
            // Nobody could confirm it: the Gate looks it up; nothing changes here and nothing is sent again.
            OutsideOutcome::NotConfirmed => return done(&(), Batch::new()),
        };
        let body = wire::read_answer(&wire::far_answer(&answer)?)?;
        // The answer is read with the mapping the push was sent under: the live one when it is still that one; a
        // mapping edited meanwhile reads the team sent and names no state or assignee (they stay unmapped).
        let live = self.mapping(cx).ok();
        let mapping = match (&link.pushed_under, live) {
            (Some(under), Some(live)) if live.digest() == under.mapping => live,
            (Some(under), _) => Mapping { team: under.team.clone(), ..Mapping::default() },
            (None, live) => live.ok_or_else(|| Refusal::new(words::INPUT_UNREADABLE, "the mapping in force does not read"))?,
        };
        let (issued, unmapped) = mapping.read_mutation(&body, "issueCreate").map_err(|_| Refusal::new(words::SENT_NOT_PROVED, "Linear's answer names no issue"))?;
        // The push sent a create of this link's operation: the answer must name the issue id it asked for.
        let operation = link.last_operation.unwrap_or_else(|| merge::create_operation(&task, &link));
        if link.issue.is_some() || issued.issue.issue_id != wire::issue_id_of(&operation) {
            return Err(Refusal::new(words::SENT_NOT_PROVED, "Linear's answer names another issue than the create asked for"));
        }
        let mut next = merge::settled_push(&link, &issued, operation, link.task_revision);
        // A field Linear holds that the mapping does not name is no vault value: no hash of it, kept apart.
        for field in &unmapped {
            next.base.remove(field);
            next.remote.remove(field);
        }
        next.unmapped = unmapped;
        next.pushed_under = None;
        let claim = self.claim_issue(cx, view, core, &issued.issue.issue_id, &task, row.place)?;
        let mut batch = self.put_link(cx, view, core, &task, row.place, &next)?.and(claim);
        // Our own write's event: a pull that reads it back finds its digest and does nothing.
        let digest = merge::event_digest(&issued.issue.issue_id, &issued.event_id);
        let event = EventRow { task, kind: EventKind::Push, direction: Direction::TaskToIssue, digest, how: ApplyHow::Applied, at: cx.at, content: Some(merge::content_digest(&issued)) };
        if let Some(more) = self.put_event(cx, view, core, row.place, &event)? {
            batch = batch.and(more);
        }
        done(&(), batch)
    }

    // ---------------------------------------------------------------------------------------------
    // The pull job
    // ---------------------------------------------------------------------------------------------

    fn pull(&self, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let mut pulled = Pulled::default();
        let mapping = self.mapping(cx)?;
        if mapping.team.is_empty() {
            return done(&pulled, Batch::new());
        }
        let key = RowKey::new(kinds::CURSOR, CURSOR_KEY);
        let stored: CursorRow = view.get(&key).and_then(|row| row.read_in_form().ok()).unwrap_or_default();
        // A cursor and a checkpoint of another team are not carried over: the pull starts again (the key changed).
        let stored = if stored.team == mapping.team { stored } else { CursorRow { team: mapping.team.clone(), ..CursorRow::default() } };
        let before = stored.cursor.clone();
        let since_ms = stored.since.as_ref().map_or(0, |since| since.updated_at_ms);
        let last = self.int(cx, &keys::PAGE_SIZE).clamp(1, crate::defaults::PAGE_SIZE_MOST) as u32;
        let frame = self.with_login(view, wire::page(&mapping.team, since_ms, before.as_deref(), last))?;
        let answer = wire::far_answer(&core.call_port(&PortCall::new(ports::API, ports::QUERY), &frame.encode(), None).answered()?)?;
        let body = match wire::read_answer(&answer) {
            // A full rate window leaves the page to a later pass and moves nothing.
            Err(refusal) if refusal.word == words::RATE_LIMITED => return done(&pulled, Batch::new()),
            other => other?,
        };
        let (changes, next) = mapping.read_page(&body, last, before.as_deref())?;
        let after = stored.after_page(&changes, next);
        for change in changes.into_iter().filter(|change| !stored.read_already(change)) {
            // The change's link, by the issue's key; the apply is called AT the place of the link (the guide's page
            // 15 of the core: a job at the vault's level names the place of a row its view gave it), so it reads
            // and writes there and `tasks` answers there. A change no link names is ignored with no call.
            let Some((_, row, _)) = self.task_of_issue(view, &change.issue.issue_id) else {
                pulled.ignored += 1;
                continue;
            };
            let input = ActInput { place: Some(row.place), args: encode(&change), ..ActInput::default() }.encode();
            let how = match core.call_verb(&verbs::APPLY, &input) {
                InnerCall::Done(bytes) => postcard::from_bytes::<Applied>(&bytes).map_err(|_| Refusal::new(words::ANSWER_UNREADABLE, "linear.apply answered another form"))?.how,
                InnerCall::Held(held) => return Ok(Answer::waiting_on(held)),
                InnerCall::DoneNotAtHand(_) => ApplyHow::NoopEcho,
                InnerCall::Refused(refusal) => return Err(refusal),
            };
            match how {
                ApplyHow::Applied => pulled.applied += 1,
                ApplyHow::Ignored => pulled.ignored += 1,
                ApplyHow::ClashKept => pulled.clashes += 1,
                ApplyHow::NoopEcho => pulled.echoes += 1,
            }
        }
        let cursor = Draft::in_form(key.clone(), kinds::CURSOR, cx.place, &after).map_err(|_| unreadable_row(&key))?;
        done(&pulled, Batch::new().put(cursor))
    }
}

/// The name of a task's state as the key `linear.status_map` names it.
pub fn state_name(state: TaskState) -> &'static str {
    match state {
        TaskState::Open => "open",
        TaskState::Assigned => "assigned",
        TaskState::Taken => "taken",
        TaskState::Blocked => "blocked",
        TaskState::Unconfirmed => "unconfirmed",
        TaskState::Done => "done",
        TaskState::Failed => "failed",
        TaskState::Cancelled => "cancelled",
        TaskState::Forked => "forked",
        TaskState::Asked => "asked",
        TaskState::Settled => "settled",
        TaskState::Withdrawn => "withdrawn",
    }
}

fn id_of_hex(hex: &str) -> Option<Id> {
    Id::from_stored(&core_pack_api::base::hex::decode_vec(hex)?)
}

fn no_such_entry(name: &Name) -> Refusal {
    Refusal::new(words::NO_SUCH_ENTRY, format!("the linear pack has no entry {name}"))
}

impl CompiledBody for LinearBody {
    fn pin(&self) -> Pin {
        self.pin.clone()
    }

    fn call(&self, name: &Name, cx: &ActContext, view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        if name == &verbs::CONNECT {
            self.connect(cx, self.args(name, cx, input)?)
        } else if name == &verbs::BIND {
            self.bind(cx, view, core, self.args(name, cx, input)?)
        } else if name == &verbs::UNBIND {
            self.unbind(cx, view, core, self.args(name, cx, input)?)
        } else if name == &verbs::MAPPING {
            self.read_mapping(cx, view, core, self.args(name, cx, input)?)
        } else if name == &verbs::MAPPING_EDIT {
            self.edit_mapping(cx, view, core, self.args(name, cx, input)?)
        } else if name == &verbs::PROVENANCE {
            self.provenance(cx, view, self.args(name, cx, input)?)
        } else if name == &verbs::TASK_CHANGED {
            self.task_changed(cx, view, core, self.args(name, cx, input)?)
        } else if name == &verbs::APPLY {
            self.apply(cx, view, core, self.args(name, cx, input)?)
        } else if name == &verbs::PUSH {
            self.push(cx, view, core, self.args(name, cx, input)?)
        } else if name == &verbs::PUSH_OWED {
            self.push_owed(cx, view, core, WorkTry::read(input)?)
        } else if name == &verbs::TASKS_HEARD {
            self.tasks_heard(cx, view, core, HeardChanges::read(input)?)
        } else if name == &verbs::PUSH_OUTCOME {
            self.push_outcome(cx, view, core, self.args(name, cx, input)?)
        } else if name == &JOB_PULL {
            self.pull(cx, view, core)
        } else {
            Err(no_such_entry(name))
        }
    }

    fn hook(&self, hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Err(no_such_entry(hook))
    }
}
