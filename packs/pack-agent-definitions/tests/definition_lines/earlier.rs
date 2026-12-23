//! A definition as the build before documents saved it, in the rows of that build: an entity for each version that
//! holds its words, a row of its references beside it, and one state.

use crate::calls;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::memory::{NewEntity, Source, WriteContext};
use core_pack_api::rows::scope::{Moment, level};
use core_pack_api::rows::store::Draft;
use core_pack_api::{Answer, Declaration};
use pack_agent_definitions::forms::{
    Bound, DefinitionWithEntries, DialValue, Saved, SkillRef, VersionRef, version_origin,
};
use pack_agent_definitions::{
    body, declaration, form_key, kinds, purposes, state_key, verbs, version_key,
};
use proofs_host::{Build, Steered, SteeredCall, Steps, Vault};
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize)]
struct Form {
    made: VersionRef,
    saved_by: Id,
    saved_at: Moment,
    references: References,
}

#[derive(Serialize, Deserialize)]
struct References {
    skills: Vec<SkillRef>,
    connectors: Vec<String>,
    models: Vec<String>,
    seat: Option<Name>,
    bound: Bound,
    dials: Vec<DialValue>,
}

#[derive(Serialize, Deserialize)]
struct State {
    definition: Id,
    newest: u32,
    on: bool,
    retired: bool,
    forked_from: Option<VersionRef>,
}

/// A vault of this build in which [`Earlier::save`] writes what the build before wrote.
pub struct Earlier(Steps);

impl Earlier {
    pub fn vault() -> (Earlier, Vault) {
        let steps = Steps::default();
        let steered = Steered::new(body(), steps.clone());
        let build = Build::default().with_pack(declaration(), steered);
        (Earlier(steps), calls::installed(build, &[declaration()]))
    }

    /// The Owner's save of the version after `before`, as the earlier build made it.
    pub fn save(
        &self,
        v: &mut Vault,
        before: Option<VersionRef>,
        fields: impl Into<DefinitionWithEntries>,
    ) -> VersionRef {
        let fields = fields.into();
        let said = fields.clone();
        self.0
            .next(verbs::SAVE, move |call| saved(&call, before, said));
        calls::save(v, None, &calls::fields(before, fields)).made
    }
}

fn saved(
    call: &SteeredCall<'_>,
    before: Option<VersionRef>,
    said: DefinitionWithEntries,
) -> Result<Answer, Refusal> {
    let (said, labels) = said.into_parts();
    let (memory, place) = (call.core.memory(), call.cx.place);
    let first = || Id::of(purposes::DEFINITION, &[&call.cx.act.to_stored()]);
    let made = VersionRef {
        definition: before.map_or_else(first, |made| made.definition),
        version: before.map_or(1, |made| made.version + 1),
    };
    let who = WriteContext {
        writer: memory.writer().expect("the Owner's own call"),
        at: call.cx.at,
    };
    let pack: Declaration = declaration();
    let kind = |name: Name| {
        let kind = pack.kinds.iter().find(|kind| kind.name == name);
        kind.expect("a kind of the pack")
    };
    let words = [
        ("description", Some(said.description)),
        ("voice", said.voice),
        ("persona_hole", said.persona_hole),
    ];
    let words = words.into_iter().filter_map(|(name, words)| {
        let words = words.filter(|words| !words.is_empty())?;
        Some((name.to_owned(), words))
    });
    let labels = labels.into_iter().zip(1..).flat_map(|(label, at)| {
        let field = |part| format!("model_entries.{at}.{part}");
        [(field("name"), label.name), (field("when"), label.when)]
    });
    let entity = NewEntity {
        origin: version_origin(&made.definition, made.version),
        place,
        label: said.name,
        fields: words.chain(labels).collect(),
        level: level::PRIVATE,
        document: Some(said.instructions),
        source: Source::UserStated,
        written_from: before.iter().map(version_key).collect(),
    };
    let (entity, batch) = memory.put_entity(call.view, kind(kinds::DEFINITION), &who, entity)?;
    let form = Form {
        made,
        saved_by: call.cx.actor.id,
        saved_at: call.cx.at,
        references: References {
            skills: said.skills,
            connectors: said.connectors,
            models: said.models,
            seat: said.seat,
            bound: said.bound,
            dials: said.dials,
        },
    };
    let form = Draft::in_form(form_key(&made), kinds::FORM, place, &form).expect("a form");
    let from = [version_key(&made)];
    let form =
        memory.put_table_row_in_batch(call.view, kind(kinds::FORM), &who, form, &from, &batch)?;
    let state = State {
        definition: made.definition,
        newest: made.version,
        on: true,
        retired: false,
        forked_from: None,
    };
    let state = Draft::in_form(state_key(&made.definition), kinds::STATE, place, &state);
    let answer = Saved {
        made,
        version_id: entity.0,
        widened: false,
        tightened: false,
        narrowed: Vec::new(),
        still_to_narrow: Vec::new(),
        on: true,
    };
    Ok(Answer {
        output: postcard::to_allocvec(&answer).expect("plain data"),
        batch: batch.and(form).put(state.expect("a form")),
        ..Answer::default()
    })
}
