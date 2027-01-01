//! `resolve.bind_name`: a name alone, with no mention a tagger marked, bound to one entity. The rungs are those of a
//! mention (`decide_name`); what differs is that nobody can be asked here, so anything short of one sure entity is
//! `Unresolved`. Nothing is written: no provisional row is made, and no entity.

use super::lookup::{ByName, Named, keyed};
use super::{ResolveBody, done, entity_key};
use crate::forms::{BindName, BindNameArgs, BindNameOutput};
use crate::rungs::{self, PEOPLE_PERSON_KIND, PERSON_LABEL};
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::memory::EntityId;
use core_pack_api::rows::store::{Batch, View};
use core_pack_api::{ActContext, Answer, CoreCalls};
use std::collections::BTreeSet;

/// The kinds the one word `person` asks for. The entity a "someone new" answer put (`resolve.someone`) is of the kind
/// its name was asked under and is found through its provisional row alone, so `decide_name` brings it with either.
const PERSON_KINDS: [&str; 2] = [PEOPLE_PERSON_KIND, "memory.contact"];

impl ResolveBody {
    pub(super) fn bind_name(&self, cx: &ActContext, view: &dyn View, asked: BindNameArgs, core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let bind = self.one_entity(cx, view, &asked, core).map_or(BindName::Unresolved, BindName::Known);
        done(&BindNameOutput { bind }, Batch::new())
    }

    fn one_entity(&self, cx: &ActContext, view: &dyn View, asked: &BindNameArgs, core: &dyn CoreCalls) -> Option<EntityId> {
        let memory = core.memory();
        let (name, kind) = (asked.name.trim(), asked.kind.trim());
        // A word of role is somebody's, and a name alone does not say whose.
        if name.is_empty() || self.role_words.role_word(name).is_some() {
            return None;
        }
        // The name is the caller's to ask only where it stands on its sources, as they stand now.
        let read_in = &asked.witnesses.first()?.key;
        let stands = |at: &crate::forms::SourceAt| {
            memory.read_row(view, &at.key).is_some_and(|row| row.place == cx.place && row.version() == at.version)
        };
        if !asked.witnesses.iter().all(stands) {
            return None;
        }
        let person = kind.eq_ignore_ascii_case(PERSON_LABEL);
        let kinds = if person { PERSON_KINDS.to_vec() } else { vec![kind] };
        let label = if person || PERSON_KINDS.contains(&kind) { PERSON_LABEL } else { "" };
        let by_name = ByName::with_page_size(self.lookup_page_size);
        let mut found = BTreeSet::new();
        for kind in kinds {
            let named = Named { name, kind, label };
            let (binding, ..) = self.decide_name(view, core, cx.place, read_in, named, None, &by_name, None);
            found.extend(rungs::entities(&binding));
            // A saved hint narrows a mention's candidates to one. A bare name is no mention somebody answered for:
            // everybody the key finds still counts.
            found.extend(keyed(view, core, read_in, named, &by_name));
        }
        // Each at the call's own place, and shown to this act: a namesake elsewhere is neither an answer nor a doubt.
        found.retain(|entity| memory.read_row(view, &entity_key(entity)).is_some_and(|row| row.place == cx.place));
        match found.len() {
            1 => found.pop_first(),
            _ => None,
        }
    }
}
