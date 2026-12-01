//! The reads: get, list, made_from. Each gives only what the call's view gives, cut to the call's place.

use super::{AgentDefinitionsBody, StateRow, encoded, no_such_definition, stored, version_id};
use crate::forms::{DefinitionListed, DefinitionSeen, GetArgs, ListArgs, MadeFromArgs, MadeSeen, VersionRef};
use crate::kinds;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::memory::MemoryCalls;
use core_pack_api::rows::store::View;
use core_pack_api::{ActContext, Answer};

impl AgentDefinitionsBody {
    pub(super) fn get(&self, cx: &ActContext, view: &dyn View, _memory: &dyn MemoryCalls, args: GetArgs) -> Result<Answer, Refusal> {
        let (state, _) = self.state_of(view, cx, &args.definition)?;
        let version = args.version.unwrap_or(state.newest);
        if version == 0 || version > state.newest {
            return Err(no_such_definition(&args.definition));
        }
        let made = VersionRef { definition: args.definition, version };
        let form = self.form_of(view, cx, &made)?;
        let seen = DefinitionSeen {
            made,
            version_id: version_id(&made).0,
            newest: state.newest,
            on: state.on,
            retired: state.retired,
            forked_from: state.forked_from,
            place: cx.place,
            saved_at: form.saved_at,
            saved_by: form.saved_by,
            fields: form.fields,
        };
        Ok(Answer { output: encoded(&seen), ..Answer::default() })
    }

    pub(super) fn list(&self, cx: &ActContext, view: &dyn View, memory: &dyn MemoryCalls, args: ListArgs) -> Result<Answer, Refusal> {
        let words = args.words.as_deref().map(str::to_lowercase);
        let mut listed = Vec::new();
        for state in self.states_at(view, cx, memory) {
            if state.retired && !args.with_retired {
                continue;
            }
            let newest = VersionRef { definition: state.definition, version: state.newest };
            // A newest version the reader is not shown (or one erased) is not listed.
            let Ok(form) = self.form_of(view, cx, &newest) else { continue };
            if words.as_ref().is_some_and(|w| !form.fields.name.to_lowercase().contains(w.as_str())) {
                continue;
            }
            listed.push(DefinitionListed { newest, name: form.fields.name, on: state.on, retired: state.retired });
        }
        Ok(Answer { output: encoded(&listed), ..Answer::default() })
    }

    pub(super) fn made_from(&self, cx: &ActContext, view: &dyn View, memory: &dyn MemoryCalls, args: MadeFromArgs) -> Result<Answer, Refusal> {
        self.state_of(view, cx, &args.definition)?;
        let made = self.made_rows(view, cx, memory, &args.definition);
        Ok(Answer { output: encoded(&made), ..Answer::default() })
    }

    /// The ids of the residents and runs made from a definition, as the call may see them.
    pub(super) fn made_ids(&self, view: &dyn View, cx: &ActContext, memory: &dyn MemoryCalls, definition: &Id) -> Vec<Id> {
        self.made_rows(view, cx, memory, definition).into_iter().map(|m| m.made).collect()
    }

    fn made_rows(&self, view: &dyn View, cx: &ActContext, _memory: &dyn MemoryCalls, definition: &Id) -> Vec<MadeSeen> {
        own_rows::<MadeSeen>(view, cx, &kinds::TABLE_MADE).filter(|m| &m.from.definition == definition).collect()
    }

    fn states_at(&self, view: &dyn View, cx: &ActContext, _memory: &dyn MemoryCalls) -> Vec<StateRow> {
        own_rows::<StateRow>(view, cx, &kinds::TABLE_STATE).collect()
    }
}

/// The rows of a table of the pack's own (no reader rule: the view gives them to this body whole), cut to the call's
/// place. A row that does not read as its form is left out.
fn own_rows<'a, T: serde::Serialize + serde::de::DeserializeOwned + 'a>(view: &'a dyn View, cx: &'a ActContext, table: &Name) -> impl Iterator<Item = T> + 'a {
    view.scan(table, b"").into_iter().filter(|(_, row)| row.place.is_inside(&cx.place)).filter_map(|(_, row)| stored::<T>(&row).ok())
}
