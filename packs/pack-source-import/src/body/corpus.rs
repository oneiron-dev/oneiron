//! What a corpus collection answers beside its reads: a search over its chunks and documents by the core's own
//! index, and a project's repository by name.

use super::chunk::{FIELD_HEADING, FIELD_PROJECT, FIELD_SOURCE};
use super::read::tags_of;
use super::run::FIELD_ITEM;
use super::{Act, ItemRow, RepoBindingRow, document_key, done, item_key, refuse, repo_binding_key};
use crate::forms::{RepoBind, RepoListed, SearchAsked, SearchHit, SearchHits};
use crate::{kinds, route, words};
use core_pack_api::Answer;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::hex;
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::memory::{EntityBody, Query, TABLE_ENTITY};
use core_pack_api::rows::scope::Axis;
use core_pack_api::rows::store::Batch;
use std::collections::{BTreeMap, BTreeSet};

/// The hits a search answers where its caller names no number, and the most it answers.
pub const SEARCH_HITS: usize = 10;
pub const SEARCH_HITS_CEILING: usize = 200;
/// A ceiling in code on the bytes of one question.
pub const QUESTION_BYTES_CEILING: usize = 4096;
/// The rows asked of the index for one search: more than the hits answered, since the index names every Entity of
/// the place and the search keeps this pack's chunks and documents that pass its filters.
const ASKED_OF_THE_INDEX: usize = 2000;
/// How long a search waits for the vector of its question; past it the words answer alone.
const QUESTION_VECTOR_MS: u64 = 1500;

fn id_field(body: &EntityBody, field: &str) -> Option<Id> {
    Id::from_stored(&hex::decode::<33>(body.fields.get(field)?)?)
}

/// The document a hit is answered as, when this reader is given it and it passes the search's filters: its title
/// and the project it is routed to. The filters read the DOCUMENT's fields, which every new version states again; a
/// chunk keeps the ones of the version that first held its words.
fn shown_as(act: &Act, asked: &SearchAsked, document: Id) -> Option<(String, Option<String>)> {
    let row = act
        .view
        .get(&document_key(document))
        .filter(|row| row.kind == kinds::DOCUMENT && row.place.is_inside(&act.place))?;
    let body = row.read::<EntityBody>()?;
    let project = body.fields.get(FIELD_PROJECT).cloned();
    if asked.project.is_some() && asked.project != project {
        return None;
    }
    if let Some(tag) = &asked.tag {
        let tag = route::tag(tag);
        // A source with no rule set keeps its tags as its pages write them.
        if !tags_of(&body).iter().any(|kept| route::tag(kept) == tag) {
            return None;
        }
    }
    Some((body.label, project))
}

