//! The reads: get, list, made_from, and the read of one version. Each gives only what the call's view gives, cut to
//! the call's place.

use super::{
    AgentDefinitionsBody, FormRow, StateRow, encoded, entity_fields, form_key, no_such_definition,
    own_row, state_key, stored, version_id, version_key,
};
use crate::declaration::DEFAULT_SEAT;
use crate::forms::{
    Definition, DefinitionListed, DefinitionSeen, GetArgs, ListArgs, MadeFromArgs, MadeSeen,
    SeatOf, SeatOfArgs, VersionRef,
};
use crate::{keys, kinds, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Refusal;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::memory::{MemoryCalls, read_entity};
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::View;
use core_pack_api::{ActContext, Answer};

impl AgentDefinitionsBody {
    pub(super) fn get(
        &self,
        cx: &ActContext,
        view: &dyn View,
        memory: &dyn MemoryCalls,
        args: GetArgs,
    ) -> Result<Answer, Refusal> {
        let (state, place) = self.state_seen(view, cx, &args.definition)?;
        let made = match args.version {
            Some(version) if (1..=state.newest).contains(&version) => VersionRef {
                definition: args.definition,
                version,
            },
            Some(_) => return Err(no_such_definition(&args.definition)),
            None => self
                .newest_shown(view, cx, &state)
                .ok_or_else(|| no_such_definition(&args.definition))?,
        };
        // The seat as saved (none when the version names none), so a get, edit, save round trip pins no default; the
        // seat resolved with `agentdef.default_seat` is `agentdef.seat_of`'s answer alone.
        let (fields, form) = self.version_of(view, cx, memory, &made)?;
        let seen = DefinitionSeen {
            made,
            version_id: version_id(&made).0,
            newest: state.newest,
            on: state.on,
            retired: state.retired,
            forked_from: state.forked_from,
            place,
            saved_at: form.saved_at,
            saved_by: form.saved_by,
            fields,
        };
        Ok(Answer {
            output: encoded(&seen),
            ..Answer::default()
        })
    }

    pub(super) fn list(
        &self,
        cx: &ActContext,
        view: &dyn View,
        args: ListArgs,
    ) -> Result<Answer, Refusal> {
        let words = args.words.as_deref().map(str::to_lowercase);
        let mut listed = Vec::new();
        for state in own_rows::<StateRow>(view, cx, &kinds::STATE, b"") {
            if state.retired && !args.with_retired {
                continue;
            }
            // The newest version the reader is shown; a definition whose every version is erased is not listed.
            let Some(newest) = self.newest_shown(view, cx, &state) else {
                continue;
            };
            let Some((_, entity)) = read_entity(view, &version_id(&newest)) else {
                continue;
            };
            if words
                .as_ref()
                .is_some_and(|w| !entity.label.to_lowercase().contains(w.as_str()))
            {
                continue;
            }
            listed.push(DefinitionListed {
                newest,
                name: entity.label,
                on: state.on,
                retired: state.retired,
            });
        }
        Ok(Answer {
            output: encoded(&listed),
            ..Answer::default()
        })
    }

    pub(super) fn made_from(
        &self,
        cx: &ActContext,
        view: &dyn View,
        args: MadeFromArgs,
    ) -> Result<Answer, Refusal> {
        self.state_seen(view, cx, &args.definition)?;
        let made = own_rows::<MadeSeen>(view, cx, &kinds::MADE, &args.definition.to_stored())
            .collect::<Vec<_>>();
        Ok(Answer {
            output: encoded(&made),
            ..Answer::default()
        })
    }

    /// Which definition, version, state and seat an agent runs from: read from the `made` row that names it at the
    /// call's place. No verb writes a `made` row yet (the admit: G6-15; a spawn is `agent-dispatch`'s), so today it
    /// answers `agentdef.no_such_agent`. The rows are keyed by the definition first: a look-up by the agent reads the
    /// table at the place until the writer of `made` rows adds a key by the agent.
    pub(super) fn seat_of(
        &self,
        cx: &ActContext,
        view: &dyn View,
        args: SeatOfArgs,
    ) -> Result<Answer, Refusal> {
        let made = own_rows::<MadeSeen>(view, cx, &kinds::MADE, b"")
            .find(|m| m.made == args.agent)
            .ok_or_else(|| {
                Refusal::new(
                    words::NO_SUCH_AGENT,
                    format!(
                        "no definition at the call's place names the agent {} as made from it",
                        args.agent.short()
                    ),
                )
            })?;
        let (state, _) = self.state_seen(view, cx, &made.from.definition)?;
        let missing = || no_such_definition(&made.from.definition);
        own_row(view, &cx.place, &version_key(&made.from)).ok_or_else(missing)?;
        let form: FormRow =
            stored(&own_row(view, &cx.place, &form_key(&made.from)).ok_or_else(missing)?)?;
        let out = SeatOf {
            definition: made.from.definition,
            version: made.from.version,
            on: state.on,
            retired: state.retired,
            seat: seat_in_force(cx, form.references.seat),
        };
        Ok(Answer {
            output: encoded(&out),
            ..Answer::default()
        })
    }

    /// The ids of the residents and runs made from a definition, as the call may see them: the `made` rows under
    /// the definition's id.
    pub(super) fn made_ids(&self, view: &dyn View, cx: &ActContext, definition: &Id) -> Vec<Id> {
        own_rows::<MadeSeen>(view, cx, &kinds::MADE, &definition.to_stored())
            .map(|m| m.made)
            .collect()
    }

    /// The state row of a definition the call may read, and the definition's own place.
    fn state_seen(
        &self,
        view: &dyn View,
        cx: &ActContext,
        definition: &Id,
    ) -> Result<(StateRow, Place), Refusal> {
        let row = own_row(view, &cx.place, &state_key(definition))
            .ok_or_else(|| no_such_definition(definition))?;
        Ok((stored(&row)?, row.place))
    }

    /// The newest version of a definition the view shows (an erase takes a version; the state row keeps its count).
    pub(super) fn newest_shown(
        &self,
        view: &dyn View,
        cx: &ActContext,
        state: &StateRow,
    ) -> Option<VersionRef> {
        (1..=state.newest)
            .rev()
            .map(|version| VersionRef {
                definition: state.definition,
                version,
            })
            .find(|made| own_row(view, &cx.place, &version_key(made)).is_some())
    }

    /// One version, whole, given only when the view gives the version's entity itself: its label, fields and
    /// document (Memory's `read_document`, the only copy of the instructions), and its form row of references,
    /// which the version's own sight decides (ADEF-NEW-4).
    pub(super) fn version_of(
        &self,
        view: &dyn View,
        cx: &ActContext,
        memory: &dyn MemoryCalls,
        made: &VersionRef,
    ) -> Result<(Definition, FormRow), Refusal> {
        let missing = || no_such_definition(&made.definition);
        let id = version_id(made);
        let (_, entity) = read_entity(view, &id)
            .filter(|(row, _)| row.place.is_inside(&cx.place))
            .ok_or_else(missing)?;
        let form: FormRow =
            stored(&own_row(view, &cx.place, &form_key(made)).ok_or_else(missing)?)?;
        let instructions = memory.read_document(view, id).ok_or_else(missing)?;
        let field = |name: &str| entity.fields.get(name).cloned();
        let r = form.references.clone();
        let fields = Definition {
            name: entity.label,
            description: field(entity_fields::DESCRIPTION).unwrap_or_default(),
            instructions,
            skills: r.skills,
            connectors: r.connectors,
            models: r.models,
            voice: field(entity_fields::VOICE),
            persona_hole: field(entity_fields::PERSONA_HOLE),
            seat: r.seat,
            bound: r.bound,
            dials: r.dials,
        };
        Ok((fields, form))
    }
}

/// The seat a definition runs on: its own, or the default seat in force at the call when it names none.
fn seat_in_force(
    cx: &ActContext,
    seat: Option<core_pack_api::base::register::Name>,
) -> core_pack_api::base::register::Name {
    seat.unwrap_or_else(|| match cx.settings.get(&keys::DEFAULT_SEAT) {
        Some(Value::Name(seat)) => seat.clone(),
        _ => DEFAULT_SEAT,
    })
}

/// The rows of a table of the pack's own under a key prefix, cut to the call's place. A row that does not read as
/// its form is left out.
fn own_rows<'a, T: serde::Serialize + serde::de::DeserializeOwned + 'a>(
    view: &'a dyn View,
    cx: &'a ActContext,
    table: &core_pack_api::base::register::Name,
    prefix: &[u8],
) -> impl Iterator<Item = T> + 'a {
    view.scan(table, prefix)
        .into_iter()
        .filter(|(_, row)| row.place.is_inside(&cx.place))
        .filter_map(|(_, row)| stored::<T>(&row).ok())
}
