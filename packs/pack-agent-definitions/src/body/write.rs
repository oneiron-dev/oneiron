//! The writes: save, fork, set_off, set_on, retire, and the take of a fetched definition. Each makes a new version
//! (an entity with its document, and its form row that goes with its erase) or changes the state row; none changes
//! a version in place (ADEF-I4).

use super::{AgentDefinitionsBody, FormRow, StateRow, encoded, form_key, no_such_definition, own_row, state_key, stored, version_key, writer};
use crate::forms::{Definition, Fetched, ForkArgs, SaveArgs, Saved, SwitchArgs, Switched, TAKEN_STATE_OFF, Taken, VersionRef, version_origin, FETCHED_KIND};
use crate::rules::{Change, check_fields, compare};
use crate::{kinds, purposes, verbs, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::memory::{MemoryCalls, NewEntity, Source};
use core_pack_api::rows::scope::level;
use core_pack_api::rows::store::{Batch, Draft, Expected, View};
use core_pack_api::{ActContext, Answer};

impl AgentDefinitionsBody {
    pub(super) fn save(&self, cx: &ActContext, view: &dyn View, memory: &dyn MemoryCalls, args: SaveArgs) -> Result<Answer, Refusal> {
        check_fields(&args.fields, &cx.settings)?;
        let Some(definition) = args.definition else {
            let definition = Id::of(purposes::DEFINITION, &[&cx.act.to_stored()]);
            let state = StateRow { definition, newest: 1, on: true, retired: false, forked_from: None };
            return self.put_version(cx, view, memory, definition, state, None, Change::default(), args.fields, Expected::Absent);
        };
        let (state, expected) = self.state_of(view, cx, &definition)?;
        if state.retired {
            return Err(Refusal::new(words::RETIRED, "the definition is retired: it is not saved again"));
        }
        if args.after != Some(state.newest) {
            return Err(Refusal::new(words::NOT_THE_NEWEST, format!("the newest version is {}; read it and save after it", state.newest)));
        }
        let prior_ref = VersionRef { definition, version: state.newest };
        let prior: FormRow = self.form_of(view, cx, &prior_ref)?;
        let change = compare(Some(&prior.fields), &args.fields);
        // A model list that leaves what the version before names is carried like the on-switch (#8850): the
        // definition goes off, and only `agentdef.set_on` (power `agentdef.enable`) brings it back.
        let on = state.on && !change.models_widened;
        let next = StateRow { newest: state.newest + 1, on, ..state };
        self.put_version(cx, view, memory, definition, next, Some(prior_ref), change, args.fields, expected)
    }

    pub(super) fn fork(&self, cx: &ActContext, view: &dyn View, memory: &dyn MemoryCalls, args: ForkArgs) -> Result<Answer, Refusal> {
        let (state, _) = self.state_of(view, cx, &args.from)?;
        let from = VersionRef { definition: args.from, version: args.version.unwrap_or(state.newest) };
        let mut fields = self.form_of(view, cx, &from)?.fields;
        fields.name = args.name;
        check_fields(&fields, &cx.settings)?;
        let definition = Id::of(purposes::DEFINITION, &[&cx.act.to_stored()]);
        // A fork starts off when its origin is off: a copy does not switch anything on.
        let next = StateRow { definition, newest: 1, on: state.on, retired: false, forked_from: Some(from) };
        self.put_version(cx, view, memory, definition, next, Some(from), Change::default(), fields, Expected::Absent)
    }

    pub(super) fn switch(&self, verb: &Name, cx: &ActContext, view: &dyn View, memory: &dyn MemoryCalls, args: SwitchArgs) -> Result<Answer, Refusal> {
        let (state, expected) = self.state_of(view, cx, &args.definition)?;
        let mut next = state.clone();
        let mut batch = Batch::new();
        if verb == &verbs::SET_ON {
            if state.retired {
                return Err(Refusal::new(words::RETIRED, "the definition is retired: switch nothing on"));
            }
            next.on = true;
        } else if verb == &verbs::SET_OFF {
            next.on = false;
        } else {
            next.retired = true;
            next.on = false;
            // Memory's archive of every version: nothing new is made from it, and a search no longer finds it.
            for version in 1..=state.newest {
                let key = version_key(&VersionRef { definition: args.definition, version });
                if view.get(&key).is_some() {
                    batch = batch.and(memory.archive(view, &writer(cx), &key)?);
                }
            }
        }
        let made = self.made_ids(view, cx, memory, &args.definition);
        // NOT PASSED: the narrowing of the living (a standing Grant's narrow, need ADEF-NEW-1; a run's, G31).
        let still_to_narrow = if verb == &verbs::SET_ON { Vec::new() } else { made.clone() };
        let row = Draft::in_form(state_key(&args.definition), kinds::STATE, cx.place, &next).map_err(stored_form)?;
        let batch = batch.expect(state_key(&args.definition), expected).put(row);
        let out = Switched { definition: args.definition, on: next.on, retired: next.retired, made, narrowed: Vec::new(), still_to_narrow };
        Ok(Answer { output: encoded(&out), batch, ..Answer::default() })
    }

    /// The filler's entry of `hubs.taker`: fetched bytes land as a new definition that is off. The bytes give nobody
    /// anything: they are data (ADEF-I7).
    pub(super) fn take_fetched(&self, cx: &ActContext, view: &dyn View, memory: &dyn MemoryCalls, args: Fetched) -> Result<Answer, Refusal> {
        if args.kind != FETCHED_KIND {
            return Err(Refusal::new(words::INPUT_UNREADABLE, format!("the taker of agent definitions takes {FETCHED_KIND}, not {}", args.kind)));
        }
        let fields: Definition = postcard::from_bytes(&args.bytes).map_err(|_| Refusal::new(words::INPUT_UNREADABLE, "the fetched bytes do not read as a definition"))?;
        check_fields(&fields, &cx.settings)?;
        let definition = Id::of(purposes::DEFINITION, &[&cx.act.to_stored()]);
        let state = StateRow { definition, newest: 1, on: false, retired: false, forked_from: None };
        let answer = self.put_version(cx, view, memory, definition, state, None, Change::default(), fields, Expected::Absent)?;
        let saved: Saved = postcard::from_bytes(&answer.output).expect("put_version answers a Saved");
        Ok(Answer { output: encoded(&Taken { version: saved.version_id, state: TAKEN_STATE_OFF }), ..answer })
    }

    /// One new version: its entity (the instructions as its document; the version before, or the fork's origin, as
    /// its source, so an erase of the earlier words reaches the later ones), its form row, and the state row.
    #[allow(clippy::too_many_arguments)]
    fn put_version(
        &self,
        cx: &ActContext,
        view: &dyn View,
        memory: &dyn MemoryCalls,
        definition: Id,
        state: StateRow,
        source: Option<VersionRef>,
        change: Change,
        fields: Definition,
        expected: Expected,
    ) -> Result<Answer, Refusal> {
        let made = VersionRef { definition, version: state.newest };
        let new = NewEntity {
            origin: version_origin(&definition, made.version),
            place: cx.place,
            label: fields.name.clone(),
            fields: Default::default(),
            level: level::PRIVATE,
            document: Some(fields.instructions.clone()),
            source: Source::UserStated,
            written_from: source.iter().map(version_key).collect(),
        };
        let (version_id, batch) = memory.put_entity(view, self.kind(&kinds::DEFINITION), &writer(cx), new)?;
        let form = FormRow { made, saved_by: cx.actor.id, saved_at: cx.at, fields };
        let draft = Draft::in_form(form_key(&made), kinds::FORM, cx.place, &form).map_err(stored_form)?;
        let batch = batch.put(draft);
        let row = Draft::in_form(state_key(&definition), kinds::STATE, cx.place, &state).map_err(stored_form)?;
        let batch = batch.expect(state_key(&definition), expected).put(row);
        let still_to_narrow = if change.tightened { self.made_ids(view, cx, memory, &definition) } else { Vec::new() };
        let out = Saved { made, version_id: version_id.0, widened: change.widened(), tightened: change.tightened, narrowed: Vec::new(), still_to_narrow };
        Ok(Answer { output: encoded(&out), batch, ..Answer::default() })
    }
}

fn stored_form(_: core_pack_api::rows::form::FormError) -> Refusal {
    Refusal::new(words::STORED_UNREADABLE, "a row of the pack does not encode in its stored form")
}

impl AgentDefinitionsBody {
    /// The state row of a definition at the call's place, and what the batch expects of it.
    pub(super) fn state_of(&self, view: &dyn View, cx: &ActContext, definition: &Id) -> Result<(StateRow, Expected), Refusal> {
        let row = own_row(view, &cx.place, &state_key(definition)).ok_or_else(|| no_such_definition(definition))?;
        Ok((stored(&row)?, Expected::Version(row.version())))
    }

    /// The form row of one version, given only when the view gives the version itself: the form row has no reader
    /// rule (ADEF-NEW-4), so the version's own sight (its place and level) decides who reads its fields.
    pub(super) fn form_of(&self, view: &dyn View, cx: &ActContext, made: &VersionRef) -> Result<FormRow, Refusal> {
        own_row(view, &cx.place, &version_key(made)).ok_or_else(|| no_such_definition(&made.definition))?;
        let row = own_row(view, &cx.place, &form_key(made)).ok_or_else(|| no_such_definition(&made.definition))?;
        stored(&row)
    }
}
