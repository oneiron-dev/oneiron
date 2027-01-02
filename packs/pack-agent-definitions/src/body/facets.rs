//! The verbs of a facet. A facet is a row beside its definition, at the definition's own place: saving one admits
//! nobody and gives no Grant.

use super::projection::Fit;
use super::read::{Reads, default_seat};
use super::resolve::content_of;
use super::{AgentDefinitionsBody, answering, drafted, state_key, stored};
use crate::facets::{
    check_facet, check_slug, effective_ceiling, effective_models, effective_prompt,
    effective_skills, facet_key, facet_row_key, may_become, qualified_handle, saved, stamp_of,
    tombstone_of, tombstone_row_key,
};
use crate::forms::{
    Definition, FacetErasePersonArgs, FacetEraseReport, FacetGetArgs, FacetListArgs, FacetListOut,
    FacetRecord, FacetResolveArgs, FacetResolvedOut, FacetSaveArgs, FacetState, FacetStateArgs,
    FacetStateOut, FacetTombstone, VersionRef,
};
use crate::{kinds, receipt_words, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::{Batch, Expected, Row};
use core_pack_api::{Answer, CoreCalls};
use std::collections::BTreeSet;

fn no_such_facet(facet_id: &str) -> Refusal {
    let why = format!("the person has no facet {facet_id} at the call's place");
    Refusal::new(words::NO_SUCH_FACET, why)
}

fn gone(facet_id: &str) -> Refusal {
    let why = format!("the facet {facet_id} was deleted or erased: its id is not used again");
    Refusal::new(words::FACET_GONE, why)
}

impl Reads<'_> {
    fn facet(&self, person: &Id, facet: &Id) -> Result<Option<(Row, FacetRecord)>, Refusal> {
        let row = self.row(&facet_row_key(person, facet));
        row.map(|row| stored(&row).map(|facet| (row, facet)))
            .transpose()
    }

    fn tombstone(&self, person: &Id, facet: &Id) -> Result<Option<(Row, FacetTombstone)>, Refusal> {
        let row = self.row(&tombstone_row_key(person, facet));
        row.map(|row| stored(&row).map(|stone| (row, stone)))
            .transpose()
    }

    /// A row of a facet for a write: called at its own place, as every write of the pack is.
    fn facet_is_here(&self, row: &Row) -> Result<(), Refusal> {
        if row.place == self.cx.place {
            return Ok(());
        }
        let why = format!("the facet lives at {:?}: call there", row.place);
        Err(Refusal::new(words::NOT_AT_ITS_PLACE, why))
    }

    /// A definition as it stands now, for a facet that is to be saved: what no longer fits it is left out, so a facet
    /// can be mended. A run takes [`Reads::definition_to_run`].
    fn definition_to_save(&self, stands: &super::read::Stands) -> Result<Definition, Refusal> {
        if stands.state.retired {
            return Err(Refusal::new(
                words::RETIRED,
                "the definition is retired: no facet of it is saved",
            ));
        }
        let chain = self.chain(self.latest(stands)?, Fit::Rest)?;
        Ok(content_of(&chain, Fit::Rest)?.fields)
    }

    /// A definition as a launch takes it: whole, and with every definition it stands on switched on and not retired.
    fn definition_to_run(&self, definition: &Id) -> Result<(VersionRef, Definition), Refusal> {
        let stands = self.stands(definition)?;
        // Said before its words are read: a retired definition has none to read any more.
        if stands.state.retired {
            return Err(Refusal::new(
                words::RETIRED,
                "the definition is retired: nothing runs from it",
            ));
        }
        let leaf = self.latest(&stands)?;
        let made = leaf.exact.version;
        let (_, content) = self.to_launch(leaf, None)?;
        Ok((made, content.fields))
    }
}