/// `import.search`: the chunks and documents at the call's place that the index finds for the question, best first.
/// A chunk is answered under the version of its item that stands now, and only while that version holds it: the
/// chunk of a page its reader is not given, or of a version put away, is no hit. A document is answered whole where
/// it has no chunks (a page of a kind that is not cut, a history, a module).
pub(super) fn search(act: &Act, asked: SearchAsked) -> Result<Answer, Refusal> {
    let question = asked.query.trim();
    if question.is_empty() || question.len() > QUESTION_BYTES_CEILING {
        return refuse(
            words::INPUT_UNREADABLE,
            format!("a search asks 1 to {QUESTION_BYTES_CEILING} bytes of words"),
        );
    }
    let limit = match asked.limit as usize {
        0 => SEARCH_HITS,
        stated => stated.min(SEARCH_HITS_CEILING),
    };
    let (vector, vector_space) = match act.core.question_vector(question, QUESTION_VECTOR_MS) {
        Some((vector, space)) => (Some(vector), Some(space)),
        None => (None, None),
    };
    let query = Query {
        words: Some(question.to_owned()),
        vector,
        vector_space,
        tables: vec![TABLE_ENTITY],
        limit: ASKED_OF_THE_INDEX,
        inside: vec![act.place],
    };
    let mut hits: Vec<SearchHit> = Vec::new();
    // What each document read for a hit answered, and the chunks its standing version holds.
    let mut documents: BTreeMap<Id, Option<(String, Option<String>)>> = BTreeMap::new();
    let mut held: BTreeMap<Id, BTreeSet<Id>> = BTreeMap::new();
    act.core
        .memory()
        .search_each(act.view, &query, &mut |found| {
            let row = &found.row;
            let (chunked, whole) = (row.kind == kinds::CHUNK, row.kind == kinds::DOCUMENT);
            if !(chunked || whole) || !row.place.is_inside(&act.place) {
                return true;
            }
            let (Some(id), Some(body)) = (
                Id::from_stored(&found.hit.row.key),
                row.read::<EntityBody>(),
            ) else {
                return true;
            };
            let document = if chunked {
                // The version of the chunk's item that stands now.
                let item = id_field(&body, FIELD_SOURCE)
                    .zip(id_field(&body, FIELD_ITEM))
                    .and_then(|(source, item)| act.own::<ItemRow>(&item_key(source, item)));
                let Some(item) = item else { return true };
                item.document
            } else {
                id
            };
            let chunks = held.entry(document).or_insert_with(|| {
                let landed = act.landed(document);
                landed.map_or_else(BTreeSet::new, |landed| {
                    landed.chunks.into_iter().map(|row| row.chunk).collect()
                })
            });
            // A chunk the standing version does not hold is of a version put away; a page that has chunks is
            // answered by them.
            if chunked != chunks.contains(&id) || (whole && !chunks.is_empty()) {
                return true;
            }
            let shown = documents
                .entry(document)
                .or_insert_with(|| shown_as(act, &asked, document));
            let Some((title, project)) = shown.clone() else {
                return true;
            };
            hits.push(SearchHit {
                document,
                chunk: chunked.then_some(id),
                title,
                heading: body.fields.get(FIELD_HEADING).cloned().unwrap_or_default(),
                project,
                score: found.hit.score,
            });
            hits.len() < limit
        });
    done(&SearchHits { hits }, Batch::new())
}

/// `import.repo.bind`: the repository of the project whose own place the call is at, by name.
pub(super) fn repo_bind(act: &Act, args: RepoBind) -> Result<Answer, Refusal> {
    let place = act.place;
    if place.project != Axis::One(args.project)
        || place.facet != Axis::Whole
        || place.relationship != Axis::Whole
    {
        return refuse(
            words::NOT_THE_PROJECTS_PLACE,
            "a project's repository is bound at the project's own place: the whole of that project, and no room of it",
        );
    }
    // What is refused is never said back: it may be a path of the machine.
    let repo_name = route::repo_name(&args.repo_name)
        .or_else(|why| refuse(words::REPO_NAME_REFUSED, format!("{why}: nothing is kept")))?;
    let key = repo_binding_key(args.project);
    let stands = act
        .placed::<RepoBindingRow>(&key)
        .filter(|(at, _)| *at == place)
        .map(|(_, row)| row);
    let bound = RepoBind {
        project: args.project,
        repo_name: repo_name.clone(),
        read_only: args.read_only,
    };
    // The same binding again writes nothing.
    if stands.as_ref().is_some_and(|row| {
        row.project == args.project && row.repo_name == repo_name && row.read_only == args.read_only
    }) {
        return done(&bound, Batch::new());
    }
    // Another's binding is changed by the one who bound it or by an Owner.
    if let Some(row) = &stands {
        act.theirs(row.by, "the binding")?;
    }
    let row = RepoBindingRow {
        project: args.project,
        repo_name,
        read_only: args.read_only,
        by: act.cx.actor.id,
    };
    done(
        &bound,
        Batch::new().put(act.row(key, kinds::REPO_BINDING, &row)?),
    )
}

/// `import.repo.list`: the bindings inside the call's place.
pub(super) fn repo_list(act: &Act) -> Result<Answer, Refusal> {
    let rows = act.own_under::<RepoBindingRow>(&kinds::REPO_BINDING, &[]);
    let bindings = rows.into_iter().map(|(_, row)| RepoBind {
        project: row.project,
        repo_name: row.repo_name,
        read_only: row.read_only,
    });
    done(
        &RepoListed {
            bindings: bindings.collect(),
        },
        Batch::new(),
    )
}
