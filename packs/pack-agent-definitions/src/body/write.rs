//! The writes: save, fork, set_off, set_on, retire, and the take of a fetched definition. Each makes a new version
//! (an entity with its document, and its form row that goes with its erase) or changes the state row; none changes
//! a version in place (ADEF-I4). Each is called at the definition's own place and writes there.

use super::{
    AgentDefinitionsBody, FormRow, References, StateRow, encoded, entity_fields, form_key,
    no_such_definition, source_of, state_key, state_to_write, version_key, writer,
};
use crate::forms::{
    Definition, DefinitionWithEntries, FETCHED_KIND, Fetched, ForkArgs, SaveArgs, Saved,
    SwitchArgs, Switched, TAKEN_STATE_OFF, Taken, VersionRef, version_origin,
};
use crate::rules::{Change, check_version, compare};
use crate::{kinds, purposes, receipt_words, verbs, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::memory::{MemoryCalls, NewEntity, Source, WriterClass};
use core_pack_api::rows::scope::{Place, level};
use core_pack_api::rows::store::{Batch, Draft, Expected, View};
use core_pack_api::{ActContext, Answer, CoreCalls};

impl AgentDefinitionsBody {
    pub(super) fn save(
        &self,
        cx: &ActContext,
        view: &dyn View,
        core: &dyn CoreCalls,
        args: SaveArgs<DefinitionWithEntries>,
    ) -> Result<Answer, Refusal> {
        let memory = core.memory();
        check_version(&args.fields)?;
        let Some(definition) = args.definition else {
            // Old `agent_def/doors.rs` (the agent-authored create, FIX 4472 "a grant lends no model choice"): an
            // agent's new definition that names a model list, or reaches past its author's slice, is a proposal no
            // dispatch runs: saved off until the Owner's `agentdef.set_on`. A person's lands on.
            let proposal = is_agent(memory) && past_an_agents_slice(&args.fields, &cx.place);
            let definition = Id::of(purposes::DEFINITION, &[&cx.act.to_stored()]);
            let state = StateRow {
                definition,
                newest: 1,
                on: !proposal,
                retired: false,
                forked_from: None,
            };
            let saved = self.put_version(
                cx,
                view,
                memory,
                state,
                None,
                Change::default(),
                args.fields,
                Expected::Absent,
                None,
            )?;
            return Ok(saved.ending_in(if proposal {
                receipt_words::PROPOSED
            } else {
                receipt_words::SAVED
            }));
        };
        // Old `agent_def/doors.rs` (the agent-authored create): an agent's save makes a new definition only.
        if is_agent(memory) {
            return Err(Refusal::new(
                words::AGENT_CREATES_ONLY,
                "an agent's save makes a new definition; a new version of a stored one is a person's save",
            ));
        }
        let (state, expected) = state_to_write(view, cx, &definition)?;
        if state.retired {
            return Err(Refusal::new(
                words::RETIRED,
                "the definition is retired: it is not saved again",
            ));
        }
        if args.after != Some(state.newest) {
            return Err(Refusal::new(
                words::NOT_THE_NEWEST,
                format!(
                    "the newest version is {}; read it and save after it",
                    state.newest
                ),
            ));
        }
        // The version before is the newest one still shown. When an erase took the newest, the models it held are
        // not known, so the save counts as one that leaves them.
        let prior = self.newest_shown(view, cx, &state);
        let mut change = match prior {
            Some(prior) => compare(
                Some(&*self.version_of(view, cx, memory, &prior)?.0),
                &args.fields,
            ),
            None => Change::default(),
        };
        change.models_widened |= prior.map(|p| p.version) != Some(state.newest);
        // Only keeping a widened model list on uses the opening. A save never switches an
        // existing definition on, and an ordinary save must not record an unused opening.
        let on = state.on && (!change.models_widened || core.owner_access().is_open());
        let next = StateRow {
            newest: state.newest + 1,
            on,
            ..state
        };
        let saved = self.put_version(
            cx,
            view,
            memory,
            next,
            prior,
            change,
            args.fields,
            expected,
            None,
        )?;
        Ok(saved.ending_in(receipt_words::SAVED))
    }

    pub(super) fn fork(
        &self,
        cx: &ActContext,
        view: &dyn View,
        memory: &dyn MemoryCalls,
        args: ForkArgs,
    ) -> Result<Answer, Refusal> {
        if is_agent(memory) {
            return Err(Refusal::new(
                words::AGENT_CREATES_ONLY,
                "an agent's definition asserts no fork lineage: it saves a new one",
            ));
        }
        // The fork copies the origin's state as read here: its batch expects that row unchanged, so a fork racing a
        // set_off of its origin is refused rather than landing on.
        let (state, origin_read) = state_to_write(view, cx, &args.from)?;
        let from = match args.version {
            Some(version) => VersionRef {
                definition: args.from,
                version,
            },
            None => self
                .newest_shown(view, cx, &state)
                .ok_or_else(|| no_such_definition(&args.from))?,
        };
        let fields = self
            .version_of(view, cx, memory, &from)?
            .0
            .renamed(args.name);
        check_version(&fields)?;
        let definition = Id::of(purposes::DEFINITION, &[&cx.act.to_stored()]);
        // A fork starts off when its origin is off: a copy does not switch anything on.
        let next = StateRow {
            definition,
            newest: 1,
            on: state.on,
            retired: false,
            forked_from: Some(from),
        };
        let saved = self.put_version(
            cx,
            view,
            memory,
            next,
            Some(from),
            Change::default(),
            fields,
            Expected::Absent,
            None,
        )?;
        let batch = saved.batch.expect(state_key(&args.from), origin_read);
        Ok(Answer { batch, ..saved }.ending_in(receipt_words::FORKED))
    }

    pub(super) fn switch(
        &self,
        verb: &Name,
        cx: &ActContext,
        view: &dyn View,
        memory: &dyn MemoryCalls,
        args: SwitchArgs,
    ) -> Result<Answer, Refusal> {
        let (state, expected) = state_to_write(view, cx, &args.definition)?;
        let mut next = state.clone();
        let mut batch = Batch::new();
        let word = if verb == &verbs::SET_ON {
            if state.retired {
                return Err(Refusal::new(
                    words::RETIRED,
                    "the definition is retired: switch nothing on",
                ));
            }
            next.on = true;
            receipt_words::ON
        } else if verb == &verbs::SET_OFF {
            next.on = false;
            receipt_words::OFF
        } else {
            next.retired = true;
            next.on = false;
            // Memory's archive of every version: nothing new is made from it, and a search no longer finds it. Every
            // version stands at the definition's place, where this call stands; one not shown is one erased.
            for version in 1..=state.newest {
                let key = version_key(&VersionRef {
                    definition: args.definition,
                    version,
                });
                if view.get(&key).is_some() {
                    batch = batch.and(memory.archive(view, &writer(cx, memory), &key)?);
                }
            }
            receipt_words::RETIRED
        };
        let made = self.made_ids(view, cx, &args.definition);
        // NOT PASSED: the narrowing of the living (a standing Grant's narrow, need ADEF-NEW-1; a run's, G31).
        let still_to_narrow = if verb == &verbs::SET_ON {
            Vec::new()
        } else {
            made.clone()
        };
        let row = Draft::in_form(state_key(&args.definition), kinds::STATE, cx.place, &next)
            .map_err(stored_form)?;
        let batch = batch.expect(state_key(&args.definition), expected).put(row);
        let out = Switched {
            definition: args.definition,
            on: next.on,
            retired: next.retired,
            made,
            narrowed: Vec::new(),
            still_to_narrow,
        };
        Ok(Answer {
            output: encoded(&out),
            batch,
            ..Answer::default()
        }
        .ending_in(word))
    }

    /// The filler's entry of `hubs.taker`: fetched bytes land as a new definition that is off, written as imported.
    /// The bytes give nobody anything: they are data (ADEF-I7).
    pub(super) fn take_fetched(
        &self,
        cx: &ActContext,
        view: &dyn View,
        memory: &dyn MemoryCalls,
        args: Fetched,
    ) -> Result<Answer, Refusal> {
        if args.kind != FETCHED_KIND {
            return Err(Refusal::new(
                words::INPUT_UNREADABLE,
                format!(
                    "the taker of agent definitions takes {FETCHED_KIND}, not {}",
                    args.kind
                ),
            ));
        }
        let fields = crate::portable::read_portable(&args.bytes)?;
        check_version(&fields)?;
        let definition = Id::of(purposes::DEFINITION, &[&cx.act.to_stored()]);
        let state = StateRow {
            definition,
            newest: 1,
            on: false,
            retired: false,
            forked_from: None,
        };
        let answer = self.put_version(
            cx,
            view,
            memory,
            state,
            None,
            Change::default(),
            fields,
            Expected::Absent,
            Some(Source::Imported),
        )?;
        let saved: Saved =
            postcard::from_bytes(&answer.output).expect("put_version answers a Saved");
        Ok(Answer {
            output: encoded(&Taken {
                version: saved.version_id,
                state: TAKEN_STATE_OFF,
            }),
            ..answer
        }
        .ending_in(receipt_words::OFF))
    }

    /// One new version: its entity (the name as its label, the description, voice, persona hole and the labels of its
    /// models as its fields, the instructions as its document; the version before, or the fork's origin, as its
    /// source, so an erase of the earlier words reaches the later ones), its form row of references, and the state row.
    #[allow(clippy::too_many_arguments)]
    fn put_version(
        &self,
        cx: &ActContext,
        view: &dyn View,
        memory: &dyn MemoryCalls,
        state: StateRow,
        source: Option<VersionRef>,
        change: Change,
        fields: DefinitionWithEntries,
        expected: Expected,
        origin: Option<Source>,
    ) -> Result<Answer, Refusal> {
        let definition = state.definition;
        let made = VersionRef {
            definition,
            version: state.newest,
        };
        let who = writer(cx, memory);
        let (fields, labels) = fields.into_parts();
        let labels = labels.into_iter().zip(1..).flat_map(|(label, at)| {
            let key = |part| format!("{}{at}.{part}", entity_fields::MODEL_ENTRIES);
            [(key("name"), label.name), (key("when"), label.when)]
        });
        let Definition {
            name,
            description,
            instructions,
            skills,
            connectors,
            models,
            voice,
            persona_hole,
            seat,
            bound,
            dials,
        } = fields;
        let content = [
            (entity_fields::DESCRIPTION, Some(description)),
            (entity_fields::VOICE, voice),
            (entity_fields::PERSONA_HOLE, persona_hole),
        ];
        let new = NewEntity {
            origin: version_origin(&definition, made.version),
            place: cx.place,
            label: name,
            fields: content
                .into_iter()
                .filter_map(|(k, v)| v.filter(|v| !v.is_empty()).map(|v| (k.to_string(), v)))
                .chain(labels)
                .collect(),
            level: level::PRIVATE,
            document: Some(instructions),
            source: origin.unwrap_or_else(|| source_of(&who)),
            written_from: source.iter().map(version_key).collect(),
        };
        let (version_id, batch) =
            memory.put_entity(view, self.kind(&kinds::DEFINITION), &who, new)?;
        // The form row names the version's entity, put in this batch, as its source (the core's page 14, ADEF-NEW-4):
        // its readers are the version's, and an erase of the version takes it. Looked up by `form_key(made)`.
        let form = FormRow {
            made,
            saved_by: cx.actor.id,
            saved_at: cx.at,
            references: References {
                skills,
                connectors,
                models,
                seat,
                bound,
                dials,
            },
        };
        let draft =
            Draft::in_form(form_key(&made), kinds::FORM, cx.place, &form).map_err(stored_form)?;
        let beside = memory.put_table_row_in_batch(
            view,
            self.kind(&kinds::FORM),
            &who,
            draft,
            &[version_key(&made)],
            &batch,
        )?;
        let batch = batch.and(beside);
        let row = Draft::in_form(state_key(&definition), kinds::STATE, cx.place, &state)
            .map_err(stored_form)?;
        let batch = batch.expect(state_key(&definition), expected).put(row);
        let still_to_narrow = if change.tightened {
            self.made_ids(view, cx, &definition)
        } else {
            Vec::new()
        };
        let out = Saved {
            made,
            version_id: version_id.0,
            widened: change.widened(),
            tightened: change.tightened,
            narrowed: Vec::new(),
            still_to_narrow,
            on: state.on,
        };
        Ok(Answer {
            output: encoded(&out),
            batch,
            ..Answer::default()
        })
    }
}

/// What of an agent's new definition its Grant cannot lend: a model choice (FIX 4472), a place past the act's, and the
/// skills, connectors and verbs a body cannot yet judge against its author's Grant (ADEF-NEW-5): until it can, they
/// count as past the slice, the side the old code takes when no grant is found.
fn past_an_agents_slice(fields: &Definition, place: &Place) -> bool {
    let bound = &fields.bound;
    !fields.models.is_empty()
        || !fields.skills.is_empty()
        || !fields.connectors.is_empty()
        || !bound.verbs.is_empty()
        || bound.places.iter().any(|p| p != place)
}

/// Whether the act's writer is an agent, as Memory reads it for this act.
fn is_agent(memory: &dyn MemoryCalls) -> bool {
    memory
        .writer()
        .is_some_and(|w| w.class == WriterClass::Agent)
}

fn stored_form(_: core_pack_api::rows::form::FormError) -> Refusal {
    Refusal::new(
        words::STORED_UNREADABLE,
        "a row of the pack does not encode in its stored form",
    )
}