/// `agentdef.facet.save`.
pub(super) fn save(
    reads: Reads<'_>,
    core: &dyn CoreCalls,
    args: FacetSaveArgs,
) -> Result<Answer, Refusal> {
    check_slug(&args.facet_id)?;
    let cx = reads.cx;
    let (person, definition) = (args.core_person, args.agent_definition);
    let stands = reads.to_write(&definition)?;
    let fields = reads.definition_to_save(&stands)?;
    check_facet(&args, &fields)?;
    if !reads.made(&definition).any(|made| made.made == person)
        || !core.person_is_live_agent(person)
    {
        let why = format!(
            "{} is no live agent made from the definition",
            person.short()
        );
        return Err(Refusal::new(words::NO_SUCH_AGENT, why));
    }

    let key = facet_key(person, &args.facet_id);
    if reads.tombstone(&person, &key)?.is_some() {
        return Err(gone(&args.facet_id));
    }
    let standing = reads.facet(&person, &key)?;
    if let Some((row, facet)) = &standing {
        reads.facet_is_here(row)?;
        if facet.agent_definition != definition {
            return Err(Refusal::new(
                words::INVALID_FACET,
                "agent_definition is not the facet's own",
            ));
        }
    }
    let revision = standing.as_ref().map(|(_, facet)| facet.revision);
    if revision != args.revision {
        let why = match revision {
            Some(now) => format!("the facet stands at revision {now}: say it in `revision`"),
            None => "the facet is new: say no revision".into(),
        };
        return Err(Refusal::new(words::NOT_THE_NEWEST, why));
    }

    let facet = saved(args, standing.as_ref().map(|(_, facet)| facet), cx.at);
    let row_key = facet_row_key(&person, &key);
    let was = standing.map_or(Expected::Absent, |(row, _)| {
        Expected::Version(row.version())
    });
    let batch = Batch::new()
        .expect(state_key(&definition), Expected::Version(stands.revision))
        .expect(tombstone_row_key(&person, &key), Expected::Absent)
        .expect(row_key.clone(), was)
        .put(drafted(row_key, kinds::FACET, cx.place, &facet)?);
    Ok(answering(&facet, batch).ending_in(receipt_words::FACET_SAVED))
}

/// `agentdef.facet.list`, by the facet's id within a person.
pub(super) fn list(reads: Reads<'_>, args: FacetListArgs) -> Result<Answer, Refusal> {
    if args.agent_definition.is_none() && args.core_person.is_none() {
        return Err(Refusal::new(
            words::INVALID_FACET,
            "name an agent_definition or a core_person",
        ));
    }
    let under = args
        .core_person
        .map(|person| person.to_stored().to_vec())
        .unwrap_or_default();
    let mut facets = Vec::new();
    for row in reads.scanned(&kinds::FACET, &under) {
        let facet: FacetRecord = stored(&row)?;
        let asked = args
            .agent_definition
            .is_none_or(|definition| facet.agent_definition == definition);
        if asked && (args.include_inactive || facet.state == FacetState::Active) {
            facets.push(facet);
        }
    }
    facets.sort_by(|a, b| (a.core_person, &a.facet_id).cmp(&(b.core_person, &b.facet_id)));
    let mut tombstones = Vec::new();
    if args.include_inactive && args.core_person.is_some() {
        for row in reads.scanned(&kinds::FACET_TOMBSTONE, &under) {
            tombstones.push(stored::<FacetTombstone>(&row)?);
        }
        tombstones.sort_by(|a, b| a.facet_id.cmp(&b.facet_id));
    }
    Ok(answering(
        &FacetListOut { facets, tombstones },
        Batch::new(),
    ))
}

/// `agentdef.facet.get`: in whatever state it is, until it is erased.
pub(super) fn get(reads: Reads<'_>, args: FacetGetArgs) -> Result<Answer, Refusal> {
    let key = facet_key(args.core_person, &args.facet_id);
    let facet = reads.facet(&args.core_person, &key)?;
    let (_, facet) = facet.ok_or_else(|| no_such_facet(&args.facet_id))?;
    Ok(answering(&facet, Batch::new()))
}

