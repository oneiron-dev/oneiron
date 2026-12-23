//! The single cross-pack Setting used by dispatch. Never hand dispatch the
//! Tasks map, or use the whole snapshot to decide whether a prompt is a task.

use super::{Judged, NarrowedView, ReadState, parent_chain_of};
use core_base::fingerprint::Id;
use core_base::register::{Name, Refusal};
use core_decls::grant::HolderKind;
use core_pack::Here;
use core_rows::memory::TABLE_ENTITY;
use core_rows::scope::Place;
use core_rows::store::{RowKey, View};
use core_setting::{KEY_FORK_TEMPLATE, ReadAt, SlotStanding, Value, row_place};

const TASKS: Name = Name::new("tasks");
const TASK: Name = Name::new("tasks.task");
const DISPATCH: Name = Name::new("dispatch");
const SPAWN: Name = Name::new("dispatch.spawn");
/// The first byte of the unnamed route, and of the same with a change of the
/// view the child is given behind it.
const UNNAMED: u8 = 2;
const UNNAMED_IN_CONTEXT: u8 = 4;

/// Only the unnamed route without an explicit template or inline patch uses
/// standing selection. Inspect the option tags before decoding the remainder;
/// no patch or definition bytes need interpreting here. A change of the view
/// picks no template, and is left unread.
fn request(bytes: &[u8]) -> Option<(&str, RowKey)> {
    let (tag, body) = bytes.split_first()?;
    if ![UNNAMED, UNNAMED_IN_CONTEXT].contains(tag) {
        return None;
    }
    let ((kind, None, None), rest) =
        postcard::take_from_bytes::<(&str, Option<&str>, Option<()>)>(body).ok()?
    else {
        return None;
    };
    type Tail = (Name, RowKey, Option<(Vec<Name>, Vec<Place>)>, Option<Id>);
    let ((_, prompt, _, _), of_the_view) = postcard::take_from_bytes::<Tail>(rest).ok()?;
    (of_the_view.is_empty() == (*tag == UNNAMED)).then_some((kind, prompt))
}

impl Judged {
    /// Legacy and definition-anchored calls keep the ordinary owner-only settings.
    pub fn asks_fork_choice(&self) -> bool {
        let unnamed = [UNNAMED, UNNAMED_IN_CONTEXT].map(Some);
        self.owner == DISPATCH
            && self.verb.name == SPAWN
            && unnamed.contains(&self.input.args.first().copied())
    }

    /// Apply the same extra sight (if any) as the body before looking up its prompt.
    pub fn project_fork_choice(
        &mut self,
        read: &ReadState,
        narrow: impl FnOnce(NarrowedView) -> NarrowedView,
    ) -> Result<(), Refusal> {
        if !self.asks_fork_choice() {
            return Ok(());
        }
        let keys = &read.tables.keys;
        self.settings.remove(&KEY_FORK_TEMPLATE);
        if !read.verbs.runs_here(&DISPATCH)
            || !matches!(
                read.verbs.here_of(&TASKS),
                Some(Here::Active | Here::PassedOn)
            )
            || keys.owner_of(&KEY_FORK_TEMPLATE) != Some(&TASKS)
        {
            return Ok(());
        }
        let Some((kind, prompt)) = request(&self.input.args) else {
            return Ok(());
        };
        let row = if prompt.table == TABLE_ENTITY {
            let held = narrow(self.view(read)).get(&prompt);
            row_place(&TASK, &prompt, held.as_ref(), None)
        } else {
            None
        };
        let chain = match &row {
            Some(task) => parent_chain_of(read, task.place())?,
            None => self.power.chain.clone(),
        };
        let actor = self.actor.holder();
        let at = ReadAt {
            chain,
            person: (actor.kind == HolderKind::Person).then_some(actor.id),
            row,
            ..ReadAt::vault()
        };
        let choice = at.member_in_force(&read.snapshot, keys, &KEY_FORK_TEMPLATE, kind)?;
        let value = match (choice.standing, choice.value) {
            (SlotStanding::Conflict | SlotStanding::Unreadable, _) => Value::Text(String::new()),
            (_, Value::Absent) => return Ok(()),
            (_, name @ Value::Text(_)) => name,
            // Lost default or other strictest map: explicit own, never the dial.
            _ => Value::Text(String::new()),
        };
        let one = Value::Map([(kind.to_owned(), value)].into());
        self.settings.insert(KEY_FORK_TEMPLATE, one);
        Ok(())
    }
}
