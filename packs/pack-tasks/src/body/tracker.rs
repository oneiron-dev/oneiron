//! The entry that hears the pack's own kinds. It wakes the reviewer a report put a result to (`review.rs`), and it
//! tells the tracker's filler of each changed task: the port `tasks.tracker`, filled by the ONE pack the risky key
//! `tasks.tracker.filler` names. With no filler named nothing is told: tasks live in the vault only.

use super::rows::{task_of_key, task_of_part_key};
use super::{Act, Reading, done, refuse};
use crate::forms::{TrackerChanged, TrackerHow};
use crate::{PACK, jobs, kinds, ports, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::store::Batch;
use core_pack_api::{Answer, HeardChange, HeardChanges, HeardHow, PortAnswer, PortCall};
use std::collections::BTreeMap;

impl Act<'_> {
    pub fn tracker_tell(&self, input: &[u8]) -> Result<Answer, Refusal> {
        if !self.cx.is_own_act_of(&PACK) {
            return Err(refuse(words::NO_SUCH_ENTRY, format!("{} is run by the pack's own hearing job alone", jobs::TRACKER_TELL)));
        }
        let heard = HeardChanges::read(input)?;
        let timed = ready!(self.ask_reviewers(&heard.changes));
        let mut answer = done(&ready!(self.tell_the_tracker(&heard.changes)), Batch::new())?;
        for (line, at) in timed {
            answer = answer.arming(jobs::WATCH, line.key.clone(), at);
            answer.batch = std::mem::take(&mut answer.batch).put(line);
        }
        Ok(answer)
    }

    /// How many tasks the filler was told of. With no filler there is nobody to tell.
    fn tell_the_tracker(&self, heard: &[HeardChange]) -> Reading<u32> {
        let Some(filler) = self.tracker_filler() else { return Ok(0) };
        // The tasks the stretch is about, each once: the task of a fact or a result is the first id of its key. A
        // report is heard for the reviewers alone.
        let mut tasks: BTreeMap<Id, bool> = BTreeMap::new();
        for change in heard.iter().filter(|change| change.kind != kinds::REPORT) {
            let task = if change.kind == kinds::TASK { task_of_key(&change.key) } else { task_of_part_key(&change.key.key) };
            let Some(task) = task else { continue };
            let gone = change.kind == kinds::TASK && matches!(change.how, HeardHow::Archived | HeardHow::Erased);
            *tasks.entry(task).or_default() |= gone;
        }
        let mut told = 0u32;
        for (task, gone) in tasks {
            // A task that is gone, or that this act's view does not give, is told as gone: no word of it leaves.
            let loaded = if gone { None } else { self.try_load(task)? };
            let place = loaded.as_ref().map(|task| task.place);
            let seen = loaded
                .as_ref()
                .map(|task| self.seen(task, true, &BTreeMap::new()))
                .transpose()?;
            // The edit number the tracker names in its revise (`ReviseArgs::expected`): it learns it here.
            let edits = loaded.as_ref().map_or(0, |task| task.meta.edits);
            let request = TrackerChanged { task, how: if seen.is_some() { TrackerHow::Changed } else { TrackerHow::Gone }, seen, place, edits };
            // The fill is judged AT the task's place, read from the task's row this act's view gave (TASKS-FILL-AT):
            // the filler's entry reads and writes its own rows there. A task told as gone names no place: its fill
            // runs at the vault's level, where this job runs.
            let to = PortCall::new(ports::TRACKER, ports::TRACKER_CHANGED).filled_by(filler.clone());
            let to = match place {
                Some(place) => to.at(place),
                None => to,
            };
            // A filler that is held, switched off or refuses stops nothing here: the stretch is acknowledged, and
            // the filler reads the task again when it next changes. Refusing would have the whole stretch told again.
            if let PortAnswer::Answered(_) | PortAnswer::DoneNotAtHand(_) = self.core.call_port(&to, &postcard::to_allocvec(&request).expect("the port's request encodes: plain data"), None) {
                told += 1;
            }
        }
        Ok(told)
    }
}