impl AgentDefinitionsBody {
    /// `agentdef.facet.resolve`.
    pub(super) fn resolve_facet(
        &self,
        reads: Reads<'_>,
        args: FacetResolveArgs,
    ) -> Result<Answer, Refusal> {
        let key = facet_key(args.core_person, &args.facet_id);
        let facet = reads.facet(&args.core_person, &key)?;
        let (_, facet) = facet.ok_or_else(|| no_such_facet(&args.facet_id))?;
        if facet.state != FacetState::Active {
            return Err(Refusal::new(
                words::FACET_INACTIVE,
                "the facet is not active: nothing runs as it",
            ));
        }
        if args
            .live
            .as_ref()
            .is_some_and(|live| live.person != args.core_person)
        {
            return Err(Refusal::new(
                words::INVALID_FACET,
                "live is the authority of another person",
            ));
        }
        let (made, of) = reads.definition_to_run(&facet.agent_definition)?;
        let ceiling = effective_ceiling(&of, &facet);
        let models = effective_models(&of, &facet.grant_ceiling);
        // The definition may have lost the model since the facet was saved.
        let usable = |slot: &String| models.as_ref().is_none_or(|models| models.contains(slot));
        let out = FacetResolvedOut {
            made,
            revision: facet.revision,
            effective_prompt: effective_prompt(&of, &facet.role_prompt),
            effective_skills: effective_skills(&of, &facet),
            effective_authority: args.live.as_ref().map(|live| ceiling.narrow_live(live)),
            effective_ceiling: ceiling,
            seat: facet
                .seat
                .clone()
                .or_else(|| of.seat.clone())
                .unwrap_or_else(|| default_seat(reads.cx)),
            model_slot: facet.model_slot.clone().filter(usable),
            effective_models: models,
            memory_sharing: facet.memory_sharing,
            qualified_handle: qualified_handle(&of, &facet.facet_id),
            stamp: stamp_of(&facet),
        };
        Ok(answering(&out, Batch::new()))
    }
}

/// `agentdef.facet.set_state`. A repeat of the state it is in writes nothing.
pub(super) fn set_state(reads: Reads<'_>, args: FacetStateArgs) -> Result<Answer, Refusal> {
    let (cx, person) = (reads.cx, args.core_person);
    let key = facet_key(person, &args.facet_id);
    let Some((row, facet)) = reads.facet(&person, &key)? else {
        let (_, stone) = reads
            .tombstone(&person, &key)?
            .ok_or_else(|| no_such_facet(&args.facet_id))?;
        if args.state != FacetState::Erased {
            return Err(gone(&args.facet_id));
        }
        let out = FacetStateOut {
            state: stone.state,
            facet: None,
            tombstone: Some(stone),
            erased: None,
        };
        return Ok(answering(&out, Batch::new()));
    };
    reads.facet_is_here(&row)?;
    if !may_become(facet.state, args.state) {
        return Err(gone(&args.facet_id));
    }
    let stone = reads.tombstone(&person, &key)?;
    if facet.state == args.state {
        let tombstone = stone.map(|(_, stone)| stone);
        let out = FacetStateOut {
            state: facet.state,
            facet: Some(facet),
            tombstone,
            erased: None,
        };
        return Ok(answering(&out, Batch::new()));
    }

    if args.state == FacetState::Erased {
        // Wherever they stand: a sibling at a place apart from this one stands all the same.
        let siblings = reads
            .view
            .scan(&kinds::FACET, &person.to_stored())
            .into_iter();
        let siblings =
            siblings.map(|(_, row)| stored::<FacetRecord>(&row).map(|facet| facet.facet_key));
        let siblings: Vec<Id> = siblings.collect::<Result<_, _>>()?;
        let (tombstone, batch) = erased(reads, &row, &facet, Batch::new())?;
        let report = FacetEraseReport {
            erased_facet_keys: vec![key],
            preserved_core: true,
            preserved_siblings: siblings.into_iter().filter(|other| *other != key).collect(),
        };
        let out = FacetStateOut {
            state: FacetState::Erased,
            facet: None,
            tombstone: Some(tombstone),
            erased: Some(report),
        };
        return Ok(answering(&out, batch).ending_in(receipt_words::FACET_ERASED));
    }

    let row_key = facet_row_key(&person, &key);
    let revision = facet.revision + 1;
    let facet = FacetRecord {
        state: args.state,
        revision,
        updated_at: cx.at,
        ..facet
    };
    let mut batch = Batch::new()
        .expect(row_key.clone(), Expected::Version(row.version()))
        .put(drafted(row_key, kinds::FACET, cx.place, &facet)?);
    let mut tombstone = None;
    if args.state == FacetState::Deleted {
        let stone = tombstone_of(&facet, FacetState::Deleted, cx.at);
        let stone_key = tombstone_row_key(&person, &key);
        batch = batch
            .expect(stone_key.clone(), Expected::Absent)
            .put(drafted(
                stone_key,
                kinds::FACET_TOMBSTONE,
                cx.place,
                &stone,
            )?);
        tombstone = Some(stone);
    }
    let out = FacetStateOut {
        state: args.state,
        facet: Some(facet),
        tombstone,
        erased: None,
    };
    Ok(answering(&out, batch).ending_in(receipt_words::FACET_SAVED))
}

/// Adds to `batch` the erase of one facet: its row gone, and a tombstone with no word of it in its place.
fn erased(
    reads: Reads<'_>,
    row: &Row,
    facet: &FacetRecord,
    batch: Batch,
) -> Result<(FacetTombstone, Batch), Refusal> {
    let (person, key) = (facet.core_person, facet.facet_key);
    let stone = tombstone_of(facet, FacetState::Erased, reads.cx.at);
    let (row_key, stone_key) = (
        facet_row_key(&person, &key),
        tombstone_row_key(&person, &key),
    );
    let was = reads.tombstone(&person, &key)?;
    let was = was.map_or(Expected::Absent, |(row, _)| {
        Expected::Version(row.version())
    });
    let draft = drafted(stone_key.clone(), kinds::FACET_TOMBSTONE, row.place, &stone)?;
    let batch = batch
        .expect(row_key.clone(), Expected::Version(row.version()))
        .delete(row_key)
        .expect(stone_key, was)
        .put(draft);
    Ok((stone, batch))
}

/// `agentdef.facet.erase_person`: all of them or none, in one batch. Called at a place that encloses every facet of the
/// person, for instance the whole world. Where the caller is shown one that stands outside the call's place, or what a
/// delete left of one there, the act is refused and names the places: a report never says less than what is left.
pub(super) fn erase_person(
    reads: Reads<'_>,
    args: FacetErasePersonArgs,
) -> Result<Answer, Refusal> {
    let (here, person) = (reads.cx.place, args.core_person);
    // Not `Reads::scanned`, which passes over a place apart from the call's without a word.
    let of_person = |table| {
        reads
            .view
            .scan(table, &person.to_stored())
            .into_iter()
            .map(|(_, row)| row)
    };
    let (facet, stone) = (kinds::FACET, kinds::FACET_TOMBSTONE);
    let facets = of_person(&facet).map(|row| stored(&row).map(|facet| (row, facet)));
    let facets: Vec<(Row, FacetRecord)> = facets.collect::<Result<_, _>>()?;
    let stones = of_person(&stone).map(|row| stored(&row).map(|stone| (row, stone)));
    let mut stones: Vec<(Row, FacetTombstone)> = stones.collect::<Result<_, _>>()?;
    stones.retain(|(_, stone)| stone.state != FacetState::Erased);

    let places = facets
        .iter()
        .map(|(row, _)| row.place)
        .chain(stones.iter().map(|(row, _)| row.place));
    let outside: BTreeSet<Place> = places.filter(|place| !place.is_inside(&here)).collect();
    if !outside.is_empty() {
        let why = format!(
            "facets of the person stand outside the call's place, at {outside:?}: call at a place that encloses them all"
        );
        return Err(Refusal::new(words::NOT_AT_ITS_PLACE, why));
    }

    let mut batch = Batch::new();
    let mut keys = BTreeSet::new();
    for (row, facet) in &facets {
        batch = erased(reads, row, facet, batch)?.1;
        keys.insert(facet.facet_key);
    }
    // A tombstone whose facet has no row any more still holds the name it was last shown by.
    for (row, stone) in stones {
        if !keys.insert(stone.facet_key) {
            continue;
        }
        let key = tombstone_row_key(&person, &stone.facet_key);
        let blank = FacetTombstone {
            last_display_name: String::new(),
            state: FacetState::Erased,
            updated_at: reads.cx.at,
            ..stone
        };
        batch = batch
            .expect(key.clone(), Expected::Version(row.version()))
            .put(drafted(key, kinds::FACET_TOMBSTONE, row.place, &blank)?);
    }
    let report = FacetEraseReport {
        erased_facet_keys: keys.into_iter().collect(),
        preserved_core: true,
        preserved_siblings: Vec::new(),
    };
    Ok(answering(&report, batch).ending_in(receipt_words::FACET_ERASED))
}
